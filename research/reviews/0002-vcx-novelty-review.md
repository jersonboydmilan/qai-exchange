# Review 0002: Critical novelty review of the Verifiable Computational Exchange (VCX)

| Field | Value |
|---|---|
| Date | 2026-11-29 |
| Reviewer | QAI maintainers (author review; **not independent**) |
| Inputs | [Prior-art review](../literature-review/prior-art-review.md), [architecture](../../docs/architecture.md), [`spec/cddl/`](../../spec/cddl/), [formal models](../formal-models/README.md), plus prior art added during this review (§3) |
| Question | After removing everything existing work already does, what is left, and is any of it a genuine technical contribution? |

## 1. Verdict

**VCX is mostly a profile and integration of existing standards. It is not a new paradigm.** Its plausible contribution is narrow: an **evidence-semantics model for delegated execution** (which claims a bundle establishes, under which assumptions, for which determinism class), applied uniformly to CPU, AI and simulated-quantum workloads, together with **formal and empirical evidence** that the binding structure resists the attacks it claims to resist.

**Update 2026-11-30:** [experiment X8](../experiments/0002-x8-composition/README.md) confirms that VCX is a profile at the level of structure (§6). What remains is the rule set and its evaluation.

Even that is weaker than the Phase 0 documents suggested. Two pieces of prior art found during this review cover parts of it (§3): RATS AR4SI trustworthiness vectors and SLSA Verification Summary Attestations.

## 2. Comparison by area

| Area | What existing work solves | What VCX takes from it | What VCX adds | Overlap risk |
|---|---|---|---|---|
| **Remote attestation** (RATS RFC 9334, EAT RFC 9711, AR4SI, EAR) | Evidence about an Attester's state; appraisal into Attestation Results; per-dimension trustworthiness vectors (AR4SI) | Vocabulary, formats, nonce binding | Binding attestation to a specific *agreement and statement* (B4), and reporting attestation as one claim among others rather than as a verdict on correctness | **High** for the claim-vector idea (§3.1). Low for the binding, which is a profile |
| **Capability-based authorization** (Dennis–Van Horn, object capabilities, SPKI/SDSI, Macaroons, Biscuit, UCAN, Cedar) | Attenuable delegated authority; deny-by-default policy; formal policy analysis | Attenuation, audience, caveats, deny-by-default | Binding a grant by digest to one agreement for one workload digest (B3), so a grant cannot be replayed onto a substituted workload | Medium. Mechanism exists; the binding is a usage rule |
| **Verifiable computation** (GKR, Pinocchio, STARKs, zkVMs, refereed delegation, Verde) | Cryptographic or game-theoretic proofs of correct execution | Nothing in Alpha. `PROVEN(sys)` and refereed delegation are future evidence types | A common envelope in which proofs, re-execution and attestation sit side by side as separately reported claims | Low: VCX does not compete on proofs. **VCX gives no correctness guarantee of its own** |
| **Reproducible execution** (reproducible builds, deterministic Wasm, BOINC redundancy, RepOps) | Bit-identical re-execution; redundancy with non-collusion assumptions | Deterministic Wasm profile; k-of-d redundancy | Determinism class declared in the agreement, which decides which claims are applicable; requester-fixed seeds for stochastic workloads (ADR-0021) | Medium. BOINC already does redundancy with validators |
| **Distributed workflow systems** (WS-Agreement, Contract Net, ClassAds, HTCondor, Globus, Bacalhau, Golem, iExec) | Negotiated agreements, matchmaking, remote execution; some decentralized markets with TEEs or proofs | Agreement and negotiation shape; symmetric matching | A cryptographically bound, offline-verifiable evidence chain without a ledger | **High** for negotiation and agreements (WS-Agreement is the closest prior art). VCX's difference is evidence, not agreement |
| **Agent protocols** (MCP, A2A v1.0 with signed Agent Cards, FIPA ACL) | Agent-to-tool and agent-to-agent coordination; signed capability descriptions | Possible mapping of advertisements to A2A Agent Cards | Execution evidence *beneath* agent coordination | Low on evidence; agent protocols do not define execution evidence. **High** on discovery |
| **Provenance and transparency** (in-toto, SLSA provenance and VSA, Sigstore, SCITT RFC 9943) | Signed statements about artifacts and build steps; transparency logs; signed verifier summaries (VSA) | COSE signing; SCITT anchoring (Beta) | Semantics specific to *runtime* delegated execution (agreement, grant, determinism class) | **High** for the statement and report structure (§3.2) |

## 3. Prior art added by this review

### 3.1 RATS AR4SI and EAR

`draft-ietf-rats-ar4si` (Internet-Draft, -10, May 2026) defines Attestation Results with a **trustworthiness vector**: a Verifier's appraisal split into separate dimensions, each with its own result category. `draft-ietf-rats-ear` (-04, May 2026) carries these results as an EAT. This is structurally close to VCX's orthogonal claim set.

**Difference:** AR4SI appraises an *Attester's trustworthiness*, not *what a delegated execution established*. It has no notion of agreements, grants, re-execution, output checks or determinism classes, and no mandatory list of *not-established* claims with assumptions.

**Consequence:** VCX's claim set should be presented as an extension of the AR4SI idea to delegated execution, citing it, not as an independent invention. Option to evaluate: express VCX Verification Reports as an AR4SI/EAR profile.

### 3.2 SLSA Verification Summary Attestation (VSA)

A VSA (`https://slsa.dev/verification_summary/v1`) is a signed statement that a verifier evaluated artifacts against a policy, with a PASSED/FAILED result. This is structurally close to a VCX Verification Report.

**Difference:** a VSA records a binary policy outcome about software artifacts. A VCX report records a per-claim outcome about one execution, including claims explicitly not established and their assumptions (INV-6).

**Consequence:** cite VSA. Evaluate whether a Verification Report can be carried as an in-toto predicate for interoperability with supply-chain tooling.

## 4. The five-way distinction

| Category | Items |
|---|---|
| **What existing standards already solve** | Identity (SPIFFE, CWT, COSE_Key, RFC 9679 thumbprints); channel security (TLS 1.3, QUIC, hybrid PQ key exchange); signing and encoding (COSE, CBOR, CDDL); attestation (RATS, EAT, AR4SI, EAR); transparency (SCITT RFC 9943, CT); authorization mechanisms (capabilities, Cedar); negotiation (Contract Net, WS-Agreement); matchmaking (ClassAds); circuit format (OpenQASM 3); PQ algorithms (FIPS 203–205) |
| **What QAI integrates** | One profile that uses all of the above together: COSE-signed grants, agreements and statements in deterministic CBOR; RATS attestation bound to statements; SCITT anchoring later; QUIC transport; Wasm and seeded-simulator executors |
| **What QAI proposes to improve** | (a) **Binding**: grant → agreement → loaded workload digest → statement → attestation nonce (B1–B5) as one checked chain. (b) **Honest reporting**: every verification lists established, not-established, failed and not-applicable claims with assumptions. (c) **Offline verification enforced by construction** (verifier crate with no network dependencies). (d) **Cross-class uniformity**, including mandatory simulator labelling. (e) **Specific design rules** found by modelling: no state for unauthenticated offers (ADR-0018), consumed-id retention (ADR-0024), requester-fixed seeds (ADR-0021) |
| **What remains an unproven research hypothesis** | H1 (one schema for three classes; holds on paper only), H2 (offline verifier evaluates correctly), H3 (all tampering classes rejected; partly modelled, not implemented), H5 (seeded simulator byte-identical across platforms), H6 (overheads acceptable; nothing measured), H7 (adversarial advisor contained), H8 (coordinator compromise detected), H9 (quantum simulation study). Also: that anyone wants this enough to adopt it |
| **What could qualify as a genuinely new technical contribution** | Only if the hypotheses survive and the comparisons in §3 hold up: (1) an **evidence-semantics model for delegated execution** that extends trustworthiness-vector ideas (AR4SI) from attesters to executions, with applicability determined by determinism class; (2) **machine-checked lifecycle and binding properties** under an explicit adversary (TLA+ now, symbolic model planned); (3) a **measured** comparison of evidence types (re-execution, attestation, statistical checks) across CPU, AI and quantum-simulator workloads under one format. Items (2) and (3) are contributions of *evaluation*, not invention |

## 5. Objections a hostile reviewer would raise

| Objection | Current answer | Strength of answer |
|---|---|---|
| "This is in-toto/SLSA plus RATS plus SCITT with a new name." | Largely true for mechanisms. The claim is limited to semantics for runtime delegated execution and their evaluation | **Weak to moderate** until a composition of those standards is shown to be unable to express VCX bundles |
| "A signed statement proves nothing about correctness." | Agreed and built in: `CLAIMED-EXECUTION` explicitly does not establish execution. The model check `ClaimIsProof` is *expected* to fail with a malicious executor | Strong |
| "Re-execution needs non-collusion, which you cannot ensure." | Agreed (TA-4, TA-8). Closed or federated membership only | Strong as honesty; weak as a guarantee |
| "The quantum part is a simulator wrapper." | Agreed. The quantum contribution is a compute-service abstraction with honest labelling, nothing more | Strong as honesty |
| "Nobody has measured anything." | Correct. No overheads, no implementations | **Not answered yet** |

## 6. Test that would settle novelty

**Composition test (proposed experiment X8):** encode the MTD bundles (two nodes, Wasm job, seeded circuit) using only SCITT Signed Statements, in-toto/SLSA predicates and EAR/AR4SI results, with no QAI-specific structures. Then list what cannot be expressed or checked.

- If nothing material is missing, VCX should be repositioned as **a profile of those standards** for delegated execution. That would still be useful, but not novel.
- If binding rules B1–B5, determinism-class applicability or not-established reporting cannot be expressed, those gaps are the contribution.

This experiment should run before any claim of novelty appears in a paper or public README.

**Result (2026-11-30, author-run, not independent):** [experiment X8](../experiments/0002-x8-composition/README.md). **Nothing material is missing at the level of structure, so VCX is a profile.**

- **Structure:** every MTD object fits an existing envelope and predicate (SCAI, SLSA Provenance, EAR, SCITT). Every binding and applicability rule can be expressed through extension points and checked over the composed bundle.
- **Rules:** stock verification detects 2 of 18 attack cases, while the VCX rules detect 17. Neither detects a malicious executor's signed claim for an unrun job, which reproduces `ClaimIsProof`.
- **Per-claim reporting:** this is the only structural gap. VSA, SVR and test-result lose statuses and all assumptions. An EAR appraisal extension carries all eight claims with their assumptions, with two semantic stretches.
- **New prior art:** VSA's `SLSA_BUILD_REPRODUCED` and in-toto SCAI.

The remaining candidate contribution is the rule set and its evaluation, not a format or mechanism. The representation choice is open ([ADR-0026](../../docs/adr/0026-vcx-as-profile.md)).

## 7. Recommendation

1. Rewrite the gap statement ([prior-art review §13](../literature-review/prior-art-review.md#13-consolidated-gap-statement)) to cite AR4SI and SLSA VSA and to narrow the claim to evidence semantics plus evaluation.
2. Add experiment X8 to the research agenda before Phase 2.
3. Keep "VCX" as a working name for the profile, not as a claimed invention.
4. (Added 2026-11-30, after X8.) Describe VCX publicly as a profile of in-toto/SLSA, RATS EAR/AR4SI and SCITT; cite SCAI and VSA `SLSA_BUILD_REPRODUCED`.
