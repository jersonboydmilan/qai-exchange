//! Delivery across restarts and outages (ROADMAP O9): the relay queue and
//! the sender's outbox are kept on disk, undelivered messages are retried in
//! later rounds, and messages expire. Loopback only, discovery off.

use std::time::{Duration, Instant};

use qxp::{Address, Config, Delivery, Node};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for a node to redial a restarted peer (dial backoff).
const WAIT_LONG: Duration = Duration::from_secs(40);

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn cfg(dir: &TempDir, name: &str, port: u16, peers: &[u16]) -> Config {
    let mut c = Config::new(dir.path().join(name));
    c.name = name.into();
    c.listen = format!("127.0.0.1:{port}").parse().unwrap();
    c.discovery = None;
    c.peers = peers.iter().map(|p| format!("127.0.0.1:{p}")).collect();
    c.announce_interval = Duration::from_secs(1);
    c
}

/// Start a node, retrying briefly if its fixed port is not free yet.
async fn start(c: Config) -> Node {
    let t = Instant::now();
    loop {
        match Node::start(c.clone()).await {
            Ok(n) => return n,
            Err(_) if t.elapsed() < WAIT => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => panic!("start {}: {e:#}", c.name),
        }
    }
}

async fn wait_for(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < limit, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn has_route(n: &Node, to: Address) -> bool {
    n.status().routes.iter().any(|r| r.addr == to)
}

fn received(n: &Node, text: &str) -> usize {
    n.inbox().iter().filter(|m| m.text == text).count()
}

fn status_of(n: &Node, id: &str) -> Option<Delivery> {
    n.outbox().iter().find(|o| o.msg_id == id).map(|o| o.status)
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_queue_survives_relay_restart() {
    let dir = TempDir::new().unwrap();
    let pb = free_port();
    let b = start(cfg(&dir, "b", pb, &[])).await;
    let mut ca = cfg(&dir, "a", 0, &[pb]);
    // A must not re-send: delivery has to come from B's saved queue.
    ca.ack_timeout = Duration::from_secs(600);
    let a = start(ca).await;
    let c = start(cfg(&dir, "c", 0, &[pb])).await;
    let c_addr = c.address();
    wait_for("A routes to C", WAIT, || has_route(&a, c_addr)).await;

    drop(c);
    wait_for("B drops its route to C", WAIT, || !has_route(&b, c_addr)).await;
    let id = a.send_text(&c_addr, "kept on disk").unwrap();
    wait_for("the packet waits at B", WAIT, || b.status().queued == 1).await;

    drop(b);
    let b = start(cfg(&dir, "b", pb, &[])).await;
    assert_eq!(b.status().queued, 1, "B reloads its queue from disk");

    let c = start(cfg(&dir, "c", 0, &[pb])).await;
    wait_for("C receives the message B kept", WAIT, || {
        received(&c, "kept on disk") == 1
    })
    .await;
    wait_for("A gets the receipt once it relinks", WAIT_LONG, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    assert_eq!(b.status().queued, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn outbox_survives_sender_restart_and_delivers_later() {
    let dir = TempDir::new().unwrap();
    let pb = free_port();
    let b = start(cfg(&dir, "b", pb, &[])).await;
    let a = start(cfg(&dir, "a", 0, &[pb])).await;
    let c = start(cfg(&dir, "c", 0, &[pb])).await;
    let c_addr = c.address();
    wait_for("A routes to C", WAIT, || has_route(&a, c_addr)).await;

    // Everyone but A goes away; A still knows C's keys.
    drop(c);
    drop(b);
    wait_for("A has no route to C", WAIT, || !has_route(&a, c_addr)).await;
    let id = a.send_text(&c_addr, "written before a restart").unwrap();
    assert_eq!(status_of(&a, &id), Some(Delivery::Pending));

    drop(a);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("a/outbox.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "outbox.json is private");
    }
    let a = start(cfg(&dir, "a", 0, &[pb])).await;
    assert_eq!(
        status_of(&a, &id),
        Some(Delivery::Pending),
        "outbox reloaded"
    );
    assert_eq!(a.status().outbox_pending, 1);

    let b = start(cfg(&dir, "b", pb, &[])).await;
    let c = start(cfg(&dir, "c", 0, &[pb])).await;
    wait_for("C receives it", WAIT_LONG, || {
        received(&c, "written before a restart") >= 1
    })
    .await;
    wait_for("A marks it delivered", WAIT_LONG, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        received(&c, "written before a restart"),
        1,
        "re-sent copies are not delivered twice"
    );

    drop(a);
    let a = start(cfg(&dir, "a", 0, &[pb])).await;
    assert_eq!(
        status_of(&a, &id),
        Some(Delivery::Delivered),
        "delivery state is kept"
    );
    drop(b);
}

#[tokio::test(flavor = "multi_thread")]
async fn undelivered_message_expires() {
    let dir = TempDir::new().unwrap();
    let pb = free_port();
    let b = start(cfg(&dir, "b", pb, &[])).await;
    let mut ca = cfg(&dir, "a", 0, &[pb]);
    ca.ack_timeout = Duration::from_millis(100);
    ca.message_ttl = Duration::from_secs(1);
    let a = start(ca.clone()).await;
    let c = start(cfg(&dir, "c", 0, &[pb])).await;
    let c_addr = c.address();
    wait_for("A routes to C", WAIT, || has_route(&a, c_addr)).await;
    drop(c);
    drop(b);
    wait_for("A has no route to C", WAIT, || !has_route(&a, c_addr)).await;

    let id = a.send_text(&c_addr, "too late").unwrap();
    assert_eq!(a.status().queued, 1, "waits in A's own queue");
    wait_for("the message expires", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Expired)
    })
    .await;
    assert_eq!(a.status().queued, 0, "its queued copy is dropped");
    assert_eq!(a.status().outbox_pending, 0);

    drop(a);
    let a = start(ca).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(status_of(&a, &id), Some(Delivery::Expired));
    assert_eq!(a.status().queued, 0, "nothing is re-sent after a restart");
}

#[tokio::test(flavor = "multi_thread")]
async fn later_round_delivers_after_first_round_fails() {
    let dir = TempDir::new().unwrap();
    let b = start(cfg(&dir, "b", 0, &[])).await;
    let pb = b.listen_port();
    let mut ca = cfg(&dir, "a", 0, &[pb]);
    ca.ack_timeout = Duration::from_millis(100);
    let a = start(ca).await;
    let mut cc = cfg(&dir, "c", 0, &[pb]);
    cc.contacts_only = true;
    let c = start(cc).await;
    let c_addr = c.address();
    wait_for("A routes to C", WAIT, || has_route(&a, c_addr)).await;

    // C silently drops messages from strangers, so the first round of
    // sends gets no receipt.
    let id = a.send_text(&c_addr, "try again later").unwrap();
    wait_for("C drops a full round", WAIT, || c.status().blocked >= 6).await;
    assert_eq!(status_of(&a, &id), Some(Delivery::Pending));

    c.set_contact(&a.address(), "a").unwrap();
    wait_for("a later round gets through", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    let o = a.outbox().into_iter().find(|o| o.msg_id == id).unwrap();
    assert!(o.rounds >= 2, "delivered in round {}", o.rounds);
    assert!(o.sends > 6, "sent {} times", o.sends);
    assert_eq!(received(&c, "try again later"), 1);
}
