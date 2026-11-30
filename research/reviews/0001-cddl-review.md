# Review 0001: CDDL schemas (canonical encoding, validation boundaries, malformed input, versioning, ambiguity)

| Field | Value |
|---|---|
| Scope | [`spec/cddl/`](../../spec/cddl/) Draft v0.1 and its examples |
| Date | 2026-11-29 |
| Reviewer | QAI maintainers (author review; **not independent**) |
| Tools | `cddl` gem 0.12.14, `cbor-diag` 0.11.8, Ruby 4.0.6 |

## 1. What was executed

| Test | Result |
|---|---|
| `spec/tools/validate.sh`: 18 valid and 13 invalid examples, each invalid one derived from a valid one by a single change | **31 of 31 as expected.** Each failure message names the planted defect (spot-checked for 4 cases) |
| Four non-canonical encodings of a valid VEA: non-shortest integer, duplicate key, indefinite-length map, unsorted keys ([vectors](../../spec/test-vectors/codec-negative/)) | **All four accepted by the CDDL validator** |
| A valid VEA with an extra unknown integer key (20) | Rejected (CDDL maps are closed) |

## 2. Findings

Severity: **High** = could let an attacker change meaning or bypass a check; **Medium** = ambiguity that implementations could resolve differently; **Low** = hygiene.

| ID | Sev. | Finding | Evidence | Resolution |
|---|---|---|---|---|
| C1 | High | **CDDL cannot enforce canonical encoding.** Non-shortest integers, duplicate keys, indefinite lengths and unsorted keys all validate. Two parties hashing differently encoded "equal" objects get different digests, and a decoder that keeps the first vs. last duplicate key sees different content | §1, measured | Canonical checks are a **decoder** duty (`qai-codec`, ADR-0003). The four vectors are now normative decoder tests. Duplicate keys MUST be rejected, never resolved |
| C2 | High | **Closed maps contradict "ignore unknown keys".** CDDL rejects unknown keys, while [architecture §10.8](../../docs/architecture.md#108-compatibility-rules) says receivers ignore unknown non-critical keys. For a *signed* object, ignoring a key means a signer can add terms that some verifiers silently drop, for example a new restriction | §1, measured | [ADR-0017](../../docs/adr/0017-closed-signed-objects.md): signed VCX objects are closed per schema version; extensibility only via typed extensions (key 15) |
| C3 | High | **Absent limits are undefined.** `resource-limits` may be `{}` in a VEA. "No limit stated" could be read as "unlimited" | Schema allows `8: {}` | [ADR-0019](../../docs/adr/0019-absent-limits.md): absent means the executor's configured maximum, never unlimited |
| C4 | Medium | **Redundancy stated twice.** VEA key 13 (`redundancy {k, d}`) and claim `["REPRODUCED", k, d]` in key 11 can disagree | Schema allows both | [ADR-0020](../../docs/adr/0020-single-redundancy-source.md): keep the claim requirement, remove key 13 |
| C5 | Medium | **Unbounded sizes.** No `.size` limits on text fields (entrypoint, names, reason codes, roles), arrays (`[+ digest]`) or `extensions` values (`any`, arbitrary nesting) | Schema text | Per-field maxima in Phase 2 RFCs. Until then the decoder limits apply (depth 16, 4096 items, 1 MiB frame; [architecture §10.7](../../docs/architecture.md#107-limits-and-timeouts-defaults-are-proposals-all-configurable)), which CDDL does not express |
| C6 | Medium | **Entity-ID syntax is loose.** No maximum length; labels may end in `.` or `-`; byte comparison only | Regex | Phase 2: 255-byte maximum; label rules matching DNS LDH syntax, without implying DNS ownership ([RFC 0002 §4.1](../../rfcs/0002-node-identity.md#41-syntax)) |
| C7 | Medium | **Version handling is unspecified.** `schema-version = 1` is a literal. Evidence lives for years, so verifiers will meet old versions, and nothing says whether a v2 verifier must accept v1 objects | Schema text | Folded into ADR-0017: verifiers MUST keep validating every schema version they ever accepted, and MUST reject unknown versions |
| C8 | Medium | **`other-cose-key` accepts almost anything** with an integer `kty` | Schema text | Tolerated as a placeholder until COSE ML-DSA identifiers are final. MUST be replaced by exact key shapes before `QAI-S2` is enabled |
| C9 | Medium | **Digest algorithm mixing.** A `digest` may be SHA-256 or SHA-384, and nothing says which algorithm an agreement's digests use or which a verifier accepts | Schema text | Phase 2 rule: all digests inside one VEA use the VEA's agreement-hash algorithm; verifier policy lists accepted algorithms |
| C10 | Medium | **Issuer kind was not enforced.** Credentials, trust anchors and revocation lists accepted any entity kind as issuer | Found in review | **Fixed:** new `issuer-id` rule; new invalid example `identity-credential.non-issuer-iss` (rejected) |
| C11 | Low | Bundle members are opaque `bstr`, so schema validation of a bundle says nothing about its contents | Schema text | Verifier decodes and validates each member. Phase 2 may use the CDDL `.cbor` control operator |
| C12 | Low | `outcome` reasons and `assumption` identifiers are free text | Schema text | Registries in Phase 2 (`spec/registries/`) |
| C13 | Low | Verification Reports may be unsigned | By design | An unsigned report is a local result only. RFC 0006 must say so |
| C14 | Low | Determinism class is declared, not verifiable | By design | Mislabelling can only cause *false negatives* for `REPRODUCED` (outputs differ), not false positives. Documented |

## 3. Rules that live outside CDDL

CDDL checks structure. The following must be enforced by the decoder or verifier and covered by test vectors. They were listed in the [spec README](../../spec/README.md#rules-cddl-cannot-express); this review adds items 9 to 12.

9. Canonical encoding and duplicate-key rejection (C1).
10. Resource limits before allocation (C5).
11. Digest-algorithm consistency (C9).
12. Version acceptance policy (C7).

## 4. Security-related ambiguities resolved by this review

C2, C3 and C4 each allowed two honest implementations to reach different verdicts on the same bytes. That is exactly the failure mode a verifiable-evidence format must not have. All three now have ADRs with status *Proposed*.

## 5. Not covered

- Signed objects (COSE structures) and signature verification: Phase 2 test vectors.
- The envelope and discovery advertisement: not yet specified (RFC 0003, RFC 0004).
- An independent reviewer's pass. This review was done by the schemas' author.
