#!/usr/bin/env bash
# Fetches the public package of an older release for the update try-out's way from it (scripts/update-try-run.ts,
# cell from_released) and checks it against the SHA-256 GitHub names for the release's asset, written down here:
#
#   update-try-released.sh <version> <kind> <out>
#
# <version> is 0.11.1 or 0.10.1, the two whose updater is the old one (in the window, tauri-plugin-updater 2.14.1);
# <kind> is appimage, deb, app (Apple silicon), nsis or msi (x64). It reads only the release's own download address,
# never latest.json and never a key. Prints the path of the file.
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "Usage: update-try-released.sh <version> <kind> <out>" >&2
  exit 2
fi
version="$1"
kind="$2"
out="$3"

case "$kind" in
  appimage) name="DanyWhere_${version}_amd64.AppImage" ;;
  deb) name="DanyWhere_${version}_amd64.deb" ;;
  app) name="DanyWhere_${version}_aarch64.app.tar.gz" ;;
  nsis) name="DanyWhere_${version}_x64-setup.exe" ;;
  msi) name="DanyWhere_${version}_x64_en-US.msi" ;;
  *)
    echo "ERROR: no package kind $kind" >&2
    exit 2
    ;;
esac

# The digests GitHub's API names for the assets (`gh api repos/yaccob/DanyWhere/releases/tags/danywhere-v<version>`).
case "$name" in
  DanyWhere_0.11.1_amd64.AppImage) sha=bbe9b7976accb4f16afd5b5975d56bf252cfb48f7224c7df2fd034acd600e14a ;;
  DanyWhere_0.11.1_amd64.deb) sha=1aad0c5f7511260038d76c60337edb921d71c3645ed4cc695a3f2a3f06921fd6 ;;
  DanyWhere_0.11.1_aarch64.app.tar.gz) sha=d1fb94efb89696b615f21e151629d99c27a22680f20f1567253372ec6daa8a65 ;;
  DanyWhere_0.11.1_x64-setup.exe) sha=57a9d519402ecbbcca99333ea672a576ac936925d06116b33ea3aea312534e40 ;;
  DanyWhere_0.11.1_x64_en-US.msi) sha=6408bad6d2d93a711ff2441b3fab8aaefadac73520caead1eb38e5911d7119d2 ;;
  DanyWhere_0.10.1_amd64.AppImage) sha=879e248c3936472c1ed843cc84f5d518a0881ffd1fe7171b83cebaae52513dd1 ;;
  DanyWhere_0.10.1_amd64.deb) sha=a50b0622940d878eb5c3e26ce8fccce791a15c1aee6284f6d6946e5f07929821 ;;
  DanyWhere_0.10.1_aarch64.app.tar.gz) sha=795c85ccf17f96909e02ed58a07f3bcacfda1d22541df1c66fa865f7798a7b16 ;;
  DanyWhere_0.10.1_x64-setup.exe) sha=77476d2aac5a06513f0d1e0b52202ed7dcedf61cbaf2842d1efd7501ce60abd3 ;;
  DanyWhere_0.10.1_x64_en-US.msi) sha=e8f57d7f4d2bc5c310a3dd8cfe96fdade302812c3066c3525b97a46b187a3940 ;;
  *)
    echo "ERROR: no checksum written down for $name" >&2
    exit 2
    ;;
esac

mkdir -p "$out"
file="$out/$name"
curl -L --fail --silent --show-error --retry 3 -o "$file" \
  "https://github.com/yaccob/DanyWhere/releases/download/danywhere-v${version}/${name}"
# On standard input: Git Bash's sha256sum puts a backslash before the line of a path that holds one.
if command -v sha256sum > /dev/null; then
  got="$(sha256sum < "$file" | cut -d' ' -f1)"
else
  got="$(shasum -a 256 < "$file" | cut -d' ' -f1)"
fi
if [ "$got" != "$sha" ]; then
  echo "ERROR: $name has SHA-256 $got, not $sha" >&2
  exit 1
fi
echo "$file"
