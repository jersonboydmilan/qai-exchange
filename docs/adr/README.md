# Architecture Decision Records

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 0 |
| Date | 2026-11-29 |

ADRs record architecture and implementation decisions. Wire-visible and normative behavior is specified in [RFCs](../../rfcs/), not here (see [ADR-0001](0001-record-decisions.md)). An ADR becomes *Accepted* only after review by someone other than its author.

These ADRs were split out of [architecture §15](../architecture.md#15-initial-architecture-decision-records-status-proposed-except-0015-accepted). Their content expands that table and does not change any decision in it.

## Index

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-record-decisions.md) | Record decisions as ADRs; use RFCs for protocol changes | Proposed |
| [0002](0002-rust-workspace.md) | Rust workspace, pinned MSRV, `forbid(unsafe_code)` in QAI crates | Proposed |
| [0003](0003-deterministic-cbor-cose.md) | Deterministic CBOR and COSE for all signed objects; hash received bytes | Proposed |
| [0004](0004-quic-transport.md) | QUIC as first transport, behind a trait; no new transport protocol | Proposed |
| [0005](0005-signature-suites.md) | Ed25519 baseline; optional Ed25519 + ML-DSA-65 dual signatures | Proposed |
| [0006](0006-wasm-deterministic-profile.md) | Wasmtime with a deterministic profile for CPU workloads | Proposed |
| [0007](0007-openqasm-seeded-simulator.md) | OpenQASM 3 subset and a seeded state-vector simulator | Proposed |
| [0008](0008-policy-engine.md) | Cedar for local policy evaluation (pending spike) | Proposed |
| [0009](0009-capability-grants.md) | Native COSE-signed capability grants with attenuating delegation | Proposed |
| [0010](0010-no-blockchain.md) | No blockchain, token or ledger | Proposed |
| [0011](0011-sqlite-store.md) | SQLite per node | Proposed |
| [0012](0012-rats-eat-attestation.md) | RATS vocabulary and EAT formats for attestation | Proposed |
| [0013](0013-scitt-transparency.md) | SCITT-compatible transparency anchoring (Beta) | Proposed |
| [0014](0014-offline-verifier.md) | Offline verifier as a separate crate with no network dependencies | Proposed |
| [0015](0015-rename-qnp-to-qxp.md) | Rename the protocol from "QNP" to QXP (QAI Exchange Protocol) | Accepted |
| [0016](0016-cpu-ai-inference.md) | Alpha AI inference on CPU with a deterministic runtime; GPU deferred | Proposed |
| [0017](0017-closed-signed-objects.md) | Signed VCX objects are closed per schema version | Proposed |
| [0018](0018-no-state-for-unauthenticated-offers.md) | Unauthenticated offers create no executor state | Proposed |
| [0019](0019-absent-limits.md) | An absent limit means the executor's configured maximum, never unlimited | Proposed |
| [0020](0020-single-redundancy-source.md) | State redundancy only as a claim requirement | Proposed |
| [0021](0021-requester-fixed-seed.md) | Seeded-stochastic workloads use a requester-fixed seed | Proposed |
| [0022](0022-credentials-at-claimed-time.md) | Credentials are evaluated at the signer's claimed time | Proposed |
| [0023](0023-node-key-tls-reuse.md) | Node key may sign both TLS handshakes and COSE objects (pending symbolic analysis) | Proposed |
| [0024](0024-consumed-id-retention.md) | Consumed agreement-ids are retained until validity end plus skew; records may be garbage-collected | Proposed |
| [0025](0025-artifact-mismatch-handling.md) | On workload-digest mismatch, consume the agreement and emit a Failed statement | Proposed |
| [0026](0026-vcx-as-profile.md) | Represent VCX objects natively, or as a profile of in-toto/SLSA, EAR and SCITT (open; found by experiment X8) | Proposed |
| [0027](0027-offline-capable-overlay.md) | Build QXP as an offline-capable overlay network, and start implementing it (founder decision D7) | Accepted |
| [0028](0028-overlay-link-security-and-abuse-limits.md) | Encrypt overlay links (Noise NN + Ed25519 binding) and bound what a peer can make a node do | Accepted |
| [0029](0029-blackhole-resistant-routing.md) | Hop-count hash chains and receipt-driven multipath to resist blackhole relays | Accepted |
| [0030](0030-serial-and-radio-links.md) | Links over serial ports and radio modems, for machines with no IP network | Accepted |
| [0031](0031-large-files-mirrors-and-signed-names.md) | Large files in a hash tree, content-addressed mirrors, and names signed under the owner's key | Accepted |
| [0032](0032-remote-jobs-with-signed-receipts.md) | Remote jobs over the overlay with signed requests and receipts (overlay side of O13; not VCX) | Accepted |

## Template

Copy this for a new ADR. Use the next free number.

```markdown
# ADR NNNN: <decision in one line>

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | YYYY-MM-DD |
| Deciders | <names or roles> |
| Related | <RFCs, ADRs, architecture sections, hypotheses> |

## Context
What forces the decision. Facts, with sources; label hypotheses as such.

## Decision
What is decided, as numbered rules.

## Alternatives considered
| Alternative | Why not chosen |
|---|---|

## Consequences
Positive and negative, including new risks and limitations.

## Evidence needed / review trigger
What must be shown before acceptance, or what would reopen the decision.

## Changelog
- YYYY-MM-DD: Proposed.
```
