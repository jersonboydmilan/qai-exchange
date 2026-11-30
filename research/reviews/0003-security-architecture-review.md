# Review 0003: Security architecture, evidence claims and trust assumptions

| Field | Value |
|---|---|
| Date | 2026-11-29 |
| Reviewer | QAI maintainers (author review; **not independent**) |
| Scope | [Threat model v0.2](../../docs/threat-model.md), [architecture §7](../../docs/architecture.md#7-subsystem-c-verifiable-computational-exchange-vcx), [RFC 0002](../../rfcs/0002-node-identity.md), [ADRs](../../docs/adr/README.md), all project documents for wording |

## 1. Central question: is a signed statement ever presented as proof of correct computation?

### 1.1 Wording audit (executed)

Every Markdown file in the repository was searched for *receipt*, *proof/prove/proven*, *trustless* and *guarantee*, and each hit was read in context.

| Result | Detail |
|---|---|
| **No document presents a signed statement, receipt or attestation as proof of correct computation** | Every hit is a negation ("proves only…", "redundancy proves nothing", "never a guarantee"), a reference to succinct proof systems (`PROVEN(sys)`), or a SCITT inclusion receipt |
| "Execution receipt" | No longer used anywhere ([terminology §3](../../docs/terminology.md#3-transparency-terms-scitt-used-verbatim)). Two earlier uses in the prior-art review and research agenda were replaced during Phase 0 |
| Normative rule | RFC 0001 P1.3 forbids describing a signed record as proof of correct computation |

### 1.2 Formal check (see the [formal-models README](../formal-models/README.md) for the run)

`vcx.tla` defines `ClaimIsProof`: "every statement the verifier accepts as a completed execution corresponds to an actual start". It is **expected to be violated** when one executor is malicious: that executor signs a "completed" statement for its own agreement without running anything, and the verifier's `CLAIMED-EXECUTION` rule accepts it, as designed. With all executors honest, the property is expected to hold.

The architecture's position, stated precisely:

| A verifier can establish | It cannot establish, from a signature alone |
|---|---|
| The agreed executor's key signed a statement bound to this agreement and this loaded workload digest (`CLAIMED-EXECUTION`) | That execution happened, or that the output is correct |
| Under TA-4, k statements from d trust domains agree (`REPRODUCED`) | Correctness if all of them collude, or if the workload itself is wrong |
| A bound attestation was appraised (`ATTESTED-ENVIRONMENT`) | Output correctness; absence of TEE flaws (TA-5) |
| A declared predicate holds on the output (`OUTPUT-CHECKED`) | How the output was produced |

## 2. Trust assumptions inventory

TA-1 to TA-8 are in the [threat model](../../docs/threat-model.md#4-trust-assumptions-explicit). This review adds three that the Phase 0 and Phase 1 work rely on but did not list:

| ID | Assumption | Relied on by | Consequence if violated |
|---|---|---|---|
| TA-9 | Signing times stated by signers are honest, unless anchored in a transparency log | Credential evaluation at claimed time (ADR-0022) | Backdated objects from a compromised key are accepted (T32) |
| TA-10 | Executors persist the consumed-id and Running transition atomically and durably | B5, ADR-0011, ADR-0024 | Duplicate execution after a crash |
| TA-11 | Decoders enforce canonical CBOR and reject duplicate keys | Byte-exact hashing (ADR-0003) | Different parties compute different digests; a duplicate key resolved two ways yields two meanings |

## 3. Findings

| ID | Sev. | Finding | Status |
|---|---|---|---|
| R1 | High | Canonical encoding cannot be enforced by schema validation (measured) | Decoder duty; negative vectors added ([CDDL review](0001-cddl-review.md) C1) |
| R2 | High | Unknown keys in signed objects: closed vs. ignored was ambiguous | ADR-0017 (Proposed) |
| R3 | High | Agreement-ID squatting via forged offers | Found by modelling; ADR-0018 (Proposed); modelled |
| R4 | High | Backdating with a compromised key is undetected in Alpha | Documented (T32, ADR-0022); Beta mitigation only |
| R5 | Medium | Absent limits could mean "unlimited" | ADR-0019 (Proposed) |
| R6 | Medium | Seed grinding by executors | Fixed in schema (ADR-0021) |
| R7 | Medium | Node key reuse across TLS and COSE rests on an unchecked argument | ADR-0023 (pending symbolic model) |
| R8 | Medium | Candidate ML-DSA library is unaudited | Experimental use only (ADR-0005) |
| R9 | Medium | Channel-bound attestation draft (SEAT) is contested | Do not depend on it ([prior-art review §4](../literature-review/prior-art-review.md#4-remote-attestation-and-trusted-execution)) |
| R10 | Medium | A compromised coordinator can censor, delay or reorder; equivocation is undetected without transparency logs | Documented (T20, H8); Beta |
| R11 | Low | Verification Reports may be unsigned | An unsigned report is a local result only; to be stated in RFC 0006 |

## 4. What the security architecture gets right

- The **five separations** (identity, authentication, authorization, attestation, execution verification) are kept apart in every document checked.
- **Fail-closed** behaviour (INV-8) is stated consistently.
- **AI has no authority** (INV-4). The architecture contains this by never giving AI components keys.
- **Quantum honesty**: simulator labelling is a core field, so it cannot be dropped silently (INV-7, H1 desk-check).

## 5. What is not reviewed

- Implementation: none exists.
- Cryptographic protocol analysis: planned (Phase 2 symbolic model).
- Side channels, physical attacks and supply-chain security: out of scope or deferred, as listed in the threat model.
- An independent security review. Everything here is self-review.
