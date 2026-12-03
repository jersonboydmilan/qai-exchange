#!/usr/bin/env bash
# Run every TLC check for lifecycle.tla: main properties, reachability
# checks (expected violations) and mutants (expected violations unless
# marked "not caught" in README.md).
#
# Usage: research/formal-models/check.sh
# Finds tla2tools.jar (TLA2TOOLS, else ~/.local/lib/tlaplus/tla2tools.jar) and a working Java
# (JAVA, else java on PATH, else Homebrew OpenJDK): see tlc-env.sh. Also needs python3.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
source "$here/tlc-env.sh"
work="$(mktemp -d)"
heap=(); [[ -n "${TLC_HEAP:-}" ]] && heap=("-Xmx$TLC_HEAP")
read -r -a opts <<< "${TLC_OPTS:-}"
if [[ -n "${KEEP_WORK:-}" ]]; then echo "work dir (kept): $work" >&2; else trap 'rm -rf "$work"' EXIT; fi

tlc() { "$java" ${heap[@]+"${heap[@]}"} -cp "$jar" tlc2.TLC ${opts[@]+"${opts[@]}"} -workers auto -metadir "$work/meta-$RANDOM" "$@"; }
verdict() {  # the TLC verdict, or the first error line when TLC gave none
  local v; v="$(grep -oE "Invariant [A-Za-z0-9]+ is violated|Temporal properties were violated|No error has been found" "$1" | head -1 || true)"
  if [[ -n "$v" ]]; then echo "$v"; else echo "NO VERDICT: $(grep -m1 -iE "error|exception" "$1" || tail -1 "$1")"; fi
}

cd "$here"
tlc -config lifecycle.cfg lifecycle.tla > "$work/main.log" 2>&1 || true
echo "main:              $(verdict "$work/main.log")  (expect: No error has been found)"
grep -E "distinct states found|depth of the complete" "$work/main.log" | sed 's/^/                   /' || true

for inv in NeverStarted NeverCompleted NeverInterrupted; do
  sed "s/^INVARIANT .*/INVARIANT $inv/" lifecycle_reach.cfg > "$work/reach.cfg"
  tlc -config "$work/reach.cfg" lifecycle.tla > "$work/r.log" 2>&1 || true
  printf "%-18s %s  (expect: violated)\n" "$inv:" "$(verdict "$work/r.log")"
done

python3 -I - "$work" <<'PY'
import sys, pathlib
work = pathlib.Path(sys.argv[1]); src = pathlib.Path("lifecycle.tla").read_text(); cfg = pathlib.Path("lifecycle.cfg").read_text()
muts = {
 "M1": ("    /\\ offer[a].nbf <= now /\\ now <= offer[a].exp\n    /\\ a \\notin consumed", "    /\\ a \\notin consumed"),
 "M2": ("    /\\ up /\\ state[a] = \"Running\" /\\ a \\notin running", "    /\\ up /\\ state[a] = \"Running\""),
 "M3": ("    /\\ offer[a].grant /\\ offer[a].policy\n    /\\ consumed'", "    /\\ offer[a].grant\n    /\\ consumed'"),
 "M4": ("    /\\ running' = {}\n    /\\ crashes' = crashes + 1\n    /\\ UNCHANGED <<offer, countersigned, state, consumed, now,\n                   startCount, startTime, stmtCount>>",
        "    /\\ running' = {}\n    /\\ crashes' = crashes + 1\n    /\\ state' = [a \\in Agreements |-> IF state[a] = \"Running\" THEN \"Reserved\" ELSE state[a]]\n    /\\ UNCHANGED <<offer, countersigned, consumed, now,\n                   startCount, startTime, stmtCount>>"),
 "M5": ("    /\\ a \\notin consumed\n", ""),
}
for name, (old, new) in muts.items():
    assert src.count(old) == 1, f"{name}: mutation anchor not found"
    d = work / name; d.mkdir()
    (d / "lifecycle.tla").write_text(src.replace(old, new)); (d / "lifecycle.cfg").write_text(cfg)
PY
for m in M1 M2 M3 M4 M5; do
  ( cd "$work/$m" && tlc -config lifecycle.cfg lifecycle.tla > run.log 2>&1 || true )
  printf "%-18s %s\n" "mutant $m:" "$(verdict "$work/$m/run.log")"
done
