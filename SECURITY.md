# Security policy

## Status

QAI is Phase 0 research. **There is no implementation, release or running service**, so there are no supported versions and nothing to patch.

## What to report privately

Report privately anything that would become a vulnerability once the design is implemented. For example:

- an attack on agreement binding, such as transplantation, substitution or replay, that binding rules B1–B5 do not stop;
- a flaw in key use, such as the reuse of the node key for TLS and COSE (ADR-0023);
- a way to make a verifier accept evidence for a claim it does not support.

Use GitHub's private vulnerability reporting: **[Report a vulnerability](https://github.com/jersonboydmilan/qai-exchange/security/advisories/new)** (Security tab → *Report a vulnerability*). Please do not open a public issue for these.

Include the affected documents or models, the attack or reasoning, and any trace or proof of concept. The maintainers will acknowledge the report, agree a disclosure timeline with you, and credit you unless you prefer otherwise.

## What can be public

Design weaknesses that give no practical advantage to an attacker, such as gaps in the threat model, missing assumptions or overstated wording, can be filed as ordinary issues with the *Review finding* form.
