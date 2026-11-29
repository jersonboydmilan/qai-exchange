# ADR 0022: Credentials are evaluated at the signer's claimed time

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [RFC 0002 §6.3, §11.2](../../rfcs/0002-node-identity.md#112-backdating-with-a-compromised-key-threat-t32); threat model T32 |

## Context

Credentials are short-lived (hours to days). Evidence must stay verifiable for years. If a verifier checked credentials at verification time, almost all evidence would fail once credentials expire. If it checks them at the time the signer claims, an attacker holding a compromised key can backdate new objects to before the revocation.

## Decision

**Proposed:** evaluate credentials at the signer's claimed time, and always report this as an assumption ("signing time as claimed by signer") in the Verification Report. In Beta, transparency-log inclusion time (ADR-0013) bounds the real signing time and removes the assumption for anchored objects.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Evaluate at verification time | Old evidence becomes unverifiable |
| Require a trusted timestamp (RFC 3161 TSA) on every statement | Adds an online dependency at signing time; a reasonable Beta option alongside transparency logs |

## Consequences

- **Positive:** long-lived evidence stays verifiable offline.
- **Negative:** backdating by a compromised key is **undetected in Alpha** (T32). This is a known, documented gap.

## Evidence needed / review trigger

Reviewer judgement at the Phase 0 architecture review; revisit when ADR-0013 is implemented.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
