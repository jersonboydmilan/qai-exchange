#!/usr/bin/env bash
# Run experiment X8 end to end.
# Usage: research/experiments/0002-x8-composition/run.sh [vendor-dir]
#   vendor-dir: output of fetch.sh. If omitted, sources are fetched into a temporary directory.
# Needs: python3 with `cryptography` and `protobuf`; protoc; the `cddl` gem (0.12.x) on PATH.
# Regenerates out/ and reports whether it differs from the committed copy (outputs are deterministic).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
vendor="${1:-}"
if [[ -z "$vendor" ]]; then
  vendor="$(mktemp -d)"
  "$here/fetch.sh" "$vendor"
fi
[[ -f "$vendor/intoto.desc" ]] || { echo "missing $vendor/intoto.desc: run fetch.sh first" >&2; exit 2; }

new="$(mktemp -d)"
trap 'rm -rf "$new"' EXIT
python3 -I "$here/x8.py" "$vendor" "$new/out"

cat "$here/cddl/ear-json.cddl" "$here/cddl/qai-ear-extension.cddl" > "$new/ear-ext.cddl"
pass=0; fail=0
expect() {  # expect <ok|reject> <label> <schema> <instance>
  if cddl "$3" validate "$4" > "$new/cddl.out" 2>&1; then got=ok; else got=reject; fi
  if [[ "$got" == "$1" ]]; then pass=$((pass+1)); else fail=$((fail+1)); echo "  UNEXPECTED: $2 -> $got"; sed 's/^/    /' "$new/cddl.out"; fi
}
expect ok "EAR attestation result" "$here/cddl/ear-json.cddl" "$new/out/ear-attestation.json"
for f in "$new"/out/report-*.ear.json; do
  expect ok "$(basename "$f") with the QAI extension" "$new/ear-ext.cddl" "$f"
  expect reject "$(basename "$f") without the QAI extension" "$here/cddl/ear-json.cddl" "$f"
done
expect ok "SCITT Signed Statement" "$here/cddl/scitt-signed-statement.cddl" "$new/out/scitt-provenance.cbor"

# Negative controls: each must be rejected, or the CDDL checks above prove nothing.
python3 -I - "$new" <<'EOF'
import json, sys
d = sys.argv[1]
ext = "https://qai.example/ear/vcx-claims/v0"
r = json.load(open(f"{d}/out/report-base-W.ear.json")); r["submods"]["execution"]["ear_status"] = "great"
json.dump(r, open(f"{d}/neg-tier.json", "w"))
r = json.load(open(f"{d}/out/report-base-W.ear.json")); del r["submods"]["execution"][ext][0]["assumptions"]
json.dump(r, open(f"{d}/neg-assumptions.json", "w"))
r = json.load(open(f"{d}/out/report-base-W.ear.json")); r["submods"]["execution"][ext][0]["status"] = "probably"
json.dump(r, open(f"{d}/neg-status.json", "w"))
a = json.load(open(f"{d}/out/ear-attestation.json")); del a["ear_verifier_id"]
json.dump(a, open(f"{d}/neg-verifier.json", "w"))
a = json.load(open(f"{d}/out/ear-attestation.json")); a["eat_nonce"] = "short"
json.dump(a, open(f"{d}/neg-nonce.json", "w"))
b = open(f"{d}/out/scitt-provenance.cbor", "rb").read()
open(f"{d}/neg-truncated.cbor", "wb").write(b[:-70])
EOF
expect reject "negative: unknown trustworthiness tier" "$new/ear-ext.cddl" "$new/neg-tier.json"
expect reject "negative: claim without assumptions" "$new/ear-ext.cddl" "$new/neg-assumptions.json"
expect reject "negative: unknown claim status" "$new/ear-ext.cddl" "$new/neg-status.json"
expect reject "negative: EAR without verifier id" "$here/cddl/ear-json.cddl" "$new/neg-verifier.json"
expect reject "negative: nonce shorter than 8" "$here/cddl/ear-json.cddl" "$new/neg-nonce.json"
expect reject "negative: truncated COSE_Sign1" "$here/cddl/scitt-signed-statement.cddl" "$new/neg-truncated.cbor"
echo "cddl checks: $pass as expected, $fail unexpected"

if [[ -d "$here/out" ]]; then
  if diff -r "$here/out" "$new/out" > /dev/null; then echo "out/: identical to the committed copy"
  else echo "out/: DIFFERS from the committed copy (replacing it)"; fi
fi
rm -rf "$here/out"
cp -R "$new/out" "$here/out"
[[ "$fail" -eq 0 ]]
