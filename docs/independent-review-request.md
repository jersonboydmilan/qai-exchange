# Request for independent technical review: QAI Phase 0

| Field | Value |
|---|---|
| Date | 2026-11-30 |
| From | QAI maintainers |
| Repository | <https://github.com/jersonboydmilan/qai-exchange> (review at the commit named in your invitation) |
| Status of the work | Phase 0 (research and validation). **Nothing is implemented.** Phase 1 is not approved |
| What we need | A critical, independent review of the architecture, formal models, schemas, evidence semantics and decision records, before any implementation starts |

## 1. Why we are asking

QAI proposes an agreement-and-evidence model for delegated computation across classical, AI and quantum executors. Every review so far was done by the authors. Our own [Phase 0 acceptance report](phase-0-acceptance-report.md) concludes that Phase 0 is **not yet acceptable**, and that the main missing item is review by someone who did not write the work.

We want you to find what is wrong, overstated, missing or already done elsewhere. A review that finds nothing is less useful to us than one that finds the weakest point.

## 2. Who we are looking for

One reviewer, or a small group together, covering:

- **Distributed systems and formal methods:** TLA+/TLC, safety and liveness, fairness, adversary modelling.
- **Applied security:** protocol design, threat modelling, signatures and key management, replay and binding attacks.
- **Attestation and supply-chain standards:** IETF RATS (EAT, AR4SI, EAR), in-toto/SLSA, SCITT, COSE/CBOR/CDDL.

Please declare any relationship with the maintainers or with competing projects. You should not have contributed to the material under review.

## 3. Scope

**In scope**

| # | Area | Material |
|---|---|---|
| S1 | Architecture and requirements (FR/NFR) | [`architecture.md`](architecture.md), [`vision.md`](vision.md), [`limitations.md`](limitations.md), [`terminology.md`](terminology.md) |
| S2 | Threat model and trust assumptions | [`threat-model.md`](threat-model.md) (T1–T34, TA-1–TA-11, INV-1–INV-8) |
| S3 | Formal models | [`research/formal-models/`](../research/formal-models/README.md): `lifecycle.tla`, `vcx.tla`, configurations, mutants V1–V7 and M1–M5 |
| S4 | Schemas and encoding | [`spec/`](../spec/README.md): CDDL, examples, codec-negative vectors; [CDDL review](../research/reviews/0001-cddl-review.md) (C1–C14) |
| S5 | Novelty and prior art | [novelty review](../research/reviews/0002-vcx-novelty-review.md), [prior-art review](../research/literature-review/prior-art-review.md), [experiment X8](../research/experiments/0002-x8-composition/README.md) |
| S6 | Security architecture and evidence wording | [security architecture review](../research/reviews/0003-security-architecture-review.md) (R1–R11) |
| S7 | Decision records | [ADRs 0001–0026](adr/README.md). 0015 (rename to QXP) is Accepted; all others are Proposed |
| S8 | The acceptance report itself | [`phase-0-acceptance-report.md`](phase-0-acceptance-report.md) |

**Out of scope:** code quality (there is no code), the project's name and branding, licensing (pending a separate legal review), business viability.

**Suggested reading order:** vision → limitations → architecture §7 (VCX) → threat model → formal-models README → X8 report → novelty review → acceptance report. Then the rest, as your expertise directs.

## 4. Questions we most need answered

You are free to go beyond these. Please answer the ones in your area.

**Formal models (S3)**

1. Are the bounds credible for the properties claimed? The bounds are 2 executors, 2 agreements, clock 0..2, 1 crash and 1 partition. Which properties would most likely fail at larger bounds?
2. Is the adversary in `vcx.tla` faithful to the threat model? Is anything it can do in reality missing? Are any of its powers unrealistic?
3. Fairness is assumed only for honest processes and the clock. Is that the right choice, and are the liveness properties meaningful under it?
4. Mutants M3 and M5 of `lifecycle.tla` are not caught. Is the explanation in the formal-models README acceptable, or does it hide a real gap?
5. Are any safety or liveness properties missing that a reviewer would expect?

**Security (S2, S6)**

6. Are binding rules B1–B5 sufficient to stop transplantation, substitution and replay? Can you construct an attack the models and X8 do not cover?
7. Are trust assumptions TA-1–TA-11 complete and stated honestly?
8. Is reusing the node key for TLS and COSE (ADR-0023) acceptable without the planned symbolic model?
9. Does any document present a signed statement, attestation or reproduction as proof of correct computation? Our own audit found none. Please check.

**Schemas and encoding (S4)**

10. The CDDL tool accepts non-canonical CBOR, so canonical form depends entirely on the decoder. Is the planned decoder-side enforcement sufficient?
11. Closed maps (ADR-0017) against forward compatibility: is the trade-off right for signed evidence?

**Novelty and X8 (S5)**

12. Is X8's stock verifier V0 a fair reading of what in-toto/SLSA, RATS EAR and SCITT verification does *today*? A V0 that is too weak would inflate the measured value of the VCX rules. X8 reports that stock checks detect 2 of 18 attack cases and the VCX rules 17.
13. Do you agree with the S/P/G/N classification in X8 §6, and with the conclusion that VCX is a profile?
14. What prior art are we still missing?
15. Is the remaining candidate contribution worth pursuing as research: a profile rule set with formal and empirical evaluation? If not, say so.
16. ADR-0026 offers three options: native objects, a profile of existing standards, or a native core with a mapping. Which would you choose, and why?

**Decisions and gate (S7, S8)**

17. For each ADR, recommend **Accept**, **Reject** or **Revise**, with a reason.
18. Should the functional and non-functional requirements be accepted as written or amended?
19. Does any claim in the acceptance report go beyond the evidence behind it?
20. Would you approve starting Phase 1? If not, what is the smallest change that would make you approve it?

## 5. Reproducing our checks

Every result in the acceptance report and in X8 comes from a command you can rerun. We ask you to rerun at least one of them.

```bash
gem install cddl cbor-diag
```

```bash
spec/tools/validate.sh
```

```bash
TLA2TOOLS=/path/to/tla2tools.jar research/formal-models/check.sh
```

```bash
TLA2TOOLS=/path/to/tla2tools.jar TLC_HEAP=10g research/formal-models/check_vcx.sh all
```

```bash
research/experiments/0002-x8-composition/run.sh
```

Environment used by the authors (2026-11-29/30):
- macOS on Apple Silicon (10 cores, 16 GB);
- TLC 2.19 (rev 5a47802) on OpenJDK 27.0.1.1;
- Ruby 4.0.6 with `cddl` 0.12.14 and `cbor-diag` 0.11.8;
- Python 3.14.8 with protobuf 7.35.1, and libprotoc 35.1.

Long runs:
- `check_vcx.sh` main configuration: about 20 minutes.
- The all-honest liveness configuration: 2 h 28 min with a 10 GB heap. It is GC-bound on the default heap, so set `TLC_HEAP`.

## 6. What we ask you to deliver

1. **A written report**, public unless you ask otherwise. Number each finding, and give each one:
   - a severity: **blocking** (Phase 1 must not start), **major** (fix in Phase 1) or **minor**;
   - its location (file and section);
   - the evidence or reasoning behind it;
   - a suggested fix, if you have one.
2. **Your answers** to the questions in §4 that fall in your area.
3. **ADR recommendations** (question 17).
4. **A clear overall recommendation:** approve Phase 1, approve with conditions, or do not approve.

Non-sensitive findings may also be filed as GitHub issues on the repository. **Report anything that would be a vulnerability in a future implementation privately** to the maintainers, through the contact in your invitation. The repository has no security policy or private reporting channel yet.

## 7. What happens with your review

- The report is linked from the [acceptance report](phase-0-acceptance-report.md) and the [ROADMAP](../ROADMAP.md), with your name unless you prefer to stay anonymous.
- Every blocking and major finding gets a recorded response: fixed, accepted as a limitation, or disputed with reasons. The response must not overwrite your text.
- ADRs move from Proposed to Accepted or Rejected only after your recommendation, and only by someone other than their author.
- Phase 1 starts only if the Phase 0 criteria in the ROADMAP are met.

## 8. Logistics

**Maintainer to complete before sending:**
- the commit under review;
- the deadline;
- compensation, if any;
- a private contact channel;
- whether you want the review to stay anonymous.
