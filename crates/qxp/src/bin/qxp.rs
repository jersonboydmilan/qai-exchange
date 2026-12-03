//! `qxp`: run a QXP overlay node and talk to it.

#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use qxp::identity::Identity;
use qxp::{gateway, Address, Config, Node};

#[derive(Parser)]
#[command(
    name = "qxp",
    version,
    about = "QXP overlay node: a self-addressed network that works with or without the internet"
)]
struct Cli {
    /// Data directory (identity, inbox, site). Default: $QXP_HOME or ~/.qxp
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the node (foreground).
    Run {
        /// Label shown to others. Not unique, not trusted.
        #[arg(long, default_value = "")]
        name: String,
        /// TCP address to accept links on.
        #[arg(long, default_value = "0.0.0.0:4242")]
        listen: SocketAddr,
        /// Peer to keep a link to (host:port). Repeatable.
        #[arg(long = "peer")]
        peers: Vec<String>,
        /// Serial port or radio modem to run a link over, as
        /// PATH[:BAUD][,rate=BYTES_PER_SEC], e.g. /dev/ttyUSB0:57600 or
        /// COM3:9600,rate=300. Works with USB serial cables, drone telemetry
        /// radios, LoRa modems in transparent mode and Bluetooth serial.
        /// Point to point: one peer per port. Repeatable.
        #[arg(long = "serial", value_parser = parse_serial)]
        serial: Vec<String>,
        /// Disable LAN discovery.
        #[arg(long)]
        no_discovery: bool,
        /// UDP port for LAN discovery.
        #[arg(long, default_value_t = 4243)]
        discovery_port: u16,
        /// Local web gateway address (loopback only).
        #[arg(long, default_value = "127.0.0.1:4280")]
        gateway: SocketAddr,
        /// Directory to publish as this node's site. Default: <data>/site
        #[arg(long)]
        site: Option<PathBuf>,
        /// Seconds between announces.
        #[arg(long, default_value_t = 60)]
        announce_secs: u64,
        /// Log link and routing events.
        #[arg(short, long)]
        verbose: bool,
        /// Accept messages only from addresses in your contacts.
        #[arg(long)]
        contacts_only: bool,
    },
    /// Print this node's address (creates an identity if none exists).
    Id,
    /// Show links, reachable nodes and queue (needs a running node).
    Status,
    /// Show received messages.
    Inbox,
    /// Show sent messages and whether each was delivered.
    Outbox,
    /// Send an end-to-end encrypted message.
    Send { to: String, text: Vec<String> },
    /// Fetch a file from a node's site: ADDRESS[/path].
    Get {
        target: String,
        /// Write the body to this file instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Link to another node by host:port (kept up until the node stops).
    Connect { target: String },
    /// List contacts: addresses you have named yourself.
    Contacts,
    /// Name an address (your own label, shown instead of its self-chosen name).
    Contact {
        address: String,
        /// Your name for it. Omit with --remove.
        name: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Check that this machine can reach others and exchange messages and
    /// files with them, and write a report. Run it on every machine at once.
    /// Uses its own data directory (<data>/fieldtest) and identity.
    Fieldtest {
        /// Label for this machine in the report.
        #[arg(long)]
        name: String,
        /// Number of other machines this one should reach.
        #[arg(long, default_value_t = 1)]
        expect: usize,
        /// TCP address to accept links on.
        #[arg(long, default_value = "0.0.0.0:4242")]
        listen: SocketAddr,
        /// Peer to link to (host:port) instead of, or as well as, discovery.
        #[arg(long = "peer")]
        peers: Vec<String>,
        /// Disable LAN discovery.
        #[arg(long)]
        no_discovery: bool,
        /// UDP port for LAN discovery.
        #[arg(long, default_value_t = 4243)]
        discovery_port: u16,
        /// Seconds to wait for each step.
        #[arg(long, default_value_t = 120)]
        timeout: u64,
        /// Seconds to keep running afterwards, so other machines can finish.
        #[arg(long, default_value_t = 60)]
        linger: u64,
        /// Write the report here as well as to stdout.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

fn data_dir(cli: &Option<PathBuf>) -> PathBuf {
    if let Some(d) = cli {
        return d.clone();
    }
    if let Ok(d) = std::env::var("QXP_HOME") {
        return PathBuf::from(d);
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".qxp")
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let dir = data_dir(&cli.data);
    match cli.cmd {
        Cmd::Run {
            name,
            listen,
            peers,
            serial,
            no_discovery,
            discovery_port,
            gateway,
            site,
            announce_secs,
            verbose,
            contacts_only,
        } => {
            let cfg = Config {
                data_dir: dir,
                name,
                listen,
                peers,
                serial,
                discovery: (!no_discovery).then_some(discovery_port),
                site_dir: site,
                announce_interval: Duration::from_secs(announce_secs.max(1)),
                verbose,
                contacts_only,
                ..Config::new(PathBuf::new())
            };
            run(cfg, gateway)
        }
        Cmd::Id => {
            let id = Identity::load_or_create(&dir.join("identity.key"))?;
            println!("{}", id.address());
            Ok(())
        }
        Cmd::Status => {
            let v = api(&dir, "GET", "/api/status", None)?;
            print_status(&v);
            Ok(())
        }
        Cmd::Inbox => {
            let v = api(&dir, "GET", "/api/inbox", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no messages)");
            }
            for m in items {
                println!(
                    "from {} {}",
                    m["from"].as_str().unwrap_or("?"),
                    who(&m, "from_name")
                );
                println!("  {}", m["text"].as_str().unwrap_or(""));
            }
            Ok(())
        }
        Cmd::Outbox => {
            let v = api(&dir, "GET", "/api/status", None)?;
            let items = v["outbox"].as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no sent messages)");
            }
            let now = qxp::now_ms();
            for m in items {
                let sends = m["sends"].as_u64().unwrap_or(0);
                let state = match m["status"].as_str().unwrap_or("?") {
                    "delivered" => "delivered".to_string(),
                    "expired" => format!("expired after {sends} sends, not delivered"),
                    _ => {
                        let left = m["expires_ms"].as_u64().unwrap_or(0).saturating_sub(now);
                        format!(
                            "pending, sent {sends} times, retried for {}h more",
                            left / 3_600_000
                        )
                    }
                };
                println!("to {} [{state}]", m["to"].as_str().unwrap_or("?"));
                println!("  {}", m["text"].as_str().unwrap_or(""));
            }
            Ok(())
        }
        Cmd::Send { to, text } => {
            let to: Address = to.parse()?;
            let body = serde_json::json!({ "to": to.to_string(), "text": text.join(" ") });
            let v = api(&dir, "POST", "/api/send", Some(body))?;
            println!(
                "sent message {} (retried until delivered or 7 days pass; see `qxp outbox`)",
                v["msg_id"].as_str().unwrap_or("?")
            );
            Ok(())
        }
        Cmd::Get { target, output } => {
            let (addr, path) = match target.split_once('/') {
                Some((a, p)) => (a.to_string(), format!("/{p}")),
                None => (target.clone(), "/".to_string()),
            };
            let addr: Address = addr.parse()?;
            let (status, body) = http(&dir, "GET", &format!("/qxp/{addr}{path}"), None)?;
            match output {
                Some(f) => std::fs::write(&f, &body)?,
                None => std::io::stdout().write_all(&body)?,
            }
            if status != 200 {
                bail!("status {status}");
            }
            Ok(())
        }
        Cmd::Connect { target } => {
            api(
                &dir,
                "POST",
                "/api/connect",
                Some(serde_json::json!({ "target": target })),
            )?;
            println!("dialing {target}");
            Ok(())
        }
        Cmd::Contacts => {
            let v = api(&dir, "GET", "/api/contacts", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no contacts)");
            }
            for c in items {
                println!(
                    "{} {}",
                    c["addr"].as_str().unwrap_or("?"),
                    c["name"].as_str().unwrap_or("")
                );
            }
            Ok(())
        }
        Cmd::Contact {
            address,
            name,
            remove,
        } => {
            let addr: Address = address.parse()?;
            let name = if remove {
                String::new()
            } else {
                name.context("give a name, or --remove")?
            };
            let body = serde_json::json!({ "addr": addr.to_string(), "name": name });
            api(&dir, "POST", "/api/contacts", Some(body))?;
            println!("{}", if remove { "removed" } else { "saved" });
            Ok(())
        }
        Cmd::Fieldtest {
            name,
            expect,
            listen,
            peers,
            no_discovery,
            discovery_port,
            timeout,
            linger,
            out,
        } => {
            let o = qxp::fieldtest::Options {
                listen,
                peers,
                discovery: (!no_discovery).then_some(discovery_port),
                expect,
                timeout: Duration::from_secs(timeout),
                linger: Duration::from_secs(linger),
                ..qxp::fieldtest::Options::new(dir.join("fieldtest"), &name)
            };
            eprintln!(
                "field test \"{name}\": waiting for {expect} other node(s) (up to {timeout}s per step)..."
            );
            let report = fieldtest(o)?;
            let md = report.markdown();
            println!("{md}");
            if let Some(f) = out {
                std::fs::write(&f, &md)?;
                eprintln!("report written to {}", f.display());
            }
            if !report.passed() {
                bail!("field test failed");
            }
            Ok(())
        }
    }
}

#[tokio::main]
async fn fieldtest(o: qxp::fieldtest::Options) -> Result<qxp::fieldtest::Report> {
    qxp::fieldtest::run(o).await
}

/// Check a `--serial` value early, so a typo fails before the node starts.
fn parse_serial(s: &str) -> Result<String, String> {
    qxp::serial::SerialSpec::parse(s)
        .map(|_| s.to_string())
        .map_err(|e| e.to_string())
}

#[tokio::main]
async fn run(cfg: Config, gw: SocketAddr) -> Result<()> {
    let site_dir = cfg
        .site_dir
        .clone()
        .unwrap_or_else(|| cfg.data_dir.join("site"));
    let serial = cfg.serial.clone();
    let node = Arc::new(Node::start(cfg).await?);
    let g = gateway::start(node.clone(), gw).await?;
    println!("QXP node running");
    println!("  address : {}", node.address());
    println!(
        "  links on: tcp port {} (LAN peers find each other automatically)",
        node.listen_port()
    );
    for s in &serial {
        println!("  serial  : {s}");
    }
    println!("  site dir: {}", site_dir.display());
    println!("  open    : http://127.0.0.1:{}/", g.port);
    tokio::signal::ctrl_c().await?;
    println!("stopping");
    node.shutdown();
    Ok(())
}

fn gateway_info(dir: &Path) -> Result<(u16, String)> {
    let p = dir.join("gateway.json");
    let b = std::fs::read(&p).with_context(|| {
        format!(
            "no running node found ({} missing); start one with `qxp run`",
            p.display()
        )
    })?;
    let v: serde_json::Value = serde_json::from_slice(&b)?;
    let port = v["port"].as_u64().context("bad gateway.json")? as u16;
    let token = v["token"].as_str().context("bad gateway.json")?.to_string();
    Ok((port, token))
}

fn http(
    dir: &Path,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<(u16, Vec<u8>)> {
    let (port, token) = gateway_info(dir)?;
    let mut s = TcpStream::connect(("127.0.0.1", port)).with_context(|| {
        format!("cannot reach the node's gateway on port {port}; is `qxp run` running?")
    })?;
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-QXP-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp)?;
    let split = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("bad response")?;
    let head = String::from_utf8_lossy(&resp[..split]);
    let status: u16 = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .context("bad status line")?;
    Ok((status, resp[split + 4..].to_vec()))
}

fn api(
    dir: &Path,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value> {
    let (status, b) = http(dir, method, path, body)?;
    let v: serde_json::Value = serde_json::from_slice(&b).context("bad JSON from node")?;
    if status != 200 {
        bail!("{}", v["error"].as_str().unwrap_or("request failed"));
    }
    Ok(v)
}

fn print_status(v: &serde_json::Value) {
    let s = &v["status"];
    println!(
        "address {}  {}",
        s["address"].as_str().unwrap_or("?"),
        s["name"].as_str().unwrap_or("")
    );
    println!("links:");
    for l in s["links"].as_array().into_iter().flatten() {
        println!(
            "  {} {:<28} via {}",
            l["peer"].as_str().unwrap_or("?"),
            who(l, "name"),
            l["remote"].as_str().unwrap_or("?")
        );
    }
    println!("reachable:");
    for r in s["routes"].as_array().into_iter().flatten() {
        println!(
            "  {} {:<28} {} hops, {} path(s)",
            r["addr"].as_str().unwrap_or("?"),
            who(r, "name"),
            r["hops"],
            r["paths"]
        );
    }
    println!(
        "known identities: {}   queued packets: {}   sent messages awaiting receipt: {}",
        s["known"], s["queued"], s["outbox_pending"]
    );
    for d in s["discovery"].as_array().into_iter().flatten() {
        println!("discovery: {}", d.as_str().unwrap_or("?"));
    }
    if s["contacts_only"].as_bool() == Some(true) {
        println!(
            "contacts-only: messages from non-contacts are dropped ({} so far)",
            s["blocked"]
        );
    }
}

/// Your own name for a node (marked ✓), or its self-chosen name marked as
/// unverified, so a copied name cannot pass as someone you know.
fn who(v: &serde_json::Value, name_key: &str) -> String {
    let contact = v["contact"].as_str().unwrap_or("");
    let name = v[name_key].as_str().unwrap_or("");
    if !contact.is_empty() {
        format!("{contact} ✓")
    } else if !name.is_empty() {
        format!("\"{name}\" (unverified)")
    } else {
        String::new()
    }
}
