# ADR 0004: QUIC as first transport, behind a trait; no new transport protocol

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §11](../architecture.md#11-transport); RFC 0001 P6; NFR-3; [threat model](../threat-model.md) T9, T12 |

## Context

QAI's open research questions are about agreement semantics and evidence, not about moving bytes. QUIC (RFC 9000/9001) already gives multiplexed streams, TLS 1.3, connection migration and congestion control. rustls supports hybrid X25519MLKEM768 key exchange.

## Decision

1. QAI defines no new transport protocol.
2. A `Transport` trait (connect, accept, open bidirectional stream, close) separates protocol semantics from transport (`qai-transport`, split from `qai-protocol`).
3. First implementations: `quic` (quinn + rustls, mutual TLS with node-key-bound raw public keys or self-signed certificates, X25519MLKEM768 preferred) and `memory` (deterministic in-process transport for tests, partitions and loss).
4. Evidence objects are self-authenticating and do not depend on the session, so they may also move by file or store-and-forward.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| libp2p | Brings its own peer identity, multiplexing and discovery model, which overlaps with and could conflict with QAI identity. NAT traversal is attractive; reconsider for Beta discovery |
| TCP + TLS 1.3 | Head-of-line blocking across streams. Kept as a future fallback adapter for networks that block UDP |
| Custom transport | Large attack and maintenance surface with no research benefit |

## Consequences

- **Positive:** mature security; hybrid PQ key exchange without QAI-specific crypto; transport independence enforced by crate boundaries.
- **Negative:** UDP is blocked on some networks; a TCP+TLS fallback will be needed for wider deployment.

## Evidence needed / review trigger

Phase 3: the same protocol conformance suite passes over both `memory` and `quic` transports.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
