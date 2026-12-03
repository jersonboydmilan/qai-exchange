//! Large files, mirrors and signed names (ROADMAP O12, ADR-0031), on
//! in-process nodes over loopback with discovery off.
//!
//! The physical-AI scenario: a fleet operator publishes a map (or a model,
//! or firmware) once; robots fetch it block by block, check every block
//! against its id, and then serve it to each other, so the file keeps
//! spreading after the publisher goes offline. A name such as
//! `hq/maps/site-3` points to the current version, signed by the operator.

use std::time::{Duration, Instant};

use qxp::blob::{self, Hash};
use qxp::{Address, Config, Node, Target};
use rand::rngs::StdRng;
use rand::{RngCore, SeedableRng};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(20);
const DAY: Duration = Duration::from_secs(24 * 3600);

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

fn random_file(dir: &TempDir, name: &str, len: usize, seed: u64) -> (std::path::PathBuf, Vec<u8>) {
    let mut b = vec![0u8; len];
    StdRng::seed_from_u64(seed).fill_bytes(&mut b);
    let p = dir.path().join(name);
    std::fs::write(&p, &b).unwrap();
    (p, b)
}

fn exported(n: &Node, id: &Hash, dir: &TempDir, name: &str) -> Vec<u8> {
    let out = dir.path().join(name);
    n.blob_export(id, &out).unwrap();
    std::fs::read(out).unwrap()
}

/// publisher -- relay -- robot: the robot fetches a large file across a
/// relay; after the publisher leaves, the relay fetches it from the robot.
#[tokio::test(flavor = "multi_thread")]
async fn large_file_crosses_a_relay_and_spreads_after_the_publisher_leaves() {
    let dir = TempDir::new().unwrap();
    let relay = start(&dir, "relay", &[]).await;
    let publisher = start(&dir, "publisher", &[relay.listen_port()]).await;
    let robot = start(&dir, "robot", &[relay.listen_port()]).await;
    let (pa, ra) = (publisher.address(), robot.address());
    wait_for("routes both ways", WAIT, || {
        has_route(&robot, pa) && has_route(&publisher, ra)
    })
    .await;

    // 3 MiB: about 1,500 leaves and a three-level tree.
    let (file, body) = random_file(&dir, "map-site-3.bin", 3 << 20, 1);
    let info = publisher.blob_add(&file).unwrap();
    assert!(info.complete && info.local);
    assert_eq!(info.size, body.len() as u64);
    let id = blob::parse_id(&info.id).unwrap();
    assert_eq!(id, blob::id_of(&body), "the id is the content's hash tree");

    let rep = robot.blob_fetch(&id, &[pa], "map").await.unwrap();
    assert_eq!(rep.size, body.len() as u64);
    assert_eq!(rep.from, vec![pa]);
    assert_eq!(rep.rejected, 0);
    assert_eq!(exported(&robot, &id, &dir, "robot-copy"), body);
    let held = robot.blob(&id).unwrap();
    assert!(held.complete && !held.local, "fetched, so a mirror");
    // Nothing was stored on the relay: it only forwarded encrypted packets.
    assert!(relay.blobs().is_empty());

    // The publisher goes away; the relay can still get the file, from the robot.
    publisher.shutdown();
    drop(publisher);
    let rep = relay.blob_fetch(&id, &[pa, ra], "").await.unwrap();
    assert_eq!(rep.from, vec![ra]);
    assert_eq!(exported(&relay, &id, &dir, "relay-copy"), body);

    // Fetching what is already held does nothing; removing works.
    assert_eq!(relay.blob_fetch(&id, &[ra], "").await.unwrap().blocks, 0);
    assert!(relay.blob_remove(&id).unwrap());
    assert!(relay.blob(&id).is_none());
}

/// A mirror whose copy is damaged (or which lies) is caught at the first
/// bad block and dropped; the download finishes from an honest source.
#[tokio::test(flavor = "multi_thread")]
async fn a_lying_mirror_is_dropped_and_the_file_arrives_intact() {
    let dir = TempDir::new().unwrap();
    let hub = start(&dir, "hub", &[]).await;
    let publisher = start(&dir, "publisher", &[hub.listen_port()]).await;
    let liar = start(&dir, "liar", &[hub.listen_port()]).await;
    let robot = start(&dir, "robot", &[hub.listen_port()]).await;
    let (pa, la) = (publisher.address(), liar.address());
    wait_for("routes", WAIT, || {
        has_route(&robot, pa) && has_route(&robot, la) && has_route(&liar, pa)
    })
    .await;

    let (file, body) = random_file(&dir, "model.bin", 400_000, 2);
    let id = blob::parse_id(&publisher.blob_add(&file).unwrap().id).unwrap();
    liar.blob_fetch(&id, &[pa], "").await.unwrap();
    // Flip one byte in every leaf of the liar's copy.
    let data = liar
        .data_dir()
        .join("blobs")
        .join(blob::to_hex(&id))
        .join("data");
    let mut d = std::fs::read(&data).unwrap();
    for i in (0..d.len()).step_by(blob::BLOCK) {
        d[i] ^= 0x55;
    }
    std::fs::write(&data, d).unwrap();

    let rep = robot.blob_fetch(&id, &[la, pa], "").await.unwrap();
    assert!(rep.rejected >= 1, "the liar was asked and caught: {rep:?}");
    assert!(rep.from.contains(&pa));
    assert_eq!(exported(&robot, &id, &dir, "out"), body);
    // The liar's own export notices its damaged copy.
    assert!(liar.blob_export(&id, &dir.path().join("liar-out")).is_err());
}

/// `hq/maps/site-3` names the current map. Resolving works through a
/// mirror while hq is offline, and an older record never replaces a newer one.
#[tokio::test(flavor = "multi_thread")]
async fn names_resolve_through_mirrors_and_never_roll_back() {
    let dir = TempDir::new().unwrap();
    let base = start(&dir, "base", &[]).await;
    let hq = start(&dir, "hq", &[base.listen_port()]).await;
    let robot = start(&dir, "robot", &[base.listen_port()]).await;
    let (ha, ba) = (hq.address(), base.address());
    wait_for("routes", WAIT, || {
        has_route(&robot, ha) && has_route(&base, ha) && has_route(&robot, ba)
    })
    .await;
    robot.set_contact(&ha, "hq").unwrap();
    assert_eq!(robot.owner_of("hq").unwrap(), ha);
    assert_eq!(robot.owner_of("me").unwrap(), robot.address());
    assert!(robot.owner_of("nobody").is_err());

    // Version 1 of the map, named and mirrored on the base station.
    let (f1, v1) = random_file(&dir, "site-3-v1.map", 50_000, 3);
    let id1 = blob::parse_id(&hq.blob_add(&f1).unwrap().id).unwrap();
    let t1 = Target::Blob {
        id: id1,
        size: v1.len() as u64,
    };
    hq.name_set("maps/site-3", t1, vec![ba], 30 * DAY).unwrap();
    // The base resolves the name (and so holds the record) and mirrors the file.
    let r = base.resolve(&ha, "maps/site-3", &[], WAIT).await.unwrap();
    assert_eq!(r.target, t1);
    base.blob_fetch(&id1, &[ha], "").await.unwrap();

    // Version 2: hq re-points the name. The robot resolves while hq is up.
    let (f2, v2) = random_file(&dir, "site-3-v2.map", 60_000, 4);
    let id2 = blob::parse_id(&hq.blob_add(&f2).unwrap().id).unwrap();
    let t2 = Target::Blob {
        id: id2,
        size: v2.len() as u64,
    };
    hq.name_set("maps/site-3", t2, vec![ba], 30 * DAY).unwrap();
    let owner = robot.owner_of("hq").unwrap();
    let r2 = robot
        .resolve(&owner, "maps/site-3", &[ba], WAIT)
        .await
        .unwrap();
    assert_eq!(r2.target, t2);
    assert!(r2.verify());

    // hq goes offline. The base still holds version 1 only; asking it does
    // not take the robot back to the older record.
    hq.shutdown();
    drop(hq);
    let again = robot
        .resolve(&owner, "maps/site-3", &[ba], Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(again.target, t2, "rolled back to an older record");
    assert_eq!(again.seq, r2.seq);

    // A node that never saw hq resolves through the base, then fetches
    // version 1 from the mirror the record lists.
    let late = start(&dir, "late", &[base.listen_port()]).await;
    wait_for("late sees base", WAIT, || has_route(&late, ba)).await;
    let r = late.resolve(&ha, "maps/site-3", &[ba], WAIT).await.unwrap();
    assert_eq!(r.target, t1, "the base holds version 1");
    let Target::Blob { id, .. } = r.target else {
        unreachable!()
    };
    let mut from = r.mirrors.clone();
    from.push(ha);
    let rep = late.blob_fetch(&id, &from, "").await.unwrap();
    assert_eq!(rep.from, vec![ba]);
    assert_eq!(exported(&late, &id, &dir, "late-v1"), v1);

    // Unknown names fail cleanly; held names survive a restart and are
    // used while nobody can be asked.
    assert!(robot
        .resolve(&ha, "maps/site-4", &[ba], Duration::from_secs(3))
        .await
        .is_err());
    assert!(robot
        .names()
        .iter()
        .any(|n| n.label == "maps/site-3" && !n.mine));
    let rdir = robot.data_dir().to_path_buf();
    robot.shutdown();
    drop(robot);
    let mut c = Config::new(rdir);
    c.listen = "127.0.0.1:0".parse().unwrap();
    c.discovery = None;
    let robot = Node::start(c).await.unwrap();
    let offline = robot
        .resolve(&ha, "maps/site-3", &[], Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(offline.target, t2, "cached record used offline");
    assert!(robot.name_set("Bad Label", t2, vec![], DAY).is_err());
    assert!(robot
        .name_set("ok", t2, vec![], Duration::from_secs(1))
        .is_err());
}

/// A download in the background survives the downloader restarting: it
/// picks up from the verified blocks and the remembered sources.
#[tokio::test(flavor = "multi_thread")]
async fn background_download_resumes_after_restart() {
    let dir = TempDir::new().unwrap();
    let publisher = start(&dir, "publisher", &[]).await;
    let pa = publisher.address();
    let pport = publisher.listen_port();
    let robot = start(&dir, "robot", &[pport]).await;
    wait_for("route", WAIT, || has_route(&robot, pa)).await;

    let (file, body) = random_file(&dir, "firmware.bin", 24 << 20, 5);
    let id = blob::parse_id(&publisher.blob_add(&file).unwrap().id).unwrap();
    robot
        .blob_fetch_background(&id, &[pa], "firmware.bin")
        .unwrap();
    wait_for("some blocks verified", WAIT, || {
        robot.blob(&id).is_some_and(|b| b.have_blocks > 0)
    })
    .await;
    let rdir = robot.data_dir().to_path_buf();
    robot.shutdown();
    drop(robot);
    // Give aborted tasks a moment to drop their file handles.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let robot = start(&dir, "robot", &[pport]).await;
    assert_eq!(robot.data_dir(), rdir);
    let b = robot.blob(&id).unwrap();
    assert!(
        !b.complete,
        "stopped part way (raise the file size if this fails)"
    );
    assert_eq!(b.name, "firmware.bin");
    wait_for(
        "download finished after restart",
        Duration::from_secs(120),
        || robot.blob(&id).is_some_and(|b| b.complete),
    )
    .await;
    assert_eq!(exported(&robot, &id, &dir, "fw"), body);
}
