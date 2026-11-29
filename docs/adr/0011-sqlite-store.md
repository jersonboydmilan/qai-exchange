# ADR 0011: SQLite per node

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §13](../architecture.md#13-storage-and-observability); binding rule B5; [threat model](../threat-model.md) T10, T26; NFR-7 |

## Context

Each node stores identities, trust anchors, agreements and their states, consumed agreement IDs, statements, bundles and an audit log. Binding rule B5 (each agreement ID executed at most once) needs a durable, transactional record of consumed IDs that survives crashes.

## Decision

1. Each node uses an embedded SQLite database via `rusqlite`.
2. The consumed-ID insert and the transition to `Running` happen in one transaction committed with durable settings (WAL with `synchronous=FULL` or equivalent) **before** execution starts.
3. The audit log is an append-only table in which each row includes the hash of the previous row (tamper-evident locally, not tamper-proof).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Embedded key-value stores (sled, redb) | Smaller, but ad-hoc querying and migrations are harder; sled's maintenance status is a concern |
| PostgreSQL | Needs a separate server; excessive for a single node |

## Consequences

- **Positive:** zero-ops, transactional, widely understood, easy to inspect.
- **Negative:** single writer per node; not a distributed database; a node that controls its own store can rewrite its audit log (anchoring is Beta).

## Evidence needed / review trigger

Phase 3: crash-injection test showing that a crash between accept and start never leads to a second execution of the same agreement ID.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
