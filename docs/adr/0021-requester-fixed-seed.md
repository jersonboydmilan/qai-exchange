# ADR 0021: Seeded-stochastic workloads use a requester-fixed seed

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | Threat model T31; [`spec/cddl/workload.cddl`](../../spec/cddl/workload.cddl); [H1 desk-check](../../research/experiments/0001-h1-desk-check.md) F4 |

## Context

In the Phase 0 sketch the executor recorded the seed it used. An executor that chooses the seed can run many seeds and report the outcome it prefers (seed grinding), and a re-execution with the same seed would then *confirm* the biased result.

## Decision

1. A `seeded-stochastic` Workload Descriptor MUST carry the seed (key 8). The schema enforces presence (and absence for other classes).
2. The Execution Statement's seed MUST equal it. A verifier treats a mismatch as `CLAIMED-EXECUTION = failed`.
3. `STATISTICALLY-CONSISTENT` checks use sub-agreements with different, requester-chosen seeds.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Seed derived from the agreement-hash | Also prevents executor grinding and needs no extra field, but the requester could still grind by varying the nonce; and it hides the seed from casual inspection. Kept as an option if a reviewer prefers it |
| Executor-chosen seed | Allows grinding (T31) |

## Consequences

- **Positive:** removes executor seed grinding.
- **Negative:** the requester can grind seeds before offering. That only harms the requester's own result.

## Evidence needed / review trigger

Already in the Phase 1 schema (validated 2026-11-29). Phase 2: vector with mismatching statement seed.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
