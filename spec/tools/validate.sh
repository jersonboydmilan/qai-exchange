#!/usr/bin/env bash
# Validate every example in spec/examples against the schemas in spec/cddl.
#
# A file named <rule>.<name>.diag is checked against CDDL rule <rule>.
# Files in examples/valid must validate; files in examples/invalid must not.
#
# Requires the Ruby gems "cddl" and "cbor-diag" (for diag2cbor.rb).
# Last run: 2026-11-29, cddl 0.12.14, cbor-diag 0.11.8, Ruby 4.0.6: 30 of 30 as expected.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
# Find the gem tools. They are often installed but not on PATH (gem bin directory missing).
for tool in diag2cbor.rb cddl; do
  if ! command -v "$tool" > /dev/null; then
    gembin="$(ruby -e 'print Gem.bindir' 2> /dev/null || true)"
    if [[ -n "$gembin" && -x "$gembin/$tool" ]]; then PATH="$gembin:$PATH"; echo "note: using $tool from $gembin" >&2; fi
  fi
  if ! command -v "$tool" > /dev/null; then
    echo "error: $tool not found. Install with: gem install cddl cbor-diag, and put the gem bin directory on PATH." >&2
    exit 2
  fi
done
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
wrong=0
total=0

check() {
  local expect="$1" file="$2" base rule result
  base="$(basename "$file" .diag)"
  rule="${base%%.*}"
  total=$((total + 1))
  { echo "start = $rule"; cat "$here"/cddl/*.cddl; } > "$tmp/schema.cddl"
  if ! diag2cbor.rb "$file" > "$tmp/instance.cbor" 2> "$tmp/diag.err"; then
    echo "PARSE $expect/$base: diagnostic notation did not parse"
    sed 's/^/      /' "$tmp/diag.err"
    wrong=$((wrong + 1))
    return
  fi
  if cddl "$tmp/schema.cddl" validate "$tmp/instance.cbor" > "$tmp/cddl.out" 2>&1; then
    result=pass
  else
    result=fail
  fi
  if [[ "$expect" == valid && "$result" == pass ]] || [[ "$expect" == invalid && "$result" == fail ]]; then
    echo "ok    $expect/$base"
  else
    echo "WRONG $expect/$base: validator said $result"
    sed 's/^/      /' "$tmp/cddl.out"
    wrong=$((wrong + 1))
  fi
}

for f in "$here"/examples/valid/*.diag; do check valid "$f"; done
for f in "$here"/examples/invalid/*.diag; do check invalid "$f"; done

echo "$((total - wrong)) of $total examples behaved as expected"
[[ "$wrong" -eq 0 ]]
