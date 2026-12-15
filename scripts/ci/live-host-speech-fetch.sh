#!/usr/bin/env bash
# Downloads what the speech check of danywhere-live-host (scripts/ci/live-host-speech-check.py) needs into a folder and
# checks each file's checksum: the live preview's model and one recording. A file that is there with the right
# checksum is kept.
#
#   scripts/ci/live-host-speech-fetch.sh <dir> [<file>…]      those two files, or only those named
#
#   nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf  Nemotron Streaming 3.5 as DanyWhere offers it, the preview's model
#       (PREVIEW_MODEL_ID in src-tauri/crates/danywhere-core/src/live_preview.rs), from DanyWhere's mirror; the
#       checksum is the catalog's (src-tauri/crates/danywhere-core/src/catalog/catalog.json).
#   jfk.wav  whisper.cpp's sample recording, 11 s of English, 16 kHz mono: a speech of a President of the United
#       States, in the public domain. No recording made with a system voice may come into this repository.
#   whisper-small-Q8_0.gguf, whisper-large-v3-turbo-Q8_0.gguf  the Whisper models DanyWhere offers, from its mirror, for
#       scripts/ci/live-host-whisper-check.py; only when named. The checksums are the catalog's.
set -euo pipefail

dir=${1:?target directory}
shift
only=" $* "
# From standard input: given a file name with a backslash (a Windows path), sha256sum puts a backslash before the checksum.
sha256() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else shasum -a 256 < "$1" | cut -d' ' -f1; fi
}

mkdir -p "$dir"
while read -r want name url when; do
  [ -n "$want" ] || continue
  case "$only" in
    *" $name "*) ;;
    "  ") [ "$when" != named ] || continue ;;
    *) continue ;;
  esac
  if [ -f "$dir/$name" ] && [ "$(sha256 "$dir/$name")" = "$want" ]; then
    echo "$name: already here, checksum as pinned"
    continue
  fi
  started=$SECONDS
  curl --fail --silent --show-error --location --retry 3 -A "ci-speech-check/1.0" -o "$dir/$name" "$url"
  got=$(sha256 "$dir/$name")
  if [ "$got" != "$want" ]; then
    echo "$name: checksum $got, expected $want" >&2
    exit 1
  fi
  echo "$name: $(wc -c < "$dir/$name" | tr -d ' ') bytes in $((SECONDS - started)) s, checksum as pinned"
done << 'LIST'
b94545b313b3223fda7b2857a52681da813935c2127643d1e9ff0c23d988089c nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf https://github.com/yaccob/DanyWhere-models/releases/download/nemotron-3.5-asr-streaming-0.6b-6d44e540bc31/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf
59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e jfk.wav https://raw.githubusercontent.com/ggml-org/whisper.cpp/v1.7.6/samples/jfk.wav
9b9c8811bbcc82a7766f0fb0925614bdacb0923b2cc630daeac17108b655b860 whisper-small-Q8_0.gguf https://github.com/yaccob/DanyWhere-models/releases/download/whisper-small-c0214bd34be9/whisper-small-Q8_0.gguf named
b2e30cc286bc9f3aba4db9099fc7403543497c05ce7100d0d83091ddfd25a183 whisper-large-v3-turbo-Q8_0.gguf https://github.com/yaccob/DanyWhere-models/releases/download/whisper-large-v3-turbo-5eaf945c7978/whisper-large-v3-turbo-Q8_0.gguf named
LIST
