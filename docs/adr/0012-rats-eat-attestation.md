# ADR 0012: RATS vocabulary and EAT formats for attestation

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.6](../architecture.md#76-evidence-and-assurance-model) (`ATTESTED-ENVIRONMENT`, B4); [terminology](../terminology.md) |

## Context

Executors may offer TPM or TEE attestation. Each vendor has its own quote format. The IETF has an architecture (RFC 9334) and a token format (RFC 9711) for this.

## Decision

1. QAI uses RATS roles and terms verbatim: Attester, Verifier, Relying Party, Evidence, Endorsements, Reference Values, Attestation Results.
2. Attestation evidence travels as EAT (RFC 9711), wrapping vendor-specific evidence where needed.
3. Binding rule B4: the attestation nonce or report data must commit to the Execution Statement core. Unbound attestation contributes no claim.
4. Attestation is optional for executors and never required to run QAI.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Vendor-specific quote formats only | Fragments verifiers by vendor; no shared vocabulary |
| A QAI-specific attestation format | Violates P4 |

## Consequences

- **Positive:** shared vocabulary with the attestation community; vendor neutrality.
- **Negative:** attestation claims stay conditional on vendor roots of trust and on the absence of exploitable TEE flaws, and must always be reported with those assumptions.

## Evidence needed / review trigger

Beta: at least one TEE adapter producing EAT-wrapped evidence that the offline verifier evaluates.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
