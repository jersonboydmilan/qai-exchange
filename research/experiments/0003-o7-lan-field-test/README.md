# Experiment O7: QXP between machines on a LAN with no upstream

| Field | Value |
|---|---|
| Date | 2026-12-03 |
| Run by | QAI maintainers (author-run; **not independent**) |
| Question | Do QXP nodes on separate hosts, joined by a LAN with no route to the internet, find each other without configuration and exchange messages, pages and files? Does that still hold across two LAN segments joined only by a QXP node? ([ROADMAP O7](../../../ROADMAP.md#track-o-qxp-overlay-network--prototype-running)) |
| Decision rule (fixed before the run) | **Pass** only if every host's `qxp fieldtest` report passes all its checks *and* records `Internet reachable: no` *and* its routing table has no default route. Checks per reached node: message delivered with receipt; page fetched; 700 KB file fetched with matching SHA-256; page loaded through the browser gateway with the sandbox CSP; message received from it. Discovery must be the only way nodes learn of each other (no `--peer`). |
| Result | **Virtual hosts: pass, after one fix.** The first run failed on every host: LAN discovery did not work on a network with no default route. After the fix (§2), all 5 hosts in both scenarios passed every check. **Physical machines: not yet run.** O7 stays open until they are. |
| Reproduce | `research/experiments/0003-o7-lan-field-test/virtual-lan.sh` (virtual hosts), or `qxp fieldtest` on real machines ([§5](#5-run-it-on-real-machines)) |

## 1. Setup

- **Hosts:** Linux containers (Debian bookworm, aarch64) under Docker Desktop on one Mac. Each has its own network stack, addresses and routing table. They share the Mac's kernel and CPU.
- **Networks:** Docker bridge networks created with `--internal`: no gateway, no NAT, no route off the LAN. Each host's routing table (`/proc/net/route`, kept in `out/*.log`) has only connected routes and **no default route**.
- **Binary:** `qxp` built from this commit inside `rust:1-bookworm`, mounted read-only into each host.
- **Command on every host:** `qxp fieldtest --name N --expect K --timeout 90 --linger 40`. No `--peer` is given, so peers can only be found by LAN discovery.

| Scenario | Hosts and networks | Each host must reach |
|---|---|---|
| one-lan | alice, bob on lan1 | 1 |
| two-segments | carol on lan1; dave on lan1 **and** lan2; erin on lan2 | 2 (carol and erin only through dave) |

## 2. Run 1: failed (discovery)

Every host reported `reach 1 other node(s): FAIL, only 0 after 90000 ms` (or `reach 2`).

**Cause.** Discovery sent its beacon only to the limited broadcast address `255.255.255.255` and joined the multicast group on the default interface. On a host with no default route both fail ("network unreachable"). The errors were ignored, so discovery failed silently.

**Why it matters beyond the test.** A home LAN whose router has lost its internet link still has a default route, which is why this went unnoticed. A LAN with no router at all looks exactly like these hosts: ad-hoc Wi-Fi, a plain switch, or a cable between two laptops. That is a central case for "works without the internet".

**Fix** (`crates/qxp/src/node.rs`, `discovery_loop`):
- List the host's IPv4 LAN interfaces (`if-addrs`). On each one, send the beacon to that subnet's broadcast address, and join and send multicast with that interface selected. Neither needs a default route.
- Keep the limited broadcast as a fallback.
- Report per-interface results in `qxp status` (`discovery: eth0 172.20.0.2 -> 172.20.255.255: ok`) and in the field-test report. Log errors instead of dropping them.
- Cap discovery-triggered dials at 8 at a time, since beacons are unauthenticated (threat model T25).

## 3. Run 2 (final code): passed

Reports: [`out/`](out/) (`<scenario>-<host>.md`, plus `.log` with the routing table). Summary:

| Host | Internet | Default route | Reached | Found after | Message round trip | 700 KB file | Result |
|---|---|---|---|---|---|---|---|
| alice | no | none | bob | 157 ms | 53 ms | 16 ms, hash ok | pass |
| bob | no | none | alice | 50 ms | 52 ms | 16 ms, hash ok | pass |
| carol | no | none | dave (direct), erin (1 hop, via dave) | 312 ms | 52 / 53 ms | 16 / 21 ms, hash ok | pass |
| dave | no | none | carol, erin (direct, on two interfaces) | 156 ms | 55 / 52 ms | 15 / 15 ms, hash ok | pass |
| erin | no | none | dave (direct), carol (1 hop, via dave) | 51 ms | 53 / 52 ms | 17 / 27 ms, hash ok | pass |

Every host also passed the page fetch, the gateway check (HTTP 200 with the sandbox CSP) and receiving a message from every node it reached. No packets were left queued.

Message round trips sit near 50 ms because the sender polls for receipts every 50 ms; real transit is shorter.

## 4. What this does and does not show

Shown:
- Discovery with no configuration and no default route.
- Messages with receipts, page and file transfer with integrity checks, and browsing through the gateway, between separate network stacks with no internet.
- Relaying between two segments by a node on both.

Not shown:
- **Physical radio and cables.** A virtual bridge does not lose, reorder or delay packets, and does not isolate clients the way some Wi-Fi access points do.
- **Other operating systems.** All hosts ran Linux. On one Mac, per-interface beacons were sent without error (`en0 192.168.0.111 -> 192.168.0.255: ok`), but nothing received them. Windows is untested.
- **Throughput.** The file timings are memory copies on one machine, not network measurements.
- **Independence.** The authors ran this test.

## 5. Run it on real machines

This is the remaining part of O7. It needs two or more computers joined by Wi-Fi or a cable, **with the internet off**: unplug the router's uplink, or use a plain switch, a phone hotspot with mobile data off, or a direct cable.

On each machine, at roughly the same time:

```bash
qxp fieldtest --name <this-machine> --expect <number of other machines> --out o7-<this-machine>.md
```

Then:
1. Allow incoming connections if a firewall asks (TCP 4242, UDP 4243).
2. Leave the machines running until each prints its report (up to about 3 minutes with the defaults).
3. Check each report: `Internet reachable` must say `no`; `Discovery interfaces` shows where beacons went.
4. Put the reports in `out/physical/` and add a line here naming the machines, operating systems and network (Wi-Fi model or cable).

If discovery fails (for example on guest Wi-Fi with client isolation), run again with `--peer <other-ip>:4242` and record that discovery did not work on that network. That is still a useful result.

## Changelog

- 2026-12-03: Virtual run 1 failed (discovery with no default route); fixed; run 2 passed on 5 hosts. Physical run pending.
