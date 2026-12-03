# ADR 0032: Remote jobs over the overlay, with signed requests and receipts (not VCX)

| Field | Value |
|---|---|
| Status | **Accepted** (ROADMAP O13, overlay side only; requested by the founder 2026-12-04) |
| Date | 2026-12-04 |
| Deciders | Founder |
| Related | [ADR-0027](0027-offline-capable-overlay.md) (VCX keeps its gates); [ADR-0026](0026-vcx-as-profile.md); [ADR-0031](0031-large-files-mirrors-and-signed-names.md); [overlay threat model](../overlay-threat-model.md) T35–T40; [limitations §8](../limitations.md#8-qxp-overlay-prototype) |

## Context

ROADMAP O13 reads "VCX jobs over the overlay (connects Track O to Phases 3–4)". The VCX side of that does not exist: Phase 0 is not accepted, Phase 1 is not approved, and ADR-0027 lifted the "no code before Phase 0" gate **for the overlay only**. The roadmap also says that phases are not skipped to produce code sooner.

On 2026-12-04 the founder was asked how to build O13 and chose **job transport only**:
- build the overlay side now;
- leave the VEA, the Execution Statement, evidence bundles and the verifier to VCX Phases 3 and 4, under their gates.

The need is concrete for physical AI. Robots, drones and sensors have little compute and limited power. The heavy work often runs on a nearby machine: an edge computer at the base station, a vehicle's main computer, a server at headquarters. Typical jobs are:
- path planning on a map;
- object detection on camera frames;
- building a map from scans;
- checking a firmware image.

The robot needs to:
- send inputs (often large) and a few parameters to that machine;
- get the result back, even if the radio drops out while the job runs, or either side restarts;
- keep a record of who asked for what and what the other machine says it did, that someone else can check later without trusting the robot's word.

The record matters for fleets: an operator reviewing an incident wants to know which machine planned the route a robot followed, from which map, and with which planner version.

| Option | Why not (alone) |
|---|---|
| Implement a minimal VCX slice (VEA, Execution Statement, evidence bundle per `spec/cddl`, deterministic Wasm executor) | Skips Phases 1–3 and their reviews. Rejected by the founder for now |
| Remote shell or arbitrary command execution | Lets any requester run anything on the executor. A remote-code-execution service by design |
| Plain messages plus blobs, with no protocol for jobs | No retry, no idempotency, no record of what was asked and answered |
| An existing RPC system (gRPC, MQTT, ROS 2 services) over the overlay | Needs IP-level tunnelling. It also carries no signed record of who asked for what, and does not tolerate outages |

## Decision

### Services, installed by the executor's operator

A node runs jobs only for **services its operator installed**. Requesters cannot run anything else:
- `qxp run --service NAME=PROGRAM [ARGS...]` installs a program.
- A program that embeds the library installs a function with `Node::add_service(name, Service::func(version, f))`.

Each job runs as follows:
1. Inputs are blobs (ADR-0031). The executor fetches them from the requester and checks every block, then writes them to a scratch directory.
2. The program gets the fixed arguments, then the input file paths, the parameters (at most 64 KiB) on stdin, and `QXP_JOB_ID`, `QXP_SERVICE` and `QXP_REQUESTER` in its environment.
3. Standard output is the result, and exit status 0 means success.
4. The result is added as a blob, which the requester fetches like any other blob.

Limits:
- A program is stopped after its timeout (default 600 s) or when its output passes its limit (default 1 GiB).
- A function's result is ignored after the timeout, but its thread cannot be stopped.

### Who may submit

- **Contacts only by default.** `--jobs-open` accepts jobs from any node.
- At most 2 jobs run at once.
- At most 16 jobs may be accepted and unfinished, and at most 4 per requester. Further jobs get a "busy" answer, and the requester tries again later.
- A job's inputs may total at most 1 GiB.
- A requester must sign its own request, and the request must name this executor.

### Messages and states

There are three end-to-end encrypted messages:
- `JobSubmit` carries the signed request and the parameters.
- `JobQuery` asks for a job's state.
- `JobStatus` answers both: queued, running, done (with the receipt), rejected, failed, busy, or unknown.

Only the executor that was asked may answer. Submitting is idempotent per (requester, job id): submitting again returns the current state, and a different request under the same id is refused.

The executor keeps finished jobs for 7 days, in `jobs.json`. A job that was running when the executor stopped is forgotten. The requester then gets "unknown", submits it again, and it runs again.

The requester keeps its jobs in `jobs.json` too, and works on them in the background:
- it submits;
- it polls, with waits from 1 s growing to 30 s;
- it submits again when told "unknown" or "busy";
- it checks the receipt;
- it fetches the output.

This continues across outages and restarts until the job finishes, or for 7 days.

### Signed objects

The **job request** is signed by the requester under `qxp-job-request-v1`. It holds:
- the requester's keys;
- the executor's address;
- a random 16-byte job id;
- the service name;
- the SHA-256 of the parameters;
- the inputs (blob id and size each, at most 16);
- the time.

The **job receipt** is signed by the executor under `qxp-job-receipt-v1`. It holds:
- the executor's keys;
- the SHA-256 of the encoded request;
- the program hash;
- the outcome (ok, failed, timed out, output too large) and the exit status;
- the output blob (only when the outcome is ok);
- the start and finish times.

The program hash covers the executable's bytes, or for a function a declared version string, and the operator's fixed arguments. Every signature covers every field.

`qxp job verify RECEIPT [--params ...] [--input FILE]... [--output FILE]` checks a request and receipt **offline**, with no node running. It checks:
- both signatures;
- that the receipt answers this request (by its hash);
- that the receipt is signed by the executor the request named;
- any files given, against the hashes they should have.

It always also prints what the receipt does **not** establish, following the VCX rule that not-established claims are always reported:
- that the program ran, or ran on these inputs;
- that the program hash is true;
- that the output is correct;
- when the job ran;
- anything about the executor's hardware or software.

### Not VCX

These objects are deliberately not VCX objects:
- They are not CBOR/COSE, and use QXP's own wire encoding like the rest of the overlay (ADR-0027).
- There is no agreement, capability grant, limits negotiation, attestation, reproduction or evidence bundle.
- What a receipt shows corresponds to two of the eight VCX claims, and only partly:
  - **signed**: the executor's key signed this statement;
  - **authorized**: in the narrow sense that the requester's key asked for this job.

When VCX Phases 3 and 4 are reached, VEAs and evidence can be carried by these same messages, or by new ones. That needs its own decision.

### Evidence

- `jobs::tests`:
  - `request_and_receipt_roundtrip_and_cover_every_field`: every field signed; truncations refused; a failed job carries no output;
  - `bundles_verify_offline_and_catch_substitution`: wrong parameters, inputs or output; a receipt for another request; a receipt signed by someone other than the named executor; a tampered signature; the JSON form.
- `e2e::tests::app_roundtrip` covers the three new messages.
- `tests/jobs.rs`:
  - `robot_offloads_path_planning_and_gets_a_receipt_it_can_check_offline`: a 300 KB map;
  - `strangers_and_unknown_services_are_refused`: a non-contact is refused and its input is not fetched; unknown services; local mistakes; `jobs_open`;
  - `failures_timeouts_and_oversized_output_get_signed_receipts`;
  - `a_busy_executor_takes_every_job_in_the_end`: 7 jobs against the per-requester limit of 4, each run exactly once;
  - `a_job_survives_an_executor_restart`;
  - `a_job_survives_a_requester_restart`;
  - `program_services_get_params_on_stdin_and_inputs_as_arguments` (Unix): a shell-script service, exit status 3, and a timeout that stops the program.
- `tests/radio.rs::robot_runs_a_job_on_its_base_station_over_the_radio`: an 8 KB camera frame sent over a simulated lossy 4000 B/s radio to a detector on the base station. The radio is cut for 6 s while the job runs, and the result and a verifying receipt still arrive (about 25 s in all).
- Manual check, recorded here: two `qxp` processes on loopback, with the edge running `--service plan=plan.sh`.
  - The robot's first `qxp job run` was refused (not yet a contact).
  - After the edge added the robot as a contact, the job ran on a 200 KB map. The result was saved and verified, and `qxp job ls` showed the job on both sides.
  - `qxp job verify` offline passed all 7 checks, and failed (exit 1) against a forged output.
  - An unknown service was refused.

## Consequences

- **Robots can offload work to machines they trust, over any link, and keep a checkable record.** Planning, detection and map building run on the base station or edge computer. Results survive radio outages and restarts.
- **The executor runs requester-supplied data through the operator's programs.** Parameters and input files come from the requester. A service program must treat them as untrusted input, as a web server treats requests. The program runs with the node's user account and environment; QXP does not sandbox it.
- **A receipt is the executor's word.** A dishonest executor can sign a receipt for work it did not do, or for a wrong result. Requesters choose executors they trust (contacts). A receipt makes a false claim attributable to a key; it does not make it impossible.
- **Duplicates are possible.** A job running when its executor restarts runs again. Services with side effects (moving an actuator, sending a command) must be idempotent or check the job id themselves.
- **Metadata.** The executor learns who asked for what, when, and the inputs. Relays see traffic volume between the two.
- **Storage.** Inputs fetched by an executor and outputs it produces stay in its blob store, served like any blob, until removed with `qxp blob rm`. Output ids are not secret (ADR-0031).
- **Not tested on real radios or with real robot software.** Simulated radios, loopback and test services only.

## Evidence needed / review trigger

- Run a real planner or detector as a service on an edge computer, with a robot over a real telemetry radio. Record times under `research/experiments/`.
- Reopen if:
  - a node runs a job for a non-contact while `jobs_open` is off;
  - a job runs a program other than one the operator installed;
  - `qxp job verify` accepts a receipt not signed by the executor the request named, or one that answers a different request;
  - one requester can stop an executor from serving others for longer than an attack lasts.
- Carrying VCX agreements or evidence needs a new decision, after VCX Phases 3–4 pass their gates.
- Sandboxing services (containers, seccomp, Wasm) needs a new decision.

## Changelog

- 2026-12-04: Accepted with the implementation.
