# Known Limitations

| Field | Value |
|---|---|
| Status | Draft v0.1, Phase 0 |
| Date | 2026-11-29 |

This document is normative for project communication. README files, talks, papers and release notes **must not** contradict it. When a limitation is lifted, update this file in the same change.

## 0. Implementation status

**Updated 2026-12-03.** The only implemented component is the **QXP overlay prototype** (`crates/qxp`, version 0.1.0): node identity, links, routing, store-and-forward, encrypted messaging, static sites and a local web gateway. Its limits are in §8. Its tests run locally with `cargo test`. No CI exists yet, so by the roadmap's reporting rule no test is "passing" in the CI sense.

**The VCX exchange has no implementation.** Agreements, execution, evidence, verifier and quantum backend are all unbuilt. Every VCX capability described in the repository is planned.

## 1. Evidence and verification

1. **A signed Execution Statement is not proof of correct computation.** It proves that the holder of an executor key asserted a result for an agreement. Nothing more.
2. **Remote attestation is conditional.** It relies on the hardware vendor's root of trust and on the absence of exploitable TEE vulnerabilities, of which there is a documented history. It shows *what was measured*, not that outputs are correct.
3. **Re-execution assumes determinism and at least one honest executor.** If all selected executors collude, or are controlled by one adversary (Sybil), redundancy proves nothing.
4. **Nondeterministic workloads cannot be verified by exact re-execution.** That covers most GPU inference. QAI Alpha does not claim any assurance for GPU inference beyond a signed claim, plus attestation where available.
5. **Statistical verification is probabilistic.** It gives confidence bounds under a model, never certainty.
6. **Succinct proofs (zkVM/SNARK/STARK) are not in Alpha.** Where added later, their guarantees depend on the soundness of the proof system and its implementation, and on any trusted setup.
7. **Verification checks the agreed workload, not its intent.** If the workload itself is buggy or malicious, a perfectly verified execution of it is still buggy or malicious.

## 2. Quantum

1. **QAI Alpha performs no quantum communication and is not a quantum network** in the sense of RFC 9340. All networking is classical.
2. **The quantum node in Alpha is a classical simulator.** Results are classical computations of quantum circuit statistics. Every execution statement from a simulator **must** carry `backend.kind = "simulator"`.
3. **Simulation is exponentially expensive.** A state vector needs 2ⁿ complex amplitudes (16 GiB at n = 30 in complex128). Alpha targets small circuits only.
4. **Real QPU results cannot be verified by re-execution.** They are noisy, stochastic and, at advantage scale, not classically simulable. For real hardware, QAI can offer only signed claims, provider attestation (if any), statistical checks, and output checks for problems with efficient classical verifiers.
5. **The quantum-communication interface is a placeholder boundary.** No entanglement distribution, QKD or teleportation is implemented or simulated in Alpha.

## 3. AI

1. **AI recommendations are advisory.** They carry no authority and cannot authorize execution.
2. **AI output quality is not guaranteed or measured in Alpha.** The deterministic scheduler is the reference behavior.
3. **AI components are vulnerable to prompt injection** from workload metadata and advertisements. The architecture contains this by never granting AI components authority. It does not make the AI itself robust.

## 4. Security and trust

1. **No confidentiality of workload data from the executor** unless the executor provides a TEE (conditional, see §1.2). Executors see inputs and outputs.
2. **No Sybil resistance for open membership.** Alpha and Beta assume closed or federated membership with trust-domain-issued identities.
3. **Availability is not guaranteed.** A malicious coordinator or executor can refuse service, delay or drop work. QAI detects and records failures. It cannot force execution.
4. **Trust anchors are configured manually** in Alpha. A compromised trust-domain root compromises every identity it issued.
5. **Clock dependence.** Expiry and replay windows assume loosely synchronized clocks within a configured skew.
6. **Post-quantum signatures are optional and provisional.** The baseline signature algorithm (Ed25519) is not quantum-resistant. PQ suites depend on COSE ML-DSA identifiers, which were not final RFCs at the time of writing, and on library maturity.
7. **Not independently audited.** No security audit has been performed.

## 5. Protocol and interoperability

1. **The protocol name QXP has not been cleared.** It replaced the working name "QNP", which collides with an existing quantum network protocol (Kozlowski et al., CoNEXT 2020). A web search found no protocol named QXP, but no trademark search has been done (§7.3).
2. **Only one implementation is planned.** "Interoperability" is untested until a second, independent implementation exists. Conformance test vectors are the first step, not proof.
3. **Wire formats are unstable** until the first versioned release. No compatibility promise before then.

## 6. Scale and performance

1. **No performance data exists.** Any number quoted before published benchmarks exist is wrong by definition.
2. **Alpha targets a handful of nodes** with static bootstrap discovery. No DHT, gossip or large-scale discovery.
3. **SQLite storage** is per-node and single-writer. It is not a distributed database.

## 7. Legal and governance

1. **Licensing is decided but not yet in force.** Apache-2.0 for code and CC BY 4.0 for specifications were chosen on 2026-11-29 (ROADMAP D3), conditional on legal review. No LICENSE files exist yet. Until they do, the repository grants no license.
2. **Founder-led governance** is a single point of decision-making until the governance model evolves (see GOVERNANCE.md when written).
3. **Trademark clearance** for "QAI" and the final protocol name has not been done.

## 8. QXP overlay prototype

These apply to `crates/qxp` 0.1.x ([ADR-0027](adr/0027-offline-capable-overlay.md), [ADR-0028](adr/0028-overlay-link-security-and-abuse-limits.md), [ADR-0029](adr/0029-blackhole-resistant-routing.md), [ADR-0030](adr/0030-serial-and-radio-links.md), [ADR-0031](adr/0031-large-files-mirrors-and-signed-names.md), [ADR-0032](adr/0032-remote-jobs-with-signed-receipts.md)). Threats, mitigations and tests: [overlay threat model](overlay-threat-model.md).

1. **It needs some physical link.** QXP removes the dependence on ISPs, DNS, certificate authorities and central servers. It does not create connectivity. Nodes must share some IP network (a LAN, ad-hoc Wi-Fi, a cable, the internet) or a point-to-point serial or radio link (§8.14).
2. **Relays see metadata; no anonymity.** Links are encrypted (Noise NN, [ADR-0028](adr/0028-overlay-link-security-and-abuse-limits.md)), so a passive observer of a link sees only peer IP addresses, record sizes and timing. Every relay still sees the source and destination addresses, sizes and timing of what it forwards. Traffic analysis can link sender and recipient. QXP provides **no anonymity**.
3. **Routing resists blackholes only where an honest path exists.** Hop counts are protected by a hash chain, so a relay can look at most one hop closer than it is. Senders route around a next hop that does not deliver: they keep up to 4 paths and retry when the end-to-end receipt does not come ([ADR-0029](adr/0029-blackhole-resistant-routing.md)). This costs up to 6 sends per message and a delay of `ack_timeout` (15 s by default) per failed path. A relay that is the only way to reach a node can still drop everything. Colluding relays can appear several hops shorter. Only the sender learns from failures; there is no shared reputation. Announce floods are rate-limited (one per origin per 250 ms, 10 new identities per second per link), not prevented.
4. **No Sybil resistance; spam control is opt-in.** Anyone can create any number of addresses. A node remembers at most 10,000 identities, so a patient flood of fresh keys can still crowd out real nodes. By default any node that knows your address can fill your inbox; `--contacts-only` drops messages from non-contacts, but they still cost bandwidth, and site requests are served to anyone.
5. **Names are not identities.** The `--name` label is self-chosen and unverified, and two nodes can share a name. Only the 26-character address identifies a node. Local petnames (`qxp contact`) are shown with ✓; anything else is shown as unverified. Confirm an address out of band before you make it a contact. Signed names (`qxp name`, [ADR-0031](adr/0031-large-files-mirrors-and-signed-names.md)) are relative to such a contact: `hq/maps/site-3` is only as right as the address you saved as `hq`. There are no global names.
6. **Store-and-forward is bounded, and delivery is not guaranteed.** Each node keeps at most 4096 queued packets and 64 MiB, each for at most 24 h. The queue is saved to `queue.bin` every 2 s, so a crash loses at most the last 2 s. The sender keeps each message in `outbox.json` and retries it in rounds, with waits growing to 30 minutes and a new round as soon as a route appears. After 7 days it marks the message *expired* and stops. So a message reaches a node that is offline for less than 7 days only if a path to it reappears in that time. A full queue drops its oldest packets. Retries add traffic. Relays store others' ciphertext and metadata on disk (`queue.bin`, mode 0600).
7. **No end-to-end forward secrecy.** Links use fresh keys per connection. End-to-end packets use a fresh ephemeral key on the sender's side but are encrypted to the recipient's long-term X25519 key: if that key is stolen, any ciphertext a relay kept can be read. Signatures inside messages are transferable, so QXP offers no deniability. The key file is not encrypted at rest (the node refuses to start if it is readable by other users); use disk encryption.
8. **Scale.** Every announce is flooded to every node every 60 s. This is suitable for tens to low hundreds of nodes, not for the size of the internet. No performance measurements exist.
9. **Sites are small and static.** Site files are limited to 768 KiB each; larger files go as blobs (item 15). The gateway blocks scripts and external resources on overlay pages. There is no search.
10. **LAN discovery is verified only on virtual LANs.** Beacons go out on UDP port 4243 on every IPv4 LAN interface, to the subnet broadcast address and a multicast group, so no default route is needed. This was verified between Linux hosts on isolated virtual networks, including relaying between two segments ([O7 report](../research/experiments/0003-o7-lan-field-test/README.md)). It has not been verified on real Wi-Fi, between macOS machines or on Windows. Some networks (guest Wi-Fi, client isolation) block it; use `--peer` there. Beacons are not authenticated: anyone on the LAN can make a node dial an address of their choice, up to 8 at a time. The link handshake still authenticates whatever answers.
11. **Wire format v0 is unstable** and is not the CBOR/COSE encoding of ADR-0003. Expect incompatible changes.
12. **Not reviewed.** No independent security review of the overlay has taken place. The adversarial tests and the [overlay threat model](overlay-threat-model.md) are the project's own work. Resource limits (128 links, 64 pending handshakes, 8 per IP, per-link rate limits) bound what one peer can do; an attacker with many IP addresses can still block new links while an attack lasts. The local gateway's protections are untested against a determined local attacker: loopback-only binding, `Host` header check, access token, and CSP sandbox for overlay content.
13. **Release binaries are not code-signed.** macOS and Windows binaries carry no Apple or Microsoft signature, so the system warns about them or blocks them on first run. Integrity rests on `SHA256SUMS`, the provenance attestation and reproducible builds ([getting started §1](getting-started.md#1-install)). Reproducing a build needs the same tools as the release (on macOS, the same Xcode version). No rebuild on a different machine has matched a release yet, and no one outside the project has tried.
14. **Serial and radio links are point to point, slow, and tested only in simulation.** `--serial` runs a link over a UART, USB serial adapter, telemetry radio, LoRa modem in transparent mode or Bluetooth serial ([ADR-0030](adr/0030-serial-and-radio-links.md)). One port links to exactly one peer: a shared channel with three or more stations (a LoRa mesh on one frequency) is not supported, and a second station is refused while the link is up. Frames above `8 × rate` bytes (at most 65 000) do not cross a radio link, so large site files need an IP path or must be sent as blobs (item 15). Throughput is what the radio gives: at 9600 baud, a short message takes about a third of a second on air. Encryption hides content and identities, but not that a station transmits, when, or where it is (direction finding). A jammer stops the link. Duty-cycle and power limits of licence-free bands are the operator's responsibility: set `rate` low enough. Tested with simulated lossy radios, pseudo-terminals and loopback only; no real radio hardware yet.
15. **Large files and names: no privacy, no quota, simulated tests only.** `qxp blob` publishes a file of up to 64 GiB under the hash of its contents, and any node holding it can serve it; every 2 KiB block is checked, so a mirror cannot change the file ([ADR-0031](adr/0031-large-files-mirrors-and-signed-names.md)). Limits:
    - A blob id is not a secret: anyone who has it can fetch the file from any node that holds it. Encrypt private files before adding them.
    - The node that serves a blob or a name record sees which address asked for it and when.
    - Fetched blobs stay on disk until removed with `qxp blob rm`; there is no quota or eviction.
    - A mirror can keep serving an older name record (freeze) until it expires; it cannot serve an older one to a node that has seen the newer one, and cannot forge one. Records are not renewed automatically.
    - Over a radio, blobs need a `rate` of at least about 320 B/s.
    - Tested on loopback and simulated radios with up to four nodes; not on real radios or large fleets.
16. **Remote jobs: a receipt is the executor's word, and services are not sandboxed.** `qxp job run` asks another node to run one of the services its operator installed (`qxp run --service`), and returns the result with a request and receipt that `qxp job verify` checks offline ([ADR-0032](adr/0032-remote-jobs-with-signed-receipts.md)). This is **not VCX**: there is no agreement, attestation, reproduction or evidence bundle, and VCX remains unimplemented. Limits:
    - A receipt shows who asked for what and what the executor says it ran. It does not show that the program ran, that the program hash is true, or that the output is correct.
    - Service programs run with the node's user account and process data from requesters; QXP does not sandbox them. Jobs come from contacts only unless `--jobs-open`.
    - A job running when its executor restarts runs again. Services with side effects must be idempotent.
    - The executor sees the job's parameters, inputs and outputs, and keeps the inputs and outputs until removed.
    - Tested on loopback and a simulated radio, with test services; not with real robot software or radios.
