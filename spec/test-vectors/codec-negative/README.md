# Codec negative vectors

| Field | Value |
|---|---|
| Status | Draft v0.1. Seed set for Phase 2 |
| Date | 2026-11-29 |
| Expected verdict | **Every file here MUST be rejected by a conforming QAI decoder** before schema validation |

Each file is the hex encoding of [`vea.wasm`](../../examples/valid/vea.wasm.diag) with one change that breaks Core Deterministic Encoding (RFC 8949 §4.2.1):

| File | Change |
|---|---|
| `vea.non-shortest-int.hex` | Map key 1 encoded as `18 01` (two bytes) instead of `01` |
| `vea.duplicate-key.hex` | Key 1 appears twice (map length 14) |
| `vea.indefinite-map.hex` | Top-level map uses indefinite length (`bf` … `ff`) |
| `vea.unsorted-keys.hex` | Key 1 moved after key 13 |

**Measured on 2026-11-29:** the CDDL validator (`cddl` gem 0.12.14) **accepts all four** as valid `vea` instances. CDDL checks structure after decoding; it cannot see encoding form. Canonical-form enforcement therefore belongs to the decoder (`qai-codec`, ADR-0003), and these vectors test it, not the schemas. See the [CDDL review](../../../research/reviews/0001-cddl-review.md).
