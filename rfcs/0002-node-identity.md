# RFC 0002: Node Identity

| Field | Value |
|---|---|
| RFC | 0002 |
| Title | Node Identity |
| Status | **Draft** (Phase 1, open for comment) |
| Created | 2026-11-29 |
| Authors | QAI maintainers |
| Requires | RFC 0001 |
| Schemas | [`spec/cddl/identity.cddl`](../spec/cddl/identity.cddl), [`spec/cddl/common.cddl`](../spec/cddl/common.cddl) |
| Category | Standards track (normative once accepted) |

## Abstract

This RFC specifies how QAI entities (nodes, agents, providers, operators and issuers) are named, how their keys are identified, how a trust domain issues them credentials, how keys rotate and are revoked, and how a verifier decides which issuers to trust. It deliberately profiles existing standards (CWT, COSE_Key, SPIFFE naming, RFC 8747 proof-of-possession) and defines no new cryptography.

Identity answers one question only: **which entity is bound to this key?** It confers no permission (RFC 0001 P3).

## Conventions

BCP 14 key words as in RFC 0001. Epistemic labels **[E] [S] [P] [H] [Q]** as in the [prior-art review §0](../research/literature-review/prior-art-review.md#0-method-and-epistemic-labels). Terms as in [terminology](../docs/terminology.md).

## 1. Motivation and requirements addressed

| Requirement | How this RFC addresses it |
|---|---|
| FR-1: every entity has a cryptographic identity issued within a trust domain | Entity IDs (§4), credentials (§6) |
| FR-8: offline evaluation of evidence | Verifiers need only a trust-anchor set and the credentials in a bundle (§8, §9) |
| NFR-1: provider neutrality | No dependency on a CA vendor, cloud IAM or DID method |
| NFR-6: crypto agility with downgrade protection | Keys carry algorithm identifiers; suites are negotiated in RFC 0003 |
| P9: no mandatory central operator | Trust anchors are per verifier; no global root (§8) |

## 2. Prior art considered (P4)

| Prior art | Used | Not used, and why |
|---|---|---|
| SPIFFE / SPIRE **[S]** | Trust-domain model, ID shape, short-lived credentials, federation (Beta) | SVID formats (X.509, JWT) are not CBOR-native. QAI IDs map one-to-one to SPIFFE IDs instead (§4.2) |
| IETF WIMSE architecture **[S]** | Vocabulary alignment | Still an Internet-Draft. Tracked |
| CWT, RFC 8392 **[S]** | Credential format (§6) | |
| RFC 8747, proof-of-possession for CWTs **[S]** | `cnf` claim binding the credential to a key | |
| COSE_Key, RFC 9052 §7 **[S]** | Key representation | |
| COSE Key Thumbprint, RFC 9679 (Standards Track, December 2024) **[S]** *(verified 2026-11-29)* | Basis for key IDs (§5.2) | |
| TLS 1.3 raw public keys, RFC 7250 **[S]** | Channel authentication with the node key, no CA (§7) | |
| X.509 PKI | | Heavyweight, CA-centric and not CBOR-native. Remains possible at the TLS layer for deployments that require it |
| W3C DIDs **[S]** | | Resolution infrastructure adds dependencies, often ledgers (ADR-0010). An optional mapping may be added later |

## 3. Overview

```
 trust-anchor set (per verifier)          trust domain "lab-b.example"
 ┌──────────────────────────────┐         ┌──────────────────────────────┐
 │ lab-b.example → issuer key K │ ◄─────► │ issuer qai://lab-b.example/  │
 └──────────────────────────────┘         │        issuer/root  (key K)  │
                                          └──────────────┬───────────────┘
                                                         │ signs (COSE_Sign1)
                                                         ▼
                                    identity credential (CWT claims set)
                                    sub = qai://lab-b.example/node/node-b
                                    cnf = node key N, exp = hours/days
                                                         │
                         node key N signs: TLS CertificateVerify, HELLO,
                         VEA acceptance, Execution Statements, …
```

## 4. Entity IDs

### 4.1 Syntax

```
qai://<trust-domain>/<kind>/<name>
```

- `<trust-domain>`: lowercase letters, digits, `.` and `-`, starting with a letter or digit. It **looks** like a DNS name but QAI does not verify DNS ownership. A trust-domain name is a label that a verifier maps to issuer keys through its trust-anchor set (§8).
- `<kind>`: one of `node`, `agent`, `provider`, `operator`, `issuer`. New kinds require an RFC.
- `<name>`: letters, digits, `.`, `_` and `-`.
- Formal syntax: the `entity-id` rule in `common.cddl`.
- Comparison is byte-for-byte. No case folding, no normalization.

### 4.2 SPIFFE mapping

`qai://<td>/<kind>/<name>` ↔ `spiffe://<td>/qai/<kind>/<name>`. The mapping is one-to-one, so a QAI deployment can be backed by SPIRE, or have its identities exported to SPIFFE-aware systems, without renaming.

### 4.3 Name constraint

An issuer MUST only issue credentials whose subject is in the issuer's own trust domain. A verifier MUST reject a credential whose `sub` trust domain differs from the trust domain of the trust anchor that verified it. **[P]** This is the only defence against one domain's issuer minting identities for another domain, so it is mandatory.

## 5. Keys

### 5.1 Representation

Public keys are COSE_Key maps (`cose-key` in `identity.cddl`). Suite `QAI-S1` uses Ed25519 (`kty` = OKP, `crv` = Ed25519, `alg` = EdDSA). Suite `QAI-S2` adds ML-DSA-65 keys, whose COSE identifiers stay **provisional** until `draft-ietf-cose-dilithium` is published ([ADR-0005](../docs/adr/0005-signature-suites.md)).

### 5.2 Key IDs

`kid` = the first 16 bytes of the SHA-256 COSE Key Thumbprint (RFC 9679) of the public key.

- The thumbprint covers only the required public parameters, in deterministic encoding, so the same key always has the same `kid` regardless of optional fields.
- 16 bytes (128 bits) is ample for collision resistance among honestly generated keys. A `kid` is a **lookup hint, not an authenticator**. Verifiers MUST verify the signature with the full key, never trust a `kid` match alone.
- A COSE_Key that carries a `kid` (key 2) whose value differs from the derived value MUST be rejected.

### 5.3 Key use

A node key signs TLS 1.3 handshakes (§7) and COSE objects. Using one key for both is safe only if the two signature inputs can never collide. **[P]** Argument: TLS 1.3 signs content that begins with 64 bytes of `0x20`, while COSE signs a `Sig_structure` that begins with a CBOR array header (`0x84` or `0x85`). The first bytes differ, so a signature from one protocol cannot verify as the other. This argument is to be checked in the Phase 2 symbolic model (open question 1). Deployments MAY use a separate TLS key certified by the node key instead.

## 6. Identity credentials

### 6.1 Format

A credential is a `COSE_Sign1` signed by an issuer key, whose payload is an `identity-credential` CWT claims set:

| Claim | Key | Rule |
|---|---|---|
| `iss` | 1 | Issuer entity ID, kind `issuer` |
| `sub` | 2 | Subject entity ID, in the issuer's trust domain (§4.3) |
| `exp`, `nbf`, `iat` | 4, 5, 6 | `nbf <= exp`. Lifetime SHOULD be at most 24 hours for nodes and agents, and at most 30 days for issuers' delegated keys (Beta). These are proposals, not measured values |
| `cti` | 7 | 16 random bytes. The revocation handle |
| `cnf` | 8 | `{1: COSE_Key}` per RFC 8747: the subject's public key |
| roles | −65537 | Optional. **Policy inputs only, never capabilities.** A role never authorizes anything by itself |
| attestation reference | −65538 | Optional digest of attestation evidence binding the key to hardware |

Keys −65537 and −65538 are in the CWT private-use range (below −65536). If QAI later registers claims with IANA, these move.

### 6.2 Issuance

In Alpha, issuance is **out of band**: an operator runs the issuer tool, which signs a credential for a public key presented to it. Online issuance and attested enrollment are Beta topics. This RFC specifies only the credential, not the enrollment protocol.

### 6.3 Validation

A credential is valid **for an object signed at time t** if all of these hold:

1. The `COSE_Sign1` signature verifies under a trust anchor's key for the credential's `iss` (§8).
2. The name constraint holds (§4.3).
3. `nbf <= t <= exp`, with the configured clock-skew tolerance.
4. Neither the credential's `cti` nor the subject key's `kid` is listed in a held revocation list with `revoked-at <= t` (§6.5).
5. Encoding is canonical and within limits (§10).

**Which t?** Objects such as Execution Statements carry the signer's own claimed time. An offline verifier checking old evidence MUST evaluate credentials at that claimed time, not at verification time. Otherwise all evidence would fail once short-lived credentials expire. The cost is explained in §11.2 (backdating).

### 6.4 Key rotation

1. The subject obtains a new credential for its new key.
2. The old key signs a `key-rotation` statement naming the new key, the effective time and the end of the overlap window.
3. Objects signed by the old key are accepted only if their claimed time is before the end of the overlap window and before any revocation of the old key.

### 6.5 Revocation

- **Primary mechanism: short credential lifetimes.**
- **Secondary:** issuer-signed `revocation-list` objects with a strictly increasing sequence number, distributed by pull. A verifier MUST ignore a list whose sequence number is lower than one it already holds from the same issuer.
- An entry revokes either a credential (`cti`) or a key (`kid`) from `revoked-at` onward.
- An offline verifier evaluates revocation against the newest list it holds and **reports that list's issued-at time** in the Verification Report (key 8). Freshness is an assumption, never a guarantee (TA-7).

## 7. Channel authentication

A node authenticates on a QUIC/TLS 1.3 connection with its node key as a raw public key (RFC 7250), or with a self-signed certificate wrapping it. The TLS handshake alone proves only possession of *a* key. Binding that key to an entity happens in the signed `HELLO` exchange (specified in RFC 0003):

1. `HELLO` carries the sender's credential.
2. The receiver validates the credential (§6.3) at the current time.
3. The receiver checks that the credential's `cnf` key equals the TLS peer key.
4. `HELLO` is signed by that key and includes the TLS exporter value, binding it to this connection.

A failure at any step closes the connection (fail closed, INV-8).

## 8. Trust anchors and trust domains

- Each node and each verifier holds a `trust-anchor-set`: a list of (trust-domain name, issuer entity ID, issuer key, validity).
- There is **no global root**. Two verifiers may trust different sets and reach different conclusions about the same bundle. This is intended.
- A trust domain MAY have several issuer keys (overlapping validity, for rotation).
- Cross-domain trust in Alpha is configured by listing the other domain's anchor. Federation bundles in the SPIFFE style are Beta.
- The digest of the trust-anchor set used is recorded in every Verification Report (key 4), so a report states which trust it rests on.

## 9. Evidence semantics (P1)

| A valid credential establishes | It does **not** establish |
|---|---|
| The issuer, if its key is uncompromised (TA-2), bound `sub` to the `cnf` key for the validity window | Any permission (P3) |
| | That the subject behaved honestly |
| | That the key is still uncompromised, beyond the freshness of the newest revocation list held |
| | Anything about hardware, unless an attestation reference is present **and** separately appraised |

## 10. Resource limits (P14)

Proposed defaults, not measured:

| Item | Limit |
|---|---|
| Encoded credential | 4 KiB |
| Roles per credential | 16 |
| Trust anchors per set | 256 |
| Revocation list entries | 16 384 |
| Encoded revocation list | 1 MiB (one frame) |
| Credential chain depth | 1 in Alpha (anchor → entity). Intermediate issuers are Beta |

## 11. Security considerations

### 11.1 Threats addressed

T2 (compromised credential): short lifetimes, revocation, rotation. T12 (downgrade): key algorithms are explicit; suite negotiation in RFC 0003. T15 (decoder attacks): canonical decoding and limits. T23 (Sybil): closed or federated membership (TA-8). Full table: [threat model](../docs/threat-model.md).

### 11.2 Backdating with a compromised key (threat T32)

Signers state their own signing times. An attacker holding a compromised key can sign new objects that claim a time **before** the key's revocation. An offline verifier cannot tell these from genuine older objects. Revocation therefore protects only against objects that honestly state their time. **This is undetected in Alpha.** Beta mitigation: anchor statements in a transparency log (ADR-0013), whose inclusion time bounds the real signing time from above.

### 11.3 Trust-domain name collisions

Trust-domain names are labels, not verified DNS names. Two unrelated domains could choose the same name. A verifier is protected because it maps each name to specific issuer keys. Confusion arises only if an operator configures two anchors under one name. Tooling SHOULD refuse that.

### 11.4 Issuer compromise

A compromised issuer key can mint any identity in its trust domain until the anchor is removed from verifiers' trust-anchor sets. There is no automatic recovery in Alpha (limitations §4.4).

## 12. Compatibility and versioning

- Objects carry `schema-version` where they are QAI-defined (trust-anchor set, rotation, revocation list). Credentials follow CWT and carry no version field; incompatible changes would use new claim keys.
- Unknown CWT claims are ignored unless a future RFC defines a criticality mechanism.
- Adding entity kinds requires an RFC and is a minor-version change.

## 13. Test vectors (P16)

Unsigned example payloads exist in [`spec/examples/`](../spec/examples/). Signed vectors with expected verdicts are planned for Phase 2:

1. Valid credential; credential evaluated at an object's claimed time.
2. Expired; not yet valid; skew boundary cases.
3. Issuer from a different trust domain than `sub` (name-constraint violation).
4. `cnf` key differing from the TLS peer key.
5. Revoked by `cti`; revoked by `kid`; revocation list with a lower sequence number than one already held.
6. Rotation: object inside and outside the overlap window.
7. `kid` present but not matching the derived thumbprint.
8. Non-canonical encodings and over-limit sizes.

## 14. Limitations

- No enrollment protocol (§6.2).
- No protection against backdating by a compromised key in Alpha (§11.2).
- No federation bundles in Alpha.
- PQ keys are provisional.

## 15. Principle exceptions

None.

## 16. Open questions

1. Is node-key reuse across TLS and COSE (§5.3) safe in the symbolic model, or should a separate TLS key be mandatory?
2. Should credentials for agents carry the operator or principal they act for, so policies can reason about delegation chains of humans and agents?
3. Is a 24-hour default lifetime workable for offline nodes, or does it push operators to disable expiry?
4. Should revocation lists be replaced by status lists or OCSP-style short statements in Beta?

## Changelog

- 2026-11-29: Initial draft (Phase 1).
