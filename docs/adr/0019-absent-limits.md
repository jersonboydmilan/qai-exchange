# ADR 0019: An absent limit means the executor's configured maximum, never unlimited

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [CDDL review](../../research/reviews/0001-cddl-review.md) C3; RFC 0001 P14 |

## Context

`resource-limits` fields are optional, and a VEA may carry `{}`. Without a rule, "no limit stated" could be read as "no limit", which would let a requester bypass resource bounds.

## Decision

1. For every limit an executor type supports, an absent value means the **executor's configured maximum** for that limit.
2. Executors MUST have a configured maximum for every limit they support. There is no "unlimited" value.
3. A VEA whose stated limit exceeds the executor's maximum or a grant caveat is rejected, not clamped.
4. The Execution Statement's measured usage is always reported, so a verifier can see the limits actually applied.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Make every limit mandatory | Verbose, and class-specific limits would become mandatory core fields (conflicts with H1) |
| Clamp over-limit requests | Silent changes to agreed terms; the requester signed something else |

## Consequences

- **Positive:** bounded by construction (P14); no silent clamping.
- **Negative:** the effective limit depends on executor configuration, which the requester may not know in advance. Advertisements should publish maxima (RFC 0004).

## Evidence needed / review trigger

Phase 2 vectors: empty limits; over-maximum limits.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
