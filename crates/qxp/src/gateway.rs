//! Local HTTP gateway: lets an ordinary web browser and the `qxp` CLI use
//! the overlay.
//!
//! * `GET /` is a small web app: inbox, send, peers, routes, browse.
//! * `GET /qxp/<address>/<path>` fetches `<path>` from that node's site over
//!   the overlay, so overlay sites open in any browser.
//! * `/api/*` is the control API used by the UI and CLI. It requires the
//!   `X-QXP-Token` header, which a remote page cannot read or set.
//!
//! The gateway binds to loopback only, checks the `Host` header (against DNS
//! rebinding), and serves overlay content in a CSP sandbox with scripts
//! disabled and no access to the real internet.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use rand::RngCore;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::blob;
use crate::identity::{write_private, Address};
use crate::jobs;
use crate::names::{self, Target};
use crate::node::{NameInfo, Node};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(15);

const SITE_CSP: &str = "sandbox allow-forms allow-popups; default-src 'self' data: 'unsafe-inline'; form-action 'none'";

pub struct Gateway {
    pub port: u16,
    pub token: String,
    task: JoinHandle<()>,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Start the gateway on `bind` (must be a loopback address) and write
/// `<data_dir>/gateway.json` so the CLI can find it.
pub async fn start(node: Arc<Node>, bind: SocketAddr) -> Result<Gateway> {
    ensure!(
        bind.ip().is_loopback(),
        "the gateway must bind to a loopback address"
    );
    let listener = TcpListener::bind(bind)
        .await
        .with_context(|| format!("binding gateway {bind}"))?;
    let port = listener.local_addr()?.port();
    let mut t = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut t);
    let token = data_encoding::HEXLOWER.encode(&t);
    let info = serde_json::json!({ "port": port, "token": token });
    write_private(
        &node.data_dir().join("gateway.json"),
        info.to_string().as_bytes(),
    )?;
    let tok = token.clone();
    let conns = Arc::new(tokio::sync::Semaphore::new(MAX_CONNS));
    let task = tokio::spawn(async move {
        loop {
            let Ok((s, _)) = listener.accept().await else {
                continue;
            };
            let Ok(permit) = conns.clone().try_acquire_owned() else {
                continue; // over the limit: drop the connection
            };
            let (node, tok) = (node.clone(), tok.clone());
            tokio::spawn(async move {
                let _ = handle(node, s, port, &tok).await;
                drop(permit);
            });
        }
    });
    Ok(Gateway { port, token, task })
}

struct Req {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

async fn read_req(s: &mut TcpStream) -> Result<Req> {
    let mut buf = Vec::with_capacity(1024);
    let head_end = loop {
        let mut chunk = [0u8; 2048];
        let n = s.read(&mut chunk).await?;
        ensure!(n > 0, "connection closed");
        buf.extend_from_slice(&chunk[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        ensure!(buf.len() <= MAX_HEAD, "request head too large");
    };
    let head = std::str::from_utf8(&buf[..head_end])?;
    let mut lines = head.split("\r\n");
    let mut rl = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(path), Some(ver)) = (rl.next(), rl.next(), rl.next()) else {
        bail!("bad request line")
    };
    ensure!(ver.starts_with("HTTP/1."), "unsupported HTTP version");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .map(|(_, v)| v.parse())
        .transpose()?
        .unwrap_or(0);
    ensure!(len <= MAX_BODY, "request body too large");
    let mut body = buf[head_end + 4..].to_vec();
    ensure!(body.len() <= len, "body longer than content-length");
    let mut rest = vec![0u8; len - body.len()];
    s.read_exact(&mut rest).await?;
    body.extend_from_slice(&rest);
    Ok(Req {
        method: method.to_string(),
        path: path.to_string(),
        headers,
        body,
    })
}

struct Resp {
    status: u16,
    ctype: String,
    body: Vec<u8>,
    extra: Vec<(&'static str, String)>,
}

impl Resp {
    fn new(status: u16, ctype: &str, body: impl Into<Vec<u8>>) -> Resp {
        Resp {
            status,
            ctype: ctype.into(),
            body: body.into(),
            extra: vec![],
        }
    }
    fn json(v: serde_json::Value) -> Resp {
        Resp::new(200, "application/json", v.to_string())
    }
    fn err(status: u16, msg: &str) -> Resp {
        Resp::new(
            status,
            "application/json",
            serde_json::json!({ "error": msg }).to_string(),
        )
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}

async fn write_resp(s: &mut TcpStream, r: Resp) -> Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\n",
        r.status,
        reason(r.status),
        r.ctype,
        r.body.len()
    );
    for (k, v) in r.extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).await?;
    s.write_all(&r.body).await?;
    s.shutdown().await?;
    Ok(())
}

fn host_ok(req: &Req, port: u16) -> bool {
    let Some(h) = req.header("host") else {
        return false;
    };
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ]
    .iter()
    .any(|ok| ok == h)
}

fn token_ok(req: &Req, token: &str) -> bool {
    let Some(t) = req.header("x-qxp-token") else {
        return false;
    };
    t.len() == token.len()
        && t.bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

#[derive(Deserialize)]
struct SendBody {
    to: String,
    text: String,
}

#[derive(Deserialize)]
struct ConnectBody {
    target: String,
}

#[derive(Deserialize)]
struct ContactBody {
    addr: String,
    name: String,
}

#[derive(Deserialize)]
struct PathBody {
    path: String,
}

#[derive(Deserialize)]
struct BlobGetBody {
    id: String,
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct BlobOutBody {
    id: String,
    out: String,
}

#[derive(Deserialize)]
struct IdBody {
    id: String,
}

#[derive(Deserialize)]
struct NameSetBody {
    label: String,
    #[serde(default)]
    blob: Option<String>,
    #[serde(default)]
    node: Option<String>,
    #[serde(default)]
    mirrors: Vec<String>,
    #[serde(default = "default_ttl_days")]
    ttl_days: u64,
}

fn default_ttl_days() -> u64 {
    30
}

#[derive(Deserialize)]
struct ResolveBody {
    name: String,
    #[serde(default)]
    from: Vec<String>,
}

#[derive(Deserialize)]
struct JobRunBody {
    /// An address, a contact's name, or "me".
    executor: String,
    service: String,
    /// Parameters as text, or as hex in `params_hex`.
    #[serde(default)]
    params: String,
    #[serde(default)]
    params_hex: Option<String>,
    /// Blob ids held here.
    #[serde(default)]
    inputs: Vec<String>,
}

fn addrs(v: &[String]) -> Result<Vec<Address>> {
    v.iter().map(|s| s.parse()).collect()
}

/// Concurrent gateway connections.
const MAX_CONNS: usize = 64;

async fn handle(node: Arc<Node>, mut s: TcpStream, port: u16, token: &str) -> Result<()> {
    let req = match tokio::time::timeout(Duration::from_secs(15), read_req(&mut s)).await {
        Ok(Ok(r)) => r,
        _ => return write_resp(&mut s, Resp::err(400, "bad request")).await,
    };
    let resp = if !host_ok(&req, port) {
        Resp::err(403, "bad Host header")
    } else {
        route(&node, &req, token).await
    };
    write_resp(&mut s, resp).await
}

async fn route(node: &Arc<Node>, req: &Req, token: &str) -> Resp {
    let path = req.path.as_str();
    if path == "/" {
        return Resp::new(200, "text/html; charset=utf-8", ui_html(token));
    }
    if let Some(rest) = path.strip_prefix("/qxp/") {
        if req.method != "GET" {
            return Resp::err(405, "GET only");
        }
        return browse(node, rest).await;
    }
    if let Some(api) = path.strip_prefix("/api/") {
        if !token_ok(req, token) {
            return Resp::err(403, "missing or wrong X-QXP-Token");
        }
        return api_call(node, &req.method, api, &req.body).await;
    }
    Resp::err(404, "not found")
}

async fn browse(node: &Arc<Node>, rest: &str) -> Resp {
    let (addr_s, sub) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => {
            // Redirect so that relative links in the site resolve under it.
            let mut r = Resp::new(301, "text/plain", "");
            r.extra.push(("Location", format!("/qxp/{rest}/")));
            return r;
        }
    };
    let Ok(addr) = addr_s.parse::<Address>() else {
        return Resp::new(400, "text/plain; charset=utf-8", "Not a QXP address.");
    };
    if !node.knows(&addr) {
        return Resp::new(
            404,
            "text/plain; charset=utf-8",
            format!("Unknown address {addr}: no announce from it has reached this node yet."),
        );
    }
    match node.fetch(&addr, &sub, FETCH_TIMEOUT).await {
        Ok(p) => {
            let mut r = Resp::new(p.status, &p.ctype, p.body);
            r.extra.push(("Content-Security-Policy", SITE_CSP.into()));
            r
        }
        Err(e) => Resp::new(504, "text/plain; charset=utf-8", format!("{e}")),
    }
}

async fn api_call(node: &Arc<Node>, method: &str, api: &str, body: &[u8]) -> Resp {
    match (method, api) {
        ("GET", "status") => {
            Resp::json(serde_json::json!({ "status": node.status(), "outbox": node.outbox() }))
        }
        ("GET", "inbox") => Resp::json(serde_json::json!(node.inbox())),
        ("POST", "send") => {
            let Ok(b) = serde_json::from_slice::<SendBody>(body) else {
                return Resp::err(400, "expected {to, text}");
            };
            let to = match b.to.parse::<Address>() {
                Ok(a) => a,
                Err(e) => return Resp::err(400, &e.to_string()),
            };
            match node.send_text(&to, &b.text) {
                Ok(id) => Resp::json(serde_json::json!({ "msg_id": id })),
                Err(e) => Resp::err(400, &e.to_string()),
            }
        }
        ("POST", "connect") => {
            let Ok(b) = serde_json::from_slice::<ConnectBody>(body) else {
                return Resp::err(400, "expected {target}");
            };
            node.dial(&b.target);
            Resp::json(serde_json::json!({ "dialing": b.target }))
        }
        ("GET", "contacts") => Resp::json(serde_json::json!(node.contacts())),
        ("POST", "contacts") => {
            let Ok(b) = serde_json::from_slice::<ContactBody>(body) else {
                return Resp::err(400, "expected {addr, name}");
            };
            let addr = match b.addr.parse::<Address>() {
                Ok(a) => a,
                Err(e) => return Resp::err(400, &e.to_string()),
            };
            match node.set_contact(&addr, b.name.trim()) {
                Ok(()) => Resp::json(serde_json::json!({ "ok": true })),
                Err(e) => Resp::err(400, &e.to_string()),
            }
        }
        ("GET", "blobs") => Resp::json(serde_json::json!(node.blobs())),
        ("POST", "blobs/add") => {
            let Ok(b) = serde_json::from_slice::<PathBody>(body) else {
                return Resp::err(400, "expected {path}");
            };
            let n = node.clone();
            match tokio::task::spawn_blocking(move || n.blob_add(std::path::Path::new(&b.path)))
                .await
            {
                Ok(Ok(info)) => Resp::json(serde_json::json!(info)),
                Ok(Err(e)) => Resp::err(400, &format!("{e:#}")),
                Err(e) => Resp::err(500, &e.to_string()),
            }
        }
        ("POST", "blobs/get") => {
            let Ok(b) = serde_json::from_slice::<BlobGetBody>(body) else {
                return Resp::err(400, "expected {id, from}");
            };
            let r = (|| {
                let id = blob::parse_id(&b.id)?;
                node.blob_fetch_background(&id, &addrs(&b.from)?, &b.name)?;
                Ok::<_, anyhow::Error>(node.blob(&id))
            })();
            match r {
                Ok(info) => Resp::json(serde_json::json!(info)),
                Err(e) => Resp::err(400, &format!("{e:#}")),
            }
        }
        ("POST", "blobs/export") => {
            let Ok(b) = serde_json::from_slice::<BlobOutBody>(body) else {
                return Resp::err(400, "expected {id, out}");
            };
            let n = node.clone();
            let r = tokio::task::spawn_blocking(move || {
                n.blob_export(&blob::parse_id(&b.id)?, std::path::Path::new(&b.out))
            })
            .await;
            match r {
                Ok(Ok(())) => Resp::json(serde_json::json!({ "ok": true })),
                Ok(Err(e)) => Resp::err(400, &format!("{e:#}")),
                Err(e) => Resp::err(500, &e.to_string()),
            }
        }
        ("POST", "blobs/rm") => {
            let Ok(b) = serde_json::from_slice::<IdBody>(body) else {
                return Resp::err(400, "expected {id}");
            };
            match blob::parse_id(&b.id).and_then(|id| node.blob_remove(&id)) {
                Ok(found) => Resp::json(serde_json::json!({ "removed": found })),
                Err(e) => Resp::err(400, &format!("{e:#}")),
            }
        }
        ("GET", "names") => Resp::json(serde_json::json!(node.names())),
        ("POST", "names/set") => {
            let Ok(b) = serde_json::from_slice::<NameSetBody>(body) else {
                return Resp::err(400, "expected {label, blob | node, mirrors, ttl_days}");
            };
            let r = (|| {
                let target = match (&b.blob, &b.node) {
                    (Some(id), None) => {
                        let id = blob::parse_id(id)?;
                        let info = node.blob(&id).filter(|i| i.complete).with_context(|| {
                            format!(
                                "blob {} is not held here; add or fetch it first",
                                b.blob.as_deref().unwrap_or("")
                            )
                        })?;
                        Target::Blob {
                            id,
                            size: info.size,
                        }
                    }
                    (None, Some(a)) => Target::Node(a.parse()?),
                    _ => bail!("give exactly one of blob or node"),
                };
                let ttl = Duration::from_secs(b.ttl_days.saturating_mul(86_400));
                let r = node.name_set(&b.label, target, addrs(&b.mirrors)?, ttl)?;
                Ok::<_, anyhow::Error>(NameInfo::of(&r, node.address(), &Default::default()))
            })();
            match r {
                Ok(info) => Resp::json(serde_json::json!(info)),
                Err(e) => Resp::err(400, &format!("{e:#}")),
            }
        }
        ("POST", "names/resolve") => {
            let Ok(b) = serde_json::from_slice::<ResolveBody>(body) else {
                return Resp::err(400, "expected {name, from}");
            };
            let parsed = (|| {
                let (o, l) = names::split_name(&b.name)?;
                Ok::<_, anyhow::Error>((node.owner_of(o)?, l.to_string(), addrs(&b.from)?))
            })();
            let (owner, label, from) = match parsed {
                Ok(x) => x,
                Err(e) => return Resp::err(400, &format!("{e:#}")),
            };
            match node.resolve(&owner, &label, &from, RESOLVE_TIMEOUT).await {
                Ok(r) => {
                    let contacts = node
                        .contacts()
                        .into_iter()
                        .map(|c| (c.addr, c.name))
                        .collect();
                    Resp::json(serde_json::json!(NameInfo::of(
                        &r,
                        node.address(),
                        &contacts
                    )))
                }
                Err(e) => Resp::err(404, &format!("{e:#}")),
            }
        }
        ("GET", "services") => Resp::json(serde_json::json!(node
            .services()
            .into_iter()
            .map(|(name, runs)| serde_json::json!({ "name": name, "runs": runs }))
            .collect::<Vec<_>>())),
        ("GET", "jobs") => Resp::json(serde_json::json!(node.jobs())),
        ("POST", "jobs/run") => {
            let Ok(b) = serde_json::from_slice::<JobRunBody>(body) else {
                return Resp::err(400, "expected {executor, service, params, inputs}");
            };
            let r = (|| {
                let executor = node.owner_of(b.executor.trim())?;
                let params = match &b.params_hex {
                    Some(h) => jobs::from_hex(h)?,
                    None => b.params.clone().into_bytes(),
                };
                let inputs = b
                    .inputs
                    .iter()
                    .map(|s| blob::parse_id(s))
                    .collect::<Result<Vec<_>>>()?;
                node.job_submit(executor, &b.service, &params, &inputs)
            })();
            match r {
                Ok(id) => Resp::json(serde_json::json!({ "job_id": id })),
                Err(e) => Resp::err(400, &format!("{e:#}")),
            }
        }
        ("POST", "jobs/bundle") => {
            let Ok(b) = serde_json::from_slice::<IdBody>(body) else {
                return Resp::err(400, "expected {id}");
            };
            match node.job_bundle(&b.id) {
                Ok(bundle) => Resp::json(serde_json::json!(bundle)),
                Err(e) => Resp::err(404, &format!("{e:#}")),
            }
        }
        ("POST", "jobs/rm") => {
            let Ok(b) = serde_json::from_slice::<IdBody>(body) else {
                return Resp::err(400, "expected {id}");
            };
            match node.job_remove(&b.id) {
                Ok(found) => Resp::json(serde_json::json!({ "removed": found })),
                Err(e) => Resp::err(400, &format!("{e:#}")),
            }
        }
        _ => Resp::err(404, "unknown API call"),
    }
}

fn ui_html(token: &str) -> String {
    UI.replace("__TOKEN__", token)
}

const UI: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>QXP node</title>
<style>
:root{--bg:#f6f5f1;--fg:#1d1d1b;--mut:#6b6a64;--card:#fff;--line:#e3e1d9;--acc:#2a5bd7;--ok:#1f7a3a}
@media (prefers-color-scheme:dark){:root{--bg:#161614;--fg:#ecebe6;--mut:#9b9a93;--card:#1f1f1c;--line:#33322d;--acc:#7aa2ff;--ok:#5bc77a}}
*{box-sizing:border-box}body{margin:0;font:15px/1.45 system-ui,-apple-system,Segoe UI,sans-serif;background:var(--bg);color:var(--fg)}
header{padding:20px 24px;border-bottom:1px solid var(--line)}h1{margin:0;font-size:18px}
.addr{font-family:ui-monospace,Menlo,monospace;font-size:13px;color:var(--mut);word-break:break-all}
main{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:16px;padding:16px 24px;max-width:1200px}
section{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:14px 16px}
h2{margin:0 0 10px;font-size:14px;text-transform:uppercase;letter-spacing:.04em;color:var(--mut)}
input,textarea,button{font:inherit;color:inherit}input,textarea{width:100%;padding:8px;border:1px solid var(--line);border-radius:6px;background:var(--bg)}
textarea{min-height:70px;resize:vertical}button{margin-top:8px;padding:7px 14px;border:0;border-radius:6px;background:var(--acc);color:#fff;cursor:pointer}
ul{list-style:none;margin:0;padding:0}li{padding:8px 0;border-top:1px solid var(--line)}li:first-child{border-top:0}
.m{font-family:ui-monospace,Menlo,monospace;font-size:12px;color:var(--mut);word-break:break-all}.ok{color:var(--ok)}
.row{display:flex;gap:8px;align-items:center}.row input{flex:1}a{color:var(--acc)}small{color:var(--mut)}
.err{color:#c0392b;min-height:1.2em;font-size:13px}
</style></head><body>
<header><h1>QXP node <span id="name"></span></h1><div class="addr">address: <span id="me">…</span></div></header>
<main>
<section><h2>Send message</h2>
<input id="to" placeholder="recipient address"><textarea id="text" placeholder="message"></textarea>
<button onclick="send()">Send</button><div class="err" id="serr"></div>
<small>Messages are end-to-end encrypted. With no route they wait and are sent when one appears.</small></section>
<section><h2>Inbox</h2><ul id="inbox"></ul></section>
<section><h2>Browse a site</h2>
<div class="row"><input id="baddr" placeholder="address"><input id="bpath" placeholder="/" style="max-width:120px"></div>
<button onclick="browse()">Open</button><div style="margin-top:8px"><a href="#" onclick="openSelf();return false">Preview my own site</a></div></section>
<section><h2>Reachable nodes</h2><ul id="routes"></ul></section>
<section><h2>Links</h2><ul id="links"></ul>
<div class="row" style="margin-top:8px"><input id="target" placeholder="host:port"><button onclick="connect()" style="margin-top:0">Connect</button></div></section>
<section><h2>Sent</h2><ul id="sent"></ul></section>
<section><h2>Contacts</h2><ul id="contacts"></ul><small id="policy"></small></section>
</main>
<script>
const T="__TOKEN__";let ME="";
const api=(p,o={})=>fetch("/api/"+p,{...o,headers:{"X-QXP-Token":T,"Content-Type":"application/json"}}).then(r=>r.json());
function el(t,c,txt){const e=document.createElement(t);if(c)e.className=c;if(txt!=null)e.textContent=txt;return e}
function fill(id,items,f){const u=document.getElementById(id);u.replaceChildren(...items.map(f));if(!items.length)u.append(el("li","m","none yet"))}
function when(ms){return new Date(ms).toLocaleString()}
// Your own contact name is trustworthy; a self-chosen announce name is not.
function who(contact,name){return contact?contact+" ✓":(name?"“"+name+"” (unverified)":"(unnamed)")}
function nameIt(addr){const n=prompt("Your name for "+addr+" (empty removes):");if(n!==null)api("contacts",{method:"POST",body:JSON.stringify({addr,name:n})}).then(refresh)}
async function refresh(){
 const s=await api("status");const st=s.status;ME=st.address;
 document.getElementById("me").textContent=st.address;document.getElementById("name").textContent=st.name?"· "+st.name:"";
 fill("routes",st.routes,r=>{const li=el("li");li.append(el("div",null,who(r.contact,r.name)+" · "+r.hops+" hop"+(r.hops==1?"":"s")+" away"+(r.paths>1?" · "+r.paths+" paths":"")),el("div","m",r.addr));
  const a=el("a",null,"message");a.href="#";a.onclick=e=>{e.preventDefault();document.getElementById("to").value=r.addr};
  const b=el("a",null,"browse");b.href="/qxp/"+r.addr+"/";b.target="_blank";const c=el("a",null,r.contact?"rename":"add contact");c.href="#";c.onclick=e=>{e.preventDefault();nameIt(r.addr)};li.append(a," · ",b," · ",c);return li});
 fill("links",st.links,l=>{const li=el("li");li.append(el("div",null,who(l.contact,l.name)+" via "+l.remote),el("div","m",l.peer));return li});
 fill("sent",s.outbox.slice().reverse(),o=>{const li=el("li");li.append(el("div",null,o.text),el("div","m","to "+o.to+" · "+when(o.time_ms)+" · "),);
  const t=o.status==="delivered"?"delivered ✓":o.status==="expired"?"expired, not delivered":"pending, sent "+o.sends+"×";
  li.lastChild.append(el("span",o.status==="delivered"?"ok":"",t));return li});
 const cs=await api("contacts");
 fill("contacts",cs,c=>{const li=el("li");li.append(el("div",null,c.name+" ✓"),el("div","m",c.addr));
  const a=el("a",null,"rename / remove");a.href="#";a.onclick=e=>{e.preventDefault();nameIt(c.addr)};li.append(a);return li});
 document.getElementById("policy").textContent=st.contacts_only?"Contacts-only: messages from others are dropped ("+st.blocked+" so far).":"Anyone who knows your address can message you. Run with --contacts-only to restrict.";
 const ib=await api("inbox");
 fill("inbox",ib.slice().reverse(),m=>{const li=el("li");li.append(el("div",null,m.text),el("div","m","from "+who(m.contact,m.from_name)+" "+m.from+" · "+when(m.time_ms)));
  const a=el("a",null,"reply");a.href="#";a.onclick=e=>{e.preventDefault();document.getElementById("to").value=m.from};li.append(a);return li});
}
async function send(){const to=document.getElementById("to").value.trim(),text=document.getElementById("text").value;
 const r=await api("send",{method:"POST",body:JSON.stringify({to,text})});document.getElementById("serr").textContent=r.error||"";
 if(!r.error)document.getElementById("text").value="";refresh()}
async function connect(){const target=document.getElementById("target").value.trim();if(target)await api("connect",{method:"POST",body:JSON.stringify({target})});setTimeout(refresh,1500)}
function browse(){const a=document.getElementById("baddr").value.trim();let p=document.getElementById("bpath").value.trim()||"/";if(!p.startsWith("/"))p="/"+p;window.open("/qxp/"+a+p,"_blank")}
function openSelf(){window.open("/qxp/"+ME+"/","_blank")}
refresh();setInterval(refresh,3000);
</script></body></html>"##;
