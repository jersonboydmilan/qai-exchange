# QXP field test: PASS

| Fact | Value |
|---|---|
| Machine | alice |
| System | linux aarch64 |
| qxp version | 0.1.0 |
| Started (unix ms) | 1796302210438 |
| Name | alice |
| Discovery | UDP 4243 |
| Explicit peers | none |
| Internet reachable | no (1.1.1.1:443 no, 9.9.9.9:443 no, 8.8.8.8:53 no, DNS no) |
| Address | qyq2aup36hrup7b6j3f67ohpnq |
| Link port | 4242 |
| Route to kkff5avkxrxi2t4s4phmgs7qny | "bob", 0 hop(s), 1 path(s), via kkff5avkxrxi2t4s4phmgs7qny |
| Discovery interfaces | eth0 172.20.0.2 -> 172.20.255.255: ok |
| Queued packets at end | 0 |
| Finished (unix ms) | 1796302250689 |

| Check | Result | Detail |
|---|---|---|
| reach 1 other node(s) | pass | 1 reachable after 157 ms |
| message to bob (kkff5avkxrxi2t4s4phmgs7qny), receipt back | pass | round trip 53 ms |
| page from bob (kkff5avkxrxi2t4s4phmgs7qny) | pass | status 200, 185 bytes, 1 ms |
| 700 KB file from bob (kkff5avkxrxi2t4s4phmgs7qny), hash checked | pass | 700000 bytes in 16 ms (41932 KiB/s), sha256 matches |
| page from bob (kkff5avkxrxi2t4s4phmgs7qny) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message from every node reached | pass | from 1/1: bob |
