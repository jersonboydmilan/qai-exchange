//! Signed name records (ROADMAP O12, ADR-0031).
//!
//! A name is `OWNER/LABEL`: a label chosen by the owner, under the owner's
//! key. The owner signs a record that maps the label to a blob (with the
//! nodes that mirror it) or to a node address, with a sequence number and
//! an expiry. Anyone can hold and pass on a record; a reader checks the
//! signature against the owner's key, which the owner's address commits to,
//! keeps the highest sequence number it has seen, and refuses expired ones.
//!
//! Names are not global: two owners can both have `maps/site-3`. A person
//! reaches an owner through their own contact name for it (a petname), so
//! `hq/maps/site-3` means "the label `maps/site-3` signed by the key I call
//! `hq`". This is the SDSI/GNS approach: names are secure and readable, but
//! only relative to someone you already know.

use anyhow::{bail, ensure, Result};

use crate::blob::Hash;
use crate::identity::{Address, Identity, PublicId};
use crate::wire::{R, W};

pub const MAX_LABEL: usize = 64;
pub const MAX_MIRRORS: usize = 8;
/// Longest encoded record.
pub const MAX_RECORD: usize = 512;
const NAME_CTX: &[u8] = b"qxp-name-v1";

const T_BLOB: u8 = 1;
const T_NODE: u8 = 2;

/// What a name points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A blob, by id, with its size so a reader knows what it is getting.
    Blob { id: Hash, size: u64 },
    /// A node address.
    Node(Address),
}

/// A signed statement "`label` under `owner` means `target`, until `expires_ms`".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRecord {
    pub owner: PublicId,
    pub label: String,
    /// Higher replaces lower. Owners use the time in milliseconds.
    pub seq: u64,
    pub expires_ms: u64,
    pub target: Target,
    /// Nodes the owner says hold the blob (hints; blocks are verified anyway).
    pub mirrors: Vec<Address>,
    pub sig: [u8; 64],
}

/// Labels: 1 to 64 of `a-z 0-9 . _ -`, in `/`-separated non-empty parts.
/// Lower case only, so two labels that look the same are the same.
pub fn check_label(label: &str) -> Result<()> {
    ensure!(
        !label.is_empty() && label.len() <= MAX_LABEL,
        "a label has 1 to {MAX_LABEL} characters"
    );
    ensure!(
        label
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-/".contains(&c)),
        "a label uses only a-z, 0-9, '.', '_', '-' and '/': {label:?}"
    );
    ensure!(
        label
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != ".."),
        "empty, '.' or '..' part in label {label:?}"
    );
    Ok(())
}

impl NameRecord {
    fn body(&self, w: &mut W) {
        w.raw(&self.owner.ed)
            .raw(&self.owner.x)
            .b8(self.label.as_bytes())
            .u64(self.seq)
            .u64(self.expires_ms);
        match self.target {
            Target::Blob { id, size } => {
                w.u8(T_BLOB).raw(&id).u64(size);
            }
            Target::Node(a) => {
                w.u8(T_NODE).raw(&a.0);
            }
        }
        w.u8(self.mirrors.len() as u8);
        for m in &self.mirrors {
            w.raw(&m.0);
        }
    }

    fn signed_bytes(&self) -> Vec<u8> {
        let mut w = W::default();
        w.raw(NAME_CTX);
        self.body(&mut w);
        w.0
    }

    /// Make and sign a record.
    pub fn sign(
        me: &Identity,
        label: &str,
        seq: u64,
        expires_ms: u64,
        target: Target,
        mirrors: Vec<Address>,
    ) -> Result<NameRecord> {
        check_label(label)?;
        ensure!(
            mirrors.len() <= MAX_MIRRORS,
            "at most {MAX_MIRRORS} mirrors"
        );
        let mut r = NameRecord {
            owner: me.public(),
            label: label.to_string(),
            seq,
            expires_ms,
            target,
            mirrors,
            sig: [0; 64],
        };
        r.sig = me.sign(&r.signed_bytes());
        Ok(r)
    }

    /// Well formed and signed by its owner.
    pub fn verify(&self) -> bool {
        check_label(&self.label).is_ok()
            && self.mirrors.len() <= MAX_MIRRORS
            && self.owner.verify(&self.signed_bytes(), &self.sig)
    }

    pub fn owner_addr(&self) -> Address {
        self.owner.address()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        self.body(&mut w);
        w.raw(&self.sig);
        w.0
    }

    pub fn decode(b: &[u8]) -> Result<NameRecord> {
        ensure!(b.len() <= MAX_RECORD, "record too long");
        let mut r = R::new(b);
        let owner = PublicId {
            ed: r.arr()?,
            x: r.arr()?,
        };
        let label = std::str::from_utf8(r.b8()?)?.to_string();
        check_label(&label)?;
        let seq = r.u64()?;
        let expires_ms = r.u64()?;
        let target = match r.u8()? {
            T_BLOB => Target::Blob {
                id: r.arr()?,
                size: r.u64()?,
            },
            T_NODE => Target::Node(r.addr()?),
            t => bail!("unknown name target {t}"),
        };
        let n = r.u8()? as usize;
        ensure!(n <= MAX_MIRRORS, "too many mirrors");
        let mirrors = (0..n).map(|_| r.addr()).collect::<Result<Vec<_>>>()?;
        let sig = r.arr()?;
        r.end()?;
        Ok(NameRecord {
            owner,
            label,
            seq,
            expires_ms,
            target,
            mirrors,
            sig,
        })
    }
}

/// Split `OWNER/LABEL` at the first `/`.
pub fn split_name(s: &str) -> Result<(&str, &str)> {
    match s.trim().split_once('/') {
        Some((o, l)) if !o.is_empty() && !l.is_empty() => Ok((o, l)),
        _ => bail!("a name is OWNER/LABEL, e.g. hq/maps/site-3: {s:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let long = "a".repeat(64);
        for ok in ["a", "maps/site-3", "fw/v1.2.0", "x_y", long.as_str()] {
            check_label(ok).unwrap();
        }
        let too_long = "a".repeat(65);
        for bad in [
            "",
            "Maps",
            "a//b",
            "/a",
            "a/",
            "a/../b",
            ".",
            "a b",
            "é",
            too_long.as_str(),
        ] {
            assert!(check_label(bad).is_err(), "{bad:?}");
        }
        assert_eq!(split_name("hq/maps/site").unwrap(), ("hq", "maps/site"));
        assert!(split_name("hq").is_err());
        assert!(split_name("/x").is_err());
    }

    #[test]
    fn sign_verify_roundtrip_and_tamper() {
        let me = Identity::generate();
        let other = Identity::generate();
        let r = NameRecord::sign(
            &me,
            "maps/site-3",
            7,
            1_000,
            Target::Blob {
                id: [5; 32],
                size: 123,
            },
            vec![other.address()],
        )
        .unwrap();
        assert!(r.verify());
        let b = r.encode();
        assert_eq!(NameRecord::decode(&b).unwrap(), r);
        let mut t = b.clone();
        t.push(0);
        assert!(NameRecord::decode(&t).is_err());
        for n in 0..b.len() {
            assert!(NameRecord::decode(&b[..n]).is_err(), "prefix {n}");
        }
        // Every field is covered by the signature.
        let mut x = r.clone();
        x.seq += 1;
        assert!(!x.verify());
        let mut x = r.clone();
        x.label = "maps/site-4".into();
        assert!(!x.verify());
        let mut x = r.clone();
        x.target = Target::Node(other.address());
        assert!(!x.verify());
        let mut x = r.clone();
        x.mirrors.clear();
        assert!(!x.verify());
        let mut x = r.clone();
        x.expires_ms += 1;
        assert!(!x.verify());
        // Someone else's key cannot sign for this owner.
        let mut x = NameRecord::sign(&other, "maps/site-3", 8, 1_000, r.target, vec![]).unwrap();
        x.owner = r.owner;
        assert!(!x.verify());
        // A node target roundtrips too.
        let n = NameRecord::sign(&me, "base", 1, 2, Target::Node(other.address()), vec![]).unwrap();
        assert_eq!(NameRecord::decode(&n.encode()).unwrap(), n);
        assert!(NameRecord::sign(&me, "Bad", 1, 2, n.target, vec![]).is_err());
    }
}
