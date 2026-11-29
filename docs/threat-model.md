# QAI Threat Model

| Field | Value |
|---|---|
| Status | Draft v0.2, Phase 1. Every mitigation below is **designed, not implemented** |
| Date | 2026-11-29 |
| Method | Asset/actor analysis + STRIDE per trust boundary + explicit trust assumptions |
| Companion | [Architecture](architecture.md) · [Limitations](limitations.md) |

## 1. Scope

**In scope:** QAI Alpha nodes; the QAI protocol; VCX objects; executor adapters (Wasm, CPU AI, quantum simulator); the offline verifier; the optional AI advisor; local storage; build and release supply chain.

**Out of scope (documented, not mitigated):** physical attacks on hosts; side channels inside executors beyond TEE vendor claims; legal or economic attacks; quantum-channel attacks (no quantum channel exists); workload intent (a correctly executed malicious workload).

## 2. Assets

| Asset | Security property |
|---|---|
| Node and issuer private keys | Confidentiality, integrity |
| Identity credentials, revocation lists | Integrity, freshness |
| Capability grants | Integrity; non-transferability beyond attenuation |
| VEAs | Integrity; one-time use |
| Workload artifacts and inputs | Integrity; confidentiality is **not** provided from executors |
| Outputs and Execution Statements | Integrity; non-repudiation |
| Evidence bundles, verification reports | Integrity; honest semantics |
| Executor resources (CPU, memory, simulator time) | Availability; bounded consumption |
| Audit log | Integrity (tamper-evidence) |
| QAI source, builds, releases | Integrity (supply chain) |

## 3. Actors and adversary model

| Actor | Capabilities assumed |
|---|---|
| **Network adversary** (Dolev–Yao) | Read, drop, replay, reorder, inject and modify any packet; cannot break standard cryptography |
| **Malicious executor node** | Holds a valid identity; deviates arbitrarily from protocol; lies in advertisements and statements; returns wrong results |
| **Malicious requester** | Submits hostile workloads (sandbox escape, resource exhaustion); tries to exceed grants |
| **Compromised credential** | An attacker holds a valid node or agent key until revocation or expiry |
| **Compromised coordinator** | Controls Node A's keys, store and scheduling |
| **Malicious AI advisor / poisoned AI input** | Produces arbitrary recommendations; input contains prompt injection |
| **Colluding executors** | Several executors coordinate false results |
| **Malicious or unavailable provider** | Refuses, delays or degrades service; misreports backend kind or hardware |
| **Supply-chain attacker** | Compromises a dependency or the build pipeline |

**Not assumed:** breaking SHA-256, Ed25519, ML-DSA or TLS 1.3 **[E]** (standard assumptions); compromise of *all* trust anchors a verifier holds.

## 4. Trust assumptions (explicit)

| ID | Assumption | Consequence if violated |
|---|---|---|
| TA-1 | Standard cryptographic hardness assumptions hold | All signatures and bindings fail |
| TA-2 | A verifier's trust anchors are correct and uncompromised | Arbitrary forged identities are accepted in that domain |
| TA-3 | Clocks are within the configured skew (proposal: 30 s) | Expiry and replay windows widen or narrow |
| TA-4 | For `REPRODUCED`, at least one selected executor is honest, and executors in distinct trust domains do not collude | Redundancy proves nothing |
| TA-5 | For `ATTESTED-ENVIRONMENT`, the hardware vendor root and the TEE implementation are sound | Attestation claims are void |
| TA-6 | The Wasm runtime and simulator correctly implement their semantics | Deterministic re-execution may agree on wrong results |
| TA-7 | Revocation lists held by an offline verifier are fresh enough for its purpose (freshness is reported) | Revoked keys accepted |
| TA-8 | Membership is closed or federated (no open Sybil creation) | TA-4 becomes unachievable |
| TA-9 | Signing times stated by signers are honest, unless anchored in a transparency log | Backdated objects from a compromised key are accepted (T32, ADR-0022) |
| TA-10 | Executors persist the consumed-id and the Running transition atomically and durably | Duplicate execution after a crash (ADR-0011, ADR-0024) |
| TA-11 | Decoders enforce canonical CBOR and reject duplicate keys | Parties compute different digests or read different content from the same bytes (ADR-0003; measured: schema validation alone does not catch this) |

## 5. Trust boundaries

```
 [Requester / Coordinator A] ══QUIC/TLS══ [Executor node B/C] ──► [Adapter sandbox: wasmtime / simulator / ONNX]
          │    ▲                                  │
          │    └── AI Advisor (no keys, advisory) │
          ▼                                       ▼
   [Local SQLite + audit log]              [Local SQLite + audit log]
          │
          └──► Evidence bundle ──(any channel)──► [Offline Verifier] ◄── trust anchors
```

**Boundary crossings that require checks:**
- **TB-1 (network):** every message is authenticated, replay-checked and size-limited.
- **TB-2 (node → sandbox):** the workload is untrusted code, so sandboxing and limits apply.
- **TB-3 (advisor → scheduler):** advisor output is untrusted data, filtered by policy.
- **TB-4 (bundle → verifier):** the bundle is untrusted input, so strict decoding and limits apply.
- **TB-5 (trust-domain ↔ trust-domain):** explicit federation only.

## 6. Threats and mitigations

Status for all rows: **Designed.** Each row will gain a test ID once implemented.

| ID | Threat | STRIDE | Mitigation (designed) | Residual risk | Planned test |
|---|---|---|---|---|---|
| T1 | **Malicious node returns wrong result** | T, R | Execution Statement binds the claim to the executor (non-repudiation). `REPRODUCED`, `OUTPUT-CHECKED`, `ATTESTED-ENVIRONMENT` where required by the VEA | With a signed claim only, wrong results are undetectable, which is **documented** | adversarial/wrong-output |
| T2 | **Compromised credential** | S | Short-lived credentials; revocation lists; rotation statements; key use scoped to one entity; optional hardware-bound keys | Window until expiry or revocation; offline verifiers with stale lists | security/revoked-key |
| T3 | **Malicious AI agent** (as requester) | E | Agents are ordinary principals: own identity, own grants, deny-by-default | Abuse within granted scope | security/agent-scope |
| T4 | **Malicious AI advisor / prompt injection** | E, T | Advisor has no keys or authority; schema-validated output; policy re-check; deterministic fallback; audit | Degraded scheduling quality (availability, not integrity) | adversarial/advisor-fuzz (H7) |
| T5 | **Workload substitution** | T | VEA binds workload digest; executor hashes the artifact *as loaded* (B2); chunk + manifest digests | None known within TA-1 | adversarial/substitute-workload |
| T6 | **Input substitution** | T | Input digests in VEA and Statement | As T5 | adversarial/substitute-input |
| T7 | **Unauthorized execution** | E | Dual-signed VEA required; grant chain must cover requester, executor, operation, workload and limits; deny-by-default policy; fail closed | Policy misconfiguration | security/negative-authz (H4) |
| T8 | **Grant replay / confused deputy** | E | Grants name the audience (executor) and caveats; VEA references grant digests; delegation only attenuates; executor checks grant audience = self | Over-broad grants issued by operators | security/grant-replay |
| T9 | **Message replay** | S, T | msg-id cache, seq numbers, expiry, transcript binding | Within skew tolerance only if msg-id cache is lost (cache persisted for the lifetime window) | security/replay-message |
| T10 | **Agreement replay (double execution)** | T, E | agreement-id one-time use persisted in SQLite (B5); validity window | Store wiped by the executor itself, which is executor misbehaviour (T1) | security/replay-agreement |
| T11 | **Statement transplantation** | T | Statement names agreement-hash (B1); attestation bound to statement core (B4) | None known within TA-1 | adversarial/transplant |
| T12 | **Downgrade (version / suite)** | T | Signed full offer lists; transcript hash; minimum-version/suite policy | Both peers configured to accept weak suites | security/downgrade |
| T13 | **Resource exhaustion (network)** | D | Frame/depth/length limits before allocation; per-peer rate limits; connection limits; QUIC address validation | Volumetric DoS beyond host capacity | adversarial/oversize, adversarial/flood |
| T14 | **Resource exhaustion (workload)** | D | Wasm fuel and memory caps; wall-time; simulator qubit/shot caps; output size cap; per-requester concurrency | Expensive-but-within-limits jobs | security/limits |
| T15 | **Decoder attacks** (CBOR bombs, duplicate keys, non-canonical encodings) | T, D | Strict canonical decoding; duplicate-key rejection; fuzzing of `qai-codec` | Parser bugs (fuzzing reduces, does not eliminate) | fuzz/codec |
| T16 | **False capability advertisement** | S, R | Advertisements are claims only; signed (non-repudiable); capability probes; attestation where required; reputation is out of scope for Alpha | Undetected until a probe or a failure | adversarial/false-advert |
| T17 | **Backend misrepresentation** (simulator claimed as QPU, or CPU claimed as GPU) | S | `backend.kind` in advertisement, VEA conditions and Statement; attestation where available; verifier reports kind | Without attestation, a lying executor's claim is only non-repudiable | adversarial/backend-kind |
| T18 | **Tampered execution statement / bundle** | T | COSE signatures; digest chain; verifier fails `INTEGRITY` | None known within TA-1 | adversarial/mutation-suite (H3) |
| T19 | **Malicious or unavailable provider** | D | Heartbeats; timeouts; abandonment; re-assignment with `supersedes`; failure recorded | Cannot force service | integration/failover |
| T20 | **Compromised coordinator** | S, T, R, D | Coordinator cannot forge executor statements; VEA terms are executor-countersigned, so alteration is detectable; verifier is independent; Beta: transparency logging against equivocation | Censorship, reordering, selective omission (pre-Beta: omission undetectable) | adversarial/coordinator (H8) |
| T21 | **Network partition** | D | Abandonment protocol; results remain valid evidence for their agreement; no global state to diverge | Duplicate work across partitions (bounded by `supersedes` tracking) | integration/partition (memory transport) |
| T22 | **Colluding executors** | T | Distinct-trust-domain requirement in `redundancy`; documented TA-4 | Collusion across domains defeats `REPRODUCED` | documented |
| T23 | **Sybil identities** | S | Closed/federated membership (TA-8); identities cost an issuer's signature | Open membership unsupported | documented |
| T24 | **Sandbox escape** (Wasm runtime or simulator bug) | E | wasmtime with minimal WASI or none; no ambient file or network access; separate OS process per job (proposed); runtime updates | Runtime 0-days | security/sandbox |
| T25 | **Telemetry / log leakage** | I | No inputs, outputs, keys or credentials in telemetry; redaction tests | Metadata leakage (timing, sizes) | security/telemetry-redaction |
| T26 | **Audit log tampering** | T, R | Hash-chained rows; Beta: external anchoring | Node that controls its own store can rewrite before anchoring | security/audit-chain |
| T27 | **Clock manipulation** | T | Skew bound; nonce + seq do not depend on time; time is reported as an assumption | Expiry boundary attacks within skew | security/clock-skew |
| T28 | **Supply-chain compromise of QAI** | T | Pinned dependencies (`Cargo.lock`); `cargo-audit` / `cargo-deny`; reproducible builds; signed releases (Sigstore) with SLSA provenance | Compromised upstream before advisory | CI gates |
| T29 | **Evidence overclaiming** (a semantic threat: honest data, misleading interpretation) | R | Verifier reports established **and not-established** claims with assumptions; no single "verified" boolean; docs normatively forbid overclaiming | Downstream tools summarising misleadingly | conformance/report-shape |
| T30 | **Harvest-now-forge-later** (future quantum break of Ed25519 against long-lived evidence) | S, R | Optional dual-signature suite `QAI-S2`; transparency anchoring with timestamps (Beta) | Ed25519-only evidence loses non-repudiation if Ed25519 is broken | documented |
| T31 | **Seed grinding** (executor tries many seeds for a seeded-stochastic workload and reports the run it prefers) | T | Seed fixed by the requester in the Workload Descriptor (key 8); statement seed must equal it; `REPRODUCED` with the same seed exposes a mismatch | Requester can still grind seeds before offering, which harms only the requester | spec/negative: statement-seed-mismatch (Phase 2 vector) |
| T32 | **Backdating with a compromised key** (attacker signs new objects claiming a time before the key's revocation) | S, R | Short credential lifetimes; Beta: transparency anchoring bounds real signing time (ADR-0013) | **Undetected in Alpha** for objects claiming pre-revocation times ([RFC 0002 §11.2](../rfcs/0002-node-identity.md#112-backdating-with-a-compromised-key-threat-t32)) | documented |
| T33 | **Cross-protocol signature reuse** (a node key's TLS handshake signature accepted as a COSE signature, or the reverse) | S | TLS 1.3 and COSE signature inputs begin with different bytes ([RFC 0002 §5.3](../rfcs/0002-node-identity.md#53-key-use)); optional separate TLS key | Argument not yet checked in a symbolic model | Phase 2 symbolic model |
| T34 | **Key-ID confusion** (object signed by one key matched to another entity's key by `kid`) | S | `kid` is a lookup hint only; verifiers verify with the full key from a validated credential; `kid` must equal the derived thumbprint | None identified | Phase 2 vector: kid-mismatch |

## 7. Security invariants (to be tested and, where noted, formally modelled)

- **INV-1** No adapter starts execution without a VEA that is dual-signed, valid at start time, unconsumed, grant-covered and policy-permitted, and no agreement is started twice. *(TLA+ `INV1` written, [not yet model-checked](../research/formal-models/README.md); negative tests planned)*
- **INV-2** Every agreement that reaches `Running` ends with exactly one Execution Statement from that executor, and no agreement that never ran has one. Safety part: never more than one, and none without a start (TLA+ `INV2`). Liveness part: every started agreement eventually gets its statement, assuming fairness and finitely many crashes (TLA+ `EvidenceLiveness`). *(Written, not yet model-checked.)* Rejected, expired and pre-start cancelled agreements produce no statement, consistent with FR-7.
- **INV-3** Execution Statements are accepted only for the agreement-hash they name. *(Tamarin/ProVerif)*
- **INV-4** No AI component holds key material or can invoke protocol send paths. *(enforced by crate dependency graph + test)*
- **INV-5** The verifier crate has no network dependencies. *(enforced by `cargo-deny` rule)*
- **INV-6** Verification output always includes the not-established claims and assumptions. *(conformance vectors)*
- **INV-7** Simulator results are always labelled `simulator`. *(adapter tests + verifier check)*
- **INV-8** Any decode, verify or policy error leads to denial (fail closed). *(fuzz + negative tests)*

## 8. Review cadence

Update this model whenever an RFC changes a message, object or trust boundary. An external review is planned before Alpha release (see [ROADMAP](../ROADMAP.md) Phase 6).

## Changelog

- 2026-11-29 v0.2: added TA-9 to TA-11 from the [security architecture review](../research/reviews/0003-security-architecture-review.md).
- 2026-11-29 v0.2 (Phase 1): added T31–T34 from the Phase 1 schemas and RFC 0002; made INV-1 and INV-2 precise and linked them to the TLA+ model.
- 2026-11-29 v0.1 (Phase 0): initial model.
