# ADR 0006: Wasmtime with a deterministic profile for CPU workloads

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §7.6](../architecture.md#76-evidence-and-assurance-model) (`REPRODUCED`), adapters/cpu-wasm |

## Context

The `REPRODUCED(k,d)` claim needs bit-identical outputs from independent executors. Native processes and containers expose many sources of nondeterminism (clocks, threads, floating-point differences, filesystem order) and give weaker isolation. WebAssembly can be configured to remove most of them.

## Decision

1. CPU workloads in Alpha are WebAssembly modules run by Wasmtime under the profile `wasm/deterministic-v1`.
2. The profile enables NaN canonicalization, disables threads, requires deterministic relaxed-SIMD semantics, and meters execution with fuel.
3. No ambient host access. Any host functions (inputs, outputs) are deterministic. WASI clocks and randomness are either absent or virtualized from values recorded in the VEA.
4. The Wasmtime version and profile configuration are recorded in the Execution Statement.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Native processes or containers | Nondeterministic and weakly isolated; re-execution claims would be unreliable |
| Other Wasm runtimes (Wasmer, WAMR, wasmi) | Possible later as second executors, which would also test cross-runtime determinism. Wasmtime chosen for its maintenance record and determinism options |
| RISC-V zkVM guest format | Would align with future `PROVEN` claims but has a large prover cost. Kept as a research plug-in |

## Consequences

- **Positive:** a realistic path to exact re-execution and strong sandboxing.
- **Negative:** workloads must compile to Wasm; performance relative to native code is unmeasured; determinism across Wasmtime versions and host CPUs is an assumption until tested.

## Evidence needed / review trigger

Phase 3: a workload corpus run on at least two host architectures yields byte-identical outputs and fuel counts. If not, `REPRODUCED` must be scoped to matching runtime versions and platforms.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
