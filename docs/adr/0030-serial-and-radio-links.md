# ADR 0030: Links over serial ports and radio modems, for machines with no IP network

| Field | Value |
|---|---|
| Status | **Accepted** (ROADMAP O11, requested by the founder 2026-12-03) |
| Date | 2026-12-03 |
| Deciders | Founder |
| Related | [ADR-0027](0027-offline-capable-overlay.md); [ADR-0028](0028-overlay-link-security-and-abuse-limits.md); [ADR-0029](0029-blackhole-resistant-routing.md); [overlay threat model](../overlay-threat-model.md) T27–T29; [limitations §8](../limitations.md#8-qxp-overlay-prototype) |

## Context

Robots, drones, field sensors and vehicles ("physical AI") often have no IP network where they work:
- a field robot or drone has a telemetry radio to its base;
- a sensor on a farm or a pipeline has a LoRa module;
- a machine on a factory floor has a UART or RS-485 cable to a gateway;
- a handheld controller pairs over Bluetooth serial.

Before this change QXP links ran only over TCP, so none of these devices could join the overlay. ADR-0027 kept the link layer separate so that non-IP links could be added later.

Every one of these media looks the same to software: a serial byte stream, as UART, USB serial, SiK and RFD telemetry radios, LoRa modules in transparent mode, and Bluetooth SPP all present it. It is also unlike TCP in three ways:
- bytes are lost and corrupted;
- it is slow: from a few hundred bytes per second up to about 10 KB/s;
- anyone in radio range can listen and transmit.

The TCP link format cannot survive this. Its implicit record counter breaks on the first lost byte, and the link closes.

| Option | Why not (alone) |
|---|---|
| Run IP over the serial line (SLIP or PPP) and keep TCP | TCP over a lossy, slow radio stalls badly. Needs OS configuration on every device. Every loss still closes the link |
| Interoperate with Reticulum's interfaces | Its link and packet formats are its own. Following them would tie QXP's security design to another project's choices. It remains a candidate later step (ADR-0027) |
| Radio-specific drivers (LoRa chips through SPI, BLE GATT) | Hardware-specific code for each chip. Transparent serial modems already cover these radios with one code path |

## Decision

Add a second link type that runs over any byte stream that may lose or corrupt data (`crates/qxp/src/serial.rs`, `crates/qxp/src/node/serial_link.rs`).

### Wire format

1. **Framing.** Each message is COBS-encoded between two zero bytes. Line noise, or a message cut short by a radio gap, costs only that message. The next zero resynchronises the receiver. The receiver buffers at most one maximum message, then skips to the next zero.
2. **Handshake.** The same Noise `NN_25519_ChaChaPoly_BLAKE2s` as TCP links, with its own prologue (`qxp-serial-v1`). The messages are:
   - `H ‖ sid ‖ e`;
   - `h ‖ sid ‖ e, ee`.

   `sid` is a random 8-byte session id. A lost handshake message is not repaired; the node starts a new handshake.
3. **Records.** `R ‖ sid ‖ nonce ‖ ciphertext`, where nonce is a u64 sent in the clear. Each record decrypts on its own, so a lost record costs only itself.
   - A 64-record sliding window rejects replays, as in WireGuard.
   - A record moves the window only after it has decrypted, so forged nonces cannot shift it.
   - An empty record is a keepalive.
4. **Identity.** Exactly as on TCP links: `Hello`, then an Ed25519 signature over `LINK_CTX ‖ role ‖ handshake hash`. A session becomes a link only when **both** ends have checked the other's proof, and each has said so with an empty record. Proofs and acceptances are repeated until they arrive.

### Behaviour

5. **Handshake retry.** While no link is up, a node sends a fresh `H` every 3 s, plus up to 1 s of jitter, and longer on a slow radio. When both ends start at once, the lower session id goes ahead and the other end answers it. A peer that restarts is picked up the same way, without waiting for the old link to time out.
6. **Anti-hijack.** While a link is up and has heard from its peer in the last 30 s, a new session that proves a *different* identity is refused. Another station on the channel cannot take over a working link. A session from the *same* identity, such as the peer after a restart, replaces the old one.
7. **Liveness.** An empty record goes out when the link has been quiet for 5 s. A link that hears nothing for 30 s goes down, and the handshake starts again. The radio going out of range and coming back is the normal case, not an error.
8. **Priority.** Handshake, identity and keepalive messages go out first, then data packets and receipts, then announces.
   - Up to 64 announces wait; beyond that the oldest is dropped. A newer announce from each origin follows within one announce interval.
   - Data waits up to 256 frames or 2 minutes of air time; beyond that a packet is dropped and the end-to-end retry (ADR-0029, O9) resends it later.
9. **Pacing.** Writes are paced to `rate` bytes per second (default: baud ÷ 10), so a modem's buffer never overflows. LoRa modules are usually slower over the air than on their UART, so `rate` must be set to the air rate.
10. **Frame size.** A serial link carries frames up to `8 × rate` bytes, at least 1 KB and at most 65 000. This keeps one frame from holding the radio long enough to starve keepalives.
    - A larger frame is not offered to the link at all; the node uses another path or queues it.
    - Large site files therefore need an IP path. Large files published as blobs (ADR-0031) do cross, in pieces sized to fit.
11. **Routing.** A serial link is an ordinary link for routing: signed announces, hash-chain hop counts and receipt-driven multipath (ADR-0029) all apply. A path over it counts 3 extra hops when choosing among paths. The effect:
    - a node prefers a fast IP link and falls back to the radio when the IP link goes;
    - a TCP link and a serial link to the same peer run side by side.
12. **Configuration.**
    - On the command line: `qxp run --serial PATH[:BAUD][,rate=BYTES_PER_SEC]`, repeatable.
    - From a program: `Node::attach_stream(label, stream, rate)` runs a link over any async byte stream. This is for embedding in a robot's own process or attaching a radio it already manages.
    - Ports are opened with the `serialport` crate (MPL-2.0; flagged for legal review alongside the other dependencies), built without `libudev` so static Linux builds keep working.
    - A device that rejects serial settings, such as a pseudo-terminal or a Bluetooth serial device the OS set up, is used as a plain byte stream.
    - A port that fails, for example a USB radio unplugged, is reopened every 5 s.

Evidence (`crates/qxp/tests/radio.rs`, with radios simulated in memory at a fixed air rate):
- `serial_link_carries_messages_and_sites`: a message with its receipt, and a site page, over a radio alone.
- `robot_and_operator_talk_through_a_lossy_radio_and_tcp`:
  - robot —(960 B/s radio, about 1 byte in 1000 lost or corrupted)— base —(TCP)— operator;
  - five reports reach the operator, and a command reaches the robot, all with receipts and no duplicates.
- `radio_link_recovers_after_going_out_of_range`: the link goes down, comes back by itself, and a message sent during the outage is delivered.
- `radio_takes_over_when_tcp_is_cut`: TCP and radio links to the same peer; the TCP link is cut, and delivery carries on over the radio.
- `intruder_on_the_channel_cannot_take_over_the_link`: a third station hears the channel, replays old handshake messages and starts its own. It is refused, and neither side gets a link to it.
- Unit tests in `serial.rs` cover:
  - COBS round trips;
  - deframer resync and memory bound;
  - the replay window;
  - records surviving loss and reordering but not replay or tampering;
  - parser fuzzing;
  - `--serial` parsing.
- Manual check, recorded here: two `qxp run --serial` processes on macOS over a pseudo-terminal pair. Link up, message delivered with its receipt.

## Consequences

- **Machines without IP join the overlay.** A robot behind a telemetry radio is addressable by its key, gets end-to-end encrypted messages with receipts, can publish a small site (status page, last readings), and is reachable from anywhere its base station connects to.
- **Point to point only.** One port carries a link to one peer. A shared channel with three or more stations, such as a LoRa mesh on one frequency, is not supported: the extra stations are refused while a link is up. Multi-station radio needs addressing on the channel and is future work.
- **Radio is visible.** Encryption hides content, identities and routing data, but not that a station is transmitting, when, or how much. Direction finding can locate a transmitter. A jammer stops the link; nothing at this layer can prevent that.
- **Identity on handshake.** A station that starts a handshake learns the responder's public identity from its `Hello`, as on TCP. Identities are not secret; announces carry them anyway.
- **Regulations are the operator's job.** Licence-free bands limit duty cycle and power; in the EU's 868 MHz band, for example, often to 1 % duty cycle. `rate` must be set low enough to respect them; QXP does not know the band.
- **Throughput.** At 9600 baud a short message takes about a third of a second on air, and a full routing table takes several announce intervals to cross. Large site files do not fit over a radio link; large files cross it as blobs, in small verified pieces ([ADR-0031](0031-large-files-mirrors-and-signed-names.md)).
- **New dependency.** `serialport` 4.x (MPL-2.0), with transitive `nix` (Unix), `io-kit-sys` and `core-foundation` (macOS), and `windows-sys` (Windows).
- **Not yet tested on real radios.** Simulated radios, pseudo-terminals and loopback only.

## Evidence needed / review trigger

- Run it over real hardware and record the results under `research/experiments/`:
  - SiK or RFD telemetry radios between two machines;
  - a LoRa transparent-mode pair at a realistic air rate;
  - a Bluetooth SPP link.
- Reopen if:
  - a link can be taken over by a station that cannot prove the current peer's identity;
  - a damaged or replayed record is accepted;
  - a lossy link that still carries some traffic flaps instead of staying up.
- Multi-station shared channels need a new decision.

## Changelog

- 2026-12-03: Accepted with the implementation.
- 2026-12-04: Throughput consequence notes that blobs (ADR-0031) cross radio links.
