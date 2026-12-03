# ADR 0028: Encrypt overlay links and bound what a peer can make a node do

| Field | Value |
|---|---|
| Status | **Accepted** (implements the founder's 2026-12-03 security direction for Track O) |
| Date | 2026-12-03 |
| Deciders | Founder |
| Related | [ADR-0027](0027-offline-capable-overlay.md); [overlay threat model](../overlay-threat-model.md); [limitations §8](../limitations.md#8-qxp-overlay-prototype); ROADMAP O10, O14 |

## Context

On 2026-12-03 the founder asked for the overlay to become a "cyber security bulletproof platform". No network can honestly be called attack-proof, and this ADR does not claim it. It records the concrete hardening chosen, and the residual risk is recorded in the [threat model](../overlay-threat-model.md).

The 0.1.0 prototype had these gaps:

- **Cleartext links.** Payloads were end-to-end encrypted, but announces, identities, node names and packet headers crossed every link in clear. Anyone on the Wi-Fi could map the network.
- **Weak link authentication.** Each side signed a nonce. That proved key possession, but the signature was not bound to the connection, so a man in the middle could relay the proof.
- **No resource bounds.** Unlimited half-open connections, unlimited frame rate per peer, and unlimited new identities per link. One peer could fill the directory or exhaust sockets.
- **No spam control.** Anyone who knew an address could fill its inbox.
- **Key file hygiene.** A world-readable key file was accepted silently.

## Decision

### 1. Link encryption: Noise NN plus an Ed25519 binding

Every TCP link runs `Noise_NN_25519_ChaChaPoly_BLAKE2s` (via the `snow` crate) with prologue `qxp-link-v1`. Then, inside the encrypted channel, each side sends its public identity and an Ed25519 signature over `"qxp-link-v1" ‖ role ‖ handshake_hash`. Role is `I` or `R`.

- **NN, not XX or IK.** Identities are Ed25519 + X25519 pairs that already sign announces. Binding them to the Noise transcript with a signature (the SIGMA pattern) is enough to authenticate both ends. It avoids reusing the X25519 end-to-end key as a Noise static key, and it keeps identities hidden from passive observers.
- **Handshake hash binding** defeats relayed proofs: a man in the middle runs two handshakes with two different hashes.
- **Role byte** stops a signature being reflected back to its sender.
- Records are `u16 length ‖ AEAD ciphertext`, with an implicit per-direction counter as the nonce. Any authentication failure closes the link.

Links get forward secrecy. The end-to-end layer (ADR-0027) does not, and stays unchanged in this ADR.

### 2. Resource bounds (constants in `node.rs`)

| Limit | Value |
|---|---|
| Established links | 128 |
| Pending handshakes | 64 total, 8 per source IP |
| Handshake timeout | 5 s |
| Handshake record size | 32–256 bytes |
| Per-link frame rate | 2000 frames/s, as backpressure (reading pauses) |
| Per-link byte rate | 16 MiB/s, as backpressure |
| New identities learned per link | 10/s, burst 1000 |
| Announces per origin | one per 250 ms |
| Directory size | 10,000 identities |
| Gateway connections | 64 |

These values were chosen to stay well above honest use at the target scale (tens to low hundreds of nodes) while capping what one peer can cost. They have not been tuned on a real network.

### 3. Contacts and contacts-only mode

- Users can give an address a local petname (`qxp contact ADDRESS NAME`), stored in `contacts.json`. The UI shows petnames with ✓, and self-chosen names as "unverified".
- `qxp run --contacts-only` drops text messages from addresses that are not contacts. It sends no receipt and counts the drops in status.
- Site requests are still served to anyone.

### 4. Secret hygiene

- The node refuses to start if `identity.key` is readable by group or others, and prints the `chmod 600` fix.
- New data directories are created 0700.
- Secret key buffers and derived keys are wrapped in `zeroize::Zeroizing`.
- `#![forbid(unsafe_code)]` is set on the crate.

### 5. Evidence

- A new adversarial test suite (`crates/qxp/tests/adversarial.rs`) runs with every `cargo test`:
  - a recording eavesdropper;
  - a bit-flipping man in the middle;
  - a garbage-sending peer;
  - connection exhaustion;
  - a 5000-identity Sybil flood;
  - contacts-only;
  - 120,000 hostile decoder inputs.
- CI adds `cargo audit --deny warnings`.

## Consequences

- **Wire break.** Links are incompatible with 0.1.0 nodes. This is acceptable because nothing is deployed and wire format v0 is declared unstable.
- **More dependencies.** `snow`, `zeroize` and `socket2` widen the supply chain. `cargo audit` in CI partly offsets this.
- **Residual risks stay.** Each is written down in the [threat model](../overlay-threat-model.md) and limitations §8:
  - malicious relays can blackhole traffic;
  - relays see metadata;
  - there is no Sybil resistance;
  - there is no end-to-end forward secrecy;
  - nothing has been independently reviewed.
- Docs must not describe the overlay as "bulletproof", "unhackable" or "secure" without qualification.

## Evidence needed / review trigger

- Independent security review (ROADMAP O14) before any claim beyond "prototype".
- Reopen if a test or report shows any of these:
  - a link-layer impersonation;
  - a decoder panic;
  - a resource bound that can be bypassed.
- Reopen when authenticated route metrics (O10) or a different transport (QUIC, ADR-0004) is adopted.

## Changelog

- 2026-12-03: Accepted with the implementation.
