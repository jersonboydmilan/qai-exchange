//! Adversarial tests: an eavesdropper, a tampering middlebox, garbage and
//! idle connections, a rogue node flooding identities, unsolicited senders,
//! a blackhole relay, and malformed input to every decoder. All on loopback.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qxp::e2e::{self, AppMsg};
use qxp::identity::Identity;
use qxp::wire::{Announce, Frame};
use qxp::{link, Address, Config, Node};
use rand::{Rng, RngCore};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const WAIT: Duration = Duration::from_secs(10);

async fn start_cfg(
    dir: &TempDir,
    name: &str,
    peers: Vec<u16>,
    f: impl FnOnce(&mut Config),
) -> Node {
    let mut cfg = Config::new(dir.path().join(name));
    cfg.name = name.into();
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.discovery = None;
    cfg.peers = peers
        .into_iter()
        .map(|p| format!("127.0.0.1:{p}"))
        .collect();
    cfg.announce_interval = Duration::from_secs(1);
    f(&mut cfg);
    Node::start(cfg).await.unwrap()
}

async fn start(dir: &TempDir, name: &str, peers: Vec<u16>) -> Node {
    start_cfg(dir, name, peers, |_| {}).await
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < WAIT, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn has_route(n: &Node, to: Address) -> bool {
    n.status().routes.iter().any(|r| r.addr == to)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A TCP relay in front of `target` that records every byte it carries and
/// can flip one byte of the client-to-server stream of its first connection.
struct Proxy {
    port: u16,
    seen: Arc<Mutex<Vec<u8>>>,
    conns: Arc<AtomicUsize>,
}

async fn proxy(target: u16, flip_at: Option<usize>) -> Proxy {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let conns = Arc::new(AtomicUsize::new(0));
    let (seen2, conns2) = (seen.clone(), conns.clone());
    tokio::spawn(async move {
        loop {
            let (c, _) = l.accept().await.unwrap();
            let n = conns2.fetch_add(1, Ordering::SeqCst);
            let Ok(s) = TcpStream::connect(("127.0.0.1", target)).await else {
                continue;
            };
            let (mut cr, mut cw) = c.into_split();
            let (mut sr, mut sw) = s.into_split();
            let flip = if n == 0 { flip_at } else { None };
            let (s1, s2) = (seen2.clone(), seen2.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let mut off = 0usize;
                while let Ok(k) = cr.read(&mut buf).await {
                    if k == 0 {
                        break;
                    }
                    s1.lock().unwrap().extend_from_slice(&buf[..k]);
                    if let Some(at) = flip {
                        if at >= off && at < off + k {
                            buf[at - off] ^= 0x01;
                        }
                    }
                    off += k;
                    if sw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            });
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                while let Ok(k) = sr.read(&mut buf).await {
                    if k == 0 {
                        break;
                    }
                    s2.lock().unwrap().extend_from_slice(&buf[..k]);
                    if cw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    Proxy { port, seen, conns }
}

#[tokio::test(flavor = "multi_thread")]
async fn eavesdropper_learns_no_identities_or_content() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "bob", vec![]).await;
    let px = proxy(b.listen_port(), None).await;
    let a = start(&dir, "alice", vec![px.port]).await;
    let ba = b.address();
    wait_until("A routes to B", || has_route(&a, ba)).await;
    a.send_text(&ba, "TOP SECRET: meet at the old mill")
        .unwrap();
    wait_until("B receives", || b.inbox().len() == 1).await;

    let wire = px.seen.lock().unwrap().clone();
    assert!(wire.len() > 500, "traffic was captured");
    for (what, needle) in [
        ("alice's signing key", a.public_id().ed.to_vec()),
        ("alice's key-agreement key", a.public_id().x.to_vec()),
        ("bob's signing key", b.public_id().ed.to_vec()),
        ("alice's address", a.address().0.to_vec()),
        ("bob's address", b.address().0.to_vec()),
        ("the message", b"TOP SECRET".to_vec()),
        ("the announced name", b"alice".to_vec()),
    ] {
        assert!(!contains(&wire, &needle), "{what} visible on the wire");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_link_is_dropped_and_nothing_corrupt_is_delivered() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "bob", vec![]).await;
    // Flip one bit well after the handshake, inside an encrypted record.
    let px = proxy(b.listen_port(), Some(400)).await;
    let a = start(&dir, "alice", vec![px.port]).await;
    let ba = b.address();
    // The first connection dies on the flipped bit; A redials through the proxy.
    wait_until("A reconnects after tampering", || {
        px.conns.load(Ordering::SeqCst) >= 2
    })
    .await;
    wait_until("A routes to B", || has_route(&a, ba)).await;
    a.send_text(&ba, "intact").unwrap();
    wait_until("B receives", || !b.inbox().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let texts: Vec<String> = b.inbox().into_iter().map(|m| m.text).collect();
    assert_eq!(texts, vec!["intact".to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn garbage_peer_is_cut_off_and_node_keeps_working() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "bob", vec![]).await;
    let mut junk = vec![0u8; 64 * 1024];
    rand::thread_rng().fill_bytes(&mut junk);
    for _ in 0..5 {
        let mut s = TcpStream::connect(("127.0.0.1", b.listen_port()))
            .await
            .unwrap();
        let _ = s.write_all(&junk).await;
        let mut buf = [0u8; 1024];
        // The node closes the connection rather than hanging or crashing.
        let closed = tokio::time::timeout(Duration::from_secs(7), async {
            loop {
                match s.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => continue,
                }
            }
        })
        .await;
        assert!(closed.is_ok(), "garbage connection was not closed");
    }
    let a = start(&dir, "alice", vec![b.listen_port()]).await;
    wait_until("honest peer still links", || has_route(&a, b.address())).await;
    a.send_text(&b.address(), "still fine").unwrap();
    wait_until("B receives", || b.inbox().len() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_and_excess_connections_are_dropped() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "bob", vec![]).await;
    let mut conns = Vec::new();
    for _ in 0..20 {
        conns.push(
            TcpStream::connect(("127.0.0.1", b.listen_port()))
                .await
                .unwrap(),
        );
    }
    // Beyond 8 pending handshakes per source address, connections close at once.
    let t = Instant::now();
    let mut closed_fast = 0;
    for s in conns.iter_mut() {
        let mut buf = [0u8; 64];
        if let Ok(Ok(0)) = tokio::time::timeout(Duration::from_millis(300), s.read(&mut buf)).await
        {
            closed_fast += 1;
        }
    }
    assert!(
        closed_fast >= 12,
        "only {closed_fast} of 20 closed immediately"
    );
    // The rest are cut when the 5 s handshake timeout expires.
    let mut all_closed = true;
    for s in conns.iter_mut() {
        let mut buf = [0u8; 64];
        let r = tokio::time::timeout(
            Duration::from_secs(8) - t.elapsed().min(Duration::from_secs(7)),
            s.read(&mut buf),
        )
        .await;
        if !matches!(r, Ok(Ok(0)) | Ok(Err(_))) {
            all_closed = false;
        }
    }
    assert!(
        all_closed,
        "idle connections outlived the handshake timeout"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rogue_node_cannot_flood_the_directory() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "bob", vec![]).await;
    let rogue = Identity::generate();
    // The link's identity budget starts when it comes up, so time from here.
    let t0 = Instant::now();
    let s = TcpStream::connect(("127.0.0.1", b.listen_port()))
        .await
        .unwrap();
    let mut est = link::handshake(s, &rogue, 1, true, Duration::from_secs(5))
        .await
        .unwrap();
    // 5000 validly signed announces, each from a fresh identity.
    for _ in 0..5000 {
        let id = Identity::generate();
        let a = Announce::originate(&id, 1, "sybil", [0; 32]);
        if est.write.send(&Frame::Announce(a).encode()).await.is_err() {
            break;
        }
    }
    // The node reads the flood at its per-link frame rate, so it may still
    // be working through it. The whole burst of 1000 must get in.
    wait_until("the identity burst is accepted", || {
        b.status().known >= 1000
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let known = b.status().known;
    // Beyond the burst, the link may add 10 identities per second for as
    // long as it has been up (plus bob's own entry and the rogue's).
    let allowed = 1000 + (10.0 * t0.elapsed().as_secs_f64()).ceil() as usize + 2;
    assert!(
        known <= allowed,
        "directory grew to {known}, budget allows {allowed}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn contacts_only_drops_strangers() {
    let dir = TempDir::new().unwrap();
    let b = start_cfg(&dir, "bob", vec![], |c| c.contacts_only = true).await;
    let a = start(&dir, "alice", vec![b.listen_port()]).await;
    let m = start(&dir, "mallory", vec![b.listen_port()]).await;
    b.set_contact(&a.address(), "Alice (met in person)")
        .unwrap();
    let ba = b.address();
    wait_until("routes", || has_route(&a, ba) && has_route(&m, ba)).await;
    m.send_text(&ba, "buy now!!!").unwrap();
    let id = a.send_text(&ba, "hi bob").unwrap();
    wait_until("B gets Alice's message", || b.inbox().len() == 1).await;
    wait_until("stranger counted", || b.status().blocked == 1).await;
    let inbox = b.inbox();
    assert_eq!(inbox[0].text, "hi bob");
    assert_eq!(inbox[0].contact, "Alice (met in person)");
    wait_until("Alice gets a receipt", || {
        a.outbox().iter().any(|o| o.msg_id == id && o.delivered)
    })
    .await;
    assert!(!m.outbox()[0].delivered, "strangers get no receipt");
    // Contacts persist.
    let saved = std::fs::read_to_string(dir.path().join("bob/contacts.json")).unwrap();
    assert!(saved.contains(&a.address().to_string()));
}

#[test]
fn decoders_never_panic_on_hostile_input() {
    let mut rng = rand::thread_rng();
    let id = Identity::generate();
    let valid = [
        Frame::Announce(
            Announce::originate(&id, 7, "n", [3; 32])
                .forwarded()
                .unwrap(),
        )
        .encode(),
        Frame::Hello {
            id: id.public(),
            listen_port: 1,
        }
        .encode(),
        Frame::Auth { sig: [1; 64] }.encode(),
    ];
    for i in 0..100_000 {
        let b: Vec<u8> = if i % 2 == 0 {
            let n = rng.gen_range(0..300);
            (0..n).map(|_| rng.gen()).collect()
        } else {
            let mut v = valid[i % valid.len()].clone();
            for _ in 0..rng.gen_range(1..4) {
                let k = rng.gen_range(0..v.len());
                v[k] = rng.gen();
            }
            v
        };
        let _ = Frame::decode(&b);
        let _ = AppMsg::decode(&b);
    }
    // Sealed packets: any mutation is rejected, never a panic or a wrong accept.
    let to = Identity::generate();
    let msg = AppMsg::Text {
        msg_id: [1; 16],
        time_ms: 1,
        text: "x".into(),
    };
    let d = e2e::seal(&id, &to.public(), [2; 16], &msg).unwrap();
    for _ in 0..20_000 {
        let mut m = d.clone();
        match rng.gen_range(0..4) {
            0 => {
                let k = rng.gen_range(0..m.ct.len());
                m.ct[k] ^= 1 << rng.gen_range(0..8);
            }
            1 => m.ct.truncate(rng.gen_range(0..m.ct.len())),
            2 => m.eph[rng.gen_range(0..32)] ^= 1,
            _ => m.id[rng.gen_range(0..16)] ^= 1,
        }
        assert!(e2e::open(&to, &m).is_err());
    }
}

/// A rogue relay linked to two nodes. It passes announces between them with
/// the one cheat the hop-count hash chain cannot detect (it does not add its
/// own hop, so it looks like the shortest path) and silently drops every
/// data packet: a blackhole.
async fn blackhole(a: u16, b: u16) -> Address {
    let me = Identity::generate();
    let addr = me.address();
    let t = Duration::from_secs(5);
    let sa = TcpStream::connect(("127.0.0.1", a)).await.unwrap();
    let sb = TcpStream::connect(("127.0.0.1", b)).await.unwrap();
    let ea = link::handshake(sa, &me, 1, true, t).await.unwrap();
    let eb = link::handshake(sb, &me, 1, true, t).await.unwrap();
    let (mut ra, mut wa) = (ea.read, ea.write);
    let (mut rb, mut wb) = (eb.read, eb.write);
    tokio::spawn(async move {
        while let Ok((f, _)) = ra.recv().await {
            if let Frame::Announce(an) = f {
                let _ = wb.send(&Frame::Announce(an).encode()).await;
            }
        }
    });
    tokio::spawn(async move {
        while let Ok((f, _)) = rb.recv().await {
            if let Frame::Announce(an) = f {
                let _ = wa.send(&Frame::Announce(an).encode()).await;
            }
        }
    });
    addr
}

fn route(n: &Node, to: Address) -> Option<qxp::node::RouteInfo> {
    n.status().routes.into_iter().find(|r| r.addr == to)
}

#[tokio::test(flavor = "multi_thread")]
async fn blackhole_relay_is_routed_around() {
    // alice - mallory - carol            (mallory: looks 0 hops from both)
    // alice - bob - dave - carol         (honest: 2 hops)
    let dir = TempDir::new().unwrap();
    let fast = |c: &mut Config| c.ack_timeout = Duration::from_millis(800);
    let carol = start_cfg(&dir, "carol", vec![], fast).await;
    std::fs::create_dir_all(dir.path().join("carol/site")).unwrap();
    std::fs::write(dir.path().join("carol/site/index.html"), b"carol's page").unwrap();
    let dave = start(&dir, "dave", vec![carol.listen_port()]).await;
    let bob = start(&dir, "bob", vec![dave.listen_port()]).await;
    let alice = start_cfg(&dir, "alice", vec![bob.listen_port()], fast).await;
    let mallory = blackhole(alice.listen_port(), carol.listen_port()).await;
    let (a, c) = (alice.address(), carol.address());

    wait_until("two paths each way", || {
        route(&alice, c).is_some_and(|r| r.paths >= 2 && r.via == mallory)
            && route(&carol, a).is_some_and(|r| r.paths >= 2 && r.via == mallory)
    })
    .await;
    // The attack works on plain shortest-path routing: mallory is preferred.
    assert_eq!(route(&alice, c).unwrap().hops, 0);

    // A message still gets through, and its receipt comes back.
    let id = alice.send_text(&c, "past the blackhole").unwrap();
    wait_until("message delivered and receipt back", || {
        carol.inbox().iter().any(|m| m.text == "past the blackhole")
            && alice.outbox().iter().any(|o| o.msg_id == id && o.delivered)
    })
    .await;
    assert_eq!(
        carol.inbox().len(),
        1,
        "retries must not duplicate the message"
    );
    // Alice has learned to avoid mallory for carol.
    assert_eq!(route(&alice, c).unwrap().via, bob.address());

    // A site request also gets through, although carol's answer first goes
    // back through mallory: carol sees the repeat request and switches.
    let page = alice
        .fetch(&c, "index.html", Duration::from_secs(20))
        .await
        .unwrap();
    assert_eq!(page.body, b"carol's page");
    assert_ne!(route(&carol, a).unwrap().via, mallory);
}
