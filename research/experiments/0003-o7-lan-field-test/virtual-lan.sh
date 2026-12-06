#!/usr/bin/env bash
# O7 field test on virtual machines: Linux containers joined only by Docker
# networks created with --internal (no gateway, no route to the internet).
# Nodes find each other by LAN discovery alone; no --peer is given.
#
# Scenario one-lan:      alice, bob                  on lan1
# Scenario two-segments: carol on lan1; dave on lan1 and lan2; erin on lan2
#                        (carol and erin can only meet through dave)
#
# Usage: research/experiments/0003-o7-lan-field-test/virtual-lan.sh
# Needs: Docker. Pulls rust:1-bookworm (to build) and debian:bookworm-slim.
# Writes reports and logs to out/ next to this script. Exit status 0 = all pass.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
out="$here/out"
cache="${QXP_O7_CACHE:-$HOME/.cache/qxp-o7}"
mkdir -p "$out" "$cache/target" "$cache/registry"

echo "== building qxp for Linux"
docker run --rm \
  -v "$repo":/src:ro -v "$cache/target":/target -v "$cache/registry":/usr/local/cargo/registry \
  -w /src rust:1-bookworm \
  cargo build --release --locked --bin qxp --target-dir /target
bin="$cache/target/release/qxp"
[[ -x "$bin" ]] || { echo "build produced no binary" >&2; exit 2; }

nets=(o7-lan1 o7-lan2)
boxes=(o7-alice o7-bob o7-carol o7-dave o7-erin)
cleanup() {
  for b in "${boxes[@]}"; do docker rm -f "$b" >/dev/null 2>&1 || true; done
  for n in "${nets[@]}"; do docker network rm "$n" >/dev/null 2>&1 || true; done
}
trap cleanup EXIT
cleanup
for n in "${nets[@]}"; do docker network create --internal "$n" >/dev/null; done

# node <scenario> <name> <expect> <net> [second net]
node() {
  local sc=$1 name=$2 expect=$3 net=$4 net2=${5:-}
  docker create --name "o7-$name" --hostname "$name" --network "$net" \
    -v "$bin":/usr/local/bin/qxp:ro -v "$out":/out \
    debian:bookworm-slim sh -c "
      echo '## routing table (/proc/net/route; a default route has Destination 00000000)'
      cat /proc/net/route
      exec qxp --data /tmp/q fieldtest --name $name --expect $expect --timeout 90 --linger 40 --out /out/$sc-$name.md
    " >/dev/null
  if [[ -n "$net2" ]]; then docker network connect "$net2" "o7-$name"; fi
}

# run <scenario> <names...>: start together, wait, keep logs.
run() {
  local sc=$1; shift
  local fail=0
  for n in "$@"; do docker start "o7-$n" >/dev/null; done
  for n in "$@"; do
    code=$(docker wait "o7-$n")
    docker logs "o7-$n" > "$out/$sc-$n.log" 2>&1
    echo "   $sc/$n: exit $code"
    [[ "$code" == 0 ]] || fail=1
  done
  return $fail
}

status=0
echo "== scenario one-lan"
node one-lan alice 1 o7-lan1
node one-lan bob 1 o7-lan1
run one-lan alice bob || status=1

echo "== scenario two-segments"
node two-segments carol 2 o7-lan1
node two-segments dave 2 o7-lan1 o7-lan2
node two-segments erin 2 o7-lan2
run two-segments carol dave erin || status=1

echo "== reports in $out"
grep -h "^# QXP field test" "$out"/*.md || true
exit $status
