#!/usr/bin/env bash
# Fills a local NuGet feed with the Sharplight packages danywhere-live-host needs, in the state src-live-host/sharplight.lock
# names, each checked against its checksum there, whether that state is on nuget.org or not. scripts/ci/build-live-host.sh
# builds the helper against the feed.
#
#   scripts/ci/sharplight-feed.sh prebuilt <feed dir>
#       Sharplight's own prerelease packages, each checked against the lock file's checksum. Where they come from is
#       the lock file's to say. With a line "nuget <package folder>": from that folder, laid out as nuget.org's
#       (https://api.nuget.org/v3-flatcontainer), without a sign-in; a package with another checksum does not stay in
#       the feed. Without that line: the artifact of Sharplight's workflow run (GH_TOKEN: GitHub refuses the download
#       without a sign-in; a workflow run's own token is enough), whose archive is checked too. What
#       .github/workflows/build.yml calls for the Windows and Linux packages.
#   scripts/ci/sharplight-feed.sh pack <feed dir> <sharplight checkout>
#       Packs the six projects from a checkout of the pinned commit (full history: Sharplight's versioning counts commits).
#       No workflow calls it; it is the way left once the artifact has expired. Packed on Linux, the assemblies are the
#       same files as in Sharplight's own packages.
#   scripts/ci/sharplight-feed.sh check <feed dir>
#       Downloads nothing and changes nothing: says whether the folder already holds Sharplight's own prerelease
#       packages, each with the lock file's checksum (exit 1 if not). For a machine that builds more than once, such
#       as the Mac a macOS release is built on: it keeps the feed `prebuilt` filled and needs no sign-in again.
#
# Prints the version the feed holds as its last line. With REPORT set, appends what it did to that file: seconds,
# checksums and sizes of the packages, and the checksum of each package's assembly, which is what stays comparable
# between systems (a .nupkg is a zip with timestamps). SHARPLIGHT_LOCK names another lock file than the repository's,
# for the tests (scripts/ci/sharplight-feed.test.ts).
set -euo pipefail

way=${1:?prebuilt, pack or check}
feed=${2:?feed directory}
src=${3:-}
lock=${SHARPLIGHT_LOCK:-"$(cd "$(dirname "$0")/../.." && pwd)/src-live-host/sharplight.lock"}
report=${REPORT:-/dev/null}

field() { awk -v key="$1" '$1 == key { print $2 }' "$lock"; }
sha256_stdin() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum | cut -d' ' -f1; else shasum -a 256 | cut -d' ' -f1; fi
}
# From standard input: given a file name with a backslash (a Windows path), sha256sum puts a backslash before the checksum.
sha256() { sha256_stdin < "$1"; }
size() { wc -c < "$1" | tr -d ' '; }

# A package is a zip, and so is the artifact. They are read with unzip where there is one. GitHub's Windows ARM64
# runners have none since their image 20261207 ("unzip: command not found"), so without it: a tar that reads zip
# (bsdtar: macOS's tar, and Windows' own System32\tar.exe, which Git's GNU tar comes before on PATH there), else
# Python's zipfile.
zip_reader=""
choose_zip_reader() {
  if command -v unzip > /dev/null 2>&1; then
    zip_reader=unzip
    return
  fi
  local candidates=(bsdtar tar)
  if [ -n "${SYSTEMROOT:-}" ] && command -v cygpath > /dev/null 2>&1; then
    candidates+=("$(cygpath -u "$SYSTEMROOT")/System32/tar.exe")
  fi
  local candidate version
  for candidate in "${candidates[@]}"; do
    command -v "$candidate" > /dev/null 2>&1 || continue
    version=$("$candidate" --version 2>/dev/null || true)
    if [[ $version == *bsdtar* ]]; then
      zip_reader=$candidate
      return
    fi
  done
  if command -v python3 > /dev/null 2>&1 && python3 -c 'import zipfile' > /dev/null 2>&1; then
    zip_reader=python3
    return
  fi
  echo "nothing here reads a zip: no unzip, no tar that reads zip (bsdtar), no python3" >&2
  exit 1
}
# The member $2 of the zip $1, to standard output. A tar writes it into a folder of its own first, so that the bytes
# never pass through a Windows program's standard output.
zip_member() {
  case "$zip_reader" in
    unzip) unzip -p "$1" "$2" ;;
    python3)
      python3 -c 'import sys, zipfile; sys.stdout.buffer.write(zipfile.ZipFile(sys.argv[1]).read(sys.argv[2]))' "$1" "$2"
      ;;
    *)
      local dir code
      dir=$(mktemp -d)
      "$zip_reader" -x -f "$1" -C "$dir" "$2" && cat "$dir/$2"
      code=$?
      rm -rf "$dir"
      return "$code"
      ;;
  esac
}
# The names in the zip $1, one per line (unzip: its listing, which holds them).
zip_names() {
  case "$zip_reader" in
    unzip) unzip -l "$1" ;;
    python3) python3 -c 'import sys, zipfile; print("\n".join(zipfile.ZipFile(sys.argv[1]).namelist()))' "$1" ;;
    *) "$zip_reader" -t -f "$1" ;;
  esac
}

commit=$(field commit)
# A package line without its checksum would name no package to awk, and the package would be left out in silence.
if awk '$1 == "package" && (NF != 3 || length($2) != 64 || $2 !~ /^[0-9a-f]+$/) { bad = 1 } END { exit !bad }' "$lock"; then
  echo "$lock: a package line is not \"package <sha256> <id>\"" >&2
  exit 1
fi
packages=$(awk '$1 == "package" { print $3 }' "$lock")

if [ "$way" = check ]; then
  version=$(field version)
  for id in $packages; do
    file="$feed/$id.$version.nupkg"
    if [ ! -f "$file" ]; then
      echo "check: $file is missing" >&2
      exit 1
    fi
    got=$(sha256 "$file")
    want=$(awk -v id="$id" '$1 == "package" && $3 == id { print $2 }' "$lock")
    if [ "$got" != "$want" ]; then
      echo "check: $file has the checksum $got, the lock file says $want" >&2
      exit 1
    fi
  done
  echo "check: $feed holds the packages of $commit as $version, each with the pinned checksum" | tee -a "$report"
  echo "$version"
  exit 0
fi

mkdir -p "$feed"
rm -f "$feed"/*.nupkg "$feed"/*.snupkg
started=$SECONDS
choose_zip_reader
echo "reading zip files with $zip_reader"

case "$way" in
  prebuilt)
    version=$(field version)
    nuget=$(field nuget)
    if [ -n "$nuget" ]; then
      # The package folder names everything in lower case; the feed keeps Sharplight's own spelling, as the artifact does.
      lower_version=$(printf '%s' "$version" | tr '[:upper:]' '[:lower:]')
      count=0
      for id in $packages; do
        lower=$(printf '%s' "$id" | tr '[:upper:]' '[:lower:]')
        file="$id.$version.nupkg"
        url="$nuget/$lower/$lower_version/$lower.$lower_version.nupkg"
        echo "downloading $url"
        curl --fail --silent --show-error --location --retry 3 -o "$feed/$file" "$url"
        got=$(sha256 "$feed/$file")
        want=$(awk -v id="$id" '$1 == "package" && $3 == id { print $2 }' "$lock")
        if [ "$got" != "$want" ]; then
          rm -f "$feed/$file"
          echo "$file: checksum $got, the lock file says $want" >&2
          exit 1
        fi
        count=$((count + 1))
      done
      echo "prebuilt: $count packages from $nuget in $((SECONDS - started)) s, each with the pinned checksum" | tee -a "$report"
    else
      work=$(mktemp -d)
      archive="$work/packages.zip"
      url="https://api.github.com/repos/$(field repository)/actions/artifacts/$(field artifact)/zip"
      echo "downloading $url"
      curl --fail --silent --show-error --location --retry 3 \
        -H "Authorization: Bearer ${GH_TOKEN:?GH_TOKEN: GitHub refuses the artifact without a sign-in}" \
        -H "Accept: application/vnd.github+json" -H "X-GitHub-Api-Version: 2022-11-28" \
        -o "$archive" "$url"
      downloaded=$((SECONDS - started))
      got=$(sha256 "$archive")
      if [ "$got" != "$(field artifact-sha256)" ]; then
        echo "the artifact's checksum is $got, the lock file says $(field artifact-sha256)" >&2
        exit 1
      fi
      echo "prebuilt: archive $(size "$archive") bytes in $downloaded s, checksum as pinned" | tee -a "$report"
      for id in $packages; do
        file="$id.$version.nupkg"
        zip_member "$archive" "$file" > "$feed/$file"
        got=$(sha256 "$feed/$file")
        want=$(awk -v id="$id" '$1 == "package" && $3 == id { print $2 }' "$lock")
        if [ "$got" != "$want" ]; then
          echo "$file: checksum $got, the lock file says $want" >&2
          exit 1
        fi
      done
      rm -rf "$work"
    fi
    ;;
  pack)
    version=$(field packed-version)
    : "${src:?the Sharplight checkout}"
    head=$(git -C "$src" rev-parse HEAD)
    if [ "$head" != "$commit" ]; then
      echo "the Sharplight checkout is at $head, the lock file pins $commit" >&2
      exit 1
    fi
    for id in $packages; do
      echo "packing $id ($((SECONDS - started)) s)"
      # SharplightPackageVersion: Sharplight's own switch for the package version (its Directory.Build.targets).
      # SharplightApiCompat=false: no comparison with the API of its last release, which only its own releases need.
      dotnet pack "$src/src/$id/$id.csproj" -c Release -o "$feed" -v quiet --nologo \
        "-p:SharplightPackageVersion=$version" -p:SharplightApiCompat=false
    done
    rm -f "$feed"/*.snupkg
    ;;
  *)
    echo "unknown way: $way" >&2
    exit 2
    ;;
esac

echo "$way: packages of $commit as $version in $((SECONDS - started)) s" | tee -a "$report"
for id in $packages; do
  file="$feed/$id.$version.nupkg"
  [ -f "$file" ] || { echo "$file is missing" >&2; exit 1; }
  assembly=$(zip_member "$file" "lib/net11.0/$id.dll" | sha256_stdin)
  native=""
  names=$(zip_names "$file")
  if [[ $names == *runtimes/osx-arm64/native/libsharplight_cpu.dylib* ]]; then
    native=" dylib=$(zip_member "$file" runtimes/osx-arm64/native/libsharplight_cpu.dylib | sha256_stdin)"
  fi
  echo "package $id $(size "$file") bytes nupkg=$(sha256 "$file") dll=$assembly$native" | tee -a "$report"
done
echo "$version"
