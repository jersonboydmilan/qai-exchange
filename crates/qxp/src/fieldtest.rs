//! `qxp fieldtest`: a self-contained, recorded check that QXP works between
//! real machines (ROADMAP O7).
//!
//! Run it on every machine at roughly the same time. Each run:
//!
//! 1. records the machine and probes for an internet route and DNS, so the
//!    report shows whether the test really ran with no upstream;
//! 2. publishes a test site (a page and a 700 KB file whose SHA-256 is on
//!    the page) and starts a node;
//! 3. waits until it can reach `expect` other nodes (found by LAN discovery,
//!    or through `peers`);
//! 4. for every node it can reach: sends a message and waits for the
//!    receipt, fetches the page and the file and checks the hash, and loads
//!    the page through the local browser gateway;
//! 5. waits for a message from every node it reached;
//! 6. keeps running for `linger` so slower machines can finish, and returns
//!    a Markdown report.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rand::RngCore;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::identity::Address;
use crate::node::{now_ms, Config, Node};

/// Size of the test file each node publishes.
pub const BIG_FILE: usize = 700_000;
const PREFIX: &str = "fieldtest from ";

/// What to run.
#[derive(Clone, Debug)]
pub struct Options {
    pub data_dir: PathBuf,
    pub name: String,
    pub listen: SocketAddr,
    pub peers: Vec<String>,
    /// UDP discovery port, or `None` for explicit peers only.
    pub discovery: Option<u16>,
    /// How many other nodes this machine should reach.
    pub expect: usize,
    /// Limit for each waiting step.
    pub timeout: Duration,
    /// How long to stay up after this machine's own checks.
    pub linger: Duration,
    pub announce_interval: Duration,
    /// Probe for an internet route and DNS (a few seconds when offline).
    pub probe_upstream: bool,
}

impl Options {
    pub fn new(data_dir: impl Into<PathBuf>, name: &str) -> Self {
        Options {
            data_dir: data_dir.into(),
            name: name.to_string(),
            listen: "0.0.0.0:4242".parse().unwrap(),
            peers: vec![],
            discovery: Some(4243),
            expect: 1,
            timeout: Duration::from_secs(120),
            linger: Duration::from_secs(60),
            announce_interval: Duration::from_secs(5),
            probe_upstream: true,
        }
    }
}

/// One checked item.
#[derive(Clone, Debug)]
pub struct Check {
    pub what: String,
    pub ok: bool,
    pub detail: String,
}

/// Outcome of a field test.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub checks: Vec<Check>,
    /// Facts recorded but not judged (machine, upstream probe, timings).
    pub facts: Vec<(String, String)>,
}

impl Report {
    pub fn passed(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.ok)
    }

    fn check(&mut self, what: impl Into<String>, ok: bool, detail: impl Into<String>) {
        self.checks.push(Check {
            what: what.into(),
            ok,
            detail: detail.into(),
        });
    }

    fn fact(&mut self, k: impl Into<String>, v: impl Into<String>) {
        self.facts.push((k.into(), v.into()));
    }

    pub fn fact_value(&self, k: &str) -> Option<&str> {
        self.facts
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    }

    pub fn markdown(&self) -> String {
        let mut s = String::new();
        let verdict = if self.passed() { "PASS" } else { "FAIL" };
        let _ = writeln!(s, "# QXP field test: {verdict}\n");
        let _ = writeln!(s, "| Fact | Value |\n|---|---|");
        for (k, v) in &self.facts {
            let _ = writeln!(s, "| {k} | {} |", v.replace('|', "\\|"));
        }
        let _ = writeln!(s, "\n| Check | Result | Detail |\n|---|---|---|");
        for c in &self.checks {
            let r = if c.ok { "pass" } else { "**FAIL**" };
            let _ = writeln!(
                s,
                "| {} | {r} | {} |",
                c.what.replace('|', "\\|"),
                c.detail.replace('|', "\\|")
            );
        }
        s
    }
}

fn hex(b: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(b)
}

fn ms(d: Duration) -> String {
    format!("{} ms", d.as_millis())
}

/// Try to reach the internet: TCP to three public resolvers, and DNS.
async fn probe_upstream() -> (bool, String) {
    let t = Duration::from_secs(3);
    let mut notes = vec![];
    let mut any = false;
    for target in ["1.1.1.1:443", "9.9.9.9:443", "8.8.8.8:53"] {
        let ok = matches!(
            tokio::time::timeout(t, TcpStream::connect(target)).await,
            Ok(Ok(_))
        );
        any |= ok;
        notes.push(format!("{target} {}", if ok { "reachable" } else { "no" }));
    }
    let dns = match tokio::time::timeout(t, tokio::net::lookup_host("example.com:80")).await {
        Ok(Ok(mut a)) => a.next().is_some(),
        _ => false,
    };
    any |= dns;
    notes.push(format!("DNS {}", if dns { "works" } else { "no" }));
    (any, notes.join(", "))
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Minimal HTTP GET against the local gateway. Returns status, headers, body.
async fn gateway_get(port: u16, path: &str) -> Result<(u16, String, Vec<u8>)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp).await?;
    let split = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("bad HTTP response")?;
    let head = String::from_utf8_lossy(&resp[..split]).to_string();
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .context("bad status line")?;
    Ok((status, head, resp[split + 4..].to_vec()))
}

async fn wait_for(timeout: Duration, mut f: impl FnMut() -> bool) -> Option<Duration> {
    let t = Instant::now();
    loop {
        if f() {
            return Some(t.elapsed());
        }
        if t.elapsed() >= timeout {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Run the field test on this machine.
pub async fn run(o: Options) -> Result<Report> {
    let mut r = Report::default();
    r.fact("Machine", hostname());
    r.fact(
        "System",
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    r.fact("qxp version", env!("CARGO_PKG_VERSION"));
    r.fact("Started (unix ms)", now_ms().to_string());
    r.fact("Name", o.name.clone());
    r.fact(
        "Discovery",
        match o.discovery {
            Some(p) => format!("UDP {p}"),
            None => "off".into(),
        },
    );
    r.fact(
        "Explicit peers",
        if o.peers.is_empty() {
            "none".into()
        } else {
            o.peers.join(", ")
        },
    );
    if o.probe_upstream {
        let (up, notes) = probe_upstream().await;
        r.fact(
            "Internet reachable",
            format!("{} ({notes})", if up { "YES" } else { "no" }),
        );
    }

    // Test site: a page that names the file's hash, and the file.
    let site = o.data_dir.join("fieldtest-site");
    std::fs::create_dir_all(&site)?;
    let mut big = vec![0u8; BIG_FILE];
    rand::rngs::OsRng.fill_bytes(&mut big);
    let big_sha = hex(&Sha256::digest(&big));
    std::fs::write(site.join("big.bin"), &big)?;

    let cfg = Config {
        name: o.name.clone(),
        listen: o.listen,
        peers: o.peers.clone(),
        discovery: o.discovery,
        site_dir: Some(site.clone()),
        announce_interval: o.announce_interval,
        ..Config::new(o.data_dir.clone())
    };
    let node = Arc::new(Node::start(cfg).await?);
    let me = node.address();
    std::fs::write(
        site.join("index.html"),
        format!(
            "<!doctype html><title>QXP field test</title><h1>{}</h1><p>address {me}</p><p>big.bin sha256: {big_sha}</p>\n",
            o.name
        ),
    )?;
    let gw = crate::gateway::start(node.clone(), "127.0.0.1:0".parse().unwrap()).await?;
    r.fact("Address", me.to_string());
    r.fact("Link port", node.listen_port().to_string());

    // 1. Reach the expected number of nodes.
    let found = wait_for(o.timeout, || node.status().routes.len() >= o.expect).await;
    let routes = node.status().routes;
    r.check(
        format!("reach {} other node(s)", o.expect),
        found.is_some(),
        match found {
            Some(d) => format!("{} reachable after {}", routes.len(), ms(d)),
            None => format!("only {} after {}", routes.len(), ms(o.timeout)),
        },
    );
    for rt in &routes {
        r.fact(
            format!("Route to {}", rt.addr),
            format!(
                "\"{}\", {} hop(s), {} path(s), via {}",
                rt.name, rt.hops, rt.paths, rt.via
            ),
        );
    }

    // 2. Per peer: message with receipt, page, file, gateway.
    let peers: Vec<(Address, String)> = routes.iter().map(|x| (x.addr, x.name.clone())).collect();
    for (peer, pname) in &peers {
        let label = if pname.is_empty() {
            peer.to_string()
        } else {
            format!("{pname} ({peer})")
        };
        let sent = Instant::now();
        match node.send_text(peer, &format!("{PREFIX}{} to {pname}", o.name)) {
            Ok(id) => {
                let got = wait_for(o.timeout, || {
                    node.outbox().iter().any(|m| m.msg_id == id && m.delivered)
                })
                .await;
                r.check(
                    format!("message to {label}, receipt back"),
                    got.is_some(),
                    match got {
                        Some(_) => format!("round trip {}", ms(sent.elapsed())),
                        None => format!("no receipt after {}", ms(o.timeout)),
                    },
                );
            }
            Err(e) => r.check(format!("message to {label}"), false, e.to_string()),
        }

        let t = Instant::now();
        let page = node.fetch(peer, "/index.html", o.timeout).await;
        let want = page.as_ref().ok().and_then(|p| {
            let s = String::from_utf8_lossy(&p.body);
            s.split("big.bin sha256: ")
                .nth(1)
                .map(|x| x.chars().take(64).collect::<String>())
        });
        r.check(
            format!("page from {label}"),
            want.is_some(),
            match &page {
                Ok(p) => format!(
                    "status {}, {} bytes, {}",
                    p.status,
                    p.body.len(),
                    ms(t.elapsed())
                ),
                Err(e) => e.to_string(),
            },
        );

        let t = Instant::now();
        let file = node.fetch(peer, "/big.bin", o.timeout).await;
        let el = t.elapsed();
        let (ok, detail) = match (&file, &want) {
            (Ok(f), Some(w)) => {
                let got = hex(&Sha256::digest(&f.body));
                let rate = f.body.len() as f64 / 1024.0 / el.as_secs_f64().max(1e-3);
                (
                    f.status == 200 && &got == w,
                    format!(
                        "{} bytes in {} ({rate:.0} KiB/s), sha256 {}",
                        f.body.len(),
                        ms(el),
                        if &got == w { "matches" } else { "MISMATCH" }
                    ),
                )
            }
            (Ok(_), None) => (false, "no expected hash (page failed)".into()),
            (Err(e), _) => (false, e.to_string()),
        };
        r.check(
            format!("700 KB file from {label}, hash checked"),
            ok,
            detail,
        );

        let (ok, detail) = match gateway_get(gw.port, &format!("/qxp/{peer}/index.html")).await {
            Ok((status, head, body)) => {
                let csp = head
                    .to_ascii_lowercase()
                    .contains("content-security-policy: sandbox");
                let named = String::from_utf8_lossy(&body).contains(&peer.to_string());
                (
                    status == 200 && csp && named,
                    format!(
                        "HTTP {status}, sandbox CSP {}",
                        if csp { "present" } else { "MISSING" }
                    ),
                )
            }
            Err(e) => (false, e.to_string()),
        };
        r.check(
            format!("page from {label} in a browser via the gateway"),
            ok,
            detail,
        );
    }

    // 3. A message from every node we reached.
    let heard = wait_for(o.timeout, || {
        let inbox = node.inbox();
        peers.iter().all(|(p, _)| {
            inbox
                .iter()
                .any(|m| m.from == *p && m.text.starts_with(PREFIX))
        })
    })
    .await;
    let inbox = node.inbox();
    let from: Vec<String> = peers
        .iter()
        .filter(|(p, _)| {
            inbox
                .iter()
                .any(|m| m.from == *p && m.text.starts_with(PREFIX))
        })
        .map(|(_, n)| n.clone())
        .collect();
    r.check(
        "message from every node reached",
        heard.is_some() && !peers.is_empty(),
        format!("from {}/{}: {}", from.len(), peers.len(), from.join(", ")),
    );

    // 4. Stay up for others.
    tokio::time::sleep(o.linger).await;
    let st = node.status();
    r.fact("Discovery interfaces", st.discovery.join("; "));
    r.fact("Queued packets at end", st.queued.to_string());
    r.fact("Finished (unix ms)", now_ms().to_string());
    node.shutdown();
    drop(gw);
    Ok(r)
}
