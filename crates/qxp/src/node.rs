//! The overlay node: links, signed announces, routing, store-and-forward,
//! and the messaging and site applications.
//!
//! Routing is a flooded, signed distance-vector scheme. Each node
//! periodically floods an `Announce` signed with its own key; the hop count
//! is protected by a hash chain (see [`Announce`]). A node keeps, per
//! destination, up to `MAX_PATHS` candidate next hops (one per link that
//! delivered an announce) and forwards `Data` packets along the best one.
//! Packets with no route wait in a bounded store-and-forward queue until a
//! route appears.
//!
//! Blackhole resistance: messages and site requests a node originates are
//! tracked until the end-to-end receipt (`Ack` or `Resp`) comes back. If it
//! does not come within `Config::ack_timeout`, the next hop used is marked as
//! failing for that destination and the packet is re-sent over the next-best
//! path. A request that arrives twice tells the answering node its previous
//! answer was probably lost, so it marks its own next hop the same way.
//! Receipts go out over the two best paths.
//!
//! Delivery across outages (ROADMAP O9): a text message stays in the
//! outbox as `pending` until its receipt arrives or it expires
//! (`Config::message_ttl`). After a round of `MAX_SENDS` sends without a
//! receipt, the sender waits (4 × `ack_timeout`, doubling, at most
//! `REDELIVER_MAX`) and starts another round; a new route to the recipient
//! starts one at once. The outbox (`outbox.json`) and the store-and-forward
//! queue (`queue.bin`) are written to disk, so both survive a restart.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, ensure, Context, Result};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot, Semaphore};
use tokio::task::JoinHandle;

use crate::blob;
use crate::e2e::{self, AppMsg, MAX_TEXT};
use crate::identity::{write_private, Address, Identity, PublicId};
use crate::link::{self, Established};
use crate::serial;
use crate::site::{self, Page};
use crate::wire::{Announce, Data, Frame, MAX_NAME};

const SEEN_MAX: usize = 65_536;
/// Cap on remembered identities, so announces from fresh keys cannot exhaust memory.
const KNOWN_MAX: usize = 10_000;
const QUEUE_MAX_ITEMS: usize = 4096;
const QUEUE_MAX_BYTES: usize = 64 * 1024 * 1024;
const QUEUE_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const LINK_QUEUE: usize = 1024;
/// Authenticated links a node keeps at once.
const MAX_LINKS: usize = 128;
/// Unauthenticated connections in handshake at once, overall and per source IP.
const MAX_PENDING: usize = 64;
const MAX_PENDING_PER_IP: usize = 8;
/// Minimum spacing between accepted new announces from one origin.
const MIN_ANNOUNCE_GAP: Duration = Duration::from_millis(250);
/// Per-link inbound budgets: frames/s, bytes/s, and previously unknown identities/s.
const LINK_FRAMES_PER_SEC: f64 = 2000.0;
const LINK_BYTES_PER_SEC: f64 = 16.0 * 1024.0 * 1024.0;
const LINK_NEW_IDS_PER_SEC: f64 = 10.0;
const LINK_NEW_IDS_BURST: f64 = 1000.0;
const BEACON_MAGIC: &[u8; 4] = b"QXP0";
/// Dials to discovered nodes in progress at once. Beacons are not
/// authenticated, so this bounds how many connections forged beacons can
/// make a node open.
const MAX_DISCOVERY_DIALS: usize = 8;
/// Candidate next hops kept per destination.
const MAX_PATHS: usize = 4;
/// Sends of one tracked message (first try plus retries) before giving up.
const MAX_SENDS: u8 = 6;
/// A next hop's delivery failures are forgotten after this long without a new one.
const PENALTY_FORGET: Duration = Duration::from_secs(600);
/// Bounds on delivery-tracking state.
const MAX_INFLIGHT: usize = 4096;
const MAX_PENALTIES: usize = 4096;
/// Paths that carry receipts (`Ack`), so one bad relay cannot hide delivery.
const RECEIPT_PATHS: usize = 2;
/// Default for `Config::message_ttl`.
pub const MESSAGE_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
/// Longest wait between redelivery rounds of one message.
const REDELIVER_MAX: Duration = Duration::from_secs(30 * 60);
/// Sent messages kept in the outbox; the oldest finished ones go first.
const OUTBOX_MAX: usize = 10_000;
/// How often a changed outbox or queue is written to disk.
const PERSIST_EVERY: Duration = Duration::from_secs(2);
/// Header of `queue.bin`.
const QUEUE_MAGIC: &[u8; 8] = b"QXPQUE1\n";
/// Extra hops charged to a path over a serial or radio link, so a node
/// prefers a fast IP link and falls back to the radio when it is the only
/// way (ADR-0030).
const SERIAL_COST: u8 = 3;

mod blobs;
mod jobs;
mod serial_link;

pub use blobs::{BlobInfo, FetchReport, NameInfo};
pub use jobs::{JobCtx, JobInfo, Service};

/// Node configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// Directory for identity, inbox, directory and the default site.
    pub data_dir: PathBuf,
    /// Human-readable label in announces. Not unique and not trusted.
    pub name: String,
    /// TCP address to accept links on.
    pub listen: SocketAddr,
    /// `host:port` peers to keep a link to (redialled when lost).
    pub peers: Vec<String>,
    /// UDP port for LAN discovery beacons, or `None` to disable.
    pub discovery: Option<u16>,
    /// Directory published to peers; defaults to `<data_dir>/site`.
    pub site_dir: Option<PathBuf>,
    /// How often to re-announce. Routes expire after three intervals.
    pub announce_interval: Duration,
    /// Print link and routing events to stderr.
    pub verbose: bool,
    /// Accept text messages only from addresses in the contact list.
    pub contacts_only: bool,
    /// How long to wait for an end-to-end receipt before trying another path.
    pub ack_timeout: Duration,
    /// How long an undelivered message keeps being retried before it expires.
    pub message_ttl: Duration,
    /// Serial ports and radio modems to run links over, as
    /// `PATH[:BAUD][,rate=BYTES_PER_SEC]` (see [`serial::SerialSpec`]).
    pub serial: Vec<String>,
    /// Run jobs for any node, not only contacts (ADR-0032).
    pub jobs_open: bool,
}

impl Config {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Config {
            data_dir: data_dir.into(),
            name: String::new(),
            listen: "0.0.0.0:4242".parse().unwrap(),
            peers: vec![],
            discovery: Some(4243),
            site_dir: None,
            announce_interval: Duration::from_secs(60),
            verbose: false,
            contacts_only: false,
            ack_timeout: Duration::from_secs(15),
            message_ttl: MESSAGE_TTL,
            serial: vec![],
            jobs_open: false,
        }
    }
}

/// A received text message.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboxItem {
    pub msg_id: String,
    pub from: Address,
    /// Self-chosen, unverified name from the sender's announce.
    pub from_name: String,
    /// Your own name for the sender, if it is in your contacts (trustworthy).
    #[serde(default)]
    pub contact: String,
    pub time_ms: u64,
    pub received_ms: u64,
    pub text: String,
}

/// Delivery state of a sent message.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    /// No receipt yet; still being retried.
    Pending,
    /// The recipient's end-to-end receipt arrived.
    Delivered,
    /// No receipt before `expires_ms`; no longer retried.
    Expired,
}

/// A sent text message and its delivery state. Kept in `outbox.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutboxItem {
    pub msg_id: String,
    pub to: Address,
    pub time_ms: u64,
    pub text: String,
    /// Same as `status == Delivered` (kept for API users).
    pub delivered: bool,
    pub status: Delivery,
    /// Times the message has been sent, over all rounds.
    pub sends: u32,
    /// Retry rounds started (each is up to `MAX_SENDS` sends).
    pub rounds: u32,
    /// Earliest time the next round may start (unix ms; 0 = as soon as possible).
    pub next_try_ms: u64,
    /// The message stops being retried at this time (unix ms).
    pub expires_ms: u64,
    pub delivered_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LinkInfo {
    pub peer: Address,
    pub name: String,
    pub contact: String,
    pub remote: String,
    /// `tcp`, or `serial` for a serial port or radio modem.
    pub kind: &'static str,
    pub initiator: bool,
    pub up_secs: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RouteInfo {
    pub addr: Address,
    pub name: String,
    pub contact: String,
    pub hops: u8,
    pub via: Address,
    /// Candidate next hops known for this destination.
    pub paths: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub address: Address,
    pub name: String,
    pub listen_port: u16,
    pub links: Vec<LinkInfo>,
    pub routes: Vec<RouteInfo>,
    pub known: usize,
    pub queued: usize,
    pub contacts_only: bool,
    /// Messages dropped because the sender was not a contact.
    pub blocked: u64,
    /// Sent messages still waiting for a receipt.
    pub outbox_pending: usize,
    /// Interfaces LAN discovery beacons go out on, with any error.
    pub discovery: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Contact {
    pub addr: Address,
    pub name: String,
}

/// Token bucket.
struct Bucket {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn new(rate: f64, burst: f64) -> Self {
        Bucket {
            rate,
            burst,
            tokens: burst,
            last: Instant::now(),
        }
    }
    fn refill(&mut self) {
        let now = Instant::now();
        self.tokens =
            (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate).min(self.burst);
        self.last = now;
    }
    /// Take `n` tokens if available.
    fn try_take(&mut self, n: f64) -> bool {
        self.refill();
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }
    /// Take `n` tokens, returning how long the caller must wait to stay within the rate.
    fn take_debt(&mut self, n: f64) -> Duration {
        self.refill();
        self.tokens -= n;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(-self.tokens / self.rate)
        }
    }
}

#[derive(Serialize, Deserialize)]
struct KnownDisk {
    ed: String,
    x: String,
    name: String,
    last_seen_ms: u64,
}

/// What a link runs over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkKind {
    Tcp,
    /// A serial port or radio modem: slow, lossy, small frames.
    Serial {
        max_frame: usize,
        /// Bytes per second the link sends at.
        rate: u32,
    },
}

impl LinkKind {
    fn name(self) -> &'static str {
        match self {
            LinkKind::Tcp => "tcp",
            LinkKind::Serial { .. } => "serial",
        }
    }

    /// Largest frame the link carries.
    fn max_frame(self) -> usize {
        match self {
            LinkKind::Tcp => usize::MAX,
            LinkKind::Serial { max_frame, .. } => max_frame,
        }
    }

    /// Bytes per second, if the link is slow enough for it to matter.
    fn rate(self) -> Option<u32> {
        match self {
            LinkKind::Tcp => None,
            LinkKind::Serial { rate, .. } => Some(rate),
        }
    }
}

struct Link {
    peer_addr: Address,
    tx: mpsc::Sender<Vec<u8>>,
    close: Option<oneshot::Sender<()>>,
    initiator: bool,
    remote: String,
    kind: LinkKind,
    since: Instant,
    /// Budget for announces of identities this node has never seen.
    new_ids: Bucket,
}

impl Link {
    /// Address of the side that opened the TCP connection.
    fn opener(&self, me: Address) -> Address {
        if self.initiator {
            me
        } else {
            self.peer_addr
        }
    }
}

/// One way to reach a destination: the latest announce heard on one link.
struct Path {
    link: u64,
    hops: u8,
    seq: u64,
    /// Hash-chain value matching `hops` for announce `seq` (forwarded on).
    proof: [u8; 32],
    refreshed: Instant,
}

/// A message or request this node sent and is waiting for a receipt for.
struct Inflight {
    dst: Address,
    msg: AppMsg,
    /// Packet id of the latest send.
    pkt: [u8; 16],
    /// Next hop of the latest send, or `None` while it waits in the queue.
    peer: Option<Address>,
    sent: Instant,
    sends: u8,
    created: Instant,
    /// How long to wait for the receipt before re-sending over another path.
    wait: Duration,
}

struct Known {
    id: PublicId,
    name: String,
    last_seq: u64,
    /// Freshest signed announce, re-sent to new neighbours.
    announce: Option<Announce>,
    last_seen_ms: u64,
    /// When a new sequence number from this origin was last accepted.
    last_accept: Option<Instant>,
    /// Latest `seq` for which an alternative path was offered to our best next hop.
    alt_sent: u64,
}

struct Queued {
    data: Data,
    at: Instant,
}

#[derive(Default)]
struct State {
    links: HashMap<u64, Link>,
    next_link: u64,
    routes: HashMap<Address, Vec<Path>>,
    known: HashMap<Address, Known>,
    seen: HashSet<[u8; 16]>,
    seen_order: VecDeque<[u8; 16]>,
    queue: VecDeque<Queued>,
    queue_bytes: usize,
    inbox: Vec<InboxItem>,
    inbox_ids: HashSet<String>,
    outbox: Vec<OutboxItem>,
    /// Requests this node made, waiting for an answer from the node asked.
    waiters: HashMap<[u8; 16], (Address, oneshot::Sender<AppMsg>)>,
    /// Name records: this node's own and those it has seen (ADR-0031).
    names: HashMap<(Address, String), crate::names::NameRecord>,
    /// Blob downloads in progress or failed, by blob id.
    fetches: HashMap<blob::Hash, blobs::FetchState>,
    /// Services this node runs for others, by name (ADR-0032).
    services: HashMap<String, jobs::Service>,
    /// Jobs run for others, and jobs this node asked others to run.
    served: jobs::ServedMap,
    mine: jobs::MineMap,
    my_seq: u64,
    known_dirty: bool,
    dialing: HashSet<Address>,
    contacts: HashMap<Address, String>,
    blocked: u64,
    pending_ips: HashMap<IpAddr, usize>,
    /// Receipt tracking, keyed by message or request id.
    inflight: HashMap<[u8; 16], Inflight>,
    /// Packet id of each tracked send -> its message or request id.
    pkt_token: HashMap<[u8; 16], [u8; 16]>,
    /// Recent delivery failures per (destination, next hop).
    penalty: HashMap<(Address, Address), (u8, Instant)>,
    /// Next hop used to answer each (requester, request id), to detect lost answers.
    replied: HashMap<(Address, [u8; 16]), Address>,
    /// Last discovery beacon round, per interface (for status).
    discovery: Vec<String>,
    /// Changes not yet written to disk, counted so an older snapshot never
    /// overwrites a newer one.
    queue_gen: u64,
    outbox_gen: u64,
}

struct Inner {
    id: Identity,
    addr: Address,
    cfg: Config,
    site_dir: PathBuf,
    listen_port: u16,
    /// Blobs held, published or mirrored (ADR-0031).
    blobs: blob::Store,
    /// Block requests being answered at once.
    serve_slots: Arc<Semaphore>,
    /// Jobs running at once.
    job_slots: Arc<Semaphore>,
    /// Held while writing `jobs.json`.
    jobs_io: Mutex<()>,
    st: Mutex<State>,
    stopped: AtomicBool,
    /// Generations of `queue.bin` and `outbox.json` last written. Held while writing.
    written: Mutex<(u64, u64)>,
}

/// A running node. Dropping it stops all of its tasks.
pub struct Node {
    inner: Arc<Inner>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn rand16() -> [u8; 16] {
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b
}

fn hex(b: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(b)
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    let v = data_encoding::HEXLOWER.decode(s.as_bytes()).ok()?;
    v.try_into().ok()
}

fn unhex16(s: &str) -> Option<[u8; 16]> {
    let v = data_encoding::HEXLOWER.decode(s.as_bytes()).ok()?;
    v.try_into().ok()
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The outbox entry for message id `token`, if any.
fn outbox_item<'a>(st: &'a mut State, token: &[u8; 16]) -> Option<&'a mut OutboxItem> {
    let id = hex(token);
    st.outbox.iter_mut().rev().find(|o| o.msg_id == id)
}

/// Add a sent message, dropping the oldest finished one when full.
fn push_outbox(st: &mut State, item: OutboxItem) {
    if st.outbox.len() >= OUTBOX_MAX {
        let i = st
            .outbox
            .iter()
            .position(|o| o.status != Delivery::Pending)
            .unwrap_or(0);
        st.outbox.remove(i);
    }
    st.outbox.push(item);
    st.outbox_gen += 1;
}

/// Add a packet to the store-and-forward queue, dropping the oldest when full.
fn push_queue(st: &mut State, data: Data, at: Instant) {
    let size = data.ct.len() + 100;
    while !st.queue.is_empty()
        && (st.queue.len() >= QUEUE_MAX_ITEMS || st.queue_bytes + size > QUEUE_MAX_BYTES)
    {
        if let Some(q) = st.queue.pop_front() {
            st.queue_bytes -= q.data.ct.len() + 100;
        }
    }
    st.queue_bytes += size;
    st.queue.push_back(Queued { data, at });
    st.queue_gen += 1;
}

/// `queue.bin`: `QUEUE_MAGIC`, then per packet the time it was queued (unix
/// ms, u64 LE), the length of the encoded frame (u32 LE) and the frame.
fn encode_queue(st: &State) -> Vec<u8> {
    let now = now_ms();
    let mut out = QUEUE_MAGIC.to_vec();
    for q in &st.queue {
        let at = now.saturating_sub(ms(q.at.elapsed()));
        let f = Frame::Data(q.data.clone()).encode();
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&(f.len() as u32).to_le_bytes());
        out.extend_from_slice(&f);
    }
    out
}

/// Parse `queue.bin`, skipping packets older than `QUEUE_MAX_AGE` and
/// stopping at the first malformed record. Returns packets and queue times.
fn decode_queue(b: &[u8], now: u64) -> Vec<(Data, u64)> {
    let mut v = vec![];
    let Some(mut rest) = b.strip_prefix(QUEUE_MAGIC.as_slice()) else {
        return v;
    };
    while rest.len() >= 12 {
        let at = u64::from_le_bytes(rest[..8].try_into().unwrap());
        let len = u32::from_le_bytes(rest[8..12].try_into().unwrap()) as usize;
        rest = &rest[12..];
        if len > rest.len() {
            break;
        }
        let (f, r) = rest.split_at(len);
        rest = r;
        if now.saturating_sub(at) > ms(QUEUE_MAX_AGE) {
            continue;
        }
        match Frame::decode(f) {
            Ok(Frame::Data(d)) => v.push((d, at)),
            _ => break,
        }
    }
    v
}

/// Write `bytes` to `dir/name` (mode 0600) through a temporary file, so a
/// crash leaves either the old or the new version.
fn write_atomic(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    write_private(&tmp, bytes)?;
    std::fs::rename(&tmp, dir.join(name))?;
    Ok(())
}

fn truncate_name(s: &str) -> String {
    let mut n = String::new();
    for c in s.chars() {
        if n.len() + c.len_utf8() > MAX_NAME {
            break;
        }
        n.push(c);
    }
    n
}

/// Encoded frame for a link's send queue (the link layer adds length and encryption).
fn framed(f: &Frame) -> Vec<u8> {
    f.encode()
}

impl Node {
    /// Start a node: load or create its identity, bind its listener and start
    /// its background tasks.
    pub async fn start(cfg: Config) -> Result<Node> {
        let fresh_dir = !cfg.data_dir.exists();
        std::fs::create_dir_all(&cfg.data_dir)
            .with_context(|| format!("creating {}", cfg.data_dir.display()))?;
        #[cfg(unix)]
        if fresh_dir {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cfg.data_dir, std::fs::Permissions::from_mode(0o700))?;
        }
        #[cfg(not(unix))]
        let _ = fresh_dir;
        let specs = cfg
            .serial
            .iter()
            .map(|s| serial::SerialSpec::parse(s))
            .collect::<Result<Vec<_>>>()?;
        let id = Identity::load_or_create(&cfg.data_dir.join("identity.key"))?;
        let addr = id.address();
        let listener = TcpListener::bind(cfg.listen)
            .await
            .with_context(|| format!("binding {}", cfg.listen))?;
        let listen_port = listener.local_addr()?.port();
        let site_dir = cfg
            .site_dir
            .clone()
            .unwrap_or_else(|| cfg.data_dir.join("site"));

        let mut st = State::default();
        load_known(&cfg.data_dir, &mut st);
        load_inbox(&cfg.data_dir, &mut st);
        load_outbox(&cfg.data_dir, &mut st);
        load_queue(&cfg.data_dir, &mut st);
        st.contacts = load_contacts(&cfg.data_dir);
        st.names = blobs::load_names(&cfg.data_dir);
        (st.mine, st.served) = jobs::load_jobs(&cfg.data_dir);
        let blob_store = blob::Store::new(cfg.data_dir.join("blobs"));

        let inner = Arc::new(Inner {
            id,
            addr,
            cfg: Config {
                name: truncate_name(&cfg.name),
                ..cfg
            },
            site_dir,
            listen_port,
            blobs: blob_store,
            serve_slots: Arc::new(Semaphore::new(blobs::SERVE_SLOTS)),
            job_slots: Arc::new(Semaphore::new(jobs::JOB_SLOTS)),
            jobs_io: Mutex::new(()),
            st: Mutex::new(st),
            stopped: AtomicBool::new(false),
            written: Mutex::new((0, 0)),
        });
        let node = Node {
            inner: inner.clone(),
            tasks: Mutex::new(vec![]),
        };

        node.spawn(accept_loop(inner.clone(), listener));
        node.spawn(tick_loop(inner.clone()));
        node.spawn(retry_loop(inner.clone()));
        node.spawn(persist_loop(inner.clone()));
        for p in inner.cfg.peers.clone() {
            node.spawn(dial_loop(inner.clone(), p));
        }
        for spec in &specs {
            node.spawn(serial_link::port_loop(inner.clone(), spec.clone()));
        }
        if let Some(port) = inner.cfg.discovery {
            match bind_discovery(port) {
                Ok(sock) => node.spawn(discovery_loop(inner.clone(), sock, port)),
                Err(e) => inner.log(&format!("LAN discovery disabled: {e}")),
            }
        }
        node.resume_fetches();
        node.resume_jobs();
        inner.log(&format!("node {} listening on port {}", addr, listen_port));
        Ok(node)
    }

    fn spawn<F: std::future::Future<Output = ()> + Send + 'static>(&self, f: F) {
        self.tasks.lock().unwrap().push(tokio::spawn(f));
    }

    pub fn address(&self) -> Address {
        self.inner.addr
    }

    /// This node's public keys.
    pub fn public_id(&self) -> PublicId {
        self.inner.id.public()
    }

    pub fn name(&self) -> &str {
        &self.inner.cfg.name
    }

    pub fn listen_port(&self) -> u16 {
        self.inner.listen_port
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.inner.cfg.data_dir
    }

    /// Keep a link to `target` (`host:port`), redialling when it drops.
    pub fn dial(&self, target: &str) {
        self.spawn(dial_loop(self.inner.clone(), target.to_string()));
    }

    /// Run a link over any byte stream that may lose or corrupt bytes: a
    /// serial port opened by the caller, a radio modem, a Bluetooth serial
    /// socket, or a simulated radio in tests. `rate` is the most bytes per
    /// second to send (the radio's real air rate). The link handshakes,
    /// re-handshakes after a peer restarts or the radio drops out, and ends
    /// when the stream reaches end of file.
    pub fn attach_stream<S>(&self, label: &str, stream: S, rate: u32)
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
    {
        let inner = self.inner.clone();
        let label = label.to_string();
        self.spawn(async move {
            let _ = serial_link::run(inner, label, stream, rate).await;
        });
    }

    pub fn status(&self) -> Status {
        let i = &self.inner;
        let st = i.st.lock().unwrap();
        let name_of = |a: &Address| st.known.get(a).map(|k| k.name.clone()).unwrap_or_default();
        let contact_of = |a: &Address| st.contacts.get(a).cloned().unwrap_or_default();
        let mut links: Vec<LinkInfo> = st
            .links
            .values()
            .map(|l| LinkInfo {
                peer: l.peer_addr,
                name: name_of(&l.peer_addr),
                contact: contact_of(&l.peer_addr),
                remote: l.remote.clone(),
                kind: l.kind.name(),
                initiator: l.initiator,
                up_secs: l.since.elapsed().as_secs(),
            })
            .collect();
        links.sort_by_key(|l| l.peer);
        let mut routes: Vec<RouteInfo> = st
            .routes
            .iter()
            .filter_map(|(a, ps)| {
                let hops = Inner::next_hops(&st, a);
                let &(_, via, h) = hops.first()?;
                Some(RouteInfo {
                    addr: *a,
                    name: name_of(a),
                    contact: contact_of(a),
                    hops: h,
                    via,
                    paths: ps.len(),
                })
            })
            .collect();
        routes.sort_by_key(|r| (r.hops, r.addr));
        Status {
            address: i.addr,
            name: i.cfg.name.clone(),
            listen_port: i.listen_port,
            links,
            routes,
            known: st.known.len(),
            queued: st.queue.len(),
            contacts_only: i.cfg.contacts_only,
            blocked: st.blocked,
            outbox_pending: st
                .outbox
                .iter()
                .filter(|o| o.status == Delivery::Pending)
                .count(),
            discovery: st.discovery.clone(),
        }
    }

    pub fn contacts(&self) -> Vec<Contact> {
        let st = self.inner.st.lock().unwrap();
        let mut v: Vec<Contact> = st
            .contacts
            .iter()
            .map(|(a, n)| Contact {
                addr: *a,
                name: n.clone(),
            })
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// Add or rename a contact; an empty name removes it.
    pub fn set_contact(&self, addr: &Address, name: &str) -> Result<()> {
        ensure!(name.len() <= 64, "contact name too long (limit 64 bytes)");
        ensure!(
            !name.chars().any(char::is_control),
            "contact name has control characters"
        );
        let mut st = self.inner.st.lock().unwrap();
        if name.is_empty() {
            st.contacts.remove(addr);
        } else {
            st.contacts.insert(*addr, name.to_string());
        }
        save_contacts(&self.inner.cfg.data_dir, &st.contacts)
    }

    pub fn inbox(&self) -> Vec<InboxItem> {
        self.inner.st.lock().unwrap().inbox.clone()
    }

    pub fn outbox(&self) -> Vec<OutboxItem> {
        self.inner.st.lock().unwrap().outbox.clone()
    }

    /// Whether `to`'s public keys are known (an announce or message from it was seen).
    pub fn knows(&self, to: &Address) -> bool {
        *to == self.inner.addr || self.inner.st.lock().unwrap().known.contains_key(to)
    }

    /// Send a text message. It is queued if there is currently no route.
    /// Returns the message id.
    pub fn send_text(&self, to: &Address, text: &str) -> Result<String> {
        ensure!(
            text.len() <= MAX_TEXT,
            "message too long (limit {MAX_TEXT} bytes)"
        );
        let msg_id = rand16();
        let time_ms = now_ms();
        let to_self = *to == self.inner.addr;
        let item = OutboxItem {
            msg_id: hex(&msg_id),
            to: *to,
            time_ms,
            text: text.to_string(),
            delivered: to_self,
            status: if to_self {
                Delivery::Delivered
            } else {
                Delivery::Pending
            },
            sends: u32::from(!to_self),
            rounds: u32::from(!to_self),
            next_try_ms: time_ms.saturating_add(ms(self.inner.redeliver_wait(1))),
            expires_ms: time_ms.saturating_add(ms(self.inner.cfg.message_ttl)),
            delivered_ms: to_self.then_some(time_ms),
        };
        // Recorded before sending, so a fast receipt always finds it.
        push_outbox(&mut self.inner.st.lock().unwrap(), item);
        if to_self {
            self.inner
                .store_inbox(&self.inner.id.public(), msg_id, time_ms, text);
        } else if let Err(e) = self.inner.send_tracked(
            to,
            msg_id,
            AppMsg::Text {
                msg_id,
                time_ms,
                text: text.to_string(),
            },
        ) {
            let mut st = self.inner.st.lock().unwrap();
            let id = hex(&msg_id);
            st.outbox.retain(|o| o.msg_id != id);
            st.outbox_gen += 1;
            return Err(e);
        }
        Ok(hex(&msg_id))
    }

    /// Fetch `path` from `to`'s published site.
    pub async fn fetch(&self, to: &Address, path: &str, timeout: Duration) -> Result<Page> {
        if *to == self.inner.addr {
            return Ok(site::serve(&self.inner.site_dir, path));
        }
        let req_id = rand16();
        let (tx, rx) = oneshot::channel();
        self.inner
            .st
            .lock()
            .unwrap()
            .waiters
            .insert(req_id, (*to, tx));
        if let Err(e) = self.inner.send_tracked(
            to,
            req_id,
            AppMsg::Get {
                req_id,
                path: path.to_string(),
            },
        ) {
            self.inner.st.lock().unwrap().waiters.remove(&req_id);
            return Err(e);
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(AppMsg::Resp {
                status,
                ctype,
                body,
                ..
            })) => Ok(Page {
                status,
                ctype,
                body,
            }),
            _ => {
                let mut st = self.inner.st.lock().unwrap();
                st.waiters.remove(&req_id);
                Inner::forget(&mut st, &req_id);
                bail!("no response from {to} within {}s", timeout.as_secs())
            }
        }
    }

    /// Stop all tasks and close all links.
    pub fn shutdown(&self) {
        self.inner.stopped.store(true, Ordering::SeqCst);
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
        let mut st = self.inner.st.lock().unwrap();
        for (_, mut l) in st.links.drain() {
            if let Some(c) = l.close.take() {
                let _ = c.send(());
            }
        }
        st.routes.clear();
        self.inner.save_known(&mut st);
        drop(st);
        self.inner.persist();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Inner {
    fn log(&self, msg: &str) {
        if self.cfg.verbose {
            let label = if self.cfg.name.is_empty() {
                self.addr.to_string()
            } else {
                self.cfg.name.clone()
            };
            eprintln!("[qxp {label}] {msg}");
        }
    }

    fn make_announce(&self, st: &mut State) -> Announce {
        st.my_seq = now_ms().max(st.my_seq + 1);
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        Announce::originate(&self.id, st.my_seq, &self.cfg.name, seed)
    }

    /// Queue a frame on a link. False if the link is gone, full, or cannot
    /// carry a frame this large (a radio link), so the caller tries another.
    fn send_link(st: &State, link: u64, bytes: Vec<u8>) -> bool {
        match st.links.get(&link) {
            Some(l) => bytes.len() <= l.kind.max_frame() && l.tx.try_send(bytes).is_ok(),
            None => false,
        }
    }

    fn broadcast(st: &State, except: Option<u64>, bytes: &[u8]) {
        for (id, l) in &st.links {
            if Some(*id) != except && bytes.len() <= l.kind.max_frame() {
                let _ = l.tx.try_send(bytes.to_vec());
            }
        }
    }

    fn mark_seen(st: &mut State, id: [u8; 16]) -> bool {
        if !st.seen.insert(id) {
            return false;
        }
        st.seen_order.push_back(id);
        if st.seen_order.len() > SEEN_MAX {
            if let Some(old) = st.seen_order.pop_front() {
                st.seen.remove(&old);
            }
        }
        true
    }

    /// Recent delivery failures toward `dst` through `peer`.
    fn penalty(st: &State, dst: &Address, peer: &Address) -> u8 {
        st.penalty
            .get(&(*dst, *peer))
            .filter(|(_, at)| at.elapsed() < PENALTY_FORGET)
            .map_or(0, |p| p.0)
    }

    /// Record that traffic to `dst` through `peer` was not answered.
    fn punish(st: &mut State, dst: &Address, peer: &Address) {
        let key = (*dst, *peer);
        if !st.penalty.contains_key(&key) && st.penalty.len() >= MAX_PENALTIES {
            st.penalty
                .retain(|_, (_, at)| at.elapsed() < PENALTY_FORGET);
            if st.penalty.len() >= MAX_PENALTIES {
                return;
            }
        }
        let fails = Self::penalty(st, dst, peer).saturating_add(1).min(8);
        st.penalty.insert(key, (fails, Instant::now()));
    }

    /// Usable next hops toward `dst`, best first: fewest recent delivery
    /// failures, then latest announce, then fewest hops (a serial or radio
    /// link counts as `SERIAL_COST` extra hops). Returns real hop counts.
    fn next_hops(st: &State, dst: &Address) -> Vec<(u64, Address, u8)> {
        let Some(paths) = st.routes.get(dst) else {
            return vec![];
        };
        let latest = paths.iter().map(|p| p.seq).max().unwrap_or(0);
        let mut v: Vec<(u8, bool, u8, u64, Address, u8)> = paths
            .iter()
            .filter_map(|p| {
                let l = st.links.get(&p.link)?;
                let cost = match l.kind {
                    LinkKind::Tcp => p.hops,
                    LinkKind::Serial { .. } => p.hops.saturating_add(SERIAL_COST),
                };
                Some((
                    Self::penalty(st, dst, &l.peer_addr),
                    p.seq < latest,
                    cost,
                    p.link,
                    l.peer_addr,
                    p.hops,
                ))
            })
            .collect();
        v.sort();
        v.into_iter().map(|(_, _, _, l, a, h)| (l, a, h)).collect()
    }

    /// Send a packet over the best next hop that takes it, or queue it.
    /// Never sends it back over the link it arrived on (`from_link`) or to
    /// its own sender, which would only loop it. Returns the next hop used.
    fn forward(&self, st: &mut State, data: Data, from_link: Option<u64>) -> Option<Address> {
        let f = framed(&Frame::Data(data.clone()));
        for (link, peer, _) in Self::next_hops(st, &data.dst) {
            if Some(link) == from_link || peer == data.src {
                continue;
            }
            if Self::send_link(st, link, f.clone()) {
                return Some(peer);
            }
        }
        self.enqueue(st, data);
        None
    }

    fn enqueue(&self, st: &mut State, data: Data) {
        push_queue(st, data, Instant::now());
    }

    /// Send queued packets that now have a route (all destinations if `only` is `None`).
    fn flush_queue(&self, st: &mut State, only: Option<Address>) {
        let pending: Vec<Queued> = st.queue.drain(..).collect();
        let before = pending.len();
        st.queue_bytes = 0;
        for q in pending {
            let expired = q.at.elapsed() > QUEUE_MAX_AGE;
            let target = only.map_or(true, |a| a == q.data.dst);
            if expired {
                continue;
            }
            if target {
                let f = framed(&Frame::Data(q.data.clone()));
                let src = q.data.src;
                let sent = Self::next_hops(st, &q.data.dst)
                    .into_iter()
                    .find(|(link, peer, _)| *peer != src && Self::send_link(st, *link, f.clone()));
                if let Some((_, peer, _)) = sent {
                    // A tracked packet leaves the queue: start its receipt timer.
                    if let Some(tok) = st.pkt_token.get(&q.data.id).copied() {
                        if let Some(i) = st.inflight.get_mut(&tok) {
                            i.peer = Some(peer);
                            i.sent = Instant::now();
                        }
                    }
                    continue;
                }
            }
            st.queue_bytes += q.data.ct.len() + 100;
            st.queue.push_back(q);
        }
        if st.queue.len() != before {
            st.queue_gen += 1;
        }
    }

    fn seal_for(&self, to: &Address, msg: &AppMsg) -> Result<Data> {
        let pubid = {
            let st = self.st.lock().unwrap();
            st.known.get(to).map(|k| k.id).ok_or_else(|| {
                anyhow!("unknown address {to}: no announce from it has been seen yet")
            })?
        };
        e2e::seal(&self.id, &pubid, rand16(), msg)
    }

    /// Send `msg` and track it until the receipt for `token` comes back,
    /// re-sending over other paths when it does not (see module docs).
    fn send_tracked(&self, to: &Address, token: [u8; 16], msg: AppMsg) -> Result<()> {
        self.send_tracked_for(to, token, msg, self.cfg.ack_timeout)
    }

    /// As `send_tracked`, waiting `wait` for the receipt before re-sending.
    fn send_tracked_for(
        &self,
        to: &Address,
        token: [u8; 16],
        msg: AppMsg,
        wait: Duration,
    ) -> Result<()> {
        let mut st = self.st.lock().unwrap();
        self.track_locked(&mut st, to, token, msg)?;
        if let Some(i) = st.inflight.get_mut(&token) {
            i.wait = wait;
        }
        Ok(())
    }

    fn track_locked(
        &self,
        st: &mut State,
        to: &Address,
        token: [u8; 16],
        msg: AppMsg,
    ) -> Result<()> {
        let pubid = st.known.get(to).map(|k| k.id).ok_or_else(|| {
            anyhow!("unknown address {to}: no announce from it has been seen yet")
        })?;
        let data = e2e::seal(&self.id, &pubid, rand16(), &msg)?;
        Self::mark_seen(st, data.id);
        let pkt = data.id;
        let peer = self.forward(st, data, None);
        if st.inflight.len() >= MAX_INFLIGHT {
            let oldest = st
                .inflight
                .iter()
                .min_by_key(|(_, i)| i.created)
                .map(|(t, _)| *t);
            if let Some(t) = oldest {
                Self::forget(st, &t);
            }
        }
        let now = Instant::now();
        st.pkt_token.insert(pkt, token);
        st.inflight.insert(
            token,
            Inflight {
                dst: *to,
                msg,
                pkt,
                peer,
                sent: now,
                sends: 1,
                created: now,
                wait: self.cfg.ack_timeout,
            },
        );
        Ok(())
    }

    /// Stop tracking `token`.
    fn forget(st: &mut State, token: &[u8; 16]) -> Option<Inflight> {
        let i = st.inflight.remove(token)?;
        st.pkt_token.remove(&i.pkt);
        Some(i)
    }

    /// A receipt for `token` arrived from `from`: the path worked.
    fn settle(st: &mut State, token: &[u8; 16], from: &Address) {
        if st.inflight.get(token).is_some_and(|i| i.dst == *from) {
            if let Some(Inflight { peer: Some(p), .. }) = Self::forget(st, token) {
                st.penalty.remove(&(*from, p));
            }
        }
    }

    /// Answer a request from `to`. Sent over up to `paths` next hops. If the
    /// same request was answered before, the requester evidently did not get
    /// that answer, so the next hop used then is marked as failing first.
    fn reply(&self, to: &Address, token: [u8; 16], msg: &AppMsg, paths: usize) -> Result<()> {
        let data = self.seal_for(to, msg)?;
        let mut st = self.st.lock().unwrap();
        if let Some(prev) = st.replied.get(&(*to, token)).copied() {
            Self::punish(&mut st, to, &prev);
            self.log(&format!(
                "repeat request from {to}: answer via {prev} was lost"
            ));
        }
        Self::mark_seen(&mut st, data.id);
        let f = framed(&Frame::Data(data.clone()));
        let mut first = None;
        let mut sent = 0;
        for (link, peer, _) in Self::next_hops(&st, to) {
            if sent == paths {
                break;
            }
            if Self::send_link(&st, link, f.clone()) {
                first.get_or_insert(peer);
                sent += 1;
            }
        }
        if sent == 0 {
            self.enqueue(&mut st, data);
        }
        if let Some(p) = first {
            if st.replied.len() >= MAX_INFLIGHT {
                st.replied.clear();
            }
            st.replied.insert((*to, token), p);
        }
        Ok(())
    }

    /// Re-send tracked messages whose receipt is overdue, avoiding the next
    /// hop that failed.
    fn retry_due(&self) {
        let mut st = self.st.lock().unwrap();
        let stale: Vec<[u8; 16]> = st
            .inflight
            .iter()
            .filter(|(_, i)| i.peer.is_none() && i.created.elapsed() > QUEUE_MAX_AGE)
            .map(|(t, _)| *t)
            .collect();
        for t in stale {
            Self::forget(&mut st, &t);
        }
        let due: Vec<[u8; 16]> = st
            .inflight
            .iter()
            .filter(|(_, i)| i.peer.is_some() && i.sent.elapsed() >= i.wait)
            .map(|(t, _)| *t)
            .collect();
        for t in due {
            let Some(i) = st.inflight.get(&t) else {
                continue;
            };
            let (dst, sends, msg, old_pkt) = (i.dst, i.sends, i.msg.clone(), i.pkt);
            if let Some(peer) = i.peer {
                Self::punish(&mut st, &dst, &peer);
                self.log(&format!("no receipt from {dst} via {peer}"));
            }
            let pubid = st.known.get(&dst).map(|k| k.id);
            let resealed = pubid.and_then(|id| e2e::seal(&self.id, &id, rand16(), &msg).ok());
            let (Some(data), true) = (resealed, sends < MAX_SENDS) else {
                Self::forget(&mut st, &t);
                let wait = outbox_item(&mut st, &t)
                    .filter(|o| o.status == Delivery::Pending)
                    .map(|o| o.rounds)
                    .map(|rounds| self.redeliver_wait(rounds));
                match wait {
                    Some(wait) => {
                        if let Some(o) = outbox_item(&mut st, &t) {
                            o.next_try_ms = now_ms().saturating_add(ms(wait));
                        }
                        st.outbox_gen += 1;
                        self.log(&format!(
                            "no receipt from {dst} after {sends} sends; next round in {}s",
                            wait.as_secs()
                        ));
                    }
                    None => self.log(&format!(
                        "giving up on a packet to {dst} after {sends} sends"
                    )),
                }
                continue;
            };
            st.pkt_token.remove(&old_pkt);
            Self::mark_seen(&mut st, data.id);
            let pkt = data.id;
            let peer = self.forward(&mut st, data, None);
            st.pkt_token.insert(pkt, t);
            if let Some(i) = st.inflight.get_mut(&t) {
                i.pkt = pkt;
                i.peer = peer;
                i.sent = Instant::now();
                i.sends += 1;
            }
            if let Some(o) = outbox_item(&mut st, &t) {
                o.sends += 1;
                st.outbox_gen += 1;
            }
        }
        self.redeliver(&mut st);
    }

    /// Expire pending messages past their deadline, and start a new round of
    /// sends for those whose wait is over and that are not being sent now.
    fn redeliver(&self, st: &mut State) {
        let now = now_ms();
        let mut expired = vec![];
        let mut due = vec![];
        for o in st.outbox.iter().filter(|o| o.status == Delivery::Pending) {
            let Some(tok) = unhex16(&o.msg_id) else {
                continue;
            };
            if now >= o.expires_ms {
                expired.push(tok);
            } else if now >= o.next_try_ms && !st.inflight.contains_key(&tok) {
                due.push(tok);
            }
        }
        for tok in expired {
            if let Some(i) = Self::forget(st, &tok) {
                // Our own copy may still wait in the queue: drop it too.
                st.queue.retain(|q| q.data.id != i.pkt);
                st.queue_bytes = st.queue.iter().map(|q| q.data.ct.len() + 100).sum();
                st.queue_gen += 1;
            }
            if let Some(o) = outbox_item(st, &tok) {
                o.status = Delivery::Expired;
                self.log(&format!(
                    "message {} to {} expired after {} sends",
                    o.msg_id, o.to, o.sends
                ));
            }
            st.outbox_gen += 1;
        }
        for tok in due {
            let Some(o) = outbox_item(st, &tok) else {
                continue;
            };
            let (to, time_ms, text, rounds) = (o.to, o.time_ms, o.text.clone(), o.rounds);
            let msg = AppMsg::Text {
                msg_id: tok,
                time_ms,
                text,
            };
            let started = self.track_locked(st, &to, tok, msg).is_ok();
            let rounds = rounds + u32::from(started);
            let next = now.saturating_add(ms(self.redeliver_wait(rounds.max(1))));
            if let Some(o) = outbox_item(st, &tok) {
                o.rounds = rounds;
                o.sends += u32::from(started);
                o.next_try_ms = next;
            }
            st.outbox_gen += 1;
            if started {
                self.log(&format!("retrying message to {to} (round {rounds})"));
            }
        }
    }

    /// Wait before redelivery round `rounds + 1`: 4 × `ack_timeout`,
    /// doubling each round, at most `REDELIVER_MAX`.
    fn redeliver_wait(&self, rounds: u32) -> Duration {
        let shift = rounds.saturating_sub(1).min(20);
        (self.cfg.ack_timeout * 4)
            .checked_mul(1 << shift)
            .map_or(REDELIVER_MAX, |d| d.min(REDELIVER_MAX))
    }

    /// Write the queue and outbox if they changed since they were last written.
    fn persist(&self) {
        let written = *self.written.lock().unwrap();
        let (queue, outbox) = {
            let st = self.st.lock().unwrap();
            let q = (st.queue_gen != written.0).then(|| (st.queue_gen, encode_queue(&st)));
            let o = (st.outbox_gen != written.1)
                .then(|| serde_json::to_vec_pretty(&st.outbox).ok())
                .flatten()
                .map(|j| (st.outbox_gen, j));
            (q, o)
        };
        // Held while writing, so an older snapshot never replaces a newer one.
        let mut w = self.written.lock().unwrap();
        let dir = &self.cfg.data_dir;
        if let Some((g, b)) = queue.filter(|(g, _)| *g > w.0) {
            match write_atomic(dir, "queue.bin", &b) {
                Ok(()) => w.0 = g,
                Err(e) => self.log(&format!("could not save queue: {e}")),
            }
        }
        if let Some((g, b)) = outbox.filter(|(g, _)| *g > w.1) {
            match write_atomic(dir, "outbox.json", &b) {
                Ok(()) => w.1 = g,
                Err(e) => self.log(&format!("could not save outbox: {e}")),
            }
        }
    }

    /// Remove every path that uses `link`.
    fn drop_link_routes(st: &mut State, link: u64) {
        for ps in st.routes.values_mut() {
            ps.retain(|p| p.link != link);
        }
        st.routes.retain(|_, ps| !ps.is_empty());
    }

    fn learn(&self, st: &mut State, id: PublicId, name: Option<&str>) {
        let a = id.address();
        if !st.known.contains_key(&a) && st.known.len() >= KNOWN_MAX {
            return;
        }
        let k = st.known.entry(a).or_insert_with(|| Known {
            id,
            name: String::new(),
            last_seq: 0,
            announce: None,
            last_seen_ms: 0,
            last_accept: None,
            alt_sent: 0,
        });
        if let Some(n) = name {
            k.name = n.to_string();
        }
        k.last_seen_ms = now_ms();
        st.known_dirty = true;
    }

    fn handle_announce(&self, link: u64, a: Announce) {
        // Checks the signature and the hop-count hash chain.
        if !a.verify() {
            return;
        }
        let addr = a.id.address();
        if addr == self.addr {
            return;
        }
        let mut st = self.st.lock().unwrap();
        if !st.known.contains_key(&addr) {
            if st.known.len() >= KNOWN_MAX {
                return; // directory full
            }
            // Each link may introduce only so many new identities per second.
            let allowed = st
                .links
                .get_mut(&link)
                .is_some_and(|l| l.new_ids.try_take(1.0));
            if !allowed {
                return;
            }
        }
        if let Some(k) = st.known.get(&addr) {
            if a.seq < k.last_seq {
                return; // stale
            }
            // A new sequence number from one origin at most every MIN_ANNOUNCE_GAP.
            if a.seq > k.last_seq
                && k.last_accept
                    .is_some_and(|t| t.elapsed() < MIN_ANNOUNCE_GAP)
            {
                return;
            }
        }
        // Better than every path we have: flood it on.
        let better = match st
            .routes
            .get(&addr)
            .and_then(|ps| ps.iter().map(|p| (p.seq, std::cmp::Reverse(p.hops))).max())
        {
            None => true,
            Some((seq, std::cmp::Reverse(hops))) => a.seq > seq || (a.seq == seq && a.hops < hops),
        };
        // Record the freshest signed announce for this identity.
        let fresher = st.known.get(&addr).map_or(true, |k| a.seq > k.last_seq);
        if fresher || better {
            self.learn(&mut st, a.id, Some(&a.name));
            let Some(k) = st.known.get_mut(&addr) else {
                return;
            };
            if a.seq > k.last_seq {
                k.last_accept = Some(Instant::now());
            }
            if a.seq >= k.last_seq {
                k.last_seq = a.seq;
                k.announce = Some(a.clone());
            }
        }
        if !st.known.contains_key(&addr) {
            return; // directory full
        }
        // Remember this link as one path to `addr`.
        let path = Path {
            link,
            hops: a.hops,
            seq: a.seq,
            proof: a.proof,
            refreshed: Instant::now(),
        };
        let paths = st.routes.entry(addr).or_default();
        let new_route = paths.is_empty();
        let rank = |p: &Path| (p.seq, std::cmp::Reverse(p.hops));
        if let Some(p) = paths.iter_mut().find(|p| p.link == link) {
            if rank(&path) >= rank(p) {
                *p = path;
            }
        } else if paths.len() < MAX_PATHS {
            paths.push(path);
        } else if let Some(worst) = paths.iter_mut().min_by_key(|p| rank(p)) {
            if rank(&path) > rank(worst) {
                *worst = path;
            }
        }
        if new_route {
            self.log(&format!("route to {addr} ({}) at {} hops", a.name, a.hops));
            self.flush_queue(&mut st, Some(addr));
            // Messages to `addr` waiting for their next round go now.
            let mut woke = false;
            for o in st
                .outbox
                .iter_mut()
                .filter(|o| o.to == addr && o.status == Delivery::Pending && o.next_try_ms > 0)
            {
                o.next_try_ms = 0;
                woke = true;
            }
            if woke {
                st.outbox_gen += 1;
            }
        }
        if !better {
            // Split horizon means our best next hop never hears this round's
            // announce from us. Offer it this alternative once, so it learns
            // a path through us that does not lead back through itself.
            let best = st
                .routes
                .get(&addr)
                .and_then(|ps| ps.iter().max_by_key(|p| rank(p)))
                .map(|p| (p.link, p.seq));
            if let Some((best_link, best_seq)) = best {
                let offer = best_link != link
                    && best_seq == a.seq
                    && st.known.get(&addr).is_some_and(|k| k.alt_sent < a.seq);
                if offer {
                    if let Some(k) = st.known.get_mut(&addr) {
                        k.alt_sent = a.seq;
                    }
                    if let Some(fwd) = a.forwarded() {
                        Self::send_link(&st, best_link, framed(&Frame::Announce(fwd)));
                    }
                }
            }
            return;
        }
        if let Some(fwd) = a.forwarded() {
            Self::broadcast(&st, Some(link), &framed(&Frame::Announce(fwd)));
        }
    }

    fn handle_data(self: &Arc<Self>, link: u64, data: Data) {
        {
            let mut st = self.st.lock().unwrap();
            if !Self::mark_seen(&mut st, data.id) {
                return;
            }
            if data.dst != self.addr {
                if data.ttl <= 1 {
                    return;
                }
                let d = Data {
                    ttl: data.ttl - 1,
                    ..data
                };
                let _ = self.forward(&mut st, d, Some(link));
                return;
            }
        }
        let (sender, msg) = match e2e::open(&self.id, &data) {
            Ok(x) => x,
            Err(e) => {
                self.log(&format!(
                    "dropped undecryptable packet from {}: {e}",
                    data.src
                ));
                return;
            }
        };
        {
            let mut st = self.st.lock().unwrap();
            self.learn(&mut st, sender, None);
        }
        let from = sender.address();
        match msg {
            AppMsg::Text {
                msg_id,
                time_ms,
                text,
            } => {
                if self.cfg.contacts_only {
                    let mut st = self.st.lock().unwrap();
                    if !st.contacts.contains_key(&from) {
                        st.blocked += 1;
                        drop(st);
                        self.log(&format!("dropped message from non-contact {from}"));
                        return;
                    }
                }
                self.store_inbox(&sender, msg_id, time_ms, &text);
                let _ = self.reply(&from, msg_id, &AppMsg::Ack { msg_id }, RECEIPT_PATHS);
            }
            AppMsg::Ack { msg_id } => {
                let id = hex(&msg_id);
                let mut st = self.st.lock().unwrap();
                Self::settle(&mut st, &msg_id, &from);
                let mut changed = false;
                for o in st
                    .outbox
                    .iter_mut()
                    .filter(|o| o.msg_id == id && o.to == from && !o.delivered)
                {
                    // Also when it had expired: the receipt proves delivery.
                    o.delivered = true;
                    o.status = Delivery::Delivered;
                    o.delivered_ms = Some(now_ms());
                    changed = true;
                }
                if changed {
                    st.outbox_gen += 1;
                }
            }
            AppMsg::Get { req_id, path } => {
                let me = self.clone();
                // File I/O off the async workers.
                tokio::task::spawn_blocking(move || {
                    let p = site::serve(&me.site_dir, &path);
                    let resp = AppMsg::Resp {
                        req_id,
                        status: p.status,
                        ctype: p.ctype,
                        body: p.body,
                    };
                    if let Err(e) = me.reply(&from, req_id, &resp, 1) {
                        me.log(&format!("could not answer {from}: {e}"));
                    }
                });
            }
            AppMsg::BlockGet { .. } => self.serve_blocks(from, msg),
            AppMsg::NameGet { .. } => self.serve_name(from, msg),
            AppMsg::JobSubmit { .. } | AppMsg::JobQuery { .. } => self.serve_job(from, msg),
            AppMsg::Resp { req_id, .. }
            | AppMsg::Blocks { req_id, .. }
            | AppMsg::Name { req_id, .. }
            | AppMsg::JobStatus { req_id, .. } => {
                let mut st = self.st.lock().unwrap();
                Self::settle(&mut st, &req_id, &from);
                // Only the node asked may answer.
                if st.waiters.get(&req_id).is_some_and(|(to, _)| *to == from) {
                    if let Some((_, w)) = st.waiters.remove(&req_id) {
                        let _ = w.send(msg);
                    }
                }
            }
        }
    }

    fn store_inbox(&self, sender: &PublicId, msg_id: [u8; 16], time_ms: u64, text: &str) {
        let from = sender.address();
        let mut st = self.st.lock().unwrap();
        let id = hex(&msg_id);
        if !st.inbox_ids.insert(format!("{from}/{id}")) {
            return; // duplicate delivery
        }
        let from_name = st
            .known
            .get(&from)
            .map(|k| k.name.clone())
            .unwrap_or_default();
        let contact = st.contacts.get(&from).cloned().unwrap_or_default();
        let item = InboxItem {
            msg_id: id,
            from,
            from_name,
            contact,
            time_ms,
            received_ms: now_ms(),
            text: text.to_string(),
        };
        if let Ok(line) = serde_json::to_string(&item) {
            let path = self.cfg.data_dir.join("inbox.jsonl");
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(f, "{line}");
            }
        }
        self.log(&format!("message from {from}"));
        st.inbox.push(item);
    }

    fn save_known(&self, st: &mut State) {
        if !st.known_dirty {
            return;
        }
        let map: HashMap<String, KnownDisk> = st
            .known
            .iter()
            .map(|(a, k)| {
                (
                    a.to_string(),
                    KnownDisk {
                        ed: hex(&k.id.ed),
                        x: hex(&k.id.x),
                        name: k.name.clone(),
                        last_seen_ms: k.last_seen_ms,
                    },
                )
            })
            .collect();
        if let Ok(json) = serde_json::to_vec_pretty(&map) {
            let tmp = self.cfg.data_dir.join("directory.json.tmp");
            if write_private(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, self.cfg.data_dir.join("directory.json"));
            }
        }
        st.known_dirty = false;
    }

    /// Register an authenticated link. Returns its id, or `None` if it
    /// duplicates an existing TCP link that wins the tie-break. A serial
    /// link is never a duplicate: each port is its own physical path, and
    /// it may run beside a TCP link to the same peer.
    fn register(
        &self,
        peer: PublicId,
        initiator: bool,
        remote: String,
        kind: LinkKind,
        tx: mpsc::Sender<Vec<u8>>,
        close: oneshot::Sender<()>,
    ) -> Option<u64> {
        if self.stopped.load(Ordering::SeqCst) {
            return None;
        }
        let peer_addr = peer.address();
        let mut st = self.st.lock().unwrap();
        if st.links.len() >= MAX_LINKS && !st.links.values().any(|l| l.peer_addr == peer_addr) {
            self.log(&format!(
                "refused link from {peer_addr}: {MAX_LINKS} links already"
            ));
            return None;
        }
        let new_opener = if initiator { self.addr } else { peer_addr };
        let dup = st
            .links
            .iter()
            .find(|(_, l)| {
                kind == LinkKind::Tcp && l.kind == LinkKind::Tcp && l.peer_addr == peer_addr
            })
            .map(|(id, l)| (*id, l.opener(self.addr)));
        if let Some((old_id, old_opener)) = dup {
            // Both ends apply the same rule: keep the link opened by the lower address.
            if new_opener >= old_opener {
                return None;
            }
            if let Some(mut old) = st.links.remove(&old_id) {
                if let Some(c) = old.close.take() {
                    let _ = c.send(());
                }
            }
            Self::drop_link_routes(&mut st, old_id);
        }
        let id = st.next_link;
        st.next_link += 1;
        st.links.insert(
            id,
            Link {
                peer_addr,
                tx,
                close: Some(close),
                initiator,
                remote: remote.clone(),
                kind,
                since: Instant::now(),
                new_ids: Bucket::new(LINK_NEW_IDS_PER_SEC, LINK_NEW_IDS_BURST),
            },
        );
        st.dialing.remove(&peer_addr);
        self.learn(&mut st, peer, None);
        // Introduce ourselves and share what we know.
        let mine = self.make_announce(&mut st);
        Self::send_link(&st, id, framed(&Frame::Announce(mine)));
        let table: Vec<Announce> = st
            .routes
            .iter()
            .filter_map(|(a, ps)| {
                let best = ps
                    .iter()
                    .max_by_key(|p| (p.seq, std::cmp::Reverse(p.hops)))?;
                let ann = st.known.get(a)?.announce.clone()?;
                (ann.seq == best.seq).then_some(())?;
                Announce {
                    hops: best.hops,
                    proof: best.proof,
                    ..ann
                }
                .forwarded()
            })
            .collect();
        for a in table {
            Self::send_link(&st, id, framed(&Frame::Announce(a)));
        }
        self.log(&format!("link up with {peer_addr} ({remote})"));
        Some(id)
    }

    fn unregister(&self, id: u64) {
        let mut st = self.st.lock().unwrap();
        if let Some(l) = st.links.remove(&id) {
            Self::drop_link_routes(&mut st, id);
            self.log(&format!("link down with {}", l.peer_addr));
        }
    }
}

/// Serve an authenticated link until it closes.
async fn serve_link(
    inner: Arc<Inner>,
    est: Established,
    initiator: bool,
    remote: SocketAddr,
) -> Result<()> {
    let Established {
        mut read,
        mut write,
        peer,
        ..
    } = est;
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(LINK_QUEUE);
    let (close_tx, mut close_rx) = oneshot::channel();
    let Some(link_id) = inner.register(
        peer,
        initiator,
        remote.to_string(),
        LinkKind::Tcp,
        tx,
        close_tx,
    ) else {
        return Ok(()); // duplicate link, or link limit reached
    };
    let writer = tokio::spawn(async move {
        while let Some(buf) = rx.recv().await {
            if write.send(&buf).await.is_err() {
                break;
            }
        }
    });
    // Inbound budgets apply backpressure: an over-eager peer is slowed down,
    // which in turn fills its TCP window and throttles it at the source.
    let mut frames = Bucket::new(LINK_FRAMES_PER_SEC, 2.0 * LINK_FRAMES_PER_SEC);
    let mut bytes = Bucket::new(LINK_BYTES_PER_SEC, 2.0 * LINK_BYTES_PER_SEC);
    let result = loop {
        tokio::select! {
            _ = &mut close_rx => break Ok(()),
            f = read.recv() => match f {
                Ok((frame, len)) => {
                    let wait = frames.take_debt(1.0).max(bytes.take_debt(len as f64));
                    if !wait.is_zero() {
                        tokio::time::sleep(wait).await;
                    }
                    match frame {
                        Frame::Announce(a) => inner.handle_announce(link_id, a),
                        Frame::Data(d) => inner.handle_data(link_id, d),
                        _ => break Err(anyhow!("unexpected handshake frame")),
                    }
                }
                Err(e) => break Err(e),
            }
        }
    };
    inner.unregister(link_id);
    writer.abort();
    result
}

/// Handshake on an outbound connection, then serve it.
async fn run_outbound(inner: Arc<Inner>, stream: TcpStream) -> Result<()> {
    let remote = stream.peer_addr()?;
    let est = link::handshake(
        stream,
        &inner.id,
        inner.listen_port,
        true,
        HANDSHAKE_TIMEOUT,
    )
    .await?;
    serve_link(inner, est, true, remote).await
}

/// Releases a pending-handshake slot for an IP when dropped.
struct PendingSlot {
    inner: Arc<Inner>,
    ip: IpAddr,
}

impl Drop for PendingSlot {
    fn drop(&mut self) {
        let mut st = self.inner.st.lock().unwrap();
        if let Some(n) = st.pending_ips.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                st.pending_ips.remove(&self.ip);
            }
        }
    }
}

async fn accept_loop(inner: Arc<Inner>, listener: TcpListener) {
    let pending = Arc::new(Semaphore::new(MAX_PENDING));
    loop {
        let Ok((stream, remote)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        // Bound unauthenticated work: overall and per source address.
        let Ok(permit) = pending.clone().try_acquire_owned() else {
            continue; // drop the connection
        };
        {
            let mut st = inner.st.lock().unwrap();
            let n = st.pending_ips.entry(remote.ip()).or_insert(0);
            if *n >= MAX_PENDING_PER_IP {
                continue;
            }
            *n += 1;
        }
        let slot = PendingSlot {
            inner: inner.clone(),
            ip: remote.ip(),
        };
        let inner = inner.clone();
        tokio::spawn(async move {
            let hs = link::handshake(
                stream,
                &inner.id,
                inner.listen_port,
                false,
                HANDSHAKE_TIMEOUT,
            )
            .await;
            drop(permit);
            drop(slot);
            let r = match hs {
                Ok(est) => serve_link(inner.clone(), est, false, remote).await,
                Err(e) => Err(e),
            };
            if let Err(e) = r {
                inner.log(&format!("inbound link from {remote} ended: {e}"));
            }
        });
    }
}

async fn dial_loop(inner: Arc<Inner>, target: String) {
    let mut backoff = Duration::from_secs(1);
    loop {
        if inner.stopped.load(Ordering::SeqCst) {
            return;
        }
        let started = Instant::now();
        match tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&target)).await {
            Ok(Ok(s)) => {
                if let Err(e) = run_outbound(inner.clone(), s).await {
                    inner.log(&format!("link to {target} ended: {e}"));
                }
            }
            Ok(Err(e)) => inner.log(&format!("dial {target}: {e}")),
            Err(_) => inner.log(&format!("dial {target}: timeout")),
        }
        if started.elapsed() > Duration::from_secs(30) {
            backoff = Duration::from_secs(1);
        } else {
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
        tokio::time::sleep(backoff).await;
    }
}

async fn tick_loop(inner: Arc<Inner>) {
    let iv = inner.cfg.announce_interval;
    let mut t = tokio::time::interval(iv);
    loop {
        t.tick().await;
        let mut st = inner.st.lock().unwrap();
        let mine = inner.make_announce(&mut st);
        Inner::broadcast(&st, None, &framed(&Frame::Announce(mine)));
        let ttl = iv * 3;
        for ps in st.routes.values_mut() {
            ps.retain(|p| p.refreshed.elapsed() < ttl);
        }
        st.routes.retain(|_, ps| !ps.is_empty());
        inner.flush_queue(&mut st, None);
        inner.save_known(&mut st);
    }
}

async fn persist_loop(inner: Arc<Inner>) {
    let mut t = tokio::time::interval(PERSIST_EVERY);
    loop {
        t.tick().await;
        let me = inner.clone();
        let _ = tokio::task::spawn_blocking(move || me.persist()).await;
    }
}

async fn retry_loop(inner: Arc<Inner>) {
    let iv = (inner.cfg.ack_timeout / 4).max(Duration::from_millis(50));
    let mut t = tokio::time::interval(iv);
    loop {
        t.tick().await;
        inner.retry_due();
    }
}

/// Bind the discovery port with address/port reuse, so several nodes on one
/// host (or another program) can share it; each socket gets every broadcast.
fn bind_discovery(port: u16) -> Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    let bind: SocketAddr = ([0, 0, 0, 0], port).into();
    s.bind(&bind.into())?;
    // Also listen on an administratively scoped multicast group: some
    // networks pass multicast but not broadcast, and vice versa.
    let _ = s.join_multicast_v4(&DISCOVERY_GROUP, &std::net::Ipv4Addr::UNSPECIFIED);
    let _ = s.set_multicast_ttl_v4(1);
    let _ = s.set_multicast_loop_v4(true);
    Ok(UdpSocket::from_std(s.into())?)
}

/// Multicast group for LAN discovery beacons (RFC 2365 organization-local scope).
pub const DISCOVERY_GROUP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(239, 255, 71, 88);

/// This host's IPv4 LAN interfaces: (name, address, broadcast address).
/// Loopback and point-to-point links are left out.
fn lan_interfaces() -> Vec<(String, std::net::Ipv4Addr, std::net::Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() && !i.is_p2p => {
                let bc = a.broadcast.unwrap_or_else(|| {
                    std::net::Ipv4Addr::from(u32::from(a.ip) | !u32::from(a.netmask))
                });
                (bc != a.ip).then(|| (i.name.clone(), a.ip, bc))
            }
            _ => None,
        })
        .collect()
}

/// LAN discovery: send `QXP0 || address || tcp_port` as a beacon, and dial
/// nodes we hear.
///
/// Beacons go out on every LAN interface separately: to that subnet's
/// broadcast address and to the multicast group with that interface chosen.
/// A LAN with no router has no default route, and then the limited
/// broadcast address (255.255.255.255) and default-interface multicast both
/// fail; per-interface sending does not depend on a default route.
async fn discovery_loop(inner: Arc<Inner>, sock: UdpSocket, port: u16) {
    let mut beacon = BEACON_MAGIC.to_vec();
    beacon.extend_from_slice(&inner.addr.0);
    beacon.extend_from_slice(&inner.listen_port.to_be_bytes());
    let mut t = tokio::time::interval(Duration::from_secs(5));
    let mut buf = [0u8; 64];
    let mut joined: HashSet<std::net::Ipv4Addr> = HashSet::new();
    let mut warned: HashSet<String> = HashSet::new();
    loop {
        tokio::select! {
            _ = t.tick() => {
                let mut report = vec![];
                for (name, ip, bc) in lan_interfaces() {
                    let sref = socket2::SockRef::from(&sock);
                    let mut errs = vec![];
                    if !joined.contains(&ip) {
                        match sref.join_multicast_v4(&DISCOVERY_GROUP, &ip) {
                            // In use: already joined there (default interface at bind).
                            Ok(()) => { joined.insert(ip); }
                            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => { joined.insert(ip); }
                            Err(e) => errs.push(format!("join: {e}")),
                        }
                    }
                    if let Err(e) = sock.send_to(&beacon, (bc, port)).await {
                        errs.push(format!("broadcast: {e}"));
                    }
                    let mc = match sref.set_multicast_if_v4(&ip) {
                        Ok(()) => sock.send_to(&beacon, (DISCOVERY_GROUP, port)).await.map(|_| ()),
                        Err(e) => Err(e),
                    };
                    if let Err(e) = mc {
                        errs.push(format!("multicast: {e}"));
                    }
                    let line = if errs.is_empty() {
                        format!("{name} {ip} -> {bc}: ok")
                    } else {
                        format!("{name} {ip} -> {bc}: {}", errs.join("; "))
                    };
                    if !errs.is_empty() && warned.insert(line.clone()) {
                        inner.log(&format!("discovery on {line}"));
                    }
                    report.push(line);
                }
                // Also the limited broadcast, for hosts whose interfaces could
                // not be listed. Fails harmlessly without a default route.
                let _ = sock.send_to(&beacon, ("255.255.255.255", port)).await;
                if report.is_empty() {
                    report.push("no LAN interface found".into());
                }
                inner.st.lock().unwrap().discovery = report;
            }
            r = sock.recv_from(&mut buf) => {
                let Ok((n, from)) = r else { continue };
                if n != 22 || &buf[..4] != BEACON_MAGIC {
                    continue;
                }
                let mut a = [0u8; 16];
                a.copy_from_slice(&buf[4..20]);
                let peer = Address(a);
                let tcp = u16::from_be_bytes([buf[20], buf[21]]);
                if peer == inner.addr {
                    continue;
                }
                {
                    let mut st = inner.st.lock().unwrap();
                    if st.links.values().any(|l| l.peer_addr == peer)
                        || st.dialing.len() >= MAX_DISCOVERY_DIALS
                        || !st.dialing.insert(peer)
                    {
                        continue;
                    }
                }
                let target = SocketAddr::new(from.ip(), tcp);
                inner.log(&format!("discovered {peer} at {target}"));
                let inner2 = inner.clone();
                tokio::spawn(async move {
                    if let Ok(Ok(s)) = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(target)).await {
                        let _ = run_outbound(inner2.clone(), s).await;
                    }
                    inner2.st.lock().unwrap().dialing.remove(&peer);
                });
            }
        }
    }
}

fn load_known(dir: &std::path::Path, st: &mut State) {
    let Ok(b) = std::fs::read(dir.join("directory.json")) else {
        return;
    };
    let Ok(map) = serde_json::from_slice::<HashMap<String, KnownDisk>>(&b) else {
        return;
    };
    for (a, k) in map {
        let (Ok(addr), Some(ed), Some(x)) = (a.parse::<Address>(), unhex32(&k.ed), unhex32(&k.x))
        else {
            continue;
        };
        let id = PublicId { ed, x };
        if id.address() != addr {
            continue; // corrupt entry
        }
        st.known.insert(
            addr,
            Known {
                id,
                name: k.name,
                last_seq: 0,
                announce: None,
                last_seen_ms: k.last_seen_ms,
                last_accept: None,
                alt_sent: 0,
            },
        );
    }
}

fn load_inbox(dir: &std::path::Path, st: &mut State) {
    let Ok(s) = std::fs::read_to_string(dir.join("inbox.jsonl")) else {
        return;
    };
    for line in s.lines() {
        if let Ok(item) = serde_json::from_str::<InboxItem>(line) {
            st.inbox_ids
                .insert(format!("{}/{}", item.from, item.msg_id));
            st.inbox.push(item);
        }
    }
}

fn load_outbox(dir: &std::path::Path, st: &mut State) {
    let path = dir.join("outbox.json");
    let Ok(b) = std::fs::read(&path) else {
        return;
    };
    match serde_json::from_slice::<Vec<OutboxItem>>(&b) {
        Ok(mut v) => {
            // A restart is a good moment to try again.
            for o in v.iter_mut().filter(|o| o.status == Delivery::Pending) {
                o.next_try_ms = 0;
            }
            let extra = v.len().saturating_sub(OUTBOX_MAX);
            v.drain(..extra);
            st.outbox = v;
        }
        // Keep the unreadable file for the user rather than overwrite it.
        Err(_) => {
            let _ = std::fs::rename(&path, dir.join("outbox.json.bad"));
        }
    }
}

fn load_queue(dir: &std::path::Path, st: &mut State) {
    let path = dir.join("queue.bin");
    // Nothing valid can be this big; refuse rather than read it into memory.
    match std::fs::metadata(&path) {
        Ok(m) if m.len() <= 2 * QUEUE_MAX_BYTES as u64 => {}
        _ => return,
    }
    let Ok(b) = std::fs::read(&path) else {
        return;
    };
    let now = now_ms();
    for (d, at) in decode_queue(&b, now) {
        let age = Duration::from_millis(now.saturating_sub(at));
        let at = Instant::now().checked_sub(age).unwrap_or_else(Instant::now);
        Inner::mark_seen(st, d.id);
        push_queue(st, d, at);
    }
    // Loading is not a change that needs writing back.
    st.queue_gen = 0;
}

fn load_contacts(dir: &std::path::Path) -> HashMap<Address, String> {
    let Ok(b) = std::fs::read(dir.join("contacts.json")) else {
        return HashMap::new();
    };
    serde_json::from_slice::<HashMap<String, String>>(&b)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(a, n)| Some((a.parse().ok()?, n)))
        .collect()
}

fn save_contacts(dir: &std::path::Path, c: &HashMap<Address, String>) -> Result<()> {
    let map: HashMap<String, &String> = c.iter().map(|(a, n)| (a.to_string(), n)).collect();
    let tmp = dir.join("contacts.json.tmp");
    write_private(&tmp, &serde_json::to_vec_pretty(&map)?)?;
    std::fs::rename(&tmp, dir.join("contacts.json"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(n: u8) -> Data {
        Data {
            dst: Address([n; 16]),
            src: Address([n.wrapping_add(1); 16]),
            id: [n; 16],
            ttl: 16,
            eph: [n; 32],
            ct: vec![n; 40 + n as usize],
        }
    }

    #[test]
    fn queue_file_roundtrip_and_expiry() {
        let mut st = State::default();
        push_queue(&mut st, packet(1), Instant::now());
        push_queue(&mut st, packet(2), Instant::now());
        let b = encode_queue(&st);
        let now = now_ms();
        let got = decode_queue(&b, now);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0.id, [1; 16]);
        assert_eq!(got[1].0.ct, packet(2).ct);
        // A day later both are too old to load.
        assert!(decode_queue(&b, now + ms(QUEUE_MAX_AGE) + 60_000).is_empty());
    }

    #[test]
    fn queue_file_decoder_survives_damage() {
        let mut st = State::default();
        for n in 0..5 {
            push_queue(&mut st, packet(n), Instant::now());
        }
        let b = encode_queue(&st);
        let now = now_ms();
        // Every truncation yields a prefix of the packets, never a panic.
        for cut in 0..b.len() {
            assert!(decode_queue(&b[..cut], now).len() <= 5);
        }
        // Flipped bytes and garbage are rejected or cut short, never a panic.
        let mut rng = rand::rngs::OsRng;
        for _ in 0..2000 {
            let mut m = b.clone();
            let i = (rng.next_u32() as usize) % m.len();
            m[i] ^= 1 << (rng.next_u32() % 8);
            let _ = decode_queue(&m, now);
            let mut g = vec![0u8; (rng.next_u32() % 200) as usize];
            rng.fill_bytes(&mut g);
            let _ = decode_queue(&g, now);
        }
        assert!(decode_queue(b"not a queue file", now).is_empty());
    }
}
