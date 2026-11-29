# ADR 0013: SCITT-compatible transparency anchoring (Beta)

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.3, §7.7](../architecture.md#77-failure-handling-disputes-recovery); [threat model](../threat-model.md) T20, T26; H8 |

## Context

Without a transparency log, a compromised coordinator or executor can show different evidence to different verifiers (equivocation). IETF SCITT defines how signed statements are registered on transparency services and how inclusion receipts are issued.

## Decision

1. In Beta, Evidence Bundles (or their Execution Statements) may be registered as SCITT Signed Statements, and the resulting SCITT Receipts carried in the bundle.
2. QAI does not define its own transparency log format.
3. The bare word "receipt" in QAI documents means only a SCITT inclusion receipt. QAI's own object is always called an Execution Statement.
4. Alpha has no transparency anchoring. Equivocation is documented as undetected in Alpha.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Custom Merkle log | Duplicates SCITT and Certificate Transparency |
| Ledger anchoring | Excluded by ADR-0010 |

## Consequences

- **Positive:** reuses a standard; enables equivocation detection.
- **Negative:** depends on SCITT's publication status (RFC number unconfirmed on 2026-11-29) and on the availability of transparency services.

## Evidence needed / review trigger

Beta: H8 full (equivocation detected with transparency anchoring).

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
