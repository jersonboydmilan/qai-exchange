# RFC 0001: QAI Design Principles

| Field | Value |
|---|---|
| RFC | 0001 |
| Title | Design Principles |
| Status | **Draft** (open for public comment) |
| Created | 2026-11-29 |
| Authors | QAI maintainers |
| Supersedes | None |
| Category | Process / Architecture (normative for all later RFCs) |

## Abstract

This RFC sets out the principles every QAI specification, implementation and public communication must follow. Later RFCs MUST state how they satisfy these principles, or justify any exception explicitly. The principles exist to keep QAI technically defensible: claims match evidence, existing standards are reused before anything new is invented, and the system stays implementable by parties other than its founders.

## Conventions

The key words MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Epistemic labels **[E] [S] [P] [H] [Q]** are as defined in `research/literature-review/prior-art-review.md` §0.

## Motivation

QAI sits where three fields with strong hype pressures meet: AI, quantum computing and "trustless" infrastructure. Projects in this space commonly fail in predictable ways:

- signatures presented as proofs;
- simulators presented as quantum hardware;
- new protocols invented where standards exist;
- AI given ambient authority;
- performance numbers that were never measured.

These principles are QAI's guard against those failures.

## Principles

### P1. Evidence honesty

1. A QAI artifact, report or document MUST NOT claim a property that its mechanism does not establish.
2. Every verification output MUST list the claims established, the claims **not** established, and the assumptions each established claim rests on.
3. A signed record MUST NOT be described as proof of correct computation.
4. Terms such as "verified", "proven", "trustless" and "secure" MUST NOT appear without the specific claim and assumptions they refer to.

### P2. Deny by default

Every authorization decision MUST default to denial. Execution REQUIRES an explicit, valid, unexpired, unconsumed agreement backed by a covering capability grant. Any error in decoding, verification or policy evaluation MUST result in denial (fail closed).

### P3. Separation of concerns

Identity, authentication, authorization, attestation and execution verification are distinct and MUST be specified and implemented as distinct mechanisms. In particular:

- possession of an identity MUST NOT imply any permission;
- discovery of a resource MUST NOT imply permission to use it;
- attestation MUST NOT imply correctness of results.

### P4. Reuse before invention

Before an RFC defines a new mechanism, it MUST cite the existing standards and systems it considered, and explain why they are insufficient. Where an existing standard fits, QAI MUST profile it rather than replace it. This covers COSE, CBOR, CWT, EAT/RATS, SCITT, SPIFFE, TLS 1.3, QUIC, OpenQASM 3, FIPS 203/204/205, and others.

### P5. No custom cryptography

QAI MUST NOT define new cryptographic primitives or constructions. It MUST use standardized algorithms through maintained, reviewed libraries. Algorithm choices MUST be identified in-band so they can change (crypto agility), and negotiation MUST resist downgrade.

### P6. Transport independence

Protocol semantics MUST be defined independently of any transport. Evidence objects MUST be self-authenticating, so they remain verifiable after transfer over any channel, including offline media. QUIC is the initial transport adapter, not a dependency of the semantics.

### P7. One versioned envelope

All QAI protocol messages MUST use a single, versioned envelope with deterministic encoding and explicit message-type registries. New functionality SHOULD be added as new message types or optional fields, not as new wire protocols.

### P8. Offline, independent verifiability

Given an evidence bundle, the relevant workload artifacts and a set of trust anchors, any party MUST be able to evaluate evidence **without contacting** the coordinator, the executor or any QAI service. Implementations MUST keep the verifier free of network dependencies.

### P9. No mandatory central operator

QAI MUST NOT require all participants to trust a single operator. Trust is rooted in explicit, per-verifier trust anchors and per-domain federation. A coordinator is a role that any node may play. Compromising a coordinator MUST NOT enable forging another party's evidence.

### P10. AI is advisory

AI components MUST NOT hold signing keys, issue authorization, or bypass policy. Their outputs are untrusted data, validated and filtered by deterministic policy. Every consequential decision MUST be auditable. QAI MUST remain fully functional with all AI components disabled.

### P11. Quantum honesty

1. Results from a simulator MUST be labelled as simulated in every artifact that carries them.
2. Quantum computation and quantum communication MUST be specified as separate services.
3. QAI MUST NOT claim quantum networking capability without an implemented quantum communication path. The current design has none.
4. Quantum hardware MUST NOT be required to run QAI.

### P12. Provider neutrality

Specifications MUST NOT depend on a specific cloud, hardware vendor, QPU provider, AI model vendor or ledger. Vendor-specific functionality belongs in adapters behind documented interfaces.

### P13. Minimal mandatory surface

The set of features an implementation MUST support for interoperability SHOULD be as small as possible. Every mandatory field and message type MUST be justified by a requirement.

### P14. Bounded resources

Every parser, buffer, queue, session and execution MUST have an explicit, enforced limit. Limits MUST be checked before allocation or work.

### P15. No blockchain or token without a demonstrated requirement

QAI MUST NOT introduce a blockchain, ledger, token or cryptocurrency unless an accepted RFC shows a requirement that cannot reasonably be met otherwise.

### P16. Specification before code; vectors are normative

Protocol behavior MUST be specified in an RFC with CDDL schemas before it is considered stable. Each wire-visible behavior MUST ship with language-neutral test vectors, valid and invalid. Where an implementation and the spec disagree, the spec plus its vectors win, or the spec is amended through the RFC process.

### P17. Reproducibility

Builds, the reference demonstration and every published experiment MUST be reproducible by a third party from public instructions, pinned dependencies and published data.

### P18. Measure, don't claim

1. No performance, security or scalability figure may be published unless it was measured, and the measurement harness, environment description and raw data are public.
2. Tests MUST NOT be reported as passing unless they were executed.
3. Planned capabilities MUST NOT be presented as implemented.

### P19. Separate the epistemic categories

Documents MUST distinguish established science [E], existing standards [S], QAI proposals [P], hypotheses [H] and open questions [Q]. Novelty MUST NOT be claimed for anything a prior-art review shows to exist.

### P20. Security is a lifecycle, not a feature

Every RFC MUST include Security Considerations and update the threat model where trust boundaries change. Vulnerabilities MUST be handled through the private disclosure process in SECURITY.md.

## RFC requirements derived from these principles

Every subsequent RFC MUST contain:

1. Motivation and requirements addressed.
2. **Prior art considered** (P4).
3. Specification with CDDL where wire-visible (P16).
4. **Evidence semantics**: what the mechanism does and does not establish (P1), if applicable.
5. **Security considerations**, including threat-model deltas (P20).
6. **Resource limits** (P14).
7. **Compatibility and versioning** impact (P7).
8. **Test vectors** or a plan for them (P16).
9. **Limitations** (P18).
10. **Principle exceptions**, if any, with justification.

## Security considerations

These principles reduce, but do not eliminate, the risk of design flaws. They do not substitute for formal analysis, adversarial testing or independent review, all of which the [ROADMAP](../ROADMAP.md) requires.

## Prior art

These principles draw on established practice:

- RFC 2119/8174 normative language;
- the IETF "running code" and interoperability culture;
- NIST SP 800-207 (zero trust, deny-by-default);
- object-capability security (Miller 2006);
- RATS (RFC 9334) separation of Evidence and Attestation Results;
- the reproducible-builds movement.

## Unresolved questions

1. Should P15 be relaxed for *transparency logs*, which are append-only Merkle structures and not blockchains? The current reading is that a SCITT-style transparency log is **not** a blockchain under P15, and is permitted.
2. Should P10 forbid remote AI advisors entirely, or only treat their output as untrusted? The current reading is the latter.
3. How is P16 applied to research prototypes in `research/experiments/`? Proposal: P16 applies only to code under `crates/`, `adapters/` and `spec/`.

## Changelog

- 2026-11-29: Initial draft.
