# Phase 0 Acceptance Report

| Field | Value |
|---|---|
| Date | 2026-11-30 (checks run 2026-11-29 and 2026-11-30) |
| Prepared by | QAI maintainers. **Self-assessment; not independent** |
| Scope | Phase 0 (Research and Validation), extended with a formal and architectural review at the founder's request |
| Recommendation | **Phase 0 is not yet acceptable.** The architecture is ready for **independent technical review**, not for the next development phase. See §8 |
| Implementation | **None.** No Rust code exists. None was started |

All results below come from checks that were **executed** on 2026-11-29 and 2026-11-30, unless marked otherwise. Environment: macOS (Darwin 25.5, Apple Silicon), OpenJDK 27.0.1.1, TLC 2.19 (rev 5a47802), Ruby 4.0.6, `cddl` 0.12.14, `cbor-diag` 0.11.8.

## 1. Acceptance criteria status

| Criterion (from [ROADMAP](../ROADMAP.md)) | Status | Evidence |
|---|---|---|
| Founder decisions D1–D3 recorded | **Met** | ROADMAP D1 (QXP), D2 (tagline), D3 (licensing, pending legal review) |
| Gap statement and novelty reviewed by an external reviewer | **Not met** | Self-review only ([novelty review](../research/reviews/0002-vcx-novelty-review.md)) |
| Every [S] citation re-verified; "verify" items resolved | **Met** | 0 "verify" markers remain in the bibliography or prior-art review. A2A signing details rest on secondary sources |
| Requirements FR/NFR accepted or amended | **Not met** | Needs reviewer sign-off |
| ADRs written as files, Accepted or Rejected | **Partly met** | 26 ADRs written; only ADR-0015 Accepted. Acceptance needs a reviewer other than the author |
| Lifecycle and system models model-checked, bounds recorded | **Met** (bounded) | §3 |
| CDDL validated against examples and reviewed | **Met** | §2, [CDDL review](../research/reviews/0001-cddl-review.md) |
| Composition test X8 run, or novelty narrowed | **Met** (author-run) | [X8](../research/experiments/0002-x8-composition/README.md) run 2026-11-30: VCX is a profile. All MTD objects fit in-toto/SLSA, EAR and SCITT extension points; stock verification detects 2 of 18 attack cases, the VCX rules 17; per-claim reporting needs an EAR extension. Novelty narrowed accordingly |
| This report reviewed independently | **Not met** | |

## 2. Schema validation results

| Check | Result |
|---|---|
| 18 valid examples (identity, grants, workloads for three classes, VEAs, statements, reports, bundle structure) | **18 / 18 validate** |
| 13 invalid examples, each one deliberate defect | **13 / 13 rejected**; messages point at the planted defect (spot-checked) |
| Non-canonical encodings of a valid VEA (non-shortest integer, duplicate key, indefinite map, unsorted keys) | **All 4 accepted by the schema validator.** Canonical form must be enforced by the decoder; the four encodings are now [decoder negative vectors](../spec/test-vectors/codec-negative/README.md) |
| Unknown integer key in a VEA | Rejected (maps are closed), which conflicted with the architecture's "ignore unknown keys" rule (now ADR-0017) |

## 3. Model-checking results

### 3.1 `lifecycle.tla` (executor lifecycle with crashes)

| Check | Result |
|---|---|
| `TypeOK`, `INV1`, `INV2`, `TerminalAbsorbing`, `EvidenceLiveness` (2 agreements, clock 0..2, 1 crash) | **No error.** 224,008 distinct states, depth 13 |
| 3 reachability properties (expected violations) | All 3 violated, as expected |
| 5 mutants | 3 caught. M3 (no policy re-check) and M5 (no consumed-id check) **not caught**, because this model fixes policy at offer time and keeps per-agreement state. Addressed by `vcx.tla` |

### 3.2 `vcx.tla` (system model with an adversary)

Bounds: 2 executors, 2 agreements, clock 0..2 (validity [0, 1]), at most 1 crash and 1 partition. Model file SHA-256 `fc6cea60…20bbd9`.

| Configuration | Checks | Result |
|---|---|---|
| `vcx.cfg`, executor e2 **malicious** | 8 safety invariants + 2 liveness properties | **No error.** 69,592,452 states generated, 6,635,136 distinct, depth 28, 20 min 30 s |
| All executors honest, safety only | 8 safety invariants | **No error.** 130,453,188 generated, 14,811,264 distinct, depth 32, 8 min 50 s |
| `vcx_honest.cfg`, all honest, safety + liveness | 8 safety + 2 liveness | **No error.** 130,453,188 generated, 14,811,264 distinct, depth 32; liveness over 88,867,584 behaviour-graph nodes; 2 h 28 min (2026-11-30, `TLC_HEAP=10g TLC_OPTS="-lncheck final"`). Fingerprint-collision estimate 9.3E-5 (optimistic). A first attempt on the default 3.6 GB heap was stopped after 4 h 17 min because the JVM spent ~68% of its time in full GC |
| `ClaimIsProof`, e2 malicious | Expected violation | **Violated**, as expected (§6) |
| `ClaimIsProof`, all honest | Full honest state space | **No error** |
| 9 reachability properties | Expected violations | **All 9 violated**: every scenario in §4 actually occurs |
| 7 mutants (V1–V7), each removing one guard | Expected to be caught | **All 7 caught**, after one model fix |

**Model fix found by mutation.** The first run of mutant V7 (remove the requester's "nothing selected yet" guard) was not caught. Cause: `Select` assigned `selected' = {a}`, which silently overwrote earlier choices. The guard was therefore never the real protection. `Select` now accumulates selections; this is equivalent under the guard (the state count is unchanged at 6,635,136), and V7 is caught. All results above are from the corrected file.

## 4. Scenario coverage

| Scenario requested | Where it is tested | Property | Result |
|---|---|---|---|
| Unauthorized execution | Forged offers, wrong-audience offers, grant revoked between accept and start | `NoUnauthorizedExec`; mutants V2, V4, V6 | Holds; all three mutants caught |
| Expired agreements | Validity window on accept and start; executor and requester expiry | `NoUnauthorizedExec` (window), `RequesterDecides`; reachability `NeverExpiredOffer` | Holds; expiry reached |
| Replay attacks | Every offer stays on the network forever; finished records garbage-collected | `NoDuplicateExec`; reachability `NeverReplayRejected`; mutant V1 | Holds; replay-after-GC reached and rejected; V1 caught |
| Workload substitution | Content store serves a different artifact | `NoSubstitutedExec`; reachability `NeverSubstitutionSeen`; mutant V3 | Holds; substitution reached and refused with a Failed statement; V3 caught |
| Duplicate execution | Replay + GC + crashes | `NoDuplicateExec`, `HonestStatementOnce`; lifecycle `INV1`, `INV2` | Holds |
| Malicious nodes | e2 signs arbitrary "completed" statements for any agreement | `HonestEvidenceSound`; mutant V5; `ClaimIsProof` | Forgery for others' agreements never accepted; V5 caught; `ClaimIsProof` violated as expected for e2's own agreement |
| Coordinator failure | Coordinator crash and restart; coordinator holds no executor key | `HonestEvidenceLiveness`, `RequesterDecides`; reachability `NeverCoordDownRunning` | Holds; executors keep producing evidence while the coordinator is down. Censorship by a compromised coordinator is **not detectable** in this design (H8, Beta) |
| Network partition | Partition that need not heal; abandonment; successor agreement | `AtMostOneSelected`, `SelectedIsBacked`, `HonestEvidenceLiveness` (no healing assumed); reachability `NeverAbandoned`, `NeverLateEvidence`, `NeverSuccessorChosen`; mutant V7 | Holds; abandonment, late evidence and successor selection all reached; V7 caught |

## 5. Safety and liveness properties, invariants, transitions, failures and trust assumptions

**Safety properties** (all checked in `vcx.tla` unless noted): S1 `NoUnauthorizedExec`, S2 `NoDuplicateExec`, S3 `NoSubstitutedExec`, S4 `HonestStatementOnce`, S5 `HonestEvidenceSound`, S6 `AtMostOneSelected`, S7 `SelectedIsBacked`; lifecycle `INV1`, `INV2`, `TerminalAbsorbing`.

**Liveness properties:** L1 `HonestEvidenceLiveness` (holds without assuming partitions heal), L2 `RequesterDecides`; lifecycle `EvidenceLiveness`. Fairness is assumed only for honest processes and the clock, never for the adversary.

**Invariants (threat model):** INV-1, INV-2 (modelled and checked); INV-3 (statement binding; modelled as part of `Accepts`, symbolic analysis pending); INV-4 to INV-8 (enforcement planned in code and CI; not checkable before implementation).

**Executor state transitions** (`vcx.tla`): None → Accepted | Rejected (authenticated offers only, ADR-0018); Accepted → Reserved | Expired; Reserved → Running | Failed (artifact mismatch, ADR-0025) | Expired | Cancelled; Running → Completed | Failed | Cancelled | TimedOut; Running → Failed on recovery after a crash; any terminal → None (garbage collection, consumed id kept, ADR-0024).

**Requester transitions:** idle → offered → abandoned | expired | done; successor a2 may be offered only after a1 is abandoned; late evidence for an abandoned agreement remains selectable.

**Failure conditions modelled:** executor crash and restart; coordinator crash and restart; partitions that need not heal; grant revocation between acceptance and start; artifact substitution; forged offers; replay of every offer ever sent; garbage collection of finished records; a malicious executor signing arbitrary statements.

**Trust assumptions:** TA-1 to TA-11 in the [threat model](threat-model.md#4-trust-assumptions-explicit). TA-9 to TA-11 were added by this review.

**Not modelled:** clock skew; message reordering beyond replay; multiple requesters; delegation chains of grants; Beta federation and transparency; signature algorithms (symbolic only).

## 6. Signed statements are not proofs

- **Wording audit:** no document presents a signed statement, receipt or attestation as proof of correct computation ([security review §1.1](../research/reviews/0003-security-architecture-review.md#11-wording-audit-executed)).
- **Formal check:** `ClaimIsProof` (accepted completed statement ⇒ execution happened) is **violated** when executor e2 is malicious, as expected: the verifier accepts e2's signed "completed" statement for e2's own agreement although nothing ran. It **holds** when all executors are honest. Both were checked by TLC on the final model. The gap between "signed" and "executed" is therefore exactly executor honesty, which is why `CLAIMED-EXECUTION` never establishes execution.

## 7. Architectural decisions

| Group | ADRs | Status |
|---|---|---|
| Phase 0 baseline | [0001–0016](adr/README.md) | 0015 Accepted; others Proposed |
| From the formal and architectural review | [0017](adr/0017-closed-signed-objects.md) closed signed objects; [0018](adr/0018-no-state-for-unauthenticated-offers.md) no state for unauthenticated offers; [0019](adr/0019-absent-limits.md) absent limits; [0020](adr/0020-single-redundancy-source.md) single redundancy source; [0021](adr/0021-requester-fixed-seed.md) requester-fixed seed; [0022](adr/0022-credentials-at-claimed-time.md) credentials at claimed time; [0023](adr/0023-node-key-tls-reuse.md) node-key reuse; [0024](adr/0024-consumed-id-retention.md) consumed-id retention; [0025](adr/0025-artifact-mismatch-handling.md) artifact mismatch | All Proposed |
| Still open (founder) | D4 policy engine (ADR-0008), D5 simulator (ADR-0007), D6 A2A timing | Open |
| Naming | Founder instruction of 2026-11-29 to use the provisional name "QAI Protocol" conflicted with accepted ADR-0015 (QXP) | **Resolved 2026-11-30:** founder confirmed QXP; ADR-0015 stands; no rename applied. Only historical "QNP" mentions remain |

## 8. Unresolved risks

| Risk | Severity | Status |
|---|---|---|
| **Novelty reduces to a profile** of SCITT + in-toto/SLSA + RATS EAR/AR4SI | High (for the research claim) | **Confirmed by X8** (author-run). Claims narrowed to the rule set and evaluation; representation choice open ([ADR-0026](adr/0026-vcx-as-profile.md)) |
| Backdating with a compromised key undetected in Alpha (T32) | High | Documented; Beta mitigation |
| Canonical encoding depends entirely on the decoder | High | Negative vectors exist; no decoder exists |
| Coordinator censorship and equivocation undetected without transparency logs | Medium | Documented (H8) |
| Node-key reuse across TLS and COSE unproven | Medium | Symbolic model pending |
| No measured overheads for anything | Medium | H6 open |
| Model bounds are small (2 agreements, 2 executors, clock 0..2) | Medium | Bounded results only |
| Candidate PQ library unaudited; SEAT draft contested | Medium | Not depended on |
| All reviews are self-reviews | High | Independent review required |

## 9. Recommendations

1. **Do not start Phase 1 or any implementation yet.**
2. **Commission an independent technical review** (distributed systems and security) of: the architecture, the threat model, the two TLA+ models and their bounds, this report, ADRs 0017–0026, and experiment X8 (in particular whether its stock verifier V0 is a fair reading of the standards).
3. **Describe VCX as a profile** of in-toto/SLSA, RATS EAR/AR4SI and SCITT in all public text, as X8 found. Decide ADR-0026 (native objects, profile, or both) before Phase 1 is approved.
4. **Founder decisions needed:** ADR-0026 after review; D4 and D5 can wait for Phase 1. (The naming conflict in §7 was resolved on 2026-11-30: QXP stands.)
5. **Before Phase 2:** write the symbolic model (Tamarin or ProVerif) for HELLO, transcript binding, offer/accept and statements; it is the only planned check of ADR-0023 and INV-3.
6. **Extend the models** if the reviewer asks: three executors, longer clocks, clock skew, delegation chains.

## 10. How to reproduce

```bash
gem install cddl cbor-diag
```

```bash
spec/tools/validate.sh
```

```bash
TLA2TOOLS=/path/to/tla2tools.jar research/formal-models/check.sh
```

```bash
TLA2TOOLS=/path/to/tla2tools.jar TLC_HEAP=10g research/formal-models/check_vcx.sh all
```

```bash
research/experiments/0002-x8-composition/run.sh
```
