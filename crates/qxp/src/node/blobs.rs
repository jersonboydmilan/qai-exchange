//! Blobs and names on a node (ROADMAP O12, ADR-0031).
//!
//! Publishing adds a file to the node's blob store; the node then answers
//! block requests for it. Fetching asks one or more sources (the publisher
//! and any mirrors) for runs of blocks, several requests at a time, checks
//! every block against the blob's hash tree, and writes it. A source that
//! sends a block that does not verify is dropped for the rest of the
//! download; one that stops answering gets smaller requests, then is
//! dropped. A node that has fetched a blob holds it and serves it in turn,
//! so every downloader becomes a mirror until it removes the blob.
//!
//! Downloads started through the API keep going in the background until
//! complete, across outages and restarts (the store remembers which blocks
//! are verified and where to fetch from).
//!
//! Name records are kept in `names.json`: this node's own and every valid
//! record it has seen, the newest per name. Any node answers name requests
//! from what it holds, so a name resolves while its owner is offline.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use tokio::sync::oneshot;
use tokio::task::JoinSet;

use super::{now_ms, rand16, write_atomic, Inner, Node, State};
use crate::blob::{self, Hash, BLOCK};
use crate::e2e::{AppMsg, BLOCKS_BUSY, BLOCKS_NOT_FOUND, BLOCKS_OK, MAX_BLOCKS};
use crate::identity::Address;
use crate::names::{self, NameRecord, Target};
use crate::wire::MAX_FRAME;

/// Block requests answered at once; more get `BLOCKS_BUSY`.
pub(super) const SERVE_SLOTS: usize = 16;
/// Largest `Blocks` answer, in block bytes.
const MAX_RESP: usize = 256 * 1024;
/// Room in a packet for the headers, keys, signature and tags around the blocks.
const OVERHEAD: usize = 512;
/// Smallest budget: one full block.
const MIN_BUDGET: usize = BLOCK + 2;
/// Requests in flight per download, and per source.
const WINDOW: usize = 8;
const SOURCE_WINDOW: usize = 4;
/// Unanswered requests at the smallest budget before a source is dropped.
const SOURCE_FAILS: u32 = 3;
/// Name records kept, all owners together.
const NAMES_MAX: usize = 10_000;
/// Longest a name record may be valid for.
pub const NAME_TTL_MAX: Duration = Duration::from_secs(365 * 24 * 3600);
/// Background downloads: wait between attempts, first and longest.
const RETRY_MIN: Duration = Duration::from_secs(10);
const RETRY_MAX: Duration = Duration::from_secs(600);

/// A download's state, for status and for stopping it.
#[derive(Clone, Debug, Default)]
pub(super) struct FetchState {
    running: bool,
    cancel: bool,
    have: u64,
    total: u64,
    error: Option<String>,
}

/// A blob this node holds or is fetching.
#[derive(Clone, Debug, Serialize)]
pub struct BlobInfo {
    pub id: String,
    pub size: u64,
    /// File name hint.
    pub name: String,
    pub complete: bool,
    /// Published on this node (rather than fetched).
    pub local: bool,
    pub have_blocks: u64,
    /// 0 until the blob's head has arrived.
    pub total_blocks: u64,
    pub fetching: bool,
    /// Why the last download attempt stopped, if it failed.
    pub error: Option<String>,
    pub sources: Vec<Address>,
}

/// What one download did.
#[derive(Clone, Debug, Default, Serialize)]
pub struct FetchReport {
    pub id: String,
    pub size: u64,
    /// Blocks verified and written in this run (0 if already complete).
    pub blocks: u64,
    pub requests: u64,
    pub timeouts: u64,
    /// Blocks that failed verification (each one drops its sender).
    pub rejected: u64,
    /// Sources that supplied at least one block.
    pub from: Vec<Address>,
}

/// A name record as shown to users.
#[derive(Clone, Debug, Serialize)]
pub struct NameInfo {
    pub owner: Address,
    /// Your contact name for the owner, if any.
    pub owner_contact: String,
    pub label: String,
    pub seq: u64,
    pub expires_ms: u64,
    pub expired: bool,
    pub mine: bool,
    pub blob: Option<String>,
    pub size: Option<u64>,
    pub node: Option<Address>,
    pub mirrors: Vec<Address>,
}

impl NameInfo {
    pub fn of(r: &NameRecord, me: Address, contacts: &HashMap<Address, String>) -> NameInfo {
        let owner = r.owner_addr();
        let (blob, size, node) = match r.target {
            Target::Blob { id, size } => (Some(blob::to_hex(&id)), Some(size), None),
            Target::Node(a) => (None, None, Some(a)),
        };
        NameInfo {
            owner,
            owner_contact: contacts.get(&owner).cloned().unwrap_or_default(),
            label: r.label.clone(),
            seq: r.seq,
            expires_ms: r.expires_ms,
            expired: r.expires_ms <= now_ms(),
            mine: owner == me,
            blob,
            size,
            node,
            mirrors: r.mirrors.clone(),
        }
    }
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

pub(super) fn load_names(dir: &Path) -> HashMap<(Address, String), NameRecord> {
    let Ok(b) = std::fs::read(dir.join("names.json")) else {
        return HashMap::new();
    };
    serde_json::from_slice::<HashMap<String, String>>(&b)
        .unwrap_or_default()
        .values()
        .filter_map(|h| NameRecord::decode(&unhex(h)?).ok())
        .filter(NameRecord::verify)
        .map(|r| ((r.owner_addr(), r.label.clone()), r))
        .collect()
}

fn save_names(dir: &Path, names: &HashMap<(Address, String), NameRecord>) -> Result<()> {
    let map: HashMap<String, String> = names
        .iter()
        .map(|((a, l), r)| (format!("{a}/{l}"), blob::to_hex(&r.encode())))
        .collect();
    write_atomic(dir, "names.json", &serde_json::to_vec_pretty(&map)?)
}

/// One place blocks can come from, during one download.
struct Source {
    addr: Address,
    /// Bytes of blocks to ask for per request; halved when requests go unanswered.
    budget: usize,
    /// The most the first hop toward it can carry.
    cap: usize,
    /// The first hop's rate, when it is a radio or serial link.
    rate: Option<u32>,
    /// Smoothed time to answer.
    srtt: Option<Duration>,
    /// Budget at which requests last went unanswered: grow slowly past it.
    ssthresh: usize,
    /// Full answers in a row since the budget last grew.
    streak: u32,
    inflight: usize,
    fails: u32,
    dead: bool,
    not_before: Option<Instant>,
}

/// An answered (or timed out) block request.
struct Answer {
    si: usize,
    level: u8,
    start: u64,
    count: u64,
    req_id: [u8; 16],
    sent: Instant,
    wait: Duration,
    got: Option<AppMsg>,
}

/// Marks a download stopped however its future ends (finished, failed or aborted).
struct Running(Arc<Inner>, Hash);

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(f) = self.0.st.lock().unwrap().fetches.get_mut(&self.1) {
            f.running = false;
        }
    }
}

impl Inner {
    fn blob_info(&self, m: blob::Meta) -> BlobInfo {
        let id = blob::parse_id(&m.id).unwrap_or([0; 32]);
        let f = self.st.lock().unwrap().fetches.get(&id).cloned();
        let (have, total) = match &f {
            Some(f) if f.running && f.total > 0 => (f.have, f.total),
            _ => self.blobs.progress(&id).unwrap_or((0, 0)),
        };
        BlobInfo {
            id: m.id,
            size: m.size,
            name: m.name,
            complete: m.complete,
            local: m.local,
            have_blocks: have,
            total_blocks: total,
            fetching: f.as_ref().is_some_and(|f| f.running),
            error: f.and_then(|f| f.error),
            sources: m.sources,
        }
    }

    /// Bytes of blocks that fit in one packet over the first hop toward
    /// `to`, and that hop's rate in bytes per second if it is a slow link.
    fn path_to(&self, to: &Address) -> (usize, Option<u32>) {
        let st = self.st.lock().unwrap();
        let kind = Self::next_hops(&st, to)
            .first()
            .and_then(|(l, ..)| st.links.get(l))
            .map(|l| l.kind);
        let frame = kind.map_or(MAX_FRAME, |k| k.max_frame());
        (
            frame.saturating_sub(OVERHEAD).clamp(MIN_BUDGET, MAX_RESP),
            kind.and_then(|k| k.rate()),
        )
    }

    fn budget_to(&self, to: &Address) -> usize {
        self.path_to(to).0
    }

    /// Answer a `BlockGet` from what this node holds.
    pub(super) fn serve_blocks(self: &Arc<Self>, from: Address, msg: AppMsg) {
        let AppMsg::BlockGet {
            req_id,
            blob: id,
            level,
            start,
            count,
            max_bytes,
        } = msg
        else {
            return;
        };
        let Ok(permit) = self.serve_slots.clone().try_acquire_owned() else {
            let busy = AppMsg::Blocks {
                req_id,
                status: BLOCKS_BUSY,
                blocks: vec![],
            };
            let _ = self.reply(&from, req_id, &busy, 1);
            return;
        };
        let me = self.clone();
        // File reads off the async workers.
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let budget = (max_bytes as usize)
                .clamp(MIN_BUDGET, MAX_RESP)
                .min(me.budget_to(&from));
            let count = count.min(MAX_BLOCKS as u16);
            let resp = match me.blobs.serve(&id, level, start, count, budget) {
                Some(blocks) => AppMsg::Blocks {
                    req_id,
                    status: BLOCKS_OK,
                    blocks,
                },
                None => AppMsg::Blocks {
                    req_id,
                    status: BLOCKS_NOT_FOUND,
                    blocks: vec![],
                },
            };
            if let Err(e) = me.reply(&from, req_id, &resp, 1) {
                me.log(&format!("could not answer {from}: {e}"));
            }
        });
    }

    /// Answer a `NameGet` from the records this node holds.
    pub(super) fn serve_name(&self, from: Address, msg: AppMsg) {
        let AppMsg::NameGet {
            req_id,
            owner,
            label,
        } = msg
        else {
            return;
        };
        let record = self
            .st
            .lock()
            .unwrap()
            .names
            .get(&(owner, label))
            .filter(|r| r.expires_ms > now_ms())
            .map(NameRecord::encode);
        let _ = self.reply(&from, req_id, &AppMsg::Name { req_id, record }, 1);
    }

    /// Keep `r` if it is signed by its owner and newer than the record held
    /// for that name. Never goes back to an older sequence number.
    fn learn_name(&self, st: &mut State, r: NameRecord) -> bool {
        if !r.verify() {
            return false;
        }
        let key = (r.owner_addr(), r.label.clone());
        if st.names.get(&key).is_some_and(|old| old.seq >= r.seq) {
            return false;
        }
        if !st.names.contains_key(&key) && st.names.len() >= NAMES_MAX {
            // Make room by dropping the record of another owner that expires first.
            let victim = st
                .names
                .iter()
                .filter(|(k, _)| k.0 != self.addr)
                .min_by_key(|(_, r)| r.expires_ms)
                .map(|(k, _)| k.clone());
            match victim {
                Some(k) => {
                    st.names.remove(&k);
                }
                None => return false,
            }
        }
        // The record carries the owner's keys, so the owner can be messaged.
        self.learn(st, r.owner, None);
        st.names.insert(key, r);
        if let Err(e) = save_names(&self.cfg.data_dir, &st.names) {
            self.log(&format!("could not save names: {e}"));
        }
        true
    }

    fn set_progress(&self, id: &Hash, (have, total): (u64, u64)) {
        if let Some(f) = self.st.lock().unwrap().fetches.get_mut(id) {
            f.have = have;
            f.total = total;
        }
    }

    pub(super) fn fetch_running(&self, id: &Hash) -> bool {
        self.st
            .lock()
            .unwrap()
            .fetches
            .get(id)
            .is_some_and(|f| f.running)
    }

    fn fetch_cancelled(&self, id: &Hash) -> bool {
        self.st
            .lock()
            .unwrap()
            .fetches
            .get(id)
            .is_some_and(|f| f.cancel)
    }

    /// Fetch blob `id` from `sources` (and any sources remembered from
    /// earlier attempts) until every block is verified.
    pub(super) async fn fetch_blob(
        self: Arc<Self>,
        id: Hash,
        sources: Vec<Address>,
        name: String,
    ) -> Result<FetchReport> {
        let mut report = FetchReport {
            id: blob::to_hex(&id),
            ..Default::default()
        };
        if let Some(m) = self.blobs.meta(&id).filter(|m| m.complete) {
            report.size = m.size;
            return Ok(report);
        }
        {
            let mut st = self.st.lock().unwrap();
            let f = st.fetches.entry(id).or_default();
            ensure!(!f.running, "blob {} is already being fetched", report.id);
            *f = FetchState {
                running: true,
                ..Default::default()
            };
        }
        let _running = Running(self.clone(), id);
        let res = self.fetch_loop(id, sources, name, &mut report).await;
        let mut st = self.st.lock().unwrap();
        match &res {
            Ok(()) => {
                st.fetches.remove(&id);
            }
            Err(e) => {
                if let Some(f) = st.fetches.get_mut(&id) {
                    f.error = Some(format!("{e:#}"));
                }
            }
        }
        res.map(|()| report)
    }

    async fn fetch_loop(
        self: &Arc<Self>,
        id: Hash,
        sources: Vec<Address>,
        name: String,
        report: &mut FetchReport,
    ) -> Result<()> {
        let hex_id = blob::to_hex(&id);
        let mut part = blob::Partial::open(&self.blobs, id, &sources, &name, now_ms())?;
        let mut srcs: Vec<Source> = Vec::new();
        for a in self.blobs.meta(&id).map(|m| m.sources).unwrap_or_default() {
            if a != self.addr && !srcs.iter().any(|s| s.addr == a) {
                let (cap, rate) = self.path_to(&a);
                srcs.push(Source {
                    addr: a,
                    // Over a radio, start with small answers and grow
                    // them while they get through: a lost answer costs
                    // its whole air time.
                    budget: if rate.is_some() {
                        (2 * MIN_BUDGET).min(cap)
                    } else {
                        cap
                    },
                    cap,
                    rate,
                    srtt: None,
                    // Over a radio, fast growth stops at about two seconds
                    // of air (at 4000 bytes/s); beyond, it is gradual.
                    ssthresh: if rate.is_some() {
                        (4 * MIN_BUDGET).min(cap)
                    } else {
                        cap
                    },
                    streak: 0,
                    inflight: 0,
                    fails: 0,
                    dead: false,
                    not_before: None,
                });
            }
        }
        ensure!(
            !srcs.is_empty(),
            "no node to fetch blob {hex_id} from: name its publisher or a mirror"
        );
        let timeout = (self.cfg.ack_timeout * 2).max(Duration::from_secs(2));
        let stall = (timeout * 8).max(Duration::from_secs(60));
        let mut tasks: JoinSet<Answer> = JoinSet::new();
        let mut outstanding: Vec<[u8; 16]> = Vec::new();
        let mut last_progress = Instant::now();
        let mut since_flush = 0u32;
        self.set_progress(&id, part.progress());

        let res: Result<()> = async {
            while !part.done() {
                if self.fetch_cancelled(&id) {
                    bail!("download of {hex_id} cancelled");
                }
                // Hand out work to sources with room, least failing first.
                while tasks.len() < WINDOW {
                    let now = Instant::now();
                    let Some(si) = (0..srcs.len())
                        .filter(|&i| {
                            let s = &srcs[i];
                            // Over a radio, one answer at a time is
                            // already as fast as the air allows.
                            let window = if s.rate.is_some() { 2 } else { SOURCE_WINDOW };
                            !s.dead
                                && s.inflight < window
                                && s.not_before.map_or(true, |t| t <= now)
                        })
                        .min_by_key(|&i| (srcs[i].fails, srcs[i].inflight))
                    else {
                        break;
                    };
                    let max = (srcs[si].budget / (BLOCK + 2)).clamp(1, MAX_BLOCKS) as u64;
                    let Some((level, start, count)) = part.next_range(max) else {
                        break;
                    };
                    let s = &mut srcs[si];
                    let req_id = rand16();
                    let (tx, rx) = oneshot::channel();
                    self.st.lock().unwrap().waiters.insert(req_id, (s.addr, tx));
                    let msg = AppMsg::BlockGet {
                        req_id,
                        blob: id,
                        level,
                        start,
                        count: count as u16,
                        max_bytes: s.budget as u32,
                    };
                    // On a slow first hop, allow for the air time of this
                    // answer and those queued ahead of it.
                    let air = s.rate.map_or(Duration::ZERO, |r| {
                        let bytes = (s.inflight + 1) * (s.budget + OVERHEAD);
                        Duration::from_secs_f64(bytes as f64 / f64::from(r.max(1)))
                    });
                    // Wait three smoothed answer times (until one is known,
                    // the configured timeout, or 5 s over a radio), plus
                    // the air time.
                    let first = if s.rate.is_some() {
                        timeout.min(Duration::from_secs(5))
                    } else {
                        timeout
                    };
                    let base = s
                        .srtt
                        .map_or(first, |r| (r * 3).clamp(Duration::from_secs(1), timeout));
                    let wait = base + air * 2;
                    report.requests += 1;
                    // This loop asks again itself (and marks the path as
                    // failing), so the generic receipt retry waits longer.
                    let tracked = self.send_tracked_for(&s.addr, req_id, msg, wait * 2);
                    if let Err(e) = tracked {
                        self.st.lock().unwrap().waiters.remove(&req_id);
                        part.give_back(level, start, count);
                        s.fails += 1;
                        s.not_before = Some(now + Duration::from_secs(1));
                        if s.fails >= SOURCE_FAILS {
                            s.dead = true;
                            self.log(&format!("blob {hex_id}: cannot reach {}: {e}", s.addr));
                        }
                        continue;
                    }
                    let sent = Instant::now();
                    s.inflight += 1;
                    outstanding.push(req_id);
                    tasks.spawn(async move {
                        let got = tokio::time::timeout(wait, rx)
                            .await
                            .ok()
                            .and_then(Result::ok);
                        Answer {
                            si,
                            level,
                            start,
                            count,
                            req_id,
                            sent,
                            wait,
                            got,
                        }
                    });
                }
                if tasks.is_empty() {
                    if srcs.iter().all(|s| s.dead) {
                        let tried: Vec<String> = srcs.iter().map(|s| s.addr.to_string()).collect();
                        bail!(
                            "no source could supply blob {hex_id} (tried {})",
                            tried.join(", ")
                        );
                    }
                    if last_progress.elapsed() > stall {
                        bail!("blob {hex_id}: no progress for {}s", stall.as_secs());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
                let Some(Ok(a)) = tasks.join_next().await else {
                    continue;
                };
                outstanding.retain(|r| *r != a.req_id);
                let others_alive = srcs.iter().enumerate().any(|(i, s)| i != a.si && !s.dead);
                let s = &mut srcs[a.si];
                s.inflight -= 1;
                if a.got.is_some() {
                    let rtt = a.sent.elapsed();
                    s.srtt = Some(s.srtt.map_or(rtt, |r| (r * 7 + rtt) / 8));
                }
                match a.got {
                    None => {
                        {
                            let mut st = self.st.lock().unwrap();
                            st.waiters.remove(&a.req_id);
                            // As the receipt retry would: the next hop
                            // used failed this source, so prefer another.
                            if let Some(super::Inflight {
                                dst, peer: Some(p), ..
                            }) = Self::forget(&mut st, &a.req_id)
                            {
                                Self::punish(&mut st, &dst, &p);
                            }
                        }
                        part.give_back(a.level, a.start, a.count);
                        report.timeouts += 1;
                        self.log(&format!(
                            "blob {hex_id}: no answer from {} in {:.1}s (asked for {} bytes)",
                            s.addr,
                            a.wait.as_secs_f64(),
                            s.budget
                        ));
                        s.streak = 0;
                        if s.budget > MIN_BUDGET {
                            // A lossy, slower or smaller link on the way:
                            // smaller answers are likelier to get through.
                            s.budget = (s.budget / 2).max(MIN_BUDGET);
                            s.ssthresh = s.budget;
                        } else {
                            s.fails += 1;
                        }
                        // The only source is kept, however lossy: the
                        // stall limit decides when to give up on it.
                        if s.fails >= SOURCE_FAILS && others_alive && !s.dead {
                            s.dead = true;
                            self.log(&format!("blob {hex_id}: {} stopped answering", s.addr));
                        }
                        if last_progress.elapsed() > stall {
                            bail!("blob {hex_id}: no progress for {}s", stall.as_secs());
                        }
                    }
                    Some(AppMsg::Blocks {
                        status: BLOCKS_OK,
                        blocks,
                        ..
                    }) => match part.accept(a.level, a.start, &blocks) {
                        Ok(n) => {
                            part.give_back(a.level, a.start + n as u64, a.count - n as u64);
                            if n > 0 {
                                s.fails = 0;
                                last_progress = Instant::now();
                                report.blocks += n as u64;
                                if !report.from.contains(&s.addr) {
                                    report.from.push(s.addr);
                                }
                                if n as u64 == a.count {
                                    s.streak += 1;
                                    if s.budget < s.ssthresh {
                                        s.budget = (s.budget * 2).min(s.ssthresh);
                                    } else if s.streak >= 4 {
                                        s.budget = (s.budget + s.budget / 4).min(s.cap);
                                        s.streak = 0;
                                    }
                                }
                            } else {
                                s.fails += 1;
                                s.dead |= s.fails >= SOURCE_FAILS;
                            }
                        }
                        Err(n) => {
                            part.give_back(a.level, a.start + n as u64, a.count - n as u64);
                            report.blocks += n as u64;
                            report.rejected += 1;
                            s.dead = true;
                            self.log(&format!(
                                "blob {hex_id}: rejected a block from {} that does not match \
                                 the hash tree; no longer asking it",
                                s.addr
                            ));
                        }
                    },
                    Some(AppMsg::Blocks {
                        status: BLOCKS_BUSY,
                        ..
                    }) => {
                        part.give_back(a.level, a.start, a.count);
                        s.not_before = Some(Instant::now() + Duration::from_secs(1));
                    }
                    Some(_) => {
                        part.give_back(a.level, a.start, a.count);
                        if !s.dead {
                            s.dead = true;
                            self.log(&format!("blob {hex_id}: {} does not have it", s.addr));
                        }
                    }
                }
                since_flush += 1;
                if since_flush >= 64 {
                    part.flush()?;
                    since_flush = 0;
                }
                self.set_progress(&id, part.progress());
            }
            Ok(())
        }
        .await;

        // Stop waiting for answers no longer needed.
        tasks.abort_all();
        {
            let mut st = self.st.lock().unwrap();
            for r in &outstanding {
                st.waiters.remove(r);
                Self::forget(&mut st, r);
            }
        }
        report.size = part.size().unwrap_or(0);
        match res {
            Ok(()) => {
                part.finish()?;
                self.log(&format!(
                    "blob {hex_id}: complete ({} bytes, {} blocks from {} source(s))",
                    report.size,
                    report.blocks,
                    report.from.len()
                ));
                Ok(())
            }
            Err(e) => {
                if self.fetch_cancelled(&id) {
                    drop(part);
                    let _ = self.blobs.remove(&id);
                } else {
                    let _ = part.flush();
                }
                Err(e)
            }
        }
    }
}

/// Retry a download until it completes or the blob is removed.
async fn keep_fetching(inner: Arc<Inner>, id: Hash, sources: Vec<Address>, name: String) {
    let mut wait = RETRY_MIN;
    loop {
        match inner
            .clone()
            .fetch_blob(id, sources.clone(), name.clone())
            .await
        {
            Ok(_) => return,
            Err(e) => {
                // Another download of it is running, or it was removed.
                if inner.fetch_running(&id) || inner.blobs.meta(&id).is_none() {
                    return;
                }
                inner.log(&format!("{e:#}; trying again in {}s", wait.as_secs()));
            }
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(RETRY_MAX);
        if inner.blobs.meta(&id).is_none() {
            return;
        }
    }
}

impl Node {
    /// Publish a file as a blob. Returns its id and size.
    pub fn blob_add(&self, path: &Path) -> Result<BlobInfo> {
        let m = self.inner.blobs.add_file(path, now_ms())?;
        Ok(self.inner.blob_info(m))
    }

    /// Blobs held, being fetched, or failed, oldest first.
    pub fn blobs(&self) -> Vec<BlobInfo> {
        self.inner
            .blobs
            .list()
            .into_iter()
            .map(|m| self.inner.blob_info(m))
            .collect()
    }

    pub fn blob(&self, id: &Hash) -> Option<BlobInfo> {
        self.inner.blobs.meta(id).map(|m| self.inner.blob_info(m))
    }

    /// Delete a blob, or stop and delete its download. False if not held.
    pub fn blob_remove(&self, id: &Hash) -> Result<bool> {
        {
            let mut st = self.inner.st.lock().unwrap();
            if let Some(f) = st.fetches.get_mut(id).filter(|f| f.running) {
                f.cancel = true;
                return Ok(true);
            }
            st.fetches.remove(id);
        }
        self.inner.blobs.remove(id)
    }

    /// Verify a complete blob and write it to `out` (an absolute path).
    pub fn blob_export(&self, id: &Hash, out: &Path) -> Result<()> {
        blob::check_out(out)?;
        self.inner.blobs.export(id, out)
    }

    /// Fetch a blob from `sources` and wait until it is complete or the
    /// download fails (the verified part is kept, to resume later).
    pub async fn blob_fetch(
        &self,
        id: &Hash,
        sources: &[Address],
        name: &str,
    ) -> Result<FetchReport> {
        self.inner
            .clone()
            .fetch_blob(*id, sources.to_vec(), name.to_string())
            .await
    }

    /// Fetch a blob in the background, retrying until it is complete or
    /// removed. Progress shows in [`Node::blobs`].
    pub fn blob_fetch_background(&self, id: &Hash, sources: &[Address], name: &str) -> Result<()> {
        if self.inner.blobs.meta(id).is_some_and(|m| m.complete) || self.inner.fetch_running(id) {
            return Ok(());
        }
        // Record the sources now, so the download resumes after a restart.
        drop(blob::Partial::open(
            &self.inner.blobs,
            *id,
            sources,
            name,
            now_ms(),
        )?);
        self.spawn(keep_fetching(
            self.inner.clone(),
            *id,
            sources.to_vec(),
            name.to_string(),
        ));
        Ok(())
    }

    /// Restart unfinished downloads (at node start).
    pub(super) fn resume_fetches(&self) {
        for m in self.inner.blobs.list() {
            if m.complete || m.sources.is_empty() {
                continue;
            }
            if let Ok(id) = blob::parse_id(&m.id) {
                self.spawn(keep_fetching(self.inner.clone(), id, vec![], String::new()));
            }
        }
    }

    /// Sign and store a record for `label` under this node's key. It
    /// replaces any earlier record for the label wherever it is seen.
    pub fn name_set(
        &self,
        label: &str,
        target: Target,
        mirrors: Vec<Address>,
        ttl: Duration,
    ) -> Result<NameRecord> {
        ensure!(
            ttl >= Duration::from_secs(60) && ttl <= NAME_TTL_MAX,
            "a name lasts between one minute and one year"
        );
        let now = now_ms();
        let mut st = self.inner.st.lock().unwrap();
        let prev = st
            .names
            .get(&(self.inner.addr, label.to_string()))
            .map_or(0, |r| r.seq);
        let r = NameRecord::sign(
            &self.inner.id,
            label,
            now.max(prev + 1),
            now.saturating_add(ttl.as_millis() as u64),
            target,
            mirrors,
        )?;
        ensure!(
            self.inner.learn_name(&mut st, r.clone()),
            "could not store the record"
        );
        Ok(r)
    }

    /// Name records held: this node's own first, then others seen.
    pub fn names(&self) -> Vec<NameInfo> {
        let st = self.inner.st.lock().unwrap();
        let mut v: Vec<NameInfo> = st
            .names
            .values()
            .map(|r| NameInfo::of(r, self.inner.addr, &st.contacts))
            .collect();
        v.sort_by(|a, b| {
            (!a.mine, &a.owner_contact, a.owner.to_string(), &a.label).cmp(&(
                !b.mine,
                &b.owner_contact,
                b.owner.to_string(),
                &b.label,
            ))
        });
        v
    }

    /// The owner part of a name: `me`, an address, or one of your contacts' names.
    pub fn owner_of(&self, s: &str) -> Result<Address> {
        if s == "me" {
            return Ok(self.inner.addr);
        }
        if let Ok(a) = s.parse::<Address>() {
            return Ok(a);
        }
        let st = self.inner.st.lock().unwrap();
        let hits: Vec<Address> = st
            .contacts
            .iter()
            .filter(|(_, n)| n.as_str() == s)
            .map(|(a, _)| *a)
            .collect();
        match hits[..] {
            [a] => Ok(a),
            [] => bail!("{s:?} is not an address or one of your contacts (see `qxp contacts`)"),
            _ => bail!("more than one contact is called {s:?}"),
        }
    }

    /// Find the newest valid record for `owner`/`label`. Asks the owner,
    /// the nodes in `ask_also` and the mirrors the last known record
    /// lists, keeps the highest sequence number among the answers that
    /// verify, and falls back to the record already held when nobody
    /// answers (so names keep working offline until they expire).
    pub async fn resolve(
        &self,
        owner: &Address,
        label: &str,
        ask_also: &[Address],
        timeout: Duration,
    ) -> Result<NameRecord> {
        names::check_label(label)?;
        let key = (*owner, label.to_string());
        if *owner != self.inner.addr {
            let mut ask = vec![*owner];
            ask.extend_from_slice(ask_also);
            if let Some(r) = self.inner.st.lock().unwrap().names.get(&key) {
                ask.extend(r.mirrors.iter().copied());
            }
            let mut asked: Vec<Address> = Vec::new();
            let mut ids = Vec::new();
            let mut set = JoinSet::new();
            for a in ask {
                if a == self.inner.addr || asked.contains(&a) || !self.knows(&a) {
                    continue;
                }
                asked.push(a);
                let req_id = rand16();
                let (tx, rx) = oneshot::channel();
                self.inner
                    .st
                    .lock()
                    .unwrap()
                    .waiters
                    .insert(req_id, (a, tx));
                let msg = AppMsg::NameGet {
                    req_id,
                    owner: *owner,
                    label: label.to_string(),
                };
                if self.inner.send_tracked(&a, req_id, msg).is_err() {
                    self.inner.st.lock().unwrap().waiters.remove(&req_id);
                    continue;
                }
                ids.push(req_id);
                set.spawn(async move {
                    let got = tokio::time::timeout(timeout, rx)
                        .await
                        .ok()
                        .and_then(Result::ok);
                    (a, got)
                });
            }
            while let Some(Ok((a, got))) = set.join_next().await {
                let Some(AppMsg::Name {
                    record: Some(b), ..
                }) = got
                else {
                    continue;
                };
                let Ok(r) = NameRecord::decode(&b) else {
                    continue;
                };
                if r.owner_addr() != *owner || r.label != label {
                    continue;
                }
                let mut st = self.inner.st.lock().unwrap();
                self.inner.learn_name(&mut st, r);
                if a == *owner {
                    // The owner holds its own newest record.
                    break;
                }
            }
            set.abort_all();
            let mut st = self.inner.st.lock().unwrap();
            for r in &ids {
                st.waiters.remove(r);
                Inner::forget(&mut st, r);
            }
        }
        let st = self.inner.st.lock().unwrap();
        let r = st
            .names
            .get(&key)
            .cloned()
            .with_context(|| format!("no record found for {owner}/{label}"))?;
        ensure!(
            r.expires_ms > now_ms(),
            "the newest record for {owner}/{label} has expired"
        );
        Ok(r)
    }
}
