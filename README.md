# QAI

[![checks](https://github.com/jersonboydmilan/qai-exchange/actions/workflows/checks.yml/badge.svg)](https://github.com/jersonboydmilan/qai-exchange/actions/workflows/checks.yml)
![status: Phase 0 research](https://img.shields.io/badge/status-Phase%200%20research-orange)
[![independent review: wanted](https://img.shields.io/badge/independent%20review-wanted-blue)](docs/independent-review-request.md)

**A network that works with or without the internet, and an open computational exchange on top of it.**

> **Status:**
> - **QXP overlay: a working prototype (0.1.0).** You can run it today. See [getting started](docs/getting-started.md).
> - **VCX exchange: research (Phase 0).** Not implemented.
>
> Nothing has been reviewed by anyone other than the authors. See [known limitations](docs/limitations.md).

## Use it now: the QXP overlay

The QXP overlay is a self-addressed network ([ADR-0027](docs/adr/0027-offline-capable-overlay.md)):
- **Addresses come from keys.** No ISP, DNS, certificate authority or central server is involved.
- **Messages and pages are end-to-end encrypted** and relayed hop by hop.
- **Routes are learned automatically**, and are repaired when a node disappears.
- **Messages wait** while the recipient is unreachable.
- **It runs anywhere nodes share a link:** a Wi-Fi router with no internet, a cable, the internet itself, or a serial line or radio with no IP at all.
- **Robots, drones and sensors can join without IP.** `--serial` runs a link over a UART, a drone telemetry radio, a LoRa modem or Bluetooth serial, so a robot behind a radio is reachable by its key from anywhere its base station connects to ([getting started §11](docs/getting-started.md#11-robots-drones-and-sensors-serial-and-radio-links)).
- **Large files spread from node to node.** `qxp blob` publishes maps, models and firmware under the hash of their contents. Any node that has a copy serves it, every piece is checked, and downloads resume after an outage. Names like `hq/maps/site-3` are signed by the owner's key ([getting started §12](docs/getting-started.md#12-large-files-mirrors-and-names)).
- **Robots can hand heavy work to a machine nearby.** `qxp job run` asks another node to run one of the services its operator installed (path planning, detection) on your files. The result comes back with a receipt signed by the executor, which anyone can check offline; jobs survive radio outages and restarts ([getting started §13](docs/getting-started.md#13-run-jobs-on-another-machine)). This is a signed record, not VCX evidence.

```bash
cargo build --release
```

```bash
target/release/qxp run --name alice
```

Release binaries for Linux, macOS and Windows will be on the releases page, with checksums, a signed provenance attestation and reproducible builds; [getting started §1](docs/getting-started.md#1-install) shows how to check them. None is published yet.

Then open http://127.0.0.1:4280/ for your inbox, the send box, the nodes you can reach and a site browser. On a LAN, nodes find each other automatically; elsewhere, add `--peer HOST:4242`. Put files in `~/.qxp/site/` to publish a website that others open at `http://127.0.0.1:4280/qxp/<your-address>/`.

Tests (69: unit, multi-node integration over loopback, and adversarial tests: eavesdropper, tampering relay, garbage peer, connection flood, Sybil flood, blackhole relay, fuzzed decoders, restarts and expiry, a two-node field test, simulated lossy radio links including a robot–radio–base–TCP–operator chain and an intruder on the radio channel, and large files: a lying mirror, name rollback, a download resumed after a restart, and a map fetched over a lossy radio across an outage; and remote jobs: strangers refused, forged and swapped receipts caught, jobs surviving restarts on either side and a radio outage):

```bash
cargo test
```

**What it does not do yet:**
- It hides content from everyone and metadata from link observers, but relays still see who talks to whom. No anonymity.
- A malicious relay is routed around only if another honest path exists; retries add delay.
- No independent security review. What is defended, and what is not: [overlay threat model](docs/overlay-threat-model.md).
- Messages to a node that stays offline more than 7 days expire undelivered.
- Serial and radio links are point to point and tested only with simulated radios and pseudo-terminals, not real radio hardware yet. A radio transmitter can be seen, located and jammed.
- Anyone who has a blob's id can download it, and the node serving it sees who asked. Encrypt private files first. Downloaded blobs stay until removed; there is no quota.
- A job receipt is the executor's word: it does not prove the program ran or the result is right. Job services are not sandboxed.
- LAN discovery is verified only between Linux hosts on virtual LANs with no internet ([O7 report](research/experiments/0003-o7-lan-field-test/README.md)). A run on two real machines is still to do: `qxp fieldtest` records one.

Full list: [limitations §8](docs/limitations.md#8-qxp-overlay-prototype). Plan: [ROADMAP Track O](ROADMAP.md#track-o-qxp-overlay-network--prototype-running).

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
- **Not a replacement for physical links.** QXP needs some shared link between nodes; it removes the dependence on ISPs and central services, not on cables or radio.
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
| [`crates/qxp/`](crates/qxp/) | **QXP overlay** (Rust): identity, links, routing, E2E encryption, messaging, sites, gateway, CLI |
| [`docs/getting-started.md`](docs/getting-started.md) | Install and use the overlay |
| [`docs/vision.md`](docs/vision.md) | Problem, aims and stages |
| [`docs/architecture.md`](docs/architecture.md) | Architecture: identity, discovery, VCX, protocol, quantum interface |
| [`docs/threat-model.md`](docs/threat-model.md) | Threats, trust assumptions, invariants |
| [`docs/limitations.md`](docs/limitations.md) | What QAI does not and cannot claim (normative for all project text) |
| [`docs/terminology.md`](docs/terminology.md) | Terms, including those shared with SCITT and RATS |
| [`docs/research-agenda.md`](docs/research-agenda.md) | Research questions, hypotheses, experiments |
| [`docs/adr/`](docs/adr/README.md) | Architecture Decision Records 0001–0029 |
| [`docs/phase-0-acceptance-report.md`](docs/phase-0-acceptance-report.md) | Phase 0 results, risks and recommendations |
| [`spec/`](spec/README.md) | Draft CDDL schemas, examples, negative test vectors |
| [`rfcs/`](rfcs/) | Draft protocol RFCs |
| [`research/formal-models/`](research/formal-models/README.md) | TLA+ models and check scripts |
| [`research/experiments/`](research/experiments/) | H1 desk-check, X8 composition test, O7 LAN field test |
| [`research/reviews/`](research/reviews/) | CDDL, novelty and security-architecture reviews |
| [`research/literature-review/`](research/literature-review/prior-art-review.md) | Prior-art review and bibliography |
| [`scripts/release-build.sh`](scripts/release-build.sh) | Reproducible release build of `qxp`, used by CI and by anyone checking a release |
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
