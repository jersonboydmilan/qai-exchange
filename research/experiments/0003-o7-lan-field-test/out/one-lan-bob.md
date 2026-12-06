# QXP field test: PASS

| Fact | Value |
|---|---|
| Machine | bob |
| System | linux aarch64 |
| qxp version | 0.1.0 |
| Started (unix ms) | 1796302210547 |
| Name | bob |
| Discovery | UDP 4243 |
| Explicit peers | none |
| Internet reachable | no (1.1.1.1:443 no, 9.9.9.9:443 no, 8.8.8.8:53 no, DNS no) |
| Address | kkff5avkxrxi2t4s4phmgs7qny |
| Link port | 4242 |
| Route to qyq2aup36hrup7b6j3f67ohpnq | "alice", 0 hop(s), 1 path(s), via qyq2aup36hrup7b6j3f67ohpnq |
| Discovery interfaces | eth0 172.20.0.3 -> 172.20.255.255: ok |
| Queued packets at end | 0 |
| Finished (unix ms) | 1796302250683 |

| Check | Result | Detail |
|---|---|---|
| reach 1 other node(s) | pass | 1 reachable after 50 ms |
| message to alice (qyq2aup36hrup7b6j3f67ohpnq), receipt back | pass | round trip 52 ms |
| page from alice (qyq2aup36hrup7b6j3f67ohpnq) | pass | status 200, 187 bytes, 1 ms |
| 700 KB file from alice (qyq2aup36hrup7b6j3f67ohpnq), hash checked | pass | 700000 bytes in 16 ms (41488 KiB/s), sha256 matches |
| page from alice (qyq2aup36hrup7b6j3f67ohpnq) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message from every node reached | pass | from 1/1: alice |
