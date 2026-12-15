#!/usr/bin/env bash
# Smoke test of danywhere-live-host as a package carries it, on the machine it runs on: the helper of the live preview
# starts from its folder, names the Sharplight build it was compiled with and lists the devices of each provider. No
# model is loaded or downloaded. The Linux package audit in .github/workflows/build.yml runs it for every package and
# the macOS audit (scripts/ci/macos-helper-audit.sh) for the app bundle; the Windows audit there has the same checks in
# PowerShell.
#
#   live-host-info-smoke.sh <the helper's folder> [<label>]
#
# Checks, as the app expects the folder (src-tauri/src/app_managers.rs, live_host_locations):
#   - danywhere-live-host is there and executable, with its shader compiler library beside it: the folder is the
#     helper's own, apart from danywhere-llm-host's, whose library of the same name belongs to another Sharplight;
#   - `--info`: exit 0 within the time limit, exactly one JSON line with the event "info", a protocol number, the
#     Sharplight build of the commit src-live-host/sharplight.lock pins, and at least one CPU device. The GPU provider
#     (Vulkan on Linux, Metal on macOS) may have no device: a CI runner has no graphics card. With
#     LIVE_HOST_GPU_DRIVER=true the caller says that this machine has a driver with a device (Mesa's software driver
#     counts): the provider must then list one, unless this Sharplight has none for the system ("not registered", as
#     on Linux on ARM64).
# The JSON line and the files' sizes go to the log, so that the CI log shows what each package holds.
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "usage: $0 <the helper's folder> [<label>]" >&2
  exit 2
fi
dir=$1
label=${2:-danywhere-live-host}
helper="$dir/danywhere-live-host"
root="$(cd "$(dirname "$0")/../.." && pwd)"
commit=$(awk '$1 == "commit" { print $2 }' "$root/src-live-host/sharplight.lock")

# What differs between the systems: the shader compiler library's name and the GPU provider.
if [ "$(uname -s)" = Darwin ]; then
  slang='libslang-compiler.dylib'
  gpu=metal
else
  slang='libslang-compiler.so*'
  gpu=vulkan
fi

# A hanging device enumeration must not block the job. macOS has no `timeout`: there perl sets an alarm and becomes
# the helper, which the alarm then ends (exit 142).
hard_limit=120
if command -v timeout > /dev/null 2>&1; then
  limited=(timeout "$hard_limit")
  timed_out=124
else
  limited=(perl -e 'alarm shift; exec @ARGV or exit 127' "$hard_limit")
  timed_out=142
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
# The helper's own storage (compiled kernels, logs) in the scratch folder.
export SHARPLIGHT_HOME="$work/home"

fail() {
  echo "ERROR: ${label} danywhere-live-host: $*" >&2
  echo "--- the folder" >&2
  ls -la "$dir" >&2 || true
  echo "--- stdout" >&2
  cat "$work/out" >&2 2> /dev/null || true
  echo "--- stderr (last 40 lines)" >&2
  tail -n 40 "$work/err" >&2 2> /dev/null || true
  exit 1
}

[ -x "$helper" ] || fail "$helper is missing or not executable"
# Unquoted on purpose: $slang is a pattern.
# shellcheck disable=SC2086
compgen -G "$dir"/$slang > /dev/null || fail "no $slang beside the helper"

total=0
while IFS= read -r file; do
  bytes=$(wc -c < "$file" | tr -d ' ')
  total=$((total + bytes))
  echo "${label} danywhere-live-host: ${file#"$dir"/} $bytes bytes"
done < <(find "$dir" -type f | LC_ALL=C sort)
echo "${label} danywhere-live-host: $total bytes in all"

# The other helper's shader compiler library has the same name. The log says whether it is the same file too: if it
# is, a package could carry it once. (On macOS a build that signs gives each copy a signature with its own timestamp,
# so the two differ there although they came from the same package; signed ad hoc they stay the same file.)
# shellcheck disable=SC2086
for library in "$dir"/$slang; do
  other="$dir/../danywhere-llm-host/$(basename "$library")"
  [ -f "$other" ] || continue
  if cmp -s "$library" "$other"; then same="is the same file as"; else same="differs from"; fi
  echo "${label} danywhere-live-host: $(basename "$library") $same danywhere-llm-host's"
done

start=$(date +%s)
set +e
"${limited[@]}" "$helper" --info > "$work/out" 2> "$work/err"
code=$?
set -e
seconds=$(($(date +%s) - start))
[ "$code" -ne "$timed_out" ] || fail "--info gave no answer within ${hard_limit} s"
[ "$code" -eq 0 ] || fail "--info exited ${code}"
echo "${label} danywhere-live-host --info: exit 0 in ${seconds} s"
cat "$work/out"

if ! python3 - "$work/out" "${commit:0:10}" "$gpu" "${LIVE_HOST_GPU_DRIVER:-false}" << 'PY'; then
import json
import sys

out_path, commit, gpu, driver = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] == "true"
lines = [line for line in open(out_path, encoding="utf-8").read().splitlines() if line.strip()]
if len(lines) != 1:
    print(f"expected exactly one line on stdout, got {len(lines)}")
    sys.exit(1)
answer = json.loads(lines[0])
problems = []


def expect(condition, text):
    if not condition:
        problems.append(text)


expect(isinstance(answer, dict), "the answer is no JSON object")
expect(answer.get("event") == "info", f"event {answer.get('event')!r}, expected 'info'")
protocol = answer.get("protocol")
expect(isinstance(protocol, int) and not isinstance(protocol, bool), f"protocol is no whole number: {protocol!r}")
sharplight = answer.get("sharplight")
expect(
    isinstance(sharplight, str) and sharplight.endswith("+" + commit),
    f"sharplight {sharplight!r} is not a build of commit {commit}, which src-live-host/sharplight.lock pins",
)
providers = answer.get("providers")
expect(isinstance(providers, dict), "no 'providers'")
cpu = (providers or {}).get("cpu")
expect(
    isinstance(cpu, list) and len(cpu) > 0 and all(isinstance(device, str) for device in cpu),
    f"providers.cpu names no device: {cpu!r}",
)
expect(
    any(key in (providers or {}) for key in (gpu, gpu + "_error")),
    f"providers says nothing about {gpu}, the GPU provider on this system",
)
on_gpu = (providers or {}).get(gpu)
if driver and on_gpu != "not registered":
    expect(
        isinstance(on_gpu, list) and len(on_gpu) > 0,
        f"{gpu} lists no device, though this machine has a driver with one: "
        f"{on_gpu!r}, {(providers or {}).get(gpu + '_error')!r}",
    )
if problems:
    for problem in problems:
        print(f"- {problem}")
    sys.exit(1)
print(f"protocol {protocol}, Sharplight {sharplight}, CPU devices {len(cpu)}, {gpu}: {providers.get(gpu, providers.get(gpu + '_error'))!r}")
PY
  fail "--info's answer is not what the app expects"
fi
echo "${label} danywhere-live-host --info smoke passed"
