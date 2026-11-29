# ADR 0016: Alpha AI inference on CPU with a deterministic runtime; GPU deferred

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.6](../architecture.md#76-evidence-and-assurance-model) (determinism classes); [limitations §1.4](../limitations.md); adapters/ai-cpu |

## Context

Most GPU inference is nondeterministic across runs and hardware, so it cannot support exact re-execution. Research on GPU inference verification (TOPLOC, Verde/RepOps, DiFR) is active but unsettled. QAI Alpha needs one AI workload type whose evidence semantics are clear.

## Decision

1. Alpha supports AI inference only through the `ai/onnx-cpu-v1` executor type: a CPU ONNX runtime (candidate: `tract`), small models, single-threaded or with fixed reduction order.
2. The workload's determinism class is `deterministic` only if cross-platform byte-identical outputs are shown for the runtime version. Otherwise it is declared `deterministic` per platform, and `REPRODUCED` requires matching platforms.
3. GPU support in Alpha is an interface and stub only. GPU verification is a research-track item.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| GPU inference with signed-claim-only assurance | Would present AI results with only `CLAIMED-EXECUTION`, undermining the demonstration of the assurance model |
| Remote inference APIs | No evidence beyond the provider's claim |

## Consequences

- **Positive:** a clean, testable AI workload for the assurance model.
- **Negative:** small models only. CPU floating-point results can differ across architectures (SIMD width, FMA use, reduction order). This is a real risk to the `deterministic` label and must be measured, not assumed.

## Evidence needed / review trigger

Phase 3/4: cross-platform output comparison for the `ai-cpu` corpus (x86-64 and AArch64 at minimum).

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
