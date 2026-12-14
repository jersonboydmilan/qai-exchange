//! Multi-node tests. Every node runs in-process on loopback with LAN
//! discovery off, so the topology is exactly the links each test creates.
//! No test touches DNS or any host other than 127.0.0.1.

use std::sync::Arc;
use std::time::{Duration, Instant};

use qxp::{gateway, Address, Config, Node};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(10);

async fn start(dir: &TempDir, name: &str, peers: Vec<u16>) -> Node {
    let mut cfg = Config::new(dir.path().join(name));
    cfg.name = name.into();
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.discovery = None;
    cfg.peers = peers
        .into_iter()
        .map(|p| format!("127.0.0.1:{p}"))
        .collect();
    cfg.announce_interval = Duration::from_secs(1);
    Node::start(cfg).await.unwrap()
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

/// A -- B -- C: A and C have no direct link.
async fn line(dir: &TempDir) -> (Node, Node, Node) {
    let b = start(dir, "b", vec![]).await;
    let a = start(dir, "a", vec![b.listen_port()]).await;
    let c = start(dir, "c", vec![b.listen_port()]).await;
    let (ca, aa) = (c.address(), a.address());
    wait_until("A learns a route to C", || has_route(&a, ca)).await;
    wait_until("C learns a route to A", || has_route(&c, aa)).await;
    (a, b, c)
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_hop_route_message_and_site() {
    let dir = TempDir::new().unwrap();
    let (a, b, c) = line(&dir).await;

    let r = a
        .status()
        .routes
        .into_iter()
        .find(|r| r.addr == c.address())
        .unwrap();
    assert_eq!(r.hops, 1, "C is one relay away from A");
    assert_eq!(r.via, b.address());
    assert_eq!(r.name, "c");

    // End-to-end encrypted message through relay B, with a delivery receipt.
    let id = a.send_text(&c.address(), "hello over two hops").unwrap();
    wait_until("C receives the message", || c.inbox().len() == 1).await;
    let m = &c.inbox()[0];
    assert_eq!(m.text, "hello over two hops");
    assert_eq!(m.from, a.address());
    assert_eq!(m.from_name, "a");
    assert!(b.inbox().is_empty(), "the relay stores nothing");
    wait_until("A gets the delivery receipt", || {
        a.outbox().iter().any(|o| o.msg_id == id && o.delivered)
    })
    .await;

    // Browse C's published site from A.
    let site = dir.path().join("c/site");
    std::fs::create_dir_all(site.join("docs")).unwrap();
    std::fs::write(site.join("index.html"), "<h1>C's home page</h1>").unwrap();
    std::fs::write(site.join("docs/readme.txt"), "plain text").unwrap();
    let p = a.fetch(&c.address(), "/", WAIT).await.unwrap();
    assert_eq!(
        (p.status, p.body.as_slice()),
        (200, &b"<h1>C's home page</h1>"[..])
    );
    assert!(p.ctype.starts_with("text/html"));
    let p = a
        .fetch(&c.address(), "/docs/readme.txt", WAIT)
        .await
        .unwrap();
    assert_eq!(p.body, b"plain text");
    let p = a
        .fetch(&c.address(), "/../a/identity.key", WAIT)
        .await
        .unwrap();
    assert_eq!(p.status, 404, "path traversal refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn store_and_forward_while_recipient_offline() {
    let dir = TempDir::new().unwrap();
    let (a, b, c) = line(&dir).await;
    let c_addr = c.address();

    // C goes offline. B notices; A still believes C is reachable via B.
    drop(c);
    wait_until("B drops its route to C", || !has_route(&b, c_addr)).await;

    let id = a.send_text(&c_addr, "sent while you were away").unwrap();
    wait_until("the packet waits at B", || b.status().queued == 1).await;

    // C comes back with the same identity and links to B again.
    let c = start(&dir, "c", vec![b.listen_port()]).await;
    assert_eq!(c.address(), c_addr, "identity persists across restarts");
    wait_until("C receives the queued message", || {
        c.inbox()
            .iter()
            .any(|m| m.text == "sent while you were away")
    })
    .await;
    wait_until("A gets the delivery receipt", || {
        a.outbox().iter().any(|o| o.msg_id == id && o.delivered)
    })
    .await;
    assert_eq!(b.status().queued, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn ring_delivers_exactly_once() {
    let dir = TempDir::new().unwrap();
    let a = start(&dir, "a", vec![]).await;
    let b = start(&dir, "b", vec![a.listen_port()]).await;
    let c = start(&dir, "c", vec![a.listen_port(), b.listen_port()]).await;
    let d = start(&dir, "d", vec![c.listen_port(), b.listen_port()]).await;
    let da = d.address();
    wait_until("A routes to D", || has_route(&a, da)).await;
    for i in 0..20 {
        a.send_text(&da, &format!("m{i}")).unwrap();
    }
    wait_until("D gets all 20", || d.inbox().len() == 20).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(d.inbox().len(), 20, "no duplicates despite loops");
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_address_is_an_error() {
    let dir = TempDir::new().unwrap();
    let a = start(&dir, "a", vec![]).await;
    let stranger: Address = "aaaaaaaaaaaaaaaaaaaaaaaaaa".parse().unwrap();
    assert!(a.send_text(&stranger, "hi").is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn route_heals_after_relay_loss() {
    // A -- B -- D and A -- C -- D. Kill B: traffic must move to C.
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "b", vec![]).await;
    let c = start(&dir, "c", vec![]).await;
    let a = start(&dir, "a", vec![b.listen_port(), c.listen_port()]).await;
    let d = start(&dir, "d", vec![b.listen_port(), c.listen_port()]).await;
    let da = d.address();
    wait_until("A routes to D", || has_route(&a, da)).await;
    drop(b);
    // Route through C reappears at the next announce (1 s interval).
    wait_until("A routes to D via C", || {
        a.status()
            .routes
            .iter()
            .any(|r| r.addr == da && r.via == c.address())
    })
    .await;
    a.send_text(&da, "after failover").unwrap();
    wait_until("D receives after failover", || {
        d.inbox().iter().any(|m| m.text == "after failover")
    })
    .await;
}

fn http(port: u16, req: &str) -> (u16, String, String) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head.to_string(), body.to_string())
}

#[tokio::test(flavor = "multi_thread")]
async fn gateway_security_and_browsing() {
    let dir = TempDir::new().unwrap();
    let b = start(&dir, "b", vec![]).await;
    let a = Arc::new(start(&dir, "a", vec![b.listen_port()]).await);
    let ba = b.address();
    wait_until("A routes to B", || has_route(&a, ba)).await;
    std::fs::create_dir_all(dir.path().join("b/site")).unwrap();
    std::fs::write(
        dir.path().join("b/site/index.html"),
        "<p>B</p><script>alert(1)</script>",
    )
    .unwrap();

    let g = gateway::start(a.clone(), "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let (port, tok) = (g.port, g.token.clone());
    let res = tokio::task::spawn_blocking(move || {
        let host = format!("Host: 127.0.0.1:{port}\r\n");
        // DNS-rebinding guard.
        let r1 = http(port, "GET / HTTP/1.1\r\nHost: evil.example:80\r\n\r\n");
        // API needs the token.
        let r2 = http(port, &format!("GET /api/status HTTP/1.1\r\n{host}\r\n"));
        let r3 = http(port, &format!("GET /api/status HTTP/1.1\r\n{host}X-QXP-Token: {tok}\r\n\r\n"));
        let body = format!(r#"{{"to":"{ba}","text":"via gateway"}}"#);
        let r4 = http(port, &format!(
            "POST /api/send HTTP/1.1\r\n{host}X-QXP-Token: {tok}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        // Browse B's site through A's gateway.
        let r5 = http(port, &format!("GET /qxp/{ba}/ HTTP/1.1\r\n{host}\r\n"));
        let r6 = http(port, &format!("GET /qxp/{ba} HTTP/1.1\r\n{host}\r\n"));
        (r1, r2, r3, r4, r5, r6)
    })
    .await
    .unwrap();
    let (r1, r2, r3, r4, r5, r6) = res;
    assert_eq!(r1.0, 403);
    assert_eq!(r2.0, 403);
    assert_eq!(r3.0, 200);
    assert!(r3.2.contains(&a.address().to_string()));
    assert_eq!(r4.0, 200, "{}", r4.2);
    assert_eq!(r5.0, 200, "{}", r5.2);
    assert!(r5.2.starts_with("<p>B</p>"));
    assert!(
        r5.1.contains("Content-Security-Policy: sandbox"),
        "overlay content is sandboxed"
    );
    assert_eq!(r6.0, 301);
    wait_until("B receives the gateway message", || {
        b.inbox().iter().any(|m| m.text == "via gateway")
    })
    .await;
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
async fn fieldtest_passes_between_two_nodes() {
    use qxp::fieldtest::{run, Options};
    let dir = TempDir::new().unwrap();
    let (pa, pb) = (free_port(), free_port());
    let opts = |name: &str, me: u16, other: u16| Options {
        listen: format!("127.0.0.1:{me}").parse().unwrap(),
        peers: vec![format!("127.0.0.1:{other}")],
        discovery: None,
        expect: 1,
        timeout: Duration::from_secs(20),
        // Each node stays up as long as the other may still be waiting on it:
        // a lost request or answer is re-sent only after `ack_timeout` (15 s),
        // so a short linger let the faster node leave before that retry.
        linger: Duration::from_secs(20),
        announce_interval: Duration::from_secs(1),
        probe_upstream: false,
        ..Options::new(dir.path().join(name), name)
    };
    let (a, b) = tokio::join!(run(opts("ft-a", pa, pb)), run(opts("ft-b", pb, pa)));
    for r in [a.unwrap(), b.unwrap()] {
        assert!(r.passed(), "{}", r.markdown());
        assert_eq!(r.checks.len(), 6, "{}", r.markdown());
    }
}
