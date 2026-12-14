//! Links over serial ports and radio modems (ROADMAP O11, ADR-0030), with
//! the radio simulated in memory: a byte pipe with a fixed air rate that
//! can lose and corrupt bytes, go out of range, and be shared with a third
//! station. Discovery off; no IP between the radio ends.
//!
//! The physical-AI scenario: a robot in the field has only a telemetry
//! radio to its base station; the base has an IP link to the operator. The
//! robot's reports reach the operator and the operator's commands reach the
//! robot, end to end encrypted, with receipts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qxp::{Address, Config, Delivery, Node};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::Mutex;

const WAIT: Duration = Duration::from_secs(20);
const WAIT_LONG: Duration = Duration::from_secs(60);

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
    c.announce_interval = Duration::from_secs(2);
    c.verbose = std::env::var_os("QXP_TEST_VERBOSE").is_some();
    c
}

async fn start(c: Config) -> Node {
    let t = Instant::now();
    loop {
        match Node::start(c.clone()).await {
            Ok(n) => return n,
            Err(_) if t.elapsed() < WAIT => tokio::time::sleep(Duration::from_millis(100)).await,
            Err(e) => panic!("start {}: {e:#}", c.name),
        }
    }
}

async fn wait_for(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < limit, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn has_route(n: &Node, to: Address) -> bool {
    n.status().routes.iter().any(|r| r.addr == to)
}

fn links(n: &Node, kind: &str) -> Vec<Address> {
    n.status()
        .links
        .iter()
        .filter(|l| l.kind == kind)
        .map(|l| l.peer)
        .collect()
}

fn received(n: &Node, text: &str) -> usize {
    n.inbox().iter().filter(|m| m.text == text).count()
}

fn status_of(n: &Node, id: &str) -> Option<Delivery> {
    n.outbox().iter().find(|o| o.msg_id == id).map(|o| o.status)
}

/// How the simulated radio damages traffic.
#[derive(Clone, Copy)]
struct Air {
    /// Bytes per second.
    rate: u32,
    /// Chance that a byte is lost.
    drop: f64,
    /// Chance that a byte arrives with one bit flipped.
    flip: f64,
}

const CLEAN: Air = Air {
    rate: 4000,
    drop: 0.0,
    flip: 0.0,
};

type Tx = Arc<Mutex<WriteHalf<DuplexStream>>>;

/// A station's radio: the stream its node uses, and the far side of it.
struct Station {
    node_side: Option<DuplexStream>,
    rx: Option<ReadHalf<DuplexStream>>,
    tx: Tx,
}

fn station() -> Station {
    let (node_side, far) = tokio::io::duplex(64 * 1024);
    let (rx, tx) = tokio::io::split(far);
    Station {
        node_side: Some(node_side),
        rx: Some(rx),
        tx: Arc::new(Mutex::new(tx)),
    }
}

/// Carry what `from` transmits to the stations in `to`, at the air rate,
/// damaging it as `air` says. Nothing gets through while `on` is false.
fn pump(from: &mut Station, to: &[&Station], air: Air, on: Arc<AtomicBool>, seed: u64) {
    let mut rx = from.rx.take().expect("one transmitter per station");
    let to: Vec<Tx> = to.iter().map(|s| s.tx.clone()).collect();
    tokio::spawn(async move {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut buf = vec![0u8; 512];
        loop {
            let n = match rx.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            let mut out = Vec::with_capacity(n);
            for &b in &buf[..n] {
                if rng.gen_bool(air.drop) {
                    continue;
                }
                out.push(if rng.gen_bool(air.flip) {
                    b ^ (1 << rng.gen_range(0..8))
                } else {
                    b
                });
            }
            tokio::time::sleep(Duration::from_secs_f64(n as f64 / air.rate as f64)).await;
            if !on.load(Ordering::SeqCst) {
                continue;
            }
            for t in &to {
                if t.lock().await.write_all(&out).await.is_err() {
                    return;
                }
            }
        }
    });
}

/// Put `a` and `b` on a point-to-point radio and attach both nodes to it.
/// Returns the switch that takes the radio out of range.
fn radio(a: &Node, b: &Node, air: Air) -> Arc<AtomicBool> {
    let on = Arc::new(AtomicBool::new(true));
    let (mut sa, mut sb) = (station(), station());
    pump(&mut sa, &[&sb], air, on.clone(), 1);
    pump(&mut sb, &[&sa], air, on.clone(), 2);
    a.attach_stream("radio", sa.node_side.take().unwrap(), air.rate);
    b.attach_stream("radio", sb.node_side.take().unwrap(), air.rate);
    on
}

#[tokio::test(flavor = "multi_thread")]
async fn serial_link_carries_messages_and_sites() {
    let dir = TempDir::new().unwrap();
    let site = dir.path().join("b/site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "<h1>sensor 7</h1>").unwrap();
    let a = start(cfg(&dir, "a", 0, &[])).await;
    let b = start(cfg(&dir, "b", 0, &[])).await;
    radio(&a, &b, CLEAN);

    wait_for("serial link up", WAIT, || {
        links(&a, "serial") == vec![b.address()] && links(&b, "serial") == vec![a.address()]
    })
    .await;
    assert!(links(&a, "tcp").is_empty(), "no IP between them");
    wait_for("route over the radio", WAIT, || has_route(&a, b.address())).await;

    let id = a.send_text(&b.address(), "over the air").unwrap();
    wait_for("delivered with receipt", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    assert_eq!(received(&b, "over the air"), 1);

    let p = a.fetch(&b.address(), "/", WAIT).await.unwrap();
    assert_eq!(p.status, 200);
    assert_eq!(p.body, b"<h1>sensor 7</h1>");
}

/// Robot —(lossy 9600-baud radio)— base —(TCP)— operator.
#[tokio::test(flavor = "multi_thread")]
async fn robot_and_operator_talk_through_a_lossy_radio_and_tcp() {
    let dir = TempDir::new().unwrap();
    let pb = free_port();
    let base = start(cfg(&dir, "base", pb, &[])).await;
    let operator = start(cfg(&dir, "operator", 0, &[pb])).await;
    let robot = start(cfg(&dir, "robot", 0, &[])).await;
    // About one byte in 2000 lost and one in 2000 corrupted: roughly one
    // message in ten damaged, as on a radio near the edge of its range.
    let air = Air {
        rate: 960,
        drop: 0.0005,
        flip: 0.0005,
    };
    radio(&robot, &base, air);

    wait_for("robot and operator see each other", WAIT_LONG, || {
        has_route(&robot, operator.address()) && has_route(&operator, robot.address())
    })
    .await;
    assert!(links(&robot, "tcp").is_empty(), "the robot has no IP link");

    let mut reports = vec![];
    for i in 0..5 {
        reports.push(
            robot
                .send_text(&operator.address(), &format!("battery 8{i}%, pose ok"))
                .unwrap(),
        );
    }
    let cmd = operator
        .send_text(&robot.address(), "return to base")
        .unwrap();
    wait_for("every report and the command delivered", WAIT_LONG, || {
        reports
            .iter()
            .all(|id| status_of(&robot, id) == Some(Delivery::Delivered))
            && status_of(&operator, &cmd) == Some(Delivery::Delivered)
    })
    .await;
    for i in 0..5 {
        assert_eq!(received(&operator, &format!("battery 8{i}%, pose ok")), 1);
    }
    assert_eq!(received(&robot, "return to base"), 1);
}

/// The radio goes out of range and comes back: the link goes down, comes
/// back by itself, and a message sent meanwhile is delivered afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn radio_link_recovers_after_going_out_of_range() {
    let dir = TempDir::new().unwrap();
    let a = start(cfg(&dir, "a", 0, &[])).await;
    let b = start(cfg(&dir, "b", 0, &[])).await;
    let on = radio(&a, &b, CLEAN);
    wait_for("route over the radio", WAIT, || has_route(&a, b.address())).await;

    on.store(false, Ordering::SeqCst);
    wait_for("link declared down", WAIT_LONG, || {
        links(&a, "serial").is_empty()
    })
    .await;
    let id = a
        .send_text(&b.address(), "sent while out of range")
        .unwrap();
    on.store(true, Ordering::SeqCst);
    wait_for("link back up", WAIT, || {
        links(&a, "serial") == vec![b.address()]
    })
    .await;
    wait_for("delivered after the outage", WAIT_LONG, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    assert_eq!(received(&b, "sent while out of range"), 1);
}

/// A TCP link and a radio link to the same peer run side by side; when the
/// TCP link is cut, traffic carries on over the radio.
#[tokio::test(flavor = "multi_thread")]
async fn radio_takes_over_when_tcp_is_cut() {
    let dir = TempDir::new().unwrap();
    let pb = free_port();
    let b = start(cfg(&dir, "b", pb, &[])).await;
    // A reaches B through a proxy the test can cut.
    let proxy_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pp = proxy_l.local_addr().unwrap().port();
    let conns = Arc::new(std::sync::Mutex::new(Vec::new()));
    let proxy = {
        let conns = conns.clone();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = proxy_l.accept().await.unwrap();
                conns.lock().unwrap().push(tokio::spawn(async move {
                    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", pb))
                        .await
                        .unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await;
                }));
            }
        })
    };
    let a = start(cfg(&dir, "a", 0, &[pp])).await;
    radio(&a, &b, CLEAN);
    wait_for("TCP and radio links both up", WAIT, || {
        links(&a, "tcp") == vec![b.address()] && links(&a, "serial") == vec![b.address()]
    })
    .await;
    let id = a.send_text(&b.address(), "first").unwrap();
    wait_for("delivered", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;

    // Cut the cable: no more TCP between A and B.
    proxy.abort();
    for c in conns.lock().unwrap().drain(..) {
        c.abort();
    }
    wait_for("TCP link gone", WAIT, || links(&a, "tcp").is_empty()).await;
    let id = a.send_text(&b.address(), "second").unwrap();
    wait_for("delivered over the radio", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
    assert_eq!(received(&b, "second"), 1);
}

/// A third station on the same channel cannot take over a working link.
#[tokio::test(flavor = "multi_thread")]
async fn intruder_on_the_channel_cannot_take_over_the_link() {
    let dir = TempDir::new().unwrap();
    let a = start(cfg(&dir, "a", 0, &[])).await;
    let b = start(cfg(&dir, "b", 0, &[])).await;
    let m = start(cfg(&dir, "mallory", 0, &[])).await;
    let (mut sa, mut sb, mut sm) = (station(), station(), station());
    let on = Arc::new(AtomicBool::new(true));
    // B hears A (and later Mallory); A and Mallory both hear B.
    pump(&mut sa, &[&sb], CLEAN, on.clone(), 1);
    pump(&mut sb, &[&sa, &sm], CLEAN, on.clone(), 2);
    a.attach_stream("radio", sa.node_side.take().unwrap(), CLEAN.rate);
    b.attach_stream("radio", sb.node_side.take().unwrap(), CLEAN.rate);
    wait_for("A and B linked", WAIT, || {
        links(&b, "serial") == vec![a.address()]
    })
    .await;

    // Mallory starts transmitting on the same channel. It first hears B's
    // old handshake messages (a replay, which leads nowhere), then makes
    // its own attempts, which B answers but refuses once Mallory proves an
    // identity other than A's. Wait past one auth timeout to see both.
    pump(&mut sm, &[&sb], CLEAN, on.clone(), 3);
    m.attach_stream("radio", sm.node_side.take().unwrap(), CLEAN.rate);
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert_eq!(
        links(&b, "serial"),
        vec![a.address()],
        "B keeps its link with A"
    );
    assert!(links(&m, "serial").is_empty(), "Mallory never gets a link");
    let id = a.send_text(&b.address(), "still ours").unwrap();
    wait_for("A and B still talk", WAIT, || {
        status_of(&a, &id) == Some(Delivery::Delivered)
    })
    .await;
}

/// A robot with only a lossy radio fetches a map from its base station
/// (ADR-0031): small blocks, each checked against the map's id. The radio
/// goes out of range part way; the download carries on when it comes back.
#[tokio::test(flavor = "multi_thread")]
async fn robot_fetches_a_map_over_the_radio_across_an_outage() {
    let dir = TempDir::new().unwrap();
    let base = start(cfg(&dir, "base", 0, &[])).await;
    let robot = start(cfg(&dir, "robot", 0, &[])).await;
    // About one byte in 10,000 lost and one in 10,000 damaged: most large
    // answers would be lost, so the robot asks for small ones.
    let air = Air {
        rate: 4000,
        drop: 0.0001,
        flip: 0.0001,
    };
    let on = radio(&robot, &base, air);
    wait_for("route over the radio", WAIT, || {
        has_route(&robot, base.address())
    })
    .await;

    // 40 KB at 4000 bytes/s: about ten seconds of air time.
    let mut map = vec![0u8; 40_000];
    StdRng::seed_from_u64(7).fill(&mut map[..]);
    let file = dir.path().join("site-3.map");
    std::fs::write(&file, &map).unwrap();
    let id = qxp::blob::parse_id(&base.blob_add(&file).unwrap().id).unwrap();

    robot
        .blob_fetch_background(&id, &[base.address()], "site-3.map")
        .unwrap();
    wait_for("part of the map", WAIT_LONG, || {
        robot.blob(&id).is_some_and(|b| b.have_blocks >= 4)
    })
    .await;
    on.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert!(
        !robot.blob(&id).unwrap().complete,
        "finished during the outage"
    );
    on.store(true, Ordering::SeqCst);
    wait_for(
        "map complete after the radio came back",
        Duration::from_secs(180),
        || robot.blob(&id).is_some_and(|b| b.complete),
    )
    .await;
    let out = dir.path().join("robot-map");
    robot.blob_export(&id, &out).unwrap();
    assert_eq!(std::fs::read(out).unwrap(), map);
    assert!(links(&robot, "tcp").is_empty(), "radio only");
}

/// A robot sends a camera frame over a lossy radio to its base station,
/// which runs a detector its operator installed. The radio drops out while
/// the job runs; the robot gets the result and a receipt that verifies.
#[tokio::test(flavor = "multi_thread")]
async fn robot_runs_a_job_on_its_base_station_over_the_radio() {
    let dir = TempDir::new().unwrap();
    let base = start(cfg(&dir, "base", 0, &[])).await;
    let robot = start(cfg(&dir, "robot", 0, &[])).await;
    let air = Air {
        rate: 4000,
        drop: 0.0001,
        flip: 0.0001,
    };
    let on = radio(&robot, &base, air);
    wait_for("routes over the radio", WAIT, || {
        has_route(&robot, base.address()) && has_route(&base, robot.address())
    })
    .await;
    base.set_contact(&robot.address(), "rover-1").unwrap();
    base.add_service(
        "vision/detect",
        qxp::Service::func("detector 0.3", |ctx: &qxp::JobCtx| {
            std::thread::sleep(Duration::from_secs(3));
            let frame = std::fs::read(&ctx.inputs[0])?;
            Ok(format!("2 obstacles in {} bytes", frame.len()).into_bytes())
        }),
    )
    .unwrap();

    let mut frame = vec![0u8; 8_000];
    StdRng::seed_from_u64(9).fill(&mut frame[..]);
    let file = dir.path().join("frame.raw");
    std::fs::write(&file, &frame).unwrap();
    let fid = qxp::blob::parse_id(&robot.blob_add(&file).unwrap().id).unwrap();
    let id = robot
        .job_submit(base.address(), "vision/detect", b"min-size 20cm", &[fid])
        .unwrap();
    // The base has fetched the frame and started; cut the radio now.
    wait_for("job running on the base", WAIT_LONG, || {
        base.jobs().iter().any(|j| j.state == "running")
    })
    .await;
    on.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(6)).await;
    on.store(true, Ordering::SeqCst);
    let j = robot.job_wait(&id, Duration::from_secs(180)).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
    let out = dir.path().join("detections");
    robot
        .blob_export(
            &qxp::blob::parse_id(j.output.as_deref().unwrap()).unwrap(),
            &out,
        )
        .unwrap();
    assert_eq!(std::fs::read(out).unwrap(), b"2 obstacles in 8000 bytes");
    let extra = qxp::jobs::Extra {
        params: Some(b"min-size 20cm"),
        inputs: vec![&frame],
        ..Default::default()
    };
    assert!(robot.job_bundle(&id).unwrap().verify(&extra).unwrap().ok());
    assert!(links(&robot, "tcp").is_empty(), "radio only");
}
