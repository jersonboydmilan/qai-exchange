//! The overlay node: links, signed announces, routing, store-and-forward,
//! and the messaging and site applications.
//!
//! Routing is a flooded, signed distance-vector scheme. Each node
//! periodically floods an `Announce` signed with its own key. A node keeps,
//! per destination, the link on which the freshest (highest `seq`) announce
//! arrived with the fewest hops, and forwards `Data` packets along it.
//! Packets with no route wait in a bounded store-and-forward queue until a
//! route appears.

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

use crate::e2e::{self, AppMsg, MAX_TEXT};
use crate::identity::{write_private, Address, Identity, PublicId};
use crate::link::{self, Established};
use crate::site::{self, Page};
use crate::wire::{Announce, Data, Frame, MAX_HOPS, MAX_NAME};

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

/// A sent text message and whether a delivery receipt came back.
#[derive(Clone, Debug, Serialize)]
pub struct OutboxItem {
    pub msg_id: String,
    pub to: Address,
    pub time_ms: u64,
    pub text: String,
    pub delivered: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct LinkInfo {
    pub peer: Address,
    pub name: String,
    pub contact: String,
    pub remote: String,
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

struct Link {
    peer_addr: Address,
    tx: mpsc::Sender<Vec<u8>>,
    close: Option<oneshot::Sender<()>>,
    initiator: bool,
    remote: SocketAddr,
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

struct Route {
    link: u64,
    hops: u8,
    seq: u64,
    refreshed: Instant,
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
}

struct Queued {
    data: Data,
    at: Instant,
}

#[derive(Default)]
struct State {
    links: HashMap<u64, Link>,
    next_link: u64,
    routes: HashMap<Address, Route>,
    known: HashMap<Address, Known>,
    seen: HashSet<[u8; 16]>,
    seen_order: VecDeque<[u8; 16]>,
    queue: VecDeque<Queued>,
    queue_bytes: usize,
    inbox: Vec<InboxItem>,
    inbox_ids: HashSet<String>,
    outbox: Vec<OutboxItem>,
    waiters: HashMap<[u8; 16], oneshot::Sender<Page>>,
    my_seq: u64,
    known_dirty: bool,
    dialing: HashSet<Address>,
    contacts: HashMap<Address, String>,
    blocked: u64,
    pending_ips: HashMap<IpAddr, usize>,
}

struct Inner {
    id: Identity,
    addr: Address,
    cfg: Config,
    site_dir: PathBuf,
    listen_port: u16,
    st: Mutex<State>,
    stopped: AtomicBool,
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
        st.contacts = load_contacts(&cfg.data_dir);

        let inner = Arc::new(Inner {
            id,
            addr,
            cfg: Config {
                name: truncate_name(&cfg.name),
                ..cfg
            },
            site_dir,
            listen_port,
            st: Mutex::new(st),
            stopped: AtomicBool::new(false),
        });
        let node = Node {
            inner: inner.clone(),
            tasks: Mutex::new(vec![]),
        };

        node.spawn(accept_loop(inner.clone(), listener));
        node.spawn(tick_loop(inner.clone()));
        for p in inner.cfg.peers.clone() {
            node.spawn(dial_loop(inner.clone(), p));
        }
        if let Some(port) = inner.cfg.discovery {
            match bind_discovery(port) {
                Ok(sock) => node.spawn(discovery_loop(inner.clone(), sock, port)),
                Err(e) => inner.log(&format!("LAN discovery disabled: {e}")),
            }
        }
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
                remote: l.remote.to_string(),
                initiator: l.initiator,
                up_secs: l.since.elapsed().as_secs(),
            })
            .collect();
        links.sort_by_key(|l| l.peer);
        let mut routes: Vec<RouteInfo> = st
            .routes
            .iter()
            .filter_map(|(a, r)| {
                let via = st.links.get(&r.link)?.peer_addr;
                Some(RouteInfo {
                    addr: *a,
                    name: name_of(a),
                    contact: contact_of(a),
                    hops: r.hops,
                    via,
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
        if *to == self.inner.addr {
            self.inner
                .store_inbox(&self.inner.id.public(), msg_id, time_ms, text);
        } else {
            self.inner.send_app(
                to,
                &AppMsg::Text {
                    msg_id,
                    time_ms,
                    text: text.to_string(),
                },
            )?;
        }
        let item = OutboxItem {
            msg_id: hex(&msg_id),
            to: *to,
            time_ms,
            text: text.to_string(),
            delivered: *to == self.inner.addr,
        };
        self.inner.st.lock().unwrap().outbox.push(item);
        Ok(hex(&msg_id))
    }

    /// Fetch `path` from `to`'s published site.
    pub async fn fetch(&self, to: &Address, path: &str, timeout: Duration) -> Result<Page> {
        if *to == self.inner.addr {
            return Ok(site::serve(&self.inner.site_dir, path));
        }
        let req_id = rand16();
        let (tx, rx) = oneshot::channel();
        self.inner.st.lock().unwrap().waiters.insert(req_id, tx);
        if let Err(e) = self.inner.send_app(
            to,
            &AppMsg::Get {
                req_id,
                path: path.to_string(),
            },
        ) {
            self.inner.st.lock().unwrap().waiters.remove(&req_id);
            return Err(e);
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(p)) => Ok(p),
            _ => {
                self.inner.st.lock().unwrap().waiters.remove(&req_id);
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
        let id = self.id.public();
        let sig = self
            .id
            .sign(&Announce::signed_bytes(&id, st.my_seq, &self.cfg.name));
        Announce {
            id,
            seq: st.my_seq,
            name: self.cfg.name.clone(),
            hops: 0,
            sig,
        }
    }

    fn send_link(st: &State, link: u64, bytes: Vec<u8>) -> bool {
        match st.links.get(&link) {
            Some(l) => l.tx.try_send(bytes).is_ok(),
            None => false,
        }
    }

    fn broadcast(st: &State, except: Option<u64>, bytes: &[u8]) {
        for (id, l) in &st.links {
            if Some(*id) != except {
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

    /// Forward a packet along its route, or queue it.
    fn forward(&self, st: &mut State, data: Data) {
        if let Some(r) = st.routes.get(&data.dst) {
            if Self::send_link(st, r.link, framed(&Frame::Data(data.clone()))) {
                return;
            }
        }
        self.enqueue(st, data);
    }

    fn enqueue(&self, st: &mut State, data: Data) {
        let size = data.ct.len() + 100;
        while !st.queue.is_empty()
            && (st.queue.len() >= QUEUE_MAX_ITEMS || st.queue_bytes + size > QUEUE_MAX_BYTES)
        {
            if let Some(q) = st.queue.pop_front() {
                st.queue_bytes -= q.data.ct.len() + 100;
            }
        }
        st.queue_bytes += size;
        st.queue.push_back(Queued {
            data,
            at: Instant::now(),
        });
    }

    /// Send queued packets that now have a route (all destinations if `only` is `None`).
    fn flush_queue(&self, st: &mut State, only: Option<Address>) {
        let pending: Vec<Queued> = st.queue.drain(..).collect();
        st.queue_bytes = 0;
        for q in pending {
            let expired = q.at.elapsed() > QUEUE_MAX_AGE;
            let target = only.map_or(true, |a| a == q.data.dst);
            if expired {
                continue;
            }
            if target {
                if let Some(r) = st.routes.get(&q.data.dst) {
                    if Self::send_link(st, r.link, framed(&Frame::Data(q.data.clone()))) {
                        continue;
                    }
                }
            }
            st.queue_bytes += q.data.ct.len() + 100;
            st.queue.push_back(q);
        }
    }

    fn send_app(&self, to: &Address, msg: &AppMsg) -> Result<()> {
        let pubid = {
            let st = self.st.lock().unwrap();
            st.known.get(to).map(|k| k.id).ok_or_else(|| {
                anyhow!("unknown address {to}: no announce from it has been seen yet")
            })?
        };
        let data = e2e::seal(&self.id, &pubid, rand16(), msg)?;
        let mut st = self.st.lock().unwrap();
        Self::mark_seen(&mut st, data.id);
        self.forward(&mut st, data);
        Ok(())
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
        });
        if let Some(n) = name {
            k.name = n.to_string();
        }
        k.last_seen_ms = now_ms();
        st.known_dirty = true;
    }

    fn handle_announce(&self, link: u64, a: Announce) {
        if a.hops >= MAX_HOPS || !a.verify() {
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
        let better = match st.routes.get(&addr) {
            None => true,
            Some(r) => a.seq > r.seq || (a.seq == r.seq && a.hops < r.hops),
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
        if !better {
            return;
        }
        let new_route = !st.routes.contains_key(&addr);
        st.routes.insert(
            addr,
            Route {
                link,
                hops: a.hops,
                seq: a.seq,
                refreshed: Instant::now(),
            },
        );
        if new_route {
            self.log(&format!("route to {addr} ({}) at {} hops", a.name, a.hops));
        }
        if a.hops + 1 < MAX_HOPS {
            let fwd = Announce {
                hops: a.hops + 1,
                ..a
            };
            Self::broadcast(&st, Some(link), &framed(&Frame::Announce(fwd)));
        }
        self.flush_queue(&mut st, Some(addr));
    }

    fn handle_data(self: &Arc<Self>, data: Data) {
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
                self.forward(&mut st, d);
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
                let _ = self.send_app(&from, &AppMsg::Ack { msg_id });
            }
            AppMsg::Ack { msg_id } => {
                let id = hex(&msg_id);
                let mut st = self.st.lock().unwrap();
                for o in st
                    .outbox
                    .iter_mut()
                    .filter(|o| o.msg_id == id && o.to == from)
                {
                    o.delivered = true;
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
                    if let Err(e) = me.send_app(&from, &resp) {
                        me.log(&format!("could not answer {from}: {e}"));
                    }
                });
            }
            AppMsg::Resp {
                req_id,
                status,
                ctype,
                body,
            } => {
                if let Some(w) = self.st.lock().unwrap().waiters.remove(&req_id) {
                    let _ = w.send(Page {
                        status,
                        ctype,
                        body,
                    });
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
    /// duplicates an existing link that wins the tie-break.
    fn register(
        &self,
        peer: PublicId,
        initiator: bool,
        remote: SocketAddr,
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
            .find(|(_, l)| l.peer_addr == peer_addr)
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
            st.routes.retain(|_, r| r.link != old_id);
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
                remote,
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
            .filter_map(|(a, r)| {
                let ann = st.known.get(a)?.announce.clone()?;
                (ann.seq == r.seq && r.hops + 1 < MAX_HOPS).then(|| Announce {
                    hops: r.hops + 1,
                    ..ann
                })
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
            st.routes.retain(|_, r| r.link != id);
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
    let Some(link_id) = inner.register(peer, initiator, remote, tx, close_tx) else {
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
                        Frame::Data(d) => inner.handle_data(d),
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
        st.routes.retain(|_, r| r.refreshed.elapsed() < ttl);
        inner.flush_queue(&mut st, None);
        inner.save_known(&mut st);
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

/// LAN discovery: broadcast and multicast `QXP0 || address || tcp_port`,
/// and dial nodes we hear.
async fn discovery_loop(inner: Arc<Inner>, sock: UdpSocket, port: u16) {
    let mut beacon = BEACON_MAGIC.to_vec();
    beacon.extend_from_slice(&inner.addr.0);
    beacon.extend_from_slice(&inner.listen_port.to_be_bytes());
    let mut t = tokio::time::interval(Duration::from_secs(5));
    let mut buf = [0u8; 64];
    loop {
        tokio::select! {
            _ = t.tick() => {
                let _ = sock.send_to(&beacon, ("255.255.255.255", port)).await;
                let _ = sock.send_to(&beacon, (DISCOVERY_GROUP, port)).await;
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
                    if st.links.values().any(|l| l.peer_addr == peer) || !st.dialing.insert(peer) {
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
