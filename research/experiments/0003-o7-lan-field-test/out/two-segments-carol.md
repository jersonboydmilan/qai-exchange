# QXP field test: PASS

| Fact | Value |
|---|---|
| Machine | carol |
| System | linux aarch64 |
| qxp version | 0.1.0 |
| Started (unix ms) | 1796302251354 |
| Name | carol |
| Discovery | UDP 4243 |
| Explicit peers | none |
| Internet reachable | no (1.1.1.1:443 no, 9.9.9.9:443 no, 8.8.8.8:53 no, DNS no) |
| Address | i434zn2pnbvg2qzx7tu7uosbci |
| Link port | 4242 |
| Route to j2bycoxneobzqtddwvjziifq2i | "dave", 0 hop(s), 1 path(s), via j2bycoxneobzqtddwvjziifq2i |
| Route to pvspk5kxhg6lrblgtmqfpx2n6e | "erin", 1 hop(s), 1 path(s), via j2bycoxneobzqtddwvjziifq2i |
| Discovery interfaces | eth0 172.20.0.2 -> 172.20.255.255: ok |
| Queued packets at end | 0 |
| Finished (unix ms) | 1796302291841 |

| Check | Result | Detail |
|---|---|---|
| reach 2 other node(s) | pass | 2 reachable after 312 ms |
| message to dave (j2bycoxneobzqtddwvjziifq2i), receipt back | pass | round trip 52 ms |
| page from dave (j2bycoxneobzqtddwvjziifq2i) | pass | status 200, 186 bytes, 4 ms |
| 700 KB file from dave (j2bycoxneobzqtddwvjziifq2i), hash checked | pass | 700000 bytes in 16 ms (42571 KiB/s), sha256 matches |
| page from dave (j2bycoxneobzqtddwvjziifq2i) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message to erin (pvspk5kxhg6lrblgtmqfpx2n6e), receipt back | pass | round trip 53 ms |
| page from erin (pvspk5kxhg6lrblgtmqfpx2n6e) | pass | status 200, 186 bytes, 1 ms |
| 700 KB file from erin (pvspk5kxhg6lrblgtmqfpx2n6e), hash checked | pass | 700000 bytes in 21 ms (32521 KiB/s), sha256 matches |
| page from erin (pvspk5kxhg6lrblgtmqfpx2n6e) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message from every node reached | pass | from 2/2: dave, erin |
