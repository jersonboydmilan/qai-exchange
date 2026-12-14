//! Remote jobs on a node (ROADMAP O13, ADR-0032).
//!
//! **Executor side.** The operator installs services: a program on disk
//! (`qxp run --service plan=/opt/planner/bin/plan`) or, for a program that
//! embeds the library, a Rust function ([`Service::func`]). A node runs jobs
//! only for its contacts unless `jobs_open` is set, at most two at a time,
//! with at most 16 accepted and 4 per requester. For each job it fetches the
//! input blobs from the requester, runs the service with the parameters on
//! stdin and the input files as arguments, takes standard output as the
//! result, adds it as a blob, and signs a receipt. Finished jobs are kept
//! for 7 days so the requester can collect the receipt after an outage. A
//! job that was running when the executor stopped is forgotten; the
//! requester submits it again, and it runs again.
//!
//! **Requester side.** [`Node::job_submit`] signs a request and keeps at it
//! in the background: submit, poll with backoff, submit again when the
//! executor has forgotten the job or was busy, check the receipt, then fetch
//! the output blob. This survives outages and restarts of either side, until
//! the job finishes or 7 days pass.
//!
//! Jobs are kept in `jobs.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::oneshot;

use super::{now_ms, rand16, write_atomic, Inner, Node};
use crate::blob::{self, Hash};
use crate::e2e::{
    AppMsg, JOB_BUSY, JOB_DONE, JOB_FAILED, JOB_QUEUED, JOB_REJECTED, JOB_RUNNING, JOB_UNKNOWN,
};
use crate::identity::Address;
use crate::jobs::{self, from_hex, Bundle, JobReceipt, JobRequest, Outcome};
use crate::names::check_label;

/// Jobs run at once.
pub(super) const JOB_SLOTS: usize = 2;
/// Jobs accepted and not finished, in all and per requester.
const ACTIVE_MAX: usize = 16;
const ACTIVE_PER_REQUESTER: usize = 4;
/// Job records kept, per side.
const KEPT_MAX: usize = 1000;
/// How long an executor keeps a finished job, and a requester keeps trying.
pub const JOB_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
/// Requester polling, first and longest wait.
const POLL_MIN: Duration = Duration::from_secs(1);
const POLL_MAX: Duration = Duration::from_secs(30);
/// Longest wait for the inputs of one job.
const INPUT_TIMEOUT: Duration = Duration::from_secs(600);
/// Most input bytes one job may bring (the executor fetches and keeps them).
pub const MAX_JOB_INPUT: u64 = 1 << 30;
/// Service defaults.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
pub const DEFAULT_MAX_OUTPUT: u64 = 1 << 30;

/// Requester-side states, besides the executor's.
const SENDING: u8 = 100;
const EXPIRED: u8 = 101;

fn state_str(s: u8) -> &'static str {
    match s {
        JOB_QUEUED => "queued",
        JOB_RUNNING => "running",
        JOB_DONE => "done",
        JOB_REJECTED => "rejected",
        JOB_UNKNOWN => "resubmitting",
        JOB_BUSY => "executor busy",
        JOB_FAILED => "failed",
        SENDING => "sending",
        EXPIRED => "expired",
        _ => "?",
    }
}

fn state_of(s: &str) -> u8 {
    match s {
        "queued" => JOB_QUEUED,
        "running" => JOB_RUNNING,
        "done" => JOB_DONE,
        "rejected" => JOB_REJECTED,
        "resubmitting" => JOB_UNKNOWN,
        "executor busy" => JOB_BUSY,
        "failed" => JOB_FAILED,
        "expired" => EXPIRED,
        _ => SENDING,
    }
}

fn is_final(s: u8) -> bool {
    matches!(s, JOB_DONE | JOB_REJECTED | JOB_FAILED | EXPIRED)
}

fn ttl_ms() -> u64 {
    JOB_TTL.as_millis() as u64
}

/// What a service function gets.
#[derive(Clone, Debug)]
pub struct JobCtx {
    pub requester: Address,
    pub job_id: String,
    pub service: String,
    pub params: Vec<u8>,
    /// The input files, in the request's order.
    pub inputs: Vec<PathBuf>,
    /// A scratch directory for this job, deleted afterwards.
    pub dir: PathBuf,
}

type JobFn = dyn Fn(&JobCtx) -> Result<Vec<u8>> + Send + Sync;

#[derive(Clone)]
enum Kind {
    Program { path: PathBuf, args: Vec<String> },
    Func { code: Hash, f: Arc<JobFn> },
}

/// A service a node runs for others.
#[derive(Clone)]
pub struct Service {
    kind: Kind,
    timeout: Duration,
    max_output: u64,
}

impl Service {
    /// Run `path` with `args`, then the input files. The parameters arrive
    /// on stdin; standard output is the result; exit status 0 means success.
    /// Receipts name the hash of the executable and the arguments.
    pub fn program(path: impl Into<PathBuf>, args: Vec<String>) -> Service {
        Service {
            kind: Kind::Program {
                path: path.into(),
                args,
            },
            timeout: DEFAULT_TIMEOUT,
            max_output: DEFAULT_MAX_OUTPUT,
        }
    }

    /// A function in this program. Receipts name the hash of `version`, so
    /// change it whenever the function changes.
    pub fn func(
        version: &str,
        f: impl Fn(&JobCtx) -> Result<Vec<u8>> + Send + Sync + 'static,
    ) -> Service {
        Service {
            kind: Kind::Func {
                code: jobs::sha256(version.as_bytes()),
                f: Arc::new(f),
            },
            timeout: DEFAULT_TIMEOUT,
            max_output: DEFAULT_MAX_OUTPUT,
        }
    }

    /// Stop the job after `d`. A function cannot be stopped: its result is
    /// ignored after the timeout, but its thread runs on.
    pub fn timeout(mut self, d: Duration) -> Self {
        self.timeout = d;
        self
    }

    /// Fail the job if its output is larger than `n` bytes.
    pub fn max_output(mut self, n: u64) -> Self {
        self.max_output = n;
        self
    }

    fn describe(&self) -> String {
        match &self.kind {
            Kind::Program { path, args } => {
                let mut s = path.display().to_string();
                for a in args {
                    s.push(' ');
                    s.push_str(a);
                }
                s
            }
            Kind::Func { .. } => "built in".to_string(),
        }
    }
}

/// A job this node runs for someone.
pub(super) struct Served {
    request: JobRequest,
    /// Kept until the job runs.
    params: Vec<u8>,
    state: u8,
    detail: String,
    receipt: Option<Vec<u8>>,
    updated_ms: u64,
}

/// A job this node asked another to run.
pub(super) struct Mine {
    request: JobRequest,
    params: Vec<u8>,
    state: u8,
    detail: String,
    receipt: Option<Vec<u8>>,
    output_ready: bool,
    created_ms: u64,
    updated_ms: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    #[serde(default)]
    mine: Vec<SavedJob>,
    #[serde(default)]
    served: Vec<SavedJob>,
}

#[derive(Serialize, Deserialize)]
struct SavedJob {
    request: String,
    #[serde(default)]
    params: String,
    state: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    receipt: Option<String>,
    #[serde(default)]
    output_ready: bool,
    #[serde(default)]
    created_ms: u64,
    updated_ms: u64,
}

pub(super) type ServedMap = HashMap<(Address, [u8; 16]), Served>;
pub(super) type MineMap = HashMap<[u8; 16], Mine>;

/// Load `jobs.json`. Only finished served jobs are kept across a restart.
pub(super) fn load_jobs(dir: &Path) -> (MineMap, ServedMap) {
    let saved: Saved = std::fs::read(dir.join("jobs.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let req = |h: &str| {
        from_hex(h)
            .ok()
            .and_then(|b| JobRequest::decode(&b).ok())
            .filter(JobRequest::verify)
    };
    let rc = |h: &Option<String>| h.as_deref().and_then(|h| from_hex(h).ok());
    let mut mine = MineMap::new();
    for j in &saved.mine {
        if let Some(r) = req(&j.request) {
            mine.insert(
                r.job_id,
                Mine {
                    request: r,
                    params: from_hex(&j.params).unwrap_or_default(),
                    state: state_of(&j.state),
                    detail: j.detail.clone(),
                    receipt: rc(&j.receipt),
                    output_ready: j.output_ready,
                    created_ms: j.created_ms,
                    updated_ms: j.updated_ms,
                },
            );
        }
    }
    let mut served = ServedMap::new();
    for j in &saved.served {
        let state = state_of(&j.state);
        if !is_final(state) {
            continue;
        }
        if let Some(r) = req(&j.request) {
            served.insert(
                (r.requester_addr(), r.job_id),
                Served {
                    request: r,
                    params: vec![],
                    state,
                    detail: j.detail.clone(),
                    receipt: rc(&j.receipt),
                    updated_ms: j.updated_ms,
                },
            );
        }
    }
    (mine, served)
}

/// A job, for listing.
#[derive(Clone, Debug, Serialize)]
pub struct JobInfo {
    pub job_id: String,
    /// True for jobs this node asked for; false for jobs it ran for others.
    pub mine: bool,
    /// The executor (for own jobs) or the requester.
    pub peer: Address,
    pub peer_contact: Option<String>,
    pub service: String,
    pub state: String,
    pub detail: String,
    pub outcome: Option<String>,
    pub exit_code: Option<i32>,
    pub output: Option<String>,
    pub output_size: Option<u64>,
    /// The output blob is held here (own jobs) and can be exported.
    pub output_ready: bool,
    pub inputs: Vec<String>,
    pub created_ms: u64,
    pub updated_ms: u64,
}

impl JobInfo {
    #[allow(clippy::too_many_arguments)]
    fn of(
        r: &JobRequest,
        mine: bool,
        state: u8,
        detail: &str,
        receipt: Option<&[u8]>,
        output_ready: bool,
        created_ms: u64,
        updated_ms: u64,
        contacts: &HashMap<Address, String>,
    ) -> JobInfo {
        let rc = receipt.and_then(|b| JobReceipt::decode(b).ok());
        let peer = if mine { r.executor } else { r.requester_addr() };
        JobInfo {
            job_id: blob::to_hex(&r.job_id),
            mine,
            peer,
            peer_contact: contacts.get(&peer).cloned(),
            service: r.service.clone(),
            state: state_str(state).to_string(),
            detail: detail.to_string(),
            outcome: rc.as_ref().map(|c| c.outcome.as_str().to_string()),
            exit_code: rc.as_ref().map(|c| c.exit_code),
            output: rc
                .as_ref()
                .and_then(|c| c.output)
                .map(|(id, _)| blob::to_hex(&id)),
            output_size: rc.as_ref().and_then(|c| c.output).map(|(_, s)| s),
            output_ready,
            inputs: r.inputs.iter().map(|(id, _)| blob::to_hex(id)).collect(),
            created_ms,
            updated_ms,
        }
    }
}

fn parse_job_id(s: &str) -> Result<[u8; 16]> {
    from_hex(s.trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .with_context(|| format!("not a job id: {s:?}"))
}

fn hash_file(path: &Path) -> Result<Hash> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().into())
}

/// Run a program as a job. Returns how it ended and its exit status.
async fn run_program(
    path: &Path,
    args: &[String],
    ctx: &JobCtx,
    out: &Path,
    timeout: Duration,
    max: u64,
) -> Result<(Outcome, i32)> {
    let mut child = tokio::process::Command::new(path)
        .args(args)
        .args(&ctx.inputs)
        .current_dir(&ctx.dir)
        .env("QXP_JOB_ID", &ctx.job_id)
        .env("QXP_SERVICE", &ctx.service)
        .env("QXP_REQUESTER", ctx.requester.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {}", path.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let params = ctx.params.clone();
        // Written apart, so a program that never reads stdin cannot block it.
        tokio::spawn(async move {
            let _ = stdin.write_all(&params).await;
        });
    }
    let mut stdout = child.stdout.take().context("no stdout")?;
    let mut file = std::fs::File::create(out)?;
    let run = async {
        use std::io::Write;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = stdout.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > max {
                return Ok(None);
            }
            file.write_all(&buf[..n])?;
        }
        Ok::<_, anyhow::Error>(Some(child.wait().await?))
    };
    let res = tokio::time::timeout(timeout, run).await;
    Ok(match res {
        Err(_) => {
            let _ = child.kill().await;
            (Outcome::TimedOut, -1)
        }
        Ok(Err(e)) => {
            let _ = child.kill().await;
            return Err(e);
        }
        Ok(Ok(None)) => {
            let _ = child.kill().await;
            (Outcome::TooLarge, -1)
        }
        Ok(Ok(Some(status))) => {
            let code = status.code().unwrap_or(-1);
            let o = if status.success() {
                Outcome::Ok
            } else {
                Outcome::Failed
            };
            (o, code)
        }
    })
}

/// Run a service. Returns the program hash for the receipt, how it ended
/// and its exit status. The output, if any, is in `out`.
async fn run_service(svc: &Service, ctx: &JobCtx, out: &Path) -> (Hash, Outcome, i32) {
    match &svc.kind {
        Kind::Program { path, args } => {
            let p = path.clone();
            let code = tokio::task::spawn_blocking(move || hash_file(&p))
                .await
                .ok()
                .and_then(Result::ok);
            let Some(code) = code else {
                return (jobs::program_hash(&[0; 32], args), Outcome::Failed, -1);
            };
            let program = jobs::program_hash(&code, args);
            match run_program(path, args, ctx, out, svc.timeout, svc.max_output).await {
                Ok((o, c)) => (program, o, c),
                Err(_) => (program, Outcome::Failed, -1),
            }
        }
        Kind::Func { code, f } => {
            let program = jobs::program_hash(code, &[]);
            let (f, c) = (f.clone(), ctx.clone());
            let res =
                tokio::time::timeout(svc.timeout, tokio::task::spawn_blocking(move || f(&c))).await;
            match res {
                Err(_) => (program, Outcome::TimedOut, -1),
                Ok(Err(_)) => (program, Outcome::Failed, -1),
                Ok(Ok(Err(_))) => (program, Outcome::Failed, 1),
                Ok(Ok(Ok(bytes))) if bytes.len() as u64 > svc.max_output => {
                    (program, Outcome::TooLarge, -1)
                }
                Ok(Ok(Ok(bytes))) => match std::fs::write(out, bytes) {
                    Ok(()) => (program, Outcome::Ok, 0),
                    Err(_) => (program, Outcome::Failed, -1),
                },
            }
        }
    }
}

impl Inner {
    /// Write `jobs.json`. The snapshot is taken under the write lock, so a
    /// later snapshot is never overwritten by an earlier one.
    pub(super) fn save_jobs(&self) {
        let _io = self.jobs_io.lock().unwrap();
        if self.stopped.load(Ordering::Relaxed) {
            return;
        }
        let saved = {
            let st = self.st.lock().unwrap();
            Saved {
                mine: st
                    .mine
                    .values()
                    .map(|m| SavedJob {
                        request: blob::to_hex(&m.request.encode()),
                        params: blob::to_hex(&m.params),
                        state: state_str(m.state).to_string(),
                        detail: m.detail.clone(),
                        receipt: m.receipt.as_deref().map(blob::to_hex),
                        output_ready: m.output_ready,
                        created_ms: m.created_ms,
                        updated_ms: m.updated_ms,
                    })
                    .collect(),
                served: st
                    .served
                    .values()
                    .filter(|s| is_final(s.state))
                    .map(|s| SavedJob {
                        request: blob::to_hex(&s.request.encode()),
                        params: String::new(),
                        state: state_str(s.state).to_string(),
                        detail: s.detail.clone(),
                        receipt: s.receipt.as_deref().map(blob::to_hex),
                        output_ready: false,
                        created_ms: s.request.time_ms,
                        updated_ms: s.updated_ms,
                    })
                    .collect(),
            }
        };
        let res = serde_json::to_vec_pretty(&saved)
            .map_err(anyhow::Error::from)
            .and_then(|b| write_atomic(&self.cfg.data_dir, "jobs.json", &b));
        if let Err(e) = res {
            self.log(&format!("could not save jobs: {e:#}"));
        }
    }

    /// Answer `JobSubmit` and `JobQuery`.
    pub(super) fn serve_job(self: &Arc<Self>, from: Address, msg: AppMsg) {
        let (req_id, job_id, state, detail, receipt) = match msg {
            AppMsg::JobSubmit {
                req_id,
                request,
                params,
            } => {
                let (job_id, state, detail, receipt, start) =
                    self.accept_job(from, &request, params);
                if start {
                    tokio::spawn(self.clone().run_job((from, job_id)));
                } else if state == JOB_REJECTED {
                    self.log(&format!("refused a job from {from}: {detail}"));
                }
                (req_id, job_id, state, detail, receipt)
            }
            AppMsg::JobQuery { req_id, job_id } => {
                let st = self.st.lock().unwrap();
                match st.served.get(&(from, job_id)) {
                    Some(s) => (req_id, job_id, s.state, s.detail.clone(), s.receipt.clone()),
                    None => (req_id, job_id, JOB_UNKNOWN, String::new(), None),
                }
            }
            _ => return,
        };
        let msg = AppMsg::JobStatus {
            req_id,
            job_id,
            state,
            detail,
            receipt,
        };
        if let Err(e) = self.reply(&from, req_id, &msg, 1) {
            self.log(&format!("could not answer {from}: {e}"));
        }
    }

    /// Check a submitted job and queue it. Returns the status to send, and
    /// whether to start it.
    fn accept_job(
        &self,
        from: Address,
        raw: &[u8],
        params: Vec<u8>,
    ) -> ([u8; 16], u8, String, Option<Vec<u8>>, bool) {
        let req = match JobRequest::decode(raw) {
            Ok(r) => r,
            Err(e) => {
                return (
                    [0; 16],
                    JOB_REJECTED,
                    format!("bad request: {e}"),
                    None,
                    false,
                )
            }
        };
        let id = req.job_id;
        let rej = |d: &str| (id, JOB_REJECTED, d.to_string(), None, false);
        if !req.verify() || req.requester_addr() != from {
            return rej("the request is not signed by its sender");
        }
        if req.executor != self.addr {
            return rej("the request names another executor");
        }
        if jobs::sha256(&params) != req.params_hash {
            return rej("the parameters do not match the request");
        }
        let input: u64 = req
            .inputs
            .iter()
            .map(|(_, s)| *s)
            .fold(0, u64::saturating_add);
        if input > MAX_JOB_INPUT {
            return rej("the inputs are larger than 1 GiB");
        }
        let mut st = self.st.lock().unwrap();
        if let Some(s) = st.served.get(&(from, id)) {
            if s.request.hash() == req.hash() {
                // Submitted again: the requester did not get our answer.
                return (id, s.state, s.detail.clone(), s.receipt.clone(), false);
            }
            return rej("this job id was already used for another request");
        }
        if !self.cfg.jobs_open && !st.contacts.contains_key(&from) {
            return rej("not allowed: this node runs jobs for its contacts only");
        }
        if !st.services.contains_key(&req.service) {
            return rej(&format!("no service {:?} here", req.service));
        }
        let active: Vec<Address> = st
            .served
            .iter()
            .filter(|(_, s)| !is_final(s.state))
            .map(|((a, _), _)| *a)
            .collect();
        if active.len() >= ACTIVE_MAX
            || active.iter().filter(|a| **a == from).count() >= ACTIVE_PER_REQUESTER
        {
            return (id, JOB_BUSY, "busy".to_string(), None, false);
        }
        if st.served.len() >= KEPT_MAX {
            let oldest = st
                .served
                .iter()
                .filter(|(_, s)| is_final(s.state))
                .min_by_key(|(_, s)| s.updated_ms)
                .map(|(k, _)| *k);
            match oldest {
                Some(k) => {
                    st.served.remove(&k);
                }
                None => return (id, JOB_BUSY, "busy".to_string(), None, false),
            }
        }
        st.served.insert(
            (from, id),
            Served {
                request: req,
                params,
                state: JOB_QUEUED,
                detail: String::new(),
                receipt: None,
                updated_ms: now_ms(),
            },
        );
        (id, JOB_QUEUED, String::new(), None, true)
    }

    fn set_served(&self, key: &(Address, [u8; 16]), state: u8, detail: String) {
        if let Some(s) = self.st.lock().unwrap().served.get_mut(key) {
            s.state = state;
            s.detail = detail;
            s.updated_ms = now_ms();
        }
    }

    async fn run_job(self: Arc<Self>, key: (Address, [u8; 16])) {
        let Ok(_slot) = self.job_slots.clone().acquire_owned().await else {
            return;
        };
        let job = {
            let mut st = self.st.lock().unwrap();
            let svc = st
                .served
                .get(&key)
                .and_then(|s| st.services.get(&s.request.service).cloned());
            st.served
                .get_mut(&key)
                .map(|s| (s.request.clone(), std::mem::take(&mut s.params), svc))
        };
        let Some((req, params, svc)) = job else {
            return;
        };
        let res = self.clone().execute(&key, &req, params, svc).await;
        if self.stopped.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut st = self.st.lock().unwrap();
            if let Some(s) = st.served.get_mut(&key) {
                match res {
                    Ok(rc) => {
                        s.state = JOB_DONE;
                        s.receipt = Some(rc);
                    }
                    Err(e) => {
                        s.state = JOB_FAILED;
                        s.detail = format!("{e:#}");
                    }
                }
                s.updated_ms = now_ms();
            }
            // Drop finished jobs past their time.
            let cutoff = now_ms().saturating_sub(ttl_ms());
            st.served
                .retain(|_, s| !is_final(s.state) || s.updated_ms >= cutoff);
        }
        self.save_jobs();
    }

    /// Fetch the inputs, run the service and sign the receipt.
    async fn execute(
        self: Arc<Self>,
        key: &(Address, [u8; 16]),
        req: &JobRequest,
        params: Vec<u8>,
        svc: Option<Service>,
    ) -> Result<Vec<u8>> {
        let svc = svc.context("the service was removed")?;
        let from = req.requester_addr();
        let deadline = tokio::time::Instant::now() + INPUT_TIMEOUT;
        for (id, size) in &req.inputs {
            loop {
                if let Some(m) = self.blobs.meta(id).filter(|m| m.complete) {
                    ensure!(m.size == *size, "input {} has the wrong size", short(id));
                    break;
                }
                ensure!(
                    tokio::time::Instant::now() < deadline,
                    "input {} could not be fetched in time",
                    short(id)
                );
                if self.fetch_running(id) {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                let left = deadline - tokio::time::Instant::now();
                match tokio::time::timeout(
                    left,
                    self.clone().fetch_blob(*id, vec![from], String::new()),
                )
                .await
                {
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) if !self.fetch_running(id) => {
                        bail!("input {} unavailable: {e:#}", short(id))
                    }
                    _ => {}
                }
            }
        }
        self.set_served(key, JOB_RUNNING, String::new());
        let dir =
            self.cfg
                .data_dir
                .join("jobs")
                .join(format!("{}-{}", blob::to_hex(&req.job_id), from));
        std::fs::create_dir_all(&dir)?;
        let mut inputs = Vec::new();
        for (n, (id, _)) in req.inputs.iter().enumerate() {
            let p = dir.join(format!("in-{}", n + 1));
            self.blobs.export(id, &p)?;
            inputs.push(p);
        }
        let ctx = JobCtx {
            requester: from,
            job_id: blob::to_hex(&req.job_id),
            service: req.service.clone(),
            params,
            inputs,
            dir: dir.clone(),
        };
        let out = dir.join("out");
        let started = now_ms();
        let (program, outcome, code) = run_service(&svc, &ctx, &out).await;
        let finished = now_ms().max(started);
        let output = if outcome == Outcome::Ok {
            let m = self.blobs.add_file(&out, finished)?;
            Some((blob::parse_id(&m.id)?, m.size))
        } else {
            None
        };
        let _ = std::fs::remove_dir_all(&dir);
        self.log(&format!(
            "ran job {} ({}) for {from}: {}",
            short16(&req.job_id),
            req.service,
            outcome.as_str()
        ));
        let rc = JobReceipt::sign(
            &self.id, req, program, outcome, code, output, started, finished,
        );
        Ok(rc.encode())
    }

    /// Send a job message to `to` and wait for its `JobStatus`.
    async fn ask_job(&self, to: Address, msg: impl FnOnce([u8; 16]) -> AppMsg) -> Option<AppMsg> {
        let req_id = rand16();
        let (tx, rx) = oneshot::channel();
        self.st.lock().unwrap().waiters.insert(req_id, (to, tx));
        if self.send_tracked(&to, req_id, msg(req_id)).is_err() {
            self.st.lock().unwrap().waiters.remove(&req_id);
            return None;
        }
        let got = tokio::time::timeout(self.cfg.ack_timeout * 2, rx)
            .await
            .ok()
            .and_then(Result::ok);
        let mut st = self.st.lock().unwrap();
        st.waiters.remove(&req_id);
        Inner::forget(&mut st, &req_id);
        got
    }

    fn set_mine(&self, id: &[u8; 16], f: impl FnOnce(&mut Mine)) {
        if let Some(m) = self.st.lock().unwrap().mine.get_mut(id) {
            f(m);
            m.updated_ms = now_ms();
        }
    }
}

fn short(id: &Hash) -> String {
    blob::to_hex(&id[..6])
}

fn short16(id: &[u8; 16]) -> String {
    blob::to_hex(&id[..6])
}

/// Drive one of this node's jobs to the end: submit, poll, collect.
async fn keep_job(inner: Arc<Inner>, job_id: [u8; 16]) {
    let mut wait = POLL_MIN;
    loop {
        if inner.stopped.load(Ordering::Relaxed) {
            return;
        }
        let job = {
            let st = inner.st.lock().unwrap();
            st.mine.get(&job_id).map(|m| {
                (
                    m.request.clone(),
                    m.params.clone(),
                    m.state,
                    m.receipt.clone(),
                    m.output_ready,
                    m.created_ms,
                )
            })
        };
        let Some((req, params, state, receipt, output_ready, created)) = job else {
            return; // removed
        };
        let expired = now_ms() > created.saturating_add(ttl_ms());
        if is_final(state) {
            if state == JOB_DONE && !output_ready && !expired {
                collect_output(&inner, &job_id, &req, receipt.as_deref()).await;
            }
            return;
        }
        if expired {
            inner.set_mine(&job_id, |m| m.state = EXPIRED);
            inner.save_jobs();
            return;
        }
        let to = req.executor;
        let submit = matches!(state, SENDING | JOB_UNKNOWN | JOB_BUSY);
        let got = if submit {
            let request = req.encode();
            inner
                .ask_job(to, |req_id| AppMsg::JobSubmit {
                    req_id,
                    request,
                    params,
                })
                .await
        } else {
            inner
                .ask_job(to, |req_id| AppMsg::JobQuery { req_id, job_id })
                .await
        };
        let mut changed = false;
        match got {
            Some(AppMsg::JobStatus {
                job_id: jid,
                state: s,
                detail,
                receipt,
                ..
            }) if jid == job_id => match s {
                JOB_QUEUED | JOB_RUNNING => {
                    changed = s != state;
                    inner.set_mine(&job_id, |m| m.state = s);
                    wait = if changed {
                        POLL_MIN
                    } else {
                        (wait * 3 / 2).min(POLL_MAX)
                    };
                }
                JOB_UNKNOWN => {
                    inner.set_mine(&job_id, |m| m.state = JOB_UNKNOWN);
                    wait = POLL_MIN;
                }
                JOB_BUSY => {
                    inner.set_mine(&job_id, |m| m.state = JOB_BUSY);
                    wait = (wait * 2).clamp(Duration::from_secs(5), Duration::from_secs(60));
                }
                JOB_REJECTED | JOB_FAILED => {
                    inner.set_mine(&job_id, |m| {
                        m.state = s;
                        m.detail = detail;
                    });
                    inner.save_jobs();
                    return;
                }
                JOB_DONE => {
                    let good = receipt
                        .as_deref()
                        .and_then(|b| JobReceipt::decode(b).ok())
                        .is_some_and(|rc| {
                            rc.verify() && rc.request_hash == req.hash() && rc.executor_addr() == to
                        });
                    inner.set_mine(&job_id, |m| {
                        if good {
                            m.state = JOB_DONE;
                            m.receipt = receipt;
                        } else {
                            m.state = JOB_FAILED;
                            m.detail = "the executor sent a receipt that does not verify".into();
                        }
                    });
                    inner.save_jobs();
                    continue; // collects the output
                }
                _ => {}
            },
            _ => wait = (wait * 2).min(POLL_MAX),
        }
        if changed {
            inner.save_jobs();
        }
        tokio::time::sleep(wait).await;
    }
}

/// Fetch a finished job's output blob from its executor, retrying with
/// backoff until it arrives, the job is removed, or the node stops.
async fn collect_output(
    inner: &Arc<Inner>,
    job_id: &[u8; 16],
    req: &JobRequest,
    rc: Option<&[u8]>,
) {
    let Some((id, _)) = rc
        .and_then(|b| JobReceipt::decode(b).ok())
        .and_then(|c| c.output)
    else {
        // Nothing to fetch: the job failed on the executor's side.
        inner.set_mine(job_id, |m| m.output_ready = true);
        inner.save_jobs();
        return;
    };
    let name = format!("{}-{}.out", req.service.replace('/', "-"), short16(job_id));
    let mut wait = Duration::from_secs(2);
    loop {
        if inner.stopped.load(Ordering::Relaxed)
            || !inner.st.lock().unwrap().mine.contains_key(job_id)
        {
            return;
        }
        match inner
            .clone()
            .fetch_blob(id, vec![req.executor], name.clone())
            .await
        {
            Ok(_) => {
                inner.set_mine(job_id, |m| m.output_ready = true);
                inner.save_jobs();
                return;
            }
            Err(e) => {
                if !inner.fetch_running(&id) {
                    inner.log(&format!("job output not fetched yet: {e:#}"));
                }
            }
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(600));
    }
}

impl Node {
    /// Offer `svc` to other nodes as `name` (a label such as `plan` or
    /// `vision/detect`). Replaces a service of the same name.
    pub fn add_service(&self, name: &str, svc: Service) -> Result<()> {
        check_label(name)?;
        self.inner
            .st
            .lock()
            .unwrap()
            .services
            .insert(name.to_string(), svc);
        Ok(())
    }

    pub fn remove_service(&self, name: &str) -> bool {
        self.inner
            .st
            .lock()
            .unwrap()
            .services
            .remove(name)
            .is_some()
    }

    /// Services offered here, with what each runs.
    pub fn services(&self) -> Vec<(String, String)> {
        let st = self.inner.st.lock().unwrap();
        let mut v: Vec<(String, String)> = st
            .services
            .iter()
            .map(|(n, s)| (n.clone(), s.describe()))
            .collect();
        v.sort();
        v
    }

    /// Ask `executor` to run `service` on `inputs` (blobs held here, which
    /// the executor fetches) with `params`. Returns the job id; the job
    /// continues in the background (see [`Node::job`], [`Node::job_wait`]).
    pub fn job_submit(
        &self,
        executor: Address,
        service: &str,
        params: &[u8],
        inputs: &[Hash],
    ) -> Result<String> {
        ensure!(
            executor != self.inner.addr,
            "a node does not send jobs to itself"
        );
        let mut refs = Vec::new();
        for id in inputs {
            let m = self
                .inner
                .blobs
                .meta(id)
                .filter(|m| m.complete)
                .with_context(|| {
                    format!("input {} is not held completely here", blob::to_hex(id))
                })?;
            refs.push((*id, m.size));
        }
        ensure!(
            refs.iter().map(|(_, s)| *s).sum::<u64>() <= MAX_JOB_INPUT,
            "a job's inputs may total at most 1 GiB"
        );
        let job_id = rand16();
        let now = now_ms();
        let request =
            JobRequest::sign(&self.inner.id, executor, job_id, service, params, refs, now)?;
        {
            let mut st = self.inner.st.lock().unwrap();
            if st.mine.len() >= KEPT_MAX {
                let oldest = st
                    .mine
                    .iter()
                    .filter(|(_, m)| is_final(m.state))
                    .min_by_key(|(_, m)| m.updated_ms)
                    .map(|(k, _)| *k);
                match oldest {
                    Some(k) => {
                        st.mine.remove(&k);
                    }
                    None => bail!("too many jobs in progress"),
                }
            }
            st.mine.insert(
                job_id,
                Mine {
                    request,
                    params: params.to_vec(),
                    state: SENDING,
                    detail: String::new(),
                    receipt: None,
                    output_ready: false,
                    created_ms: now,
                    updated_ms: now,
                },
            );
        }
        self.inner.save_jobs();
        self.spawn(keep_job(self.inner.clone(), job_id));
        Ok(blob::to_hex(&job_id))
    }

    /// Jobs this node asked for (newest first), then jobs it ran for others.
    pub fn jobs(&self) -> Vec<JobInfo> {
        let st = self.inner.st.lock().unwrap();
        let mut mine: Vec<JobInfo> = st
            .mine
            .values()
            .map(|m| {
                JobInfo::of(
                    &m.request,
                    true,
                    m.state,
                    &m.detail,
                    m.receipt.as_deref(),
                    m.output_ready,
                    m.created_ms,
                    m.updated_ms,
                    &st.contacts,
                )
            })
            .collect();
        let mut served: Vec<JobInfo> = st
            .served
            .values()
            .map(|s| {
                JobInfo::of(
                    &s.request,
                    false,
                    s.state,
                    &s.detail,
                    s.receipt.as_deref(),
                    false,
                    s.request.time_ms,
                    s.updated_ms,
                    &st.contacts,
                )
            })
            .collect();
        mine.sort_by_key(|j| std::cmp::Reverse(j.created_ms));
        served.sort_by_key(|j| std::cmp::Reverse(j.updated_ms));
        mine.extend(served);
        mine
    }

    /// One of this node's own jobs.
    pub fn job(&self, id: &str) -> Option<JobInfo> {
        let id = parse_job_id(id).ok()?;
        let st = self.inner.st.lock().unwrap();
        st.mine.get(&id).map(|m| {
            JobInfo::of(
                &m.request,
                true,
                m.state,
                &m.detail,
                m.receipt.as_deref(),
                m.output_ready,
                m.created_ms,
                m.updated_ms,
                &st.contacts,
            )
        })
    }

    /// Wait until one of this node's jobs has finished and, if it produced
    /// output, the output is held here.
    pub async fn job_wait(&self, id: &str, timeout: Duration) -> Result<JobInfo> {
        let end = tokio::time::Instant::now() + timeout;
        loop {
            let j = self.job(id).with_context(|| format!("no job {id} here"))?;
            let st = state_of(&j.state);
            if is_final(st) && (st != JOB_DONE || j.output_ready) {
                return Ok(j);
            }
            ensure!(
                tokio::time::Instant::now() < end,
                "job {id} is still {} after {}s",
                j.state,
                timeout.as_secs()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The request and receipt of a finished job, for checking offline.
    pub fn job_bundle(&self, id: &str) -> Result<Bundle> {
        let id = parse_job_id(id)?;
        let st = self.inner.st.lock().unwrap();
        let (req, rc) = match st.mine.get(&id) {
            Some(m) => (&m.request, m.receipt.as_ref()),
            None => st
                .served
                .iter()
                .find(|((_, j), _)| *j == id)
                .map(|(_, s)| (&s.request, s.receipt.as_ref()))
                .context("no such job here")?,
        };
        let rc = rc.context("the job has no receipt yet")?;
        Ok(Bundle::new(&req.encode(), rc))
    }

    /// Forget one of this node's jobs (and stop working on it).
    pub fn job_remove(&self, id: &str) -> Result<bool> {
        let id = parse_job_id(id)?;
        let gone = self.inner.st.lock().unwrap().mine.remove(&id).is_some();
        if gone {
            self.inner.save_jobs();
        }
        Ok(gone)
    }

    /// Restart unfinished jobs (at node start).
    pub(super) fn resume_jobs(&self) {
        let ids: Vec<[u8; 16]> = self
            .inner
            .st
            .lock()
            .unwrap()
            .mine
            .iter()
            .filter(|(_, m)| !is_final(m.state) || (m.state == JOB_DONE && !m.output_ready))
            .map(|(k, _)| *k)
            .collect();
        for id in ids {
            self.spawn(keep_job(self.inner.clone(), id));
        }
    }
}
