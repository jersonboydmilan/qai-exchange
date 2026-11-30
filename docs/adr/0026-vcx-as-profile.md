# ADR 0026: Represent VCX objects natively, or as a profile of in-toto/SLSA, EAR and SCITT

| Field | Value |
|---|---|
| Status | **Proposed** (open question; no option chosen) |
| Date | 2026-11-30 |
| Deciders | QAI maintainers, after independent review |
| Related | [Experiment X8](../../research/experiments/0002-x8-composition/README.md); [novelty review](../../research/reviews/0002-vcx-novelty-review.md); ADR-0013 (SCITT); ADR-0017 (closed signed objects); [`spec/cddl/`](../../spec/cddl/) |

## Context

Experiment X8 found that every MTD evidence object can be expressed with existing standards:
- grants and agreements as in-toto SCAI attribute reports;
- execution statements as SLSA Provenance;
- attestation as EAR;
- transparency as SCITT Signed Statements;
- the Verification Report as an EAR appraisal extension.

Every VCX rule can be checked over that composition. What the standards do not provide is the rule set. Stock verification detects 2 of 18 attack cases; the VCX rules detect 17.

The Phase 1 drafts in `spec/cddl/` define a parallel, native format instead: deterministic-CBOR maps with integer keys, closed maps (ADR-0017) and COSE signatures. X8 does not decide between the two. This ADR records the choice so that it is made deliberately, before Phase 1 is approved.

## Options

| Option | For | Against |
|---|---|---|
| **A. Native VCX objects** (current drafts) | Compact deterministic CBOR; closed maps, so a decoder can reject what it does not know (ADR-0017); one canonical encoding; no free-form fields; fits constrained executors | A new format that existing supply-chain and attestation tooling cannot read; novelty claims invite the "profile with a new name" objection that X8 confirms |
| **B. Profile of existing standards** (the X8 encoding) | Interoperates with in-toto, SLSA, RATS and SCITT tooling; positions QAI honestly as a profile; prior art becomes reuse | VEA terms live in free-form `conditions` and `externalParameters` objects that the standards do not constrain; JSON payloads with no canonical form (DSSE signs bytes, so this matters less); semantic stretches in EAR (an execution is not an attester); upstream spec/proto drift |
| **C. Native core with a normative mapping to B** | Keeps A's encoding guarantees; publishes a lossless mapping so B-tooling can consume VCX evidence | Two representations to keep consistent; the mapping must itself be tested (X8's harness is a starting point) |

## Decision

None yet. The maintainers' current inclination is **C**, but it is not adopted. It needs independent review of X8 and of the trade-off above.

## Evidence needed / review trigger

- An independent reviewer's assessment of X8, in particular whether V0 is a fair reading of the standards' stock verification.
- A lossless round trip of every Phase 1 example through the profile encoding. X8 covers only the MTD subset.
- A decision on whether the research claim is framed as a profile, which X8 supports.

## Changelog

- 2026-11-30: Proposed after experiment X8.
