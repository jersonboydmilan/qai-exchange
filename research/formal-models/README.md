# Formal Models

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 1 |
| Date | 2026-11-29 |
| Model-check status | `lifecycle.tla` and `vcx.tla` **checked 2026-11-29/30** with TLC 2.19 (rev 5a47802), OpenJDK 27.0.1.1. Results below. All runs finished |

## `lifecycle.tla`: execution lifecycle (TLA+)

Models the executor side of the VCX lifecycle ([architecture §7.4](../../docs/architecture.md#74-lifecycle)) for one executor and a set of agreements, with crashes, restarts and an abstract clock.

### What it checks

| Name | Kind | Meaning | Source |
|---|---|---|---|
| `INV1` | Invariant | An adapter starts only for a VEA that is requester-signed, countersigned, grant-covered, policy-permitted and inside its validity window at start time, and starts at most once | Threat model INV-1, binding rule B5 |
| `INV2` | Invariant | An agreement has one Execution Statement if it was started and is terminal, and none otherwise | Threat model INV-2 (safety part) |
| `TerminalAbsorbing` | Action property | Terminal states never change | Architecture §7.4 |
| `EvidenceLiveness` | Liveness | Every started agreement eventually has its statement, assuming weak fairness and at most `MaxCrashes` crashes | Threat model INV-2 (liveness part) |
| `NeverStarted`, `NeverCompleted`, `NeverInterrupted` | Reachability | **Expected to fail.** A violation proves the behaviour can happen, so the checks above are not vacuous | |

### Abstractions (what the model leaves out)

1. **One executor.** Reproductions are separate agreements, so "per executor" needs no second executor here.
2. **Validity checks are booleans** fixed when the offer arrives (signature, grant coverage, policy). Grant expiry between acceptance and start, and policy changes, are not modelled; `Start` re-checks the same booleans.
3. **Messages are not modelled.** Replay of an OFFER is equivalent to the executor seeing an agreement-id it already stores. In this model, per-agreement persisted state already stops a second start, so the `consumed` set is redundant **under the assumption that the consumed-id insert and the Running transition commit atomically** ([ADR-0011](../../docs/adr/0011-sqlite-store.md)). A finer model with message-level replay and non-atomic persistence is a Phase 2 item.
4. **Requester side, abandonment and `supersedes` are not modelled.**
5. **Time is a small counter**, not real clock skew.

### Bounds

`lifecycle.cfg`: 2 agreements, `MaxTime = 2`, `MaxCrashes = 1`. All 48 well-formed offers per agreement are explored as initial states. These are small bounds. A pass would show the properties hold for these bounds only, not in general.

### How to run

Needs a Java runtime and `tla2tools.jar` from the TLA+ project's GitHub releases.

```bash
java -cp tla2tools.jar tlc2.TLC -config lifecycle.cfg lifecycle.tla
```

```bash
java -cp tla2tools.jar tlc2.TLC -config lifecycle_reach.cfg lifecycle.tla
```

The second command is expected to report a violation of `NeverStarted`. Edit the `INVARIANT` line to check the other two reachability properties.

`check.sh` runs everything below in one go:

```bash
TLA2TOOLS=/path/to/tla2tools.jar research/formal-models/check.sh
```

### Results (2026-11-29, TLC 2.19 rev 5a47802, OpenJDK 27.0.1.1, Apple Silicon)

| Check | Expected | Result |
|---|---|---|
| `lifecycle.cfg`: `TypeOK`, `INV1`, `INV2`, `TerminalAbsorbing`, `EvidenceLiveness` | No error | **No error found.** 481,503 states generated, 224,008 distinct, search depth 13, about 10 s |
| `NeverStarted` | Violated | Violated |
| `NeverCompleted` | Violated | Violated |
| `NeverInterrupted` | Violated | Violated |

### Mutation tests

Each mutant removes one guard. A useful model should then report a violation.

| Mutant | Change | Result | Meaning |
|---|---|---|---|
| M1 | `Start` drops the validity-window check | `INV1` violated | Caught |
| M2 | `Recover` may fire while the adapter is still running | `INV2` violated | Caught |
| M3 | `Start` drops the policy re-check | **No error** | **Not caught.** Policy is fixed when the offer arrives in this model, so the re-check at start cannot matter here |
| M4 | A crash resets `Running` to `Reserved` (state lost) | `INV2` violated | Caught |
| M5 | `Start` drops the consumed-ID check (B5) | **No error** | **Not caught.** Persisted per-agreement state already blocks a second start, as predicted in abstraction 3 |

M3 and M5 show that this model cannot test policy re-checking or replay protection. [`vcx.tla`](vcx.tla) adds time-varying grants, message replay, garbage collection of finished agreements, adversarial nodes and partitions to test them.

## `vcx.tla`: system model with an adversary (TLA+)

Two executors (`e1`, `e2`), one requester/coordinator and two agreements: `a1` for `e1`, and `a2` for `e2`, which supersedes `a1` and may be offered only after `a1` is abandoned. Configurations make `e2` malicious (`vcx.cfg`) or keep everyone honest (`vcx_honest.cfg`).

### Adversary and failures

| Capability | Action |
|---|---|
| Unauthenticated (forged) offers | `InjectForged` |
| Replay of every offer ever sent | Messages are never removed from `msgs` |
| Grant revocation or expiry between acceptance and start | `Revoke` |
| Artifact substitution at the content store | `Substitute` |
| Partitions between executor and requester, never required to heal | `Partition`, `Heal` (no fairness) |
| Executor and coordinator crashes | `Crash`, `CoordCrash` (shared bound) |
| Garbage collection of finished executor records | `GC` (consumed ids kept, ADR-0024) |
| Malicious executor signs any "completed" statement | `Forge` |
| Coordinator compromise | The coordinator holds no executor key, so it can only withhold, delay or reorder; it cannot add statements by others |

Cryptography is symbolic: only `e` can produce a statement "by `e`", and only the requester can produce an authenticated offer.

### Properties

| Name | Kind | Meaning |
|---|---|---|
| `NoUnauthorizedExec` | Safety | An honest executor starts only agreements addressed to it, created from an authenticated offer, with a valid grant at start time, inside the validity window |
| `NoDuplicateExec` | Safety | No honest executor starts an agreement twice, despite replay, crashes and GC |
| `NoSubstitutedExec` | Safety | No honest executor starts a substituted artifact |
| `HonestStatementOnce` | Safety | At most one statement per agreement per honest executor |
| `HonestEvidenceSound` | Safety | A statement the verifier accepts as a completed execution of an honest executor's agreement reflects a real start by that executor. Forged statements by others never qualify |
| `AtMostOneSelected` | Safety | The requester selects at most one result across an agreement and its successor |
| `SelectedIsBacked` | Safety | A selected result is backed by a delivered, accepted statement |
| `HonestEvidenceLiveness` | Liveness | Every honest start eventually yields its statement, even if the partition never heals |
| `RequesterDecides` | Liveness | The requester never waits forever on an offer |
| `ClaimIsProof` | **Expected to fail** with a malicious executor | "Accepted completed statement ⇒ execution happened." Shows that a signed statement is not proof of execution |
| `Never…` (9 properties) | **Expected to fail** | Reachability: each scenario (replay rejected, substitution detected, revoked grant refused, expiry, forged statement rejected, late evidence, coordinator down while running, abandonment, successor chosen) actually occurs |

### Mutants (`check_vcx.sh mutants`)

| Mutant | Guard removed | Expected to violate |
|---|---|---|
| V1 | Consumed-id check at accept and start | `NoDuplicateExec` |
| V2 | Grant re-check at start | `NoUnauthorizedExec` |
| V3 | Loaded-digest check | `NoSubstitutedExec` |
| V4 | Requester-signature check on offers | `NoUnauthorizedExec` |
| V5 | Verifier checks the signer is the agreed executor | `HonestEvidenceSound` |
| V6 | Audience check (offer addressed to this executor) | `NoUnauthorizedExec` |
| V7 | Requester's "nothing selected yet" guard | `AtMostOneSelected` |

**Model fix found by mutation (2026-11-29).** The first V7 run was not caught: `Select` assigned `selected' = {a}`, which silently overwrote earlier selections, so the guard was never the real protection. `Select` now accumulates (`selected \cup {a}`). Under the guard this is equivalent, but the guard is now the single protection and V7 tests it. All results below are from the corrected file.

### Abstractions and bounds

- 2 executors, 2 agreements, clock `0..2` (validity `[0, 1]`), at most 1 crash in total and at most 1 partition. Results hold **for these bounds only**.
- No clock skew, no message reordering beyond replay, one requester, no grant delegation chains, no transparency log.
- Ignoring forged offers is built into the honest executor (ADR-0018). The squatting attack it prevents is an availability property and is not machine-checked.

### Results (TLC 2.19 rev 5a47802, OpenJDK 27.0.1.1, final model SHA-256 `fc6cea60fe97fe8e9b6ee2b853fef147e5ce800521d12a135318c8d05520bbd9`)

| Check | Expected | Result |
|---|---|---|
| `vcx.cfg` (e2 malicious): 8 safety + 2 liveness | No error | **No error.** 6,635,136 distinct states, depth 28, 20 min 30 s |
| `check_vcx.sh honest-safety`: 8 safety, all honest | No error | **No error.** 14,811,264 distinct states, depth 32, 8 min 50 s |
| `vcx_honest.cfg`: safety + liveness, all honest | No error | **No error.** 130,453,188 generated, 14,811,264 distinct, depth 32; liveness over 88,867,584 behaviour-graph nodes; 2 h 28 min (2026-11-30, `TLC_HEAP=10g TLC_OPTS="-lncheck final"`). Fingerprint-collision estimate 9.3E-5 (optimistic). A first attempt on the default 3.6 GB heap was stopped after 4 h 17 min because the JVM spent ~68% of its time in full GC |
| `ClaimIsProof`, e2 malicious | Violated | Violated |
| `ClaimIsProof`, all honest | No error | No error |
| 9 reachability properties | Violated | All 9 violated |
| Mutants V1–V7 | Violated | All 7 violated (caught) |
