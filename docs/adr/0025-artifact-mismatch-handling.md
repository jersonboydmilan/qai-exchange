# ADR 0025: On workload-digest mismatch, consume the agreement and emit a Failed statement

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | Binding rule B2; [`vcx.tla`](../../research/formal-models/vcx.tla) `RefuseSubstituted`; threat model T5 |

## Context

If the artifact an executor loads does not hash to the agreed digest, the executor must not run it (B2). Not yet decided: what happens to the agreement afterwards.

## Decision

1. The executor does not execute, consumes the agreement-id, and emits an Execution Statement with outcome `["failed", "artifact-mismatch"]` whose key 5 is the digest it actually loaded.
2. The requester may issue a new agreement (`supersedes`) once the artifact source is fixed.
3. A verifier never establishes `CLAIMED-EXECUTION` for such a statement, because the loaded digest differs from the agreed one.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Retry the fetch under the same agreement | Lets an attacker who controls the artifact source keep the agreement in limbo; a fresh agreement is clearer |
| Fail silently | The requester gets no evidence of the substitution |

## Consequences

- **Positive:** the substitution itself becomes signed evidence.
- **Negative:** a transient fetch error costs a new agreement.

## Evidence needed / review trigger

Modelled in `vcx.tla`.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
