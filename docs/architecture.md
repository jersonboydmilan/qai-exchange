# QAI Foundational Architecture

| Field | Value |
|---|---|
| Status | Draft v0.1, **presented for critical review**. Not approved for implementation |
| Date | 2026-11-29 |
| Implementation | None. All content is **[P] proposed** unless labelled otherwise |
| Companion docs | [Vision](vision.md) · [Research agenda](research-agenda.md) · [Threat model](threat-model.md) · [Limitations](limitations.md) · [RFC 0001](../rfcs/0001-design-principles.md) · [Prior art](../research/literature-review/prior-art-review.md) |

Normative keywords (MUST, SHOULD, MAY) follow RFC 2119/8174. They apply to the *proposed* design. Nothing is binding until an RFC is accepted.

---

## 1. Scope

This document defines the reference architecture for QAI Alpha and the structural decisions intended to carry into Beta. It covers:

- the five subsystems (Identity, Discovery, VCX, Intelligence, Quantum);
- the VCX object model and lifecycle;
- the evidence and assurance model;
- the protocol envelope;
- transport, cryptography, storage and repository layout.

It does not yet define byte-exact wire formats. Those belong to RFCs 0003–0006.

## 2. Requirements

### 2.1 Functional requirements

| ID | Requirement |
|---|---|
| FR-1 | Every node, agent, provider and operator MUST have a cryptographic identity issued within a trust domain |
| FR-2 | Nodes MUST be able to publish signed capability advertisements, and peers MUST be able to query them |
| FR-3 | Discovery MUST NOT confer authorization |
| FR-4 | A requester MUST be able to submit a workload described by content-addressed artifacts and explicit constraints |
| FR-5 | Execution MUST occur only under a Verifiable Execution Agreement signed by requester and executor, and backed by a capability grant covering the operations |
| FR-6 | Executors MUST enforce resource constraints and expiry, and MUST evaluate local policy deny-by-default |
| FR-7 | Executors MUST emit a signed Execution Statement for every terminal outcome: completed, failed, cancelled or expired-while-running |
| FR-8 | A verifier MUST be able to evaluate an Evidence Bundle offline and report which assurance claims are established and which are not |
| FR-9 | The system MUST support cancellation, expiry, failure detection and re-assignment to another executor |
| FR-10 | A quantum backend abstraction MUST support simulators now and QPUs later, and MUST label simulated results as simulated |
| FR-11 | An optional AI advisory component MAY recommend scheduling. Its absence MUST NOT impair core function |

### 2.2 Non-functional requirements

| ID | Requirement |
|---|---|
| NFR-1 | **Provider neutrality.** No dependency on a specific cloud, GPU vendor, QPU vendor, ledger or AI vendor |
| NFR-2 | **Independent implementability.** Specs plus language-neutral test vectors MUST be sufficient to build a compatible implementation |
| NFR-3 | **Transport independence.** Protocol semantics MUST NOT depend on QUIC specifics |
| NFR-4 | **Reproducibility.** Builds, demo and experiments MUST be reproducible from published instructions |
| NFR-5 | **Bounded resources.** All parsers, queues and executions MUST have explicit limits |
| NFR-6 | **Crypto agility with downgrade protection** |
| NFR-7 | **Auditability.** Every consequential action is recorded in a tamper-evident local log |
| NFR-8 | **Fail closed.** Any verification or policy error results in denial |

### 2.3 Non-goals (Alpha)

The following are out of scope for Alpha: quantum communication; workload confidentiality from executors; open-membership Sybil resistance; payments or tokens; global consensus; large-scale discovery; GPU inference with verifiable assurance. Details are in [limitations](limitations.md).

## 3. Architectural overview

```
 ┌───────────────────────────────────────────────────────────────────────────┐
 │  Applications · AI agents · CLI (qai-cli) · optional A2A / MCP bridges   │
 ├───────────────────────────────────────────────────────────────────────────┤
 │  QAI Intelligence Runtime (optional, ADVISORY ONLY — no keys, no authority)│
 ├───────────────────────────────────────────────────────────────────────────┤
 │  VCX: Negotiation · Agreement (VEA) · Execution lifecycle · Evidence      │
 │        │                       │                         │               │
 │   QAI Policy (deterministic,   │                  Offline Verifier       │
 │   deny-by-default, authoritative)                 (no network deps)      │
 ├───────────────┬───────────────────────────────┬───────────────────────────┤
 │ QAI Identity  │ QAI Discovery                 │ Executor Adapters         │
 │ keys, creds,  │ signed advertisements, query, │ cpu-wasm · ai-cpu · gpu*  │
 │ rotation,     │ matching (no authorization)   │ quantum-simulator · qpu*  │
 │ revocation    │                               │ (* = interface only)      │
 ├───────────────┴───────────────────────────────┴───────────────────────────┤
 │  QAI Protocol: versioned envelope · COSE · deterministic CBOR · sessions │
 ├───────────────────────────────────────────────────────────────────────────┤
 │  Transport adapters: QUIC (quinn+rustls, X25519MLKEM768) · in-memory     │
 │  (tests) · future: TCP+TLS, WebTransport, store-and-forward              │
 └───────────────────────────────────────────────────────────────────────────┘
```

**Two layers of protection, on purpose [P]:**

1. **Channel security (TLS 1.3 in QUIC)** gives confidentiality, peer authentication and integrity *in transit*.
2. **Object security (COSE signatures on QAI objects)** gives non-repudiation, offline verifiability and integrity *at rest*. Evidence must outlive the connection and be checkable by parties who were never on it. TLS alone cannot provide that.

## 4. Entities, trust domains and the five separations

### 4.1 Entities

| Entity | Description |
|---|---|
| **Trust Domain** | An administrative authority, such as a lab, company or operator, that issues identity credentials and sets policy. Modelled on SPIFFE trust domains **[S]** |
| **Node** | A running QAI process holding a node key. It may host executors |
| **Agent** | A software principal, such as an AI agent, acting on behalf of a principal. It needs its own identity and grants |
| **Provider** | An entity operating executors (a classical, GPU or quantum service) |
| **Operator** | A human or organisation responsible for nodes in a domain |
| **Executor** | A capability on a node that runs workloads (an adapter instance) |
| **Verifier** | Any party evaluating evidence. It need not be a network participant |

### 4.2 The five separations

These five concerns are separate. Each answers a different question. Conflating any two of them is treated as a design defect.

| Concern | Question it answers | Mechanism | Does **not** imply |
|---|---|---|---|
| **Identity** | Who is this key bound to? | Trust-domain-issued credential binding key → entity ID | Any permission |
| **Authentication** | Is the peer the holder of that key, now? | TLS 1.3 handshake + signed HELLO bound to the TLS exporter | Any permission |
| **Authorization** | Is this entity allowed to do *this* operation, on *this* workload, under *these* limits? | Capability grant + VEA + local deny-by-default policy | That execution happened or was correct |
| **Attestation** | What software and hardware state was the executor in? | RATS Evidence / Attestation Results (EAT) **[S]** | That outputs are correct |
| **Execution verification** | What can be concluded about the result? | Evidence types in §7.6 | More than each evidence type's stated claim |

## 5. Subsystem A: QAI Identity

**Entity ID [P]:** `qai://<trust-domain>/<kind>/<name>` (mappable 1:1 to a SPIFFE ID `spiffe://<trust-domain>/qai/<kind>/<name>`).

**Keys:** each entity holds one or more signing keys, represented as COSE_Key. Key ID (`kid`) = SHA-256 of the canonical COSE_Key encoding, truncated to 16 bytes.

**Identity credential [P]:** a CWT (RFC 8392) signed by the trust-domain issuer with these claims:
- `sub` = entity ID
- `cnf` = confirmation key (RFC 8747-style)
- `iat` / `nbf` / `exp`. **Short-lived: hours to days, not years.**
- `roles` = roles, used as *policy inputs only* and never as capabilities
- `att` = optional reference to attestation evidence

**Rotation [P]:**
1. The new key is issued a new credential.
2. The old key signs a `KEY_ROTATION` statement naming the new key.
3. Both are valid during an overlap window.
4. Verifiers accept evidence signed by the old key only if its signature time falls inside the old credential's validity *and* before any revocation.

**Revocation [P]:**
- Primary mechanism: short credential lifetimes.
- Secondary: a trust-domain-signed revocation list (monotonic sequence number) distributed by pull, plus push notifications.
- Offline verifiers evaluate revocation against the newest list they hold and **report the list's freshness as an assumption**.

**Trust-domain separation:**
- Each verifier holds an explicit set of trust anchors (domain issuer keys).
- Cross-domain trust is configured per pair of domains (federation). There is no global root.
- Alpha: static trust-anchor file. Beta: federation bundles as in SPIFFE.

**Hardware-backed identity (optional):** a node MAY bind its key to a TPM or TEE. The binding is expressed as attestation evidence, not as a different identity type.

## 6. Subsystem B: QAI Discovery

**Capability Advertisement [P]** (COSE_Sign1, signed by the node key):

```cddl
advertisement = {
  1 => uint,                 ; schema version
  2 => entity-id,            ; node
  3 => uint,                 ; sequence (monotonic, supersedes older)
  4 => [nbf: time, exp: time],
  5 => hardware,             ; arch, cpu {cores, features}, memory_bytes, gpu [* {vendor, model, memory}]
  6 => [+ executor-offer],   ; per adapter: workload-types, runtimes, limits, backend kind
  7 => trust-capabilities,   ; attestation types supported, evidence types offered
  8 => [* endpoint],         ; transport endpoints (e.g. quic://host:port)
  ? 9 => {* tstr => any},    ; extensions (non-critical unless listed in crit)
}
executor-offer = {
  "type": tstr,              ; e.g. "wasm/deterministic-v1", "ai/onnx-cpu-v1", "quantum/openqasm3-sim-v1"
  "limits": resource-limits,
  "evidence": [+ evidence-type],
  ? "backend": { "kind": "simulator" / "hardware", "qubits": uint, "gates": [* tstr], ... },
}
```

**Properties:**
- Advertisements are **claims, not facts**. A verifier or scheduler MAY probe them (capability challenge: run a small known workload) or require attestation. **[P]**
- Advertisements carry **no authorization**. Holding an advertisement does not let anyone use the resource (FR-3).
- **Matching** follows the symmetric ClassAds model **[S]**: requirements and offers are both predicates.
- **Alpha:** static bootstrap list plus direct `QUERY`. **Beta:** registry nodes and federation. **Later:** DHT. Open-membership discovery is a research topic.
- **Interop:** a mapping to/from A2A Agent Cards SHOULD be specified so QAI nodes are discoverable by agent ecosystems. **[P]**

## 7. Subsystem C: Verifiable Computational Exchange (VCX)

### 7.1 Object model

| Object | Signed by | Purpose |
|---|---|---|
| **Workload Descriptor** | Requester (inside VEA) | Content-addressed artifact references (Wasm module, ONNX model, OpenQASM file), entrypoint, input digests, declared workload type, determinism class |
| **Capability Grant** | Grantor (resource owner or its delegate) | Attenuable authority: *who* may request *which operations* on *which executor types*, with caveats (limits, validity, allowed workload digests or types). Delegation chains only attenuate |
| **Verifiable Execution Agreement (VEA)** | Requester (offer), then executor (acceptance): COSE_Sign with two signatures over identical payload bytes | Binds parties, workload, grants, constraints, conditions, validity, required evidence |
| **Execution Statement** | Executor | What the executor asserts happened: outcome, output digests, environment, measured usage, optional attestation |
| **Reproduction Statement** | Independent executor | Re-execution result for the same workload under a linked sub-agreement. Since Phase 1 this is an Execution Statement whose VEA sets key 16 (`reproduces`), not a separate type |
| **Evidence Bundle** | Unsigned container (its contents are signed) | Everything a verifier needs. Self-describing |
| **Verification Report** | Verifier (optionally signed) | Established and not-established claims, with assumptions |

### 7.2 VEA structure (sketch; normative form in RFC 0005)

> **Superseded by the Phase 1 schemas** in [`spec/cddl/`](../spec/cddl/). The sketch below is kept for history. The differences, including those found by the [H1 desk-check](../research/experiments/0001-h1-desk-check.md), are listed in the [spec README](../spec/README.md#changes-from-the-architecture-sketch).

```cddl
vea = {
  1  => uint,                     ; schema version
  2  => bstr .size 16,            ; agreement-id (random)
  3  => entity-id,                ; requester
  4  => entity-id,                ; executor
  5  => workload-descriptor,      ; content-addressed
  6  => [+ digest],               ; grant digests: hashes of capability grants relied on
  7  => [+ operation],            ; authorized operations, e.g. "execute", "read-input:<digest>"
  8  => resource-limits,          ; cpu-time, wall-time, memory, wasm-fuel, shots, qubits, output size
  9  => conditions,               ; e.g. required backend kind, required attestation type, region
  10 => [nbf: time, exp: time],   ; validity window: execution MUST NOT start outside it
  11 => verification-reqs,        ; evidence types the requester requires (see 7.6)
  12 => bstr .size 32,            ; nonce (random). Also used as attestation challenge input
  ? 13 => redundancy,             ; {k: uint, distinct-domains: uint}, for re-execution tier
  ? 14 => digest,                 ; supersedes: agreement-hash of a failed or abandoned predecessor
  ? 15 => {* tstr => any},        ; class-specific extensions (typed; RQ1/H1 tests that core needs none)
}
digest = [alg: int, value: bstr]  ; algorithm-agile (SHA-256 default)
```

`agreement-hash = SHA-256(VEA payload bytes exactly as signed)`. QAI hashes **received bytes**. It never re-encodes to hash. Canonical encoding is still REQUIRED, and decoders MUST reject non-canonical input, so that independent encoders produce identical bytes for identical content (see §10.3).

### 7.3 Binding chain

```
Capability Grant(s) ──digest──► VEA ◄── requester sig
                                 │  ◄── executor sig
                                 │ agreement-hash
                                 ▼
                       Execution Statement ── executor sig
                       { agreement-hash, workload-digest-as-loaded,
                         input-digests, output-digests, outcome,
                         environment, usage, [attestation] }
                                 │ statement-core-hash
                                 ▼
                       Attestation evidence (EAT) with
                       nonce/report_data = H(statement-core)   (optional)
                                 │
                       Reproduction Statements (optional, k of n)
                                 │
                       Transparency receipt (optional, SCITT-compatible, Beta)
```

**Binding rules [P]:**
- **B1.** An Execution Statement is valid only for the `agreement-hash` it names. It cannot be transplanted.
- **B2.** `workload-digest-as-loaded` MUST equal the VEA's workload digest. Executors MUST hash the artifact they actually load, not the one they were told about.
- **B3.** Grant digests in the VEA MUST resolve to grants whose caveats cover `requester`, `executor`, workload type/digest, operations and limits at VEA `nbf`.
- **B4.** Attestation nonce or report data MUST commit to the statement core. Attestation that is not bound this way contributes **no** claim.
- **B5.** Each `agreement-id` is executed **at most once** per executor. Executors persist consumed IDs. Redundancy uses linked sub-agreements, never re-use.

### 7.4 Lifecycle

```mermaid
stateDiagram-v2
    [*] --> Offered: requester signs VEA
    Offered --> Accepted: executor policy permits + countersigns
    Offered --> Rejected: policy denies / invalid
    Offered --> Expired: exp reached
    Accepted --> Reserved: resources reserved
    Accepted --> Expired
    Accepted --> Cancelled: requester CANCEL
    Reserved --> Running: START within [nbf, exp]
    Reserved --> Cancelled
    Reserved --> Expired
    Running --> Completed: Execution Statement (completed)
    Running --> Failed: Execution Statement (failed, code)
    Running --> Cancelled: best-effort stop; Statement (cancelled)
    Running --> TimedOut: wall-time limit; Statement (timeout)
    Completed --> [*]
    Failed --> [*]
    Cancelled --> [*]
    TimedOut --> [*]
    Rejected --> [*]
    Expired --> [*]
```

- Terminal states are absorbing. Execution state is owned by the executor. The requester's view is derived from signed messages.
- **Verification is not a lifecycle state.** Different verifiers may reach different conclusions under different trust anchors.
- **Abandonment.** If the requester loses contact with the executor (missed heartbeats beyond the agreed timeout), it records a signed `ABANDON` notice locally and MAY issue a new VEA to another executor with `supersedes = old agreement-hash`. A late statement from the original executor stays valid evidence about *that* agreement. The requester's policy decides which result to use. Both are recorded.

### 7.5 Negotiation

**[S]** This is a Contract Net-style exchange: `QUERY` → `OFFER(VEA, requester-signed)` → `ACCEPT(countersignature)` / `REJECT(reason)` / `COUNTER(modified VEA, executor-signed)`. A counter-offer is a new VEA, and the requester must sign it anew. Alpha supports offer/accept/reject only.

### 7.6 Evidence and assurance model

Assurance claims form an **orthogonal set, not a ladder**. A verifier evaluates each claim independently. A Verification Report lists every claim as `established`, `not-established`, `failed` or `not-applicable`, **together with the assumptions it rests on**.

| Claim | Established when | Assumptions (always reported) | Explicitly **not** established |
|---|---|---|---|
| `INTEGRITY` | All objects parse canonically, all digests chain, all signatures verify under trust anchors | Signature scheme security; trust-anchor correctness; revocation-list freshness | Anything about execution |
| `AUTHORIZED` | Grant chain valid and covering (B3); VEA dual-signed; validity respected | Grantor keys not compromised; clock skew ≤ configured bound | That the executor's *local* policy was correct (recorded as executor's claim) |
| `CLAIMED-EXECUTION` | Valid Execution Statement bound to agreement (B1, B2) | Executor key not compromised | That execution occurred or was correct |
| `ATTESTED-ENVIRONMENT` | RATS attestation result verified against reference values, bound per B4 | Vendor root of trust; no exploitable TEE flaw; reference values correct | Output correctness; absence of side channels |
| `REPRODUCED(k, d)` | k statements across d distinct trust domains with identical output digests, for a workload whose determinism class is `deterministic` | ≥1 honest executor; no cross-domain collusion; determinism of runtime | Correctness if all collude; correctness of the workload's own logic |
| `OUTPUT-CHECKED(p)` | Verifier ran predicate `p` (declared in VEA) on output and it holds | Correctness of `p` | How the output was produced |
| `STATISTICALLY-CONSISTENT(t, α)` | Test `t` at significance α does not reject consistency with the reference/re-run distribution | Model behind `t`; sample independence | Exact correctness; per-shot correctness |
| `PROVEN(sys)` | Succinct proof verified (future) | Proof-system soundness; implementation correctness; setup trust | Statements outside the proven relation |

**Mapping to the four correctness routes from the prior-art review:**
- re-execution → `REPRODUCED`
- succinct proof → `PROVEN`
- efficiently checkable output → `OUTPUT-CHECKED`
- trusted measured environment → `ATTESTED-ENVIRONMENT`

**Determinism class** is declared in the Workload Descriptor as `deterministic`, `seeded-stochastic` or `nondeterministic`. It determines which claims are applicable:

| Class | Example | Applicable claims |
|---|---|---|
| `deterministic` | Wasm with deterministic profile | All |
| `seeded-stochastic` | Simulator with seed recorded in statement | `REPRODUCED` (exact, same seed); `STATISTICALLY-CONSISTENT` (different seeds) |
| `nondeterministic` | GPU inference; real QPU | `REPRODUCED` is not applicable; `STATISTICALLY-CONSISTENT` / `OUTPUT-CHECKED` / `ATTESTED-ENVIRONMENT` only |

**Verifier algorithm (outline):**
1. Decode the bundle with strict canonical checks and limits.
2. Verify signatures and build the digest chain. On failure, `INTEGRITY = failed` and stop.
3. Evaluate the grant chain (`AUTHORIZED`).
4. Evaluate the statement binding (`CLAIMED-EXECUTION`).
5. For each optional evidence item, evaluate its claim.
6. Compare against `verification-reqs` in the VEA and report `requirements-met: bool`.
7. Emit a report listing both established and **not-established** claims.

The verifier is a separate crate with **no networking dependencies**. Offline operation is enforced at compile time (H2).

### 7.7 Failure handling, disputes, recovery

| Situation | Handling |
|---|---|
| Executor crash before START | Agreement expires, or the requester cancels and re-issues to an alternate (`supersedes`) |
| Executor crash during Running | On restart, the executor finds a `Running` agreement in its store with no terminal statement. It MUST emit `Failed(interrupted)`. It MUST NOT silently re-run (B5) |
| Network partition | Heartbeat timeout leads to abandonment (§7.4). Results produced in the partition stay valid evidence for their agreement |
| Result disputed by requester | Signed `DISPUTE` record. For `deterministic` workloads, resolution is by independent re-execution (refereed-delegation style, Beta). Otherwise the dispute is recorded only. **No arbitration authority exists in Alpha** |
| Coordinator compromise | Cannot forge executor statements (no executor key). Can censor or reorder. Equivocation is detectable once transparency logging exists (Beta) |

## 8. Subsystem D: QAI Intelligence Runtime (optional)

**[P]** The trait is `Advisor`. Its methods (`recommend_executor`, `estimate_cost`, `detect_anomaly`, `plan_workflow`) return **Recommendation** objects: typed data with rationale, never actions.

**Hard rules:**
- **No keys.** Advisors hold no signing keys and cannot emit protocol messages.
- **Policy still decides.** Every recommendation is filtered by the deterministic scheduler and re-checked by policy. A recommended executor that fails policy is discarded and logged.
- **Untrusted input.** Advisor inputs (advertisements, workload metadata) are untrusted and may contain prompt injection. Outputs are schema-validated. Free text is never interpreted as instructions.
- **Deterministic fallback.** The baseline scheduler (filter by matching, then rank by declared cost, then lowest load) is always available. Advisor timeout or failure falls back to it silently.
- **Audit.** Each recommendation and the decision taken are recorded in the audit log (NFR-7).
- **Alpha** ships the trait plus the deterministic baseline only. Model-backed advisors are a later, separable plug-in.

## 9. Subsystem E: QAI Quantum Interface

Two separate traits keep **quantum computation** and **quantum communication** apart.

```rust
// Illustrative only. Not an implemented API.
trait QuantumComputeBackend {
    fn describe(&self) -> BackendDescriptor;    // kind: Simulator | Hardware, qubits, native gates,
                                                 // connectivity, noise model?, max_shots, version
    fn validate(&self, c: &Circuit) -> Result<(), Reject>;        // OpenQASM 3 subset
    fn execute(&self, c: &Circuit, shots: u32, seed: Option<[u8;32]>, limits: &Limits)
        -> Result<QuantumResult, ExecError>;   // counts, seed used, backend version, timing
}

trait QuantumCommunicationService {             // NOT IMPLEMENTED in Alpha
    fn describe(&self) -> CommServiceDescriptor;   // e.g. QKD key delivery (ETSI GS QKD 014-like),
                                                    // entanglement generation request (RFC 9340 terms)
}
```

- **Circuit format [S]:** an OpenQASM 3 subset (gates, measurement, classical registers; no pulse-level or timing constructs in Alpha). QAI does not invent a circuit IR.
- **Alpha simulator [P]:**
  - in-tree state-vector simulator, ≤ 20 qubits by configured limit, with a seeded CSPRNG (ChaCha20) for measurement sampling;
  - the seed and simulator version are recorded in the Execution Statement, so results are `seeded-stochastic` and exactly re-executable;
  - correctness is cross-checked in CI against an established reference simulator (e.g. Qiskit Aer) on a fixed circuit corpus, comparing amplitudes and distributions, not seeded samples.
  - *Alternative under evaluation:* an existing Rust simulator crate (e.g. HQS `roqoqo`/`qoqo-quest`) instead of an in-tree one. Choose by correctness evidence and maintenance status (ADR-0007).
- **Mandatory labelling:** `backend.kind` appears in the advertisement, the VEA `conditions` and the Execution Statement. A verifier MUST report a simulated result as simulated.
- **QPU path:** a `Hardware` backend adapter (future) wraps a provider SDK. Its results are `nondeterministic`, and only the claims in §7.6 for that class apply.
- **Hybrid workloads:** a workflow is a DAG of agreements (classical → quantum → classical), each with its own VEA. The DAG is linked by output digest → input digest. No special hybrid protocol is needed. **[H]** (H1).

## 10. QAI Protocol: QXP (QAI Exchange Protocol)

The protocol was renamed from the working name "QNP" to **QXP** on 2026-11-29 (ADR-0015, [ROADMAP](../ROADMAP.md) D1), because "QNP" is an existing quantum network protocol (Kozlowski et al., CoNEXT 2020).

### 10.1 One envelope, many message types

Every protocol message is a `COSE_Sign1` whose payload is an envelope:

```cddl
envelope = {
  1  => [major: uint, minor: uint],  ; protocol version
  2  => [category: uint, type: uint],; message type (registry)
  3  => bstr .size 16,               ; msg-id (random, unique per sender)
  4  => entity-id,                   ; sender
  5  => entity-id,                   ; recipient
  6  => bstr .size 16,               ; session-id
  7  => uint,                        ; seq (strictly increasing per session per direction)
  8  => time,                        ; created
  9  => time,                        ; expires (created + ≤ max-message-lifetime)
  10 => bstr .size 32,               ; session transcript hash (§10.5)
  ? 11 => bstr .size 16,             ; in-reply-to
  12 => any,                         ; body (category-specific, CDDL per RFC)
  ? 13 => [+ int / tstr],            ; crit: extension keys the receiver MUST understand
}
```

COSE protected header carries `alg`, `kid` and content type `application/qai-envelope+cbor` (registration TBD). Unknown keys listed in `crit` → reject. Other unknown keys → ignore.

### 10.2 Message categories (proposed, reduced from the initial list)

| Category | Alpha types | Note |
|---|---|---|
| `IDENTITY` | HELLO, HELLO_ACK, CREDENTIAL, KEY_ROTATION, REVOCATION_NOTICE, GOODBYE | |
| `DISCOVERY` | ADVERTISE, QUERY, QUERY_RESULT | Absorbs CAPABILITY *advertisement* |
| `NEGOTIATION` | OFFER, ACCEPT, REJECT, (COUNTER: Beta) | Absorbs CAPABILITY *grant request* |
| `EXECUTION` | ARTIFACT_GET, ARTIFACT_DATA, RESERVE, START, STATUS/HEARTBEAT, CANCEL | |
| `EVIDENCE` | STATEMENT, BUNDLE_GET, BUNDLE, DISPUTE, ABANDON | |
| `TRUST` | ATTEST_CHALLENGE, ATTEST_EVIDENCE, (TRANSPARENCY_RECEIPT: Beta) | |
| `ERROR` | ERROR | Registry of numeric codes, `retryable` flag, no sensitive detail |
| *(reserved)* `INTELLIGENCE` | none on the wire in Alpha | Advisors are local. Remote advice, if ever needed, is untrusted data |
| *(reserved)* `QUANTUM_SERVICE` | none in Alpha | Reserved for **quantum communication** services. Quantum *compute* jobs are ordinary EXECUTION workloads |

**Review point:** the original brief listed nine categories. Folding CAPABILITY into DISCOVERY/NEGOTIATION and keeping INTELLIGENCE and QUANTUM_SERVICE reserved shrinks the mandatory surface (RQ7) without losing function.

### 10.3 Serialization

- **[S]** CBOR (RFC 8949) using **Core Deterministic Encoding** (§4.2.1): shortest-form integers and lengths, definite lengths only, map keys sorted bytewise lexicographically, no duplicate keys. Aligned with `draft-ietf-cbor-cde`.
- **[P]** QAI profile restrictions:
  - integer map keys for core structures;
  - no floating point in signed core structures (values in fixed-point or integer units);
  - no indefinite-length items;
  - no tags except an explicit allow-list;
  - UTF-8 validated.
- Decoders MUST reject non-canonical encodings, enforce max depth, max container length and max total size **before** allocation, and reject duplicate keys.
- Schemas are written in CDDL (RFC 8610) and published in `spec/cddl/`.

### 10.4 Framing

- On QUIC, each request/response exchange uses one bidirectional stream.
- Frames are `u32 big-endian length ‖ COSE_Sign1 bytes`, with a negotiated `max-frame` (default 1 MiB).
- Large artifacts (models, binaries, inputs) are **content-addressed** and moved by `ARTIFACT_GET/DATA` in chunks on separate streams. The receiver verifies each chunk against a digest manifest, and the final object against its digest. Envelopes carry only digests.

### 10.5 Version negotiation, session binding, downgrade prevention

1. Each side opens with `HELLO{versions: [..], suites: [..], credential, nonce}` and receives `HELLO_ACK` in return.
2. The chosen version is the highest common major.minor. The chosen suite is the most preferred common suite under the receiver's policy.
3. `transcript-hash = SHA-256(both HELLO payloads ‖ chosen params ‖ TLS exporter value)`. The exporter uses label `"EXPORTER-qai-session"`, per RFC 8446 §7.5.
4. Every later envelope carries the transcript hash (field 10). Messages therefore cannot be replayed into another session or connection.
5. **Downgrade:** the signed HELLOs include the *full* offered lists, so stripping options is detected. A per-node *minimum acceptable version/suite* policy refuses weak options outright.
6. **Store-and-forward objects** (VEAs, Statements, Bundles) do **not** depend on session context. They are self-authenticating by design.

### 10.6 Replay prevention

| Layer | Mechanism |
|---|---|
| Message | `msg-id` uniqueness cache per sender for the message lifetime window; `seq` strictly increasing per session direction; `expires` enforced with skew bound |
| Session | Transcript hash binds messages to one channel |
| Agreement | `agreement-id` + `nonce` + validity window; executor persists consumed IDs (B5) |

### 10.7 Limits and timeouts (defaults are proposals; all configurable)

| Item | Default proposal |
|---|---|
| Max frame | 1 MiB |
| Max CBOR nesting depth | 16 |
| Max container length | 4096 |
| Max message lifetime | 120 s |
| Clock skew tolerance | 30 s |
| Handshake timeout | 10 s |
| Request timeout | 30 s |
| Heartbeat interval while Running | 5 s |
| Missed heartbeats before abandonment | 3 |
| Per-peer concurrent sessions | 4 |
| Per-peer request rate | token bucket |
| Execution | from VEA `resource-limits` (wall-time, fuel, memory, shots, qubits, output bytes), enforced by the adapter |

These values are design placeholders, **not** measured or tuned.

### 10.8 Compatibility rules

- Minor versions are additive (new optional keys, new message types). Major versions may break.
- Receivers ignore unknown non-critical keys **in the transport envelope only**. Signed evidence objects are closed per schema version ([ADR-0017](adr/0017-closed-signed-objects.md), Proposed; the original rule was ambiguous for signed objects, see the [CDDL review](../research/reviews/0001-cddl-review.md) C2).
- Message-type and error-code registries live in `spec/registries/`.
- Every wire change ships with test vectors.

## 11. Transport

**Decision [P]: QAI does not need a new transport.**
- QUIC already provides multiplexed streams, TLS 1.3 security, connection migration and congestion control **[S]**.
- QAI's open problems sit in agreement semantics and evidence, not in moving bytes.
- A new transport would add a large attack and maintenance surface with no benefit to the research questions.

**Adapter boundary:** a `Transport` trait (connect/accept/open-bidi-stream/close) with these implementations:
1. `quic` (quinn + rustls; mTLS with raw public keys or self-signed certificates bound to node keys; X25519MLKEM768 preferred);
2. `memory` (deterministic in-process transport for tests and simulation of partitions and loss);
3. future TCP+TLS, WebTransport, or file/store-and-forward for evidence objects.

## 12. Cryptographic profile

| Use | Baseline suite `QAI-S1` | PQ suite `QAI-S2` (optional, provisional) |
|---|---|---|
| Object signatures | Ed25519 (COSE EdDSA) | Ed25519 **and** ML-DSA-65 as two COSE_Sign signatures; both required |
| Long-lived trust anchors | Ed25519 | Optionally SLH-DSA (FIPS 205) for root keys (slow, conservative) |
| Hash | SHA-256 | SHA-256 (SHA-384 for higher-margin profiles under review) |
| Channel KEX | X25519 | X25519MLKEM768 hybrid (rustls) |
| Randomness | OS CSPRNG | OS CSPRNG |

- No custom cryptography.
- Libraries are chosen for maintenance and audit history, e.g. `ed25519-dalek`, `sha2`, `rustls`, `quinn`, `coset` (COSE). `ml-dsa` (RustCrypto) or `aws-lc-rs` for ML-DSA, to be decided by audit status in ADR-0005.
- COSE ML-DSA algorithm identifiers remain provisional until the RFC is published.
- **Why dual signatures rather than PQ-only:** library maturity and standard finality for ML-DSA in COSE are recent. Dual signatures hedge both classical-break and implementation-flaw risks while migration matures. **[P]**

## 13. Storage and observability

- **SQLite** per node (via `rusqlite`): identities, trust anchors, peer cache, advertisements, agreements and state, consumed agreement IDs, statements, bundles, audit log.
- **Audit log:** append-only table. Each row includes `H(prev_row)`, so the log is tamper-evident locally. It is not tamper-proof against a node that controls its own store; anchoring via transparency logs is Beta.
- **OpenTelemetry:** traces and metrics keyed by `agreement-id`. Telemetry MUST NOT contain inputs, outputs, keys or credentials.

## 14. Repository architecture (proposed changes to the initial layout)

```
qai/
├── spec/                          # NEW — language-neutral, normative
│   ├── cddl/                      #   CDDL schemas for all objects and envelope
│   ├── registries/                #   message types, error codes, evidence types
│   └── test-vectors/              #   CBOR hex + expected verifier verdicts (valid + invalid)
├── crates/
│   ├── qai-core/                  # IDs, digests, time, errors, limits
│   ├── qai-codec/                 # NEW — deterministic CBOR + COSE wrappers (fuzzed)
│   ├── qai-identity/
│   ├── qai-policy/                # Cedar or native evaluator (ADR-0008)
│   ├── qai-discovery/
│   ├── qai-protocol/              # envelope, sessions, negotiation semantics (no transport)
│   ├── qai-transport/             # NEW — Transport trait + quic + memory adapters
│   ├── qai-exchange/              # VCX lifecycle, scheduler
│   ├── qai-evidence/              # Execution/Reproduction statements, bundles
│   ├── qai-verifier/              # NEW — offline verifier; MUST NOT depend on transport
│   ├── qai-store/                 # NEW — SQLite persistence, audit log
│   ├── qai-intelligence/          # Advisor trait + deterministic baseline only
│   ├── qai-quantum/               # backend traits, OpenQASM 3 subset parser
│   └── qai-node/                  # NEW — runtime composing subsystems
├── adapters/
│   ├── cpu-wasm/                  # wasmtime, deterministic profile, fuel
│   ├── ai-cpu/                    # deterministic CPU inference (e.g. tract/ONNX)
│   ├── gpu/                       # interface + stub only (Alpha)
│   └── quantum-simulator/
├── tools/qai-cli/
├── examples/
│   ├── minimal-thesis/            # NEW — MTD (two nodes + offline verifier)
│   └── three-node-network/
├── tests/                         # workspace crate `qai-tests`: integration, interop,
│                                  # security, adversarial (unit tests stay in crates)
├── docs/ (+ docs/adr/)
├── rfcs/
└── research/ (literature-review, formal-models, experiments)
```

**Rationale for each change:**

| Change | Why |
|---|---|
| `spec/` | Independent implementability (NFR-2) depends on language-neutral schemas and vectors, not on Rust code |
| `qai-codec` | A small, fuzzed, security-critical crate everything depends on |
| `qai-transport` split from `qai-protocol` | Transport independence (NFR-3) enforced by the dependency graph |
| `qai-verifier` | Offline verification (H2) enforced by the dependency graph |
| `qai-store`, `qai-node` | Keeps library crates free of I/O policy |
| `examples/minimal-thesis` | The smallest falsifiable demonstrator comes before the three-node demo |

## 15. Initial Architecture Decision Records (status *Proposed*, except 0015: *Accepted*)

Each ADR is written out in full in [`docs/adr/`](adr/README.md), with context, alternatives, consequences and the evidence needed before acceptance. The table below is a summary. Terms are defined in [terminology](terminology.md).

| ADR | Decision | Main alternative(s) considered |
|---|---|---|
| 0001 | Record decisions as ADRs; RFCs for protocol changes | Wiki / informal |
| 0002 | Rust workspace, MSRV pinned, `#![forbid(unsafe_code)]` in QAI crates | Go; C++ |
| 0003 | Deterministic CBOR + COSE for all signed objects; hash received bytes | JSON + JWS + JCS; protobuf |
| 0004 | QUIC (quinn+rustls) as first transport behind a trait; no new transport | libp2p; TCP+TLS; custom |
| 0005 | Ed25519 baseline; optional Ed25519+ML-DSA-65 dual signatures; library chosen by audit status | PQ-only; composite single-signature formats |
| 0006 | Wasm (wasmtime) with deterministic configuration (NaN canonicalization, no threads, deterministic relaxed-SIMD, fuel) for CPU workloads | Native processes + containers (non-deterministic, weak isolation) |
| 0007 | OpenQASM 3 subset; seeded state-vector simulator (in-tree vs. existing crate decided by correctness evidence) | Qiskit Aer via Python bridge (breaks single-language reproducibility) |
| 0008 | Cedar for local policy evaluation (pending spike) | Native rule engine; OPA/Rego |
| 0009 | Native COSE-signed capability grants with attenuating delegation | Biscuit (protobuf), UCAN (JWT) |
| 0010 | No blockchain, token or ledger | Ledger-anchored evidence |
| 0011 | SQLite per node | Embedded KV (sled/redb); Postgres |
| 0012 | RATS/EAT vocabulary and formats for attestation | Vendor-specific quote formats only |
| 0013 | SCITT-compatible transparency anchoring (Beta) | Custom Merkle log |
| 0014 | Offline verifier is a separate crate with no network deps | Verifier inside node |
| 0015 | **Accepted 2026-11-29:** rename protocol from "QNP" to **QXP (QAI Exchange Protocol)** (founder decision D1) | Keep QNP with disclaimer; "VCX Protocol" |
| 0016 | Alpha AI inference on CPU with a deterministic runtime; GPU deferred to research track | GPU with signed-claim-only assurance |

## 16. Mapping to the QAI Alpha 0.1 demonstration

| Step | Mechanism | Node(s) |
|---|---|---|
| 1 Start nodes | `qai-node` with config + trust-anchor file | A, B, C |
| 2 Authenticate | QUIC mTLS + HELLO/HELLO_ACK with credentials, transcript binding | All pairs with A |
| 3 Discover | B, C `ADVERTISE`; A `QUERY` | A ← B, C |
| 4 Submit workload | CLI submits Workload Descriptor (Wasm job; ONNX inference job; OpenQASM circuit) | A |
| 5 Generate VEA | A builds VEA, signs `OFFER` | A |
| 6 Validate against policy | A checks own policy; executor checks deny-by-default policy + grant | A, B/C |
| 7 Select node | Deterministic scheduler (optional advisor) by matching + policy | A |
| 8 Execute | `cpu-wasm` / `ai-cpu` on B; `quantum-simulator` on C | B, C |
| 9 Evidence | Execution Statement; bundle assembled by A | B, C → A |
| 10 Verify independently | `qai-cli verify bundle.cbor --anchors anchors.cbor` on an **offline** machine or container | Any |
| 11 Reject unauthorized | Negative scenarios: no grant, expired VEA, substituted workload digest, replayed agreement, wrong backend kind | B, C reject; logged |
| 12 Failure + recovery | Kill B during a Wasm job, then A abandons after missed heartbeats and re-issues with `supersedes` to C (which also advertises `wasm/deterministic-v1`). B on restart emits `Failed(interrupted)` | A, B, C |

## 17. Open questions for critical review

1. ~~**Rename** "QNP". Is QXP acceptable?~~ **Resolved 2026-11-29:** renamed to QXP (ADR-0015). Trademark clearance still open ([limitations §7.3](limitations.md)).
2. Is the **orthogonal claim set** in §7.6 the right abstraction, or should verifiers also output a coarse summary level for usability? There is a risk that a summary level gets misused as a "score".
3. **Policy engine:** Cedar (formal analysis, external dependency) vs. a native minimal evaluator (smaller surface, no analysis tooling).
4. **Grant format:** native COSE grants vs. adopting Biscuit despite the encoding mismatch.
5. **Simulator:** in-tree (auditable, small) vs. existing crate (more features, external maintenance).
6. Should `AUTHORIZED` include re-evaluating the executor's local policy offline? That requires publishing policies, which may be confidential.
7. Is per-node SQLite plus a hash-chained audit log sufficient for Alpha, or should transparency anchoring move earlier?
8. Should the A2A Agent Card mapping be in Alpha (adoption) or Beta (focus)?
