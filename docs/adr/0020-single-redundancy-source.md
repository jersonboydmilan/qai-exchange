# ADR 0020: State redundancy only as a claim requirement

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [CDDL review](../../research/reviews/0001-cddl-review.md) C4; [`spec/cddl/vea.cddl`](../../spec/cddl/vea.cddl) |

## Context

The Phase 1 VEA can say "two statements from two trust domains" twice: in key 13 (`redundancy {k, d}`) and in the verification requirement `["REPRODUCED", k, d]` (key 11). The two can disagree, and the schema cannot stop that.

## Decision

**Proposed:** remove VEA key 13. The requirement `["REPRODUCED", k, d]` in key 11 is the single statement of redundancy. Scheduling code derives how many sub-agreements to issue from it. Until this ADR is accepted, the schema keeps key 13, and a VEA in which the two disagree MUST be rejected.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Keep both, with a consistency rule | Two sources of truth for one fact |
| Keep key 13 only | Redundancy is a verification requirement; keeping it with the other requirements is clearer |

## Consequences

- **Positive:** one source of truth.
- **Negative:** a schema change to the draft VEA (no implementations exist, so the cost is low now).

## Evidence needed / review trigger

Accept or reject at the Phase 0 architecture review.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
