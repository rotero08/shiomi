#!/bin/bash
# Builds Shiomi for every Linux and makes all the files to download: packages for Debian and Ubuntu, for Fedora and
# openSUSE, for Arch, an AppImage, a Flatpak, and a folder that people only unpack. It is built inside an old system (see
# Containerfile), but with the Rust of this computer.
# Usage:   packaging/linux/build.sh [FOLDER FOR THE FILES]
# It needs podman (or something that takes the same words, in PODMAN), Rust, curl and python3.
set -euo pipefail
project=$(realpath "$(dirname "$0")/../..")
out=$(realpath -m "${1:-$project/target/download}")
podman=${PODMAN:-podman}
target=${CARGO_TARGET_DIR:-$project/target/every-linux}
cargo=${CARGO_HOME:-$HOME/.cargo}
rust=$(rustc --print sysroot)
system=x86_64-unknown-linux-gnu
cd "$project"
mkdir -p "$target" "$cargo/registry"

"$podman" build -q -t shiomi-every-linux packaging/linux > /dev/null
# Everything that has to be fetched is fetched out here. Inside there is no internet, and only one folder can be written.
cargo fetch --locked --target "$system"
# Messages about faults name the source files, and these names are the same on every computer.
flags=(--remap-path-prefix=/cargo=cargo --remap-path-prefix=/project=shiomi)
flags+=(--remap-path-prefix=/target=target --remap-path-prefix=/rust=rust)
# Three small libraries for the keyboard lie in the folder "lib" beside the programs, because not every system has them. The
# old kind of path also counts for libraries that need each other.
flags+=('-Clink-arg=-Wl,-rpath,$ORIGIN/lib' -Clink-arg=-Wl,--disable-new-dtags)
"$podman" run --rm --cgroups=disabled --network=none \
  -v "$project:/project:ro" -v "$target:/target" -v "$rust:/rust:ro" -v "$cargo/registry:/cargo/registry:O" \
  -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target -e CARGO_NET_OFFLINE=true -e PATH=/rust/bin:/usr/bin:/bin \
  -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$(nproc)}" -e CARGO_ENCODED_RUSTFLAGS="$(IFS=$'\x1f'; echo "${flags[*]}")" \
  -w /project shiomi-every-linux \
  sh -euc 'cargo build --release --locked --config "$1" -p shiomi -p shiocore-screen
    mkdir -p /target/release/lib
    for name in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
      cp -L "/usr/lib/x86_64-linux-gnu/$name" /target/release/lib/
    done
    cp /usr/share/doc/libxkbcommon0/copyright /target/release/lib/libxkbcommon.txt
    cp /usr/share/doc/libxcb-xkb1/copyright /target/release/lib/libxcb-xkb.txt' build "target.$system.linker='cc'"

built=$target/release
if grep -qF -e "$HOME" -e "$(id -un)" "$built/shiomi" "$built/shiocore-screen"; then
  echo "The name of your home folder stands in the programs." >&2
  exit 1
fi
python3 -I packaging/linux/pack.py "$built" "$out"

# An AppImage begins with a small program of the AppImage project. It is always the same one.
runtime=$target/appimage-runtime
sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
if ! echo "$sum  $runtime" | sha256sum --check --status 2> /dev/null; then
  curl -sSfL -o "$runtime" https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
  echo "$sum  $runtime" | sha256sum --check --quiet
fi
python3 -I packaging/licences.py > "$target/THIRD-PARTY.txt"
"$podman" build -q -t shiomi-packages packaging/linux/packages > /dev/null
"$podman" run --rm --cgroups=disabled --network=none \
  -v "$project:/project:ro" -v "$target:/target:ro" -v "$out:/out" ${SOURCE_DATE_EPOCH:+-e SOURCE_DATE_EPOCH} \
  shiomi-packages python3 -I /project/packaging/linux/packages/make.py \
  /project /target/release /target/THIRD-PARTY.txt /target/appimage-runtime /out
