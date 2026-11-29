# ADR 0010: No blockchain, token or ledger

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [RFC 0001](../../rfcs/0001-design-principles.md) P15 and unresolved question 1 |

## Context

Many decentralized-compute projects bind verification to a blockchain or token. QAI's requirements (offline verification, per-verifier trust anchors, federation) do not need global consensus, and a ledger would add cost, governance and a dependency on one network.

## Decision

QAI introduces no blockchain, ledger, token or cryptocurrency. An accepted RFC that shows a requirement that cannot reasonably be met otherwise is the only route to change this. Append-only transparency logs (SCITT/CT-style Merkle logs) are **not** blockchains under this ADR and remain allowed (see ADR-0013).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Ledger-anchored evidence | Gives global ordering and anti-equivocation. Transparency logs give the needed anti-equivocation property without consensus or tokens |
| Token-based incentives for executors | Payment and incentives are out of scope for Alpha and Beta |

## Consequences

- **Positive:** no consensus cost; no token governance; neutral to any one network.
- **Negative:** no built-in payment or incentive layer; equivocation detection waits for transparency logging in Beta.

## Evidence needed / review trigger

Accept at Phase 1 review.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
