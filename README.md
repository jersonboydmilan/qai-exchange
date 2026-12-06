# QAI

[![checks](https://github.com/jersonboydmilan/qai-exchange/actions/workflows/checks.yml/badge.svg)](https://github.com/jersonboydmilan/qai-exchange/actions/workflows/checks.yml)
![status: Phase 0 research](https://img.shields.io/badge/status-Phase%200%20research-orange)
[![independent review: wanted](https://img.shields.io/badge/independent%20review-wanted-blue)](docs/independent-review-request.md)

**An open computational exchange for classical, AI and quantum services.**

> **Status: research, Phase 0. Nothing is implemented.** There is no code, no running network and no release. Everything here is a design, a model or an experiment, and the authors are the only people who have reviewed it so far. See [known limitations](docs/limitations.md).

## What this is

QAI is an open research project. It asks whether independently operated systems (machines, AI agents, classical compute providers, quantum computing services) can delegate work to one another under machine-readable, cryptographically bound agreements, and produce evidence that a third party can check **offline**, without trusting a central operator.

The proposal is called the **Verifiable Computational Exchange (VCX)**. Its core object is the **Verifiable Execution Agreement (VEA)**. Messages are carried by the **QAI Exchange Protocol (QXP)**.

## What it is not

- **Not proof of correct computation.** A signed execution statement proves only that an executor's key asserted a result for an agreement. QAI reports separately which claims a bundle establishes, which it does not, and under which assumptions:
  - signed;
  - authorized;
  - attested;
  - reproduced;
  - output-checked;
  - statistically consistent;
  - proven.
- **Not a new format.** [Experiment X8](research/experiments/0002-x8-composition/README.md) found that VCX can be expressed as a **profile of existing standards**: in-toto/SLSA, IETF RATS (EAT, AR4SI, EAR) and SCITT. What QAI adds is the set of binding, applicability and reporting rules, plus their evaluation. Whether to keep a native encoding is open ([ADR-0026](docs/adr/0026-vcx-as-profile.md)).
- **Not quantum networking.** The quantum part is a compute-service interface with honest labelling of simulators. QAI does no quantum communication.

## Results so far

All results are author-run. Each can be rerun with the commands below.

| Check | Result |
|---|---|
| TLA+ executor lifecycle model ([`lifecycle.tla`](research/formal-models/lifecycle.tla)) | Safety and liveness hold over 224,008 states (bounded). 2 of 5 mutants not caught, explained in the [models README](research/formal-models/README.md) |
| TLA+ system model with an adversary ([`vcx.tla`](research/formal-models/vcx.tla)) | **8 safety and 2 liveness properties hold**:<br>• 6.6M states with one malicious executor<br>• 14.8M states with all executors honest<br><br>Also:<br>• **7 of 7 mutants caught**<br>• all 9 attack scenarios confirmed reachable<br><br>Bounds are small: 2 executors, 2 agreements |
| "An accepted signed statement means the job ran" | **Fails** with a malicious executor, as expected; holds when all are honest |
| CDDL schemas ([`spec/`](spec/README.md)) | 31 of 31 examples behave as expected. The validator accepts non-canonical CBOR, so the decoder must enforce canonical form |
| Experiment X8 ([report](research/experiments/0002-x8-composition/README.md)) | VCX is a profile. Stock verification detects 2 of 18 attack cases; the VCX rules detect 17 |

The [Phase 0 acceptance report](docs/phase-0-acceptance-report.md) concludes that **Phase 0 is not yet acceptable**. It still needs:
- independent review;
- acceptance of the ADRs;
- sign-off on the requirements.

## Independent review wanted

We are looking for reviewers in distributed systems and formal methods, applied security, and attestation or supply-chain standards. Read the [review request](docs/independent-review-request.md).

## Contributing

Review findings, reproduction reports and missing prior art are the most useful contributions at this stage. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to report them, and [SECURITY.md](SECURITY.md) for anything that would be a vulnerability in a future implementation. Taking part means following the [Code of Conduct](CODE_OF_CONDUCT.md).

## Repository map

| Path | Contents |
|---|---|
| [`docs/vision.md`](docs/vision.md) | Problem, aims and stages |
| [`docs/architecture.md`](docs/architecture.md) | Architecture: identity, discovery, VCX, protocol, quantum interface |
| [`docs/threat-model.md`](docs/threat-model.md) | Threats, trust assumptions, invariants |
| [`docs/limitations.md`](docs/limitations.md) | What QAI does not and cannot claim (normative for all project text) |
| [`docs/terminology.md`](docs/terminology.md) | Terms, including those shared with SCITT and RATS |
| [`docs/research-agenda.md`](docs/research-agenda.md) | Research questions, hypotheses, experiments |
| [`docs/adr/`](docs/adr/README.md) | Architecture Decision Records 0001–0026 |
| [`docs/phase-0-acceptance-report.md`](docs/phase-0-acceptance-report.md) | Phase 0 results, risks and recommendations |
| [`spec/`](spec/README.md) | Draft CDDL schemas, examples, negative test vectors |
| [`rfcs/`](rfcs/) | Draft protocol RFCs |
| [`research/formal-models/`](research/formal-models/README.md) | TLA+ models and check scripts |
| [`research/experiments/`](research/experiments/) | H1 desk-check, X8 composition test |
| [`research/reviews/`](research/reviews/) | CDDL, novelty and security-architecture reviews |
| [`research/literature-review/`](research/literature-review/prior-art-review.md) | Prior-art review and bibliography |
| [`ROADMAP.md`](ROADMAP.md) | Phases, acceptance criteria, founder decisions |

## Reproducing the checks

```bash
gem install cddl cbor-diag
```

```bash
spec/tools/validate.sh
```

```bash
research/formal-models/check.sh
```

```bash
TLC_HEAP=10g research/formal-models/check_vcx.sh all
```

```bash
research/experiments/0002-x8-composition/run.sh
```

You need TLC (`tla2tools.jar`) and Java for the models. The scripts look for the jar at `~/.local/lib/tlaplus/tla2tools.jar` (set `TLA2TOOLS` if yours is elsewhere) and fall back to Homebrew's OpenJDK if `java` cannot run. `validate.sh` finds `cddl` and `diag2cbor.rb` in Ruby's gem directory even when it is not on `PATH`. X8 also needs a python3 with `cryptography` and `protobuf`; `run.sh` picks the first one it finds, or set `PYTHON`. It keeps the pinned, hash-checked sources in `~/.cache/qai-x8-vendor` and downloads (with `protoc`) only when they are missing. If your network blocks the downloads, run `fetch.sh <folder>` on another machine and pass that folder to `run.sh`. Each script exits non-zero if any result differs from the expected one, and the `checks` workflow runs all but the long `vcx.tla` runs on every pull request. Tool versions and run times are in the [acceptance report](docs/phase-0-acceptance-report.md).

## Licence

Licensing follows founder decision D3:

- **Code and machine-readable artifacts** are licensed under the [Apache License 2.0](LICENSE): schemas, examples, test vectors, formal models, scripts and experiment harnesses.
- **Specifications and documentation** are licensed under [CC BY 4.0](LICENSE-CC-BY-4.0). Code snippets inside them are also available under Apache-2.0.

[`NOTICE`](NOTICE) maps each path to its licence and lists two CDDL files transcribed from IETF documents. The licences were added on 2026-11-30, **before the legal review D3 calls for**. That review may still change the snippet dual-licensing, the handling of transcribed IETF material, and DCO versus CLA.

## Name

"QAI" is the project's working brand; a trademark search is still pending. The protocol was renamed from QNP to QXP ([ADR-0015](docs/adr/0015-rename-qnp-to-qxp.md)), because QNP already names a quantum-network protocol. "Quantum–AI Internet" is no longer used, because "quantum internet" means entanglement-distribution networks ([RFC 9340](https://www.rfc-editor.org/info/rfc9340)).
