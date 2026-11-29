# ADR 0002: Rust workspace, pinned MSRV, `forbid(unsafe_code)` in QAI crates

| Field | Value |
|---|---|
| Status | **Proposed** |
| Date | 2026-11-29 |
| Deciders | QAI maintainers |
| Related | [architecture §14](../architecture.md#14-repository-architecture-proposed-changes-to-the-initial-layout), [threat model](../threat-model.md) T15 (decoder attacks), T24 (sandbox escape), T28 (supply chain) |

## Context

QAI parses untrusted CBOR, COSE and Wasm from remote peers. Memory-safety bugs in parsers are a common source of remote compromise. The libraries QAI intends to reuse (`quinn`, `rustls`, `wasmtime`, `coset`, `ed25519-dalek`) are Rust crates. Rust 1.96.1 is installed in the development environment, which shows only that a toolchain is available, not that it is the right MSRV.

## Decision

1. One Cargo workspace holds all crates, adapters, tools and the integration-test crate.
2. The minimum supported Rust version (MSRV) is pinned with `rust-version` in each `Cargo.toml` and `rust-toolchain.toml`. The value is chosen at the start of Phase 3 and changed only by a new ADR or a changelog entry.
3. Every QAI-authored crate starts with `#![forbid(unsafe_code)]`. Dependencies may contain `unsafe`. They are vetted through `cargo-deny` (advisories, licenses, bans) and, where practical, `cargo-vet`.
4. An exception to rule 3 needs its own ADR naming the crate, the reason and the review it received.

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Go | Memory-safe, strong networking. Weaker fit for embedding Wasmtime and for the chosen COSE/QUIC/PQ libraries. GC pauses are acceptable but unnecessary |
| C++ | Mature ecosystem, but no memory safety for untrusted-input parsing |
| Multiple languages from the start | Splits the small team. Independence is better tested by a *second* implementation against `spec/` later |

## Consequences

- **Positive:** memory safety in QAI code; good fit with chosen dependencies; strong tooling for audit and fuzzing.
- **Negative:** contributors need Rust. Large dependencies (Wasmtime especially) bring `unsafe` code and a big audit surface that `forbid(unsafe_code)` does not cover.
- The Rust code is **not** the specification. Interoperability rests on `spec/` (CDDL plus test vectors), so other-language implementations stay possible.

## Evidence needed / review trigger

Accept at Phase 1 review. Choose the MSRV at the start of Phase 3.

## Changelog

- 2026-11-29: Proposed, split out of architecture §15.
