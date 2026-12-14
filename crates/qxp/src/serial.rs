//! Links over byte streams that can lose, corrupt or delay bytes: serial
//! ports, USB serial adapters, radio modems in transparent mode (drone
//! telemetry radios, LoRa UART modules) and Bluetooth serial (SPP). See
//! ADR-0030.
//!
//! TCP links (`link.rs`) assume a reliable stream: one lost byte breaks the
//! record counter and closes the link. Here every record stands alone:
//!
//! * Framing: each message is COBS-encoded between two zero bytes. A zero
//!   before the message flushes line noise and the tail of a message cut
//!   short by a gap, so only the damaged message is lost.
//! * Handshake: Noise `NN_25519_ChaChaPoly_BLAKE2s` with its own prologue
//!   (`qxp-serial-v1`). `H` carries the initiator's ephemeral key, `h` the
//!   reply; both are tagged with a random 8-byte session id. Lost handshake
//!   messages are simply retried by the node.
//! * Records: `R || sid || nonce (u64 BE) || ciphertext`. The nonce is
//!   explicit, so a lost record costs only itself. A 64-record sliding
//!   window rejects replays; a record is only accepted after it decrypts,
//!   so forged nonces cannot move the window.
//!
//! Identity is proven inside the session exactly as on TCP links: `Hello`
//! and an Ed25519 signature over `LINK_CTX || role || handshake hash`.

use anyhow::{anyhow, ensure, Result};
use rand::RngCore;
use snow::{Builder, HandshakeState, StatelessTransportState};

use crate::link::NOISE;

const PROLOGUE: &[u8] = b"qxp-serial-v1";
const TAG: usize = 16;
/// Largest frame sent over a serial link. Bigger frames (large site files)
/// are not carried; senders retry over other paths.
pub const MAX_SERIAL_FRAME: usize = 65_000;
/// Largest encoded message the deframer buffers before giving up on it.
const MAX_WIRE: usize = MAX_SERIAL_FRAME + MAX_SERIAL_FRAME / 254 + 64;
const K_INIT: u8 = b'H';
const K_REPLY: u8 = b'h';
const K_RECORD: u8 = b'R';
/// Noise NN message sizes: `e` (32) and `e, ee` plus an empty payload tag.
const INIT_LEN: usize = 32;
const REPLY_LEN: usize = 48;

pub type Sid = [u8; 8];

/// Baud rate used when a serial spec names none.
pub const DEFAULT_BAUD: u32 = 115_200;

/// A serial port to run a link over: `PATH[:BAUD][,rate=BYTES_PER_SEC]`,
/// for example `/dev/ttyUSB0:57600` or `COM3:9600,rate=300`.
///
/// `rate` is the most bytes per second the node sends. It defaults to
/// `baud / 10` (8N1 framing). Set it lower when the radio's air rate is
/// below its serial rate, as with most LoRa modules, or the modem's buffer
/// overflows and drops data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SerialSpec {
    pub path: String,
    pub baud: u32,
    pub rate: u32,
}

impl SerialSpec {
    pub fn parse(s: &str) -> Result<SerialSpec> {
        let mut parts = s.split(',');
        let head = parts.next().unwrap_or("").trim();
        let (path, baud) = match head.rsplit_once(':') {
            Some((p, b)) if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) => (
                p,
                b.parse::<u32>()
                    .map_err(|_| anyhow!("bad baud rate in {s:?}"))?,
            ),
            _ => (head, DEFAULT_BAUD),
        };
        ensure!(!path.is_empty(), "no serial port path in {s:?}");
        ensure!(
            (300..=4_000_000).contains(&baud),
            "baud rate {baud} out of range"
        );
        let mut rate = baud / 10;
        for opt in parts {
            match opt.trim().split_once('=') {
                Some(("rate", v)) => {
                    rate = v.trim().parse().map_err(|_| anyhow!("bad rate in {s:?}"))?
                }
                _ => return Err(anyhow!("unknown serial option {opt:?} (expected rate=N)")),
            }
        }
        ensure!(rate >= 10, "rate must be at least 10 bytes per second");
        Ok(SerialSpec {
            path: path.to_string(),
            baud,
            rate,
        })
    }
}

/// COBS-encode `data` and append the zero delimiter.
pub fn cobs_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 254 + 2);
    let mut code_at = 0;
    out.push(0);
    let mut code = 1u8;
    for &b in data {
        if b == 0 {
            out[code_at] = code;
            code_at = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code += 1;
            if code == 0xFF {
                out[code_at] = code;
                code_at = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_at] = code;
    out.push(0);
    out
}

/// Decode one COBS frame (without its delimiter). `None` if malformed.
pub fn cobs_decode(src: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let code = src[i] as usize;
        if code == 0 {
            return None;
        }
        i += 1;
        let end = i + code - 1;
        if end > src.len() {
            return None;
        }
        out.extend_from_slice(&src[i..end]);
        i = end;
        if code < 0xFF && i < src.len() {
            out.push(0);
        }
    }
    Some(out)
}

/// Splits a byte stream into decoded frames. Bounded: an over-long run of
/// bytes without a delimiter is discarded up to the next zero.
#[derive(Default)]
pub struct Deframer {
    buf: Vec<u8>,
    skipping: bool,
}

impl Deframer {
    pub fn push(&mut self, data: &[u8], out: &mut Vec<Vec<u8>>) {
        for &b in data {
            if b == 0 {
                if !self.skipping && !self.buf.is_empty() {
                    if let Some(f) = cobs_decode(&self.buf) {
                        out.push(f);
                    }
                }
                self.buf.clear();
                self.skipping = false;
            } else if !self.skipping {
                if self.buf.len() >= MAX_WIRE {
                    self.buf.clear();
                    self.skipping = true;
                } else {
                    self.buf.push(b);
                }
            }
        }
    }
}

/// Sliding window of the last 64 record numbers (as in WireGuard).
#[derive(Default)]
pub struct Replay {
    top: u64,
    bits: u64,
    any: bool,
}

impl Replay {
    /// Whether `n` has not been seen and is not too old.
    pub fn fresh(&self, n: u64) -> bool {
        if !self.any || n > self.top {
            return true;
        }
        let d = self.top - n;
        d < 64 && self.bits & (1 << d) == 0
    }

    pub fn mark(&mut self, n: u64) {
        if !self.any {
            (self.any, self.top, self.bits) = (true, n, 1);
        } else if n > self.top {
            let shift = n - self.top;
            self.bits = if shift >= 64 { 0 } else { self.bits << shift };
            self.bits |= 1;
            self.top = n;
        } else if self.top - n < 64 {
            self.bits |= 1 << (self.top - n);
        }
    }
}

/// A parsed serial message.
pub enum Wire<'a> {
    Init { sid: Sid, noise: &'a [u8] },
    Reply { sid: Sid, noise: &'a [u8] },
    Record { sid: Sid, nonce: u64, ct: &'a [u8] },
}

pub fn parse(f: &[u8]) -> Option<Wire<'_>> {
    let (&kind, rest) = f.split_first()?;
    let sid: Sid = rest.get(..8)?.try_into().ok()?;
    let body = &rest[8..];
    match kind {
        K_INIT if body.len() == INIT_LEN => Some(Wire::Init { sid, noise: body }),
        K_REPLY if body.len() == REPLY_LEN => Some(Wire::Reply { sid, noise: body }),
        K_RECORD if body.len() >= 8 + TAG => Some(Wire::Record {
            sid,
            nonce: u64::from_be_bytes(body[..8].try_into().ok()?),
            ct: &body[8..],
        }),
        _ => None,
    }
}

/// A message on the wire: a leading zero, then the COBS-encoded frame and
/// its trailing zero.
pub fn delimit(frame: &[u8]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend(cobs_encode(frame));
    out
}

fn message(kind: u8, sid: &Sid, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(1 + 8 + body.len());
    f.push(kind);
    f.extend_from_slice(sid);
    f.extend_from_slice(body);
    delimit(&f)
}

fn builder() -> Result<Builder<'static>> {
    let params = NOISE.parse().map_err(|e| anyhow!("noise params: {e:?}"))?;
    Builder::new(params)
        .prologue(PROLOGUE)
        .map_err(|e| anyhow!("{e}"))
}

/// Our side of a handshake we started, waiting for the reply.
pub struct Initiator {
    pub sid: Sid,
    hs: HandshakeState,
}

/// Start a handshake. Returns the state and the encoded `H` message.
pub fn initiate() -> Result<(Initiator, Vec<u8>)> {
    let mut sid = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut sid);
    let mut hs = builder()?.build_initiator().map_err(|e| anyhow!("{e}"))?;
    let mut m = [0u8; 64];
    let n = hs.write_message(&[], &mut m).map_err(|e| anyhow!("{e}"))?;
    Ok((Initiator { sid, hs }, message(K_INIT, &sid, &m[..n])))
}

impl Initiator {
    /// Complete the handshake with the peer's `h` message.
    pub fn finish(mut self, reply: &[u8]) -> Result<Session> {
        let mut p = [0u8; 64];
        self.hs
            .read_message(reply, &mut p)
            .map_err(|_| anyhow!("handshake failed"))?;
        Session::new(self.sid, self.hs, true)
    }
}

/// Answer a peer's `H`. Returns the session and the encoded `h` message.
pub fn respond(sid: Sid, init: &[u8]) -> Result<(Session, Vec<u8>)> {
    let mut hs = builder()?.build_responder().map_err(|e| anyhow!("{e}"))?;
    let mut p = [0u8; 64];
    hs.read_message(init, &mut p)
        .map_err(|_| anyhow!("handshake failed"))?;
    let mut m = [0u8; 96];
    let n = hs.write_message(&[], &mut m).map_err(|e| anyhow!("{e}"))?;
    Ok((
        Session::new(sid, hs, false)?,
        message(K_REPLY, &sid, &m[..n]),
    ))
}

/// An encrypted session over a lossy byte stream.
pub struct Session {
    pub sid: Sid,
    /// Whether we sent `H` (decides the role byte in the identity proof).
    pub initiator: bool,
    /// Noise handshake hash, signed by both sides to bind their identities.
    pub h: Vec<u8>,
    ts: StatelessTransportState,
    send: u64,
    replay: Replay,
}

impl Session {
    fn new(sid: Sid, hs: HandshakeState, initiator: bool) -> Result<Session> {
        ensure!(hs.is_handshake_finished(), "handshake incomplete");
        let h = hs.get_handshake_hash().to_vec();
        let ts = hs
            .into_stateless_transport_mode()
            .map_err(|e| anyhow!("{e}"))?;
        Ok(Session {
            sid,
            initiator,
            h,
            ts,
            send: 0,
            replay: Replay::default(),
        })
    }

    /// Encrypt one frame (empty = keepalive) into an encoded `R` message.
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        ensure!(
            plain.len() <= MAX_SERIAL_FRAME,
            "frame too large for a serial link"
        );
        let mut body = vec![0u8; 8 + plain.len() + TAG];
        body[..8].copy_from_slice(&self.send.to_be_bytes());
        let n = self
            .ts
            .write_message(self.send, plain, &mut body[8..])
            .map_err(|e| anyhow!("encrypt: {e}"))?;
        body.truncate(8 + n);
        self.send += 1;
        Ok(message(K_RECORD, &self.sid, &body))
    }

    /// Decrypt a record. `None` if it fails authentication or is a replay.
    pub fn open(&mut self, nonce: u64, ct: &[u8]) -> Option<Vec<u8>> {
        if !self.replay.fresh(nonce) {
            return None;
        }
        let mut p = vec![0u8; ct.len()];
        let n = self.ts.read_message(nonce, ct, &mut p).ok()?;
        self.replay.mark(nonce);
        p.truncate(n);
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut d = Deframer::default();
        let mut out = vec![];
        d.push(bytes, &mut out);
        out
    }

    #[test]
    fn cobs_roundtrip() {
        let mut rng = rand::rngs::OsRng;
        for len in [0, 1, 2, 253, 254, 255, 256, 600, 5000] {
            for zeros in [false, true] {
                let mut v = vec![0u8; len];
                if !zeros {
                    rng.fill_bytes(&mut v);
                }
                let e = cobs_encode(&v);
                assert_eq!(e.iter().filter(|b| **b == 0).count(), 1, "one delimiter");
                assert_eq!(cobs_decode(&e[..e.len() - 1]).unwrap(), v);
            }
        }
    }

    #[test]
    fn deframer_resyncs_after_noise_and_bounds_memory() {
        let a = delimit(b"first");
        let b = delimit(b"second\0with zero");
        let mut s = vec![0x55, 0x13, 0x00, 0xFF]; // line noise
        s.extend(&a);
        s.extend(&a[..3]); // a frame cut short by a gap...
        s.extend(&b); // ...is lost, but the next one decodes
        let got = frames(&s);
        assert!(got.contains(&b"first".to_vec()));
        assert!(got.contains(&b"second\0with zero".to_vec()));
        // A long run with no delimiter is dropped, and decoding recovers.
        let mut d = Deframer::default();
        let mut out = vec![];
        d.push(&vec![7u8; MAX_WIRE + 10], &mut out);
        assert!(d.buf.len() <= MAX_WIRE);
        d.push(&delimit(b"after"), &mut out);
        assert_eq!(out, vec![b"after".to_vec()]);
    }

    #[test]
    fn serial_spec_parsing() {
        let p = |s: &str| SerialSpec::parse(s);
        assert_eq!(
            p("/dev/ttyUSB0").unwrap(),
            SerialSpec {
                path: "/dev/ttyUSB0".into(),
                baud: DEFAULT_BAUD,
                rate: DEFAULT_BAUD / 10
            }
        );
        let s = p("COM3:9600,rate=300").unwrap();
        assert_eq!((s.path.as_str(), s.baud, s.rate), ("COM3", 9600, 300));
        assert_eq!(p("/dev/cu.usbserial-1:57600").unwrap().rate, 5760);
        for bad in ["", ":9600", "/dev/x:12", "/dev/x,speed=1", "/dev/x,rate=1"] {
            assert!(p(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn replay_window() {
        let mut r = Replay::default();
        for n in [5, 7, 6, 100, 99, 40] {
            assert!(r.fresh(n), "{n}");
            r.mark(n);
            assert!(!r.fresh(n), "replay of {n}");
        }
        assert!(!r.fresh(36), "older than the window");
        assert!(r.fresh(101));
    }

    fn pair() -> (Session, Session) {
        let (i, h) = initiate().unwrap();
        let f = frames(&h).remove(0);
        let Some(Wire::Init { sid, noise }) = parse(&f) else {
            panic!("expected H")
        };
        let (b, reply) = respond(sid, noise).unwrap();
        let f = frames(&reply).remove(0);
        let Some(Wire::Reply { noise, .. }) = parse(&f) else {
            panic!("expected h")
        };
        let a = i.finish(noise).unwrap();
        assert_eq!(a.h, b.h);
        (a, b)
    }

    fn deliver(to: &mut Session, msg: &[u8]) -> Option<Vec<u8>> {
        let f = frames(msg).remove(0);
        let Some(Wire::Record { nonce, ct, .. }) = parse(&f) else {
            return None;
        };
        to.open(nonce, ct)
    }

    #[test]
    fn records_survive_loss_and_reorder_but_not_replay_or_tamper() {
        let (mut a, mut b) = pair();
        let m: Vec<Vec<u8>> = (0..5u8).map(|i| a.seal(&[i; 10]).unwrap()).collect();
        // 1 is lost, 3 arrives before 2.
        assert_eq!(deliver(&mut b, &m[0]).unwrap(), vec![0; 10]);
        assert_eq!(deliver(&mut b, &m[3]).unwrap(), vec![3; 10]);
        assert_eq!(deliver(&mut b, &m[2]).unwrap(), vec![2; 10]);
        assert!(deliver(&mut b, &m[2]).is_none(), "replay rejected");
        let mut bad = frames(&m[4]).remove(0);
        let last = bad.len() - 1;
        bad[last] ^= 1;
        let Some(Wire::Record { nonce, ct, .. }) = parse(&bad) else {
            panic!()
        };
        assert!(b.open(nonce, ct).is_none(), "tampered record rejected");
        assert_eq!(
            deliver(&mut b, &m[4]).unwrap(),
            vec![4; 10],
            "genuine copy still accepted"
        );
        // The other direction uses different keys.
        let back = b.seal(b"ack").unwrap();
        assert!(deliver(&mut b, &back).is_none(), "own record does not open");
        assert_eq!(deliver(&mut a, &back).unwrap(), b"ack");
        assert!(a.seal(&vec![0; MAX_SERIAL_FRAME + 1]).is_err());
    }

    #[test]
    fn parser_never_panics() {
        let mut rng = rand::rngs::OsRng;
        for _ in 0..20_000 {
            let mut v = vec![0u8; (rng.next_u32() % 120) as usize];
            rng.fill_bytes(&mut v);
            if let Some(k) = v.first_mut() {
                *k = [K_INIT, K_REPLY, K_RECORD, 0][(rng.next_u32() % 4) as usize];
            }
            let _ = parse(&v);
            let _ = cobs_decode(&v);
        }
    }
}
