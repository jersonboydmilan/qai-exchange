//! QXP overlay wire format v0.
//!
//! Every field has one encoding (fixed-width big-endian integers, explicit
//! length prefixes, no optional fields), so a byte string decodes to at most
//! one value and re-encodes to the same bytes. Decoders reject trailing
//! bytes and over-long fields.
//!
//! Link framing: `u32 length || frame`, with `length <= MAX_FRAME`.

use anyhow::{bail, ensure, Result};

use crate::identity::{Address, PublicId, ADDR_LEN};

pub const MAX_FRAME: usize = 1024 * 1024;
pub const MAX_NAME: usize = 32;
pub const MAX_HOPS: u8 = 16;

pub const T_HELLO: u8 = 0x01;
pub const T_AUTH: u8 = 0x02;
pub const T_ANNOUNCE: u8 = 0x03;
pub const T_DATA: u8 = 0x04;

pub const ANNOUNCE_CTX: &[u8] = b"qxp-announce-v0";
pub const LINK_CTX: &[u8] = b"qxp-link-v0";

/// Byte writer.
#[derive(Default)]
pub struct W(pub Vec<u8>);

impl W {
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend_from_slice(b);
        self
    }
    /// u8-length-prefixed bytes.
    pub fn b8(&mut self, b: &[u8]) -> &mut Self {
        assert!(b.len() <= u8::MAX as usize);
        self.u8(b.len() as u8).raw(b)
    }
    /// u16-length-prefixed bytes.
    pub fn b16(&mut self, b: &[u8]) -> &mut Self {
        assert!(b.len() <= u16::MAX as usize);
        self.u16(b.len() as u16).raw(b)
    }
    /// u32-length-prefixed bytes.
    pub fn b32(&mut self, b: &[u8]) -> &mut Self {
        assert!(b.len() <= u32::MAX as usize);
        self.u32(b.len() as u32).raw(b)
    }
}

/// Byte reader with bounds checks.
pub struct R<'a> {
    b: &'a [u8],
}

impl<'a> R<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        R { b }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.b.len() >= n, "truncated");
        let (h, t) = self.b.split_at(n);
        self.b = t;
        Ok(h)
    }
    pub fn arr<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.arr()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.arr()?))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.arr()?))
    }
    pub fn b8(&mut self) -> Result<&'a [u8]> {
        let n = self.u8()? as usize;
        self.take(n)
    }
    pub fn b16(&mut self) -> Result<&'a [u8]> {
        let n = self.u16()? as usize;
        self.take(n)
    }
    pub fn b32(&mut self, max: usize) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        ensure!(n <= max, "field too long");
        self.take(n)
    }
    pub fn addr(&mut self) -> Result<Address> {
        Ok(Address(self.arr::<ADDR_LEN>()?))
    }
    pub fn end(&self) -> Result<()> {
        ensure!(self.b.is_empty(), "trailing bytes");
        Ok(())
    }
}

/// Link-level frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    /// First message on a link: who I claim to be, plus a fresh nonce.
    Hello {
        id: PublicId,
        nonce: [u8; 32],
        listen_port: u16,
    },
    /// Proof of key possession: signature over `LINK_CTX || peer_nonce || own_nonce`.
    Auth {
        sig: [u8; 64],
    },
    Announce(Announce),
    Data(Data),
}

/// A signed, flooded statement "node `id` is reachable; this is sequence `seq`".
/// `hops` is not signed: relays increment it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announce {
    pub id: PublicId,
    pub seq: u64,
    pub name: String,
    pub hops: u8,
    pub sig: [u8; 64],
}

impl Announce {
    pub fn signed_bytes(id: &PublicId, seq: u64, name: &str) -> Vec<u8> {
        let mut w = W::default();
        w.raw(ANNOUNCE_CTX)
            .raw(&id.ed)
            .raw(&id.x)
            .u64(seq)
            .b8(name.as_bytes());
        w.0
    }
    pub fn verify(&self) -> bool {
        self.name.len() <= MAX_NAME
            && self.id.verify(
                &Self::signed_bytes(&self.id, self.seq, &self.name),
                &self.sig,
            )
    }
}

/// An end-to-end encrypted packet routed hop by hop toward `dst`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub dst: Address,
    pub src: Address,
    pub id: [u8; 16],
    pub ttl: u8,
    pub eph: [u8; 32],
    pub ct: Vec<u8>,
}

impl Data {
    /// Header bytes bound into the AEAD as associated data (everything but `ttl`).
    pub fn aad(dst: &Address, src: &Address, id: &[u8; 16], eph: &[u8; 32]) -> Vec<u8> {
        let mut w = W::default();
        w.raw(&dst.0).raw(&src.0).raw(id).raw(eph);
        w.0
    }
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        match self {
            Frame::Hello {
                id,
                nonce,
                listen_port,
            } => {
                w.u8(T_HELLO)
                    .raw(&id.ed)
                    .raw(&id.x)
                    .raw(nonce)
                    .u16(*listen_port);
            }
            Frame::Auth { sig } => {
                w.u8(T_AUTH).raw(sig);
            }
            Frame::Announce(a) => {
                w.u8(T_ANNOUNCE)
                    .raw(&a.id.ed)
                    .raw(&a.id.x)
                    .u64(a.seq)
                    .b8(a.name.as_bytes())
                    .u8(a.hops)
                    .raw(&a.sig);
            }
            Frame::Data(d) => {
                w.u8(T_DATA)
                    .raw(&d.dst.0)
                    .raw(&d.src.0)
                    .raw(&d.id)
                    .u8(d.ttl)
                    .raw(&d.eph)
                    .b32(&d.ct);
            }
        }
        w.0
    }

    pub fn decode(b: &[u8]) -> Result<Frame> {
        ensure!(b.len() <= MAX_FRAME, "frame too large");
        let mut r = R::new(b);
        let f = match r.u8()? {
            T_HELLO => Frame::Hello {
                id: PublicId {
                    ed: r.arr()?,
                    x: r.arr()?,
                },
                nonce: r.arr()?,
                listen_port: r.u16()?,
            },
            T_AUTH => Frame::Auth { sig: r.arr()? },
            T_ANNOUNCE => {
                let id = PublicId {
                    ed: r.arr()?,
                    x: r.arr()?,
                };
                let seq = r.u64()?;
                let name = r.b8()?;
                ensure!(name.len() <= MAX_NAME, "name too long");
                let name = std::str::from_utf8(name)?.to_string();
                Frame::Announce(Announce {
                    id,
                    seq,
                    name,
                    hops: r.u8()?,
                    sig: r.arr()?,
                })
            }
            T_DATA => Frame::Data(Data {
                dst: r.addr()?,
                src: r.addr()?,
                id: r.arr()?,
                ttl: r.u8()?,
                eph: r.arr()?,
                ct: r.b32(MAX_FRAME)?.to_vec(),
            }),
            t => bail!("unknown frame type {t:#x}"),
        };
        r.end()?;
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Identity;

    fn roundtrip(f: Frame) {
        let b = f.encode();
        assert_eq!(Frame::decode(&b).unwrap(), f);
        // Trailing byte rejected.
        let mut t = b.clone();
        t.push(0);
        assert!(Frame::decode(&t).is_err());
        // Every strict prefix rejected.
        for n in 0..b.len() {
            assert!(Frame::decode(&b[..n]).is_err(), "prefix {n} accepted");
        }
    }

    #[test]
    fn frames_roundtrip() {
        let id = Identity::generate();
        roundtrip(Frame::Hello {
            id: id.public(),
            nonce: [7; 32],
            listen_port: 4242,
        });
        roundtrip(Frame::Auth { sig: [9; 64] });
        let sig = id.sign(&Announce::signed_bytes(&id.public(), 5, "alice"));
        roundtrip(Frame::Announce(Announce {
            id: id.public(),
            seq: 5,
            name: "alice".into(),
            hops: 2,
            sig,
        }));
        roundtrip(Frame::Data(Data {
            dst: Address([1; 16]),
            src: Address([2; 16]),
            id: [3; 16],
            ttl: 9,
            eph: [4; 32],
            ct: vec![5; 100],
        }));
    }

    #[test]
    fn announce_signature() {
        let id = Identity::generate();
        let sig = id.sign(&Announce::signed_bytes(&id.public(), 5, "alice"));
        let mut a = Announce {
            id: id.public(),
            seq: 5,
            name: "alice".into(),
            hops: 0,
            sig,
        };
        assert!(a.verify());
        a.hops = 7; // hops are not signed
        assert!(a.verify());
        a.seq = 6;
        assert!(!a.verify());
        a.seq = 5;
        a.name = "mallory".into();
        assert!(!a.verify());
    }

    #[test]
    fn unknown_type_rejected() {
        assert!(Frame::decode(&[0x7f]).is_err());
        assert!(Frame::decode(&[]).is_err());
    }
}
