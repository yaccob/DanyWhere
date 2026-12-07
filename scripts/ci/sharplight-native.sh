#!/usr/bin/env bash
# Puts Sharplight's native library (its C API, which danywhere-speech-worker loads at run time) into a folder, from
# wherever src-speech-worker/sharplight.lock says it comes. Everything after this script takes the folder alone, so
# the lock file is the one place that says where the library comes from.
#
#   scripts/ci/sharplight-native.sh <out dir> [--runtime <rid>] [--repository <url or local repository>] [--work <dir>]
#
#   library build     fetches the pinned commit and runs Sharplight's own two steps on it, as its workflow c-api.yml
#                     does: tools/aot-check/publish.sh (dotnet publish, Native AOT; fails on any trim or AOT warning)
#                     and packaging/c-api/package.sh (the package's layout; checks the file list and every binary).
#                     Needs the .NET SDK Sharplight builds with and a C toolchain. The commit id is the checksum of
#                     the source: git hands out the objects of exactly that commit or none.
#                     For Linux it also needs AOT_SYSROOT (Sharplight's glibc 2.27 sysroot, see below) and refuses
#                     without it. Only the build for osx-arm64 has run so far.
#   library download  downloads the archive the lock file names for the runtime and checks it against its SHA-256.
#                     Not run yet: Sharplight has no package of the pinned commit.
#
# Either way the result is <out dir>/<rid>/ in the layout of Sharplight's package (lib/, include/, LICENSE,
# licenses/, THIRD-PARTY-NOTICES.md), with two files of this script's beside it: SHA256SUMS (every file of lib/) and
# SOURCE (repository, commit, way, version, runtime). The last line printed is the folder that holds the library.
#
# --runtime     the runtime to make the library for (default: this computer's)
# --repository  where the commit is fetched from (default: the lock file's repository at GitHub). A repository on this
#               computer is only read (git archive).
# --work        the folder for the source and the build (default: a temporary one); it is not removed
set -euo pipefail

out=${1:?output directory}
shift
root="$(cd "$(dirname "$0")/../.." && pwd)"
lock="$root/src-speech-worker/sharplight.lock"
rid=""
repository=""
work=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --runtime) rid=${2:?runtime}; shift 2 ;;
    --repository) repository=${2:?repository}; shift 2 ;;
    --work) work=${2:?work directory}; shift 2 ;;
    *) echo "sharplight-native: unknown argument $1" >&2; exit 2 ;;
  esac
done

field() { awk -v key="$1" '$1 == key { print $2 }' "$lock"; }
sha256() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else shasum -a 256 < "$1" | cut -d' ' -f1; fi
}

name=$(field repository)
commit=$(field commit)
way=$(field library)
version=$(field version)
for value in "$name" "$commit" "$way" "$version"; do
  if [ -z "$value" ]; then
    echo "sharplight-native: $lock lacks one of repository, commit, library, version" >&2
    exit 1
  fi
done

if [ -z "$rid" ]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) rid=osx-arm64 ;;
    Linux-x86_64) rid=linux-x64 ;;
    Linux-aarch64 | Linux-arm64) rid=linux-arm64 ;;
    MINGW*-x86_64 | MSYS*-x86_64) rid=win-x64 ;;
    MINGW*-aarch64 | MSYS*-aarch64 | MINGW*-arm64 | MSYS*-arm64) rid=win-arm64 ;;
    *) echo "sharplight-native: Sharplight has no library for $(uname -s) on $(uname -m)" >&2; exit 1 ;;
  esac
fi

# Linux: Sharplight links its library against the glibc 2.27 sysroot .NET itself is built with, so that it runs on
# older distributions than the build machine. Without AOT_SYSROOT its publish step links against the build machine's
# own glibc, and the package would look right and not start on those distributions. Refused, before anything is
# fetched or built. Not run on Linux yet: the library was only ever built here for osx-arm64.
if [ "$way" = build ] && [ "${rid#linux-}" != "$rid" ] && [ -z "${AOT_SYSROOT:-}" ]; then
  echo "sharplight-native: a build for $rid needs AOT_SYSROOT, the folder of Sharplight's glibc 2.27 sysroot" >&2
  echo "sharplight-native: (its tools/aot-check/sysroot.py <rid> <folder> fetches it and prints the folder)" >&2
  exit 1
fi

mkdir -p "$out"
out="$(cd "$out" && pwd)"
if [ -z "$work" ]; then work=$(mktemp -d); fi
mkdir -p "$work"
work="$(cd "$work" && pwd)"
target="$out/$rid"

case "$way" in
  build)
    src="$work/src"
    rm -rf "$src" "$work/publish" "$work/publish.log" "$work/dist"
    mkdir -p "$src"
    repository=${repository:-https://github.com/$name.git}
    if [ -d "$repository" ]; then
      # A repository on this computer: the tree of exactly this commit, read without changing the repository.
      git -C "$repository" archive --format=tar "$commit" | tar -x -C "$src"
    else
      git init -q "$src"
      git -C "$src" fetch -q --depth 1 "$repository" "$commit"
      git -C "$src" checkout -q --detach FETCH_HEAD
      got=$(git -C "$src" rev-parse HEAD)
      if [ "$got" != "$commit" ]; then
        echo "sharplight-native: fetched $got, the lock file says $commit" >&2
        exit 1
      fi
    fi
    if [ ! -f "$src/src/Sharplight.Native/Sharplight.Native.csproj" ]; then
      echo "sharplight-native: $commit has no src/Sharplight.Native" >&2
      exit 1
    fi
    echo "sharplight-native: building $name at $commit for $rid as $version" >&2
    (
      cd "$src"
      export RID="$rid"
      # shellcheck disable=SC1091
      source tools/aot-check/publish.sh
      # Sharplight's versioning counts the commits of its history, which neither a shallow fetch nor an archive has.
      # Without it the library calls itself by its bare version, without a commit; the file SOURCE below tells the
      # commit instead, and the worker reads it.
      publish_aot src/Sharplight.Native "$work/publish" -p:NBGV_GitEngine=Disabled -p:PublicRelease=true >&2
      packaging/c-api/package.sh "$rid" "$work/publish" "$version" "$work/dist" >&2
    )
    package="$work/dist/sharplight-c-$version-$rid"
    ;;
  download)
    line=$(awk -v rid="$rid" '$1 == "archive" && $2 == rid { print $3 " " $4 }' "$lock")
    if [ -z "$line" ]; then
      echo "sharplight-native: $lock names no archive for $rid" >&2
      exit 1
    fi
    want=${line%% *}
    url=${line#* }
    file="$work/$(basename "$url")"
    curl -fsSL --retry 3 -o "$file" "$url"
    got=$(sha256 "$file")
    if [ "$got" != "$want" ]; then
      echo "sharplight-native: $url has the checksum $got, the lock file says $want" >&2
      exit 1
    fi
    rm -rf "$work/unpacked"
    mkdir -p "$work/unpacked"
    case "$file" in
      *.zip) unzip -q "$file" -d "$work/unpacked" ;;
      *) tar -xzf "$file" -C "$work/unpacked" ;;
    esac
    package=$(find "$work/unpacked" -mindepth 1 -maxdepth 1 -type d | head -n 1)
    ;;
  *)
    echo "sharplight-native: $lock says \"library $way\"; it is build or download" >&2
    exit 1
    ;;
esac

if [ ! -d "$package/lib" ]; then
  echo "sharplight-native: no package with a lib folder came out ($package)" >&2
  exit 1
fi
rm -rf "$target"
mv "$package" "$target"
(
  cd "$target/lib"
  for file in *; do
    if [ -f "$file" ]; then printf '%s  %s\n' "$(sha256 "$file")" "$file"; fi
  done
) > "$target/SHA256SUMS"
{
  echo "repository $name"
  echo "commit $commit"
  echo "library $way"
  echo "version $version"
  echo "runtime $rid"
} > "$target/SOURCE"
echo "sharplight-native: $target holds the library of $commit ($way)" >&2
echo "$target/lib"
