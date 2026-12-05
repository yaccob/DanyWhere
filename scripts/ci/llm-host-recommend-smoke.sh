#!/usr/bin/env bash
# Smoke test of `danywhere-llm-host --recommend` on the machine it runs on: the
# devices are listed (Vulkan or the CPU), their memory and the free disk space
# read, and three made-up candidates judged. Nothing is loaded or downloaded.
# The Linux package audit in .github/workflows/build.yml runs it for every
# package; the Windows audit there has the same checks in PowerShell.
#
#   llm-host-recommend-smoke.sh <helper> [<label>]
#
# Checks, as src-tauri/src/local_llm/recommend.rs reads the answer:
#   - candidates on the command line, as the app passes them, and a models
#     folder that does not exist yet (the app's `<models>/llm` before the first
#     download): exit 0 within the time limit, exactly one JSON line with the
#     fields of HostArguments.Usage, the candidates in their order, a tiny one
#     that fits, one too large for any memory, one too large for any disk;
#   - invalid candidates and a missing --models-dir: exit 2, nothing on stdout.
# The JSON line goes to the log, so that the CI log shows what the helper
# found on each platform.
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "usage: $0 <helper> [<label>]" >&2
  exit 2
fi
helper=$1
label=${2:-danywhere-llm-host}

# The app gives up after 30 s (helper_process); the hard limit here only keeps a
# hanging device enumeration from blocking the job.
app_limit=30
hard_limit=120

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home" "$work/models"
# The helper's own storage (compiled kernels, logs) in the scratch folder.
export SHARPLIGHT_HOME="$work/home"
models="$work/models/llm"

candidates='[{"id":"smoke-tiny","family":"smoke","download_bytes":1048576,"memory_bytes":1048576},{"id":"smoke-too-much-memory","family":"smoke","download_bytes":2000000000,"memory_bytes":100000000000000,"memory_includes_context":true},{"id":"smoke-too-large-for-disk","family":"smoke","download_bytes":1000000000000000,"memory_bytes":1048576,"memory_includes_context":true}]'

fail() {
  echo "ERROR: ${label} --recommend: $*" >&2
  echo "--- stdout" >&2
  cat "$work/out" >&2 || true
  echo "--- stderr (last 40 lines)" >&2
  tail -n 40 "$work/err" >&2 || true
  exit 1
}

# run <expected exit> <args…>: runs the helper, stdout and stderr into files.
run() {
  local expected=$1
  shift
  local start end code
  start=$(date +%s)
  set +e
  timeout "$hard_limit" "$helper" "$@" > "$work/out" 2> "$work/err"
  code=$?
  set -e
  end=$(date +%s)
  seconds=$((end - start))
  if [ "$code" -eq 124 ]; then
    fail "no answer within ${hard_limit} s"
  fi
  if [ "$code" -ne "$expected" ]; then
    fail "exit ${code}, expected ${expected} (args: $*)"
  fi
}

run 0 --recommend --models-dir "$models" --candidates "$candidates"
echo "${label} --recommend: exit 0 in ${seconds} s"
if [ "$seconds" -gt "$app_limit" ]; then
  echo "::warning::${label} --recommend took ${seconds} s; the app waits ${app_limit} s"
fi
echo "--- stderr of the helper (first 20 lines)"
head -n 20 "$work/err"
echo "--- answer"
cat "$work/out"

if ! python3 - "$work/out" "$models" <<'PY'
import json
import sys

out_path, models = sys.argv[1], sys.argv[2]
lines = [line for line in open(out_path, encoding="utf-8").read().splitlines() if line.strip()]
problems = []


def expect(condition, text):
    if not condition:
        problems.append(text)


if len(lines) != 1:
    print(f"expected exactly one line on stdout, got {len(lines)}")
    sys.exit(1)
answer = json.loads(lines[0])
expect(isinstance(answer, dict), "the answer is no JSON object")
for key in ("sharplight", "models_dir", "machine", "candidates"):
    expect(key in answer, f"no '{key}'")
expect(answer.get("models_dir") == models, f"models_dir {answer.get('models_dir')!r}, expected {models!r}")

machine = answer.get("machine") or {}
whole = lambda value: isinstance(value, int) and not isinstance(value, bool)
for key in ("gpu_count", "system_memory_bytes", "disk_reserve_bytes", "memory_budget_bytes"):
    expect(whole(machine.get(key)), f"machine.{key} is no whole number: {machine.get(key)!r}")
for key in ("system_free_bytes", "disk_free_bytes"):
    expect(key in machine and (machine[key] is None or whole(machine[key])), f"machine.{key} missing or no number")
expect(isinstance(machine.get("cpu_only"), bool), "machine.cpu_only is no boolean")
expect((machine.get("system_memory_bytes") or 0) > 0, "machine.system_memory_bytes is not positive")
expect((machine.get("memory_budget_bytes") or 0) > 0, "machine.memory_budget_bytes is not positive")
gpu = machine.get("gpu", "missing")
if gpu is None:
    expect(machine.get("cpu_only") is True, "no GPU, but cpu_only is not true")
elif isinstance(gpu, dict):
    for key in ("id", "name", "total_bytes", "usable_bytes", "free_bytes", "free_now_bytes", "unified"):
        expect(key in gpu, f"machine.gpu has no '{key}'")
else:
    problems.append(f"machine.gpu is {gpu!r}")
if machine.get("disk_free_bytes") is None:
    problems.append("machine.disk_free_bytes is null for a models folder that does not exist yet")

fits = {}
ids = []
for candidate in answer.get("candidates") or []:
    cid = candidate.get("id")
    ids.append(cid)
    for key in ("fits", "device", "reason", "need_bytes", "download_bytes", "message"):
        expect(key in candidate, f"candidate {cid}: no '{key}'")
    device, reason = candidate.get("device"), candidate.get("reason")
    if candidate.get("fits") is True:
        expect(device in ("gpu", "cpu") and reason is None, f"candidate {cid}: fits, but device {device!r}, reason {reason!r}")
    else:
        expect(device == "none" and reason in ("memory", "disk"), f"candidate {cid}: does not fit, but device {device!r}, reason {reason!r}")
    fits[cid] = (candidate.get("fits"), reason)
expect(ids == ["smoke-tiny", "smoke-too-much-memory", "smoke-too-large-for-disk"], f"candidates {ids}")
expect(fits.get("smoke-tiny", (None,))[0] is True, f"smoke-tiny: {fits.get('smoke-tiny')}, expected it to fit")
expect(fits.get("smoke-too-much-memory") == (False, "memory"), f"smoke-too-much-memory: {fits.get('smoke-too-much-memory')}")
if machine.get("disk_free_bytes") is not None:
    expect(fits.get("smoke-too-large-for-disk") == (False, "disk"), f"smoke-too-large-for-disk: {fits.get('smoke-too-large-for-disk')}")

gpu_text = "none" if not isinstance(gpu, dict) else f"{gpu.get('id')} {gpu.get('name')!r}"
print(
    f"machine: gpu {gpu_text}, gpu_count {machine.get('gpu_count')}, cpu_only {machine.get('cpu_only')}, "
    f"system memory {machine.get('system_memory_bytes')}, budget {machine.get('memory_budget_bytes')}, "
    f"disk free {machine.get('disk_free_bytes')}"
)
for cid, (fit, reason) in fits.items():
    print(f"candidate {cid}: fits {fit}, reason {reason}")
if problems:
    print("problems:")
    for problem in problems:
        print(f"  - {problem}")
    sys.exit(1)
PY
then
  fail "the answer does not match HostArguments.Usage (see above)"
fi

# Invalid input: exit 2 and nothing on stdout.
run 2 --recommend --models-dir "$models" --candidates '[{"id":"a",'
[ -s "$work/out" ] && fail "invalid candidates printed something on stdout"
grep -q 'invalid candidates' "$work/err" || fail "invalid candidates: no message on stderr"
run 2 --recommend --models-dir "$models" --candidates '[{"id":"a","family":"x"}]'
[ -s "$work/out" ] && fail "a candidate without download_bytes printed something on stdout"
run 2 --recommend --candidates "$candidates"
[ -s "$work/out" ] && fail "a missing --models-dir printed something on stdout"
echo "${label} danywhere-llm-host --recommend smoke passed"
