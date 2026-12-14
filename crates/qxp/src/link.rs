//! Encrypted, mutually authenticated links.
//!
//! 1. Noise `NN_25519_ChaChaPoly_BLAKE2s` handshake (via the `snow` crate):
//!    fresh ephemeral keys on both sides, so every link has its own keys
//!    and forward secrecy. Prologue binds the protocol version.
//! 2. Inside the encrypted channel each side sends its identity and an
//!    Ed25519 signature over `LINK_CTX || role || handshake_hash`
//!    (SIGMA-style channel binding). A man in the middle has two different
//!    handshake hashes and cannot produce either signature. The role byte
//!    stops a signature being reflected back.
//! 3. After that, all frames travel as encrypted records:
//!    `u16 length || ChaCha20-Poly1305 ciphertext`, with an implicit
//!    per-direction counter as nonce. Reordered, replayed, dropped or
//!    altered records fail authentication and close the link.
//!
//! A passive observer of a link sees only record sizes and timing: no
//! addresses, identities, announces or payload headers.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, ensure, Result};
use snow::{Builder, StatelessTransportState};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;

use crate::identity::{Identity, PublicId};
use crate::wire::{Frame, LINK_CTX, MAX_FRAME};

pub(crate) const NOISE: &str = "Noise_NN_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"qxp-link-v1";
const MAX_RECORD: usize = 65535;
const TAG: usize = 16;
const MAX_PLAIN: usize = MAX_RECORD - TAG;

/// Receiving half of an established link.
pub struct SecureRead {
    rd: OwnedReadHalf,
    ts: Arc<StatelessTransportState>,
    nonce: u64,
    buf: Vec<u8>,
    scratch: Vec<u8>,
}

/// Sending half of an established link.
pub struct SecureWrite {
    wr: OwnedWriteHalf,
    ts: Arc<StatelessTransportState>,
    nonce: u64,
    scratch: Vec<u8>,
}

/// Result of a successful handshake.
pub struct Established {
    pub read: SecureRead,
    pub write: SecureWrite,
    pub peer: PublicId,
    pub peer_listen_port: u16,
}

async fn read_record(rd: &mut OwnedReadHalf, out: &mut Vec<u8>) -> Result<()> {
    let len = rd.read_u16().await? as usize;
    ensure!(len >= TAG, "record too short");
    out.resize(len, 0);
    rd.read_exact(out).await?;
    Ok(())
}

async fn write_record(wr: &mut OwnedWriteHalf, rec: &[u8]) -> Result<()> {
    let mut b = Vec::with_capacity(rec.len() + 2);
    b.extend_from_slice(&(rec.len() as u16).to_be_bytes());
    b.extend_from_slice(rec);
    wr.write_all(&b).await?;
    Ok(())
}

impl SecureWrite {
    /// Encrypt and send one frame (`u32 length || frame` is added here).
    pub async fn send(&mut self, frame: &[u8]) -> Result<()> {
        ensure!(frame.len() <= MAX_FRAME, "frame too large");
        let mut plain = Vec::with_capacity(frame.len() + 4);
        plain.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        plain.extend_from_slice(frame);
        let mut out = Vec::with_capacity(plain.len() + 64);
        for chunk in plain.chunks(MAX_PLAIN) {
            self.scratch.resize(chunk.len() + TAG, 0);
            let n = self
                .ts
                .write_message(self.nonce, chunk, &mut self.scratch)
                .map_err(|e| anyhow!("encrypt: {e}"))?;
            self.nonce += 1;
            out.extend_from_slice(&(n as u16).to_be_bytes());
            out.extend_from_slice(&self.scratch[..n]);
        }
        self.wr.write_all(&out).await?;
        Ok(())
    }
}

impl SecureRead {
    /// Receive and decode the next frame. Any authentication failure is an error.
    pub async fn recv(&mut self) -> Result<(Frame, usize)> {
        loop {
            if self.buf.len() >= 4 {
                let len = u32::from_be_bytes(self.buf[..4].try_into().unwrap()) as usize;
                ensure!(len <= MAX_FRAME, "frame too large: {len}");
                if self.buf.len() >= 4 + len {
                    let f = Frame::decode(&self.buf[4..4 + len]);
                    self.buf.drain(..4 + len);
                    return Ok((f?, len));
                }
            }
            read_record(&mut self.rd, &mut self.scratch).await?;
            let mut plain = vec![0u8; self.scratch.len()];
            let n = self
                .ts
                .read_message(self.nonce, &self.scratch, &mut plain)
                .map_err(|_| anyhow!("record failed authentication"))?;
            self.nonce += 1;
            self.buf.extend_from_slice(&plain[..n]);
        }
    }
}

pub(crate) fn auth_bytes(role: u8, h: &[u8]) -> Vec<u8> {
    let mut m = LINK_CTX.to_vec();
    m.push(role);
    m.extend_from_slice(h);
    m
}

/// Run the link handshake over `stream` and authenticate the peer.
pub async fn handshake(
    stream: TcpStream,
    me: &Identity,
    listen_port: u16,
    initiator: bool,
    timeout: Duration,
) -> Result<Established> {
    tokio::time::timeout(
        timeout,
        handshake_inner(stream, me, me.public(), listen_port, initiator),
    )
    .await
    .map_err(|_| anyhow!("handshake timeout"))?
}

/// `claim` is the identity announced to the peer; it differs from `me` only
/// in tests that model an impersonator.
async fn handshake_inner(
    stream: TcpStream,
    me: &Identity,
    claim: PublicId,
    listen_port: u16,
    initiator: bool,
) -> Result<Established> {
    let _ = stream.set_nodelay(true);
    let (mut rd, mut wr) = stream.into_split();
    let params = NOISE.parse().map_err(|e| anyhow!("noise params: {e:?}"))?;
    let b = Builder::new(params)
        .prologue(PROLOGUE)
        .map_err(|e| anyhow!("{e}"))?;
    let mut hs = if initiator {
        b.build_initiator()
    } else {
        b.build_responder()
    }
    .map_err(|e| anyhow!("{e}"))?;
    let mut msg = vec![0u8; MAX_RECORD];
    let mut payload = vec![0u8; MAX_RECORD];
    let mut rec = Vec::new();
    if initiator {
        let n = hs
            .write_message(&[], &mut msg)
            .map_err(|e| anyhow!("{e}"))?;
        write_record(&mut wr, &msg[..n]).await?;
        read_record2(&mut rd, &mut rec).await?;
        hs.read_message(&rec, &mut payload)
            .map_err(|_| anyhow!("handshake failed"))?;
    } else {
        read_record2(&mut rd, &mut rec).await?;
        hs.read_message(&rec, &mut payload)
            .map_err(|_| anyhow!("handshake failed"))?;
        let n = hs
            .write_message(&[], &mut msg)
            .map_err(|e| anyhow!("{e}"))?;
        write_record(&mut wr, &msg[..n]).await?;
    }
    ensure!(hs.is_handshake_finished(), "handshake incomplete");
    let h = hs.get_handshake_hash().to_vec();
    let ts = Arc::new(
        hs.into_stateless_transport_mode()
            .map_err(|e| anyhow!("{e}"))?,
    );

    let mut write = SecureWrite {
        wr,
        ts: ts.clone(),
        nonce: 0,
        scratch: Vec::new(),
    };
    let mut read = SecureRead {
        rd,
        ts,
        nonce: 0,
        buf: Vec::new(),
        scratch: Vec::new(),
    };

    let (my_role, peer_role) = if initiator {
        (b'I', b'R')
    } else {
        (b'R', b'I')
    };
    write
        .send(
            &Frame::Hello {
                id: claim,
                listen_port,
            }
            .encode(),
        )
        .await?;
    write
        .send(
            &Frame::Auth {
                sig: me.sign(&auth_bytes(my_role, &h)),
            }
            .encode(),
        )
        .await?;

    let (
        Frame::Hello {
            id: peer,
            listen_port: peer_listen_port,
        },
        _,
    ) = read.recv().await?
    else {
        bail!("expected HELLO");
    };
    let (Frame::Auth { sig }, _) = read.recv().await? else {
        bail!("expected AUTH");
    };
    ensure!(
        peer.verify(&auth_bytes(peer_role, &h), &sig),
        "peer failed identity proof"
    );
    ensure!(peer.address() != me.address(), "connected to self");
    Ok(Established {
        read,
        write,
        peer,
        peer_listen_port,
    })
}

/// Handshake records are tiny; refuse anything large before the peer is authenticated.
async fn read_record2(rd: &mut OwnedReadHalf, out: &mut Vec<u8>) -> Result<()> {
    let len = rd.read_u16().await? as usize;
    ensure!((32..=256).contains(&len), "bad handshake record");
    out.resize(len, 0);
    rd.read_exact(out).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap());
        let (a, b) = tokio::join!(a, l.accept());
        (a.unwrap(), b.unwrap().0)
    }

    #[tokio::test]
    async fn handshake_and_frames() {
        let (s1, s2) = pair().await;
        let (i1, i2) = (Identity::generate(), Identity::generate());
        let t = Duration::from_secs(5);
        let (a, b) = tokio::join!(
            handshake(s1, &i1, 1, true, t),
            handshake(s2, &i2, 2, false, t)
        );
        let (mut a, mut b) = (a.unwrap(), b.unwrap());
        assert_eq!(a.peer, i2.public());
        assert_eq!(b.peer, i1.public());
        assert_eq!((a.peer_listen_port, b.peer_listen_port), (2, 1));
        // A frame larger than one record crosses intact.
        let big = Frame::Auth { sig: [7; 64] };
        a.write.send(&big.encode()).await.unwrap();
        assert_eq!(b.read.recv().await.unwrap().0, big);
        let d = crate::wire::Data {
            dst: crate::identity::Address([1; 16]),
            src: crate::identity::Address([2; 16]),
            id: [3; 16],
            ttl: 4,
            eph: [5; 32],
            ct: vec![9; 300_000],
        };
        b.write
            .send(&Frame::Data(d.clone()).encode())
            .await
            .unwrap();
        assert_eq!(a.read.recv().await.unwrap().0, Frame::Data(d));
    }

    #[tokio::test]
    async fn impersonation_rejected() {
        // Mallory claims Alice's identity but can only sign with her own key.
        let (s1, s2) = pair().await;
        let (alice, mallory, bob) = (
            Identity::generate(),
            Identity::generate(),
            Identity::generate(),
        );
        let t = Duration::from_secs(5);
        let fake = tokio::time::timeout(t, handshake_inner(s1, &mallory, alice.public(), 1, true));
        let (_, b) = tokio::join!(fake, handshake(s2, &bob, 2, false, t));
        assert!(b.is_err(), "bob must reject a forged identity");
    }
}
