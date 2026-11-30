# ADR 0015: Rename the protocol from "QNP" to QXP (QAI Exchange Protocol)

| Field | Value |
|---|---|
| Status | **Accepted** |
| Date | 2026-11-29 (reconfirmed 2026-11-30: a proposed provisional name "QAI Protocol" was considered and declined; QXP stands) |
| Deciders | QAI maintainers (founder decision D1) |
| Related | [ROADMAP](../../ROADMAP.md) D1; [prior-art review §12](../../research/literature-review/prior-art-review.md#12-naming-review); [architecture §10](../architecture.md#10-qai-protocol-qxp-qai-exchange-protocol) |

## Context

The protocol's working name was "QNP (Quantum Network Protocol)". That name already belongs to a peer-reviewed quantum-networking data-plane protocol: Kozlowski, Dahlberg, Wehner, *Designing a Quantum Network Protocol*, CoNEXT 2020. That work comes from the research community QAI cites, so reusing the name would mislead exactly the readers QAI most needs, and QAI's protocol is classical.

## Decision

The protocol is named **QXP (QAI Exchange Protocol)**. Every QAI document, RFC, registry, crate and identifier uses QXP. "QNP" appears only when referring to the old working name or to Kozlowski et al.'s protocol.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Keep "QNP" with a disclaimer | Disclaimers do not travel with the name; confusion would persist |
| "VCX Protocol" | Ties the wire protocol to one subsystem; the protocol also carries identity and discovery messages |

## Consequences

- **Positive:** removes a direct name collision in the target research community.
- **Negative:** no trademark clearance has been done for QXP or QAI ([limitations §7.3](../limitations.md)). A web search on 2026-11-29 found no existing protocol named QXP; `.qxp` is the QuarkXPress file extension, an unrelated domain.

## Evidence needed / review trigger

Accepted. Trademark clearance before the first public release remains open.

## Changelog

- Proposed and accepted 2026-11-29 (founder decision D1).
