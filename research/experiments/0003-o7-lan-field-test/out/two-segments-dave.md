# QXP field test: PASS

| Fact | Value |
|---|---|
| Machine | dave |
| System | linux aarch64 |
| qxp version | 0.1.0 |
| Started (unix ms) | 1796302251487 |
| Name | dave |
| Discovery | UDP 4243 |
| Explicit peers | none |
| Internet reachable | no (1.1.1.1:443 no, 9.9.9.9:443 no, 8.8.8.8:53 no, DNS no) |
| Address | j2bycoxneobzqtddwvjziifq2i |
| Link port | 4242 |
| Route to i434zn2pnbvg2qzx7tu7uosbci | "carol", 0 hop(s), 1 path(s), via i434zn2pnbvg2qzx7tu7uosbci |
| Route to pvspk5kxhg6lrblgtmqfpx2n6e | "erin", 0 hop(s), 1 path(s), via pvspk5kxhg6lrblgtmqfpx2n6e |
| Discovery interfaces | eth0 172.21.0.2 -> 172.21.255.255: ok; eth1 172.20.0.3 -> 172.20.255.255: ok |
| Queued packets at end | 0 |
| Finished (unix ms) | 1796302291813 |

| Check | Result | Detail |
|---|---|---|
| reach 2 other node(s) | pass | 2 reachable after 156 ms |
| message to carol (i434zn2pnbvg2qzx7tu7uosbci), receipt back | pass | round trip 55 ms |
| page from carol (i434zn2pnbvg2qzx7tu7uosbci) | pass | status 200, 187 bytes, 1 ms |
| 700 KB file from carol (i434zn2pnbvg2qzx7tu7uosbci), hash checked | pass | 700000 bytes in 15 ms (42920 KiB/s), sha256 matches |
| page from carol (i434zn2pnbvg2qzx7tu7uosbci) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message to erin (pvspk5kxhg6lrblgtmqfpx2n6e), receipt back | pass | round trip 52 ms |
| page from erin (pvspk5kxhg6lrblgtmqfpx2n6e) | pass | status 200, 186 bytes, 1 ms |
| 700 KB file from erin (pvspk5kxhg6lrblgtmqfpx2n6e), hash checked | pass | 700000 bytes in 15 ms (43923 KiB/s), sha256 matches |
| page from erin (pvspk5kxhg6lrblgtmqfpx2n6e) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message from every node reached | pass | from 2/2: carol, erin |
