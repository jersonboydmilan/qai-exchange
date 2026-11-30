# QAI Terminology

| Field | Value |
|---|---|
| Status | Draft v0.2, Phase 1 |
| Date | 2026-11-29 |
| Normative for | All QAI documents, RFCs, code identifiers and public communication |

This glossary fixes the meaning of terms used across QAI. Where an IETF architecture already defines a term, QAI uses that definition and cites it. It does not redefine it. The definitions below paraphrase the source documents. The sources are authoritative where they differ.

Sources: RATS = RFC 9334; EAT = RFC 9711; SCITT = RFC 9943; QI = RFC 9340; BCP 14 = RFC 2119 / RFC 8174. Full citations are in [`references.bib`](../research/literature-review/references.bib).

## 1. Conventions

| Term | Meaning |
|---|---|
| MUST, SHOULD, MAY, … | As in BCP 14, only when written in capitals |
| **[E] [S] [P] [H] [Q]** | Epistemic labels: established, standard/existing, QAI proposal, hypothesis, open question. Defined in the [prior-art review §0](../research/literature-review/prior-art-review.md#0-method-and-epistemic-labels) |

## 2. Attestation terms (RATS, used verbatim)

| Term | Meaning | Source |
|---|---|---|
| **Attester** | The role that produces Evidence about its own state, e.g. an executor running in a TEE | RATS |
| **Verifier (RATS)** | The role that appraises Evidence, using Endorsements, Reference Values and an Appraisal Policy, and produces Attestation Results | RATS |
| **Relying Party** | The role that uses Attestation Results to make a decision | RATS |
| **Endorser** | The role that vouches for an Attester's hardware or software, typically a manufacturer | RATS |
| **Reference Value Provider** | The role that supplies known-good measurements | RATS |
| **Evidence** | Claims about an Attester's state, produced by the Attester | RATS |
| **Endorsements** | Statements from an Endorser about an Attester's capabilities or integrity | RATS |
| **Reference Values** | Known-good values that Evidence is compared against | RATS |
| **Attestation Results** | The output of a RATS Verifier's appraisal | RATS |
| **Appraisal Policy** | The rules a RATS Verifier applies to Evidence, or a Relying Party applies to Attestation Results | RATS |
| **Passport model / background-check model** | Whether the Attester carries Attestation Results to the Relying Party (passport) or the Relying Party forwards Evidence to a Verifier (background check) | RATS |
| **EAT** | Entity Attestation Token: a CWT/JWT-based format for attestation claims. QAI's carrier for attestation evidence ([ADR-0012](adr/0012-rats-eat-attestation.md)) | EAT |

**Name clash: "Verifier".** RATS uses *Verifier* for attestation appraisal only. QAI uses **QAI Verifier** (below) for the party that evaluates a whole Evidence Bundle. When a QAI Verifier appraises attestation Evidence itself, it is acting in the RATS Verifier role. When it consumes Attestation Results produced elsewhere, it is a RATS Relying Party. Documents MUST say "QAI Verifier" or "RATS Verifier" wherever the meaning could be ambiguous.

## 3. Transparency terms (SCITT, used verbatim)

| Term | Meaning | Source |
|---|---|---|
| **Issuer** | The entity that creates and signs a Signed Statement | SCITT |
| **Signed Statement** | A signed, identifiable assertion by an Issuer about an artifact | SCITT |
| **Transparency Service** | A service that registers Signed Statements in an append-only log and issues Receipts | SCITT |
| **Registration Policy** | The rules a Transparency Service applies before registering a Signed Statement | SCITT |
| **Receipt** | Cryptographic proof that a Signed Statement is included in a Transparency Service's log. **Proves inclusion only, not correctness or execution** | SCITT |
| **Transparent Statement** | A Signed Statement together with one or more Receipts | SCITT |

**Restricted word: "receipt".** In QAI, a bare "receipt" means only a SCITT Receipt. QAI's own record of an execution is an **Execution Statement**. "Execution receipt" MUST NOT be used.

## 4. Quantum terms (RFC 9340 vocabulary)

| Term | Meaning in QAI | Source |
|---|---|---|
| **Quantum internet** | A network that distributes entanglement and quantum states between nodes. **QAI is not one** and MUST NOT be described as one | QI |
| **Quantum communication** | Transfer of quantum states or use of entanglement between parties (e.g. entanglement distribution, QKD). Not implemented in QAI. Reserved for `QuantumCommunicationService` | QI |
| **Quantum computation** | Running a quantum circuit on a backend. In QAI Alpha, always on a simulator | [P] |
| **Backend kind** | `simulator` or `hardware`. Carried in advertisements, VEA conditions and Execution Statements. A simulated result MUST be reported as simulated | [P] |
| **QPU** | Quantum processing unit (real quantum hardware). No QPU adapter exists in Alpha | [S] |
| **Shots** | Number of repeated executions and measurements of a circuit | [S] |

## 5. QAI entities and roles

| Term | Meaning |
|---|---|
| **Trust Domain** | An administrative authority that issues identity credentials and sets policy. Modelled on SPIFFE trust domains |
| **Trust anchor** | A public key a QAI Verifier or node trusts directly, normally a trust-domain issuer key. Configured per party. There is no global root |
| **Trust-anchor set** | The list of trust anchors a party is configured with. Its digest is recorded in every Verification Report ([RFC 0002 §8](../rfcs/0002-node-identity.md#8-trust-anchors-and-trust-domains)) |
| **Identity credential** | A CWT signed by a trust-domain issuer binding an entity ID to a public key (`cnf`). Short-lived. Confers no permission ([RFC 0002 §6](../rfcs/0002-node-identity.md#6-identity-credentials)) |
| **Key ID (`kid`)** | First 16 bytes of the SHA-256 COSE Key Thumbprint (RFC 9679). A lookup hint, never an authenticator |
| **Entity ID** | `qai://<trust-domain>/<kind>/<name>`, mappable one-to-one to a SPIFFE ID |
| **Node** | A running QAI process holding a node key. It may host executors |
| **Agent** | A software principal (for example an AI agent) with its own identity and grants |
| **Provider** | An entity that operates executors |
| **Operator** | A human or organisation responsible for nodes in a domain |
| **Executor** | A capability on a node that runs workloads, implemented by an adapter (e.g. `cpu-wasm`) |
| **Requester** | The party that offers a VEA and wants work done |
| **Coordinator** | A role, not a privileged node: whoever assembles agreements and bundles for a workflow. It holds no keys that let it sign for other parties |
| **QAI Verifier** | Any party that evaluates an Evidence Bundle offline and produces a Verification Report. It need not be a network participant |
| **Advisor** | An optional AI component that returns Recommendations. It holds no keys and has no authority |

## 6. QAI objects

| Term | Meaning |
|---|---|
| **QXP** | QAI Exchange Protocol: the single, versioned QAI wire protocol ([ADR-0015](adr/0015-rename-qnp-to-qxp.md)). Replaces the working name "QNP" |
| **Envelope** | The `COSE_Sign1`-wrapped structure that carries every QXP message |
| **Capability Advertisement** | A node's signed description of its executors and limits. A **claim, not a fact**, and it grants no permission |
| **Capability Grant** | A signed, attenuable statement of authority: who may request which operations on which executor types, under which caveats ([ADR-0009](adr/0009-capability-grants.md)) |
| **Caveat** | A restriction in a grant (limits, validity window, allowed workload digests or types). Delegation can only add caveats |
| **Workload Descriptor** | The content-addressed description of a workload: artifact digests, entrypoint, input digests, workload type, determinism class |
| **VCX** | Verifiable Computational Exchange: the QAI subsystem for agreements and evidence. A research proposal [P] |
| **VEA** | Verifiable Execution Agreement: the agreement binding requester, executor, workload, grants, limits, conditions, validity and required evidence. Signed by both parties over identical bytes |
| **agreement-id** | A random 16-byte identifier inside a VEA. Executed at most once per executor (B5) |
| **agreement-hash** | SHA-256 of the VEA payload bytes exactly as signed |
| **Execution Statement** | The executor's signed assertion of what happened under an agreement: outcome, output digests, environment, usage, optional attestation. **An assertion, not a proof** |
| **Statement core** | The whole Execution Statement payload. Attestation commits to its hash (B4). Attestation evidence travels beside the statement in the bundle |
| **Reproduction Statement** | An Execution Statement from an independent executor under a **sub-agreement**: a VEA whose key 16 (`reproduces`) names the primary agreement-hash. Not a separate object type |
| **Evidence Bundle** | An unsigned container holding everything a QAI Verifier needs. Its contents are individually signed |
| **Verification Report** | A QAI Verifier's output: every assurance claim marked established, not-established, failed or not-applicable, with the assumptions each rests on |
| **ABANDON / DISPUTE** | Signed records that a requester gave up on an agreement, or disputes its result. Neither invalidates the original evidence |
| **supersedes** | A VEA field naming the agreement-hash of a failed or abandoned predecessor |
| **Object digest** | SHA-256 over a signed object's COSE payload bytes exactly as received. Agreement-hash is the object digest of a VEA |
| **Class key** | A namespaced text key `<class>.<name>` (e.g. `wasm.fuel`, `qasm.shots`) for class-specific limits and parameters. Integer keys are reserved for class-neutral core fields |

## 7. Binding rules

| ID | Short meaning |
|---|---|
| **B1** | An Execution Statement is valid only for the agreement-hash it names |
| **B2** | The executor hashes the workload artifact as loaded, and the digest must match the VEA |
| **B3** | Grants referenced by the VEA must cover its requester, executor, workload, operations and limits |
| **B4** | Attestation must commit to the statement core, or it contributes no claim |
| **B5** | Each agreement-id is executed at most once per executor |

Full definitions: [architecture §7.3](architecture.md#73-binding-chain).

## 8. Assurance claims and determinism classes

Claims are an **orthogonal set, not a ladder**. No claim implies another.

| Claim | Short meaning |
|---|---|
| `INTEGRITY` | Objects parse canonically, digests chain, signatures verify under the trust anchors |
| `AUTHORIZED` | The grant chain is valid and covering, the VEA is dual-signed and its validity was respected |
| `CLAIMED-EXECUTION` | A valid Execution Statement is bound to the agreement. Says nothing about correctness |
| `ATTESTED-ENVIRONMENT` | Bound attestation was appraised against reference values. Conditional on vendor trust |
| `REPRODUCED(k, d)` | k executors in d distinct trust domains produced identical output digests for a deterministic workload |
| `OUTPUT-CHECKED(p)` | The output satisfies a predicate p declared in the VEA |
| `STATISTICALLY-CONSISTENT(t, α)` | Test t at significance α does not reject consistency with a reference distribution |
| `PROVEN(sys)` | A succinct proof verified under proof system sys. Future only |

| Determinism class | Meaning |
|---|---|
| `deterministic` | Same inputs give byte-identical outputs on every conforming executor |
| `seeded-stochastic` | Outputs are random but fully determined by a recorded seed |
| `nondeterministic` | Outputs vary between runs even with the same inputs (most GPU inference, real QPUs) |

Full definitions with assumptions: [architecture §7.6](architecture.md#76-evidence-and-assurance-model).

## 9. Lifecycle states

`Offered`, `Accepted`, `Reserved`, `Running`, `Completed`, `Failed`, `Cancelled`, `TimedOut`, `Rejected`, `Expired`. The last six are terminal. **Verification is not a lifecycle state**, because different QAI Verifiers may reach different conclusions under different trust anchors. See [architecture §7.4](architecture.md#74-lifecycle).

## 10. Restricted and avoided words

| Word | Rule |
|---|---|
| **verified** | Only with the specific claim and assumptions, e.g. "`REPRODUCED(2,2)` established, assuming no cross-domain collusion" (RFC 0001 P1) |
| **proven / proof** | Only for `PROVEN(sys)` or a mathematical proof. A signature is not a proof of correct computation |
| **trustless** | Avoid. Name the trust assumptions instead |
| **secure** | Only with the property and threat model meant |
| **receipt** | SCITT Receipt only (§3) |
| **quantum internet / quantum network** | Never for QAI (§4) |
| **contract** | Avoid for VEAs in technical text: it suggests legal enforceability, which a VEA does not have. "Agreement" is preferred |
| **Quantum–AI Internet** | Not used as a tagline or as the expansion of QAI ([ROADMAP](../ROADMAP.md) D2) |
| **QNP** | Only for the old working name or for Kozlowski et al.'s protocol ([ADR-0015](adr/0015-rename-qnp-to-qxp.md)) |
