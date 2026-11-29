# ADR 0009: Native COSE-signed capability grants with attenuating delegation

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.1, §7.3](../architecture.md#73-binding-chain) (binding rule B3); [threat model](../threat-model.md) T7, T8; RFC 0001 P4 |

## Context

Grants must be verifiable offline by a third party, CBOR/COSE-native like every other QAI object, and bindable by digest to a specific VEA (B3). Delegation must only narrow authority.

## Decision

1. A Capability Grant is a `COSE_Sign1` over a CBOR map naming: issuer, subject, allowed operations, allowed executor types, caveats (limits, validity window, allowed workload digests or types), and an optional parent-grant digest.
2. A delegated grant is valid only if its caveats are a subset of its parent's. Verifiers check the whole chain.
3. VEAs reference grants by digest, so a grant cannot be replayed onto a substituted workload.
4. Uses only existing COSE signatures. No new cryptographic construction (P5).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Biscuit | Public-key attenuable tokens with Datalog. Strong prior art and still a candidate. Encoding is protobuf, not CBOR, and binding to VEA digests would need conventions on top |
| UCAN | JWT/JSON-centred; does not fit the CBOR/COSE stack |
| Macaroons | HMAC chains: only parties holding the root secret can verify, so third-party offline verification fails |
| OAuth 2.0 RAR / GNAP | Need an online authorization server; QAI needs offline-verifiable grants |

## Consequences

- **Positive:** one encoding and signing stack; offline verification; explicit binding to agreements.
- **Negative:** QAI defines a token *format* (not a primitive), which P4 requires it to justify. Authorization formats are error-prone and need the symbolic analysis and negative test suite (H4) planned in Phases 2 and 3.

## Evidence needed / review trigger

Before acceptance: a written comparison with Biscuit showing what QAI would need to add. Phase 3: H4 negative-authorization suite.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
