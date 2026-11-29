# ADR 0024: Consumed agreement-ids are retained until validity end plus skew; records may be garbage-collected

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | Binding rule B5; [`vcx.tla`](../../research/formal-models/vcx.tla) `GC`, `NoDuplicateExec`; [ADR-0011](0011-sqlite-store.md) |

## Context

Executors cannot keep every finished agreement record forever. The adversarial model shows that once a finished record is deleted, a replayed offer for the same agreement-id looks new, and only the separate consumed-id set prevents a second execution.

## Decision

1. Agreement records in terminal states MAY be garbage-collected at any time.
2. Consumed agreement-ids MUST be retained at least until the agreement's `exp` plus the clock-skew tolerance. After that, the validity check alone rejects replays.
3. The consumed-id insert and the transition to `Running` commit in one transaction (ADR-0011).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Retain all records forever | Unbounded storage |
| Retain consumed ids forever | Unbounded; unnecessary once `exp` has passed |

## Consequences

- **Positive:** bounded storage with replay protection.
- **Negative:** correctness after `exp` relies on clocks within the skew bound (TA-3).

## Evidence needed / review trigger

Model-checked in `vcx.tla` with GC enabled (see the [formal-models README](../../research/formal-models/README.md)). The model does not include clock skew.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
