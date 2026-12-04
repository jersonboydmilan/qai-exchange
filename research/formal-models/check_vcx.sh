#!/usr/bin/env bash
# TLC checks for vcx.tla.
#   main      vcx.cfg         safety + liveness, one malicious executor
#   honest    vcx_honest.cfg  same, all executors honest (slow: liveness over ~15M states)
#   honest-safety            safety invariants only, all executors honest
#   expected  ClaimIsProof and nine reachability properties: each MUST be violated
#   mutants   V1-V7: each removes one guard; each MUST be caught
# Exits 1 if any result is not the expected one.
# Usage: research/formal-models/check_vcx.sh [main|honest|honest-safety|expected|mutants|all]
# Finds tla2tools.jar (TLA2TOOLS, else ~/.local/lib/tlaplus/tla2tools.jar) and a working Java
# (JAVA, else java on PATH, else Homebrew OpenJDK): see tlc-env.sh.
# Optional: TLC_HEAP=10g sets the Java heap (-Xmx). The honest liveness run needs it:
#   with the default heap (1/4 of RAM; 3.6 GB on a 16 GB machine) it spends most of its time in GC.
# Optional: TLC_OPTS="-lncheck final" passes extra TLC options; "-lncheck final" checks liveness
#   once at the end instead of periodically, which saves hours on the honest liveness run.
#   Resuming from a checkpoint needs the original run's -fp and fails if the liveness graph
#   was written after the checkpoint (seen 2026-11-30); a fresh run is the reliable path.
# Optional: KEEP_WORK=1 keeps the temporary work dir, including TLC checkpoints, so a long run
#   can be resumed with: java -Xmx10g -cp tla2tools.jar tlc2.TLC -recover <meta-dir>/<run-id> -config <cfg> vcx.tla
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tlc-env.sh
source "$here/tlc-env.sh"
what="${1:-all}"
work="$(mktemp -d)"
heap=(); [[ -n "${TLC_HEAP:-}" ]] && heap=("-Xmx$TLC_HEAP")
read -r -a opts <<< "${TLC_OPTS:-}"
if [[ -n "${KEEP_WORK:-}" ]]; then echo "work dir (kept): $work" >&2; else trap 'rm -rf "$work"' EXIT; fi
tlc() { "$java" ${heap[@]+"${heap[@]}"} -XX:+UseParallelGC -cp "$jar" tlc2.TLC ${opts[@]+"${opts[@]}"} -workers auto -metadir "$work/meta-$RANDOM$RANDOM" "$@"; }
verdict() {  # the TLC verdict, or the first error line when TLC gave none
  local v; v="$(grep -oE "Invariant [A-Za-z0-9]+ is violated|Temporal properties were violated|No error has been found|Error: .*" "$1" | head -1 || true)"
  if [[ -n "$v" ]]; then echo "$v"; else echo "NO VERDICT: $(grep -m1 -iE "error|exception" "$1" || tail -1 "$1")"; fi
}
unexpected=0
report() {  # report <label> <log> <none|violated>: print the verdict, and count it if it is not the expected one
  local v want mark=""
  v="$(verdict "$2")"
  if [[ "$3" == none ]]; then want="No error has been found"; else want="violated"; fi
  if [[ "$3" == none && "$v" != "$want" ]] || [[ "$3" == violated && "$v" != *" violated"* ]]; then
    mark="   <-- UNEXPECTED"; unexpected=$((unexpected + 1))
  fi
  printf "%-30s %s   expect: %s%s\n" "$1" "$v" "$want" "$mark"
}
stats() { grep -E "distinct states found, 0 states left|depth of the complete|^Finished in" "$1" | sed 's/^/      /' || true; }
cd "$here"

if [[ "$what" == main || "$what" == all ]]; then
  tlc -config vcx.cfg vcx.tla > "$work/main.log" 2>&1 || true
  report "main (Malicious={e2}):" "$work/main.log" none; stats "$work/main.log"
fi
if [[ "$what" == honest || "$what" == all ]]; then
  tlc -config vcx_honest.cfg vcx.tla > "$work/honest.log" 2>&1 || true
  report "honest (Malicious={}):" "$work/honest.log" none; stats "$work/honest.log"
fi
if [[ "$what" == honest-safety || "$what" == all ]]; then
  sed 's/Malicious = {"e2"}/Malicious = {}/' vcx_safety.cfg > "$work/hs.cfg"
  tlc -config "$work/hs.cfg" vcx.tla > "$work/hs.log" 2>&1 || true
  report "honest safety only:" "$work/hs.log" none; stats "$work/hs.log"
fi
if [[ "$what" == expected || "$what" == all ]]; then
  for inv in ClaimIsProof NeverReplayRejected NeverSubstitutionSeen NeverRevokedRefused NeverExpiredOffer \
             NeverForgedRejected NeverLateEvidence NeverCoordDownRunning NeverAbandoned NeverSuccessorChosen; do
    sed "s/^INVARIANT .*/INVARIANT $inv/" vcx_expect_fail.cfg > "$work/x.cfg"
    tlc -config "$work/x.cfg" vcx.tla > "$work/x.log" 2>&1 || true
    report "  $inv" "$work/x.log" violated
  done
  sed 's/Malicious = {"e2"}/Malicious = {}/; s/^INVARIANT .*/INVARIANT ClaimIsProof/' vcx_expect_fail.cfg > "$work/h.cfg"
  tlc -config "$work/h.cfg" vcx.tla > "$work/h.log" 2>&1 || true
  report "  ClaimIsProof/honest" "$work/h.log" none
fi
if [[ "$what" == mutants || "$what" == all ]]; then
  python3 -I - "$work" <<'PY'
import sys, pathlib
work = pathlib.Path(sys.argv[1]); src = pathlib.Path("vcx.tla").read_text(); cfg = pathlib.Path("vcx_safety.cfg").read_text()
M = {
 "V1-no-consumed-check": [("    /\\ SetEst(e, a, IF grantOK[a] /\\ now <= EXP /\\ a \\notin consumed[e]", "    /\\ SetEst(e, a, IF grantOK[a] /\\ now <= EXP"),
                          ("    /\\ a \\notin consumed[e]\n    /\\ grantOK[a]\n    /\\ served[a] = \"good\"", "    /\\ grantOK[a]\n    /\\ served[a] = \"good\"")],
 "V2-no-grant-recheck":  [("    /\\ grantOK[a]\n    /\\ served[a] = \"good\"", "    /\\ served[a] = \"good\"")],
 "V3-no-digest-check":   [("    /\\ served[a] = \"good\"\n    /\\ SetEst(e, a, \"Running\")", "    /\\ SetEst(e, a, \"Running\")")],
 "V4-accept-forged":     [("    /\\ [ag |-> a, auth |-> TRUE] \\in msgs", "    /\\ [ag |-> a, auth |-> FALSE] \\in msgs"),
                          ("    /\\ via' = [via EXCEPT ![e][a] = \"auth\"]", "    /\\ via' = [via EXCEPT ![e][a] = \"forged\"]")],
 "V5-verifier-ignores-signer": [("Accepts(a, s) == s.ag = a /\\ s.by = Exec(a) /\\ s.art = \"good\"", "Accepts(a, s) == s.ag = a /\\ s.art = \"good\"")],
 "V6-no-audience-check": [("    /\\ e \\in Honest /\\ up[e] /\\ ~part[e]\n    /\\ Exec(a) = e\n", "    /\\ e \\in Honest /\\ up[e] /\\ ~part[e]\n")],
 "V7-multiple-selection":[("    /\\ selected = {}\n    /\\ \\E s \\in delivered", "    /\\ \\E s \\in delivered")],
}
for name, edits in M.items():
    s = src
    for old, new in edits:
        assert s.count(old) == 1, f"{name}: anchor not found: {old[:40]}"
        s = s.replace(old, new)
    d = work / name; d.mkdir()
    (d / "vcx.tla").write_text(s); (d / "vcx.cfg").write_text(cfg)
print("\n".join(M))
PY
  for d in "$work"/V*; do
    ( cd "$d" && tlc -config vcx.cfg vcx.tla > run.log 2>&1 || true )
    report "  $(basename "$d")" "$d/run.log" violated
  done
fi
echo "unexpected results: $unexpected"
[[ "$unexpected" -eq 0 ]]
