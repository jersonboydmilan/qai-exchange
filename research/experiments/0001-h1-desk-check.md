# Experiment 0001: H1 desk-check (schema covers three workload classes)

| Field | Value |
|---|---|
| Hypothesis | **H1:** a single VEA schema covers CPU (Wasm), AI-inference and quantum-circuit workloads with zero executor-specific core fields. Class-specific data lives only in typed extension maps ([research agenda](../../docs/research-agenda.md)) |
| Method | Desk-check: write the Phase 1 CDDL, then write one Workload Descriptor and one VEA for each class by hand, and count fields that only make sense for one class |
| Date | 2026-11-29 |
| Status | **Done on paper.** Not evidence that the schema works in practice. That needs the three adapters (Phases 3 and 5) |
| Artifacts | [`spec/cddl/`](../../spec/cddl/), [`spec/examples/valid/`](../../spec/examples/valid/) (`workload-descriptor.*`, `vea.*`) |

## Procedure

1. Start from the Phase 0 VEA sketch ([architecture §7.2](../../docs/architecture.md#72-vea-structure-sketch-normative-form-in-rfc-0005)).
2. For each core field (integer key) in the Workload Descriptor, VEA, Execution Statement and their nested maps, ask: does this field have a meaning for all three classes?
3. Write the three example pairs. Any value that had no class-neutral home is a finding.
4. Change the schema where needed, and record each change.

## Findings against the Phase 0 sketch

| # | Field | Problem | Classes affected |
|---|---|---|---|
| F1 | `resource-limits` integer keys for Wasm fuel | Fuel exists only for Wasm | Wasm only |
| F2 | `resource-limits` integer keys for shots and qubits | Only meaningful for quantum circuits | Quantum only |
| F3 | Requested shot count | Had no home at all. It is a **parameter of the request**, not a ceiling, so it does not belong in limits | Quantum only |
| F4 | Measurement seed | The sketch recorded it only in the statement, chosen by the executor. That is a class-neutral concept (any seeded stochastic workload) but in the wrong place: an executor that picks the seed can choose one that gives a preferred result (threat T31) | Quantum now; any seeded workload later |

By the hypothesis's own criterion, the sketch **failed** H1: F1 and F2 are class-specific core fields, and F3 needed a field the core did not have.

## Changes made in the Phase 1 schema

| Finding | Change |
|---|---|
| F1, F2 | Integer keys in `resource-limits` are now only class-neutral (CPU time, wall time, memory, output bytes). Class-specific limits use namespaced text keys from a registry: `wasm.fuel`, `qasm.shots`, `qasm.qubits` |
| F3 | Requested shots go in the Workload Descriptor's typed extension map (key 15): `{"qasm.shots": 1024}` |
| F4 | `seeded-stochastic` workloads must fix the seed in the Workload Descriptor (key 8). The statement records the seed used, which must equal it |

## Result for the Phase 1 schema

Counting integer-keyed (core) fields across `workload-descriptor`, `vea`, `execution-statement`, `environment`, `conditions` and `resource-limits`:

| Field | Class-neutral? | Note |
|---|---|---|
| All Workload Descriptor fields (type, determinism class, seed, primary artifact, supporting artifacts, entrypoint, inputs) | Yes | Entrypoint is a string whose meaning the workload type defines: Wasm export, ONNX graph name, `main` for OpenQASM |
| All VEA fields | Yes | |
| Execution Statement fields | Yes | |
| `environment` runtime, version, profile, host architecture | Yes | |
| **`environment` key 5 (`backend`) and `conditions` key 1 (`backend-kind`)** | **Debatable** | Only quantum workloads use them today. They are in the core **on purpose**: RFC 0001 P11 and INV-7 require simulator labelling to be impossible to omit, and an extension map can be dropped silently. The concept (simulated vs. real hardware) could apply to other classes, such as emulated accelerators, but no such class exists yet |

**Outcome:** with the four changes above, H1 **holds on paper** for the Phase 1 schema, with **one deliberate exception** (`backend` / `backend-kind`) that a strict reading counts as a quantum-specific core field.

Whether that exception falsifies H1 is a judgement for reviewers. The recommendation is to record it as a stated exception, justified by P11, rather than move it into an extension and weaken the labelling guarantee.

## What this desk-check does not show

- That the three adapters can actually be built against this schema. Phase 3 (Wasm), Phases 3–4 (CPU AI) and Phase 5 (quantum) test that.
- That the CDDL is free of errors. The schemas and examples have **not yet been run through a CDDL validator** ([spec README](../../spec/README.md#validation)).
- That the registry approach for class keys scales to many classes. More classes (GPU, real QPU, MPC) may expose new class-specific needs.
- Anything about workload classes not tried: GPU inference, real QPUs (`nondeterministic`), multi-step hybrid DAGs.

## Threats to validity

- The author of the schema also did the desk-check. Reviewers should re-count independently.
- "Class-neutral" is a judgement. The criterion used: a field is class-neutral if all three classes give it a meaning without special cases.
