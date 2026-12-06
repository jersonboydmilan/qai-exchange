# QAI Vision

**QAI: an open computational exchange for classical, AI and quantum services.**

> **Connect. Trust. Compute. Verify.**

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 0, open for critical review |
| Date | 2026-11-29 |
| Implementation status | **Nothing is implemented.** Everything in this document describes intent. |

Epistemic labels ([E] established, [S] standard/existing, [P] proposed, [H] hypothesis, [Q] open question) are defined in [`research/literature-review/prior-art-review.md`](../research/literature-review/prior-art-review.md#0-method-and-epistemic-labels).

## 1. One-paragraph summary

QAI is an open-source research and engineering project. It asks whether **independently operated computational entities** (machines, AI agents, classical compute providers and quantum computing services) can delegate work to one another under **machine-readable, cryptographically bound agreements** and produce **evidence that a third party can verify offline**, with no single operator that everyone must trust. Its central proposal is the **Verifiable Computational Exchange (VCX)** and its core object, the **Verifiable Execution Agreement (VEA)**. Both are research proposals. Neither is a standard or an established invention.

## 2. The problem

**[S]** Delegated computation today is trusted mostly *by contract and reputation*. A requester sends work to a cloud, GPU provider, inference API or QPU service. What comes back is a result and, at best, a log entry or invoice. These records are:

- **provider-specific.** No common format exists, so evidence from provider A means nothing to a verifier who only trusts provider B;
- **not bound to authorization.** Nothing ties "who was allowed to run what, under which limits" to "what was actually run";
- **regularly overstated.** "Signed", "attested", "verified" and "proven" get used as if they meant the same thing. They do not (see §5);
- **brittle across chains of delegation.** When an AI agent submits work to a GPU provider, which calls a quantum service, no portable chain of evidence survives across those boundaries.

**[S]** Each building block needed to fix this already exists: workload identity (SPIFFE, WIMSE), capability authorization (SPKI, Macaroons, Biscuit, Cedar), remote attestation (RATS, EAT), signed statements and transparency (COSE, in-toto, SCITT), verifiable computation (refereed delegation, SNARK/STARK zkVMs) and agreement negotiation (Contract Net, WS-Agreement). See the [prior-art review](../research/literature-review/prior-art-review.md).

**[P]** What is missing is a **composition**: one interoperable, provider-neutral agreement-and-evidence model with **honest, machine-checkable assurance semantics** that works across executors with very different verifiability. Deterministic CPU code can be re-executed. GPU inference is often nondeterministic. Quantum sampling is inherently stochastic.

## 3. What QAI is trying to become

| Stage | Capability | Status |
|---|---|---|
| **QAI Alpha** | Authenticated computational exchange between a few nodes: identity, discovery, agreement, policy-checked execution, signed evidence, independent offline verification, simulated quantum backend | **[P]** Planned |
| **QAI Beta** | Multi-provider federation across trust domains, transparency-log anchoring, stronger assurance tiers (redundant re-execution, refereed delegation, TEE attestation) | **[P]** Planned |
| **QAI Research Network** | Independently operated nodes; hybrid classical/AI/quantum workflows; real QPU adapters; experimental interfaces to *quantum communication* services as they mature | **[P]/[Q]** Aspirational |

Long-term ambition **[P]**: an open computational Internet architecture where independently operated intelligent systems cooperate through verifiable agreements, interoperable protocols and enforceable trust boundaries.

## 4. What QAI is *not*

- **Not a quantum network.** **[S]** In the literature (RFC 9340; Wehner et al., Science 2018), a quantum internet distributes entanglement and quantum states. QAI Alpha uses classical networking only and a **simulated** quantum computer. QAI provides an *interface boundary* where future quantum communication services could plug in. It does not provide quantum networking.
- **Not a replacement for physical infrastructure.** Software cannot replace fibre, radio or routers. *Amended 2026-12-03 (founder decision D7, [ADR-0027](adr/0027-offline-capable-overlay.md)):* QAI now does build a network layer, the **QXP overlay**. It is a self-addressed, end-to-end encrypted overlay that runs over the internet or without it: on a LAN with no upstream, or over a direct link. It removes the dependence on ISPs, DNS, certificate authorities and central servers, not on physical links. The earlier statement "not a new transport" is withdrawn.
- **Not new cryptography.** QAI uses standardized, maintained algorithms and libraries only.
- **Not a blockchain, token or marketplace.** None is needed for the core thesis. One would be considered only if a demonstrated requirement appeared, such as an open-membership incentive problem that cannot be solved otherwise.
- **Not an AI wrapper.** AI orchestration is optional and advisory. The network must work with it switched off.
- **Not a proof of correct computation by default.** A signed execution statement proves who *claimed* what. Stronger properties need stronger mechanisms (§5).

## 5. The honesty principle for evidence

QAI's most important design commitment is that **evidence claims never exceed what the mechanism establishes**.

| Evidence | What it can establish (under stated assumptions) | What it cannot establish |
|---|---|---|
| Signed execution statement | The holder of executor key K asserted output O for agreement A | That execution happened, that it was correct, or that it ran on the claimed hardware |
| + Remote attestation (TEE) | Measured software M ran in a genuine TEE of vendor V, bound to A. Conditional on vendor trust and no exploitable TEE flaw | That M is bug-free or that its output is semantically correct |
| + Independent re-execution (deterministic workload) | k independent executors produced identical O. Correct if at least one is honest *and* execution is deterministic | Correctness if all k collude, or if the workload is nondeterministic |
| + Efficiently checkable output | O satisfies a cheap verifier predicate, e.g. p·q = N | Anything about *how* O was produced |
| + Statistical consistency (stochastic workloads) | O is consistent with the claimed distribution within stated confidence | Exact correctness of any single run |
| + Succinct proof (zkVM/SNARK/STARK) | Program P on input I yields O, under cryptographic assumptions and proof-system correctness | Side properties outside the proven statement |

## 6. Who QAI is for

- **Researchers** in distributed systems, security and quantum computing who need an open, reproducible testbed for delegated-computation assurance.
- **Developers** building multi-provider workflows (agents → GPU → QPU) who want portable, verifiable records instead of vendor-specific logs.
- **Providers** who want to offer verifiable execution without joining a proprietary ecosystem.
- **Standards participants** (IETF RATS/SCITT/WIMSE/SEAT, IRTF QIRG) who may find a concrete profile useful as input.

## 7. Distinguishing what is known from what is proposed

| Category | Examples in QAI |
|---|---|
| **Established science [E]** | Signature unforgeability under standard assumptions; no-cloning; exponential cost of classical state-vector simulation; impossibility of verifying arbitrary results from a signature alone |
| **Existing standards [S]** | CBOR, COSE, CWT, EAT, RATS, QUIC, TLS 1.3, FIPS 203/204/205, OpenQASM 3, SPIFFE |
| **Proposed architecture [P]** | VCX, VEA, the evidence/assurance taxonomy, the protocol envelope, the five subsystems |
| **Unproven hypotheses [H]** | That one evidence model covers CPU, AI and quantum executors; that offline verification is practical; that overhead is acceptable. See [research agenda](research-agenda.md) |
| **New research questions [Q]** | Practical assurance for nondeterministic GPU inference; verification of quantum results beyond classical simulability; Sybil resistance without tokens |

## 8. A note on naming

The protocol family was provisionally named **QNP (Quantum Network Protocol)**. That name **already belongs to a peer-reviewed quantum-networking protocol** (Kozlowski, Dahlberg, Wehner, CoNEXT 2020). The protocol was therefore **renamed QXP (QAI Exchange Protocol)** on 2026-11-29 (founder decision D1 in [`ROADMAP.md`](../ROADMAP.md)). A web search on that date found no existing protocol named QXP. `.qxp` is the QuarkXPress file extension, which is an unrelated domain. Trademark clearance has not been done.

**Positioning (founder decision D2, 2026-11-29).** The project keeps the name **QAI**. Its tagline is "an open computational exchange for classical, AI and quantum services". The phrase "Quantum–AI Internet" is not used as a tagline or as the expansion of QAI. In RFC 9340 and the research literature, "quantum internet" means a network that distributes entanglement, which QAI is not (§4). QAI is used as a name, and project materials do not expand its letters.

## 9. Related documents

- [Research agenda](research-agenda.md): gap, hypotheses, experiments
- [Architecture](architecture.md): subsystems, objects, lifecycle, protocol
- [Threat model](threat-model.md)
- [Limitations](limitations.md)
- [RFC 0001: Design principles](../rfcs/0001-design-principles.md)
- [Roadmap](../ROADMAP.md)
- [Terminology](terminology.md)
- [Architecture Decision Records](adr/README.md)
