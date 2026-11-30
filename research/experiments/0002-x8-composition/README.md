# Experiment X8: composition test (is VCX a profile or a contribution?)

| Field | Value |
|---|---|
| Date | 2026-11-30 |
| Run by | QAI maintainers (author-run; **not independent**) |
| Question | Can the MTD evidence bundles be expressed and checked using only existing standards (SCITT Signed Statements, in-toto/SLSA predicates, RATS EAR/AR4SI)? What cannot? ([research agenda X8](../../../docs/research-agenda.md), [novelty review §6](../../reviews/0002-vcx-novelty-review.md#6-test-that-would-settle-novelty)) |
| Decision rule (fixed before the run, novelty review §6) | If nothing material is missing, reposition VCX as **a profile** of those standards. If B1–B5, determinism-class applicability or not-established reporting cannot be expressed, those gaps are the contribution |
| Result | **Nothing material is missing at the level of structure. VCX is a profile.** Everything VCX needs can be carried through the standards' extension points, and every VCX check can be run over the composed bundle. What the standards lack is the *rule set*: stock verification detects 2 of the 18 attack cases, while the VCX rules detect 17. The one structural gap, per-claim reporting, is closed by an EAR appraisal extension |
| Reproduce | `research/experiments/0002-x8-composition/run.sh` (see [§9](#9-how-to-reproduce)) |

## 1. What was built

Two MTD bundles were built: (W) a deterministic Wasm job reproduced by an independent trust domain and attested, and (Q) a seeded OpenQASM circuit on a simulator. They use only standard objects:

| VCX object | Encoded as | QAI-specific content needed |
|---|---|---|
| Capability Grant | in-toto Statement, **SCAI** v0.3 predicate, DSSE-signed by the trust-domain root | attribute URI `…/vcx/grant/v0`; caveats in the free-form `conditions` object |
| VEA (agreement) | in-toto Statement, **SCAI** predicate, DSSE with **two signatures** (requester, executor) | attribute URI `…/vcx/agreement/v0`; all VEA terms in `conditions` |
| Execution Statement | in-toto Statement, **SLSA Provenance v1** | `buildType` URI per workload class; agreement hash and loaded workload as `resolvedDependencies`; agreement-id as `invocationId`; seed in `externalParameters`; backend kind in `builder.version` |
| Reproduction | a second SLSA Provenance under a linked sub-agreement (SCAI, `conditions.reproduces`) | the link itself |
| Attestation | **EAR** (draft-ietf-rats-ear-04) as an EdDSA JWT, AR4SI trustworthiness vector | none, except the rule that `eat_nonce` = H(statement) |
| Verification Report | four encodings, compared in §4: **VSA** v1, **SVR** v0.2, **test-result** v0.1, **EAR** with an appraisal extension | for EAR, one extension claim (`cddl/qai-ear-extension.cddl`) |
| Transparency | **SCITT Signed Statement** (RFC 9943) carrying the execution statement | none |

All keys, artifacts, outputs, counts and attestation results are **synthetic** (deterministic Ed25519 test keys; nothing is executed). Every in-toto object is checked against the **official in-toto protos**, compiled with protoc from the pinned sources. Nothing downloaded is executed. The EAR and SCITT objects are checked with the `cddl` tool against CDDL transcribed from the drafts, with negative controls (§5).

## 2. Two verifiers

- **V0, stock.** Applies only the standards' own rules:
  - DSSE accepts an envelope with at least one trusted signature.
  - The delivered artifact must match a subject.
  - SLSA: the builder must be trusted and its signer must match `builder.id`.
  - The SCAI attribute is asserted by its producer.
  - EAR is from a trusted verifier, affirming, with a nonce present.
  - `SLSA_BUILD_REPRODUCED` follows its issuing procedure: two distinct builders, identical output, same inputs.

  V0 knows the profile's identifiers (attribute URIs, buildTypes). It does **not** interpret free-form content or cross-statement references.
- **V1, profile.** V0 plus the VCX rules:
  - every signature valid;
  - the agreement dual-signed;
  - grant coverage (B3) and the validity window;
  - the statement bound to the agreement hash and id (B1);
  - the loaded workload equal to the agreed one (B2);
  - one statement per agreement (B5, as far as a bundle shows);
  - attestation bound to the statement (B4);
  - applicability by determinism class;
  - the requester-fixed seed (ADR-0021);
  - simulator labelling;
  - `REPRODUCED(k, d)` over trust domains;
  - per-claim reporting with assumptions.

Each case has a **target claim**. A verifier *detects* an attack when it does not establish the target claim (or fails `INTEGRITY`). The prediction for each case (which verifier should detect it) was written into `x8.py` **before the first run**.

## 3. Results: attack suite

Full table: [`out/results.md`](out/results.md). Machine-readable: [`out/results.json`](out/results.json).

| Case | Target | V0 | V1 | Predicted | Match |
|---|---|---|---|---|---|
| base-W (valid) | baseline | accepts | accepts | both accept | yes |
| base-Q (valid) | baseline | accepts | accepts | both accept | yes |
| A01 forged requester signature beside a valid executor signature | AUTHORIZED | **misses** | detects | V1 | yes |
| A02 agreement without executor countersignature | AUTHORIZED | **misses** | detects | V1 | yes |
| A03 started after `exp` | AUTHORIZED | **misses** | detects | V1 | yes |
| A04 substituted workload | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A05 replayed agreement (executed twice) | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A06 tampered output | INTEGRITY | detects | detects | both | yes |
| A07 grant missing from bundle | AUTHORIZED | **misses** | detects | both | **no** |
| A08 grant names another executor | AUTHORIZED | **misses** | detects | V1 | yes |
| A09 statement transplanted from agreement X to Y | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A10 attestation not bound to the statement | ATTESTED-ENVIRONMENT | **misses** | detects | V1 | yes |
| A11 REPRODUCED for a nondeterministic workload | REPRODUCED | **misses** | detects (not-applicable) | V1 | yes |
| A12 reproduction from the same trust domain | REPRODUCED | **misses** | detects | V1 | yes |
| A13 simulator labelled as quantum hardware | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A14 seed other than the requester-fixed seed | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A16 malicious executor, wrong output, honest reproduction disagrees | REPRODUCED | detects | detects | both | yes |
| A17 malicious executor signs "completed" for a job it never ran | CLAIMED-EXECUTION | misses | misses | **neither** | yes |
| A18 statement by an authenticated executor not party to the agreement | CLAIMED-EXECUTION | **misses** | detects | V1 | yes |
| A19 grant covers Wasm only, agreement is OpenQASM | AUTHORIZED | **misses** | detects | V1 | yes |

**Summary.** Of the 18 attack cases, stock verification detects 2 (A06, A16). The VCX rules detect 17. Neither detects A17, which is intended (see below). So the profile rules add 15 detections. Both valid bundles are accepted by both verifiers.

**The one prediction mismatch (A07)** is a finding, not a harness error. V0 was predicted to notice a missing grant because its AUTHORIZED check requires a grant to be present. It did not notice: the bundle still contains the *reproducing executor's* grant, which satisfies a presence check. A stock check can count signed grants but cannot tie one to the agreement that relies on it. The prediction is left unchanged.

**A17 is the formal model's `ClaimIsProof` result, now reproduced on standard formats.** A trusted but malicious executor's signed provenance establishes `CLAIMED-EXECUTION` under both verifiers. No composition of these standards changes that. Signed provenance, like a signed VCX statement, is a claim, not proof of execution.

## 4. Results: can a standard result format carry a VCX Verification Report?

V1's reports for four cases were encoded in each format, decoded back and compared claim by claim. Together the four cases contain all four statuses (established, not-established, failed, not-applicable).

| Format | Statuses recovered (of 8), per case: base-W / base-Q / A12 / A16 | Assumptions recovered | Why |
|---|---|---|---|
| SLSA VSA v1 | 5 / 3 / **0** / **0** | no | `verifiedLevels` lists only what passed. A failed policy collapses to the single value `FAILED`, so a partly failed report loses every claim |
| in-toto SVR v0.2 | 5 / 3 / 4 / 4 | no | `properties` lists only passing properties. not-established, failed and not-applicable all become "absent" |
| in-toto test-result v0.1 | 5 / 3 / 5 / 5 | no | passed/failed map cleanly. not-established had to be put in `warnedTests`, which **stretches its meaning**. not-applicable cannot be expressed |
| EAR + QAI appraisal extension | 8 / 8 / 8 / 8 | **yes** | per-claim results go in one extension claim. **EAR's own CDDL rejects the report unless that extension is defined** (checked by `run.sh`). Two further stretches: EAR appraises an *attester*, not an execution, and the trustworthiness vector, whose eight facets do not apply, is omitted, which EAR marks NOT RECOMMENDED |

Every VSA, SVR and test-result object passed its schema check, and every EAR object passed CDDL with the extension. The loss is semantic, not syntactic.

## 5. Schema and envelope checks

- 20 bundles: every in-toto object parses strictly against the official protos and meets each spec's required fields (otherwise a harness failure: 0).
- `cddl` checks: **16 of 16 as expected**:
  - the EAR attestation result;
  - 4 EAR reports with the extension;
  - the same 4 *rejected* without the extension;
  - the SCITT Signed Statement;
  - 6 negative controls, all rejected: unknown tier, claim without assumptions, unknown status, missing verifier id, nonce too short, truncated COSE_Sign1.
- The SCITT Signed Statement's COSE signature verifies. No Receipt was produced (no Transparency Service was run).
- Output is deterministic: a second run produced an identical `out/`.

## 6. Requirement-by-requirement classification

**S** = stock field with stock semantics. **P** = expressible only through an extension point (attribute strings, free-form `conditions` / `externalParameters` / `annotations`, URIs, EAR extension claims), with checking that needs profile policy. **G** = no standard construct carries it without changing the standard's meaning. **N** = not a property of any bundle format (enforced by state outside the bundle). "Evidence" names the X8 case that exercises it. *Analysis only* means it was not exercised.

| # | VCX requirement | Class | Evidence |
|---|---|---|---|
| R1 | Signatures under trust anchors (`INTEGRITY`) | S, but DSSE's threshold rule accepts an envelope that also carries an invalid signature. "Every signature must verify" is profile policy | base, A01 |
| R2 | Hash of received bytes, never re-encoded | S (DSSE signs payload bytes; COSE likewise) | all |
| R3 | Entity identity ↔ key | P: keyid-to-entity mapping is out of band in DSSE, JWT and COSE alike. Revocation and rotation: *analysis only*, outside the three standards | all |
| R4 | Capability grant with caveats | P (SCAI attribute + `conditions`). Delegation chains and attenuation: *analysis only*. Dedicated capability formats (UCAN, Biscuit) exist outside the X8 set | A07, A08, A19 |
| R5 | Agreement dual-signed, binding parties, workload, limits, window, nonce, requirements | Multiple signatures: S. "Both parties must sign": P. All terms: P (no standard "agreement" predicate) | A01, A02 |
| R6 | B1 statement bound to agreement | P (`resolvedDependencies` + `invocationId`) | A09 |
| R7 | B2 loaded workload = agreed workload | P (stock field; the comparison with the agreement is profile policy) | A04 |
| R8 | B3 grant covers requester, executor, type, operations, limits, window | P | A07, A08, A19 |
| R9 | Execution inside the validity window | P (`startedOn` is stock; the window is profile content) | A03 |
| R10 | B4 attestation bound to the statement | P (`eat_nonce` is stock; "nonce = H(statement)" is profile) | A10 |
| R11 | B5 at most once per executor | Within one bundle: P. Across bundles: **N** (executor state, as in VCX itself) | A05 |
| R12 | Outcome: completed, failed, interrupted, timed-out | P. SLSA Provenance presumes success. *Analysis only*: the MTD has completed runs only | — |
| R13 | `REPRODUCED(k, d)` across trust domains | Partly S: `SLSA_BUILD_REPRODUCED` already means "≥ 2 independently operated platforms, identical output". k, d and the trust-domain definition: P | base-W, A12, A16 |
| R14 | Applicability by determinism class | P (no standard field for determinism) | A11 |
| R15 | Requester-fixed seed | P | A14 |
| R16 | Simulator labelling | P (`builder.version` is a free map) | A13 |
| R17 | Per-claim report: four statuses with assumptions | **G** in VSA, SVR, test-result. P in EAR via one appraisal extension, with two semantic stretches | §4 |
| R18 | Requirements met vs. the requester's requirements | P (VSA's PASSED/FAILED is stock; the requirement list is profile) | all |
| R19 | Offline verification | S (`x8.py` runs with no network access after `fetch.sh`) | all |
| R20 | Transparency anchoring | S (SCITT Signed Statement; Receipts not exercised) | §5 |
| R21 | Signed claim ≠ proof of execution | N: inherent; no format changes it | A17 |

## 7. Verdict

1. **Structure: VCX is a profile.** Under the pre-set decision rule, nothing *material* is missing. Every VCX object fits an existing envelope and predicate. Every binding rule (B1–B4), determinism-class applicability, seed fixing and simulator labelling can be expressed in extension points and checked over the composed bundle. Not-established reporting fits an EAR appraisal extension. The only G is per-claim reporting in VSA, SVR and test-result, and EAR closes it. B5 across bundles is not a format property in either design.
2. **Rules: this is what the profile adds, and the attack suite measures it.** Stock rules detect 2 of 18 attacks, while the VCX rules detect 17 (A17 cannot be detected by either). The misses include workload substitution, transplantation, replay, unbound attestation and same-domain "reproduction". The standards have the slots but no shared meaning for these checks. That meaning is what a VCX profile would standardise.
3. **New prior art found by X8:**
   - SLSA VSA's `SLSA_BUILD_REPRODUCED`, which covers the core of `REPRODUCED`;
   - in-toto **SCAI**, attribute assertions with conditions and evidence, which fits grants and agreements;
   - in-toto **SVR** and **test-result**.
4. **Consequence for claims.** VCX should be described as **a profile of in-toto/SLSA, RATS EAR/AR4SI and SCITT for delegated execution**. Its possible contribution is (a) the rule set and claim semantics, whose need the attack suite demonstrates, and (b) evaluation: the formal models and, later, measurements. It is not a new format or mechanism. Whether a well-evidenced profile rule set counts as a research contribution is for independent reviewers to judge. It is **not** claimed here.
5. **Design input.** Implementing VCX *as* this profile, not as a parallel format, deserves an ADR. It would trade QAI's deterministic-CBOR objects (ADR-0017 closed maps, canonical encoding) for interoperability with existing tooling. X8 does not decide that.

## 8. Threats to validity

1. **Not independent.** The same author wrote the VCX design, both verifiers, the predictions and this analysis.
2. **V0 is one reading of "stock".** A stricter V0, for example an in-toto layout with a signer threshold or a Rego/CUE policy, would detect more. But such a policy *is* profile policy, so a stricter V0 moves cases from "stock" to "profile". It does not show the standards already contain the rules.
3. **V1 shows checkability, not correctness.** V1 implements the author's reading of the VCX rules. Passing it shows the composed bundle carries enough information for those rules to be checked, not that the rules are complete or correct.
4. **Synthetic everything.** Nothing is executed: no Wasm runtime, no simulator, no TEE. Outputs, counts and attestation results are fabricated test values.
5. **MTD scope only.** Not exercised:
   - failed, interrupted or timed-out outcomes;
   - delegation chains;
   - revocation and key rotation;
   - the AI class;
   - `OUTPUT-CHECKED`, `STATISTICALLY-CONSISTENT` and `PROVEN` evidence;
   - SCITT Receipts.
6. **Spec/proto drift in upstream sources** (pinned commit `50bf017`):
   - The SCAI proto is labelled `attribute-report/v0.2` while the spec is `scai/v0.3`; the fields are identical.
   - The SVR proto is v0.1 (`policy`: Any), while the spec is v0.2 (`policies`: array), so SVR v0.2 was checked against the spec text by hand.
   - The VSA proto lacks the spec's optional `verifier.version`, which is therefore not used.
7. **Transcribed CDDL.** The EAR JSON subset and the SCITT stubs were transcribed by hand. The `cddl` tool cannot check `.within` (AR4SI `non-empty`) or EAR's rule that the status may be no higher than the worst vector claim, so `x8.py` checks both.
8. **Own encoders.** CBOR, COSE_Sign1 and JWT are minimal local implementations. They are validated by CDDL and signature verification, not by an independent COSE/JOSE library.
9. **Predictions were not pre-registered externally.** They were written into `x8.py` before the first run, in the same session, without a separate commit. The first run exposed two harness bugs, fixed without changing any prediction:
   - V1 overwrote `INTEGRITY` with "not-established" because `INTEGRITY` is in the required list.
   - Output subjects of reproduction statements were matched against the delivered output, so an honest disagreeing reproduction failed integrity.

## 9. How to reproduce

```bash
research/experiments/0002-x8-composition/run.sh
```

`run.sh` with no argument fetches the pinned sources into a temporary directory and verifies them against `SOURCES.sha256` (via `fetch.sh`). It then runs `x8.py`, runs the CDDL checks and replaces `out/`, reporting whether `out/` changed. It needs python3 with `cryptography` and `protobuf`, `protoc`, and the `cddl` gem 0.12.x on `PATH`. Run 2026-11-30: Python 3.14.8, protobuf 7.35.1, libprotoc from miniconda, `cddl` 0.12.14.
