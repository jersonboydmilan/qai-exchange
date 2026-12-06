#!/usr/bin/env bash
# Build a QXP release binary exactly as the release workflow does, so anyone
# can check that a published binary was built from this source.
#
# Usage: scripts/release-build.sh TARGET [--check]
#   TARGET   Rust target triple, e.g. x86_64-unknown-linux-musl
#   --check  build again from a copy at a different path, and fail unless
#            the two binaries are byte-identical
# Output: dist/qxp-VERSION-TARGET[.exe], and dist/buildinfo-qxp-VERSION-TARGET.txt
# listing the tools used. The binary's SHA-256 is printed last.
#
# To reproduce a published binary you need the same git commit, the Rust
# toolchain named by RUST_TOOLCHAIN in .github/workflows/release.yml, and the
# same target. On macOS the Xcode SDK and linker versions must match too: they
# are written into the binary. The buildinfo file of a release lists them. The
# source comes from `git archive HEAD`, so uncommitted changes never reach a
# release binary.
set -euo pipefail
target=${1:?usage: scripts/release-build.sh TARGET [--check]}
check=${2:-}

repo=$(git rev-parse --show-toplevel)
cd "$repo"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/qxp/Cargo.toml | head -1)
ext=""
[[ $target == *windows* ]] && ext=".exe"

export SOURCE_DATE_EPOCH
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
export CARGO_INCREMENTAL=0
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# Paths as the compiler sees them (Windows paths under Git Bash).
native() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# build DIR: unpack HEAD into DIR, build there, print the binary's path.
build() {
  local dir=$1
  mkdir -p "$dir"
  git archive HEAD | tar -x -C "$dir"
  # Strip build paths from the binary: the source directory and the cargo
  # registry are rewritten to fixed names, so the build location does not
  # leak into the output.
  local src reg flags
  src=$(native "$dir")
  reg=$(native "$cargo_home")
  flags="--remap-path-prefix=$src=/qxp --remap-path-prefix=$reg=/cargo"
  # MSVC's linker otherwise writes a timestamp into the PE header.
  [[ $target == *windows-msvc ]] && flags+=" -C link-arg=/Brepro"
  # Apple's linker derives LC_UUID from the output before rustc strips it,
  # including debug-map entries with absolute object-file paths. -S leaves
  # the debug map out, so the UUID depends only on the code.
  [[ $target == *apple* ]] && flags+=" -C link-arg=-Wl,-S"
  (cd "$dir" && RUSTFLAGS="$flags" cargo build --release --locked --target "$target" --bin qxp >&2)
  echo "$dir/target/$target/release/qxp$ext"
}

echo "== building qxp $version for $target from $(git rev-parse --short HEAD)" >&2
first=$(build "$work/a/qxp")
mkdir -p dist
out="dist/qxp-$version-$target$ext"
cp "$first" "$out"
hash=$(sha256 "$out")

# Record the tools that shaped the binary, so a rebuild can match them.
{
  echo "qxp $version"
  echo "commit $(git rev-parse HEAD)"
  echo "target $target"
  echo "sha256 $hash"
  echo "host $(uname -sm)"
  rustc -vV
  cargo -V
  if [[ $target == *apple* ]]; then
    echo "macos sdk $(xcrun --sdk macosx --show-sdk-version 2>/dev/null || echo unknown)"
    echo "xcode $(xcodebuild -version 2>/dev/null | tr '\n' ' ' || echo unknown)"
    echo "linker $(ld -v 2>&1 | head -1)"
  elif [[ $target == *linux* ]]; then
    echo "cc $(cc --version 2>/dev/null | head -1)"
    echo "linker $(ld --version 2>/dev/null | head -1)"
  fi
} > "dist/buildinfo-qxp-$version-$target.txt"

if [[ $check == --check ]]; then
  echo "== building again at a different path to check the output is identical" >&2
  second=$(build "$work/second-build/somewhere/else")
  hash2=$(sha256 "$second")
  if [[ $hash != "$hash2" ]]; then
    echo "NOT REPRODUCIBLE: $hash vs $hash2" >&2
    exit 1
  fi
  echo "== reproducible: both builds are $hash" >&2
fi

echo "$hash  $(basename "$out")"
