//! End-to-end sealing of application messages, and the application messages.
//!
//! Sealing: the sender makes a fresh X25519 ephemeral key, agrees a secret
//! with the recipient's static X25519 key, derives a ChaCha20-Poly1305 key
//! with HKDF-SHA256, and encrypts. The packet header (dst, src, id, eph) is
//! bound as associated data. Inside the ciphertext the sender includes its
//! public keys and an Ed25519 signature, so the recipient learns who sent it
//! and relays learn nothing but the header.
//!
//! All primitives come from maintained RustCrypto / dalek crates.

use anyhow::{bail, ensure, Context, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey as XPublic, StaticSecret};
use zeroize::Zeroizing;

use crate::identity::{random_secret, Address, Identity, PublicId};
use crate::wire::{Data, MAX_HOPS, R, W};
use crate::{blob, jobs, names};

const DATA_CTX: &[u8] = b"qxp-data-v0";
const KDF_INFO: &[u8] = b"qxp-e2e-v0";

pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_PATH: usize = 1024;
pub const MAX_BODY: usize = 768 * 1024;

const A_TEXT: u8 = 0x10;
const A_ACK: u8 = 0x11;
const A_GET: u8 = 0x12;
const A_RESP: u8 = 0x13;
const A_BLOCK_GET: u8 = 0x14;
const A_BLOCKS: u8 = 0x15;
const A_NAME_GET: u8 = 0x16;
const A_NAME: u8 = 0x17;
const A_JOB_SUBMIT: u8 = 0x18;
const A_JOB_QUERY: u8 = 0x19;
const A_JOB_STATUS: u8 = 0x1a;

/// Most blocks in one `Blocks` answer.
pub const MAX_BLOCKS: usize = 512;
/// `Blocks` status codes.
pub const BLOCKS_OK: u8 = 0;
pub const BLOCKS_NOT_FOUND: u8 = 1;
pub const BLOCKS_BUSY: u8 = 2;

/// `JobStatus` states.
/// Accepted; waiting for a slot or fetching inputs.
pub const JOB_QUEUED: u8 = 0;
pub const JOB_RUNNING: u8 = 1;
/// Finished; the status carries the signed receipt.
pub const JOB_DONE: u8 = 2;
/// Refused (not allowed, no such service, bad request). Final.
pub const JOB_REJECTED: u8 = 3;
/// The executor holds no such job (it never arrived, or the executor
/// restarted): submit it again.
pub const JOB_UNKNOWN: u8 = 4;
/// The executor has no room now: submit it again later.
pub const JOB_BUSY: u8 = 5;
/// Accepted, but could not be run (inputs unavailable). Final; no receipt.
pub const JOB_FAILED: u8 = 6;

/// Application messages carried inside sealed packets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppMsg {
    /// A text message for the recipient's inbox.
    Text {
        msg_id: [u8; 16],
        time_ms: u64,
        text: String,
    },
    /// Delivery receipt for a `Text`.
    Ack { msg_id: [u8; 16] },
    /// Request a file from the recipient's published site.
    Get { req_id: [u8; 16], path: String },
    /// Response to a `Get`.
    Resp {
        req_id: [u8; 16],
        status: u16,
        ctype: String,
        body: Vec<u8>,
    },
    /// Ask for up to `count` consecutive blocks of a blob's tree level
    /// (`blob::HEAD` for the head), in at most `max_bytes`.
    BlockGet {
        req_id: [u8; 16],
        blob: [u8; 32],
        level: u8,
        start: u64,
        count: u16,
        max_bytes: u32,
    },
    /// Answer to `BlockGet`: the blocks from `start` on, possibly fewer.
    Blocks {
        req_id: [u8; 16],
        status: u8,
        blocks: Vec<Vec<u8>>,
    },
    /// Ask for the newest record of `owner`'s name `label`.
    NameGet {
        req_id: [u8; 16],
        owner: Address,
        label: String,
    },
    /// Answer to `NameGet`: an encoded `names::NameRecord`, if known.
    Name {
        req_id: [u8; 16],
        record: Option<Vec<u8>>,
    },
    /// Ask the recipient to run a job: an encoded, signed `jobs::JobRequest`
    /// and the parameters it commits to.
    JobSubmit {
        req_id: [u8; 16],
        request: Vec<u8>,
        params: Vec<u8>,
    },
    /// Ask for the state of a job submitted earlier.
    JobQuery { req_id: [u8; 16], job_id: [u8; 16] },
    /// Answer to `JobSubmit` or `JobQuery`.
    JobStatus {
        req_id: [u8; 16],
        job_id: [u8; 16],
        state: u8,
        detail: String,
        /// An encoded `jobs::JobReceipt`, once the job is done.
        receipt: Option<Vec<u8>>,
    },
}

impl AppMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        match self {
            AppMsg::Text {
                msg_id,
                time_ms,
                text,
            } => {
                w.u8(A_TEXT).raw(msg_id).u64(*time_ms).b32(text.as_bytes());
            }
            AppMsg::Ack { msg_id } => {
                w.u8(A_ACK).raw(msg_id);
            }
            AppMsg::Get { req_id, path } => {
                w.u8(A_GET).raw(req_id).b16(path.as_bytes());
            }
            AppMsg::Resp {
                req_id,
                status,
                ctype,
                body,
            } => {
                w.u8(A_RESP)
                    .raw(req_id)
                    .u16(*status)
                    .b8(ctype.as_bytes())
                    .b32(body);
            }
            AppMsg::BlockGet {
                req_id,
                blob,
                level,
                start,
                count,
                max_bytes,
            } => {
                w.u8(A_BLOCK_GET)
                    .raw(req_id)
                    .raw(blob)
                    .u8(*level)
                    .u64(*start)
                    .u16(*count)
                    .u32(*max_bytes);
            }
            AppMsg::Blocks {
                req_id,
                status,
                blocks,
            } => {
                w.u8(A_BLOCKS)
                    .raw(req_id)
                    .u8(*status)
                    .u16(blocks.len() as u16);
                for b in blocks {
                    w.b16(b);
                }
            }
            AppMsg::NameGet {
                req_id,
                owner,
                label,
            } => {
                w.u8(A_NAME_GET)
                    .raw(req_id)
                    .raw(&owner.0)
                    .b8(label.as_bytes());
            }
            AppMsg::Name { req_id, record } => {
                w.u8(A_NAME).raw(req_id);
                match record {
                    Some(r) => w.u8(1).b16(r),
                    None => w.u8(0),
                };
            }
            AppMsg::JobSubmit {
                req_id,
                request,
                params,
            } => {
                w.u8(A_JOB_SUBMIT).raw(req_id).b16(request).b32(params);
            }
            AppMsg::JobQuery { req_id, job_id } => {
                w.u8(A_JOB_QUERY).raw(req_id).raw(job_id);
            }
            AppMsg::JobStatus {
                req_id,
                job_id,
                state,
                detail,
                receipt,
            } => {
                let d = &detail.as_bytes()[..detail.len().min(jobs::MAX_DETAIL)];
                w.u8(A_JOB_STATUS).raw(req_id).raw(job_id).u8(*state).b8(d);
                match receipt {
                    Some(r) => w.u8(1).b16(r),
                    None => w.u8(0),
                };
            }
        }
        w.0
    }

    pub fn decode(b: &[u8]) -> Result<AppMsg> {
        let mut r = R::new(b);
        let m = match r.u8()? {
            A_TEXT => AppMsg::Text {
                msg_id: r.arr()?,
                time_ms: r.u64()?,
                text: String::from_utf8(r.b32(MAX_TEXT)?.to_vec())?,
            },
            A_ACK => AppMsg::Ack { msg_id: r.arr()? },
            A_GET => {
                let req_id = r.arr()?;
                let path = r.b16()?;
                ensure!(path.len() <= MAX_PATH, "path too long");
                AppMsg::Get {
                    req_id,
                    path: String::from_utf8(path.to_vec())?,
                }
            }
            A_RESP => AppMsg::Resp {
                req_id: r.arr()?,
                status: r.u16()?,
                ctype: String::from_utf8(r.b8()?.to_vec())?,
                body: r.b32(MAX_BODY)?.to_vec(),
            },
            A_BLOCK_GET => AppMsg::BlockGet {
                req_id: r.arr()?,
                blob: r.arr()?,
                level: r.u8()?,
                start: r.u64()?,
                count: r.u16()?,
                max_bytes: r.u32()?,
            },
            A_BLOCKS => {
                let req_id = r.arr()?;
                let status = r.u8()?;
                let n = r.u16()? as usize;
                ensure!(n <= MAX_BLOCKS, "too many blocks");
                let mut blocks = Vec::with_capacity(n);
                for _ in 0..n {
                    let b = r.b16()?;
                    ensure!(b.len() <= blob::BLOCK, "block too long");
                    blocks.push(b.to_vec());
                }
                AppMsg::Blocks {
                    req_id,
                    status,
                    blocks,
                }
            }
            A_NAME_GET => {
                let req_id = r.arr()?;
                let owner = r.addr()?;
                let label = String::from_utf8(r.b8()?.to_vec())?;
                ensure!(label.len() <= names::MAX_LABEL, "label too long");
                AppMsg::NameGet {
                    req_id,
                    owner,
                    label,
                }
            }
            A_NAME => {
                let req_id = r.arr()?;
                let record = match r.u8()? {
                    0 => None,
                    1 => {
                        let b = r.b16()?;
                        ensure!(b.len() <= names::MAX_RECORD, "record too long");
                        Some(b.to_vec())
                    }
                    f => bail!("bad record flag {f}"),
                };
                AppMsg::Name { req_id, record }
            }
            A_JOB_SUBMIT => {
                let req_id = r.arr()?;
                let request = r.b16()?;
                ensure!(request.len() <= jobs::MAX_REQUEST, "job request too long");
                AppMsg::JobSubmit {
                    req_id,
                    request: request.to_vec(),
                    params: r.b32(jobs::MAX_PARAMS)?.to_vec(),
                }
            }
            A_JOB_QUERY => AppMsg::JobQuery {
                req_id: r.arr()?,
                job_id: r.arr()?,
            },
            A_JOB_STATUS => {
                let req_id = r.arr()?;
                let job_id = r.arr()?;
                let state = r.u8()?;
                let detail = String::from_utf8_lossy(r.b8()?).into_owned();
                let receipt = match r.u8()? {
                    0 => None,
                    1 => {
                        let b = r.b16()?;
                        ensure!(b.len() <= jobs::MAX_RECEIPT, "receipt too long");
                        Some(b.to_vec())
                    }
                    f => bail!("bad receipt flag {f}"),
                };
                AppMsg::JobStatus {
                    req_id,
                    job_id,
                    state,
                    detail,
                    receipt,
                }
            }
            t => bail!("unknown app message {t:#x}"),
        };
        r.end()?;
        Ok(m)
    }
}

fn derive_key(shared: &[u8; 32], eph: &[u8; 32], recipient_x: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(eph);
    salt[32..].copy_from_slice(recipient_x);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared);
    let mut k = Zeroizing::new([0u8; 32]);
    hk.expand(KDF_INFO, k.as_mut())
        .expect("32 bytes is a valid HKDF output length");
    k
}

fn signed_bytes(
    dst: &Address,
    src: &Address,
    id: &[u8; 16],
    eph: &[u8; 32],
    app: &[u8],
) -> Vec<u8> {
    let mut w = W::default();
    w.raw(DATA_CTX)
        .raw(&dst.0)
        .raw(&src.0)
        .raw(id)
        .raw(eph)
        .raw(app);
    w.0
}

/// Seal `msg` from `me` to `to`. A fresh ephemeral key is used per packet,
/// so the fixed AEAD nonce is never reused under one key.
pub fn seal(me: &Identity, to: &PublicId, id: [u8; 16], msg: &AppMsg) -> Result<Data> {
    let dst = to.address();
    let src = me.address();
    // Used for this one packet only, then dropped (and zeroized).
    let eph_secret = StaticSecret::from(*random_secret());
    let eph = XPublic::from(&eph_secret).to_bytes();
    let shared = eph_secret.diffie_hellman(&XPublic::from(to.x));
    ensure!(shared.was_contributory(), "recipient key is low-order");
    let key = derive_key(shared.as_bytes(), &eph, &to.x);

    let app = msg.encode();
    let me_pub = me.public();
    let sig = me.sign(&signed_bytes(&dst, &src, &id, &eph, &app));
    let mut pt = W::default();
    pt.raw(&me_pub.ed).raw(&me_pub.x).raw(&sig).raw(&app);

    let aead = ChaCha20Poly1305::new(Key::from_slice(key.as_ref()));
    let ct = aead
        .encrypt(
            Nonce::from_slice(&[0u8; 12]),
            Payload {
                msg: &pt.0,
                aad: &Data::aad(&dst, &src, &id, &eph),
            },
        )
        .map_err(|_| anyhow::anyhow!("encryption failed"))?;
    Ok(Data {
        dst,
        src,
        id,
        ttl: MAX_HOPS,
        eph,
        ct,
    })
}

/// Open a packet addressed to `me`. Returns the authenticated sender and message.
pub fn open(me: &Identity, d: &Data) -> Result<(PublicId, AppMsg)> {
    ensure!(d.dst == me.address(), "not addressed to me");
    let shared = me.x_secret().diffie_hellman(&XPublic::from(d.eph));
    ensure!(shared.was_contributory(), "ephemeral key is low-order");
    let key = derive_key(shared.as_bytes(), &d.eph, &me.public().x);
    let aead = ChaCha20Poly1305::new(Key::from_slice(key.as_ref()));
    let pt = aead
        .decrypt(
            Nonce::from_slice(&[0u8; 12]),
            Payload {
                msg: &d.ct,
                aad: &Data::aad(&d.dst, &d.src, &d.id, &d.eph),
            },
        )
        .map_err(|_| anyhow::anyhow!("decryption failed"))?;
    let mut r = R::new(&pt);
    let sender = PublicId {
        ed: r.arr()?,
        x: r.arr()?,
    };
    let sig: [u8; 64] = r.arr()?;
    let app = r.take(pt.len() - 128)?;
    ensure!(
        sender.address() == d.src,
        "sender keys do not match source address"
    );
    ensure!(
        sender.verify(&signed_bytes(&d.dst, &d.src, &d.id, &d.eph, app), &sig),
        "bad sender signature"
    );
    let msg = AppMsg::decode(app).context("decoding app message")?;
    Ok((sender, msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> AppMsg {
        AppMsg::Text {
            msg_id: [1; 16],
            time_ms: 42,
            text: "hi bob".into(),
        }
    }

    #[test]
    fn seal_open() {
        let (a, b) = (Identity::generate(), Identity::generate());
        let d = seal(&a, &b.public(), [9; 16], &text()).unwrap();
        let (who, m) = open(&b, &d).unwrap();
        assert_eq!(who, a.public());
        assert_eq!(m, text());
        // The plaintext does not appear in the ciphertext.
        assert!(!d.ct.windows(6).any(|w| w == b"hi bob"));
    }

    #[test]
    fn wrong_recipient_cannot_open() {
        let (a, b, c) = (
            Identity::generate(),
            Identity::generate(),
            Identity::generate(),
        );
        let mut d = seal(&a, &b.public(), [9; 16], &text()).unwrap();
        assert!(open(&c, &d).is_err());
        d.dst = c.address(); // re-address: AAD mismatch
        assert!(open(&c, &d).is_err());
    }

    #[test]
    fn tampering_rejected() {
        let (a, b) = (Identity::generate(), Identity::generate());
        let d = seal(&a, &b.public(), [9; 16], &text()).unwrap();
        let mut t = d.clone();
        t.ct[0] ^= 1;
        assert!(open(&b, &t).is_err());
        let mut t = d.clone();
        t.id[0] ^= 1;
        assert!(open(&b, &t).is_err());
        let mut t = d.clone();
        t.src = Address([0; 16]);
        assert!(open(&b, &t).is_err());
        // TTL is mutable by relays and not authenticated.
        let mut t = d;
        t.ttl = 1;
        assert!(open(&b, &t).is_ok());
    }

    #[test]
    fn spoofed_sender_rejected() {
        // Mallory seals to Bob but claims Alice's address as src.
        let (alice, bob, mallory) = (
            Identity::generate(),
            Identity::generate(),
            Identity::generate(),
        );
        let mut d = seal(&mallory, &bob.public(), [9; 16], &text()).unwrap();
        d.src = alice.address();
        assert!(open(&bob, &d).is_err());
    }

    #[test]
    fn app_roundtrip() {
        for m in [
            text(),
            AppMsg::Ack { msg_id: [2; 16] },
            AppMsg::Get {
                req_id: [3; 16],
                path: "/index.html".into(),
            },
            AppMsg::Resp {
                req_id: [4; 16],
                status: 200,
                ctype: "text/html".into(),
                body: b"<h1>x</h1>".to_vec(),
            },
            AppMsg::BlockGet {
                req_id: [5; 16],
                blob: [6; 32],
                level: 255,
                start: 1 << 40,
                count: 64,
                max_bytes: 1 << 18,
            },
            AppMsg::Blocks {
                req_id: [7; 16],
                status: BLOCKS_OK,
                blocks: vec![vec![1; 2048], vec![], vec![2; 40]],
            },
            AppMsg::Blocks {
                req_id: [7; 16],
                status: BLOCKS_NOT_FOUND,
                blocks: vec![],
            },
            AppMsg::NameGet {
                req_id: [8; 16],
                owner: Address([9; 16]),
                label: "maps/site-3".into(),
            },
            AppMsg::Name {
                req_id: [10; 16],
                record: Some(vec![1, 2, 3]),
            },
            AppMsg::Name {
                req_id: [10; 16],
                record: None,
            },
            AppMsg::JobSubmit {
                req_id: [11; 16],
                request: vec![3; 300],
                params: b"goal 3 4".to_vec(),
            },
            AppMsg::JobQuery {
                req_id: [12; 16],
                job_id: [13; 16],
            },
            AppMsg::JobStatus {
                req_id: [14; 16],
                job_id: [13; 16],
                state: JOB_DONE,
                detail: String::new(),
                receipt: Some(vec![4; 250]),
            },
            AppMsg::JobStatus {
                req_id: [14; 16],
                job_id: [13; 16],
                state: JOB_REJECTED,
                detail: "no such service".into(),
                receipt: None,
            },
        ] {
            let b = m.encode();
            assert_eq!(AppMsg::decode(&b).unwrap(), m);
            let mut t = b.clone();
            t.push(0);
            assert!(AppMsg::decode(&t).is_err(), "trailing byte: {m:?}");
            for n in 0..b.len() {
                assert!(AppMsg::decode(&b[..n]).is_err(), "prefix {n} of {m:?}");
            }
        }
        // Oversized blocks and a bad record flag are refused.
        let mut w = W::default();
        w.u8(A_BLOCKS).raw(&[0; 16]).u8(0).u16(1).b16(&[0; 2049]);
        assert!(AppMsg::decode(&w.0).is_err());
        let mut w = W::default();
        w.u8(A_NAME).raw(&[0; 16]).u8(2);
        assert!(AppMsg::decode(&w.0).is_err());
    }
}
