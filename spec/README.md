# QAI Specification Artifacts

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 1. **Not normative** until the RFCs that adopt these schemas (RFC 0002 for identity, RFC 0005 for the VEA, RFC 0006 for evidence) are accepted |
| Date | 2026-11-29 |
| Validation status | **Not yet validated.** No CDDL tool was installed when these files were written. See [Validation](#validation) |

This directory holds the language-neutral parts of QAI: CDDL schemas (RFC 8610) and example instances. Rust code, when it exists, must conform to these files, not the other way round (RFC 0001 P16).

## Layout

| Path | Contents |
|---|---|
| `cddl/common.cddl` | Shared types: time, IDs, digests, artifact references, limits, conditions, claims |
| `cddl/identity.cddl` | COSE keys, identity credentials (CWT), trust-anchor sets, key rotation, revocation lists |
| `cddl/grant.cddl` | Capability grants and caveats |
| `cddl/workload.cddl` | Workload Descriptor and determinism class |
| `cddl/vea.cddl` | Verifiable Execution Agreement |
| `cddl/statement.cddl` | Execution Statement (also used for reproductions) |
| `cddl/evidence.cddl` | Evidence Bundle and Verification Report |
| `examples/valid/` | Instances that MUST validate. CBOR diagnostic notation, synthetic values |
| `examples/invalid/` | Instances that MUST NOT validate. Each has exactly one stated defect |
| `tools/validate.sh` | Checks every example against its rule |

The wire envelope and discovery advertisement are Phase 2 (RFC 0003, RFC 0004) and are not here yet. `registries/` and `test-vectors/` (signed objects with expected verifier verdicts) are also Phase 2.

## Conventions

- **Encoding:** Core Deterministic CBOR plus the QAI profile ([architecture §10.3](../docs/architecture.md#103-serialization)). No floats, no indefinite lengths, no tags.
- **Object digest:** SHA-256 over a signed object's COSE payload bytes **exactly as received**. This applies to VEAs (agreement-hash), grants, statements and credentials alike.
- **Keys:** integer map keys are class-neutral core fields. Class-specific names are text of the form `<class>.<name>` (for example `wasm.fuel`, `qasm.shots`).
- **Signatures are not in the examples.** Examples are COSE *payloads*. Signed test vectors come in Phase 2.

## Rules CDDL cannot express

These are normative prose rules that the eventual RFCs must state and the verifier must check. The examples do not exercise them.

1. `validity`: `nbf <= exp`.
2. A delegated grant's operations, workload types, audience, limits and validity are each a subset of its parent's. Remaining depth decreases by at least one.
3. VEA limits are within the caveats of every grant it relies on (B3).
4. An Execution Statement's seed (key 11) equals the agreement's seed. It is present if and only if the class is `seeded-stochastic`.
5. `environment` key 5 (`backend`) is present for every quantum workload type, and its kind matches VEA condition 1 if set.
6. A Verification Report lists each of the eight claim names exactly once (CDDL checks only the count).
7. A sub-agreement with key 16 (`reproduces`) has the same workload descriptor as the agreement it names.
8. Binding rules B1–B5 ([architecture §7.3](../docs/architecture.md#73-binding-chain)).

## Changes from the architecture sketch

The Phase 0 sketch in [architecture §7.2](../docs/architecture.md#72-vea-structure-sketch-normative-form-in-rfc-0005) is superseded by these files. Differences:

| # | Change | Reason |
|---|---|---|
| 1 | Class-specific limits (`wasm.fuel`, `qasm.shots`, `qasm.qubits`) moved from integer keys to namespaced text keys | H1 desk-check: integer-keyed fuel, shots and qubits were class-specific core fields ([desk-check](../research/experiments/0001-h1-desk-check.md)) |
| 2 | Requested shots are a workload parameter in Workload Descriptor key 15, not a limit | Shots are what is asked for. The limit is a ceiling |
| 3 | `seeded-stochastic` workloads fix their seed in the Workload Descriptor (key 8) | Stops an executor choosing a seed that favours an outcome (threat T31) |
| 4 | VEA key 16 `reproduces` added. A Reproduction Statement is an Execution Statement under such a sub-agreement | Removes a separate object type; links reproductions by agreement-hash |
| 5 | Statement core (B4) = the whole Execution Statement payload. Attestation travels beside it in the bundle | Avoids a circular hash; the attestation commits to H(statement payload) |
| 6 | Claim requirements are arrays with parameters; significance levels are in parts per million | No floats in signed structures |
| 7 | Verification Reports list all eight claims | INV-6 (not-established claims are always reported) |

## Validation

Validation needs two Ruby gems that were **not installed** when these files were written:

```bash
gem install cddl cbor-diag
```

```bash
spec/tools/validate.sh
```

Until that has been run and its output recorded here, no claim is made that the schemas parse or that the examples validate.
