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

const DATA_CTX: &[u8] = b"qxp-data-v0";
const KDF_INFO: &[u8] = b"qxp-e2e-v0";

pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_PATH: usize = 1024;
pub const MAX_BODY: usize = 768 * 1024;

const A_TEXT: u8 = 0x10;
const A_ACK: u8 = 0x11;
const A_GET: u8 = 0x12;
const A_RESP: u8 = 0x13;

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
        ] {
            assert_eq!(AppMsg::decode(&m.encode()).unwrap(), m);
        }
    }
}
