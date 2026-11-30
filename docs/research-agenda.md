# QAI Research Agenda

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 0, open for critical review |
| Date | 2026-11-29 |
| Depends on | [Prior-art review](../research/literature-review/prior-art-review.md) |

No experiment listed here has been run. No measurement in this document is a result. Targets are *falsification thresholds*, not claims.

## 1. Research gap (restated)

**[P]** From the [prior-art review §13](../research/literature-review/prior-art-review.md#13-consolidated-gap-statement):

> No open, provider-neutral, blockchain-independent specification of an agreement-and-evidence format for delegated computation (1) cryptographically binds authorization, workload, executor and result; (2) carries explicit, machine-verifiable assurance semantics; (3) is verifiable offline by third parties without trusting a coordinator; and (4) applies uniformly across deterministic classical, nondeterministic AI/GPU and stochastic quantum executors. There is also little systematic measurement of achievable assurance versus cost per executor class.

## 2. Challenging the novelty of VCX

These are the strongest objections, stated as a hostile reviewer would put them, with an honest response to each.

| # | Objection | Assessment |
|---|---|---|
| N1 | "VCX is WS-Agreement (2007) + COSE + SCITT with a new name." | **Largely true at the mechanism level.** The defensible delta is (a) assurance semantics that are explicit and machine-checkable, (b) binding of grant ↔ agreement ↔ attestation ↔ result in one offline-verifiable bundle, (c) uniform treatment across executor classes, and (d) measured evidence. If (a)–(d) do not survive review, VCX should be published as a **profile** of existing standards, which is still useful, and not as a new mechanism. |
| N2 | "Negotiation is the Contract Net Protocol (1980)." | **True.** QAI must cite it. Negotiation is not claimed as novel. |
| N3 | "Discovery is ClassAds / A2A Agent Cards." | **True.** QAI discovery should interoperate with these, not replace them. |
| N4 | "Execution evidence is in-toto/SLSA provenance at runtime." | **Mostly true for the format.** The open question is the semantics of *runtime* statements and their assurance level. |
| N5 | "Verifiable compute networks already exist (iExec, Gensyn, Truebit, Golem)." | **Partially.** They exist, and are mostly coupled to blockchains/tokens or to one verification method. QAI's differentiator is neutrality across verification methods and independence from any ledger. |
| N6 | "'Quantum–AI Internet' is marketing. Nothing here is quantum networking." | **Correct for Alpha.** See [limitations](limitations.md). The quantum contribution is a compute-service abstraction with honest evidence, plus a future interface boundary. The project dropped "Quantum–AI Internet" as its tagline for this reason ([ROADMAP](../ROADMAP.md) D2). |

**Conclusion [P]:** QAI's novelty claim is limited to the **assurance model, the binding structure, cross-class uniformity, and the empirical evaluation**. Everything else is integration of prior art. **Narrowed 2026-11-30 by [experiment X8](../research/experiments/0002-x8-composition/README.md):** the binding *structure* can be expressed with in-toto/SLSA, EAR and SCITT, so VCX is a profile of those standards. What remains is the **rule set** (binding, applicability and reporting rules), cross-class uniformity and the evaluation. That is acceptable. Integration with rigorous semantics and a reference implementation is how many durable Internet standards started.

## 3. Feasibility challenges

| # | Challenge | Why it is hard | Mitigation / research direction |
|---|---|---|---|
| F1 | **GPU/AI nondeterminism** | Floating-point reduction order, kernel autotuning and batch composition make outputs differ across runs and hardware [S] | Alpha uses deterministic CPU inference. Research: reproducible operators (Verde/RepOps), batch-invariant kernels, statistical verification (TOPLOC, Token-DiFR) **[Q]** |
| F2 | **Quantum result verification** | Exact verification of quantum outputs needs classical simulation (infeasible at scale) or theoretical protocols far from practical [E] | Alpha: seeded simulator, so re-execution is exact. Beyond that: output-checkable problems, statistical tests, labelled weak assurance **[Q]** |
| F3 | **Open-membership Sybil resistance** | Without stake or identity cost, an adversary can spawn many "independent" executors and defeat k-of-n redundancy [E] | Alpha and Beta: closed or federated membership with trust-domain-issued identities. Open membership is a research question **[Q]** |
| F4 | **Collusion** | Redundancy assumes ≥1 honest executor | Executor selection across distinct trust domains; refereed delegation; documented assumption |
| F5 | **Adoption incentive** | Providers gain little from exposing verifiable evidence unless requesters demand it | Map to A2A/MCP/SCITT so adoption is incremental, not all-or-nothing **[H]** |
| F6 | **Overhead** | Signing, attestation, re-execution and logging all cost something | Measure (H6). Make every tier optional per agreement |
| F7 | **Canonical encoding pitfalls** | Hash-based binding breaks if encoders disagree | Sign received bytes. Strict canonical-form validation on decode. Cross-implementation test vectors |
| F8 | **Clock dependence** | Expiry and replay windows depend on time | Bounded skew tolerance, nonces, sequence numbers. Document the assumption |

## 4. Research questions

- **RQ1.** Can one agreement-and-evidence schema bind requester, executor, workload, grant, constraints and results for CPU, AI-inference and quantum-circuit workloads without executor-specific core fields?
- **RQ2.** Can a third party, holding only an evidence bundle and trust anchors, determine the achieved assurance level offline, with no coordinator contact?
- **RQ3.** Which binding structure (hash chain, nonce placement, signature coverage) prevents workload substitution, grant replay and statement transplantation? Can this be shown in a symbolic protocol model?
- **RQ4.** For each executor class, which assurance levels are achievable, and at what measured cost?
- **RQ5.** For stochastic quantum outputs, what statistical evidence lets a verifier detect a tampered or substituted result distribution, with how many shots, at what power?
- **RQ6.** Can an AI orchestration layer improve scheduling while being *provably unable* to cause policy violations, even when its outputs are adversarial?
- **RQ7.** What is the minimal protocol surface (message types, mandatory fields) that independent implementers need to interoperate?
- **RQ8.** Does a compromised coordinator lose the ability to forge, alter or silently drop evidence once agreements are dual-signed and optionally logged in a transparency service?

## 5. Hypotheses

Each hypothesis has a metric, a method and an explicit **falsification criterion**. Thresholds are proposed and open to review.

| ID | Hypothesis **[H]** | Metric | Method | Falsified if | Phase |
|---|---|---|---|---|---|
| **H1** | A single VEA schema covers CPU (Wasm), AI inference and quantum-circuit workloads with **zero** executor-specific *core* fields (class-specific data lives only in typed extension maps) | Count of class-specific core fields; conformance vectors passing per class | Schema design + implement three adapters | Any class needs a core-schema change | 1–3 |
| **H2** | Offline verification is complete for the defined evidence types: the verifier needs only the bundle + trust anchors + (for re-execution) the workload artifact | Verifier network calls during verification; correct verdicts on corpus | Air-gapped verifier run on generated corpus | Any verdict requires contacting a coordinator or executor | 4 |
| **H3** | The binding structure rejects all defined tampering classes (workload substitution, input substitution, output alteration, grant replay, statement transplant, agreement field mutation, signature stripping, algorithm downgrade) | Detection rate per class over the adversarial suite | Mutation-based adversarial tests + symbolic model (Tamarin or ProVerif) | Any class detected below 100% in tests, or an attack trace found in the model | 2–4 |
| **H4** | Deny-by-default policy plus grant↔agreement binding rejects all defined unauthorized-execution scenarios | Rejection rate; false-reject rate on valid corpus | Negative authorization suite; property-based tests | Any unauthorized scenario executes | 3 |
| **H5** | For seeded simulator workloads, independent re-execution yields bit-identical results across machines and OSes | Fraction of byte-identical outputs across ≥3 platforms | Cross-platform CI matrix | Any mismatch not traceable to a declared nondeterminism | 5 |
| **H6** | Protocol and evidence overhead is small relative to workload for non-trivial jobs. "Small" is reported as data, with no target claimed in advance | Bytes per bundle; added latency per lifecycle; CPU time for verify | Benchmarks with published harness and raw data | Not applicable. Reporting hypothesis. Results published either way | 4 |
| **H7** | Adversarial AI recommendations cannot cause any policy violation | Violations under fuzzed/adversarial recommendation streams | Fuzzing harness that replaces the AI with an adversary | Any violation | 3 |
| **H8** | A compromised coordinator cannot forge executor evidence or alter agreed terms undetected. With transparency logging it cannot equivocate undetected | Detection of forgery / alteration / equivocation scenarios | Adversarial coordinator tests; log consistency checks | Any undetected forgery or alteration | 4 (Beta for logging) |
| **H9** | Statistical tests on shot counts detect a substituted output distribution at total-variation distance ≥ ε with stated power, for small circuits | Detection power vs. shots vs. ε | Simulation study | Required shots grow so fast the test is impractical for target circuit sizes. Result reported either way | 5 |

## 6. Formal methods plan

| Model | Tool (proposed) | Properties |
|---|---|---|
| Execution lifecycle state machine | TLA+ (TLC model checker) | Safety: no `Running` without a valid, unexpired, dual-signed agreement; no double execution under one agreement nonce unless redundancy is declared; terminal states are absorbing. Liveness (under fairness): every accepted agreement reaches a terminal state or expires |
| Agreement binding and message authentication | Tamarin Prover or ProVerif | Agreement on terms (injective agreement between requester and executor), non-transplantation of execution statements, replay resistance, downgrade resistance of version/suite negotiation |
| Policy semantics | Cedar's own analysis tooling (if Cedar is adopted) | Deny-by-default; no permit without matching grant |

Models live in `research/formal-models/`. A model only verifies what it encodes. Each model must document its abstractions and known gaps.

## 7. Experiments (planned)

| ID | Experiment | Hypotheses | Artifacts |
|---|---|---|---|
| X1 | Cross-platform determinism of Wasm workloads and seeded quantum simulation | H5 | CI matrix results, raw hashes |
| X2 | Adversarial mutation of evidence bundles | H3 | Mutation corpus, verifier logs |
| X3 | Negative authorization scenarios | H4 | Scenario corpus |
| X4 | Lifecycle and verification overhead benchmarks | H6 | Harness, raw timings, hardware description |
| X5 | Adversarial AI orchestrator | H7 | Fuzzer, violation report |
| X6 | Quantum distribution-substitution detection | H9 | Simulation notebooks, power curves |
| X7 | Coordinator compromise scenarios | H8 | Scenario corpus |
| X8 | **Composition test:** express MTD bundles using only SCITT Signed Statements, in-toto/SLSA predicates and RATS EAR/AR4SI results; list what cannot be expressed or checked ([novelty review §6](../research/reviews/0002-vcx-novelty-review.md#6-test-that-would-settle-novelty)) | Novelty (all) | Gap list; decides whether VCX is a profile or a contribution. **Run 2026-11-30: VCX is a profile.** Structure fits existing standards; stock verification detects 2 of 18 attack cases, the VCX rules 17 ([X8 report](../research/experiments/0002-x8-composition/README.md)) |

**Reporting rules:** publish raw data and harnesses. Report negative results. Never extrapolate beyond the measured configuration. Never report a number that was not measured.

## 8. Smallest demonstrator that tests the central thesis

The full three-node Alpha (see [ROADMAP](../ROADMAP.md)) is *not* the smallest test of the thesis. The **Minimal Thesis Demonstrator (MTD)** is:

1. **Two node processes** (requester, executor) on loopback QUIC, plus a **separate offline verifier CLI** with no network access.
2. **Two workloads.** (a) A deterministic WebAssembly function with fuel limits. (b) A seeded small quantum circuit (≤ 10 qubits, OpenQASM 3 subset) on an in-process state-vector simulator.
3. The full chain: identity → advertisement → grant → dual-signed VEA → policy check → execution → signed Execution Statement → evidence bundle.
4. The offline verifier reports **which assurance properties hold** (signature-bound claim; re-executed and matched), and **explicitly lists what is not established**.
5. The negative suite rejects: unsigned/forged agreement, expired agreement, substituted workload, replayed agreement, tampered output, missing grant.

**Thesis tested:** H1 (partially, two classes), H2, H3, H4, H5. If the MTD cannot produce a bundle that an air-gapped verifier evaluates correctly, the core idea fails and no amount of networking, AI or quantum work rescues it.

## 9. Requirements derived from the research agenda

Functional and non-functional requirements are specified in [architecture §2](architecture.md#2-requirements). Non-goals are in [vision §4](vision.md#4-what-qai-is-not) and [limitations](limitations.md).
