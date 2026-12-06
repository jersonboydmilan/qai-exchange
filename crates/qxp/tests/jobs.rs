//! Remote jobs (ROADMAP O13, ADR-0032), on in-process nodes over loopback
//! with discovery off.
//!
//! The physical-AI scenario: a robot with little compute sends a map and a
//! goal to an edge computer at its base station, which runs a path planner
//! its operator installed and returns the path with a signed receipt. The
//! robot (or anyone it gives the receipt to) can check offline who asked
//! for what and what the edge computer claims it ran. Outages and restarts
//! on either side do not lose the job.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qxp::blob::{self, Hash};
use qxp::jobs::{self, Extra, JobReceipt, Outcome};
use qxp::{Address, Config, JobCtx, Node, Service};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(30);

fn cfg(dir: &TempDir, name: &str, peers: &[u16]) -> Config {
    let mut c = Config::new(dir.path().join(name));
    c.name = name.into();
    c.listen = "127.0.0.1:0".parse().unwrap();
    c.discovery = None;
    c.peers = peers.iter().map(|p| format!("127.0.0.1:{p}")).collect();
    c.announce_interval = Duration::from_secs(1);
    c.ack_timeout = Duration::from_secs(2);
    c.verbose = std::env::var_os("QXP_TEST_VERBOSE").is_some();
    c
}

async fn start(dir: &TempDir, name: &str, peers: &[u16]) -> Node {
    Node::start(cfg(dir, name, peers)).await.unwrap()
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

fn add(n: &Node, dir: &TempDir, name: &str, body: &[u8]) -> Hash {
    let p = dir.path().join(name);
    std::fs::write(&p, body).unwrap();
    blob::parse_id(&n.blob_add(&p).unwrap().id).unwrap()
}

fn exported(n: &Node, id: &str, dir: &TempDir, name: &str) -> Vec<u8> {
    let out = dir.path().join(name);
    n.blob_export(&blob::parse_id(id).unwrap(), &out).unwrap();
    std::fs::read(out).unwrap()
}

/// A path planner built into the edge computer's program.
fn planner() -> Service {
    Service::func("grid-planner 1.0", |ctx: &JobCtx| {
        let map = std::fs::read(&ctx.inputs[0])?;
        let goal = String::from_utf8(ctx.params.clone())?;
        Ok(plan(&map, &goal))
    })
}

fn plan(map: &[u8], goal: &str) -> Vec<u8> {
    format!("path to {goal} across {} cells", map.len()).into_bytes()
}

/// robot -- edge, linked directly; the edge runs jobs for its contacts.
async fn robot_and_edge(dir: &TempDir) -> (Node, Node) {
    let edge = start(dir, "edge", &[]).await;
    let robot = start(dir, "robot", &[edge.listen_port()]).await;
    let (ea, ra) = (edge.address(), robot.address());
    wait_for("routes both ways", WAIT, || {
        has_route(&robot, ea) && has_route(&edge, ra)
    })
    .await;
    edge.set_contact(&ra, "robot-1").unwrap();
    edge.add_service("plan", planner()).unwrap();
    (robot, edge)
}

#[tokio::test(flavor = "multi_thread")]
async fn robot_offloads_path_planning_and_gets_a_receipt_it_can_check_offline() {
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ea = edge.address();

    // 300 KB occupancy grid: crosses as a blob, verified block by block.
    let map: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let map_id = add(&robot, &dir, "site-3.grid", &map);
    let id = robot
        .job_submit(ea, "plan", b"goal 3 4", &[map_id])
        .unwrap();
    let j = robot.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.state, "done", "{j:?}");
    assert_eq!(j.outcome.as_deref(), Some("ok"));
    assert_eq!(j.exit_code, Some(0));
    assert!(j.output_ready);
    let out = exported(&robot, j.output.as_deref().unwrap(), &dir, "path");
    assert_eq!(out, plan(&map, "goal 3 4"));

    // The edge kept the map (it fetched it) and lists the job it ran.
    assert!(edge.blob(&map_id).is_some_and(|b| b.complete));
    let served = edge.jobs();
    assert_eq!(served.len(), 1);
    assert!(!served[0].mine && served[0].state == "done");
    assert_eq!(served[0].peer, robot.address());
    assert_eq!(served[0].peer_contact.as_deref(), Some("robot-1"));

    // The receipt checks out offline, with every file, from either side.
    let bundle = robot.job_bundle(&id).unwrap();
    assert_eq!(edge.job_bundle(&id).unwrap().receipt, bundle.receipt);
    let full = Extra {
        params: Some(b"goal 3 4"),
        inputs: vec![&map],
        output: Some(&out),
    };
    let v = bundle.verify(&full).unwrap();
    assert!(v.ok(), "{:?}", v.checks);
    assert_eq!(v.request.requester_addr(), robot.address());
    assert_eq!(v.receipt.executor_addr(), ea);
    assert_eq!(
        v.receipt.program,
        jobs::program_hash(&jobs::sha256(b"grid-planner 1.0"), &[])
    );
    // Someone else's output or parameters do not.
    let other = Extra {
        params: Some(b"goal 9 9"),
        output: Some(b"a different path"),
        ..Default::default()
    };
    assert!(!bundle.verify(&other).unwrap().ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_and_unknown_services_are_refused() {
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ea = edge.address();
    let stranger = start(&dir, "stranger", &[edge.listen_port()]).await;
    wait_for("stranger routes", WAIT, || {
        has_route(&stranger, ea) && has_route(&edge, stranger.address())
    })
    .await;

    // Not a contact of the edge: refused, and nothing ran.
    let map = add(&stranger, &dir, "m1", b"grid");
    let id = stranger.job_submit(ea, "plan", b"", &[map]).unwrap();
    let j = stranger.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.state, "rejected");
    assert!(j.detail.contains("contacts only"), "{}", j.detail);
    assert!(
        stranger.job_bundle(&id).is_err(),
        "no receipt for a refused job"
    );
    assert!(edge.blob(&map).is_none(), "the input was not fetched");

    // A contact asking for a service the edge does not have.
    let id = robot.job_submit(ea, "vision/detect", b"", &[]).unwrap();
    let j = robot.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.state, "rejected");
    assert!(j.detail.contains("no service"), "{}", j.detail);

    // Local mistakes are caught before anything is sent.
    assert!(robot.job_submit(robot.address(), "plan", b"", &[]).is_err());
    assert!(robot.job_submit(ea, "plan", b"", &[[1; 32]]).is_err());
    assert!(robot.job_submit(ea, "Plan", b"", &[]).is_err());
    assert!(robot
        .job_submit(ea, "plan", &vec![0; jobs::MAX_PARAMS + 1], &[])
        .is_err());
    assert!(edge.add_service("Bad Name", planner()).is_err());
    assert!(edge.jobs().is_empty(), "the edge ran nothing");

    // An edge that takes jobs from anyone runs the stranger's job.
    let mut c = cfg(&dir, "open-edge", &[edge.listen_port()]);
    c.jobs_open = true;
    let open = Node::start(c).await.unwrap();
    open.add_service("plan", planner()).unwrap();
    let oa = open.address();
    wait_for("open edge routes", WAIT, || {
        has_route(&stranger, oa) && has_route(&open, stranger.address())
    })
    .await;
    let id = stranger.job_submit(oa, "plan", b"g", &[map]).unwrap();
    let j = stranger.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_timeouts_and_oversized_output_get_signed_receipts() {
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ea = edge.address();
    edge.add_service(
        "fails",
        Service::func("f 1", |_| anyhow::bail!("no path exists")),
    )
    .unwrap();
    edge.add_service(
        "slow",
        Service::func("s 1", |_| {
            std::thread::sleep(Duration::from_secs(5));
            Ok(vec![])
        })
        .timeout(Duration::from_millis(500)),
    )
    .unwrap();
    edge.add_service(
        "chatty",
        Service::func("c 1", |_| Ok(vec![7; 5000])).max_output(4096),
    )
    .unwrap();

    for (svc, outcome) in [
        ("fails", "failed"),
        ("slow", "timed out"),
        ("chatty", "output too large"),
    ] {
        let id = robot.job_submit(ea, svc, b"", &[]).unwrap();
        let j = robot.job_wait(&id, WAIT).await.unwrap();
        assert_eq!(j.state, "done", "{svc}: {j:?}");
        assert_eq!(j.outcome.as_deref(), Some(outcome), "{svc}");
        assert!(j.output.is_none(), "{svc}: no output on failure");
        let b = robot.job_bundle(&id).unwrap();
        let v = b.verify(&Extra::default()).unwrap();
        assert!(v.ok(), "{svc}: {:?}", v.checks);
        assert_ne!(v.receipt.outcome, Outcome::Ok);
        // The receipt says there is no output, so no file matches it.
        let with_out = Extra {
            output: Some(b""),
            ..Default::default()
        };
        assert!(!b.verify(&with_out).unwrap().ok());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_executor_takes_every_job_in_the_end() {
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ran = Arc::new(AtomicUsize::new(0));
    let r = ran.clone();
    edge.add_service(
        "detect",
        Service::func("d 1", move |ctx: &JobCtx| {
            r.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            Ok(ctx.params.clone())
        }),
    )
    .unwrap();
    // More than the 4 jobs one requester may have open at once.
    let ids: Vec<String> = (0..7)
        .map(|i| {
            robot
                .job_submit(
                    edge.address(),
                    "detect",
                    format!("frame {i}").as_bytes(),
                    &[],
                )
                .unwrap()
        })
        .collect();
    for (i, id) in ids.iter().enumerate() {
        let j = robot.job_wait(id, Duration::from_secs(90)).await.unwrap();
        assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
        let out = exported(&robot, j.output.as_deref().unwrap(), &dir, &format!("o{i}"));
        assert_eq!(out, format!("frame {i}").as_bytes());
    }
    assert_eq!(ran.load(Ordering::SeqCst), 7, "each job ran exactly once");
}

/// The edge computer restarts while it runs the job. It forgets the job;
/// the robot notices, submits it again, and gets the result.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_survives_an_executor_restart() {
    let dir = TempDir::new().unwrap();
    let edge = start(&dir, "edge", &[]).await;
    let eport = edge.listen_port();
    let ea = edge.address();
    let robot = start(&dir, "robot", &[eport]).await;
    let ra = robot.address();
    wait_for("routes", WAIT, || {
        has_route(&robot, ea) && has_route(&edge, ra)
    })
    .await;
    edge.set_contact(&ra, "robot-1").unwrap();
    let slow = || {
        Service::func("slow-planner 1", |ctx: &JobCtx| {
            std::thread::sleep(Duration::from_secs(2));
            Ok(ctx.params.clone())
        })
    };
    edge.add_service("plan", slow()).unwrap();

    let id = robot.job_submit(ea, "plan", b"goal 1 1", &[]).unwrap();
    wait_for("job running on the edge", WAIT, || {
        edge.jobs().iter().any(|j| j.state == "running")
    })
    .await;
    edge.shutdown();
    drop(edge);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut c = cfg(&dir, "edge", &[]);
    c.listen = format!("127.0.0.1:{eport}").parse().unwrap();
    let edge = Node::start(c).await.unwrap();
    assert_eq!(edge.address(), ea);
    edge.add_service("plan", slow()).unwrap();
    let j = robot.job_wait(&id, Duration::from_secs(90)).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
    assert_eq!(
        exported(&robot, j.output.as_deref().unwrap(), &dir, "out"),
        b"goal 1 1"
    );
    assert!(robot
        .job_bundle(&id)
        .unwrap()
        .verify(&Extra::default())
        .unwrap()
        .ok());
}

/// The robot powers off after submitting. The edge finishes the job and
/// keeps the result; the robot collects it when it is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_survives_a_requester_restart() {
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ea = edge.address();
    edge.add_service(
        "plan",
        Service::func("slow-planner 1", |ctx: &JobCtx| {
            std::thread::sleep(Duration::from_millis(1500));
            let map = std::fs::read(&ctx.inputs[0])?;
            Ok(plan(&map, "home"))
        }),
    )
    .unwrap();
    let map = vec![5u8; 50_000];
    let map_id = add(&robot, &dir, "grid", &map);
    let id = robot.job_submit(ea, "plan", b"home", &[map_id]).unwrap();
    wait_for("job running on the edge", WAIT, || {
        edge.jobs().iter().any(|j| j.state == "running")
    })
    .await;
    robot.shutdown();
    drop(robot);
    wait_for("edge finished the job", WAIT, || {
        edge.jobs().iter().any(|j| j.state == "done")
    })
    .await;

    let robot = start(&dir, "robot", &[edge.listen_port()]).await;
    let j = robot.job_wait(&id, Duration::from_secs(90)).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
    assert_eq!(
        exported(&robot, j.output.as_deref().unwrap(), &dir, "out"),
        plan(&map, "home")
    );
    let rc = robot.job_bundle(&id).unwrap();
    assert!(rc.verify(&Extra::default()).unwrap().ok());
    let receipt = JobReceipt::decode(&jobs::from_hex(&rc.receipt).unwrap()).unwrap();
    assert_eq!(receipt.outcome, Outcome::Ok);
    assert_eq!(edge.jobs().len(), 1, "it ran once");
}

/// A service that is a program on disk, as `qxp run --service` installs it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn program_services_get_params_on_stdin_and_inputs_as_arguments() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let (robot, edge) = robot_and_edge(&dir).await;
    let ea = edge.address();
    let script = |name: &str, body: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let count = script(
        "count.sh",
        r#"read goal; echo "$1 $goal"; wc -c < "$2" | tr -d ' '; echo "$QXP_SERVICE""#,
    );
    let exit3 = script("exit3.sh", "echo partial; exit 3");
    let sleepy = script("sleepy.sh", "sleep 10");
    edge.add_service(
        "count",
        Service::program(&count, vec!["--mode=fast".into()]),
    )
    .unwrap();
    edge.add_service("exit3", Service::program(&exit3, vec![]))
        .unwrap();
    edge.add_service(
        "sleepy",
        Service::program(&sleepy, vec![]).timeout(Duration::from_millis(500)),
    )
    .unwrap();
    assert!(edge
        .services()
        .iter()
        .any(|(n, runs)| n == "count" && runs.ends_with("count.sh --mode=fast")));

    let map_id = add(&robot, &dir, "grid", &[1u8; 1234]);
    let id = robot.job_submit(ea, "count", b"dock\n", &[map_id]).unwrap();
    let j = robot.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("ok"), "{j:?}");
    let out = exported(&robot, j.output.as_deref().unwrap(), &dir, "count-out");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "--mode=fast dock\n1234\ncount\n"
    );
    // The receipt names the script's hash and its arguments.
    let v = robot
        .job_bundle(&id)
        .unwrap()
        .verify(&Extra::default())
        .unwrap();
    let code = jobs::sha256(&std::fs::read(&count).unwrap());
    assert_eq!(
        v.receipt.program,
        jobs::program_hash(&code, &["--mode=fast".to_string()])
    );

    let id = robot.job_submit(ea, "exit3", b"", &[]).unwrap();
    let j = robot.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(
        (j.outcome.as_deref(), j.exit_code),
        (Some("failed"), Some(3))
    );

    let t = Instant::now();
    let id = robot.job_submit(ea, "sleepy", b"", &[]).unwrap();
    let j = robot.job_wait(&id, WAIT).await.unwrap();
    assert_eq!(j.outcome.as_deref(), Some("timed out"));
    assert!(
        t.elapsed() < Duration::from_secs(9),
        "the program was stopped"
    );
}
