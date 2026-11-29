# ADR 0003: Deterministic CBOR and COSE for all signed objects; hash received bytes

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §10.3](../architecture.md#103-serialization), §7.2; [threat model](../threat-model.md) T15, T18; NFR-2 |

## Context

Signed QAI objects (VEAs, Execution Statements, grants, envelopes) must hash and verify identically for every party, including offline verifiers written in other languages. Re-encoding before hashing is a known source of signature-bypass bugs. QAI needs a compact binary format with existing signing structures.

## Decision

1. All signed objects are CBOR (RFC 8949) using Core Deterministic Encoding (§4.2.1), aligned with `draft-ietf-cbor-cde`.
2. All signatures use COSE (RFC 9052/9053): `COSE_Sign1` for single signers, `COSE_Sign` where two parties sign the same payload (VEA).
3. QAI profile restrictions: integer map keys for core structures; no floating point in signed core structures; no indefinite lengths; tags only from an allow-list; UTF-8 validated.
4. Hashes are computed over the **bytes as received**. Implementations never decode and re-encode to compute a hash.
5. Decoders **reject** non-canonical input, duplicate keys, and input that exceeds depth, length or size limits, checking limits before allocation.
6. Schemas are written in CDDL (RFC 8610) in `spec/cddl/`.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| JSON + JWS + JCS (RFC 8785) | Larger; number canonicalization is subtle; binary data needs base64. Familiar, so a JSON *view* for debugging may still be offered, but it is never signed |
| Protocol Buffers | Encoding is not canonical by specification, so the same message can have several valid encodings |
| dCBOR (`draft-mcnally-deterministic-cbor`) | Stricter profile with useful numeric rules. Still an individual draft. Revisit if CDE and dCBOR converge |

## Consequences

- **Positive:** compact; reuses COSE/CWT/EAT, which are CBOR-native; byte-exact hashing avoids re-encoding attacks.
- **Negative:** a strict canonical decoder is security-critical code. It must be fuzzed (`qai-codec`) and tested with invalid vectors. Tooling is less familiar to web developers.

## Evidence needed / review trigger

Before acceptance: confirm a maintained Rust CBOR library can enforce canonical decoding, or plan a thin strict decoder in `qai-codec`. During Phase 2: invalid-encoding test vectors (non-canonical integers, unsorted keys, duplicates, indefinite lengths) are rejected by the reference decoder.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
