# ADR 0027: Build QXP as an offline-capable overlay network, and start implementing it

| Field | Value |
|---|---|
| Status | **Accepted** (founder decision D7, 2026-12-03) |
| Date | 2026-12-03 |
| Deciders | Founder |
| Related | [Vision §4](../vision.md#4-what-qai-is-not); ADR-0004 (QUIC transport); ADR-0002 (Rust workspace); ADR-0003 (deterministic CBOR/COSE); [ROADMAP](../../ROADMAP.md) D2, D7; [`crates/qxp`](../../crates/qxp/) |

## Context

On 2026-12-03 the founder set a new goal: QAI must become a **usable alternative to the internet**. Until then the recorded scope said the opposite. Vision §4 said QAI is "not a new transport", D2 dropped "internet" from the positioning, and the roadmap gate said no code before Phase 0 is accepted.

Software cannot replace the physical internet: fibre, radio spectrum and routers. What software can remove is dependence on the parts that make users rely on third parties:

- an ISP's upstream connection;
- DNS and its registries;
- certificate authorities;
- central servers and platforms.

Several existing systems already do this. Each covers part of it:

| System | What it does | Gap for this goal |
|---|---|---|
| Reticulum | Key-addressed mesh over any medium (LoRa, serial, IP); announces; E2E encryption | Python reference; no browsable web layer by default |
| Yggdrasil, cjdns | Key-derived IPv6 overlay; every IP app works | Still need an underlay link; no store-and-forward |
| libp2p / IPFS | Peer identity, DHT, content addressing | Heavy; content addressing, not node services; relies on bootstrap nodes |
| Briar | Messaging over Bluetooth, Wi-Fi, Tor | Messaging only |
| Scuttlebutt | Offline-first signed feeds, gossip | Append-only social feeds |
| Hyphanet (Freenet) | Anonymous content store | Slow; anonymity-first design |

The design pattern that recurs, and that the founder chose, is a **self-addressed overlay**:

- a node's address is a hash of its public keys;
- routing is learned from signed announcements;
- payloads are end-to-end encrypted;
- packets wait in a queue when there is no path;
- it runs over whatever links exist, whether those are internet links, a LAN with no upstream, or a direct cable.

## Decision

1. QAI builds the **QXP overlay**: a network layer whose addresses, routing and encryption depend on no ISP, DNS, CA or central server. It runs over the internet when that is available, and without it.
2. The roadmap gate is lifted **for the overlay only**. The VCX research track (Phases 0–6) keeps its gates. VCX jobs may later run over the overlay as one of its applications.
3. **Addresses** are 128-bit hashes of a node's Ed25519 and X25519 public keys. No address is assigned by anyone.
4. **Routing** floods signed announces with a hop count. Each node keeps the freshest, shortest route, re-announces periodically, and drops routes when links fail or announces stop.
5. **Every application payload is end-to-end encrypted**, using X25519, HKDF-SHA256 and ChaCha20-Poly1305. Each payload is signed by its sender with Ed25519. Relays see only the header.
6. **Store-and-forward.** A packet with no route waits, within limits, at the node where the path ends.
7. **Links** are, in v0, TCP over any IP network. LAN neighbours find each other automatically over UDP broadcast and multicast. The link layer is kept separate so that non-IP links can be added: serial, LoRa, Bluetooth.
8. **First applications:**
   - messaging with delivery receipts;
   - static websites served from a node's address;
   - a local HTTP gateway, so that any ordinary browser can use the overlay.
9. **Wire format v0** is a fixed-layout binary encoding. It is deterministic by construction, but it is not the CBOR/COSE of ADR-0003. Moving to CBOR/COSE is deferred until the format is stabilized.
10. **Implementation:** Rust, in the `crates/qxp` workspace member, per ADR-0002. The crypto comes only from maintained libraries (RustCrypto, dalek).

## Alternatives considered

| Alternative | Why not chosen |
|---|---|
| Adopt Reticulum or Yggdrasil and contribute upstream | Remains open. Building our own keeps the VCX evidence model and the overlay in one design. Interoperating with Reticulum's link layer is a candidate later step |
| Keep the scope "alternative to centralized cloud compute" (VCX MTD only) | The founder rejected it: the goal is a network people can use, not only a compute exchange |
| Stay in Phase 0 and write an evaluation only | The founder rejected it |
| QUIC links now (ADR-0004) | They need TLS certificates or a custom verifier, and extra dependencies. TCP plus key-possession proof is enough for v0. QUIC remains a link type to add |

## Consequences

**Positive:**
- QAI has running, tested software for the first time.
- Two machines on a network with no internet connection can message each other and browse each other's sites.
- Each node controls its own address.

**Negative and new risks:**
- **No link encryption.** Relays and observers on a link see packet headers: source address, destination address and size.
- **Unsigned hop counts.** A malicious relay can claim short routes and attract traffic, then drop it (blackhole).
- **No Sybil resistance or flood control.** Announce flooding limits the network to roughly hundreds of nodes.
- **Volatile queue.** The store-and-forward queue lives in memory and is lost on restart.
- **Untrusted names.** Human-readable names are labels anyone can claim. Users must compare addresses.
- **Unverified LAN discovery.** It could not be verified in the development environment, where broadcast and multicast loopback were blocked. Explicit `--peer` links were verified.

These are recorded in [limitations §8](../limitations.md#8-qxp-overlay-prototype).

## Evidence needed / review trigger

- A two-machine test on a LAN with no upstream connection, recorded with commands and output.
- An independent security review of `crates/qxp/src/e2e.rs`, `wire.rs` and the gateway.
- Revisit routing if a network grows past ~100 nodes, or once a blackhole attack is demonstrated.

## Changelog

- 2026-12-03: Accepted (founder decision D7). Prototype `qxp` 0.1.0 implemented, with 19 automated tests.
