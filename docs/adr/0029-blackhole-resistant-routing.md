# ADR 0029: Hop-count hash chains and receipt-driven multipath to resist blackhole relays

| Field | Value |
|---|---|
| Status | **Accepted** (ROADMAP O10, requested by the founder 2026-12-03) |
| Date | 2026-12-03 |
| Deciders | Founder |
| Related | [ADR-0027](0027-offline-capable-overlay.md); [ADR-0028](0028-overlay-link-security-and-abuse-limits.md); [overlay threat model](../overlay-threat-model.md) T11, T24; [limitations §8](../limitations.md#8-qxp-overlay-prototype) |

## Context

Before this change the overlay was trivially blackholed. Announces were signed by their origin, but the hop count was not. A malicious relay could re-send any announce with `hops = 0`, become everyone's shortest path, and drop the traffic. Each node kept a single route per destination, so nothing routed around it. The sender had no signal except a receipt that never came.

Options considered:

| Option | Why not (alone) |
|---|---|
| Sign every hop (each relay signs the hop count it adds) | Relays can still forward and then drop; costs a signature per hop per announce |
| Shared reputation (nodes gossip who misbehaves) | Sybils and liars poison it; hard to make sound |
| Probe packets to test each path | Probes are distinguishable unless they look like data; adds traffic |
| Onion or source routing | Large redesign; needs topology knowledge |

## Decision

Combine two cheap local mechanisms.

### 1. Hash-chain hop counts (as in SEAD, Hu, Johnson and Perrig 2002)

- The origin picks a random 32-byte `seed` for each announce and signs `anchor = H^16(seed)`. Here `H(x) = SHA-256("qxp-hop-v1" ‖ x)` and 16 is `MAX_HOPS`.
- It sends `hops = 0, proof = seed`.
- Each relay sends `hops + 1, H(proof)`.
- A receiver accepts only if `H^(16 − hops)(proof) = anchor`.
- Lowering the hop count requires a preimage of SHA-256. The cheat that remains is a relay not adding its own hop, which makes it look one hop closer than it is.

### 2. Multipath routing driven by end-to-end receipts

- **Several paths.** A node keeps up to 4 candidate next hops per destination, one per link that delivered a valid announce.
- **Path order.** Paths are ordered by recent delivery failures, then announce freshness, then hop count.
- **Tracking.** Each message and site request a node originates is tracked until its end-to-end receipt (`Ack` or `Resp`) arrives.
- **Retry on silence.** If no receipt arrives within `ack_timeout` (default 15 s), the sender:
  - records a failure against the next hop it used for that destination;
  - re-seals the message with a new packet id;
  - sends it over the next-best path, up to 6 sends in all.
- **Forgetting.** A receipt clears the failure. Failures are forgotten after 10 minutes.
- **Return path.**
  - Receipts (`Ack`) go out over the two best paths.
  - A request that arrives a second time tells the answering node that its first answer was lost, so it records a failure against the next hop it used for that answer.
- **No echo.** Relays never send a packet back over the link it came in on, or to its own sender.
- **Alternative offer.** When a node hears a non-best copy of an announce, it passes it once per round to its best next hop. Distance-vector split horizon would otherwise hide every alternative from that neighbour.

Evidence:
- `wire::tests::hop_count_cannot_be_lowered`
- `adversarial::blackhole_relay_is_routed_around`. In this test, a rogue relay uses the allowed one-hop cheat to become the preferred route both ways, and drops all data. A message and its receipt still get through, with no duplicate in the inbox. A site request still succeeds. Both ends end up avoiding the relay.

## Consequences

- **Wire change.** Announces carry 64 more bytes (anchor and proof), and verifying one costs up to 16 SHA-256 operations. `ANNOUNCE_CTX` becomes `qxp-announce-v1`. Wire format v0 is unstable and nothing is deployed.
- **Detection is local and only covers a node's own traffic.** A relay does not learn anything about traffic it forwards for others. No reputation is shared, on purpose, so lying about others is not possible.
- **Extra traffic.** Retries can send a message up to 6 times. A recipient that silently drops messages (`--contacts-only`) costs a stranger these retries and marks honest relays as failing for that one destination for up to 10 minutes.
- **Remaining attacks.** These are written down in the threat model and in limitations §8:
  - a relay that is the only way to reach a node cannot be avoided;
  - colluding relays can each skip their increment and appear several hops shorter;
  - a relay that drops only some traffic slows delivery rather than stopping it;
  - site answers use one path, so a bad return path costs extra retries.
- **Not yet measured.** These mechanisms are tested on loopback topologies, not measured on a real network.

## Evidence needed / review trigger

- Reopen if a test or report shows any of these:
  - a lowered hop count being accepted;
  - a blackhole that the sender cannot route around although an honest path exists.
- Measure retry traffic and time-to-delivery on a real multi-machine network (ROADMAP O7).

## Changelog

- 2026-12-03: Accepted with the implementation.
