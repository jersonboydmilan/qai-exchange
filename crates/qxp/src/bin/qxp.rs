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
use qxp::{gateway, jobs, Address, Config, Node, Service};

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
        /// Run a program for other nodes as a job service, as
        /// NAME=PROGRAM [ARGS...], e.g. "plan=/opt/planner/bin/plan --fast".
        /// The program gets the job's input files as extra arguments and its
        /// parameters on stdin; its stdout is the result. Jobs are accepted
        /// from your contacts only, unless --jobs-open. Repeatable.
        #[arg(long = "service", value_parser = parse_service)]
        services: Vec<(String, PathBuf, Vec<String>)>,
        /// Seconds a job service may run before it is stopped.
        #[arg(long, default_value_t = 600)]
        service_timeout: u64,
        /// Run jobs for any node, not only contacts.
        #[arg(long)]
        jobs_open: bool,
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
    /// Large files: publish them, fetch them by id or name from any node
    /// that holds them (every block verified), list and remove them.
    Blob {
        #[command(subcommand)]
        cmd: BlobCmd,
    },
    /// Signed names under your key: OWNER/LABEL -> a blob or a node.
    Name {
        #[command(subcommand)]
        cmd: NameCmd,
    },
    /// Jobs: ask another node to run one of its services on your files,
    /// get the result and a signed receipt; check receipts offline.
    Job {
        #[command(subcommand)]
        cmd: JobCmd,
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

#[derive(Subcommand)]
enum BlobCmd {
    /// Publish a file. Prints its id; other nodes fetch it by id or name.
    Add {
        file: PathBuf,
        /// Also sign a name for it under your key, e.g. maps/site-3.
        #[arg(long)]
        name: Option<String>,
        /// A node that also holds it, listed in the name record. Repeatable.
        #[arg(long = "mirror")]
        mirrors: Vec<String>,
        /// Days the name record stays valid.
        #[arg(long, default_value_t = 30)]
        ttl_days: u64,
    },
    /// Fetch a blob by id, or by name (OWNER/LABEL), and save it. The
    /// download resumes where it stopped, and this node then serves it too.
    Get {
        target: String,
        /// A node to fetch from: the publisher or a mirror. Repeatable.
        #[arg(long = "from")]
        from: Vec<String>,
        /// Where to save it. Default: its file name, in the current directory.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Start the download and return; it continues in the background.
        #[arg(long)]
        no_wait: bool,
    },
    /// List blobs held or being fetched.
    Ls,
    /// Delete a blob, or stop and delete its download.
    Rm { id: String },
}

#[derive(Subcommand)]
enum NameCmd {
    /// Sign LABEL under your key, pointing to a blob id or a node address.
    Set {
        label: String,
        target: String,
        /// A node that also holds the blob. Repeatable.
        #[arg(long = "mirror")]
        mirrors: Vec<String>,
        /// Days the record stays valid (sign it again to renew or change it).
        #[arg(long, default_value_t = 30)]
        ttl_days: u64,
    },
    /// Look up OWNER/LABEL. OWNER is one of your contacts' names, an address, or "me".
    Get {
        name: String,
        /// Also ask this node (one that may hold the record). Repeatable.
        #[arg(long = "from")]
        from: Vec<String>,
    },
    /// List the name records this node holds: yours and those it has seen.
    Ls,
}

#[derive(Subcommand)]
enum JobCmd {
    /// Ask EXECUTOR (a contact's name or an address) to run SERVICE on the
    /// input files with the parameters; wait for the result, save it, and
    /// save the signed request and receipt next to it.
    Run {
        executor: String,
        service: String,
        /// An input file (sent as a blob). Repeatable; order is kept.
        #[arg(long = "input")]
        inputs: Vec<PathBuf>,
        /// Parameters, as text (the program reads them on stdin).
        #[arg(long, conflicts_with = "params_file")]
        params: Option<String>,
        /// Parameters, from a file (at most 64 KiB).
        #[arg(long)]
        params_file: Option<PathBuf>,
        /// Where to save the result. Default: SERVICE-JOBID.out
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Where to save the request and receipt. Default: OUTPUT.receipt.json
        #[arg(long)]
        receipt: Option<PathBuf>,
        /// Submit and return; the job continues in the background.
        #[arg(long)]
        no_wait: bool,
    },
    /// List jobs: yours, then those this node ran for others.
    Ls,
    /// List the services this node runs for others.
    Services,
    /// Save a finished job's request and receipt to a file.
    Receipt {
        id: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Check a receipt file offline (no node needed): both signatures, that
    /// the receipt answers the request, and any files given against it.
    Verify {
        receipt: PathBuf,
        /// The parameters the request was made with.
        #[arg(long, conflicts_with = "params_file")]
        params: Option<String>,
        #[arg(long)]
        params_file: Option<PathBuf>,
        /// The input files, in order.
        #[arg(long = "input")]
        inputs: Vec<PathBuf>,
        /// The output file.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Forget one of your jobs (stops working on it).
    Rm { id: String },
}

fn parse_service(s: &str) -> std::result::Result<(String, PathBuf, Vec<String>), String> {
    let (name, cmd) = s
        .split_once('=')
        .ok_or("expected NAME=PROGRAM [ARGS...], e.g. plan=/opt/planner/bin/plan")?;
    qxp::names::check_label(name.trim()).map_err(|e| e.to_string())?;
    let mut parts = cmd.split_whitespace();
    let prog = PathBuf::from(parts.next().ok_or("no program given")?);
    let prog = absolute(&prog).map_err(|e| e.to_string())?;
    if !prog.is_file() {
        return Err(format!("no such program: {}", prog.display()));
    }
    Ok((
        name.trim().to_string(),
        prog,
        parts.map(String::from).collect(),
    ))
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
            services,
            service_timeout,
            jobs_open,
        } => {
            let services = services
                .into_iter()
                .map(|(n, p, a)| {
                    let s =
                        Service::program(p, a).timeout(Duration::from_secs(service_timeout.max(1)));
                    (n, s)
                })
                .collect();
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
                jobs_open,
                ..Config::new(PathBuf::new())
            };
            run(cfg, gateway, services)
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
        Cmd::Blob { cmd } => blob_cmd(&dir, cmd),
        Cmd::Name { cmd } => name_cmd(&dir, cmd),
        Cmd::Job { cmd } => job_cmd(&dir, cmd),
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

fn absolute(p: &Path) -> Result<PathBuf> {
    Ok(if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()?.join(p)
    })
}

fn is_blob_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn strs(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect()
}

fn print_name(v: &serde_json::Value) {
    let owner = v["owner"].as_str().unwrap_or("?");
    let contact = v["owner_contact"].as_str().unwrap_or("");
    let shown = if v["mine"].as_bool() == Some(true) {
        "me".to_string()
    } else if !contact.is_empty() {
        contact.to_string()
    } else {
        owner.to_string()
    };
    let target = match (v["blob"].as_str(), v["node"].as_str()) {
        (Some(b), _) => format!("blob {b} ({} bytes)", v["size"]),
        (_, Some(n)) => format!("node {n}"),
        _ => "?".into(),
    };
    let days = v["expires_ms"]
        .as_u64()
        .unwrap_or(0)
        .saturating_sub(qxp::now_ms())
        / 86_400_000;
    let state = if v["expired"].as_bool() == Some(true) {
        "expired".to_string()
    } else {
        format!("valid {days} more day(s)")
    };
    println!(
        "{shown}/{} -> {target} [{state}]",
        v["label"].as_str().unwrap_or("?")
    );
    let mirrors = strs(&v["mirrors"]);
    if !mirrors.is_empty() {
        println!("  mirrors: {}", mirrors.join(", "));
    }
    if shown != owner {
        println!("  owner: {owner}");
    }
}

fn read_params(params: Option<String>, file: Option<PathBuf>) -> Result<Vec<u8>> {
    Ok(match (params, file) {
        (Some(p), _) => p.into_bytes(),
        (None, Some(f)) => std::fs::read(&f).with_context(|| format!("reading {}", f.display()))?,
        (None, None) => vec![],
    })
}

fn print_job(j: &serde_json::Value) {
    let peer = j["peer"].as_str().unwrap_or("?");
    let peer = j["peer_contact"]
        .as_str()
        .map_or(peer.to_string(), |c| format!("{c} ({peer})"));
    let side = if j["mine"].as_bool() == Some(true) {
        format!("on {peer}")
    } else {
        format!("for {peer}")
    };
    let mut state = j["state"].as_str().unwrap_or("?").to_string();
    if let Some(o) = j["outcome"].as_str() {
        state = format!("{state}: {o}, exit {}", j["exit_code"]);
    }
    let detail = j["detail"].as_str().unwrap_or_default();
    if !detail.is_empty() {
        state = format!("{state} ({detail})");
    }
    println!(
        "{} {} {side} [{state}]",
        j["job_id"].as_str().unwrap_or("?"),
        j["service"].as_str().unwrap_or("?")
    );
    if let Some(o) = j["output"].as_str() {
        let held = if j["mine"].as_bool() == Some(true) && j["output_ready"].as_bool() != Some(true)
        {
            ", fetching"
        } else {
            ""
        };
        println!("  output: blob {o} ({} bytes{held})", j["output_size"]);
    }
}

fn print_verdict(v: &jobs::Verdict) {
    let r = &v.request;
    let c = &v.receipt;
    println!("job {} : service {}", blob_hex(&r.job_id), r.service);
    println!("  requester: {}", r.requester_addr());
    println!("  executor : {}", r.executor);
    println!(
        "  outcome  : {} (exit {}), {} ms by the executor's clock",
        c.outcome.as_str(),
        c.exit_code,
        c.finished_ms - c.started_ms
    );
    println!("  program  : {}", blob_hex(&c.program));
    for (n, (id, size)) in r.inputs.iter().enumerate() {
        println!("  input {}  : blob {} ({size} bytes)", n + 1, blob_hex(id));
    }
    if let Some((id, size)) = c.output {
        println!("  output   : blob {} ({size} bytes)", blob_hex(&id));
    }
    println!("checks:");
    for (what, ok) in &v.checks {
        println!("  [{}] {what}", if *ok { "ok" } else { "FAILED" });
    }
    println!("not established by this receipt:");
    for n in jobs::NOT_ESTABLISHED {
        println!("  - {n}");
    }
}

fn blob_hex(b: &[u8]) -> String {
    qxp::blob::to_hex(b)
}

fn job_cmd(dir: &Path, cmd: JobCmd) -> Result<()> {
    match cmd {
        JobCmd::Run {
            executor,
            service,
            inputs,
            params,
            params_file,
            output,
            receipt,
            no_wait,
        } => {
            let params = read_params(params, params_file)?;
            let mut ids = Vec::new();
            for f in &inputs {
                let path = absolute(f)?;
                let v = api(
                    dir,
                    "POST",
                    "/api/blobs/add",
                    Some(serde_json::json!({ "path": path.to_string_lossy() })),
                )?;
                ids.push(v["id"].as_str().unwrap_or_default().to_string());
            }
            let v = api(
                dir,
                "POST",
                "/api/jobs/run",
                Some(serde_json::json!({
                    "executor": executor,
                    "service": service,
                    "params_hex": blob_hex(&params),
                    "inputs": ids,
                })),
            )?;
            let id = v["job_id"].as_str().context("no job id")?.to_string();
            println!("job {id}: {service} on {executor}");
            if no_wait {
                println!("running in the background; see `qxp job ls`");
                return Ok(());
            }
            let mut last = String::new();
            let j = loop {
                let v = api(dir, "GET", "/api/jobs", None)?;
                let j = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|j| j["job_id"].as_str() == Some(id.as_str()) && j["mine"] == true)
                    .cloned()
                    .context("the job disappeared (removed?)")?;
                let state = j["state"].as_str().unwrap_or("?").to_string();
                if state != last {
                    eprintln!("  {state}");
                    last = state.clone();
                }
                match state.as_str() {
                    "done" if j["output_ready"] == true => break j,
                    "rejected" | "failed" | "expired" => {
                        bail!("job {state}: {}", j["detail"].as_str().unwrap_or_default())
                    }
                    _ => std::thread::sleep(Duration::from_millis(300)),
                }
            };
            let short = &id[..12];
            let out = absolute(&output.unwrap_or_else(|| {
                PathBuf::from(format!("{}-{short}.out", service.replace('/', "-")))
            }))?;
            let rc_path = match receipt {
                Some(r) => absolute(&r)?,
                None => PathBuf::from(format!("{}.receipt.json", out.display())),
            };
            let bundle = api(
                dir,
                "POST",
                "/api/jobs/bundle",
                Some(serde_json::json!({ "id": id })),
            )?;
            std::fs::write(&rc_path, serde_json::to_vec_pretty(&bundle)?)?;
            if let Some(o) = j["output"].as_str() {
                api(
                    dir,
                    "POST",
                    "/api/blobs/export",
                    Some(serde_json::json!({ "id": o, "out": out.to_string_lossy() })),
                )?;
            }
            let outcome = j["outcome"].as_str().unwrap_or("?");
            if outcome == "ok" {
                println!(
                    "saved {} ({} bytes, verified)",
                    out.display(),
                    j["output_size"]
                );
            } else {
                println!("the job ended: {outcome} (exit {})", j["exit_code"]);
            }
            println!("receipt {}", rc_path.display());
            if outcome != "ok" {
                bail!("job {outcome}");
            }
            Ok(())
        }
        JobCmd::Ls => {
            let v = api(dir, "GET", "/api/jobs", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no jobs)");
            }
            for j in &items {
                print_job(j);
            }
            Ok(())
        }
        JobCmd::Services => {
            let v = api(dir, "GET", "/api/services", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no services; add one with `qxp run --service NAME=PROGRAM`)");
            }
            for s in items {
                println!(
                    "{} = {}",
                    s["name"].as_str().unwrap_or("?"),
                    s["runs"].as_str().unwrap_or("?")
                );
            }
            Ok(())
        }
        JobCmd::Receipt { id, output } => {
            let bundle = api(
                dir,
                "POST",
                "/api/jobs/bundle",
                Some(serde_json::json!({ "id": id })),
            )?;
            std::fs::write(&output, serde_json::to_vec_pretty(&bundle)?)?;
            println!("saved {}", output.display());
            Ok(())
        }
        JobCmd::Verify {
            receipt,
            params,
            params_file,
            inputs,
            output,
        } => {
            let bundle: jobs::Bundle = serde_json::from_slice(
                &std::fs::read(&receipt)
                    .with_context(|| format!("reading {}", receipt.display()))?,
            )
            .context("not a receipt file")?;
            let params = match (params, params_file) {
                (None, None) => None,
                (p, f) => Some(read_params(p, f)?),
            };
            let inputs = inputs
                .iter()
                .map(|p| std::fs::read(p).with_context(|| format!("reading {}", p.display())))
                .collect::<Result<Vec<_>>>()?;
            let output = output
                .map(|p| std::fs::read(&p).with_context(|| format!("reading {}", p.display())))
                .transpose()?;
            let extra = jobs::Extra {
                params: params.as_deref(),
                inputs: inputs.iter().map(Vec::as_slice).collect(),
                output: output.as_deref(),
            };
            let v = bundle.verify(&extra)?;
            print_verdict(&v);
            if !v.ok() {
                bail!("the receipt does not check out");
            }
            Ok(())
        }
        JobCmd::Rm { id } => {
            let v = api(
                dir,
                "POST",
                "/api/jobs/rm",
                Some(serde_json::json!({ "id": id })),
            )?;
            println!(
                "{}",
                if v["removed"] == true {
                    "removed"
                } else {
                    "no such job"
                }
            );
            Ok(())
        }
    }
}

fn blob_cmd(dir: &Path, cmd: BlobCmd) -> Result<()> {
    match cmd {
        BlobCmd::Add {
            file,
            name,
            mirrors,
            ttl_days,
        } => {
            let path = absolute(&file)?;
            let v = api(
                dir,
                "POST",
                "/api/blobs/add",
                Some(serde_json::json!({ "path": path.to_string_lossy() })),
            )?;
            let id = v["id"].as_str().unwrap_or("?").to_string();
            println!("published {} ({} bytes)", path.display(), v["size"]);
            println!("  id: {id}");
            if let Some(label) = name {
                let body = serde_json::json!({
                    "label": label, "blob": id, "mirrors": mirrors, "ttl_days": ttl_days
                });
                let n = api(dir, "POST", "/api/names/set", Some(body))?;
                println!(
                    "  name: {}/{} (others may use their contact name for you instead of the address)",
                    n["owner"].as_str().unwrap_or("?"),
                    n["label"].as_str().unwrap_or("?")
                );
            }
            Ok(())
        }
        BlobCmd::Get {
            target,
            from,
            output,
            no_wait,
        } => {
            let (id, sources, hint) = if is_blob_id(&target) {
                (target.to_lowercase(), from, String::new())
            } else {
                let v = api(
                    dir,
                    "POST",
                    "/api/names/resolve",
                    Some(serde_json::json!({ "name": target, "from": from })),
                )?;
                let id = v["blob"]
                    .as_str()
                    .with_context(|| format!("{target} names a node, not a blob"))?
                    .to_string();
                let mut s = from;
                s.push(v["owner"].as_str().unwrap_or_default().to_string());
                s.extend(strs(&v["mirrors"]));
                s.retain(|x| !x.is_empty());
                let label = v["label"].as_str().unwrap_or_default();
                let hint = label.rsplit('/').next().unwrap_or_default().to_string();
                println!("{target} -> blob {id} ({} bytes)", v["size"]);
                (id, s, hint)
            };
            let body = serde_json::json!({ "id": id, "from": sources, "name": hint });
            api(dir, "POST", "/api/blobs/get", Some(body))?;
            if no_wait {
                println!("fetching {id} in the background; see `qxp blob ls`");
                return Ok(());
            }
            let mut last_err = String::new();
            let info = loop {
                let v = api(dir, "GET", "/api/blobs", None)?;
                let b = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|b| b["id"].as_str() == Some(id.as_str()))
                    .cloned()
                    .context("the download disappeared (removed?)")?;
                let (have, total) = (
                    b["have_blocks"].as_u64().unwrap_or(0),
                    b["total_blocks"].as_u64().unwrap_or(0),
                );
                if b["complete"].as_bool() == Some(true) {
                    eprintln!("\r{total}/{total} blocks verified");
                    break b;
                }
                eprint!(
                    "\r{have}/{} blocks verified",
                    if total == 0 {
                        "?".into()
                    } else {
                        total.to_string()
                    }
                );
                let err = b["error"].as_str().unwrap_or_default().to_string();
                if !err.is_empty() && err != last_err && b["fetching"].as_bool() != Some(true) {
                    eprintln!("\n{err} (retrying; Ctrl-C leaves it downloading in the background)");
                    last_err = err;
                }
                std::thread::sleep(Duration::from_millis(500));
            };
            let name = info["name"].as_str().unwrap_or_default();
            let file = Path::new(name)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| id.clone());
            let out = absolute(&output.unwrap_or_else(|| PathBuf::from(file)))?;
            api(
                dir,
                "POST",
                "/api/blobs/export",
                Some(serde_json::json!({ "id": id, "out": out.to_string_lossy() })),
            )?;
            println!("saved {} ({} bytes, verified)", out.display(), info["size"]);
            Ok(())
        }
        BlobCmd::Ls => {
            let v = api(dir, "GET", "/api/blobs", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no blobs)");
            }
            for b in items {
                let state = if b["complete"].as_bool() == Some(true) {
                    if b["local"].as_bool() == Some(true) {
                        "published".to_string()
                    } else {
                        "mirrored".to_string()
                    }
                } else {
                    let mut s = format!(
                        "{}/{} blocks",
                        b["have_blocks"],
                        b["total_blocks"]
                            .as_u64()
                            .filter(|t| *t > 0)
                            .map_or("?".into(), |t| t.to_string())
                    );
                    if let Some(e) = b["error"].as_str() {
                        s.push_str(&format!(", last error: {e}"));
                    }
                    s
                };
                println!(
                    "{} {:>12} bytes  {}  [{state}]",
                    b["id"].as_str().unwrap_or("?"),
                    b["size"],
                    b["name"].as_str().unwrap_or("")
                );
            }
            Ok(())
        }
        BlobCmd::Rm { id } => {
            let v = api(
                dir,
                "POST",
                "/api/blobs/rm",
                Some(serde_json::json!({ "id": id })),
            )?;
            println!(
                "{}",
                if v["removed"].as_bool() == Some(true) {
                    "removed"
                } else {
                    "not held here"
                }
            );
            Ok(())
        }
    }
}

fn name_cmd(dir: &Path, cmd: NameCmd) -> Result<()> {
    match cmd {
        NameCmd::Set {
            label,
            target,
            mirrors,
            ttl_days,
        } => {
            let mut body = serde_json::json!({
                "label": label, "mirrors": mirrors, "ttl_days": ttl_days
            });
            if is_blob_id(&target) {
                body["blob"] = target.to_lowercase().into();
            } else {
                let a: Address = target.parse()?;
                body["node"] = a.to_string().into();
            }
            let v = api(dir, "POST", "/api/names/set", Some(body))?;
            print_name(&v);
            Ok(())
        }
        NameCmd::Get { name, from } => {
            let v = api(
                dir,
                "POST",
                "/api/names/resolve",
                Some(serde_json::json!({ "name": name, "from": from })),
            )?;
            print_name(&v);
            Ok(())
        }
        NameCmd::Ls => {
            let v = api(dir, "GET", "/api/names", None)?;
            let items = v.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                println!("(no names)");
            }
            for n in items {
                print_name(&n);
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
async fn run(cfg: Config, gw: SocketAddr, services: Vec<(String, Service)>) -> Result<()> {
    let site_dir = cfg
        .site_dir
        .clone()
        .unwrap_or_else(|| cfg.data_dir.join("site"));
    let serial = cfg.serial.clone();
    let jobs_open = cfg.jobs_open;
    let node = Arc::new(Node::start(cfg).await?);
    for (name, s) in services {
        node.add_service(&name, s)?;
    }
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
    for (name, runs) in node.services() {
        let who = if jobs_open { "anyone" } else { "contacts" };
        println!("  service : {name} = {runs} (jobs from {who})");
    }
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
