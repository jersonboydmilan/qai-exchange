# QXP field test: PASS

| Fact | Value |
|---|---|
| Machine | erin |
| System | linux aarch64 |
| qxp version | 0.1.0 |
| Started (unix ms) | 1796302251620 |
| Name | erin |
| Discovery | UDP 4243 |
| Explicit peers | none |
| Internet reachable | no (1.1.1.1:443 no, 9.9.9.9:443 no, 8.8.8.8:53 no, DNS no) |
| Address | pvspk5kxhg6lrblgtmqfpx2n6e |
| Link port | 4242 |
| Route to j2bycoxneobzqtddwvjziifq2i | "dave", 0 hop(s), 1 path(s), via j2bycoxneobzqtddwvjziifq2i |
| Route to i434zn2pnbvg2qzx7tu7uosbci | "carol", 1 hop(s), 1 path(s), via j2bycoxneobzqtddwvjziifq2i |
| Discovery interfaces | eth0 172.21.0.3 -> 172.21.255.255: ok |
| Queued packets at end | 0 |
| Finished (unix ms) | 1796302291843 |

| Check | Result | Detail |
|---|---|---|
| reach 2 other node(s) | pass | 2 reachable after 51 ms |
| message to dave (j2bycoxneobzqtddwvjziifq2i), receipt back | pass | round trip 53 ms |
| page from dave (j2bycoxneobzqtddwvjziifq2i) | pass | status 200, 186 bytes, 1 ms |
| 700 KB file from dave (j2bycoxneobzqtddwvjziifq2i), hash checked | pass | 700000 bytes in 17 ms (39529 KiB/s), sha256 matches |
| page from dave (j2bycoxneobzqtddwvjziifq2i) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message to carol (i434zn2pnbvg2qzx7tu7uosbci), receipt back | pass | round trip 52 ms |
| page from carol (i434zn2pnbvg2qzx7tu7uosbci) | pass | status 200, 187 bytes, 1 ms |
| 700 KB file from carol (i434zn2pnbvg2qzx7tu7uosbci), hash checked | pass | 700000 bytes in 27 ms (24927 KiB/s), sha256 matches |
| page from carol (i434zn2pnbvg2qzx7tu7uosbci) in a browser via the gateway | pass | HTTP 200, sandbox CSP present |
| message from every node reached | pass | from 2/2: dave, carol |
