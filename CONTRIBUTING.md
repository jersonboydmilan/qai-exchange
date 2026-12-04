# Contributing to QAI

QAI is in **Phase 0: research and validation**. Nothing is implemented, and no implementation code will be accepted until Phase 1 is approved (see the [ROADMAP](ROADMAP.md)). What helps most right now is critical reading.

## What we need most

1. **Review findings.** Anything in the design, models, schemas, evidence wording or decision records that is wrong, overstated, missing or already done elsewhere. Use the *Review finding* issue form. The [independent review request](docs/independent-review-request.md) lists the scope and the questions we most need answered.
2. **Reproduction reports.** Rerun a check from the [README](README.md#reproducing-the-checks) and tell us if it does not give the documented result. Use the *Check does not reproduce* issue form.
3. **Prior art we missed.** Open an issue with the reference and how it overlaps; the [prior-art review](research/literature-review/prior-art-review.md) lists what we have.
4. **Overclaiming.** Any sentence that presents a signature, attestation or reproduction as proof of correct computation breaks [docs/limitations.md](docs/limitations.md). Please report it.

Anything that would be a vulnerability in a future implementation goes through [private reporting](SECURITY.md), not a public issue.

## Pull requests

**Licence first.** Until a `LICENSE` file is in the repository root, we cannot merge content contributions: please open an issue instead, and we will credit you when we act on it. Once the licence files are in place, contributions are accepted under the same licences as the files they change, as set out in `NOTICE` (inbound = outbound).

When pull requests are open:

- Open an issue first for anything larger than a typo, so we can agree the approach.
- Keep each pull request to one change, and fill in the template.
- Rerun every check the change can affect and paste the summary lines. Every result quoted in the docs must come from a command that anyone can rerun.
- Record design decisions as an ADR in [`docs/adr/`](docs/adr/README.md). ADRs move from Proposed to Accepted only after review by someone other than their author.
- Follow [docs/limitations.md](docs/limitations.md) and [docs/terminology.md](docs/terminology.md). Write plain English with British spelling (licence, behaviour).
- Sign off each commit to certify the [Developer Certificate of Origin](https://developercertificate.org/): `git commit -s`.
- Write commit subjects in the imperative mood, under 72 characters.

## Running the checks

The commands and their requirements are in the [README](README.md#reproducing-the-checks). The `checks` workflow runs the schema validation, the lifecycle model, experiment X8, shellcheck and an internal link check on every pull request. The long `vcx.tla` runs are manual: start the workflow with **Run workflow** and tick the `vcx` box.

## Conduct

Everyone taking part is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
