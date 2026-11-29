# ADR 0005: Ed25519 baseline; optional Ed25519 + ML-DSA-65 dual signatures

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §12](../architecture.md#12-cryptographic-profile); [threat model](../threat-model.md) T12, T30; NFR-6; RFC 0001 P5 |

## Context

Evidence may need to stay verifiable for years. Ed25519 is mature and fast but not quantum-resistant. ML-DSA (FIPS 204) is standardized, but the COSE algorithm identifiers (`draft-ietf-cose-dilithium`) were not a published RFC as of 2026-11-29, and the audit status of the candidate Rust implementations was not confirmed.

## Decision

1. Suite `QAI-S1` (baseline, mandatory to implement): Ed25519 (COSE EdDSA) signatures, SHA-256.
2. Suite `QAI-S2` (optional, provisional): Ed25519 **and** ML-DSA-65 as two `COSE_Sign` signatures over the same payload. Both must verify.
3. Optional SLH-DSA (FIPS 205) for long-lived trust-anchor keys.
4. Suites are identified in-band and negotiated with downgrade protection (signed HELLO lists, minimum-suite policy).
5. The ML-DSA library (RustCrypto `ml-dsa` or `aws-lc-rs`) is chosen by maintenance and audit status, checked when this ADR is accepted.
   *Checked 2026-11-29:* RustCrypto `ml-dsa` 0.1.1 states it has never been independently audited. It is therefore acceptable only for experiments until audited.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| PQ-only (ML-DSA alone) | Library and COSE-identifier maturity are recent. A flaw in a young implementation would have no classical backstop |
| Composite single signatures (IETF LAMPS composite drafts) | Reasonable, but adds a dependency on another evolving draft. Two independent COSE signatures use only existing COSE structures |
| ECDSA P-256 baseline | Viable and FIPS-approved; Ed25519 chosen for deterministic signing and simpler safe implementations |

## Consequences

- **Positive:** a migration path to PQ signatures with a hedge against both classical breaks and implementation flaws.
- **Negative:** `QAI-S1` evidence is exposed to harvest-now-forge-later (T30). `QAI-S2` signatures are larger (ML-DSA-65 signatures are several kilobytes), which affects bundle size; this has not been measured for QAI.

## Evidence needed / review trigger

Before acceptance: re-check the audit status of the ML-DSA candidates and the publication status of `draft-ietf-cose-dilithium`.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
