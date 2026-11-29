# ADR 0001: Record decisions as ADRs; use RFCs for protocol changes

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [RFC 0001](../../rfcs/0001-design-principles.md) P16, P19 |

## Context

QAI will make many design decisions before any code exists. Reviewers, later contributors and independent implementers need to see what was decided, what was rejected and why. RFC 0001 (P16) already requires protocol behavior to be specified in RFCs before it is stable. Implementation and architecture decisions that are not wire-visible need a lighter record.

## Decision

1. Architecture and implementation decisions are recorded as ADRs in `docs/adr/NNNN-short-title.md`, using the template in [README.md](README.md).
2. Anything **wire-visible or normative** (message formats, object schemas, verifier semantics, registries) goes through an RFC in `rfcs/`. An ADR may record *why* an RFC takes a direction, but it never replaces the RFC.
3. ADR statuses: *Proposed*, *Accepted*, *Rejected*, *Deprecated*, *Superseded by NNNN*.
4. Once an ADR is *Accepted*, only its status line and a changelog line may change. A new decision that replaces it is a new ADR that supersedes it.
5. An ADR moves from *Proposed* to *Accepted* only after review by someone other than its author, in line with the [ROADMAP](../../ROADMAP.md) gate rule.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Wiki or informal discussion threads | Not versioned with the code. Decisions get lost, and rejected options are not recorded |
| RFCs for everything | Too heavy for internal choices such as the storage engine. It would slow down the RFC process for wire-visible work |

## Consequences

- **Positive:** a reviewable decision trail; rejected alternatives stay visible; independent implementers can tell normative rules (RFCs) from implementation choices (ADRs).
- **Negative:** process overhead. Small decisions may be skipped, so reviewers should ask for an ADR when a pull request makes a lasting architectural choice.

## Evidence needed / review trigger

Accept when an external reviewer agrees the ADR/RFC split is clear enough to apply. No experiment needed.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
