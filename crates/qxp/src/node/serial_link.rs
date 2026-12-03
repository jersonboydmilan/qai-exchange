//! Node side of serial and radio links (ADR-0030).
//!
//! `serial.rs` provides the wire format: framing, handshake messages and
//! sealed records. This module runs one link over one byte stream:
//!
//! * Handshake: while no link is up, send a fresh `H` every few seconds.
//!   When both ends start at once, the lower session id goes ahead and the
//!   other end answers it. A peer that restarts is picked up the same way.
//! * Identity: both ends send `Hello` and `Auth` (an Ed25519 signature over
//!   the handshake hash, as on TCP links) and repeat them until the other
//!   end accepts. An end that has checked the proof and wants the link
//!   answers with an empty record; a session becomes a link only when both
//!   ends have accepted each other.
//! * Anti-hijack: while a link is up and alive, a new session that proves a
//!   different identity is refused. Someone else on the channel cannot take
//!   over a working link; at most they can jam it.
//! * Liveness: an empty record is sent when the link has been quiet for
//!   `KEEPALIVE`; a link that hears nothing for `DEAD_AFTER` goes down and
//!   the handshake starts again.
//! * Priorities and pacing: handshake and keepalive messages go first, then
//!   data packets and receipts, then announces. Announces are dropped oldest
//!   first when the radio cannot keep up. Writes are paced to `rate` bytes
//!   per second so a radio modem's buffer never overflows.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rand::RngCore;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use super::{Bucket, Inner, LinkKind, LINK_BYTES_PER_SEC, LINK_FRAMES_PER_SEC, LINK_QUEUE};
use crate::identity::PublicId;
use crate::link::auth_bytes;
use crate::serial::{self, Deframer, Initiator, SerialSpec, Session, Sid, Wire};
use crate::wire::{Frame, T_ANNOUNCE};

/// Shortest gap between handshake attempts while no link is up.
const HANDSHAKE_EVERY: Duration = Duration::from_secs(3);
/// A new session that has not proven its identity by then is dropped.
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);
/// How often `Hello` and `Auth` are repeated until the peer accepts them.
const AUTH_RESEND: Duration = Duration::from_secs(2);
/// Send an empty record when the link has been quiet this long.
const KEEPALIVE: Duration = Duration::from_secs(5);
/// A link that hears nothing this long is down.
const DEAD_AFTER: Duration = Duration::from_secs(30);
/// Data packets and receipts waiting for the radio.
const HI_FRAMES: usize = 256;
/// Announces waiting for the radio; the oldest is dropped beyond this.
const LO_FRAMES: usize = 64;
/// Wait before reopening a serial port that failed or went away.
const REOPEN_AFTER: Duration = Duration::from_secs(5);
/// Decoded messages waiting to be handled; more are dropped like line noise.
const INPUT_QUEUE: usize = 64;

/// Open the serial port in `spec` and run links over it until the node
/// stops, reopening it when it fails (for example a USB radio unplugged).
pub(super) async fn port_loop(inner: Arc<Inner>, spec: SerialSpec) {
    loop {
        if inner.stopped.load(Ordering::SeqCst) {
            return;
        }
        match open_port(&spec) {
            Ok(stream) => {
                inner.log(&format!(
                    "serial port {} open at {} baud, sending at most {} bytes/s",
                    spec.path, spec.baud, spec.rate
                ));
                let label = format!("serial {}", spec.path);
                if let Err(e) = run(inner.clone(), label, stream, spec.rate).await {
                    inner.log(&format!("serial link on {} ended: {e}", spec.path));
                }
            }
            Err(e) => inner.log(&format!("serial port {}: {e:#}", spec.path)),
        }
        tokio::time::sleep(REOPEN_AFTER).await;
    }
}

type Reader = Box<dyn Read + Send>;
type Writer = Box<dyn Write + Send>;

/// Open a serial port and bridge it to an async stream with two threads.
/// The stream reaches end of file when the port fails; dropping the stream
/// stops both threads.
///
/// A device that is not a UART (a pseudo-terminal, or a Bluetooth serial
/// device set up by the system) refuses the baud rate setting with ENOTTY.
/// It is then used as a plain byte stream; its speed is whatever it is.
fn open_port(spec: &SerialSpec) -> Result<tokio::io::DuplexStream> {
    let (rd_port, wr_port): (Reader, Writer) = match serialport::new(&spec.path, spec.baud)
        .timeout(Duration::from_millis(200))
        .open()
    {
        Ok(port) => (
            Box::new(port.try_clone().context("cloning the port handle")?),
            Box::new(port),
        ),
        Err(e) if is_not_a_tty(&e) => {
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&spec.path)
                .with_context(|| format!("opening {}", spec.path))?;
            (Box::new(f.try_clone()?), Box::new(f))
        }
        Err(e) => return Err(e).with_context(|| format!("opening {}", spec.path)),
    };
    bridge(rd_port, wr_port)
}

fn is_not_a_tty(e: &serialport::Error) -> bool {
    let d = e.description.to_lowercase();
    d.contains("typewriter") || d.contains("inappropriate ioctl")
}

fn bridge(mut rd_port: Reader, mut wr_port: Writer) -> Result<tokio::io::DuplexStream> {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    let (mut from_node, mut to_node) = tokio::io::split(theirs);
    let closed = Arc::new(AtomicBool::new(false));
    let rt = tokio::runtime::Handle::current();

    let (rt1, closed1) = (rt.clone(), closed.clone());
    std::thread::Builder::new()
        .name("qxp-serial-read".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            while !closed1.load(Ordering::SeqCst) {
                match rd_port.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if rt1.block_on(to_node.write_all(&buf[..n])).is_err() {
                            break;
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => break,
                }
            }
            closed1.store(true, Ordering::SeqCst);
        })?;
    std::thread::Builder::new()
        .name("qxp-serial-write".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match rt.block_on(from_node.read(&mut buf)) {
                    Ok(n) if n > 0 => {
                        if wr_port
                            .write_all(&buf[..n])
                            .and_then(|_| wr_port.flush())
                            .is_err()
                        {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            closed.store(true, Ordering::SeqCst);
        })?;
    Ok(ours)
}

/// Run a link over `stream` until it reaches end of file or the node stops.
pub(super) async fn run<S>(inner: Arc<Inner>, label: String, stream: S, rate: u32) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (rd, mut wr) = tokio::io::split(stream);
    let (in_tx, mut in_rx) = mpsc::channel(INPUT_QUEUE);
    let reader = tokio::spawn(read_messages(rd, in_tx));
    let mut link = SerialLink::new(inner, label, rate);
    let r = link.drive(&mut in_rx, &mut wr).await;
    link.down("stream closed");
    reader.abort();
    r
}

/// Split the incoming bytes into messages.
async fn read_messages<R: AsyncRead + Unpin>(mut rd: R, tx: mpsc::Sender<Vec<u8>>) {
    let mut d = Deframer::default();
    let mut buf = vec![0u8; 4096];
    let mut out = Vec::new();
    loop {
        match rd.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                d.push(&buf[..n], &mut out);
                for m in out.drain(..) {
                    if tx.is_closed() {
                        return;
                    }
                    let _ = tx.try_send(m);
                }
            }
        }
    }
}

/// One encrypted session and how far its identity proof has got.
struct Sess {
    s: Session,
    started: Instant,
    last_rx: Instant,
    hello: Option<PublicId>,
    sig: Option<[u8; 64]>,
    /// The peer's identity, once its signature checked out.
    peer: Option<PublicId>,
    /// The peer accepted us: it sent an empty record or a frame.
    confirmed: bool,
    auth_sent: Option<Instant>,
}

impl Sess {
    fn new(s: Session) -> Sess {
        let now = Instant::now();
        Sess {
            s,
            started: now,
            last_rx: now,
            hello: None,
            sig: None,
            peer: None,
            confirmed: false,
            auth_sent: None,
        }
    }
}

/// The session the node uses as a link.
struct Up {
    sess: Sess,
    link: u64,
    rx: mpsc::Receiver<Vec<u8>>,
    close: oneshot::Receiver<()>,
}

enum UpEvent {
    Frame(Vec<u8>),
    Closed,
}

async fn recv_up(up: &mut Option<Up>) -> UpEvent {
    match up {
        Some(u) => tokio::select! {
            f = u.rx.recv() => f.map_or(UpEvent::Closed, UpEvent::Frame),
            _ = &mut u.close => UpEvent::Closed,
        },
        None => std::future::pending().await,
    }
}

#[derive(Clone, Copy)]
enum Which {
    Up,
    Cand,
}

struct SerialLink {
    inner: Arc<Inner>,
    label: String,
    rate: u32,
    max_frame: usize,
    hi_cap: usize,
    up: Option<Up>,
    /// A session still proving its identity.
    cand: Option<Sess>,
    /// Our latest `H`, waiting for its reply.
    pending: Option<Initiator>,
    next_hs: Instant,
    /// Encoded handshake, identity and keepalive messages.
    control: VecDeque<Vec<u8>>,
    /// Frames from the node, sealed when they go out.
    hi: VecDeque<Vec<u8>>,
    hi_bytes: usize,
    lo: VecDeque<Vec<u8>>,
    next_tx: Instant,
    /// When the up session last sent a record.
    up_tx: Instant,
    frames: Bucket,
    bytes: Bucket,
}

impl SerialLink {
    fn new(inner: Arc<Inner>, label: String, rate: u32) -> SerialLink {
        let rate = rate.max(10);
        // A frame must go out in a few seconds so keepalives are not held
        // up for long; a slow radio only carries small frames.
        let max_frame = (rate as usize * 8).clamp(1024, serial::MAX_SERIAL_FRAME);
        let now = Instant::now();
        SerialLink {
            inner,
            label,
            rate,
            max_frame,
            hi_cap: (rate as usize * 120).max(2 * max_frame),
            up: None,
            cand: None,
            pending: None,
            next_hs: now,
            control: VecDeque::new(),
            hi: VecDeque::new(),
            hi_bytes: 0,
            lo: VecDeque::new(),
            next_tx: now,
            up_tx: now,
            frames: Bucket::new(LINK_FRAMES_PER_SEC, 2.0 * LINK_FRAMES_PER_SEC),
            bytes: Bucket::new(LINK_BYTES_PER_SEC, 2.0 * LINK_BYTES_PER_SEC),
        }
    }

    /// Time the radio needs to send `n` bytes.
    fn air(&self, n: usize) -> Duration {
        Duration::from_secs_f64(n as f64 / self.rate as f64)
    }

    async fn drive<W: AsyncWrite + Unpin>(
        &mut self,
        input: &mut mpsc::Receiver<Vec<u8>>,
        wr: &mut W,
    ) -> Result<()> {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        loop {
            let ready = !self.control.is_empty()
                || (self.up.is_some() && !(self.hi.is_empty() && self.lo.is_empty()));
            let at = tokio::time::Instant::from_std(self.next_tx);
            tokio::select! {
                m = input.recv() => match m {
                    Some(m) => self.on_message(&m),
                    None => return Ok(()),
                },
                ev = recv_up(&mut self.up) => match ev {
                    UpEvent::Frame(f) => self.queue_frame(f),
                    UpEvent::Closed => self.down("closed by the node"),
                },
                _ = tokio::time::sleep_until(at), if ready => {
                    if let Some(m) = self.next_message() {
                        wr.write_all(&m).await?;
                        wr.flush().await?;
                        self.next_tx = self.next_tx.max(Instant::now()) + self.air(m.len());
                    }
                }
                _ = tick.tick() => {
                    if self.inner.stopped.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    self.timers();
                }
            }
        }
    }

    /// The next message to write: control first, then data, then announces.
    fn next_message(&mut self) -> Option<Vec<u8>> {
        if let Some(m) = self.control.pop_front() {
            return Some(m);
        }
        let u = self.up.as_mut()?;
        let plain = match self.hi.pop_front() {
            Some(p) => {
                self.hi_bytes -= p.len();
                p
            }
            None => self.lo.pop_front()?,
        };
        let m = u.sess.s.seal(&plain).ok()?;
        self.up_tx = Instant::now();
        Some(m)
    }

    /// A frame from the node for the peer.
    fn queue_frame(&mut self, f: Vec<u8>) {
        if f.len() > self.max_frame {
            return;
        }
        if f.first() == Some(&T_ANNOUNCE) {
            if self.lo.len() >= LO_FRAMES {
                self.lo.pop_front();
            }
            self.lo.push_back(f);
        } else if self.hi.len() < HI_FRAMES && self.hi_bytes + f.len() <= self.hi_cap {
            // Past the cap a packet is dropped; its sender retries later.
            self.hi_bytes += f.len();
            self.hi.push_back(f);
        }
    }

    fn on_message(&mut self, m: &[u8]) {
        match serial::parse(m) {
            Some(Wire::Init { sid, noise }) => self.on_init(sid, noise),
            Some(Wire::Reply { sid, noise }) => self.on_reply(sid, noise),
            Some(Wire::Record { sid, nonce, ct }) => self.on_record(sid, nonce, ct),
            None => {}
        }
    }

    fn on_init(&mut self, sid: Sid, noise: &[u8]) {
        // Both ends started a handshake: the lower session id goes ahead.
        if self.pending.as_ref().is_some_and(|i| i.sid <= sid) {
            return;
        }
        let known = |s: &Sess| s.s.sid == sid;
        if self.cand.as_ref().is_some_and(known) || self.up.as_ref().is_some_and(|u| known(&u.sess))
        {
            return;
        }
        let Ok((s, reply)) = serial::respond(sid, noise) else {
            return;
        };
        self.pending = None;
        self.control.push_back(reply);
        let mut c = Sess::new(s);
        self.send_auth(&mut c);
        self.cand = Some(c);
    }

    fn on_reply(&mut self, sid: Sid, noise: &[u8]) {
        if !self.pending.as_ref().is_some_and(|i| i.sid == sid) {
            return;
        }
        let Some(i) = self.pending.take() else {
            return;
        };
        if let Ok(s) = i.finish(noise) {
            let mut c = Sess::new(s);
            self.send_auth(&mut c);
            self.cand = Some(c);
        }
    }

    /// Queue our `Hello` and identity proof for a session.
    fn send_auth(&mut self, c: &mut Sess) {
        let role = if c.s.initiator { b'I' } else { b'R' };
        let hello = Frame::Hello {
            id: self.inner.id.public(),
            listen_port: self.inner.listen_port,
        };
        let auth = Frame::Auth {
            sig: self.inner.id.sign(&auth_bytes(role, &c.s.h)),
        };
        for f in [hello, auth] {
            if let Ok(m) = c.s.seal(&f.encode()) {
                self.control.push_back(m);
            }
        }
        c.auth_sent = Some(Instant::now());
    }

    fn on_record(&mut self, sid: Sid, nonce: u64, ct: &[u8]) {
        let which = if self.up.as_ref().is_some_and(|u| u.sess.s.sid == sid) {
            Which::Up
        } else if self.cand.as_ref().is_some_and(|c| c.s.sid == sid) {
            Which::Cand
        } else {
            return;
        };
        let (sess, link) = match which {
            Which::Up => {
                let u = self.up.as_mut().expect("checked");
                (&mut u.sess, Some(u.link))
            }
            Which::Cand => (self.cand.as_mut().expect("checked"), None),
        };
        let Some(plain) = sess.s.open(nonce, ct) else {
            return;
        };
        if !self.frames.try_take(1.0) || !self.bytes.try_take(plain.len() as f64) {
            return;
        }
        sess.last_rx = Instant::now();
        let frame = if plain.is_empty() {
            None // keepalive, or acceptance of our identity
        } else {
            let Ok(f) = Frame::decode(&plain) else {
                return;
            };
            Some(f)
        };
        match frame {
            None => sess.confirmed = true,
            Some(Frame::Hello { .. } | Frame::Auth { .. }) if sess.peer.is_some() => {
                // The peer repeats its proof: our acceptance was lost.
                if let Ok(m) = sess.s.seal(&[]) {
                    self.control.push_back(m);
                }
            }
            Some(Frame::Hello { id, .. }) => sess.hello = Some(id),
            Some(Frame::Auth { sig }) => sess.sig = Some(sig),
            Some(Frame::Announce(a)) => {
                sess.confirmed = true;
                if let Some(l) = link {
                    self.inner.handle_announce(l, a);
                }
            }
            Some(Frame::Data(d)) => {
                sess.confirmed = true;
                if let Some(l) = link {
                    self.inner.handle_data(l, d);
                }
            }
        }
        if let Which::Cand = which {
            self.check_cand();
        }
    }

    /// Whether a link with `peer` must be refused: another peer's link is up
    /// and alive on this channel.
    fn refuse(&self, peer: &PublicId) -> bool {
        let Some(u) = &self.up else {
            return false;
        };
        if u.sess.peer == Some(*peer) || u.sess.last_rx.elapsed() >= DEAD_AFTER {
            return false;
        }
        self.inner.log(&format!(
            "{}: refused {} while the link with {} is up",
            self.label,
            peer.address(),
            u.sess
                .peer
                .map(|p| p.address().to_string())
                .unwrap_or_default()
        ));
        true
    }

    /// Verify the candidate's identity proof and, if it holds, make it the link.
    fn check_cand(&mut self) {
        let Some(c) = self.cand.as_mut() else {
            return;
        };
        if c.peer.is_none() {
            let (Some(id), Some(sig)) = (c.hello, c.sig) else {
                return;
            };
            let peer_role = if c.s.initiator { b'R' } else { b'I' };
            if !id.verify(&auth_bytes(peer_role, &c.s.h), &sig) || id.address() == self.inner.addr {
                self.inner
                    .log(&format!("{}: peer failed identity proof", self.label));
                self.cand = None;
                return;
            }
            if self.refuse(&id) {
                self.cand = None;
                return;
            }
            // Tell the peer we accept it.
            let Some(c) = self.cand.as_mut() else {
                return;
            };
            c.peer = Some(id);
            if let Ok(m) = c.s.seal(&[]) {
                self.control.push_back(m);
            }
        }
        // Wait until the peer has accepted us too.
        if !self.cand.as_ref().is_some_and(|c| c.confirmed) {
            return;
        }
        let c = self.cand.take().expect("checked");
        let peer = c.peer.expect("checked");
        if self.refuse(&peer) {
            return;
        }
        self.down("replaced by a new session");
        let (tx, rx) = mpsc::channel(LINK_QUEUE);
        let (close_tx, close) = oneshot::channel();
        let kind = LinkKind::Serial {
            max_frame: self.max_frame,
            rate: self.rate,
        };
        if let Some(link) =
            self.inner
                .register(peer, c.s.initiator, self.label.clone(), kind, tx, close_tx)
        {
            self.up = Some(Up {
                sess: c,
                link,
                rx,
                close,
            });
            self.up_tx = Instant::now() - KEEPALIVE; // tell the peer at once
        }
    }

    /// Take the link down; the handshake starts again.
    fn down(&mut self, why: &str) {
        if let Some(u) = self.up.take() {
            self.inner
                .log(&format!("{}: link down ({why})", self.label));
            self.inner.unregister(u.link);
        }
        self.hi.clear();
        self.hi_bytes = 0;
        self.lo.clear();
    }

    fn timers(&mut self) {
        let now = Instant::now();
        if self
            .up
            .as_ref()
            .is_some_and(|u| u.sess.last_rx.elapsed() > DEAD_AFTER)
        {
            self.down("nothing heard");
        }
        if self
            .cand
            .as_ref()
            .is_some_and(|c| c.started.elapsed() > AUTH_TIMEOUT)
        {
            self.cand = None;
        }
        // Repeat our identity proof until the peer accepts it. On a slow
        // radio, leave room for other traffic.
        let resend = AUTH_RESEND.max(self.air(1200));
        let due = |s: &Sess| !s.confirmed && s.auth_sent.map_or(true, |t| t.elapsed() >= resend);
        if let Some(mut c) = self.cand.take() {
            if due(&c) {
                self.send_auth(&mut c);
            }
            self.cand = Some(c);
        }
        if let Some(mut u) = self.up.take() {
            if due(&u.sess) {
                self.send_auth(&mut u.sess);
            }
            if self.up_tx.elapsed() >= KEEPALIVE && self.control.is_empty() {
                if let Ok(m) = u.sess.s.seal(&[]) {
                    self.control.push_back(m);
                    self.up_tx = now;
                }
            }
            self.up = Some(u);
        }
        if self.up.is_none() && self.cand.is_none() && now >= self.next_hs {
            if let Ok((i, h)) = serial::initiate() {
                self.pending = Some(i);
                self.control.push_back(h);
            }
            let jitter = Duration::from_millis(u64::from(rand::rngs::OsRng.next_u32() % 1000));
            self.next_hs = now + HANDSHAKE_EVERY.max(self.air(600)) + jitter;
        }
    }
}
