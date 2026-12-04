#!/usr/bin/env bash
# Fetch the pinned third-party sources used by experiment X8 into a directory of your choice,
# verify them against SOURCES.sha256 and compile the in-toto protos into a descriptor set.
# Nothing downloaded is executed: the .proto files are compiled by protoc, the specs are read.
# Usage: research/experiments/0002-x8-composition/fetch.sh <vendor-dir>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dest="${1:?usage: fetch.sh <vendor-dir>}"
mkdir -p "$dest"
cd "$dest"

INTOTO=50bf01716982189898823e90586075f37cd9bb7d   # in-toto/attestation main, 2026-10-21
SLSA=b2d82a4ee232f7a85d7311bcfe54cfa3ccdd500c     # slsa-framework/slsa main, fetched 2026-11-30

get() {
  mkdir -p "$(dirname "$2")"
  curl -fsSL "$1" -o "$2" || { echo "error: could not download $1" >&2
    echo "       If your network blocks it, run fetch.sh on another machine and pass that folder to run.sh." >&2; exit 1; }
}

for p in v1/statement.proto v1/resource_descriptor.proto \
         predicates/provenance/v1/provenance.proto predicates/vsa/v1/vsa.proto \
         predicates/scai/v0/scai.proto predicates/svr/v0.1/svr.proto \
         predicates/test_result/v0/test_result.proto; do
  get "https://raw.githubusercontent.com/in-toto/attestation/$INTOTO/protos/in_toto_attestation/$p" \
      "protos/in_toto_attestation/$p"
done
for f in spec/predicates/scai.md spec/predicates/svr.md spec/predicates/test-result.md spec/v1/statement.md; do
  get "https://raw.githubusercontent.com/in-toto/attestation/$INTOTO/$f" "intoto/$f"
done
for f in build-provenance.md verification_summary.md; do
  get "https://raw.githubusercontent.com/slsa-framework/slsa/$SLSA/spec/$f" "slsa/$f"
done
get https://www.ietf.org/archive/id/draft-ietf-rats-ear-04.txt ear-04.txt
get https://www.ietf.org/archive/id/draft-ietf-rats-ar4si-10.txt ar4si-10.txt
get https://www.rfc-editor.org/rfc/rfc9943.txt rfc9943.txt

shasum -a 256 -c "$here/SOURCES.sha256"
(cd protos && find in_toto_attestation -name '*.proto' -print0 | sort -z |
  xargs -0 protoc --include_imports --descriptor_set_out="$dest/intoto.desc" -I.)
echo "fetched and verified into $dest"
