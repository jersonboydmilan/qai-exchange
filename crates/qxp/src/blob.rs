//! Large files as content-addressed blobs (ROADMAP O12, ADR-0031).
//!
//! A file is cut into 2 KiB leaves. The hashes of the leaves are grouped 64
//! to a block one level up, those blocks' hashes 64 to a block above that,
//! and so on until one block is left: a hash tree. A blob's id commits to
//! the file's size and that top block's hash:
//!
//! `id = SHA-256("qxp-blob-v1" || size || top)`.
//!
//! The size fixes the tree's shape, so one file has exactly one id. A
//! fetcher that knows only the id checks every block against a hash it
//! already trusts before writing it: first the 40-byte head (`size || top`)
//! against the id, then each tree block against its parent, then each leaf.
//! So blocks can come from any node that has them, the publisher or any
//! mirror, without trusting that node, and a download can stop and resume
//! at any block.
//!
//! Blocks are small enough to cross a slow radio link (ADR-0030). A request
//! asks for a run of consecutive blocks on one level, up to a byte budget,
//! so a fast link carries many blocks per packet and a radio only a few.
//!
//! On disk, `<data>/blobs/<id>/` holds `meta.json`, `head`, `data` (the
//! file itself), `tree` (the hashes of every level below the top, leaves'
//! first) and, while incomplete, `have` (a bitmap of verified blocks).

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::identity::Address;

/// Leaf size in bytes. Every leaf but the last is full.
pub const BLOCK: usize = 2048;
/// Child hashes per tree block.
pub const FANOUT: usize = BLOCK / 32;
/// The level number that asks for the head (`size || top`) instead of a block.
pub const HEAD: u8 = u8::MAX;
pub const HEAD_LEN: usize = 40;
/// Largest blob accepted (64 GiB; its tree is 1 GiB).
pub const MAX_BLOB: u64 = 64 << 30;

const LEAF_CTX: &[u8] = b"qxp-leaf-v1";
const NODE_CTX: &[u8] = b"qxp-node-v1";
const BLOB_CTX: &[u8] = b"qxp-blob-v1";

pub type Hash = [u8; 32];

pub fn leaf_hash(data: &[u8]) -> Hash {
    let mut h = Sha256::new();
    h.update(LEAF_CTX);
    h.update(data);
    h.finalize().into()
}

pub fn node_hash(children: &[u8]) -> Hash {
    let mut h = Sha256::new();
    h.update(NODE_CTX);
    h.update(children);
    h.finalize().into()
}

pub fn blob_id(size: u64, top: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(BLOB_CTX);
    h.update(size.to_be_bytes());
    h.update(top);
    h.finalize().into()
}

pub fn to_hex(h: &[u8]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Parse a blob id: 64 hex digits.
pub fn parse_id(s: &str) -> Result<Hash> {
    let s = s.trim();
    ensure!(
        s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()),
        "not a blob id (64 hex digits): {s:?}"
    );
    let mut h = [0u8; 32];
    for (i, b) in h.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16)?;
    }
    Ok(h)
}

fn head_bytes(size: u64, top: &Hash) -> [u8; HEAD_LEN] {
    let mut b = [0u8; HEAD_LEN];
    b[..8].copy_from_slice(&size.to_be_bytes());
    b[8..].copy_from_slice(top);
    b
}

fn parse_head(b: &[u8]) -> Option<(u64, Hash)> {
    if b.len() != HEAD_LEN {
        return None;
    }
    let size = u64::from_be_bytes(b[..8].try_into().ok()?);
    Some((size, b[8..].try_into().ok()?))
}

/// The shape of a blob's tree, fixed by its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub size: u64,
    /// Blocks on each level, leaves first. The last level has one block.
    pub levels: Vec<u64>,
}

impl Shape {
    pub fn new(size: u64) -> Shape {
        let mut n = size.div_ceil(BLOCK as u64).max(1);
        let mut levels = vec![n];
        while n > 1 {
            n = n.div_ceil(FANOUT as u64);
            levels.push(n);
        }
        Shape { size, levels }
    }

    /// The top level's number.
    pub fn top(&self) -> u8 {
        (self.levels.len() - 1) as u8
    }

    pub fn blocks(&self, level: u8) -> u64 {
        self.levels.get(level as usize).copied().unwrap_or(0)
    }

    pub fn total_blocks(&self) -> u64 {
        self.levels.iter().sum()
    }

    /// Byte length of block `i` on `level`.
    pub fn block_len(&self, level: u8, i: u64) -> usize {
        if level == 0 {
            let n = self.levels[0];
            if i + 1 < n {
                BLOCK
            } else {
                (self.size - (n - 1) * BLOCK as u64) as usize
            }
        } else {
            let below = self.levels[level as usize - 1];
            ((below - i * FANOUT as u64).min(FANOUT as u64) * 32) as usize
        }
    }

    /// Offset in the tree file of the hashes of `level`'s blocks (`level` < top).
    pub fn tree_off(&self, level: u8) -> u64 {
        self.levels[..level as usize].iter().sum::<u64>() * 32
    }

    pub fn tree_len(&self) -> u64 {
        self.tree_off(self.top())
    }

    /// Where block `i` of `level` is stored: (in the data file?, offset).
    fn place(&self, level: u8, i: u64) -> (bool, u64) {
        if level == 0 {
            (true, i * BLOCK as u64)
        } else {
            (false, self.tree_off(level - 1) + i * (FANOUT as u64) * 32)
        }
    }

    /// Bit index of block `i` of `level` in the `have` bitmap.
    fn bit(&self, level: u8, i: u64) -> u64 {
        self.levels[..level as usize].iter().sum::<u64>() + i
    }
}

fn read_at(f: &mut File, off: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0u8; len];
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(&mut b)?;
    Ok(b)
}

fn write_at(f: &mut File, off: u64, b: &[u8]) -> std::io::Result<()> {
    f.seek(SeekFrom::Start(off))?;
    f.write_all(b)
}

fn rw(p: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(p)
}

/// What a node knows about one blob it holds or is fetching.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Meta {
    pub id: String,
    /// File size; 0 until the head is known.
    pub size: u64,
    /// A file name hint (from the publisher's file, or given when fetching).
    #[serde(default)]
    pub name: String,
    /// Every block is present and verified.
    pub complete: bool,
    /// Added on this node (published here) rather than fetched.
    pub local: bool,
    /// Where to fetch it from while incomplete.
    #[serde(default)]
    pub sources: Vec<Address>,
    pub added_ms: u64,
}

/// The blobs a node holds: published here, fetched (mirrored), or partly fetched.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    fn path(&self, id: &Hash) -> PathBuf {
        self.dir.join(to_hex(id))
    }

    pub fn meta(&self, id: &Hash) -> Option<Meta> {
        let b = fs::read(self.path(id).join("meta.json")).ok()?;
        serde_json::from_slice(&b).ok()
    }

    fn write_meta(dir: &Path, m: &Meta) -> Result<()> {
        let tmp = dir.join("meta.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(m)?)?;
        fs::rename(tmp, dir.join("meta.json"))?;
        Ok(())
    }

    pub fn list(&self) -> Vec<Meta> {
        let mut v: Vec<Meta> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| parse_id(&e.file_name().to_string_lossy()).ok())
            .filter_map(|id| self.meta(&id))
            .collect();
        v.sort_by(|a, b| a.added_ms.cmp(&b.added_ms).then(a.id.cmp(&b.id)));
        v
    }

    /// (verified blocks, total blocks) of a blob held or being fetched.
    /// Total is 0 until the head is known.
    pub fn progress(&self, id: &Hash) -> Option<(u64, u64)> {
        let m = self.meta(id)?;
        if m.complete {
            let t = Shape::new(m.size).total_blocks();
            return Some((t, t));
        }
        let head = fs::read(self.path(id).join("head")).ok();
        let Some((size, _)) = head.as_deref().and_then(parse_head) else {
            return Some((0, 0));
        };
        let have = fs::read(self.path(id).join("have")).unwrap_or_default();
        let n = have.iter().map(|b| u64::from(b.count_ones())).sum();
        Some((n, Shape::new(size).total_blocks()))
    }

    /// Add a file: copy it into the store, build its tree, and return it.
    /// Adding the same contents again gives the same id.
    pub fn add_file(&self, src: &Path, now_ms: u64) -> Result<Meta> {
        fs::create_dir_all(&self.dir)?;
        let mut f = File::open(src).with_context(|| format!("opening {}", src.display()))?;
        let size = f.metadata()?.len();
        ensure!(
            size <= MAX_BLOB,
            "file too large ({size} bytes; limit {MAX_BLOB})"
        );
        let mut r = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut r);
        let tmp = self.dir.join(format!("tmp-{}", to_hex(&r)));
        fs::create_dir_all(&tmp)?;
        let built = (|| -> Result<Hash> {
            let shape = Shape::new(size);
            let mut data = BufWriter::new(File::create(tmp.join("data"))?);
            let mut tree = rw(&tmp.join("tree"))?;
            let mut hashes = BufWriter::new(tree.try_clone()?);
            let mut buf = vec![0u8; BLOCK];
            let mut top = [0u8; 32];
            for i in 0..shape.blocks(0) {
                let len = shape.block_len(0, i);
                f.read_exact(&mut buf[..len])
                    .context("the file shrank while being read")?;
                data.write_all(&buf[..len])?;
                top = leaf_hash(&buf[..len]);
                if shape.top() > 0 {
                    hashes.write_all(&top)?;
                }
            }
            ensure!(
                f.read(&mut buf[..1])? == 0,
                "the file grew while being read"
            );
            data.flush()?;
            data.get_ref().sync_all()?;
            hashes.flush()?;
            drop(hashes);
            for level in 1..=shape.top() {
                let mut up = Vec::new();
                for i in 0..shape.blocks(level) {
                    let (_, off) = shape.place(level, i);
                    let kids = read_at(&mut tree, off, shape.block_len(level, i))?;
                    let h = node_hash(&kids);
                    if level == shape.top() {
                        top = h;
                    } else {
                        up.extend_from_slice(&h);
                    }
                }
                if level < shape.top() {
                    write_at(&mut tree, shape.tree_off(level), &up)?;
                }
            }
            tree.sync_all()?;
            fs::write(tmp.join("head"), head_bytes(size, &top))?;
            Ok(blob_id(size, &top))
        })();
        let id = match built {
            Ok(id) => id,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp);
                return Err(e);
            }
        };
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dest = self.path(&id);
        if let Some(mut m) = self.meta(&id).filter(|m| m.complete) {
            let _ = fs::remove_dir_all(&tmp);
            if !m.local {
                m.local = true;
                Self::write_meta(&dest, &m)?;
            }
            return Ok(m);
        }
        let _ = fs::remove_dir_all(&dest);
        let m = Meta {
            id: to_hex(&id),
            size,
            name,
            complete: true,
            local: true,
            sources: vec![],
            added_ms: now_ms,
        };
        Self::write_meta(&tmp, &m)?;
        fs::rename(&tmp, &dest)?;
        Ok(m)
    }

    /// Up to `count` consecutive blocks of `level` from `start`, as many as
    /// fit in `budget` bytes (at least one). `None` if this node does not
    /// hold the whole blob. Blocks are read as stored, not re-verified: the
    /// fetcher verifies them.
    pub fn serve(
        &self,
        id: &Hash,
        level: u8,
        start: u64,
        count: u16,
        budget: usize,
    ) -> Option<Vec<Vec<u8>>> {
        let m = self.meta(id).filter(|m| m.complete)?;
        let dir = self.path(id);
        if level == HEAD {
            return fs::read(dir.join("head")).ok().map(|h| vec![h]);
        }
        let shape = Shape::new(m.size);
        if level > shape.top() {
            return Some(vec![]);
        }
        let end = start
            .saturating_add(u64::from(count))
            .min(shape.blocks(level));
        let mut file = File::open(dir.join(if level == 0 { "data" } else { "tree" })).ok()?;
        let mut out = Vec::new();
        let mut used = 0;
        for i in start..end {
            let len = shape.block_len(level, i);
            if !out.is_empty() && used + len + 2 > budget {
                break;
            }
            let (_, off) = shape.place(level, i);
            out.push(read_at(&mut file, off, len).ok()?);
            used += len + 2;
        }
        Some(out)
    }

    /// Verify a complete blob from disk and copy it to `out`.
    pub fn export(&self, id: &Hash, out: &Path) -> Result<()> {
        let m = self
            .meta(id)
            .with_context(|| format!("no blob {}", to_hex(id)))?;
        ensure!(m.complete, "blob {} is not complete yet", to_hex(id));
        let dir = self.path(id);
        let (size, top) = parse_head(&fs::read(dir.join("head"))?).context("damaged blob head")?;
        ensure!(blob_id(size, &top) == *id, "damaged blob head");
        let shape = Shape::new(size);
        let damaged = || anyhow::anyhow!("blob {} is damaged on disk", to_hex(id));
        let mut tree = File::open(dir.join("tree"))?;
        // Tree blocks, top down.
        for level in (1..=shape.top()).rev() {
            let expect = if level == shape.top() {
                top.to_vec()
            } else {
                read_at(
                    &mut tree,
                    shape.tree_off(level),
                    shape.blocks(level) as usize * 32,
                )?
            };
            for i in 0..shape.blocks(level) {
                let (_, off) = shape.place(level, i);
                let kids = read_at(&mut tree, off, shape.block_len(level, i))?;
                let at = i as usize * 32;
                if node_hash(&kids)[..] != expect[at..at + 32] {
                    return Err(damaged());
                }
            }
        }
        // Leaves, streamed into a temporary file renamed into place at the end.
        let mut tmp = out.as_os_str().to_owned();
        tmp.push(".qxp-part");
        let tmp = PathBuf::from(tmp);
        let res = (|| -> Result<()> {
            let mut data = BufReader::new(File::open(dir.join("data"))?);
            let mut leaves = BufReader::new(File::open(dir.join("tree"))?);
            let mut w = BufWriter::new(File::create(&tmp)?);
            let mut buf = vec![0u8; BLOCK];
            for i in 0..shape.blocks(0) {
                let len = shape.block_len(0, i);
                data.read_exact(&mut buf[..len])?;
                let want = if shape.top() == 0 {
                    top
                } else {
                    let mut h = [0u8; 32];
                    leaves.read_exact(&mut h)?;
                    h
                };
                if leaf_hash(&buf[..len]) != want {
                    return Err(damaged());
                }
                w.write_all(&buf[..len])?;
            }
            w.flush()?;
            w.get_ref().sync_all()?;
            Ok(())
        })();
        if let Err(e) = res {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        fs::rename(&tmp, out).with_context(|| format!("writing {}", out.display()))?;
        Ok(())
    }

    /// Delete a blob (complete or partial). False if it was not here.
    pub fn remove(&self, id: &Hash) -> Result<bool> {
        let p = self.path(id);
        if !p.exists() {
            return Ok(false);
        }
        fs::remove_dir_all(p)?;
        Ok(true)
    }
}

/// A download in progress: which blocks are verified and written, and
/// which to ask for next. Survives restarts through the `have` file.
pub struct Partial {
    pub id: Hash,
    dir: PathBuf,
    meta: Meta,
    shape: Option<Shape>,
    top: Hash,
    have: Vec<u8>,
    have_count: u64,
    data: Option<File>,
    tree: Option<File>,
    /// Per level, the next block not yet handed out.
    cursor: Vec<u64>,
    /// Ranges handed out that came back unanswered or short.
    retry: VecDeque<(u8, u64, u64)>,
    head_out: bool,
}

impl Partial {
    /// Open (or start) the download of `id` in `store`.
    pub fn open(
        store: &Store,
        id: Hash,
        sources: &[Address],
        name: &str,
        now_ms: u64,
    ) -> Result<Partial> {
        let dir = store.path(&id);
        fs::create_dir_all(&dir)?;
        let mut meta = store.meta(&id).unwrap_or(Meta {
            id: to_hex(&id),
            size: 0,
            name: String::new(),
            complete: false,
            local: false,
            sources: vec![],
            added_ms: now_ms,
        });
        ensure!(!meta.complete, "blob {} is already complete", meta.id);
        for s in sources {
            if !meta.sources.contains(s) {
                meta.sources.push(*s);
            }
        }
        if meta.name.is_empty() {
            meta.name = name.to_string();
        }
        Store::write_meta(&dir, &meta)?;
        let mut p = Partial {
            id,
            dir,
            meta,
            shape: None,
            top: [0; 32],
            have: vec![],
            have_count: 0,
            data: None,
            tree: None,
            cursor: vec![],
            retry: VecDeque::new(),
            head_out: false,
        };
        if let Some((size, top)) = fs::read(p.dir.join("head"))
            .ok()
            .as_deref()
            .and_then(parse_head)
            .filter(|(s, t)| blob_id(*s, t) == id)
        {
            p.set_head(size, top)?;
            let have = fs::read(p.dir.join("have")).unwrap_or_default();
            if have.len() == p.have.len() {
                p.have = have;
                p.have_count = p.have.iter().map(|b| u64::from(b.count_ones())).sum();
            }
        }
        Ok(p)
    }

    fn set_head(&mut self, size: u64, top: Hash) -> Result<()> {
        ensure!(size <= MAX_BLOB, "blob too large ({size} bytes)");
        let shape = Shape::new(size);
        let data = rw(&self.dir.join("data"))?;
        data.set_len(size)?;
        let tree = rw(&self.dir.join("tree"))?;
        tree.set_len(shape.tree_len())?;
        self.have = vec![0u8; shape.total_blocks().div_ceil(8) as usize];
        self.have_count = 0;
        self.cursor = vec![0; shape.levels.len()];
        self.data = Some(data);
        self.tree = Some(tree);
        self.top = top;
        if self.meta.size != size {
            self.meta.size = size;
            Store::write_meta(&self.dir, &self.meta)?;
        }
        self.shape = Some(shape);
        Ok(())
    }

    pub fn size(&self) -> Option<u64> {
        self.shape.as_ref().map(|s| s.size)
    }

    /// (verified blocks, total blocks); total is 0 until the head is known.
    pub fn progress(&self) -> (u64, u64) {
        (
            self.have_count,
            self.shape.as_ref().map_or(0, Shape::total_blocks),
        )
    }

    pub fn done(&self) -> bool {
        self.shape
            .as_ref()
            .is_some_and(|s| self.have_count == s.total_blocks())
    }

    fn has(&self, level: u8, i: u64) -> bool {
        let Some(s) = &self.shape else { return false };
        let b = s.bit(level, i);
        self.have[(b / 8) as usize] & (1 << (b % 8)) != 0
    }

    fn set(&mut self, level: u8, i: u64) {
        let Some(s) = &self.shape else { return };
        let b = s.bit(level, i);
        let byte = &mut self.have[(b / 8) as usize];
        if *byte & (1 << (b % 8)) == 0 {
            *byte |= 1 << (b % 8);
            self.have_count += 1;
        }
    }

    /// Whether the hash of block `i` of `level` is known (its parent is verified).
    fn parent_known(&self, level: u8, i: u64) -> bool {
        match &self.shape {
            Some(s) => level == s.top() || self.has(level + 1, i / FANOUT as u64),
            None => false,
        }
    }

    /// The next run of blocks to ask for, at most `max` long: the head
    /// first, then each level top down, skipping blocks already held.
    pub fn next_range(&mut self, max: u64) -> Option<(u8, u64, u64)> {
        let max = max.max(1);
        let Some(shape) = self.shape.clone() else {
            if self.head_out {
                return None;
            }
            self.head_out = true;
            return Some((HEAD, 0, 1));
        };
        while let Some((level, start, count)) = self.retry.pop_front() {
            // Skip what arrived meanwhile.
            let end = start + count;
            let mut s = start;
            while s < end && self.has(level, s) {
                s += 1;
            }
            if s == end {
                continue;
            }
            let n = (end - s).min(max);
            if s + n < end {
                self.retry.push_front((level, s + n, end - s - n));
            }
            return Some((level, s, n));
        }
        for level in (0..=shape.top()).rev() {
            let n = shape.blocks(level);
            let mut start = self.cursor[level as usize];
            while start < n && self.has(level, start) {
                start += 1;
            }
            self.cursor[level as usize] = start;
            if start == n || !self.parent_known(level, start) {
                continue;
            }
            let mut end = start;
            while end < n
                && end - start < max
                && !self.has(level, end)
                && self.parent_known(level, end)
            {
                end += 1;
            }
            self.cursor[level as usize] = end;
            return Some((level, start, end - start));
        }
        None
    }

    /// Hand a range back to be asked for again (unanswered or answered short).
    pub fn give_back(&mut self, level: u8, start: u64, count: u64) {
        if count == 0 {
            return;
        }
        if level == HEAD {
            if self.shape.is_none() {
                self.head_out = false;
            }
        } else {
            self.retry.push_back((level, start, count));
        }
    }

    /// Verify and store blocks received for the run starting at `start`.
    /// `Ok(n)`: the first `n` were taken (good, or already held); any rest
    /// could not be checked yet. `Err(n)`: the first `n` were taken and the
    /// next one failed verification, so its sender lied or its copy is
    /// damaged.
    pub fn accept(&mut self, level: u8, start: u64, blocks: &[Vec<u8>]) -> Result<usize, usize> {
        if level == HEAD {
            if self.shape.is_some() {
                return Ok(blocks.len().min(1));
            }
            let Some((size, top)) = blocks.first().and_then(|b| parse_head(b)) else {
                return Err(0);
            };
            if blob_id(size, &top) != self.id || size > MAX_BLOB {
                return Err(0);
            }
            if self.set_head(size, top).is_err()
                || fs::write(self.dir.join("head"), head_bytes(size, &top)).is_err()
            {
                self.shape = None;
                self.head_out = false;
                return Ok(0);
            }
            return Ok(1);
        }
        let Some(shape) = self.shape.clone() else {
            return Ok(0);
        };
        if level > shape.top() {
            return Err(0);
        }
        for (j, b) in blocks.iter().enumerate() {
            let i = start + j as u64;
            if i >= shape.blocks(level) {
                return Err(j);
            }
            if self.has(level, i) {
                continue;
            }
            if !self.parent_known(level, i) {
                return Ok(j);
            }
            let want = if level == shape.top() {
                self.top
            } else {
                let off = shape.tree_off(level) + i * 32;
                let Some(tree) = self.tree.as_mut() else {
                    return Ok(j);
                };
                match read_at(tree, off, 32) {
                    Ok(h) => h.try_into().unwrap_or([0; 32]),
                    Err(_) => return Ok(j),
                }
            };
            let got = if level == 0 {
                leaf_hash(b)
            } else {
                node_hash(b)
            };
            if b.len() != shape.block_len(level, i) || got != want {
                return Err(j);
            }
            let (in_data, off) = shape.place(level, i);
            let f = if in_data {
                self.data.as_mut()
            } else {
                self.tree.as_mut()
            };
            match f.map(|f| write_at(f, off, b)) {
                Some(Ok(())) => self.set(level, i),
                _ => return Ok(j),
            }
        }
        Ok(blocks.len())
    }

    /// Write the `have` bitmap, so a restart resumes from here.
    pub fn flush(&mut self) -> Result<()> {
        if self.shape.is_none() {
            return Ok(());
        }
        for f in [self.data.as_mut(), self.tree.as_mut()]
            .into_iter()
            .flatten()
        {
            f.sync_data()?;
        }
        let tmp = self.dir.join("have.tmp");
        fs::write(&tmp, &self.have)?;
        fs::rename(tmp, self.dir.join("have"))?;
        Ok(())
    }

    /// Mark the blob complete once every block is verified.
    pub fn finish(mut self) -> Result<Meta> {
        ensure!(self.done(), "blob is not complete");
        self.flush()?;
        self.meta.complete = true;
        Store::write_meta(&self.dir, &self.meta)?;
        let _ = fs::remove_file(self.dir.join("have"));
        Ok(self.meta)
    }
}

/// The id a byte string would get as a blob, without storing it.
pub fn id_of(bytes: &[u8]) -> Hash {
    let shape = Shape::new(bytes.len() as u64);
    let mut level: Vec<Hash> = (0..shape.blocks(0))
        .map(|i| {
            let s = (i as usize) * BLOCK;
            leaf_hash(&bytes[s..s + shape.block_len(0, i)])
        })
        .collect();
    while level.len() > 1 {
        level = level
            .chunks(FANOUT)
            .map(|c| node_hash(&c.concat()))
            .collect();
    }
    blob_id(bytes.len() as u64, &level[0])
}

/// Fail unless `out` can be written: an absolute path in an existing directory.
pub fn check_out(out: &Path) -> Result<()> {
    if !out.is_absolute() {
        bail!("output path must be absolute: {}", out.display());
    }
    match out.parent() {
        Some(p) if p.is_dir() => Ok(()),
        _ => bail!("no such directory for {}", out.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(n: usize, seed: u8) -> Vec<u8> {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(31) ^ (i >> 8) as u8 ^ seed)
            .collect()
    }

    #[test]
    fn shape_and_canonical_ids() {
        assert_eq!(Shape::new(0).levels, vec![1]);
        assert_eq!(Shape::new(BLOCK as u64).levels, vec![1]);
        assert_eq!(Shape::new(BLOCK as u64 + 1).levels, vec![2, 1]);
        let s = Shape::new((BLOCK * FANOUT) as u64 + 1);
        assert_eq!(s.levels, vec![FANOUT as u64 + 1, 2, 1]);
        assert_eq!(s.block_len(0, FANOUT as u64), 1);
        assert_eq!(s.block_len(1, 0), BLOCK);
        assert_eq!(s.block_len(1, 1), 32);
        assert_eq!(s.block_len(2, 0), 64);
        // Same bytes, same id; one byte different, different id; size is bound.
        let a = bytes(10_000, 1);
        assert_eq!(id_of(&a), id_of(&a.clone()));
        let mut b = a.clone();
        b[9_999] ^= 1;
        assert_ne!(id_of(&a), id_of(&b));
        assert_ne!(id_of(&[]), id_of(&[0]));
        assert_eq!(parse_id(&to_hex(&id_of(&a))).unwrap(), id_of(&a));
        assert!(parse_id("xyz").is_err());
    }

    /// Fetch `id` from `from` into `to` run by run, as a node would.
    fn transfer(from: &Store, to: &Store, id: Hash, max: u64) -> Partial {
        let mut p = Partial::open(to, id, &[], "", 1).unwrap();
        let mut rounds = 0;
        while let Some((level, start, count)) = p.next_range(max) {
            let got = from
                .serve(&id, level, start, count as u16, 1 << 20)
                .unwrap();
            let n = p.accept(level, start, &got).unwrap();
            p.give_back(level, start + n as u64, count - n as u64);
            rounds += 1;
            assert!(rounds < 100_000);
        }
        p
    }

    #[test]
    fn add_fetch_export_roundtrip_all_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::new(dir.path().join("a"));
        let b = Store::new(dir.path().join("b"));
        let sizes = [
            0,
            1,
            BLOCK - 1,
            BLOCK,
            BLOCK + 1,
            BLOCK * FANOUT,
            BLOCK * FANOUT + 1,
            BLOCK * FANOUT * FANOUT + 77,
        ];
        for (k, n) in sizes.into_iter().enumerate() {
            let src = dir.path().join(format!("f{k}"));
            let body = bytes(n, k as u8);
            fs::write(&src, &body).unwrap();
            let m = a.add_file(&src, 1).unwrap();
            assert_eq!(m.id, to_hex(&id_of(&body)), "size {n}");
            assert_eq!(m.size, n as u64);
            let id = parse_id(&m.id).unwrap();
            // Adding again is idempotent.
            assert_eq!(a.add_file(&src, 2).unwrap().id, m.id);
            let p = transfer(&a, &b, id, 37);
            assert!(p.done(), "size {n}");
            p.finish().unwrap();
            let out = dir.path().join(format!("out{k}"));
            b.export(&id, &out).unwrap();
            assert_eq!(fs::read(&out).unwrap(), body, "size {n}");
        }
        assert_eq!(b.list().len(), sizes.len());
        assert!(b.list().iter().all(|m| m.complete && !m.local));
        assert!(a.list().iter().all(|m| m.complete && m.local));
    }

    #[test]
    fn tampered_blocks_are_rejected_and_download_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::new(dir.path().join("a"));
        let b = Store::new(dir.path().join("b"));
        let body = bytes(BLOCK * 200 + 5, 9);
        let src = dir.path().join("f");
        fs::write(&src, &body).unwrap();
        let id = parse_id(&a.add_file(&src, 1).unwrap().id).unwrap();

        let mut p = Partial::open(&b, id, &[], "f", 1).unwrap();
        // A forged head is refused.
        let (l, s, c) = p.next_range(4).unwrap();
        assert_eq!(l, HEAD);
        let mut fake = a.serve(&id, HEAD, 0, 1, 1 << 20).unwrap();
        fake[0][0] ^= 1;
        assert_eq!(p.accept(l, s, &fake), Err(0));
        p.give_back(l, s, c);
        // Fetch the head and tree, then leaves, with one leaf tampered.
        loop {
            let (level, start, count) = p.next_range(16).unwrap();
            let mut got = a.serve(&id, level, start, count as u16, 1 << 20).unwrap();
            if level == 0 {
                got[3][0] ^= 0x40;
                assert_eq!(p.accept(level, start, &got), Err(3));
                p.give_back(level, start + 3, count - 3);
                break;
            }
            let n = p.accept(level, start, &got).unwrap();
            p.give_back(level, start + n as u64, count - n as u64);
        }
        assert!(!p.done());
        let (have, total) = p.progress();
        assert!(have > 0 && have < total);
        p.flush().unwrap();
        drop(p);
        assert_eq!(b.progress(&id), Some((have, total)));
        // A partial blob is not served to others.
        assert!(b.serve(&id, 0, 0, 1, 1 << 20).is_none());

        // Restart: resumes from the saved bitmap and finishes.
        let mut p = Partial::open(&b, id, &[], "", 2).unwrap();
        assert_eq!(p.progress(), (have, total));
        let mut fetched = 0;
        while let Some((level, start, count)) = p.next_range(16) {
            let got = a.serve(&id, level, start, count as u16, 1 << 20).unwrap();
            let n = p.accept(level, start, &got).unwrap();
            fetched += n as u64;
            p.give_back(level, start + n as u64, count - n as u64);
        }
        assert_eq!(fetched, total - have, "only missing blocks fetched");
        p.finish().unwrap();
        let out = dir.path().join("out");
        b.export(&id, &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), body);

        // Damage on disk is caught at export, and nothing is written.
        let data = dir.path().join("b").join(to_hex(&id)).join("data");
        let mut d = fs::read(&data).unwrap();
        d[100] ^= 1;
        fs::write(&data, d).unwrap();
        assert!(b.export(&id, &dir.path().join("out2")).is_err());
        assert!(!dir.path().join("out2").exists());
    }

    #[test]
    fn serve_respects_budget() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::new(dir.path().join("a"));
        let src = dir.path().join("f");
        fs::write(&src, bytes(BLOCK * 10, 3)).unwrap();
        let id = parse_id(&a.add_file(&src, 1).unwrap().id).unwrap();
        assert_eq!(a.serve(&id, 0, 0, 10, 3 * (BLOCK + 2)).unwrap().len(), 3);
        // At least one block, whatever the budget.
        assert_eq!(a.serve(&id, 0, 0, 10, 1).unwrap().len(), 1);
        assert_eq!(a.serve(&id, 0, 8, 10, 1 << 20).unwrap().len(), 2);
        assert!(a.serve(&id, 0, 10, 1, 1 << 20).unwrap().is_empty());
        assert!(a.serve(&[7; 32], 0, 0, 1, 1 << 20).is_none());
    }
}
