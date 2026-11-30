# Prior-Art and Standards Review (Phase 0)

| Field | Value |
|---|---|
| Status | Draft v0.1, open for critical review |
| Snapshot date | 2026-11-29 |
| Scope | Everything VCX/QAI would overlap with, so that QAI reuses existing work and claims novelty only where it is warranted |

## 0. Method and epistemic labels

This review was written from the authors' working knowledge of the field. Standards whose status changes over time were checked by web search on 2026-11-29; those items are marked *(verified 2026-11-29)*. Items not marked that way should be re-checked before anyone cites them in a publication. No claim here comes from experiments run by this project. None have been run yet.

Every QAI document uses these labels:

| Label | Meaning |
|---|---|
| **[E] Established** | Settled science or mathematics, e.g. the no-cloning theorem or EUF-CMA security of Ed25519 under standard assumptions |
| **[S] Standard / existing practice** | A published standard, a widely deployed system, or a peer-reviewed technique that already exists |
| **[P] Proposed** | QAI's own architectural proposal. It is a design choice, not a result |
| **[H] Hypothesis** | A claim QAI intends to test. It is unproven |
| **[Q] Open question** | A research question for which QAI has no answer yet |

## 1. Summary of findings

1. **[S]** Almost every *component* of VCX already exists in standardized or well-studied form: identity, capability authorization, remote attestation, signed statements, transparency logs, verifiable computation, matchmaking, SLA negotiation, and contract-net negotiation.
2. **[S]** The *specific composition* is less well covered. No existing standard or system found in this review defines a provider-neutral, blockchain-free agreement-and-evidence object that does all of the following:
   - binds authorization, workload identity, executor identity/attestation and results into one offline-verifiable chain;
   - states, in machine-checkable form, **what the evidence does and does not prove** (its assurance semantics);
   - covers heterogeneous executors whose results can be verified in fundamentally different ways: deterministic CPU, nondeterministic GPU/AI inference, and stochastic quantum sampling.
3. **[P]** The defensible research gap is therefore **narrower than "a new Internet"**. It is: *an interoperable assurance model and evidence format for delegated heterogeneous computation, plus empirical evidence of which assurance levels are achievable, at what cost, for each executor class.*
4. **[S]** QAI does **not** need a new transport. QUIC + TLS 1.3 (with hybrid post-quantum key exchange already available in rustls) covers channel security. Whatever novelty QAI has belongs at the coordination/evidence layer.
5. **Naming collision (verified 2026-11-29).** "QNP — Quantum Network Protocol" is already the name of a quantum-networking data-plane protocol in the peer-reviewed literature (Kozlowski, Dahlberg, Wehner, *Designing a Quantum Network Protocol*, CoNEXT 2020, arXiv:2010.02575). Using "QNP" for a classical coordination protocol would mislead readers in exactly the community QAI wants to engage. **Recommendation: rename before any public release** (see §12). **Decided 2026-11-29: renamed to QXP (QAI Exchange Protocol).**
6. **[S]** Verifying quantum computation is an active research area with known hard limits. A signed Execution Statement from a quantum backend proves almost nothing about the quantum computation itself. QAI must say this plainly.

## 2. Identity and authentication

| Prior art | What it solves | Relevance / reuse decision |
|---|---|---|
| X.509 PKI, TLS 1.3 mutual auth (RFC 8446), raw public keys (RFC 7250) **[S]** | Key-to-name binding and peer authentication on a channel | Reuse at the channel layer. RPK avoids CA dependence for node-to-node links |
| SPIFFE/SPIRE (CNCF) **[S]** | Workload identity, trust domains, short-lived SVIDs, federation between trust domains | **Primary model** for QAI trust domains and short-lived credentials. QAI should be mappable to SPIFFE IDs rather than invent a parallel scheme |
| IETF WIMSE, `draft-ietf-wimse-arch-08` (Informational I-D, July 2026) **[S]** *(verified 2026-11-29)* | Workload identity across multi-system environments: trust domain, workload identifier, identity credentials | Track. QAI's identity model should align with WIMSE terminology |
| W3C DID Core 1.0 and Verifiable Credentials **[S]** | Decentralized identifiers and credential formats | Optional interop target. QAI does not require DIDs (resolution infrastructure adds complexity and frequently assumes ledgers) |
| COSE_Key (RFC 9052), CWT (RFC 8392) **[S]** | CBOR-native key and claims representation | **Reuse** for identity documents and credentials |
| Key rotation and revocation: short-lived certificates, OCSP, CRLs, status lists **[S]** | Credential lifecycle | Reuse the *short-lived credentials + revocation list* pattern. Do not invent a revocation scheme |

**Gap:** none that QAI should claim. Identity is solved. QAI's job is to *profile* it consistently, not to innovate.

## 3. Authorization: capability-based security and policy

| Prior art | What it solves | Relevance |
|---|---|---|
| Capability model: Dennis and Van Horn 1966; object capabilities (Miller, *Robust Composition*, 2006); seL4 **[E/S]** | Authority as unforgeable, attenuable references. Avoids ambient authority | Foundational principle for QAI grants |
| SPKI/SDSI (RFC 2693, 1999) **[S]** | Authorization certificates, delegation chains | Direct conceptual prior art for delegated execution grants |
| Macaroons (Birgisson et al., NDSS 2014) **[S]** | Attenuable bearer tokens with caveats | Prior art for caveat-based attenuation |
| Biscuit (Rust implementation `biscuit-auth`) **[S]** | Public-key attenuable tokens with Datalog policy | **Candidate** for grants. Weakness: protobuf encoding, not CBOR |
| UCAN, ZCAP-LD **[S]** | Decentralized delegation chains | Prior art. Not adopted (JSON/JWT or JSON-LD centric) |
| OAuth 2.0 Rich Authorization Requests (RFC 9396), GNAP (RFC 9635) **[S]** | Fine-grained, structured authorization requests | Prior art for "requested capabilities" structure |
| Cedar (AWS; OOPSLA 2024; Rust; Apache-2.0) **[S]** | Deny-by-default policy language with formal analysis | **Strong candidate** for QAI's deterministic policy engine |
| OPA / Rego **[S]** | General policy engine | Alternative. Less amenable to formal analysis |
| NIST SP 800-207 Zero Trust Architecture **[S]** | Per-request authorization, no implicit network trust | QAI follows these principles |

**Gap:** none in mechanism. Open design work: how a *capability grant* is bound to a specific *execution agreement* so that a grant cannot be replayed onto a substituted workload. Existing tools support this but do not prescribe it for compute delegation.

## 4. Remote attestation and trusted execution

| Prior art | What it solves | Relevance |
|---|---|---|
| IETF RATS Architecture (RFC 9334, 2023) **[S]** | Roles (Attester, Verifier, Relying Party), Evidence vs. Attestation Results, passport/background-check models | **Adopt RATS vocabulary verbatim.** QAI's attestation layer is a RATS profile |
| Entity Attestation Token, RFC 9711 (Proposed Standard, April 2025) **[S]** *(verified 2026-11-29)* | CWT/JWT-based attestation claims, nested submodules | **Reuse** as the attestation-evidence carrier |
| IETF SEAT WG, `draft-fossati-seat-early-attestation-06`, *Using Attestation in TLS and DTLS* (individual I-D, August 2026) **[S]** *(verified 2026-11-29)* | Attestation bound to a (D)TLS 1.3 connection | Track, with caution: `draft-usama-seat-early-attestation-is-broken` argues its key schedule conflicts with TLS 1.3. Do not depend on it until the WG settles |
| TPM 2.0; Intel SGX/TDX; AMD SEV-SNP; Arm CCA; NVIDIA H100/Blackwell confidential computing **[S]** | Hardware roots of trust and measured, isolated execution | Optional executor capabilities. Never required |
| TEE attack literature (Foreshadow, SGAxe, CacheOut, SEV-related fault and side-channel work, among others) **[E]** | Shows that TEE guarantees are conditional | Every QAI attestation claim must be documented as *conditional on vendor trust and the absence of unpatched TEE vulnerabilities* |

**Gap:** none in mechanism. QAI must *bind* attestation evidence to the agreement (nonce = agreement hash) and must *not* overstate it. Attestation shows what software was measured, not that its output is correct.

## 5. Signed statements, provenance, transparency

| Prior art | What it solves | Relevance |
|---|---|---|
| COSE (RFC 9052/9053) **[S]** | CBOR signing and encryption structures | **Reuse** for all signed QAI objects |
| in-toto (Torres-Arias et al., USENIX Security 2019), SLSA **[S]** | Signed supply-chain step attestations and provenance predicates | Strong conceptual prior art: an Execution Statement is structurally similar to an in-toto link/provenance statement for a *runtime* step |
| Sigstore / Rekor (Newman et al., CCS 2022) **[S]** | Keyless signing and a public transparency log | Prior art for anti-equivocation |
| Certificate Transparency (RFC 6962, RFC 9162) **[S]** | Append-only Merkle logs with inclusion and consistency proofs | Mechanism QAI can reuse for receipt logs |
| in-toto SCAI attribute reports, Simple Verification Result (SVR) and test-result predicates; SLSA VSA verified property `SLSA_BUILD_REPRODUCED` **[S]** *(read 2026-11-30, in-toto/attestation commit `50bf017`)* | Signed attribute assertions with conditions and evidence; positive-only verification summaries; pass/warn/fail test results; a verifier's claim that independent platforms reproduced an artifact | **Found by X8.** SCAI fits grants and agreements; `SLSA_BUILD_REPRODUCED` covers the core of `REPRODUCED`; none carries not-established or not-applicable results with assumptions |
| IETF SCITT architecture, **RFC 9943** (Proposed Standard, June 2026; formerly `draft-ietf-scitt-architecture`), with COSE Receipts in RFC 9942 **[S]** *(verified 2026-11-29)* | Signed statements registered on transparency services, receipts of inclusion | **Closest standards overlap with VCX evidence.** QAI evidence bundles should be registrable as SCITT signed statements rather than defining a competing transparency format. Note the terminology clash: SCITT "Receipt" means *proof of log inclusion*, not proof of execution. QAI must not overload the term |

**Gap:** SCITT and in-toto define *how to sign and log statements*. They do not define the semantics of *delegated execution agreements* or *what an execution statement proves*. That semantic layer is QAI's candidate contribution.

## 6. Verifiable and reproducible computation

| Prior art | What it proves | Cost / limitations | Relevance |
|---|---|---|---|
| Interactive proofs / GKR (Goldwasser, Kalai, Rothblum 2008) **[E]** | Correctness of layered arithmetic circuits | Specialized | Theory foundation |
| Non-interactive verifiable computing (Gennaro, Gentry, Parno 2010); QAP/Pinocchio (2013) **[E/S]** | Correctness of circuit evaluation | Prover overhead historically orders of magnitude | Theory foundation |
| STARKs (Ben-Sasson et al. 2018); zkVMs (e.g. RISC Zero, SP1) **[S]** | Correct execution of a committed program on committed input, with no trusted setup (STARKs) | Large prover overhead. Practical only for some workloads. Soundness depends on circuit/VM implementation correctness | Highest assurance tier. **Optional plug-in, not Alpha** |
| zkML (various) **[S]** | Correct inference for a committed model | Very high prover cost for large models | Research track |
| Refereed delegation (Canetti, Riva, Rothblum, CCS 2011); Truebit (2017) **[E/S]** | Correct output if at least one executor is honest; disputes bisected to one step | Needs deterministic execution and a referee | **Directly relevant.** Natural strong tier for deterministic workloads |
| Verde + RepOps (Gensyn, arXiv:2502.19405) **[S]** | Refereed delegation for ML using reproducible operators | Authors report around 60% overhead for 1B-parameter inference on A100 (authors' own evaluation) | Evidence that GPU reproducibility is achievable at a cost |
| TOPLOC (Ong et al., ICML 2025) **[S]** | Probabilistic evidence that a claimed model/config produced the output, tolerant of GPU nondeterminism | Not exact. Security is statistical/heuristic | Evidence that *approximate* inference verification is a real category |
| DiFR / Token-DiFR (Karvonen et al., arXiv:2511.20621, ICML 2026 poster), VeriLLM (2025 preprint) **[S]** | Statistical inference verification despite nondeterminism | Authors' own evaluations | Same category. Shows the field is active and unsettled |
| BOINC redundant computing and validators (Anderson 2004) **[S]** | Agreement among k independent volunteers' results | Assumes non-collusion. Needs result comparison (fuzzy for floating point) | **Direct prior art** for redundancy-based assurance |
| Reproducible builds; deterministic WebAssembly (e.g. Wasmtime NaN canonicalization, fuel metering) **[S]** | Bit-identical outputs across hosts | Constrains workloads (no ambient nondeterminism) | **Key enabler** for QAI's re-execution tier |

**Key point [E]:** a signature over a result proves only that the key holder asserted the result. Correctness needs one of: re-execution under determinism with an honest-party assumption, a succinct proof, an efficiently checkable output (the problem has a fast verifier, as with an NP witness), or trust in a measured environment. QAI's evidence model should make these four routes explicit (see `docs/architecture.md` §7).

## 7. Distributed workflow, resource orchestration, negotiation

| Prior art | What it solves | Relevance |
|---|---|---|
| Contract Net Protocol (Smith, IEEE Trans. Computers, 1980); FIPA ACL / FIPA Contract Net **[S]** | Task announcement, bidding, award between autonomous agents | **Direct prior art** for VCX negotiation. QAI should cite it and not present negotiation as new |
| HTCondor ClassAds matchmaking (Raman, Livny, Solomon, HPDC 1998) **[S]** | Symmetric matching of resource offers and job requirements | **Direct prior art** for QAI discovery and matching |
| OGF WS-Agreement (GFD.107, 2007) and WS-Agreement Negotiation **[S]** | Machine-readable SLA templates, offers and agreements between consumer and provider | **Closest prior art to the "computational contract".** It lacks cryptographic evidence binding and offline-verifiable execution records. That difference is QAI's gap |
| Grid computing (Globus Toolkit, GSI), Globus Compute **[S]** | Federated identity and remote execution across institutions | Prior art for federation (QAI Beta) |
| Kubernetes, Slurm, Ray, Nomad **[S]** | Scheduling within one administrative domain | Not cross-domain. QAI nodes could *wrap* them as executors |
| Bacalhau, Golem, iExec (TEE + Proof-of-Contribution), Akash, Gensyn **[S]** | Decentralized compute markets | Overlap in goals. Most bind to a blockchain or token economy, which QAI explicitly excludes unless a requirement is shown. Their verification approaches (iExec TEEs, Gensyn Verde) are useful references |

**Gap:** WS-Agreement plus Contract Net plus ClassAds together cover negotiation, agreements and matching *semantically*. What they lack is a cryptographic evidence chain and honest assurance semantics. QAI should present itself as *a modern, cryptographically bound successor profile for this class of agreement*, not as a new paradigm.

## 8. Secure multiparty computation and confidentiality

| Prior art | Relevance |
|---|---|
| Yao garbled circuits; GMW (1987); SPDZ-family MPC **[E/S]** | Computation without revealing inputs. Not a QAI goal in Alpha. Possible future workload type |
| FHE (Gentry 2009; CKKS, TFHE) **[E/S]** | Encrypted computation. Very high overhead. Future workload type |

**Position [P]:** QAI Alpha provides **no confidentiality of workload inputs from the executor** unless the executor offers a TEE (with conditional guarantees). This is a documented limitation, not a gap QAI claims to close.

## 9. AI agent communication protocols

| Prior art | What it solves | Relevance |
|---|---|---|
| Model Context Protocol (MCP), JSON-RPC based **[S]** | Agent ↔ tool/context integration | Different layer: tool access, not cross-domain computational agreements. QAI could expose a node as an MCP server for agent clients |
| Agent2Agent (A2A), now under Linux Foundation governance; Agent Cards for discovery **[S]** *(verified 2026-11-29 from secondary sources: A2A v1.0, stable April 2026, signs Agent Cards with detached JWS over RFC 8785-canonicalized JSON; confirm field names against the official spec before mapping)* | Agent ↔ agent task exchange and capability discovery | **Overlap with QAI Discovery and task submission.** A2A is about agent interoperability and has no execution-evidence semantics. QAI capability advertisements should be mappable to/from A2A Agent Cards rather than compete with them |
| FIPA ACL (late 1990s–2000s) **[S]** | Agent communication semantics | Historical prior art |

**Gap:** agent protocols coordinate *who does what*. None that this review found specify *verifiable evidence of what was executed under which authority*. QAI could act as an evidence layer *beneath* A2A/MCP-style coordination. **[H]** That is likely a more adoptable position than a competing agent protocol.

## 10. Quantum networking and quantum computing

| Prior art | Relevance |
|---|---|
| Kimble, *The quantum internet*, Nature 2008; Wehner, Elkouss, Hanson, *Quantum internet: A vision for the road ahead*, Science 2018 **[E/S]** | Define the quantum internet as networks that distribute entanglement and quantum states. This is *quantum communication*, distinct from remote access to quantum computers |
| RFC 9340, *Architectural Principles for a Quantum Internet* (IRTF QIRG, Informational, March 2023); RFC 9583, *Application Scenarios for the Quantum Internet* (June 2024) **[S]** *(verified 2026-11-29)* | Community vocabulary. QAI must use it and must not redefine "quantum internet" |
| Dahlberg et al., link-layer protocol for quantum networks, SIGCOMM 2019; Kozlowski, Dahlberg, Wehner, **QNP**, CoNEXT 2020; Pompili et al., quantum network stack demonstration, npj Quantum Information 8, 121 (2022) **[S]** | An existing quantum network protocol stack, which is the source of the naming collision |
| QNodeOS, Delle Donne et al., Nature 639 (2025) **[S]** *(verified 2026-11-29)* | OS for quantum network nodes, demonstrated on two NV-centre nodes plus a trapped-ion driver. Shows the state of the art is lab-scale |
| NetSquid, SeQUeNCe, SimulaQron, QuNetSim **[S]** | Quantum *network* simulators. Distinct from circuit simulators |
| OpenQASM 3 (Cross et al., ACM TQC 2022); QIR; Qiskit/Aer; Amazon Braket; CUDA-Q **[S]** | Circuit representation and provider SDKs. QAI should use OpenQASM 3 (subset) as its circuit interchange format and not invent one |
| ETSI GS QKD 014 (key-delivery REST API) **[S]** | How QKD-derived keys are handed to applications. Possible future "quantum communication service" adapter |
| No-cloning theorem (Wootters and Zurek 1982); BB84 (1984) **[E]** | Quantum states cannot be copied or "forwarded" like packets. Classical re-execution intuitions do not carry over |
| Blind/verifiable quantum computation: UBQC (Broadbent, Fitzsimons, Kashefi, FOCS 2009); Fitzsimons and Kashefi (2017); classical verification (Mahadev, FOCS 2018) **[E]** | Verifying a remote quantum computation is possible in theory under specific models and is far from practical for today's cloud QPUs |
| Cross-entropy benchmarking (Arute et al., Nature 2019) **[S]** | Statistical evidence of quantum sampling fidelity. Needs classical simulation, so it is infeasible exactly where quantum advantage holds |
| State-vector simulation cost: 2ⁿ complex amplitudes, so 16 GiB at 30 qubits in complex128 **[E]** | Simulator-first QAI is limited to small circuits. Re-execution of simulator jobs is feasible, and is exactly what stops being feasible on real advantage-scale hardware |

**Gap and caution:** QAI is **not** a quantum network in the RFC 9340 sense and should not call itself one. QAI's quantum contribution can only be (a) a provider-neutral *quantum compute service* abstraction with honest evidence semantics, and (b) a forward-compatible interface boundary for future *quantum communication* services. Neither is a quantum-networking result.

## 11. Post-quantum cryptography and transport

| Item | Status | Decision |
|---|---|---|
| FIPS 203 ML-KEM, FIPS 204 ML-DSA, FIPS 205 SLH-DSA (August 2024) **[S]** | Final | Evaluate as described below |
| ML-DSA for JOSE/COSE, `draft-ietf-cose-dilithium` **[S]** *(verified 2026-11-29)* | IESG-approved as Proposed Standard, in RFC Editor processing as of the latest sources found. No RFC number confirmed | Use its COSE algorithm identifiers once final. Until then treat as provisional |
| RustCrypto `ml-dsa` crate 0.1.x (pure Rust, FIPS 204) **[S]** *(verified 2026-11-29)* | Released (0.1.1). **Not independently audited**: its README carries a "never been independently audited" warning | Candidate for the optional PQ suite only. Not acceptable for non-experimental use until audited (ADR-0005) |
| rustls hybrid X25519MLKEM768 **[S]** *(verified 2026-11-29)* | Enabled by default since rustls 0.23.27. Top priority only with `prefer-post-quantum` | **Adopt** for the QUIC channel via quinn+rustls. Gives hybrid PQ confidentiality without QAI-specific crypto |
| QUIC (RFC 9000/9001) **[S]** | Mature | Initial transport adapter |
| CBOR (RFC 8949, §4.2 deterministic encoding); CDDL (RFC 8610); CDE (`draft-ietf-cbor-cde`) and dCBOR (`draft-mcnally-deterministic-cbor`) **[S]** *(verified 2026-11-29: both still Internet-Drafts in sources found)* | RFC 8949 is final. CDE and dCBOR are drafts | Use RFC 8949 core deterministic encoding, aligned with CDE. Validate canonical form on decode |

## 12. Naming review

| Name | Collision / issue | Recommendation |
|---|---|---|
| **QNP** | Existing peer-reviewed quantum network data-plane protocol (Kozlowski et al. 2020), from the same research community QAI references | **Renamed to QXP (QAI Exchange Protocol)**, founder decision D1, 2026-11-29. No protocol named QXP found by web search; `.qxp` is an unrelated QuarkXPress file extension |
| **"Quantum–AI Internet"** | RFC 9340 and the literature use "quantum internet" for entanglement-distribution networks. QAI Alpha has no quantum communication | **Repositioned** (founder decision D2, 2026-11-29). QAI brand kept, tagline "an open computational exchange for classical, AI and quantum services". "Quantum–AI Internet" no longer used. Disclaimer in vision §4 kept |
| **"Receipt"** | Clashes with SCITT "Receipt" (proof of log inclusion) | Use **"Execution Statement"**. Bare "receipt" means a SCITT Receipt only, and "Execution Receipt" is not used ([terminology §3](../../docs/terminology.md#3-transparency-terms-scitt-used-verbatim)) |
| **QAI** | Generic, likely used elsewhere. No conflicting protocol found in this review | Run a trademark search before release (legal task) |

## 13. Consolidated gap statement

**[P]** The strongest defensible research gap is:

> *There is no open, provider-neutral, blockchain-independent specification of an agreement-and-evidence format for delegated computation that (1) cryptographically binds authorization, workload, executor and result; (2) carries explicit, machine-verifiable assurance semantics stating what the evidence proves and under which assumptions; (3) is verifiable offline by third parties without contacting or trusting a coordinator; and (4) applies uniformly across executor classes with different verifiability: deterministic classical, nondeterministic AI/GPU and stochastic quantum. There is also little systematic, reproducible measurement of which assurance level is achievable at what cost for each executor class.*

What is **not** the gap and must not be claimed: new identity, new cryptography, new transport, new negotiation paradigm, new attestation, new transparency log, or quantum networking.

**Narrowed on 2026-11-29** by the [VCX novelty review](../reviews/0002-vcx-novelty-review.md). Two pieces of prior art cover parts of point (2):

- RATS AR4SI (`draft-ietf-rats-ar4si`) already splits a Verifier's appraisal into a **trustworthiness vector**, though only for attesters, not for delegated executions.
- SLSA Verification Summary Attestations already carry a **signed verifier result**, though as a binary policy outcome about artifacts.

The defensible claim is therefore narrower: an evidence-semantics model for *delegated execution* that extends these ideas (per-claim results, mandatory not-established claims with assumptions, applicability by determinism class), plus formal and empirical evaluation. Whether even this is more than a profile of SCITT + in-toto + EAR is to be settled by experiment X8 ([research agenda](../../docs/research-agenda.md)).

**Narrowed again on 2026-11-30** by [experiment X8](../experiments/0002-x8-composition/README.md) (author-run). The answer is no at the level of structure: the MTD bundles can be expressed in in-toto SCAI and SLSA Provenance, EAR (with one appraisal extension) and SCITT. What is missing from those standards is the **rule set**: stock verification detects 2 of 18 attack cases, the VCX rules 17. Two more pieces of prior art apply. SLSA VSA's `SLSA_BUILD_REPRODUCED` already means "two or more independently operated platforms produced identical output". in-toto SCAI already carries attribute assertions with conditions and evidence. The defensible claim is now: **a profile of these standards for delegated execution, whose rule set and claim semantics are specified and evaluated**. It is not a new format.

## 14. References (abridged; full BibTeX in [`references.bib`](references.bib))

- Anderson, D. P. BOINC: A System for Public-Resource Computing and Storage. GRID 2004.
- Arute, F. et al. Quantum supremacy using a programmable superconducting processor. Nature 574 (2019).
- Ben-Sasson, E. et al. Scalable, transparent, and post-quantum secure computational integrity. ePrint 2018/046.
- Birgisson, A. et al. Macaroons. NDSS 2014.
- Broadbent, A., Fitzsimons, J., Kashefi, E. Universal blind quantum computation. FOCS 2009.
- Canetti, R., Riva, B., Rothblum, G. Practical delegation of computation using multiple servers. CCS 2011.
- Cross, A. et al. OpenQASM 3. ACM Transactions on Quantum Computing (2022).
- Dahlberg, A. et al. A link layer protocol for quantum networks. SIGCOMM 2019.
- Delle Donne, C. et al. An operating system for executing applications on quantum network nodes. Nature 639 (2025), doi:10.1038/s41586-025-08704-w.
- Dennis, J., Van Horn, E. Programming semantics for multiprogrammed computations. CACM 1966.
- Gennaro, R., Gentry, C., Parno, B. Non-interactive verifiable computing. CRYPTO 2010.
- Goldwasser, S., Kalai, Y., Rothblum, G. Delegating computation: interactive proofs for muggles. STOC 2008.
- Kimble, H. J. The quantum internet. Nature 453 (2008).
- Kozlowski, W., Dahlberg, A., Wehner, S. Designing a quantum network protocol. CoNEXT 2020, arXiv:2010.02575.
- Mahadev, U. Classical verification of quantum computations. FOCS 2018.
- Miller, M. S. Robust Composition. PhD thesis, Johns Hopkins, 2006.
- Newman, Z., Meyers, J., Torres-Arias, S. Sigstore. CCS 2022.
- NIST FIPS 203, 204, 205 (2024). NIST SP 800-207 (2020).
- Ong et al. TOPLOC. ICML 2025 (PMLR v267), arXiv:2501.16007.
- Open Grid Forum. WS-Agreement, GFD.107 (2007).
- Parno, B. et al. Pinocchio. IEEE S&P 2013.
- Pompili, M. et al. Experimental demonstration of entanglement delivery using a quantum network stack. npj Quantum Information 8, 121 (2022), doi:10.1038/s41534-022-00631-2. (Corrected 2026-11-29; earlier draft said Science.)
- Raman, R., Livny, M., Solomon, M. Matchmaking. HPDC 1998.
- RFCs: 2693, 6962, 7250, 8392, 8446, 8610, 8949, 9000, 9001, 9052, 9053, 9162, 9334, 9340, 9396, 9583, 9635, 9711.
- Smith, R. G. The Contract Net Protocol. IEEE Trans. Computers C-29 (1980).
- Torres-Arias, S. et al. in-toto. USENIX Security 2019.
- Gensyn. Verde: Verification via Refereed Delegation for ML Programs. arXiv:2502.19405.
- Wehner, S., Elkouss, D., Hanson, R. Quantum internet: A vision for the road ahead. Science 362 (2018).
- Wootters, W., Zurek, W. A single quantum cannot be cloned. Nature 299 (1982).
- RFC 9943 (SCITT architecture, June 2026); RFC 9942 (COSE Receipts).
- IETF drafts (status as of 2026-11-29): draft-ietf-wimse-arch-08, draft-fossati-seat-early-attestation, draft-ietf-cose-dilithium, draft-ietf-cbor-cde, draft-mcnally-deterministic-cbor.
