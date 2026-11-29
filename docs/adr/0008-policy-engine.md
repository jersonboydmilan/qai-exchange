# ADR 0008: Cedar for local policy evaluation (pending spike)

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §14](../architecture.md#14-repository-architecture-proposed-changes-to-the-initial-layout) (`qai-policy`); ROADMAP D4; RFC 0001 P2 |

## Context

Each executor evaluates a local deny-by-default policy before accepting a VEA. The policy language must be deterministic and fail closed, and ideally it should support formal analysis of policies.

## Decision

**Proposed:** use Cedar (Rust, Apache-2.0) for local policy evaluation, subject to a Phase 1 spike that compares it against a minimal native evaluator. The spike writes the same policy set (grant caveats, resource limits, backend-kind conditions, peer allow-lists) in both and compares expressiveness, dependency size, error behavior and analysis tooling. The result becomes this ADR's final decision.

## Alternatives considered

| Alternative | Why not chosen yet |
|---|---|
| Native minimal rule evaluator | Smallest attack surface; no formal analysis tooling. Remains the spike's comparison point |
| OPA / Rego | General and widely used; harder to analyze formally; Go runtime or Wasm embedding |

## Consequences

- **Positive (Cedar):** deny-by-default semantics; published formal analysis; Rust-native.
- **Negative (Cedar):** an external dependency in the authorization path; its data model may need adaptation to QAI grant caveats.

## Evidence needed / review trigger

Phase 1 spike report, recorded in `research/experiments/`.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
