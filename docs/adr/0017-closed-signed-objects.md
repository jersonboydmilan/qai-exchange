# ADR 0017: Signed VCX objects are closed per schema version

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [CDDL review](../../research/reviews/0001-cddl-review.md) C2, C7; [architecture §10.8](../architecture.md#108-compatibility-rules) |

## Context

The CDDL schemas define closed maps: an unknown key makes an object invalid (measured 2026-11-29). Architecture §10.8 says receivers ignore unknown non-critical keys. For the transport envelope, ignoring unknown keys is a normal extensibility rule. For a **signed object that is evidence**, it is dangerous: a signer could add a key that changes the meaning (for example a new restriction or condition), and verifiers that do not know the key would silently ignore it while others enforce it. Two honest verifiers would then reach different verdicts on the same bytes.

## Decision

1. Signed VCX objects (VEA, Capability Grant, Execution Statement, identity objects, Verification Report) are **closed**: a key not defined for the object's `schema-version` makes it invalid.
2. Class-specific data goes only in the typed extension map (key 15), whose names come from a registry. A verifier that does not know a registered name in an extension map MUST treat the object as invalid for any claim that the extension could affect. (Phase 2 RFCs define which claims each extension affects.)
3. The rule "ignore unknown non-critical keys" applies only to the transport envelope (RFC 0003), never to evidence.
4. Verifiers MUST keep accepting every schema version they have ever accepted, and MUST reject unknown versions.
5. Architecture §10.8 is amended accordingly when this ADR is accepted.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Open maps with a `crit` list (as in the envelope) | Works when every party honours `crit`; a verifier that forgets one check accepts changed meaning silently. Closed maps fail safe |
| Open maps, ignore unknown | Different verifiers reach different verdicts |

## Consequences

- **Positive:** one verdict for one set of bytes; fail-closed (INV-8).
- **Negative:** every new core field needs a new schema version, and old verifiers reject new objects until upgraded.

## Evidence needed / review trigger

Phase 2: test vectors with unknown core keys and unknown extension names, with expected `INTEGRITY = failed` verdicts.

## Changelog

- 2026-11-29: Proposed during the Phase 0 formal and architectural review.
