# Known Limitations

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 0 |
| Date | 2026-11-29 |

This document is normative for project communication. README files, talks, papers and release notes **must not** contradict it. When a limitation is lifted, update this file in the same change.

## 0. Implementation status

As of this document's date, **QAI has no implementation.** No code, no tests, no benchmarks, no running network. Every capability described anywhere in the repository is planned unless the [ROADMAP](../ROADMAP.md) marks it as implemented *and* tests for it exist and pass in CI.

## 1. Evidence and verification

1. **A signed Execution Statement is not proof of correct computation.** It proves that the holder of an executor key asserted a result for an agreement. Nothing more.
2. **Remote attestation is conditional.** It relies on the hardware vendor's root of trust and on the absence of exploitable TEE vulnerabilities, of which there is a documented history. It shows *what was measured*, not that outputs are correct.
3. **Re-execution assumes determinism and at least one honest executor.** If all selected executors collude, or are controlled by one adversary (Sybil), redundancy proves nothing.
4. **Nondeterministic workloads cannot be verified by exact re-execution.** That covers most GPU inference. QAI Alpha does not claim any assurance for GPU inference beyond a signed claim, plus attestation where available.
5. **Statistical verification is probabilistic.** It gives confidence bounds under a model, never certainty.
6. **Succinct proofs (zkVM/SNARK/STARK) are not in Alpha.** Where added later, their guarantees depend on the soundness of the proof system and its implementation, and on any trusted setup.
7. **Verification checks the agreed workload, not its intent.** If the workload itself is buggy or malicious, a perfectly verified execution of it is still buggy or malicious.

## 2. Quantum

1. **QAI Alpha performs no quantum communication and is not a quantum network** in the sense of RFC 9340. All networking is classical.
2. **The quantum node in Alpha is a classical simulator.** Results are classical computations of quantum circuit statistics. Every execution statement from a simulator **must** carry `backend.kind = "simulator"`.
3. **Simulation is exponentially expensive.** A state vector needs 2ⁿ complex amplitudes (16 GiB at n = 30 in complex128). Alpha targets small circuits only.
4. **Real QPU results cannot be verified by re-execution.** They are noisy, stochastic and, at advantage scale, not classically simulable. For real hardware, QAI can offer only signed claims, provider attestation (if any), statistical checks, and output checks for problems with efficient classical verifiers.
5. **The quantum-communication interface is a placeholder boundary.** No entanglement distribution, QKD or teleportation is implemented or simulated in Alpha.

## 3. AI

1. **AI recommendations are advisory.** They carry no authority and cannot authorize execution.
2. **AI output quality is not guaranteed or measured in Alpha.** The deterministic scheduler is the reference behavior.
3. **AI components are vulnerable to prompt injection** from workload metadata and advertisements. The architecture contains this by never granting AI components authority. It does not make the AI itself robust.

## 4. Security and trust

1. **No confidentiality of workload data from the executor** unless the executor provides a TEE (conditional, see §1.2). Executors see inputs and outputs.
2. **No Sybil resistance for open membership.** Alpha and Beta assume closed or federated membership with trust-domain-issued identities.
3. **Availability is not guaranteed.** A malicious coordinator or executor can refuse service, delay or drop work. QAI detects and records failures. It cannot force execution.
4. **Trust anchors are configured manually** in Alpha. A compromised trust-domain root compromises every identity it issued.
5. **Clock dependence.** Expiry and replay windows assume loosely synchronized clocks within a configured skew.
6. **Post-quantum signatures are optional and provisional.** The baseline signature algorithm (Ed25519) is not quantum-resistant. PQ suites depend on COSE ML-DSA identifiers, which were not final RFCs at the time of writing, and on library maturity.
7. **Not independently audited.** No security audit has been performed.

## 5. Protocol and interoperability

1. **The protocol name QXP has not been cleared.** It replaced the working name "QNP", which collides with an existing quantum network protocol (Kozlowski et al., CoNEXT 2020). A web search found no protocol named QXP, but no trademark search has been done (§7.3).
2. **Only one implementation is planned.** "Interoperability" is untested until a second, independent implementation exists. Conformance test vectors are the first step, not proof.
3. **Wire formats are unstable** until the first versioned release. No compatibility promise before then.

## 6. Scale and performance

1. **No performance data exists.** Any number quoted before published benchmarks exist is wrong by definition.
2. **Alpha targets a handful of nodes** with static bootstrap discovery. No DHT, gossip or large-scale discovery.
3. **SQLite storage** is per-node and single-writer. It is not a distributed database.

## 7. Legal and governance

1. **Licensing is decided but not yet in force.** Apache-2.0 for code and CC BY 4.0 for specifications were chosen on 2026-11-29 (ROADMAP D3), conditional on legal review. No LICENSE files exist yet. Until they do, the repository grants no license.
2. **Founder-led governance** is a single point of decision-making until the governance model evolves (see GOVERNANCE.md when written).
3. **Trademark clearance** for "QAI" and the final protocol name has not been done.
