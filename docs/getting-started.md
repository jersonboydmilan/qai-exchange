# Getting started with the QXP overlay

QXP is a network that does not need an ISP, DNS, certificate authorities or any central server. Each computer running `qxp` gets an address derived from its own keys. Messages and web pages travel end-to-end encrypted, hop by hop, between nodes. Two laptops on a Wi-Fi router with no internet connection can use it, and so can nodes anywhere on the internet.

> **Status: prototype (0.1.0).** It works and is tested, but it has not been security-reviewed. Read the [limitations](limitations.md#8-qxp-overlay-prototype) before relying on it.

## 1. Install

### Download a release

Releases are on the [releases page](https://github.com/jersonboydmilan/qai-exchange/releases), as single binaries. No release has been published yet; until one is, build from source (below).

| System | File |
|---|---|
| Linux, x86-64 (any distribution; static) | `qxp-VERSION-x86_64-unknown-linux-musl` |
| Linux, ARM64 (Raspberry Pi 4/5 with a 64-bit OS, ARM servers) | `qxp-VERSION-aarch64-unknown-linux-musl` |
| macOS, Apple silicon | `qxp-VERSION-aarch64-apple-darwin` |
| macOS, Intel | `qxp-VERSION-x86_64-apple-darwin` |
| Windows, x86-64 | `qxp-VERSION-x86_64-pc-windows-msvc.exe` |

**Check the download before you run it.** Use one of these three checks. Each one is stronger than the one before.
1. **Checksum.** Download `SHA256SUMS` from the same release. Then compare it with the hash of your file: run `sha256sum FILE` on Linux, `shasum -a 256 FILE` on macOS, or `certutil -hashfile FILE SHA256` on Windows.
2. **Provenance.** With the [GitHub CLI](https://cli.github.com/), run `gh attestation verify FILE --repo jersonboydmilan/qai-exchange`. This checks a signed statement saying the file was built by this repository's release workflow, and from which commit. It does not say the code is safe.
3. **Rebuild it yourself.** Release builds are designed to be reproducible: the same commit, tools and target should give the same bytes. "Tools" means the Rust toolchain, and on macOS also the Xcode SDK and linker, which are written into the binary. Each release lists the tools it was built with in `buildinfo-qxp-VERSION-TARGET.txt`. The first draft, 0.1.0, was made before these files existed; its macOS binaries name SDK 15.5 in their headers. Check out the release tag, install the same tools, and run:

   ```bash
   RUSTUP_TOOLCHAIN=1.96.1 scripts/release-build.sh x86_64-unknown-linux-musl
   ```

   The script prints the SHA-256 of `dist/qxp-…`. It must equal the published one. Build on the same kind of system as the target: Linux for Linux, macOS for macOS, Windows for Windows.

   What has been checked so far:
   - Two builds on the same machine at different paths always matched, on all five targets.
   - A rebuild of the 0.1.0 macOS binaries on a Mac with a newer Xcode (SDK 26.1, ld-1230) did **not** match the release, which was built with SDK 15.5. A rebuild with matching tools has not been tried yet.

Then make the file executable and put it on your `PATH`, for example `chmod +x qxp-* && sudo mv qxp-* /usr/local/bin/qxp`. The binaries are not signed with an Apple or Microsoft certificate:
- On macOS, a downloaded binary is blocked until you run `xattr -d com.apple.quarantine /usr/local/bin/qxp`.
- On Windows, SmartScreen may warn before the first run.

### Build from source

You need Rust (stable, 1.75 or later).

```bash
cargo build --release
```

The binary is `target/release/qxp`. Copy it anywhere on your `PATH`.

## 2. Start a node

```bash
qxp run --name alice
```

Output:

```
QXP node running
  address : pmvxyspuliqytghzfqwk6x3eym
  links on: tcp port 4242 (LAN peers find each other automatically)
  site dir: /Users/alice/.qxp/site
  open    : http://127.0.0.1:4280/
```

- **address**: your node's permanent address. It is derived from keys stored in `~/.qxp/identity.key`. Give it to people who want to reach you. Keep the key file private: whoever holds it *is* this address.
- **open**: a web app in your browser that shows your inbox, a send box, the nodes you can reach, and a site browser.

## 3. Connect nodes

**On the same LAN (no internet needed):** start `qxp run` on each machine. The nodes find each other with UDP broadcast and multicast on port 4243, then link over TCP port 4242. Allow both ports in your firewall. This works with no router or internet at all, for example over a cable or a switch. `qxp status` shows a `discovery:` line per network interface; an error there means beacons are not getting out.

**Anywhere else, or if discovery is blocked:** point one node at another:

```bash
qxp run --name bob --peer 192.168.1.20:4242
```

You can also add a peer while a node is running:

```bash
qxp connect 192.168.1.20:4242
```

You do not need a link to every node. If A links to B and B links to C, then A can reach C through B. Routes are learned automatically and repair themselves when a relay disappears.

## 4. Send messages

```bash
qxp send m7zv7hvu3g6l3qlgvyasmvkzeq "hello from alice"
```

```bash
qxp inbox
```

The message is encrypted for the recipient's key. Relays cannot read it.

If there is no path to the recipient yet, the message waits at the last node that has a path toward them, and goes out when a path appears. Your node also keeps trying on its own until the recipient's receipt comes back. It retries straight away when a route appears, and otherwise at growing intervals, at most 30 minutes apart. Waiting messages survive restarts of your node and of relays.

```bash
qxp outbox
```

This shows each sent message as **delivered**, **pending** (with how many times it was sent), or **expired**. A message expires when no receipt arrives within 7 days. The web app shows the same states.

## 5. Publish a website

Put files in `~/.qxp/site/`, for example `index.html`. Other nodes can then open it in an ordinary browser through their own gateway:

```
http://127.0.0.1:4280/qxp/<your-address>/
```

Or from the command line:

```bash
qxp get pmvxyspuliqytghzfqwk6x3eym/index.html
```

Sites are static: HTML, CSS, images, text and PDF, up to 768 KiB per file. Scripts on overlay pages are disabled by the gateway, and pages cannot load anything from the regular internet.

## 6. Commands

| Command | What it does |
|---|---|
| `qxp run [--name N] [--peer HOST:PORT]... [--listen ADDR] [--gateway ADDR] [--site DIR] [--no-discovery] [--contacts-only] [-v]` | Run a node in the foreground |
| `qxp id` | Print your address |
| `qxp status` | Show links, reachable nodes and queued packets |
| `qxp send ADDRESS TEXT...` | Send an encrypted message |
| `qxp inbox` | List received messages |
| `qxp outbox` | List sent messages: delivered, pending or expired |
| `qxp get ADDRESS[/path] [-o FILE]` | Fetch a file from a node's site |
| `qxp connect HOST:PORT` | Link to another node now |
| `qxp contacts` | List your contacts |
| `qxp contact ADDRESS NAME` | Save an address under a name only you see |
| `qxp contact ADDRESS --remove` | Remove a contact |
| `qxp fieldtest --name N [--expect K] [--peer HOST:PORT]... [--no-discovery] [--timeout S] [--linger S] [-o FILE]` | Test this machine against K others and write a report ([§10](#10-field-test-two-or-more-machines)) |

Use `--data DIR` (or set `QXP_HOME`) to run several nodes on one machine. Give each its own `--listen` and `--gateway` port.

## 7. Files

| File in `~/.qxp/` | Contents |
|---|---|
| `identity.key` | Your secret keys (mode 0600). Back it up; losing it means losing your address |
| `inbox.jsonl` | Received messages, one JSON object per line |
| `outbox.json` | Messages you sent, in plain text, with their delivery state (mode 0600) |
| `queue.bin` | Encrypted packets waiting for a route, yours and other nodes' (mode 0600) |
| `directory.json` | Public keys and names of nodes you have seen |
| `contacts.json` | Your contacts: addresses and the names you gave them |
| `gateway.json` | Port and access token of the running node's local gateway (mode 0600) |
| `site/` | Your published website |

## 8. Try it on one machine

Run each node in its own terminal.

Terminal 1:

```bash
qxp --data /tmp/qa run --name bob --listen 127.0.0.1:5001 --gateway 127.0.0.1:5101 --no-discovery
```

Terminal 2:

```bash
qxp --data /tmp/qb run --name alice --listen 127.0.0.1:5002 --gateway 127.0.0.1:5102 --no-discovery --peer 127.0.0.1:5001
```

Terminal 3:

```bash
qxp --data /tmp/qc run --name carol --listen 127.0.0.1:5003 --gateway 127.0.0.1:5103 --no-discovery --peer 127.0.0.1:5001
```

Then, in a fourth terminal, send a message from alice to carol. It travels through bob:

```bash
qxp --data /tmp/qb send $(qxp --data /tmp/qc id) "hi carol"
```

```bash
qxp --data /tmp/qc inbox
```

## 9. Security

- **Check addresses, not names.** Names after `--name` are chosen by each node and anyone can copy one. Get a friend's 26-character address from them in person or over a channel you trust, then run `qxp contact ADDRESS NAME`. The web app shows your names with ✓ and every other name as unverified.
- **Block strangers.** `qxp run --contacts-only` drops messages from addresses that are not your contacts.
- **Protect `identity.key`.** It is your address. The node refuses to start if other users can read it. It is not encrypted on disk, so use full-disk encryption and keep backups private.
- **Know what is hidden.** Links between nodes are encrypted, and messages are encrypted end to end. Relays still see which addresses talk to each other, and anyone watching your network sees which IP addresses you connect to. QXP does not make you anonymous.

What is defended and what is not: [overlay threat model](overlay-threat-model.md) and [limitations §8](limitations.md#8-qxp-overlay-prototype).

## 10. Field test: two or more machines

`qxp fieldtest` checks that QXP works between real machines and writes a report you can share. Run it on each machine at roughly the same time:

```bash
qxp fieldtest --name kitchen-laptop --expect 1 --out report.md
```

`--expect` is the number of *other* machines. Each machine then:
1. records whether it can reach the internet (so a report can show the test ran offline);
2. waits up to 120 s to find the others by LAN discovery;
3. for each one: sends a message and waits for the receipt, fetches a page and a 700 KB file (checking its SHA-256), and opens the page through the browser gateway;
4. waits for a message from each of the others, keeps running 60 s more so slower machines can finish, then prints `QXP field test: PASS` or `FAIL` and a table of checks.

The test uses its own identity in a `fieldtest/` folder under your data directory, so it does not touch your normal address or inbox. To test with no internet, unplug the router's uplink, or connect the machines with a switch, a cable, or a phone hotspot with mobile data off. If discovery is blocked on your network, add `--peer OTHER-IP:4242`.

Please send reports from real networks: the project has so far run this only on virtual machines ([O7 report](../research/experiments/0003-o7-lan-field-test/README.md)).
