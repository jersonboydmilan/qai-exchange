# shellcheck shell=bash
# Sourced by check.sh and check_vcx.sh. Finds tla2tools.jar and a working Java,
# or stops with a message that says what is missing. Sets: jar, java.
default_jar="$HOME/.local/lib/tlaplus/tla2tools.jar"
jar="${TLA2TOOLS:-$default_jar}"
if [[ ! -f "$jar" ]]; then
  if [[ -n "${TLA2TOOLS:-}" && -f "$default_jar" ]]; then
    echo "note: TLA2TOOLS=$TLA2TOOLS does not exist; using $default_jar" >&2
    jar="$default_jar"
  else
    echo "error: tla2tools.jar not found at ${TLA2TOOLS:-$default_jar}." >&2
    echo "       Download it from https://github.com/tlaplus/tlaplus/releases and set TLA2TOOLS to its path." >&2
    exit 2
  fi
fi

java_ok() { "$1" -version > /dev/null 2>&1; }
java="${JAVA:-java}"
if ! java_ok "$java"; then
  for j in /opt/homebrew/opt/openjdk/bin/java /usr/local/opt/openjdk/bin/java "${JAVA_HOME:-/nonexistent}/bin/java"; do
    if [[ -x "$j" ]] && java_ok "$j"; then
      echo "note: '$java' cannot run a Java program; using $j" >&2
      java="$j"
      break
    fi
  done
fi
if ! java_ok "$java"; then
  echo "error: no working Java runtime ('$java' fails). Install a JDK (11 or later) or set JAVA to its java binary." >&2
  exit 2
fi
probe="$("$java" -cp "$jar" tlc2.TLC -help 2>&1 || true)"   # TLC -help exits 1 even when it works
if [[ "$probe" == *"Could not find or load main class"* ]]; then
  echo "error: $jar does not contain TLC (tlc2.TLC). Is it tla2tools.jar?" >&2
  exit 2
fi
