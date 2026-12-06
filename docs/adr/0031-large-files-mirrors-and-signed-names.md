# ADR 0031: Large files, content-addressed mirrors and signed names

| Field | Value |
|---|---|
| Status | **Accepted** (ROADMAP O12, requested by the founder 2026-12-04) |
| Date | 2026-12-04 |
| Deciders | Founder |
| Related | [ADR-0027](0027-offline-capable-overlay.md); [ADR-0029](0029-blackhole-resistant-routing.md); [ADR-0030](0030-serial-and-radio-links.md); [overlay threat model](../overlay-threat-model.md) T30–T34; [limitations §8](../limitations.md#8-qxp-overlay-prototype) |

## Context

Before this change a node could publish only a small static site: each file had to fit in one end-to-end packet, at most 768 KiB. There was no way to say "the current map of site 3" other than a 26-character address plus a path, and a file could come only from the node that published it.

That is not enough to replace the internet for a fleet of robots, drones or sensors ("physical AI"):
- **Maps, models and firmware are large.** A site map or a perception model is tens to hundreds of megabytes; a firmware image is several.
- **The publisher is often unreachable.** Headquarters may be offline, or behind a radio link that carries a few hundred bytes per second. Robots in the field should be able to get the map from the base station, or from each other, once one of them has it.
- **Links break mid-transfer.** A robot drives out of radio range; a drone lands and powers off. A download must resume, not start again.
- **Robots need stable names.** Software asks for "the current `maps/site-3` from hq", not for a hash that changes with every version.
- **Copies come from nodes you do not trust.** A mirror can be faulty or hostile. A fetched file must be exactly what the publisher published.

| Option | Why not (alone) |
|---|---|
| Raise the per-file limit and send whole files end to end | One lost packet resends the whole file. Nothing can resume, and only the publisher can serve it |
| BitTorrent or IPFS (Bitswap) wire formats | Their own identity, transport and discovery layers. Following them would tie QXP's security design to other projects' choices, and neither is built for links of a few hundred bytes per second |
| A flat list of chunk hashes (one hash per chunk, signed) | The list itself is large (32 bytes per 2 KiB block is 1.6 % of the file: 1.6 MB for a 100 MB model) and must be fetched before any block can be checked |
| Global names (DNS-like, or a blockchain) | Needs a root, a registry or consensus. Any of these contradicts "no central service" (ADR-0027) |
| Names as plain local petnames only | Already exist (`qxp contact`). They cannot be handed to a robot as "whatever hq currently calls `maps/site-3`" |

## Decision

### Blobs: content-addressed files in a hash tree

A file becomes a **blob**, identified by the hash of its contents:
- Data is split into 2 KiB blocks. Each block is hashed as a leaf (`SHA-256("qxp-leaf-v1" ‖ block)`).
- Groups of 64 hashes are hashed into the next level (`SHA-256("qxp-node-v1" ‖ children)`) until one top hash remains.
- The id is `SHA-256("qxp-blob-v1" ‖ size ‖ top)`. The size fixes the tree's shape, so each file has exactly one id.
- Blobs are limited to 64 GiB.

The domain-separation prefixes keep a leaf from being passed off as an inner node or as an id.

Fetching works top down. The fetcher asks for runs of nodes `(level, start, count)` with a byte budget. Each answer is checked against the level above, which is already verified, so every block is checked as soon as it arrives. Because the checks need only the id, **any node holding the blob can serve it**: the publisher, a base station, or another robot. A node serves a blob only once it holds all of it.

On disk a blob lives in `~/.qxp/blobs/<id>/`: the data, the tree, a bitmap of verified pieces and a small JSON file. A download that stops, through an outage, a crash or a restart, resumes from the bitmap. Downloads started in the background (`qxp blob get --no-wait`) are retried, with backoff from 10 s to 10 minutes, until they finish or are removed, including after a restart.

### Transfer: windows, budgets and radio-aware pacing

- Each fetch keeps up to 8 requests in flight, at most 4 per source (2 when the first hop is a radio).
- Every answer fits in one end-to-end packet: at most 256 KiB, and no more than the responder's first hop can carry ([ADR-0030](0030-serial-and-radio-links.md): `8 × rate` on a radio).
- The fetcher measures round-trip time and adapts the request size the way TCP adapts its window:
  - it halves the size after a timeout;
  - it doubles it while the size is below the last halving point;
  - above that point, it grows by a quarter after 4 full answers in a row.
- On a radio it starts small (two blocks), because a large request on a lossy channel is almost always damaged.
- Timeouts follow the measured round trip (three times the smoothed value, at least 1 s), plus the air time of everything in flight on a radio.
- A source that sends a block that fails its check is dropped for the rest of the fetch. A source that times out 3 times in a row is dropped too, unless it is the only one left. A source that says it does not have the blob is dropped. A source that is busy is retried after a second.

Serving is bounded: at most 16 answers are read from disk at a time; further requests get a "busy" answer. Only the node a request went to can answer it.

### Names: signed records under the owner's key

A **name record** says "label `L` under owner key `K` means target `T` until time `E`, version `S`":
- The target is either a blob (id and size) or a node address.
- The record may list up to 8 mirrors: nodes that hold the blob.
- The owner signs the record with Ed25519 under the context `qxp-name-v1`. The signature covers every field.
- Labels are 1 to 64 characters of `a-z 0-9 . _ - /` in non-empty parts. Upper case is not allowed, so labels that look the same are the same.
- Records live from 1 minute to 1 year (default 30 days). The owner signs again to renew or change one.

A name is written `OWNER/LABEL`, where `OWNER` is one of your contacts' petnames, an address, or `me`. Names are therefore **relative to a key you already know**, as in SDSI and GNS: `hq/maps/site-3` means "the record for `maps/site-3` signed by the key I call `hq`". There is no global namespace and no registry.

Resolving asks the owner, any nodes named with `--from`, and nodes known to hold a copy of the record. The first answer from the owner ends the search. Every node that resolves a record keeps it (at most 10,000) and answers for it, so a record spreads with the people who use it. A resolver:
- checks the signature against the owner's key, which the owner's address commits to;
- refuses expired records;
- keeps the highest version it has seen, so an older record never replaces a newer one, even when served by the owner's own mirror;
- falls back to its cached copy when no one answers, which lets a robot that is offline still use the last map it was told about.

### Interfaces

- CLI: `qxp blob add FILE [--name LABEL] [--mirror NODE]...`, `qxp blob get ID|OWNER/LABEL [--from NODE]... [-o FILE] [--no-wait]`, `qxp blob ls`, `qxp blob rm ID`, `qxp name set LABEL TARGET`, `qxp name get OWNER/LABEL`, `qxp name ls`.
- Gateway API: `/api/blobs`, `/api/blobs/{add,get,export,rm}`, `/api/names`, `/api/names/{set,resolve}`, all behind the existing access token.
- Library: `Node::blob_add`, `blob_fetch`, `blob_fetch_background`, `blob_export`, `blob_remove`, `name_set`, `resolve`.

### Evidence

- `blob::tests`:
  - `shape_and_canonical_ids` (tree shape, one id per file);
  - `add_fetch_export_roundtrip_all_sizes` (sizes from 0 bytes to several tree levels);
  - `tampered_blocks_are_rejected_and_download_resumes`;
  - `serve_respects_budget`.
- `names::tests::sign_verify_roundtrip_and_tamper`: every field is covered by the signature, and another key cannot sign for an owner.
- `tests/blobs.rs`:
  - `large_file_crosses_a_relay_and_spreads_after_the_publisher_leaves`: a 3 MiB map goes publisher → relay → robot, and the relay stores nothing. The publisher then stops, and the relay gets the map from the robot.
  - `a_lying_mirror_is_dropped_and_the_file_arrives_intact`.
  - `names_resolve_through_mirrors_and_never_roll_back`: resolves while the owner is offline, refuses an older version, and fails cleanly for unknown labels.
  - `background_download_resumes_after_restart`: a 24 MiB firmware image, with the fetching node restarted mid-download.
- `tests/radio.rs::robot_fetches_a_map_over_the_radio_across_an_outage`: a 40 KB map over a simulated 4000 B/s radio that drops and corrupts bytes, with an 8 s outage in the middle. Before the pacing above this took 212 s; with it, the map completes about 23 s after the outage ends, and the test takes about 42 s.
- Manual check, recorded here: two `qxp` processes on loopback. `hq` ran `blob add` on a 5 MB file with `--name maps/site-3`; the robot made `hq` a contact, ran `blob get hq/maps/site-3`, and the SHA-256 of the saved file matched. The robot then listed the blob as mirrored.

## Consequences

- **Robots can share maps, models and firmware without the publisher.** Once one node in a group has a file, every other node can get it from that node, and every block is checked against the id.
- **Downloads survive outages and restarts.** Work done is kept; only missing pieces are fetched again.
- **Names are readable and signed, but only relative to a key you know.** Two owners can both have `maps/site-3`. Getting the owner's address right is still the user's job (out of band, then `qxp contact`).
- **A blob id is not a secret.** Anyone who has the id can fetch the blob from any node that holds it. Encrypt a file before adding it if it must stay private; do not rely on the id being unknown.
- **Mirrors and resolvers learn who asks for what.** A node serving a blob or a name record sees which address asked and when. Relays see the traffic volume.
- **Freezing.** A mirror can withhold a newer record and serve an older one that has not expired. Expiry bounds this; owners who change targets often should use short lifetimes.
- **No automatic renewal.** An owner's records expire unless the owner signs them again.
- **No storage quota or eviction.** Fetched blobs stay until removed with `qxp blob rm`. A node that fetches much fills its disk.
- **Radio needs at least about 320 B/s.** One request must fit in `8 × rate` bytes, and the smallest is one 2 KiB block plus overhead. A slower radio cannot carry blobs; names and messages still cross.
- **Not tested on real radios or large fleets.** Simulated radios and loopback only, and at most four nodes per test.

## Evidence needed / review trigger

- Fetch a model or map over a real telemetry radio and over a LoRa pair, and record times under `research/experiments/`.
- Measure many robots fetching the same file at once from each other (swarm behaviour), and what fraction of traffic the publisher still carries.
- Reopen if:
  - a fetched blob differs from what was published under its id;
  - a resolver accepts a record not signed by the owner, or replaces a record with an older version;
  - one requester can stop a node from serving others for longer than an attack lasts.
- A storage quota and eviction policy, encrypted blobs, or global names each need a new decision.

## Changelog

- 2026-12-04: Accepted with the implementation.
