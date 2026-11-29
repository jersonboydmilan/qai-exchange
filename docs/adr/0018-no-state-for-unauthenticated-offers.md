# ADR 0018: Unauthenticated offers create no executor state

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [`vcx.tla`](../../research/formal-models/vcx.tla) `RecvOffer`; threat model T7, T13 |

## Context

While writing the adversarial model, a design gap appeared: if an executor stores *any* incoming offer, even one whose requester signature fails, as a `Rejected` record under its agreement-id, an attacker who learns or guesses an agreement-id can send a forged offer first. The executor then holds a terminal `Rejected` record for that id and ignores the genuine offer (agreement-ID squatting, a denial of service).

## Decision

1. An executor verifies the requester's signature and the audience (executor ID) **before** creating any record for an agreement-id.
2. Offers that fail authentication are dropped. They may be counted or logged for rate-limiting, but never keyed by the claimed agreement-id.
3. Authenticated offers that fail policy, grant or validity checks are recorded as `Rejected`.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Record every offer, then deduplicate | Enables ID squatting |
| Key records by (agreement-id, requester key) | Mitigates squatting, but still lets unauthenticated input consume storage |

## Consequences

- **Positive:** removes the squatting attack; unauthenticated input cannot create durable state.
- **Negative:** forged offers leave no per-agreement trace, so audit relies on aggregate counters.

## Evidence needed / review trigger

Modelled in `vcx.tla` (forged offers never create state). Phase 3: negative test for squatting.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
