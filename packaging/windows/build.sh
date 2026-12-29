#!/bin/bash
# Builds Shiomi for Windows, here on Linux: `Shiomi-Setup.exe`, the download that installs itself, and the same files as a
# zip, for Steam and for the updates (update.py).
# Usage:   packaging/windows/build.sh [FOLDER FOR THE FILE]
# It needs Rust, clang, lld, LLVM's tools, python3 and curl. Two more things come by themselves, or from folders of yours:
# MINGW: Windows' own libraries from Rust's package `rust-mingw`. Without it they are fetched once from Rust's server.
# GPUI_SHADERS_DIR: the finished shaders of the window toolkit. Without it the ones beside this file are taken.
set -euo pipefail
project=$(realpath "$(dirname "$0")/../..")
out=$(realpath -m "${1:-$project/target/download}")
export GPUI_SHADERS_DIR=${GPUI_SHADERS_DIR:-$project/packaging/windows/gpui-shaders}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$project/target/windows}
system=x86_64-pc-windows-gnu
cd "$project"
mkdir -p "$CARGO_TARGET_DIR"

# Rust leaves these libraries out when the target is added on Linux. A fixed version, and only with the right checksum.
fetch_mingw() {
  local package=rust-mingw-1.101.0-$system new
  local sum=e7c3d3faa0fe5a80b1b8014e9b27ec1a91af83793c10e0320833164939bd989a
  MINGW=$CARGO_TARGET_DIR/$package
  [ -f "$MINGW/libkernel32.a" ] && return
  new=$(mktemp -d "$CARGO_TARGET_DIR/mingw.XXXXXX")
  curl -fsSL -o "$new/package.tar.xz" "https://static.rust-lang.org/dist/$package.tar.xz"
  echo "$sum  $new/package.tar.xz" | sha256sum -c --quiet
  tar -xf "$new/package.tar.xz" -C "$new" --strip-components=7 --wildcards '*/lib/self-contained/*.a'
  rm "$new/package.tar.xz"
  mv "$new" "$MINGW"
}
[ -n "${MINGW:-}" ] || fetch_mingw

# The tools of LLVM do the work of the ones that the build asks for by these names. Their folder has the same name each
# time, because it stands in the flags below: with new flags cargo builds all 400 parts again, also when nothing changed.
tools=$CARGO_TARGET_DIR/tools
mkdir -p "$tools"
ln -sf "$(command -v llvm-windres)" "$tools/x86_64-w64-mingw32-windres"
ln -sf "$(command -v llvm-dlltool)" "$tools/x86_64-w64-mingw32-dlltool"
export PATH=$tools:$PATH

# What this system builds for itself does not count here.
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET CFLAGS CXXFLAGS
flags=(-Clinker=clang -Clink-self-contained=yes "-Cdlltool=$tools/x86_64-w64-mingw32-dlltool")
flags+=(-Clink-arg=--target=x86_64-w64-mingw32 -Clink-arg=-fuse-ld=lld "-Clink-arg=-L$MINGW")
# Messages about faults name the source files. Nobody needs to know in whose folder they were. The last rule that fits counts.
flags+=("--remap-path-prefix=$HOME=~" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo")
flags+=("--remap-path-prefix=$project=shiomi" "--remap-path-prefix=$CARGO_TARGET_DIR=target")
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; echo "${flags[*]}")
export CARGO_ENCODED_RUSTFLAGS
# The number of this version, for the updates. The same number and the same source give the same programs again.
export SHIOMI_BUILD=${SHIOMI_BUILD:-$(date -u +%Y%m%d%H%M)}
cargo build --release --locked --target "$system" -p shiomi -p shiocore-windows -p shiomi-setup

built=$CARGO_TARGET_DIR/$system/release
# The address of the website stands in there for the updates. It may have a name in it, everything else may not.
without_address() { LC_ALL=C sed 's/shiomi\.delfost\.workers\.dev//g' "$@"; }
if without_address "$built/shiomi.exe" "$built/shiocore-windows.exe" "$built/shiomi-setup.exe" | LC_ALL=C grep -qaF -e "$HOME" -e "$(id -un)"; then
  echo "The name of your home folder stands in the programs." >&2
  exit 1
fi
python3 -I packaging/windows/zip.py "$built" "$out"
python3 -I packaging/windows/setup.py "$(ls -t "$out"/Shiomi-*-Windows.zip | head -1)" "$built/shiomi-setup.exe" "$out/Shiomi-Setup.exe"
