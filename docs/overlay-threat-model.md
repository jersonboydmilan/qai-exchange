# QXP overlay threat model

Scope: `crates/qxp` 0.1.x, the overlay prototype from [ADR-0027](adr/0027-offline-capable-overlay.md), with the link security and abuse limits from [ADR-0028](adr/0028-overlay-link-security-and-abuse-limits.md) and the routing defences from [ADR-0029](adr/0029-blackhole-resistant-routing.md), and the serial and radio links from [ADR-0030](adr/0030-serial-and-radio-links.md). The project-wide threat model for VCX is [threat-model.md](threat-model.md). [Limitations §8](limitations.md#8-qxp-overlay-prototype) is normative where the two differ.

**No system is attack-proof, and this one has not been independently reviewed.** This document lists what an attacker can do, what stops them, which test shows it, and what they can still do. The "residual" column is the part to read.

## 1. Assets

| Asset | Where it lives |
|---|---|
| Identity secret keys (Ed25519 + X25519) | `~/.qxp/identity.key` (mode 0600) and process memory |
| Message content | End-to-end ciphertext on the wire and in relay queues; plaintext in `inbox.jsonl` on the recipient and `outbox.json` on the sender (both mode 0600) |
| Who talks to whom (metadata) | Visible to relays; hidden on links from passive observers |
| Routing state (who is reachable through which link) | Memory of every node |
| Availability of the node and its gateway | Running process |
| Local gateway access | Loopback HTTP port plus the token in `gateway.json` |

## 2. Attackers

| ID | Attacker | Capability |
|---|---|---|
| A1 | Passive network observer | Reads all traffic on one or more links (Wi-Fi sniffer, ISP, tap) |
| A2 | Active network attacker | Reads, drops, alters, replays and injects traffic; can sit between two nodes |
| A3 | Malicious peer | Runs a node, links to you directly, sends anything it likes |
| A4 | Malicious relay | Like A3, and is on the path between you and others |
| A5 | Sybil / spammer | Creates many identities and floods announces or messages |
| A6 | Local unprivileged process or web page | Another user's process on the same machine, or a web page in your browser |
| A7 | Thief of a disk or backup | Holds a copy of `~/.qxp/` |
| A8 | Radio attacker | Within range of a radio link: listens, transmits, replays, jams, and locates transmitters by direction finding |

Out of scope: an attacker with root or your user account on your machine (they own the keys), compromised hardware, and attacks on the Rust toolchain or OS.

## 3. Threats, mitigations, evidence, residual risk

STRIDE category in brackets: **S**poofing, **T**ampering, **R**epudiation, **I**nformation disclosure, **D**enial of service, **E**levation of privilege. Test names refer to `crates/qxp` (`adversarial::` and `overlay::` are in `tests/`).

| # | Threat | Mitigation | Evidence | Residual risk |
|---|---|---|---|---|
| T1 [I] | A1 reads messages | End-to-end: per-packet ephemeral X25519, HKDF-SHA256, ChaCha20-Poly1305. Links also encrypted (Noise NN) | `e2e::seal_open`, `e2e::wrong_recipient_cannot_open`; `adversarial::eavesdropper_learns_no_identities_or_content` | None known for content |
| T2 [I] | A1 learns who is linked to whom, node names, routing | Link encryption: only the two ephemeral Noise handshake keys are sent in clear. Identities, addresses, announces and packet headers are encrypted | `adversarial::eavesdropper_learns_no_identities_or_content` (records a real link, searches it for keys, addresses, name and message) | Peer IP addresses, record sizes and timing stay visible. Traffic analysis can link sender and recipient. **No anonymity** |
| T3 [I] | A4 (relay) learns who talks to whom | None | — | Relays see source and destination addresses, sizes and timing of everything they forward |
| T4 [S] | A2 sits between two nodes and impersonates one | Each side signs `"qxp-link-v1" ‖ role ‖ Noise handshake hash` with its Ed25519 key (SIGMA-style binding). A man in the middle has two different hashes and cannot sign either | `link::impersonation_rejected` | Anyone holding your `identity.key` *is* you |
| T5 [S] | A3 claims another node's address | Address is SHA-256 of both public keys; link proof and announce signatures need the secret key | `identity::address_roundtrip_and_binding`, `link::impersonation_rejected` | 128-bit address: finding a second key pair for it costs about 2¹²⁸ work |
| T6 [S] | A3 forges a message "from" someone | Sender signs inside the ciphertext; recipient checks the signature against the sender address | `e2e::spoofed_sender_rejected` | None known |
| T7 [T] | A2 alters, reorders, replays or drops link records | ChaCha20-Poly1305 per record with an implicit per-direction counter. Any failure closes the link; peers reconnect | `adversarial::tampered_link_is_dropped_and_nothing_corrupt_is_delivered` | Cutting a link is always possible (denial of service) |
| T8 [T] | A4 alters a forwarded packet | AEAD with AAD `dst ‖ src ‖ id ‖ eph`; recipient rejects it | `e2e::tampering_rejected`; `adversarial::decoders_never_panic_on_hostile_input` (20k mutated sealed packets, none accepted) | Relay can drop it instead (T11) |
| T9 [T] | Replay of an old end-to-end packet | Packet id dedup (last 65,536 ids); inbox dedup by sender and message id | `overlay::ring_delivers_exactly_once` | After 65,536 newer packets a replayed site request is answered again (no state change) |
| T10 [I] | Theft of the recipient's long-term key exposes recorded traffic | Links have forward secrecy (fresh Noise keys per link), so A1's recordings stay sealed at the link layer | — | End-to-end layer has **no forward secrecy**: a relay that kept ciphertext can read it once the recipient's X25519 key leaks |
| T11 [D] | A4 attracts traffic and drops it (blackhole) | Hop counts protected by a hash chain (T24). Up to 4 paths per destination. The sender tracks each message and site request until its end-to-end receipt; on silence it marks that next hop as failing for the destination and re-sends over another path (up to 6 sends). Receipts go over two paths; a repeated request makes the answering node switch its return path. Route repair on link loss | `adversarial::blackhole_relay_is_routed_around`; `overlay::route_heals_after_relay_loss` | A relay that is the only way to a node cannot be avoided. Only the sender learns, and only for its own traffic. Partial dropping slows delivery. Retries add traffic. Silent drops by `--contacts-only` recipients look like failures for that destination |
| T12 [D] | A3/A2 exhausts sockets with idle or half-open connections | At most 64 pending handshakes, 8 per IP, 5 s handshake timeout, 128 links total | `adversarial::idle_and_excess_connections_are_dropped` | An attacker with many IPs can fill the 64 pending slots and block new links while the attack lasts |
| T13 [D] | A3 floods frames or bytes over a link | Per-link token buckets (2000 frames/s, 16 MiB/s) applied as backpressure; frames ≤ 1 MiB; handshake records 32–256 bytes | `adversarial::garbage_peer_is_cut_off_and_node_keeps_working` | One peer can still use your CPU and bandwidth up to its bucket rate |
| T14 [D] | A5 floods the directory with fresh identities | Per-link budget of 10 new identities/s (burst 1000); one announce per origin per 250 ms; directory capped at 10,000 | `adversarial::rogue_node_cannot_flood_the_directory` (5000 Sybil announces) | A patient attacker, or one with many links, can still fill the 10,000 slots and crowd out real nodes. **No Sybil resistance** |
| T15 [D] | A5 spams your inbox | `--contacts-only` drops text from addresses not in your contacts, sends no receipt, and counts it | `adversarial::contacts_only_drops_strangers` | Off by default. Spam still costs bandwidth and decryption. Site requests are served to anyone |
| T16 [D/E] | A3 crashes the node or corrupts memory with malformed input | Bounds-checked decoders, length limits on every field, `#![forbid(unsafe_code)]` in the crate | `adversarial::decoders_never_panic_on_hostile_input` (100k random inputs + 20k mutations) | Random fuzzing, not coverage-guided. Dependencies (`snow`, `*-dalek`, `tokio`) contain `unsafe` |
| T17 [D] | A3 fills relay queues | Store-and-forward capped at 4096 packets / 64 MiB / 24 h, on disk as well as in memory. `queue.bin` is size-checked and decoded with the bounded wire decoder before use. Senders retry in rounds until a receipt arrives or the message expires (7 days), so a pushed-out packet is sent again | `overlay::store_and_forward_while_recipient_offline`; `persistence::*`; `node::tests::queue_file_decoder_survives_damage` | An attacker can fill the queue and push out real queued packets; recovery costs retries and delay. Relays keep others' ciphertext and metadata on disk (mode 0600) for up to 24 h |
| T18 [S] | User trusts a self-chosen `--name` | Names shown as "unverified" unless you set a petname with `qxp contact`; petnames shown with ✓ | Gateway UI; `/api/contacts` | Users can still be fooled on first contact. Confirm addresses out of band |
| T19 [E] | A6 web page drives the local gateway (CSRF, DNS rebinding) | Loopback bind; `Host` header must be loopback; `X-QXP-Token` required on every API call; 64-connection cap | `overlay::gateway_security_and_browsing` | Any process running as your user can read `gateway.json` and use the token |
| T20 [E] | A4 serves a hostile site page | CSP `sandbox` (no scripts, no same-origin), `default-src 'self'`, `form-action 'none'`; traversal-safe file serving | `overlay::gateway_security_and_browsing`, `site::serves_and_confines` | Relies on the browser enforcing CSP. HTML and CSS can still mislead (phishing-style content) |
| T21 [I] | A7 or another local user reads `identity.key` | Created 0600 in a 0700 data directory; the node **refuses to start** if the key is readable by group or others; key buffers zeroized | `identity::persist` (refuses 0644) | Key is not encrypted at rest. Anyone with your account or an unencrypted backup has it. Use full-disk encryption |
| T22 [T] | Vulnerable dependency | `Cargo.lock` committed, `--locked` builds, `cargo audit --deny warnings` in CI | `.github/workflows/ci.yml` | Audit only catches already-published advisories |
| T24 [T] | A4 lowers the hop count to look like the shortest path | Origin signs `anchor = H^16(seed)`; each hop applies `H` once; receivers check the chain. Lowering the count needs a SHA-256 preimage | `wire::tests::hop_count_cannot_be_lowered` | A relay can skip its own increment (look one hop closer). Colluding relays each gain one hop |
| T25 [D] | A2/A3 on the LAN forges discovery beacons to make nodes dial chosen addresses (wasted dials, or connection attempts aimed at a third host) | Beacons only trigger a dial; the Noise handshake and Ed25519 binding authenticate whatever answers (T4, T5). At most 8 discovery dials at once; one dial per address at a time | O7 virtual LAN run ([report](../research/experiments/0003-o7-lan-field-test/README.md)) shows discovery working; no test for forged beacons | Beacons are unauthenticated. A LAN attacker can keep the 8 dial slots busy, delaying discovery of real peers (explicit `--peer` links are unaffected), and can make nodes send TCP connection attempts to any LAN address |
| T26 [T] | A release binary is swapped or built from code that is not in the repository (compromised download, mirror or build machine) | `SHA256SUMS` in each release. A Sigstore-signed build-provenance attestation names the workflow and commit (`gh attestation verify`). Builds are reproducible, so anyone can rebuild and compare (`scripts/release-build.sh`); CI builds every target twice and fails on any difference. Third-party actions are pinned by commit hash. Releases are created as drafts that a maintainer publishes | `.github/workflows/release.yml` (`--check` on every build): all 5 targets identical across two paths on CI; attestation for `qxp-v0.1.0` names `release.yml` at the tag | Checksums and attestations only help people who check them. A compromised GitHub account or Actions runner can still sign a bad build; only an independent rebuild catches that. None has matched yet: a macOS rebuild with a newer Xcode differed, so a rebuilder needs the tools listed in `buildinfo-*.txt`. Binaries are not signed with Apple or Microsoft certificates. The toolchain and crates.io dependencies are trusted |
| T27 [S/T] | A8 on the radio channel takes over a working serial link, or injects, alters or replays records | Same Noise handshake and Ed25519 identity proof as TCP links, with a separate prologue. Every record is authenticated; a 64-record replay window, moved only by records that decrypt. A session becomes a link only after both ends accept each other's proof. While a link is up and alive, a session proving a different identity is refused | `serial::tests::records_survive_loss_and_reorder_but_not_replay_or_tamper`, `radio::intruder_on_the_channel_cannot_take_over_the_link` | A8 who holds the peer's key can replace the link (as on TCP). When the link has been silent for 30 s, any station that proves its own identity can take the port: the link then goes to a different, authenticated node, which the routing layer treats like any other peer |
| T28 [D] | A8 jams the channel, floods it with handshakes, or sends garbage to keep a radio link down | Framing resynchronises on the next zero byte; malformed messages are dropped; the receive buffer is bounded. A flood of handshakes costs one X25519 operation and one reply each, limited by the channel's own rate. A working link is not replaced by a foreign identity | `serial::tests::deframer_resyncs_after_noise_and_bounds_memory`, `serial::tests::parser_never_panics`, `radio::radio_link_recovers_after_going_out_of_range` | Jamming stops the link; nothing at this layer can prevent it. Handshake floods use air time that real traffic needed. Traffic then waits in queues and is retried end to end (T17) |
| T29 [I] | A8 learns from radio traffic that a node exists, where it is, when it talks and how much | Content, identities, addresses and routing data are encrypted on the link | — | Transmissions are visible and can be located by direction finding. Record sizes and timing leak activity. Anyone who starts a handshake learns the responder's public identity from its `Hello`. A robot that must stay hidden should not transmit |
| T23 [R] | Sender later denies sending a message | Message signature is inside the ciphertext; the recipient can show it to others | — | QXP gives **no deniability**: recipients hold a transferable signature |

## 4. What would change this assessment

- An independent review or a working attack on any row: update the row, add a test, and record it in the changelog below.
- Measurements of retry traffic and delivery time on a real network (ROADMAP O7): T11 evidence improves.
- Onion routing or mixing: T2 and T3 residual shrinks. Nothing like this is planned yet.
- Ratcheted sessions (e.g. Double Ratchet) between contacts: T10 and T23 residual shrinks.
- Coverage-guided fuzzing (cargo-fuzz) in CI: T16 evidence improves.

## Changelog

- 2026-12-03: First version, written with link encryption, abuse limits and contacts-only mode.
- 2026-12-03: A8 and T27–T29 added for serial and radio links (ADR-0030, ROADMAP O11).
- 2026-12-03: T11 updated and T24 added for hash-chain hop counts and receipt-driven multipath (ADR-0029).
- 2026-12-03: T17 updated: queue and outbox persisted, sender retries until receipt or expiry (ROADMAP O9).
- 2026-12-03: T26 evidence updated after the first release run: same-machine reproducibility holds on CI; a cross-machine macOS rebuild with a newer Xcode did not match.
- 2026-12-03: T26 added: reproducible release binaries with checksums and provenance attestations (ROADMAP O8).
- 2026-12-03: T25 added: discovery now sends per-interface beacons (found by the O7 run) and caps discovery dials at 8.
- 2026-12-03: T22 in practice: the new CI audit flagged RUSTSEC-2026-0620 (`curve25519-dalek` 4.1.3, AVX-512 scalar multiplication bug). Fixed by moving to `ed25519-dalek` and `x25519-dalek` 3.0, which use the patched `curve25519-dalek` 5.1.
