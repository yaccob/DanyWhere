#!/usr/bin/env bash
# Builds llama.cpp's llama-server, the helper process of DanyWhere's local
# post-processing, as ONE static executable from a pinned llama.cpp release,
# and signs it. Needs the Command Line Tools (clang, codesign, lipo, otool,
# strip), cmake and curl; no Xcode: the Metal shaders are embedded as source
# and compiled by Metal at run time. README.md next to this file says why.
#
#   build.sh --arch arm64|x86_64 --out <dir> [--identity "<codesign identity, or - for ad hoc>"]
#            [--hardened] [--app-id <app bundle id>] [--jobs <n>]
#
# arm64 builds with Metal; x86_64 is CPU only (cross-compiled on Apple silicon,
# AVX2/FMA/F16C baseline), so that an Intel build of the app has the same
# layout, though the app does not offer the local model there.
#
# Writes "<dir>/llama-server", signed with --identity (default "-", ad hoc;
# --hardened adds the hardened runtime and a secure timestamp, as notarization
# needs) under the identifier "<app id>.llama-server" ("llama-server" without
# --app-id). It checks that the binary has the requested architecture and
# links only system libraries, verifies the signature, runs `--version` where
# this Mac can run the architecture, and prints the binary's path as the last
# line on stdout. Everything else goes to stderr, with "== phase: <name>
# (HH:MM:SS)" lines: fetch, extract, configure, compile, check, sign, verify,
# done (a cached build skips extract to compile).
#
# Cache: ~/Library/Caches/danywhere/llama-server (LLAMA_SERVER_CACHE
# overrides) holds the verified source tarball, its extracted tree, a cmake
# build tree and the unsigned binary per key
# "<version>-<arch>-<sha256 prefix>-<configuration hash>". A repeated run with
# the same key skips the compile and only signs a fresh copy.
set -euo pipefail

# The pinned llama.cpp: the stable release v1.1.0 (2026-11-26) is the
# annotated tag on nightly b12774, commit 1715275. Change all four together;
# the sha256 is that of GitHub's archive of the commit (llama_url below).
llama_version=1.1.0
llama_build_number=12774
llama_commit=171527522610996f5f0acf12334e185156ca8f44
llama_sha256=00fe7d900aac2906edb7fee0a11c7255709f72c022ac1ba54a58984562eaf60c
llama_url="https://github.com/ggml-org/llama.cpp/archive/$llama_commit.tar.gz"

here=$(cd "$(dirname "$0")" && pwd)
tauri_conf="$here/../../tauri.conf.json"

phase() {
  echo "== phase: $1 ($(date '+%H:%M:%S'))" >&2
}

die() {
  echo "build.sh: $*" >&2
  exit 1
}

usage() {
  sed -n '2,29p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

arch=""
out=""
identity="-"
hardened=false
app_id=""
jobs=""
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) arch=${2:-}; shift 2 ;;
    --out) out=${2:-}; shift 2 ;;
    --identity) identity=${2:-}; shift 2 ;;
    --hardened) hardened=true; shift ;;
    --app-id) app_id=${2:-}; shift 2 ;;
    --jobs) jobs=${2:-}; shift 2 ;;
    -h|--help) usage ;;
    *) echo "build.sh: unknown argument: $1" >&2; usage ;;
  esac
done

case "$arch" in
  arm64|x86_64) ;;
  *) echo "build.sh: --arch must be arm64 or x86_64" >&2; usage ;;
esac
[ -n "$out" ] || usage
[ -n "$identity" ] || die "--identity must not be empty (use - for ad hoc)"
if [ -n "$app_id" ]; then
  [[ "$app_id" =~ ^[A-Za-z0-9][A-Za-z0-9.-]*$ ]] || die "--app-id is not a bundle id: $app_id"
  sign_id="$app_id.llama-server"
else
  sign_id=llama-server
fi
if [ -z "$jobs" ]; then
  jobs=$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null || sysctl -n hw.ncpu)
fi
[[ "$jobs" =~ ^[1-9][0-9]*$ ]] || die "--jobs is not a number: $jobs"
for tool in cmake curl clang codesign lipo otool strip shasum; do
  command -v "$tool" >/dev/null || die "$tool not found"
done

# Deployment target: the app's minimumSystemVersion, raised to 11.0, the
# oldest macOS the SDK's libc++ still supports (it warns "The selected
# platform is no longer supported by libc++" below that) and the first one on
# Apple silicon. The app starts llama-server only where it can run.
min_os=$(sed -n 's/.*"minimumSystemVersion": *"\([^"]*\)".*/\1/p' "$tauri_conf" 2>/dev/null | head -n 1)
[[ "$min_os" =~ ^[0-9]+(\.[0-9]+)*$ ]] || die "no minimumSystemVersion in $tauri_conf"
if [ "${min_os%%.*}" -lt 11 ]; then
  min_os=11.0
fi

cache=${LLAMA_SERVER_CACHE:-$HOME/Library/Caches/danywhere/llama-server}
mkdir -p "$cache/src" "$cache/build" "$cache/bin"
cache=$(cd "$cache" && pwd)
sdk=$(xcrun --sdk macosx --show-sdk-path)
sdk_version=$(xcrun --sdk macosx --show-sdk-version)

# Static, no network and no web UI: no shared libraries (one file to sign and
# notarize), no OpenSSL (it would link Homebrew's; without TLS llama-server
# cannot download models), no OpenMP (Homebrew's libomp), no embedded chat UI
# and no download of a prebuilt one at build time, no tests or other tools.
# GGML_NATIVE=OFF keeps the build machine's CPU out of the binary.
cmake_args=(
  -G "Unix Makefiles"
  -DCMAKE_BUILD_TYPE=Release
  -DCMAKE_OSX_ARCHITECTURES="$arch"
  -DCMAKE_OSX_DEPLOYMENT_TARGET="$min_os"
  -DCMAKE_OSX_SYSROOT="$sdk"
  -DBUILD_SHARED_LIBS=OFF
  -DGGML_NATIVE=OFF
  -DGGML_OPENMP=OFF
  -DGGML_ACCELERATE=ON
  -DLLAMA_OPENSSL=OFF
  -DLLAMA_BUILD_UI=OFF
  -DLLAMA_USE_PREBUILT_UI=OFF
  -DLLAMA_CONNECT=OFF
  -DLLAMA_LLGUIDANCE=OFF
  -DLLAMA_BUILD_COMMON=ON
  -DLLAMA_BUILD_TOOLS=ON
  -DLLAMA_BUILD_SERVER=ON
  -DLLAMA_BUILD_TESTS=OFF
  -DLLAMA_BUILD_EXAMPLES=OFF
  -DLLAMA_BUILD_APP=OFF
  -DLLAMA_BUILD_IS_DEV=OFF
  -DLLAMA_BUILD_NUMBER="$llama_build_number"
  -DLLAMA_BUILD_COMMIT="${llama_commit:0:7}"
)
if [ "$arch" = arm64 ]; then
  cmake_args+=(-DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON)
else
  cmake_args+=(-DGGML_METAL=OFF)
fi

compiler=$(clang --version | head -n 1)
config_hash=$(printf '%s\n' "${cmake_args[@]}" "$compiler" "$sdk_version" strip-Sx | shasum -a 256 | cut -c1-12)
key="$llama_version-$arch-${llama_sha256:0:12}-$config_hash"
build_dir="$cache/build/$key"
cached="$cache/bin/$key/llama-server"
echo "llama-server $llama_version (b$llama_build_number, ${llama_commit:0:9}) for $arch, macOS $min_os+, cache key $key" >&2

# Locks are directories holding the owner's pid: one per key for the build,
# one for the shared source tree (a release and a test build, or two
# architectures, may run at the same time). A lock whose owner is gone is
# taken over.
take_lock() {
  local lock=$1 waited=0 holder
  until mkdir "$lock" 2>/dev/null; do
    holder=$(cat "$lock/pid" 2>/dev/null || true)
    if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then
      echo "Removing the stale lock $lock of process $holder" >&2
      rm -rf "$lock"
      continue
    fi
    [ "$waited" -lt 3600 ] || die "$lock is still held after an hour"
    [ "$waited" -gt 0 ] || echo "Waiting for another build ($lock)" >&2
    sleep 2
    waited=$((waited + 2))
  done
  echo $$ > "$lock/pid"
}
drop_lock() {
  if [ "$(cat "$1/pid" 2>/dev/null || true)" = "$$" ]; then
    rm -rf "$1"
  fi
}
build_lock="$cache/build/$key.lock"
src_lock="$cache/src/llama.cpp-$llama_commit.lock"
cleanup() {
  drop_lock "$src_lock"
  drop_lock "$build_lock"
}
trap cleanup EXIT
take_lock "$build_lock"

sha_ok() {
  [ "$(shasum -a 256 "$1" | cut -d' ' -f1)" = "$llama_sha256" ]
}

tarball="$cache/src/llama.cpp-$llama_commit.tar.gz"
src="$cache/src/llama.cpp-$llama_commit"
if [ ! -x "$cached" ]; then
  take_lock "$src_lock"
  if [ ! -f "$tarball" ] || ! sha_ok "$tarball"; then
    phase fetch
    rm -f "$tarball" "$tarball.part"
    curl -fL --retry 3 --silent --show-error -o "$tarball.part" "$llama_url"
    if ! sha_ok "$tarball.part"; then
      got=$(shasum -a 256 "$tarball.part" | cut -d' ' -f1)
      rm -f "$tarball.part"
      die "sha256 of $llama_url is $got, expected $llama_sha256"
    fi
    mv "$tarball.part" "$tarball"
  fi
  echo "Source: $tarball (sha256 $llama_sha256)" >&2

  if [ ! -f "$src/.danywhere-extracted" ]; then
    phase extract
    rm -rf "$src" "$src.extracting"
    mkdir -p "$src.extracting"
    tar -xzf "$tarball" -C "$src.extracting"
    [ -d "$src.extracting/llama.cpp-$llama_commit" ] || die "unexpected layout of $tarball"
    mv "$src.extracting/llama.cpp-$llama_commit" "$src"
    rmdir "$src.extracting"
    # A prebuilt UI in the tree would be embedded; the build must not have one.
    rm -rf "$src/ui/apps/chat/dist"
    touch "$src/.danywhere-extracted"
  fi
  drop_lock "$src_lock"

  # llama.cpp reads its build info from git: keep it from finding a repository
  # around the cache, the pinned values above are passed instead.
  export GIT_CEILING_DIRECTORIES="$cache"
  phase configure
  cmake -S "$src" -B "$build_dir" "${cmake_args[@]}" >&2
  phase compile
  cmake --build "$build_dir" --target llama-server -j "$jobs" >&2
  built="$build_dir/bin/llama-server"
  [ -x "$built" ] || die "cmake did not produce $built"
  mkdir -p "$cache/bin/$key"
  cp "$built" "$cached.tmp"
  # Debug and local symbols only; the code signature is added below.
  strip -S -x "$cached.tmp"
  mv "$cached.tmp" "$cached"
else
  echo "Cached build: $cached" >&2
fi

phase check
archs=$(lipo -archs "$cached")
[ "$archs" = "$arch" ] || die "$cached is $archs, expected $arch"
# Only libraries every Mac has: nothing from Homebrew, no @rpath.
foreign=$(otool -L "$cached" | tail -n +2 | awk '{print $1}' | grep -v -E '^(/usr/lib/|/System/Library/)' || true)
[ -z "$foreign" ] || die "$cached links non-system libraries: $foreign"
otool -L "$cached" | tail -n +2 | awk '{print "  " $1}' >&2
minos=$(otool -l "$cached" | awk '/LC_BUILD_VERSION/ {found=1} found && $1 == "minos" {print $2; exit}')
echo "Architecture $archs, minimum macOS $minos, $(stat -f %z "$cached") bytes" >&2

mkdir -p "$out"
out=$(cd "$out" && pwd)
final="$out/llama-server"
staged="$out/.llama-server.building"
rm -f "$staged"
cp "$cached" "$staged"
chmod 755 "$staged"

phase sign
sign_args=(--force --sign "$identity" --identifier "$sign_id")
if $hardened; then
  sign_args+=(--options runtime --timestamp)
fi
codesign "${sign_args[@]}" "$staged"

phase verify
codesign --verify --strict --verbose=2 "$staged"
codesign -dvv "$staged" 2>&1 | grep -E '^(Identifier|Format|CodeDirectory|Signature|Authority|TeamIdentifier|Timestamp|Runtime)' >&2 || true
runnable=false
if [ "$arch" = "$(uname -m)" ]; then
  runnable=true
  runner=()
elif [ "$arch" = x86_64 ] && /usr/bin/arch -x86_64 /usr/bin/true 2>/dev/null; then
  runnable=true
  runner=(/usr/bin/arch -x86_64)
fi
if $runnable; then
  version_line=$("${runner[@]+"${runner[@]}"}" "$staged" --version 2>&1 | grep -E '^version: ' || true)
  [ -n "$version_line" ] || die "$staged --version printed no version"
  echo "$version_line" >&2
  case "$version_line" in
    "version: $llama_version (build $llama_build_number, "*) ;;
    *) die "$staged reports \"$version_line\", expected $llama_version (build $llama_build_number)" ;;
  esac
else
  echo "(this Mac cannot run $arch: --version not run)" >&2
fi
rm -f "$final"
mv "$staged" "$final"
phase done
echo "$final"
