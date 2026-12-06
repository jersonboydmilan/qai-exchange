# QAI Roadmap

| Field | Value |
|---|---|
| Status | Draft v0.1 |
| Date | 2026-11-29 |
| Current phase | **Phase 0 (Research and Validation), extended with a formal and architectural review.** Phase 1 is **not approved**. Formal artifacts drafted early are used as Phase 0 review inputs. See the [Phase 0 acceptance report](docs/phase-0-acceptance-report.md) |
| Implemented capabilities | **QXP overlay prototype 0.1.0** ([ADR-0027](docs/adr/0027-offline-capable-overlay.md)): self-addressed, end-to-end encrypted overlay network with messaging, static sites, a browser gateway, serial and radio links, large files and signed names, and remote jobs with signed receipts (not VCX). VCX: none |

No calendar dates are given. Phases are gated by **acceptance criteria**, not time. A phase is complete only when every criterion is met and checked by someone other than its author. Phases are not skipped to produce code sooner.

## Status legend

| Mark | Meaning |
|---|---|
| ⬜ | Not started |
| 🟨 | In progress / drafted |
| 🟦 | In review |
| ✅ | Accepted (criteria met, reviewed) |

## Quality gates (apply to every phase)

Each phase MUST produce:

1. Defined objectives.
2. ADRs for its decisions.
3. Artifacts.
4. Automated tests where applicable.
5. Security considerations.
6. Known limitations.
7. Acceptance criteria.
8. Updated documentation.

From Phase 3 on, CI MUST run:

- `cargo fmt --check`, `cargo clippy -D warnings`;
- unit, integration and conformance tests (spec test vectors);
- negative-authorization and adversarial suites;
- `cargo-audit` and `cargo-deny` (licenses, advisories, banned deps including network deps in `qai-verifier`);
- fuzzing smoke runs for `qai-codec`;
- a reproducible-build check (two builds, identical hashes, for release artifacts).

**Reporting rules:** a test is "passing" only if CI executed it. No performance figure is published without harness and raw data.

---

## Track O: QXP overlay network 🟨 (prototype running)

**Objective:** a network people can use with or without the internet. Addresses come from keys, all content is end-to-end encrypted, routing is learned rather than assigned, and the network works on a LAN with no upstream. Decided by D7 ([ADR-0027](docs/adr/0027-offline-capable-overlay.md)). This track is **not** gated on Phase 0. The VCX phases below keep their gates.

| Milestone | Status |
|---|---|
| O1. Identity, key-derived addresses, encrypted links with identity bound to the handshake ([ADR-0028](docs/adr/0028-overlay-link-security-and-abuse-limits.md)) | ✅ implemented, unit and adversarial tests |
| O2. Signed flooded announces, distance-vector routing, route repair on link loss | ✅ implemented, integration-tested (multi-hop, ring dedup, failover) |
| O3. End-to-end encryption (X25519, HKDF-SHA256, ChaCha20-Poly1305) with sender signatures | ✅ implemented, tamper and spoofing tests |
| O4. Store-and-forward queue | ✅ in memory; tested with recipient offline and back |
| O5. Messaging with delivery receipts; static sites; local browser gateway and CLI | ✅ implemented, tested, smoke-run with 3 processes |
| O6. LAN discovery (UDP broadcast and multicast) | 🟨 per-interface beacons work with no default route; verified between Linux hosts on isolated virtual LANs ([O7 report](research/experiments/0003-o7-lan-field-test/README.md)). Not yet seen on real Wi-Fi, macOS-to-macOS or Windows |
| O7. Two-machine test on a LAN with no upstream, recorded | 🟨 `qxp fieldtest` built. Virtual runs recorded ([report](research/experiments/0003-o7-lan-field-test/README.md)): 2 hosts on one LAN and 3 hosts on two segments, no internet, discovery only, all checks pass after one fix. **Physical two-machine run still to do** |
| O8. CI (fmt, clippy, tests, `cargo audit`) and reproducible release binaries | 🟨 CI on Linux, macOS, Windows. Release workflow for 5 targets: each binary is built twice at different paths and must be byte-identical; `SHA256SUMS` and a signed build-provenance attestation go with each release. On CI, all 5 targets came out identical when built twice at different paths. Draft release `qxp-v0.1.0` created with signed provenance. A rebuild of the macOS binaries on another Mac with a newer Xcode did **not** match, so each release now lists its tools (`buildinfo-*.txt`). Still to do: publish a release (a maintainer's decision), and rebuild one on another machine with matching tools |
| O9. Persistent queue; delivery retry and expiry on the sender side | ✅ relay queue (`queue.bin`) and outbox (`outbox.json`) survive restarts; undelivered messages retried in rounds (backoff to 30 min, immediately when a route appears) until delivered or expired (7 days); `qxp outbox` shows the state. Tested on loopback (`tests/persistence.rs`) |
| O10. Link encryption, abuse limits, contacts-only; authenticated route metrics (blackhole resistance) | ✅ implemented and tested on loopback ([ADR-0028](docs/adr/0028-overlay-link-security-and-abuse-limits.md), [ADR-0029](docs/adr/0029-blackhole-resistant-routing.md), [threat model](docs/overlay-threat-model.md)); not measured on a real network |
| O11. Non-IP links: serial, LoRa, Bluetooth (for robots, drones and sensors without IP) | 🟨 `--serial` links over UART, USB serial, telemetry radios, LoRa transparent-mode modems and Bluetooth SPP; lossy-link handshake, replay window, anti-hijack, priorities and pacing ([ADR-0030](docs/adr/0030-serial-and-radio-links.md)). Tested with simulated lossy radios (`tests/radio.rs`, incl. robot–radio–base–TCP–operator) and pseudo-terminals. Still to do: runs on real radio hardware; shared channels with 3+ stations; Reticulum interoperability |
| O12. Large files (chunking), content-addressed mirroring, names (petnames or signed name records) | 🟨 `qxp blob`: files up to 64 GiB in a hash tree of 2 KiB blocks, verified piece by piece, resumable, fetched from the publisher or any mirror, paced for radio links. `qxp name`: records signed under the owner's key, relative to local petnames, cached by resolvers, no rollback ([ADR-0031](docs/adr/0031-large-files-mirrors-and-signed-names.md)). Tested over relays, lying mirrors, restarts and a simulated lossy radio (`tests/blobs.rs`, `tests/radio.rs`). Still to do: runs on real radios and with many robots at once; storage quota and eviction; encrypted blobs; mirror discovery beyond the name record |
| O13. VCX jobs over the overlay (connects Track O to Phases 3–4) | 🟨 **Overlay side only**, by founder decision 2026-12-04 ([ADR-0032](docs/adr/0032-remote-jobs-with-signed-receipts.md)): `qxp job` runs operator-installed services on another node for contacts, with inputs and outputs as blobs, a request signed by the requester and a receipt signed by the executor, checked offline by `qxp job verify`; survives outages and restarts. Tested on loopback and a simulated lossy radio (`tests/jobs.rs`, `tests/radio.rs`). **Not VCX**: VEAs, evidence bundles and the verifier remain VCX Phases 3–4 under their gates. Still to do: carry VCX objects once those phases pass; sandboxed services; runs with real robot software and radios |
| O14. Independent security review | ⬜ |

**Acceptance for "usable" (O-alpha):** O7, O8 and O9 done; a person with no prior contact installs it on two machines from [getting started](docs/getting-started.md) alone, exchanges messages and opens a site, and their report is recorded.

---

## Phase 0: Research and Validation 🟦

**Objective:** establish what exists, what is missing, and what QAI will and will not claim.

| Deliverable | Status |
|---|---|
| [`docs/vision.md`](docs/vision.md) | 🟦 |
| [`docs/research-agenda.md`](docs/research-agenda.md): gap, novelty challenge, RQs, hypotheses, MTD | 🟦 |
| [`docs/architecture.md`](docs/architecture.md): requirements, subsystems, objects, protocol sketch, ADR list | 🟦 |
| [`docs/threat-model.md`](docs/threat-model.md) | 🟦 |
| [`docs/limitations.md`](docs/limitations.md) | 🟦 |
| [`rfcs/0001-design-principles.md`](rfcs/0001-design-principles.md) | 🟦 |
| [`research/literature-review/prior-art-review.md`](research/literature-review/prior-art-review.md) | 🟦 |
| [`research/literature-review/references.bib`](research/literature-review/references.bib): entries marked "verify" still need checking | 🟦 |
| [`docs/adr/0001…0016`](docs/adr/README.md) as individual files (0015 Accepted, others Proposed) | 🟦 |
| [`docs/terminology.md`](docs/terminology.md) (RATS/SCITT-aligned glossary) | 🟦 |
| [ADRs 0017–0026](docs/adr/README.md): decisions found by the formal and architectural review and by X8 | 🟦 Proposed |
| [TLA+ models](research/formal-models/README.md): `lifecycle.tla` and adversarial `vcx.tla`, model-checked | 🟦 |
| [CDDL review](research/reviews/0001-cddl-review.md), [VCX novelty review](research/reviews/0002-vcx-novelty-review.md), [security architecture review](research/reviews/0003-security-architecture-review.md) | 🟦 |
| [Phase 0 acceptance report](docs/phase-0-acceptance-report.md) | 🟦 |

**Acceptance criteria:**
- [x] Founder decisions D1–D3 below recorded (2026-11-29). D3 is conditional on legal review, tracked in Phase 6.
- [ ] Gap statement and novelty assessment reviewed by at least one external reviewer with distributed-systems or security background.
- [x] Every [S] citation re-verified with a link. Items marked "verify" resolved (2026-11-29; A2A signing details rest on secondary sources).
- [ ] Requirements FR/NFR accepted or amended.
- [ ] ADRs 0001–0026 written as files with status *Accepted* or *Rejected*. (Written; only 0015 is Accepted. The rest need review by someone other than the author.)
- [x] Lifecycle and adversarial system models model-checked, with results and bounds recorded (2026-11-29).
- [x] CDDL schemas validated against examples and reviewed for encoding, boundaries, versioning and ambiguity (2026-11-29).
- [x] Composition test X8 run, or the novelty claim narrowed to a profile ([novelty review §6](research/reviews/0002-vcx-novelty-review.md#6-test-that-would-settle-novelty)). (Run 2026-11-30: VCX is a profile; [X8 report](research/experiments/0002-x8-composition/README.md). Author-run, not independent.)
- [ ] Phase 0 acceptance report reviewed by an independent technical reviewer.

## Phase 1: Formal Architecture ⬜ (drafts exist; not approved)

**Objective:** make entities, objects, lifecycle and trust boundaries precise enough to model and test.

**Not approved.** Drafts of several Phase 1 deliverables were produced on 2026-11-29. On the same day the founder instructed that Phase 0 continue and that the next phase not start until Phase 0 is accepted, so these drafts serve as **Phase 0 review inputs** only. They may change after the Phase 0 review.

| Deliverable | Status |
|---|---|
| [RFC 0002 (Node Identity)](rfcs/0002-node-identity.md) draft | 🟨 drafted |
| CDDL for entities, capability grants, Workload Descriptor, VEA, Execution Statement, Evidence Bundle, Verification Report: [`spec/cddl/`](spec/cddl/) with 18 valid and 12 invalid examples | 🟨 drafted, **not yet validated** (no CDDL tool installed) |
| Lifecycle state machine in TLA+: [`research/formal-models/lifecycle.tla`](research/formal-models/lifecycle.tla) with INV-1, INV-2 (safety and liveness) | 🟨 written, **not yet model-checked** (no JDK or TLC installed) |
| [H1 desk-check](research/experiments/0001-h1-desk-check.md) | 🟦 done on paper: holds after four schema changes, with one stated exception |
| [X8 composition test](research/experiments/0002-x8-composition/README.md) | 🟦 run 2026-11-30: VCX is a profile of in-toto/SLSA, EAR and SCITT; the rule set is what it adds |
| [Threat model v0.2](docs/threat-model.md) (T31–T34, precise INV-1/INV-2) | 🟨 drafted |
| [`docs/terminology.md`](docs/terminology.md) v0.2 | 🟨 drafted |
| D4 policy-engine spike (Cedar vs. native), per [ADR-0008](docs/adr/0008-policy-engine.md) | ⬜ not started (needs crate downloads) |

**Acceptance criteria:**
- [ ] TLC model check passes for the stated invariants on a bounded model. The bounds are documented.
- [ ] CDDL for VEA, Workload Descriptor, Capability Grant, Execution Statement and Evidence Bundle validates with a CDDL tool against hand-written example instances.
- [ ] H1 desk-check: the schema expresses Wasm, CPU-AI and quantum-simulator workloads without class-specific core fields. Write down the result whichever way it goes.

## Phase 2: Protocol Design ⬜

**Objective:** specify the protocol precisely enough for an independent implementation.

**Deliverables:**
- RFC 0003 Protocol Envelope.
- RFC 0004 Resource Discovery.
- RFC 0005 Computational Contract (VEA).
- RFC 0006 Verifiable Execution and Evidence.
- `spec/registries/` (message types, error codes, evidence/claim types).
- `spec/test-vectors/` v0: valid and invalid encodings, expected verifier verdicts.
- Symbolic model (Tamarin or ProVerif) of HELLO, transcript binding, OFFER/ACCEPT and STATEMENT.

**Acceptance criteria:**
- [ ] Symbolic model shows injective agreement on VEA terms, non-transplantation of statements and downgrade resistance, or documents the attacks found and the spec fixes.
- [ ] Test vectors cover every tampering class in H3.
- [ ] Protocol name QXP (D1) used throughout RFCs 0003–0006 and `spec/`.
- [ ] RFCs reach "Last Call" with a public comment period.

## Phase 3: Reference Implementation (core) ⬜

**Objective:** implement the protocol core and build the **Minimal Thesis Demonstrator (MTD)**.

**Deliverables (crates):** `qai-core`, `qai-codec`, `qai-identity`, `qai-policy`, `qai-protocol`, `qai-transport` (memory + QUIC), `qai-discovery`, `qai-exchange`, `qai-store`, `qai-node`, `qai-cli`; adapter `cpu-wasm`; `examples/minimal-thesis`.

**Acceptance criteria:**
- [ ] All spec test vectors pass in CI.
- [ ] MTD runs from documented instructions on a clean machine (two nodes, Wasm workload).
- [ ] Negative-authorization suite (H4) passes in CI: no grant, expired VEA, wrong audience, substituted workload, replayed agreement, missing countersignature.
- [ ] Adversarial-advisor fuzz harness exists (H7) even though only the deterministic advisor ships.
- [ ] `cargo-deny` rule enforces no network deps in the verifier path.

## Phase 4: Execution Evidence ⬜

**Objective:** complete evidence generation and offline verification. Test the core thesis.

**Deliverables:** `qai-evidence`, `qai-verifier`; `qai-cli verify`; adversarial mutation suite (X2); coordinator-compromise scenarios (X7); overhead benchmark harness (X4); updated limitations.

**Acceptance criteria:**
- [ ] **H2:** offline verifier evaluates the corpus correctly in a network-isolated container.
- [ ] **H3:** all tampering classes rejected by the mutation suite in CI.
- [ ] **H8 (pre-transparency subset):** forged or altered evidence from a compromised coordinator is detected. Censorship is documented as undetected.
- [ ] Verification reports always include not-established claims and assumptions (INV-6), checked by conformance vectors.
- [ ] Overhead benchmarks published with raw data (H6), or explicitly deferred.

**Milestone M-MTD: thesis checkpoint.** If H2 or H3 is falsified, stop and revise the design before Phase 5.

## Phase 5: Quantum Integration ⬜

**Objective:** add a simulator-backed quantum compute service with honest evidence. Define the QPU interface.

**Deliverables:** `qai-quantum` (traits, OpenQASM 3 subset parser); `adapters/quantum-simulator` (seeded); reference cross-check corpus vs. an established simulator; `QuantumCommunicationService` interface documented as unimplemented; hybrid workflow example (classical → quantum → classical DAG); `docs/quantum-extensions.md` (QKD key-delivery and entanglement-service boundaries, RFC 9340 vocabulary).

**Acceptance criteria:**
- [ ] **H5:** seeded simulator results are byte-identical across ≥3 platforms in CI.
- [ ] Simulator amplitudes and distributions agree with the reference simulator on the corpus within documented tolerance.
- [ ] INV-7: every simulator statement is labelled `simulator`, and the verifier reports it.
- [ ] **H9** simulation study published, with results reported whichever way they go.

## Phase 6: Open-Source Release (QAI Alpha 0.1) ⬜

**Objective:** a public Alpha that someone else can install, run, understand, test and extend without founder help.

**Deliverables:**
- `examples/three-node-network`: the full 12-step lifecycle ([architecture §16](docs/architecture.md#16-mapping-to-the-qai-alpha-01-demonstration)), including `ai-cpu` inference on Node B and failure/recovery.
- README, `docs/getting-started.md`, CONTRIBUTING (DCO), CODE_OF_CONDUCT, GOVERNANCE, SECURITY (private reporting), AUTHORS, LICENSE (Apache-2.0) + spec license (CC BY 4.0), per D3 and confirmed by legal review.
- Signed, reproducible release artifacts with provenance.
- Labelled `good-first-issue` tasks across the seven contribution tracks.
- Call for independent technical review.

**Acceptance criteria:**
- [ ] A developer with no prior contact reproduces the three-node demo from the docs alone. Their report is recorded.
- [ ] External security review of `qai-codec`, `qai-protocol` and `qai-verifier` scheduled or completed, with findings published.
- [ ] `docs/limitations.md` matches actual behavior at release.
- [ ] No document claims an unimplemented capability.
- [ ] Legal review of D3 licensing completed, and its outcome recorded. LICENSE files present before the first public push. (Not met as written: the repository went public on 2026-11-29 without them. `LICENSE` (Apache-2.0), `LICENSE-CC-BY-4.0` and `NOTICE` were added on 2026-11-30 at the founder's instruction. The legal review is still pending.)

---

## Beyond Alpha (indicative only)

| Stage | Themes |
|---|---|
| **Beta: federation** | Cross-domain federation bundles; SCITT-compatible transparency anchoring (H8 full); `REPRODUCED(k,d)` with refereed-delegation dispute resolution; TEE attestation adapters (RATS/EAT); A2A Agent Card mapping; PQ dual-signature suite `QAI-S2`; second independent implementation (interop) |
| **Research Network** | Real QPU adapters (nondeterministic class); GPU inference verification research (reproducible operators, statistical verification); zkVM `PROVEN` plug-in; open-membership/Sybil research; experimental quantum-communication service adapters as they become available |

## Open founder decisions

| ID | Decision | Options | Recommendation |
|---|---|---|---|
| **D1** | Protocol name | Keep "QNP" (collides with Kozlowski et al. 2020) / **QXP** / other | ✅ **Decided 2026-11-29: QXP (QAI Exchange Protocol).** Recorded as ADR-0015. Trademark clearance pending |
| **D2** | Project positioning | "Quantum–AI Internet" with disclaimer / "open computational exchange for classical, AI and quantum services" | ✅ **Decided 2026-11-29:** keep QAI brand; tagline "an open computational exchange for classical, AI and quantum services"; "Quantum–AI Internet" dropped; disclaimer from vision §4 kept |
| **D3** | Licensing | Apache-2.0 code + CC BY 4.0 specs (legal review) | ✅ **Decided 2026-11-29, conditional on legal review:** Apache-2.0 for code, CC BY 4.0 for specifications. Questions for the review: dual-licensing code snippets and CDDL in specs under Apache-2.0, and DCO vs. CLA. **Licence files added 2026-11-30, ahead of the review** ([`NOTICE`](NOTICE)); snippets in documents provisionally dual-licensed |
| D4 | Policy engine | Cedar / native | Spike both in Phase 1. Decide by ADR-0008 |
| D5 | Simulator | In-tree / existing crate | Decide by correctness evidence (ADR-0007) |
| D6 | A2A mapping timing | Alpha / Beta | Beta (focus) |
| **D7** | Goal: usable alternative to the internet | Offline-capable overlay / alternative to cloud compute only / stay in Phase 0 | ✅ **Decided 2026-12-03: offline-capable overlay.** Build the QXP overlay now; the gate is lifted for the overlay only. Recorded as [ADR-0027](docs/adr/0027-offline-capable-overlay.md). Amends D2 and vision §4 |

## Contribution tracks

| Track | Phase 0–2 entry points |
|---|---|
| 1. Protocol engineering | Envelope CDDL, registries, test vectors |
| 2. Distributed systems | TLA+ lifecycle model, failure/abandonment semantics |
| 3. Cryptography & security | Symbolic model, threat-model review, codec fuzzing plan |
| 4. AI orchestration | Advisor trait, adversarial-advisor harness |
| 5. Classical compute | Deterministic Wasm profile evaluation |
| 6. Quantum computing | OpenQASM 3 subset definition, simulator cross-check corpus, H9 study design |
| 7. Documentation & research | references.bib, terminology, prior-art re-verification |
