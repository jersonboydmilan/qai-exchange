# ADR 0023: Node key may sign both TLS handshakes and COSE objects (pending symbolic analysis)

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [RFC 0002 §5.3](../../rfcs/0002-node-identity.md#53-key-use); threat model T33 |

## Context

Using one Ed25519 key for TLS 1.3 `CertificateVerify` and for COSE signatures simplifies identity binding. Key reuse across protocols is safe only if no signature from one protocol can be valid in the other.

## Decision

**Proposed:** permit reuse, on the argument that TLS 1.3 signature input starts with 64 bytes of `0x20` and COSE `Sig_structure` starts with a CBOR array header (`0x84`/`0x85`), so the inputs cannot collide. Deployments MAY use a separate TLS key certified by the node key. The decision becomes *Accepted* only if the Phase 2 symbolic model confirms the argument; otherwise separate keys become mandatory.

## Alternatives considered

| Alternative | Why not chosen yet |
|---|---|
| Mandatory separate TLS key | Safer by default, more key management. The fallback if the analysis fails |

## Consequences

- **Positive:** simpler identity binding.
- **Negative:** rests on an argument not yet machine-checked.

## Evidence needed / review trigger

Phase 2 Tamarin/ProVerif model.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
