# ADR 0014: Offline verifier as a separate crate with no network dependencies

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.6](../architecture.md#76-evidence-and-assurance-model); RFC 0001 P8; H2 |

## Context

The central claim of QAI is that a third party can evaluate evidence without contacting the coordinator, the executor or any QAI service. If the verifier can open network connections, that claim depends on code review rather than on construction.

## Decision

1. `qai-verifier` is its own crate. It depends on `qai-core`, `qai-codec` and evidence types, and on nothing that performs networking.
2. A `cargo-deny` ban list enforces this in CI.
3. Inputs are an Evidence Bundle, the workload artifacts (or their digests) and a trust-anchor set. Revocation is evaluated against the newest list the verifier holds, and the list's age is reported as an assumption.
4. `qai-cli verify` wraps the crate for command-line use.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Verifier inside the node | Easy to call network services by accident; ties verification to running a node |

## Consequences

- **Positive:** offline verification is enforced by the dependency graph; the verifier is small enough to audit and to reimplement.
- **Negative:** the verifier cannot fetch fresh revocation data, so freshness is an assumption the report must state.

## Evidence needed / review trigger

Phase 4: H2 (the verifier evaluates the corpus correctly in a network-isolated container).

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
