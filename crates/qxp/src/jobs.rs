//! Remote jobs: signed requests and receipts (ROADMAP O13, ADR-0032).
//!
//! A requester (a robot, a sensor, a person) asks an executor (a base
//! station, an edge computer) to run one of the services the executor's
//! operator has installed, on input blobs and a small parameter string.
//! Two signed objects record what happened:
//!
//! - a [`JobRequest`], signed by the requester: "I ask executor E to run
//!   service S on these inputs with parameters whose hash is P";
//! - a [`JobReceipt`], signed by the executor: "for the request whose hash
//!   is R, I ran the program whose hash is G; it ended with this outcome and
//!   produced this output blob".
//!
//! Anyone holding both can check them offline with [`verify_bundle`]. What
//! that establishes is deliberately small: who asked, and what the executor
//! *claims*. It does not show that the program ran, that the program hash
//! is true, or that the output is correct. This is not a VCX agreement or
//! evidence bundle: those are VCX Phases 3 and 4, which keep their gates
//! (ADR-0027).

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::blob::{self, Hash};
use crate::identity::{Address, Identity, PublicId};
use crate::names::check_label;
use crate::wire::{R, W};

const REQUEST_CTX: &[u8] = b"qxp-job-request-v1";
const RECEIPT_CTX: &[u8] = b"qxp-job-receipt-v1";
const PROGRAM_CTX: &[u8] = b"qxp-job-program-v1";

/// Most input blobs per job.
pub const MAX_INPUTS: usize = 16;
/// Largest parameter string sent with a job.
pub const MAX_PARAMS: usize = 64 * 1024;
/// Longest encoded request and receipt.
pub const MAX_REQUEST: usize = 1024;
pub const MAX_RECEIPT: usize = 512;
/// Most bytes of a failure description carried in a status.
pub const MAX_DETAIL: usize = 255;
/// `format` of a [`Bundle`] file.
pub const BUNDLE_FORMAT: &str = "qxp-job-bundle-v1";

/// How a job ended, as the executor reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The program exited with status 0; the output is the job's result.
    Ok = 0,
    /// The program exited with another status, or the service failed.
    Failed = 1,
    /// The program ran longer than the service allows and was stopped.
    TimedOut = 2,
    /// The program wrote more output than the service allows and was stopped.
    TooLarge = 3,
}

impl Outcome {
    fn from_u8(v: u8) -> Result<Outcome> {
        Ok(match v {
            0 => Outcome::Ok,
            1 => Outcome::Failed,
            2 => Outcome::TimedOut,
            3 => Outcome::TooLarge,
            _ => bail!("unknown job outcome {v}"),
        })
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::TimedOut => "timed out",
            Outcome::TooLarge => "output too large",
        }
    }
}

/// A blob reference: id and size.
pub type BlobRef = (Hash, u64);

pub fn sha256(b: &[u8]) -> Hash {
    Sha256::digest(b).into()
}

/// The program identity a receipt names: the hash of the executable (or,
/// for a service built into a program, of its declared version) and the
/// fixed arguments the operator configured.
pub fn program_hash(code: &Hash, args: &[String]) -> Hash {
    let mut h = Sha256::new();
    h.update(PROGRAM_CTX);
    h.update(code);
    h.update((args.len() as u32).to_be_bytes());
    for a in args {
        h.update((a.len() as u32).to_be_bytes());
        h.update(a.as_bytes());
    }
    h.finalize().into()
}

/// "Requester asks executor to run service on inputs with parameters".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobRequest {
    pub requester: PublicId,
    pub executor: Address,
    pub job_id: [u8; 16],
    pub service: String,
    pub params_hash: Hash,
    pub inputs: Vec<BlobRef>,
    pub time_ms: u64,
    pub sig: [u8; 64],
}

impl JobRequest {
    fn body(&self, w: &mut W) {
        w.raw(&self.requester.ed)
            .raw(&self.requester.x)
            .raw(&self.executor.0)
            .raw(&self.job_id)
            .b8(self.service.as_bytes())
            .raw(&self.params_hash)
            .u8(self.inputs.len() as u8);
        for (id, size) in &self.inputs {
            w.raw(id).u64(*size);
        }
        w.u64(self.time_ms);
    }

    fn signed_bytes(&self) -> Vec<u8> {
        let mut w = W::default();
        w.raw(REQUEST_CTX);
        self.body(&mut w);
        w.0
    }

    pub fn sign(
        me: &Identity,
        executor: Address,
        job_id: [u8; 16],
        service: &str,
        params: &[u8],
        inputs: Vec<BlobRef>,
        time_ms: u64,
    ) -> Result<JobRequest> {
        check_label(service)?;
        ensure!(inputs.len() <= MAX_INPUTS, "at most {MAX_INPUTS} inputs");
        ensure!(params.len() <= MAX_PARAMS, "parameters over 64 KiB");
        let mut r = JobRequest {
            requester: me.public(),
            executor,
            job_id,
            service: service.to_string(),
            params_hash: sha256(params),
            inputs,
            time_ms,
            sig: [0; 64],
        };
        r.sig = me.sign(&r.signed_bytes());
        Ok(r)
    }

    /// Well formed and signed by its requester.
    pub fn verify(&self) -> bool {
        check_label(&self.service).is_ok()
            && self.inputs.len() <= MAX_INPUTS
            && self.requester.verify(&self.signed_bytes(), &self.sig)
    }

    pub fn requester_addr(&self) -> Address {
        self.requester.address()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        self.body(&mut w);
        w.raw(&self.sig);
        w.0
    }

    /// The hash a receipt commits to: over the encoded request, signature included.
    pub fn hash(&self) -> Hash {
        sha256(&self.encode())
    }

    pub fn decode(b: &[u8]) -> Result<JobRequest> {
        ensure!(b.len() <= MAX_REQUEST, "job request too long");
        let mut r = R::new(b);
        let requester = PublicId {
            ed: r.arr()?,
            x: r.arr()?,
        };
        let executor = r.addr()?;
        let job_id = r.arr()?;
        let service = std::str::from_utf8(r.b8()?)?.to_string();
        check_label(&service)?;
        let params_hash = r.arr()?;
        let n = r.u8()? as usize;
        ensure!(n <= MAX_INPUTS, "too many inputs");
        let mut inputs = Vec::with_capacity(n);
        for _ in 0..n {
            inputs.push((r.arr()?, r.u64()?));
        }
        let time_ms = r.u64()?;
        let sig = r.arr()?;
        r.end()?;
        Ok(JobRequest {
            requester,
            executor,
            job_id,
            service,
            params_hash,
            inputs,
            time_ms,
            sig,
        })
    }
}

/// "For request R I ran program G; it ended with outcome O and produced output".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobReceipt {
    pub executor: PublicId,
    pub request_hash: Hash,
    pub program: Hash,
    pub outcome: Outcome,
    /// The program's exit status, where it has one.
    pub exit_code: i32,
    /// The output blob. Present when the outcome is `Ok`.
    pub output: Option<BlobRef>,
    pub started_ms: u64,
    pub finished_ms: u64,
    pub sig: [u8; 64],
}

impl JobReceipt {
    fn body(&self, w: &mut W) {
        w.raw(&self.executor.ed)
            .raw(&self.executor.x)
            .raw(&self.request_hash)
            .raw(&self.program)
            .u8(self.outcome as u8)
            .u32(self.exit_code as u32);
        match self.output {
            Some((id, size)) => w.u8(1).raw(&id).u64(size),
            None => w.u8(0),
        };
        w.u64(self.started_ms).u64(self.finished_ms);
    }

    fn signed_bytes(&self) -> Vec<u8> {
        let mut w = W::default();
        w.raw(RECEIPT_CTX);
        self.body(&mut w);
        w.0
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sign(
        me: &Identity,
        request: &JobRequest,
        program: Hash,
        outcome: Outcome,
        exit_code: i32,
        output: Option<BlobRef>,
        started_ms: u64,
        finished_ms: u64,
    ) -> JobReceipt {
        let mut r = JobReceipt {
            executor: me.public(),
            request_hash: request.hash(),
            program,
            outcome,
            exit_code,
            output: output.filter(|_| outcome == Outcome::Ok),
            started_ms,
            finished_ms,
            sig: [0; 64],
        };
        r.sig = me.sign(&r.signed_bytes());
        r
    }

    pub fn verify(&self) -> bool {
        (self.output.is_some() == (self.outcome == Outcome::Ok))
            && self.started_ms <= self.finished_ms
            && self.executor.verify(&self.signed_bytes(), &self.sig)
    }

    pub fn executor_addr(&self) -> Address {
        self.executor.address()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        self.body(&mut w);
        w.raw(&self.sig);
        w.0
    }

    pub fn decode(b: &[u8]) -> Result<JobReceipt> {
        ensure!(b.len() <= MAX_RECEIPT, "job receipt too long");
        let mut r = R::new(b);
        let executor = PublicId {
            ed: r.arr()?,
            x: r.arr()?,
        };
        let request_hash = r.arr()?;
        let program = r.arr()?;
        let outcome = Outcome::from_u8(r.u8()?)?;
        let exit_code = r.u32()? as i32;
        let output = match r.u8()? {
            0 => None,
            1 => Some((r.arr()?, r.u64()?)),
            f => bail!("bad output flag {f}"),
        };
        let started_ms = r.u64()?;
        let finished_ms = r.u64()?;
        let sig = r.arr()?;
        r.end()?;
        Ok(JobReceipt {
            executor,
            request_hash,
            program,
            outcome,
            exit_code,
            output,
            started_ms,
            finished_ms,
            sig,
        })
    }
}

/// Files a verifier may also check against a bundle.
#[derive(Default)]
pub struct Extra<'a> {
    pub params: Option<&'a [u8]>,
    /// Input files, in the request's order.
    pub inputs: Vec<&'a [u8]>,
    pub output: Option<&'a [u8]>,
}

/// What a request and receipt establish, checked offline.
#[derive(Debug)]
pub struct Verdict {
    pub request: JobRequest,
    pub receipt: JobReceipt,
    /// Each check made, with whether it passed.
    pub checks: Vec<(String, bool)>,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        self.checks.iter().all(|(_, ok)| *ok)
    }
}

/// Claims a bundle never establishes, whatever the checks say. Printed with
/// every verdict (the VCX rule that not-established claims are always
/// reported, applied here).
pub const NOT_ESTABLISHED: &[&str] = &[
    "that the program actually ran, or ran on these inputs: the executor only says so",
    "that the program hash names the program that ran: the executor reports it",
    "that the output is correct",
    "when the job ran: the times are the executor's clock",
    "anything about the executor's hardware or software (no attestation)",
];

/// Check a request and its receipt offline: both signatures, that the
/// receipt answers this request, that it comes from the executor the
/// request named, and any files given against the hashes they carry.
pub fn verify_bundle(request: &[u8], receipt: &[u8], extra: &Extra) -> Result<Verdict> {
    let request = JobRequest::decode(request)?;
    let receipt = JobReceipt::decode(receipt)?;
    let mut checks = vec![
        (
            format!("request signed by requester {}", request.requester_addr()),
            request.verify(),
        ),
        (
            format!("receipt signed by executor {}", receipt.executor_addr()),
            receipt.verify(),
        ),
        (
            "receipt answers this request (request hash matches)".to_string(),
            receipt.request_hash == request.hash(),
        ),
        (
            format!(
                "receipt comes from the executor the request named ({})",
                request.executor
            ),
            receipt.executor_addr() == request.executor,
        ),
    ];
    if let Some(p) = extra.params {
        checks.push((
            "parameters match the request".to_string(),
            sha256(p) == request.params_hash,
        ));
    }
    if !extra.inputs.is_empty() {
        let same = extra.inputs.len() == request.inputs.len()
            && extra
                .inputs
                .iter()
                .zip(&request.inputs)
                .all(|(b, (id, size))| b.len() as u64 == *size && blob::id_of(b) == *id);
        checks.push(("input files match the request".to_string(), same));
    }
    if let Some(o) = extra.output {
        let same = receipt
            .output
            .is_some_and(|(id, size)| o.len() as u64 == size && blob::id_of(o) == id);
        checks.push(("output file matches the receipt".to_string(), same));
    }
    Ok(Verdict {
        request,
        receipt,
        checks,
    })
}

/// Lower-case hex to bytes.
pub fn from_hex(s: &str) -> Result<Vec<u8>> {
    ensure!(s.len() % 2 == 0, "odd-length hex");
    (0..s.len())
        .step_by(2)
        .map(|i| {
            s.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .context("bad hex")
        })
        .collect()
}

/// A request and its receipt, as a file anyone can check offline
/// (`qxp job verify`). Only `request` and `receipt` are read; everything a
/// verifier reports comes from them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bundle {
    pub format: String,
    pub request: String,
    pub receipt: String,
}

impl Bundle {
    pub fn new(request: &[u8], receipt: &[u8]) -> Bundle {
        Bundle {
            format: BUNDLE_FORMAT.to_string(),
            request: blob::to_hex(request),
            receipt: blob::to_hex(receipt),
        }
    }

    pub fn verify(&self, extra: &Extra) -> Result<Verdict> {
        ensure!(
            self.format == BUNDLE_FORMAT,
            "not a job bundle (format {:?})",
            self.format
        );
        verify_bundle(&from_hex(&self.request)?, &from_hex(&self.receipt)?, extra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Identity, Identity, JobRequest) {
        let robot = Identity::generate();
        let edge = Identity::generate();
        let map = b"occupancy grid".to_vec();
        let req = JobRequest::sign(
            &robot,
            edge.address(),
            [7; 16],
            "plan",
            b"goal 3 4",
            vec![(blob::id_of(&map), map.len() as u64)],
            1_000,
        )
        .unwrap();
        (robot, edge, req)
    }

    #[test]
    fn request_and_receipt_roundtrip_and_cover_every_field() {
        let (robot, edge, req) = pair();
        assert!(req.verify());
        let b = req.encode();
        assert_eq!(JobRequest::decode(&b).unwrap(), req);
        for n in 0..b.len() {
            assert!(JobRequest::decode(&b[..n]).is_err(), "prefix {n}");
        }
        let mut x = req.clone();
        x.service = "plan2".into();
        assert!(!x.verify());
        let mut x = req.clone();
        x.params_hash[0] ^= 1;
        assert!(!x.verify());
        let mut x = req.clone();
        x.inputs.clear();
        assert!(!x.verify());
        let mut x = req.clone();
        x.executor = robot.address();
        assert!(!x.verify());
        assert!(JobRequest::sign(&robot, edge.address(), [0; 16], "Bad", b"", vec![], 0).is_err());

        let out = b"path".to_vec();
        let rc = JobReceipt::sign(
            &edge,
            &req,
            program_hash(&[1; 32], &["--fast".into()]),
            Outcome::Ok,
            0,
            Some((blob::id_of(&out), out.len() as u64)),
            1_000,
            2_000,
        );
        assert!(rc.verify());
        let b = rc.encode();
        assert_eq!(JobReceipt::decode(&b).unwrap(), rc);
        for n in 0..b.len() {
            assert!(JobReceipt::decode(&b[..n]).is_err(), "prefix {n}");
        }
        let mut x = rc.clone();
        x.outcome = Outcome::Failed;
        assert!(!x.verify());
        let mut x = rc.clone();
        x.program[0] ^= 1;
        assert!(!x.verify());
        let mut x = rc.clone();
        x.output = None;
        assert!(!x.verify());
        // A failed job carries no output, even if one is passed.
        let f = JobReceipt::sign(&edge, &req, [0; 32], Outcome::Failed, 2, rc.output, 1, 2);
        assert!(f.verify() && f.output.is_none());
        // Program hashes depend on the arguments.
        assert_ne!(
            program_hash(&[1; 32], &[]),
            program_hash(&[1; 32], &["".into()])
        );
        assert_ne!(
            program_hash(&[1; 32], &["ab".into(), "c".into()]),
            program_hash(&[1; 32], &["a".into(), "bc".into()])
        );
    }

    #[test]
    fn bundles_verify_offline_and_catch_substitution() {
        let (robot, edge, req) = pair();
        let out = b"path: (0,0) (3,4)".to_vec();
        let rc = JobReceipt::sign(
            &edge,
            &req,
            [9; 32],
            Outcome::Ok,
            0,
            Some((blob::id_of(&out), out.len() as u64)),
            1_000,
            1_500,
        );
        let map = b"occupancy grid".to_vec();
        let full = Extra {
            params: Some(b"goal 3 4"),
            inputs: vec![&map],
            output: Some(&out),
        };
        let v = verify_bundle(&req.encode(), &rc.encode(), &full).unwrap();
        assert!(v.ok(), "{:?}", v.checks);
        assert_eq!(v.checks.len(), 7);

        // Wrong files.
        let wrong = Extra {
            params: Some(b"goal 9 9"),
            inputs: vec![b"other map"],
            output: Some(b"other path"),
        };
        let v = verify_bundle(&req.encode(), &rc.encode(), &wrong).unwrap();
        assert_eq!(v.checks.iter().filter(|(_, ok)| !ok).count(), 3);

        // A receipt for another request.
        let other =
            JobRequest::sign(&robot, edge.address(), [8; 16], "plan", b"", vec![], 1).unwrap();
        let v = verify_bundle(&other.encode(), &rc.encode(), &Extra::default()).unwrap();
        assert!(!v.ok());

        // A receipt signed by someone other than the executor named.
        let impostor = Identity::generate();
        let fake = JobReceipt::sign(&impostor, &req, [9; 32], Outcome::Ok, 0, rc.output, 1, 2);
        let v = verify_bundle(&req.encode(), &fake.encode(), &Extra::default()).unwrap();
        assert!(!v.ok());
        assert!(v.checks[1].1 && !v.checks[3].1);

        // A tampered signature.
        let mut bad = rc.encode();
        let n = bad.len();
        bad[n - 1] ^= 1;
        let v = verify_bundle(&req.encode(), &bad, &Extra::default()).unwrap();
        assert!(!v.ok());

        // The file form round-trips through JSON and checks the same way.
        let b = Bundle::new(&req.encode(), &rc.encode());
        let j: Bundle = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert!(j.verify(&full).unwrap().ok());
        let mut wrong_format = j.clone();
        wrong_format.format = "other".into();
        assert!(wrong_format.verify(&full).is_err());
        assert!(from_hex("abc").is_err() && from_hex("zz").is_err());
    }
}
