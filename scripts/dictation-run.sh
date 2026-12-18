#!/usr/bin/env bash
# One ordinary dictation from start to end in the running app, for every candidate: builds what
# scripts/dictation-run.ts needs from the tree in $SRC, runs its cases and puts what came out into $RESULT.
#
#   SRC=<tree of the candidate> RESULT=<folder that comes back> bash "$SRC/scripts/dictation-run.sh" [--cases 1,2,3,4,5,6]
#
# Made for the logged-in screen session of the rented Mac (screen_run.sh), with cargo, bun and cmake on PATH; it runs
# the same way on any Mac with Apple silicon that is logged in. Linux should go the same way under an X server
# (xvfb-run is taken where no DISPLAY is set), but nobody has run it there yet.
#
# What it does, in this order:
#   1. Fetches whisper.cpp's sample recording jfk.wav (11 s of English) and Whisper Small (Q8_0) into a cache that
#      stays between runs, each checked against its pinned checksum (scripts/ci/live-host-speech-fetch.sh).
#   2. The speech helper danywhere-live-host of the candidate's state: built with the .NET SDK of
#      src-live-host/global.json against the Sharplight packages from nuget.org that src-live-host/sharplight.lock
#      pins (scripts/ci/sharplight-feed.sh, scripts/ci/build-live-host.sh; no sign-in). Where no dotnet is on PATH,
#      that SDK is installed into the cache with Microsoft's dotnet-install.sh (no administrator, kept between runs).
#      DANYWHERE_LIVE_HOST names a helper to take instead; where the SDK can't be had, the one of an installed
#      DanyWhere is taken, which RESULT then says, since that helper may be another state than the candidate's.
#   3. A debug build of the app with the bundle identifier of the test build Dev (com.pais.handy.dev): only a debug
#      build opens the door the cases drive it through, only a test build plays a file in the microphone's place.
#      Its target folder stays between runs, so the next candidate compiles what changed.
#   4. scripts/dictation-run.ts with a home of its own under the work folder: its six cases, the app ended after
#      them, also when one fails.
#   5. RESULT gets summary.md (read this first), results.json, the app's logs and output, History, the door's lines,
#      and the ends of the build logs.
#
# Nothing goes to a server but the downloads of step 1 and 2 (GitHub's releases, the Sharplight packages on
# nuget.org, the .NET SDK where it is missing) and what the builds fetch: no account, no key, no update look. The folders macOS keeps for com.pais.handy.dev in the real home
# (~/Library/…) are moved aside first and put back at the end; what the run left there goes.
#
# Environment (all optional):
#   DICTATION_RUN_WORK    the work folder, default ~/dictation-run (under $HOME: Tauri refuses a path through a link,
#                         as /tmp is on macOS); emptied at each run
#   DICTATION_RUN_CACHE   model, recording and Sharplight packages, default ~/dictation-run-cache
#   DICTATION_RUN_TARGET  cargo's target folder, default ~/dictation-run-target
#   DANYWHERE_LIVE_HOST   a speech helper to take instead of building one
#
# Expected time on the rented Mac (M6): about 30 min the first time (the app's build 15 to 20 min, the .NET SDK and
# the helper 5 to 8 min, the download of 270 MB), about 10 min for a later candidate, of which the cases take about
# 4 min.
#
# Exit code: 0 when every case passed, 1 when one failed or a step before them did, 2 on wrong use.
set -uo pipefail

if [ -z "${SRC:-}" ] || [ -z "${RESULT:-}" ]; then
  echo "usage: SRC=<tree of the candidate> RESULT=<folder that comes back> bash scripts/dictation-run.sh [--cases 1,2,3,4,5,6]" >&2
  exit 2
fi
SRC=$(cd "$SRC" && pwd)
mkdir -p "$RESULT"
RESULT=$(cd "$RESULT" && pwd)
work=${DICTATION_RUN_WORK:-$HOME/dictation-run}
cache=${DICTATION_RUN_CACHE:-$HOME/dictation-run-cache}
export CARGO_TARGET_DIR=${DICTATION_RUN_TARGET:-$HOME/dictation-run-target}
export CARGO_PROFILE_DEV_DEBUG=0
identifier=com.pais.handy.dev
model_file=whisper-small-Q8_0.gguf
model_id=handy-computer/whisper-small-gguf/$model_file
expect="And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country."
log="$RESULT/dictation-run.txt"

case "$work" in
  "" | / | "$HOME" | "$HOME/") echo "DICTATION_RUN_WORK may not be $work" >&2; exit 2 ;;
esac
rm -rf "$work"
mkdir -p "$work" "$cache"

say() { echo "[$(date +%H:%M:%S)] $*" | tee -a "$log"; }

# The folders the system keeps for the test build's identifier in the real home.
real_places=()
if [ "$(uname -s)" = Darwin ]; then
  for place in "Library/Application Support/$identifier" "Library/Caches/$identifier" "Library/WebKit/$identifier" \
    "Library/Logs/$identifier" "Library/Saved Application State/$identifier.savedState" \
    "Library/Preferences/$identifier.plist" "Library/HTTPStorages/$identifier"; do
    real_places+=("$HOME/$place")
  done
else
  for place in ".local/share/$identifier" ".config/$identifier" ".cache/$identifier"; do
    real_places+=("$HOME/$place")
  done
fi
aside="$work/aside"
mkdir -p "$aside"
n=0
for place in "${real_places[@]}"; do
  n=$((n + 1))
  if [ -e "$place" ]; then
    mv "$place" "$aside/$n"
    say "moved aside for the run: $place"
  fi
done

finish() {
  code=$?
  # No process of the run stays: the app and its helpers live in the work folder.
  pkill -f "$work/" 2> /dev/null
  pkill -f "$CARGO_TARGET_DIR/debug/" 2> /dev/null
  sleep 1
  pkill -9 -f "$work/" 2> /dev/null
  pkill -9 -f "$CARGO_TARGET_DIR/debug/" 2> /dev/null
  n=0
  for place in "${real_places[@]}"; do
    n=$((n + 1))
    if [ -e "$aside/$n" ]; then
      rm -rf "$place"
      mv "$aside/$n" "$place"
    elif [ -e "$place" ]; then
      say "the run left $place; removed"
      rm -rf "$place"
    fi
  done
  left=$(pgrep -fl "$work/|$CARGO_TARGET_DIR/debug/" || true)
  [ -n "$left" ] && say "STILL RUNNING after the end: $left"
  say "done, exit $code"
  exit "$code"
}
trap finish EXIT
trap 'exit 1' INT TERM HUP

{
  echo "candidate: $(git -C "$SRC" rev-parse HEAD 2> /dev/null || echo "no git in SRC")"
  echo "machine: $(uname -mrs); $(sw_vers 2> /dev/null | tr '\n' ' ')"
  echo "work: $work; target: $CARGO_TARGET_DIR; cache: $cache"
} | tee -a "$log"

cd "$SRC" || exit 1

say "1. the recording and the model"
if ! bash scripts/ci/live-host-speech-fetch.sh "$cache" jfk.wav "$model_file" >> "$log" 2>&1; then
  say "FAILED: the download of the recording or the model"
  exit 1
fi

say "2. the speech helper"
helper=""
has_dotnet() {
  command -v dotnet > /dev/null 2>&1 || [ -x "${DOTNET_ROOT:-/nonexistent}/dotnet" ] || [ -x "$HOME/.dotnet/dotnet" ]
}
if [ -z "${DANYWHERE_LIVE_HOST:-}" ] && ! has_dotnet; then
  sdk=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' src-live-host/global.json | head -1)
  if [ ! -x "$cache/dotnet/dotnet" ] || ! "$cache/dotnet/dotnet" --list-sdks 2> /dev/null | grep -q "^$sdk "; then
    say "no dotnet here: installs the .NET SDK $sdk into $cache/dotnet"
    if curl --fail --silent --show-error --location --retry 3 -o "$cache/dotnet-install.sh" https://dot.net/v1/dotnet-install.sh &&
      bash "$cache/dotnet-install.sh" --version "$sdk" --install-dir "$cache/dotnet" --no-path >> "$log" 2>&1; then
      say "installed"
    else
      say "NOTE: the .NET SDK $sdk couldn't be installed; see the log"
    fi
  fi
  if [ -x "$cache/dotnet/dotnet" ]; then
    export DOTNET_ROOT="$cache/dotnet" PATH="$cache/dotnet:$PATH" DOTNET_CLI_TELEMETRY_OPTOUT=1
  fi
fi
if [ -n "${DANYWHERE_LIVE_HOST:-}" ]; then
  helper=$DANYWHERE_LIVE_HOST
  say "taken from DANYWHERE_LIVE_HOST: $helper"
elif has_dotnet; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) rid=osx-arm64 ;;
    Linux-x86_64) rid=linux-x64 ;;
    Linux-aarch64) rid=linux-arm64 ;;
    *) say "FAILED: no speech helper for $(uname -sm)"; exit 1 ;;
  esac
  feed="$cache/sharplight-feed"
  version=$(bash scripts/ci/sharplight-feed.sh check "$feed" 2>> "$log" | tail -1) ||
    version=$(bash scripts/ci/sharplight-feed.sh prebuilt "$feed" 2>> "$log" | tail -1)
  if [ -z "$version" ]; then
    say "FAILED: the Sharplight packages (scripts/ci/sharplight-feed.sh); the end of the log:"
    tail -20 "$log"
    exit 1
  fi
  if ! SIGN_IDENTITY=- REPORT="$work/live-host-report.txt" \
    bash scripts/ci/build-live-host.sh "$rid" "$feed" "$version" "$work/live-host" > "$work/live-host-build.log" 2>&1; then
    say "FAILED: the build of danywhere-live-host; the end of its log:"
    tail -40 "$work/live-host-build.log" | tee -a "$log"
    exit 1
  fi
  helper="$work/live-host/danywhere-live-host"
  say "built for $rid against Sharplight $version"
else
  for installed in "/Applications/DanyWhere.app/Contents/Resources/danywhere-live-host/danywhere-live-host" \
    "/usr/lib/DanyWhere/danywhere-live-host/danywhere-live-host"; do
    [ -x "$installed" ] && helper=$installed && break
  done
  if [ -z "$helper" ]; then
    say "FAILED: no dotnet to build the speech helper, and no installed DanyWhere to take it from"
    exit 1
  fi
  say "NOTE: no dotnet here; taken from the installed DanyWhere, which may be another state than the candidate's: $helper"
fi
"$helper" --info >> "$log" 2>&1 || say "NOTE: the helper's --info failed"

say "3. the app, a debug build as $identifier"
if ! bun install --frozen-lockfile > "$work/bun-install.log" 2>&1; then
  say "FAILED: bun install"
  tail -20 "$work/bun-install.log" | tee -a "$log"
  exit 1
fi
config="$work/dictation-run.conf.json"
printf '{"identifier":"%s","bundle":{"createUpdaterArtifacts":false}}\n' "$identifier" > "$config"
if [ "$(uname -s)" = Darwin ]; then
  bundles=(--bundles app)
else
  bundles=(--no-bundle)
fi
started=$SECONDS
if ! bun run tauri build --debug "${bundles[@]}" --config "$config" -- --locked > "$work/app-build.log" 2>&1; then
  say "FAILED: the app's build; the end of its log:"
  tail -60 "$work/app-build.log" | tee -a "$log"
  exit 1
fi
say "built in $((SECONDS - started)) s"
if [ "$(uname -s)" = Darwin ]; then
  # A copy in the work folder: the run starts this one, and its end finds every process by that path.
  cp -R "$CARGO_TARGET_DIR/debug/bundle/macos/DanyWhere.app" "$work/DanyWhere.app"
  app="$work/DanyWhere.app/Contents/MacOS/danywhere"
else
  mkdir -p "$work/app"
  cp "$CARGO_TARGET_DIR/debug/danywhere" "$work/app/danywhere"
  app="$work/app/danywhere"
fi

say "4. the cases"
run=(bun scripts/dictation-run.ts --app "$app" --live-host "$helper" --model "$cache/$model_file" --model-id "$model_id"
  --audio "$cache/jfk.wav" --expect "$expect" --out "$work/run" "$@")
if [ "$(uname -s)" != Darwin ] && [ -z "${DISPLAY:-}" ] && command -v xvfb-run > /dev/null 2>&1; then
  run=(xvfb-run -a "${run[@]}")
fi
"${run[@]}" 2>&1 | tee -a "$log"
code=${PIPESTATUS[0]}

say "5. what comes back"
for file in summary.md results.json app.out history.db history.db-wal; do
  [ -e "$work/run/$file" ] && cp "$work/run/$file" "$RESULT/"
done
[ -d "$work/run/logs" ] && cp -R "$work/run/logs" "$RESULT/app-logs"
[ -e "$work/run/door/state.jsonl" ] && cp "$work/run/door/state.jsonl" "$RESULT/door-state.jsonl"
for file in app-build.log live-host-build.log; do
  [ -e "$work/$file" ] && tail -80 "$work/$file" > "$RESULT/$file.tail"
done
[ -e "$work/live-host-report.txt" ] && cp "$work/live-host-report.txt" "$RESULT/"
exit "$code"
