#!/usr/bin/env bash
# Installs, once and without root, what scripts/check-windows/check.sh needs to
# compile DanyWhere's Rust code for Windows on Linux: the Rust targets, a
# pinned LLVM (clang-cl, lld-link, llvm-lib, llvm-rc), cargo-xwin, Ninja, and
# Microsoft's CRT and Windows SDK headers and import libraries through
# cargo-xwin. Running it again checks what is there and fetches only what is
# missing.
#
#   scripts/check-windows/setup.sh --accept-microsoft-license
#
# Where it installs: $DANYWHERE_CHECK_WINDOWS_HOME, else
# ${XDG_DATA_HOME:-~/.local/share}/danywhere-check-windows (about 1.7 GB).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=pins.sh
. "$here/pins.sh"

accept=0
for arg in "$@"; do
  case "$arg" in
    --accept-microsoft-license) accept=1 ;;
    -h | --help)
      sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "setup.sh: unknown option $arg" >&2
      exit 2
      ;;
  esac
done
if [ "${DANYWHERE_ACCEPT_MICROSOFT_LICENSE:-}" = 1 ]; then accept=1; fi

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    llvm_asset="$LLVM_ASSET_X64" llvm_sha="$LLVM_SHA256_X64"
    xwin_asset="$CARGO_XWIN_ASSET_X64" xwin_sha="$CARGO_XWIN_SHA256_X64"
    ninja_asset="$NINJA_ASSET_X64" ninja_sha="$NINJA_SHA256_X64"
    ;;
  Linux-aarch64)
    llvm_asset="$LLVM_ASSET_ARM64" llvm_sha="$LLVM_SHA256_ARM64"
    xwin_asset="$CARGO_XWIN_ASSET_ARM64" xwin_sha="$CARGO_XWIN_SHA256_ARM64"
    ninja_asset="$NINJA_ASSET_ARM64" ninja_sha="$NINJA_SHA256_ARM64"
    ;;
  *)
    echo "setup.sh: only Linux on x86_64 or aarch64 is supported, not $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

for tool in curl sha256sum tar zstd unzip rustup cargo; do
  command -v "$tool" > /dev/null || {
    echo "setup.sh: $tool is missing; install it first" >&2
    exit 1
  }
done

home="$(check_windows_home)"
mkdir -p "$home/bin"
# Beside the installation, not in /tmp: LLVM alone is 1.1 GB, and /tmp is often in memory.
work="$(mktemp -d "$home/.download.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# fetch <url> <file> <sha256>: downloads into the empty work folder and checks it.
fetch() {
  echo "-- downloading $1"
  curl -fsSL --retry 3 -o "$work/$2" "$1"
  echo "$3  $work/$2" | sha256sum -c --quiet - || {
    echo "setup.sh: $2 doesn't have the pinned checksum" >&2
    exit 1
  }
}

echo "== Rust targets"
rustup target add $WINDOWS_TARGETS

if [ -f "$home/.done-llvm-$LLVM_VERSION" ]; then
  echo "== LLVM $LLVM_VERSION: there"
else
  echo "== LLVM $LLVM_VERSION"
  fetch "https://github.com/llvm/llvm-project/releases/download/llvmorg-$LLVM_VERSION/$llvm_asset" "$llvm_asset" "$llvm_sha"
  top="${llvm_asset%.tar.zst}"
  major="${LLVM_VERSION%%.*}"
  rm -rf "$home/llvm"
  mkdir -p "$home/llvm"
  # Only the compiler, the linker and the archive and resource tools: the
  # whole release is about 7 GB unpacked.
  members=()
  for tool in clang "clang-$major" clang-cl clang++ lld lld-link ld.lld \
    llvm-ar llvm-lib llvm-ranlib llvm-rc llvm-cvtres llvm-mt llvm-dlltool llvm-windres; do
    members+=("$top/bin/$tool")
  done
  members+=("$top/lib/clang/$major/include")
  zstd -dc --long=30 --memory=1024MB "$work/$llvm_asset" |
    tar -x -C "$home/llvm" --strip-components=1 -f - "${members[@]}"
  rm -f "$work/$llvm_asset"
  "$home/llvm/bin/clang" --version | head -n 1
  touch "$home/.done-llvm-$LLVM_VERSION"
fi

if [ -f "$home/.done-cargo-xwin-$CARGO_XWIN_VERSION" ]; then
  echo "== cargo-xwin $CARGO_XWIN_VERSION: there"
else
  echo "== cargo-xwin $CARGO_XWIN_VERSION"
  fetch "https://github.com/rust-cross/cargo-xwin/releases/download/v$CARGO_XWIN_VERSION/$xwin_asset" "$xwin_asset" "$xwin_sha"
  tar -xzf "$work/$xwin_asset" -C "$home/bin" cargo-xwin
  touch "$home/.done-cargo-xwin-$CARGO_XWIN_VERSION"
fi

if [ -f "$home/.done-ninja-$NINJA_VERSION" ]; then
  echo "== Ninja $NINJA_VERSION: there"
else
  echo "== Ninja $NINJA_VERSION"
  fetch "https://github.com/ninja-build/ninja/releases/download/v$NINJA_VERSION/$ninja_asset" "$ninja_asset" "$ninja_sha"
  unzip -o -q "$work/$ninja_asset" ninja -d "$home/bin"
  touch "$home/.done-ninja-$NINJA_VERSION"
fi

stamp="$home/.done-msvc-$XWIN_VERSION-$XWIN_SDK_VERSION-$XWIN_CRT_VERSION"
if [ -f "$stamp" ]; then
  echo "== Microsoft CRT and Windows SDK: there"
else
  if [ "$accept" != 1 ]; then
    cat >&2 << EOF
The last step downloads Microsoft's CRT and Windows SDK (headers and import
libraries) from Microsoft. They come under Microsoft's licence terms:

  $MICROSOFT_LICENSE_URL

which allow these files on your build devices "solely to compile, build, and
verify applications developed by using the software", and forbid to "share,
publish, rent, or lease the software". Read the terms; if you accept them, run

  $0 --accept-microsoft-license

The files stay in $home/xwin; don't hand them on.
EOF
    exit 3
  fi
  echo "== Microsoft CRT $XWIN_CRT_VERSION and Windows SDK $XWIN_SDK_VERSION (accepted: $MICROSOFT_LICENSE_URL)"
  rm -rf "$home/xwin"
  export_xwin_env "$home"
  PATH="$home/llvm/bin:$home/bin:$PATH" "$home/bin/cargo-xwin" xwin cache xwin
  touch "$stamp"
fi

du -sh "$home" | awk '{print "== installed in " $2 " (" $1 ")"}'
