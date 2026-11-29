# ADR 0007: OpenQASM 3 subset and a seeded state-vector simulator

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §9](../architecture.md#9-subsystem-e-qai-quantum-interface); ROADMAP D5, H5; RFC 0001 P11 |

## Context

QAI Alpha needs a quantum compute service that runs without quantum hardware and produces honestly labelled, re-executable results. QAI must not invent a circuit format.

## Decision

1. Circuits are an OpenQASM 3 subset: gates, measurement and classical registers. No pulse-level or timing constructs in Alpha.
2. Alpha uses a state-vector simulator with a configured limit (default 20 qubits) and a seeded CSPRNG (ChaCha20) for sampling. The seed and simulator version are recorded, so results are `seeded-stochastic` and exactly re-executable.
3. Every simulator result carries `backend.kind = "simulator"` in the advertisement, VEA conditions and Execution Statement.
4. Whether the simulator is written in-tree or taken from an existing crate (for example HQS `roqoqo`/`qoqo-quest`) is decided by correctness evidence and maintenance status (founder decision D5, still open).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Qiskit Aer via a Python bridge | Strong reference, but breaks single-language reproducibility and adds a large runtime. Used instead as the **cross-check reference** in CI |
| QIR as the interchange format | Lower-level and LLVM-based. OpenQASM 3 is easier to validate and read |
| Custom circuit IR | Violates P4 (reuse before invention) |

## Consequences

- **Positive:** quantum workloads run anywhere; results are reproducible; labelling keeps simulated results from being presented as hardware results.
- **Negative:** limited to small circuits (memory grows as 2ⁿ). An in-tree simulator is a correctness risk that needs a cross-check corpus.

## Evidence needed / review trigger

Phase 5: H5 (byte-identical seeded results on at least three platforms) and agreement with the reference simulator on amplitudes and distributions within documented tolerance.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
