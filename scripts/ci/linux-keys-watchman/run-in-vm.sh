#!/usr/bin/env bash
# Plays the check of the keyboard library (check.rs, built without the watchman and with it) and the library's own tests
# with a real kernel in a virtual machine (vm.sh), as root.
#
#   run-in-vm.sh <folder with the programs> <out folder>
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/ci/linux-keys-watchman/vm.sh
. "$here/vm.sh"
programs=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")

start_vm "$out" 2 1024 8
in_vm 'sudo modprobe uinput || true; uname -a; ls -l /dev/uinput; cat /sys/power/state /sys/power/mem_sleep /sys/power/pm_test; cat /proc/bus/input/devices' > "$out/system.txt" 2>&1 || true

code=0
# run <file for the output> <program> <arguments>: one part, so that one that hangs takes no other along.
run() {
  local to=$1 program=$2
  shift 2
  echo "== $to"
  if ! timeout 1000 ssh "${ssh_options[@]}" -p "$vm_port" tester@127.0.0.1 \
    "sudo RUST_BACKTRACE=1 timeout -k 5 940 ./$program $*" > "$out/$to.md" 2>&1; then
    echo "ended with an error" >> "$out/$to.md"
    # What a failed part leaves behind must not disturb the next one.
    timeout 30 ssh "${ssh_options[@]}" -p "$vm_port" tester@127.0.0.1 \
      "sudo pkill -CONT $program; sudo pkill -KILL $program; sudo pkill -KILL keys-watchman" || true
  fi
  cat "$out/$to.md"
}
into_vm "$programs"/* .

# The library as it was: every standstill has to be bad there, or the check proves nothing; a killed program frees the
# keyboard there too.
for part in SIGSTOP SIGTSTP debugger reader cgroup-freeze crash-dump; do
  run "before-$part" check-before run "$part"
  rows=$(grep -c '^| ' "$out/before-$part.md" || true)
  bad=$(grep -c '\*\*BAD\*\*' "$out/before-$part.md" || true)
  if [ "$rows" -lt 2 ] || [ "$bad" != "$((rows - 1))" ]; then
    echo "ERROR: before, $part: $bad bad rows of $((rows - 1))"
    code=1
  fi
done
run before-kill check-before run kill
# A short stall is good without the watchman too: told, not judged.
run before-hiccup check-before run hiccup

# The library with the watchman: every case has to be good.
for part in SIGSTOP SIGTSTP debugger reader cgroup-freeze crash-dump kill read-and-not-sent \
  thirty-SIGSTOP thirty-crash-dump hiccup nobody-reads again starved typed-through \
  watchman-killed plugged-in ends both; do
  run "after-$part" check-after run "$part"
  if ! grep -q '^[0-9]* cases, 0 bad$' "$out/after-$part.md"; then
    echo "ERROR: after, $part"
    code=1
  fi
done
# The library's own tests with a real kernel.
for tests in linux_sluice synthetic_input; do
  run "library-$tests" "$tests" --ignored --test-threads=1 --nocapture
  if ! grep -q '^test result: ok\.' "$out/library-$tests.md"; then
    echo "ERROR: $tests"
    code=1
  fi
done
run library-late-key library-tests --exact \
  platform::linux::listener::tests::a_key_read_before_the_keyboard_was_taken_away_never_comes --ignored
if ! grep -q '^test result: ok\. 1 passed' "$out/library-late-key.md"; then
  echo "ERROR: the library's test of the late key"
  code=1
fi
# The processes frozen as for a sleep; a machine that can't play it says so without failing the run. A real sleep isn't
# played: this machine never wakes from it.
for part in frozen-freeze frozen-mem; do
  run "after-$part" check-after run "$part"
  if grep '\*\*BAD\*\*' "$out/after-$part.md" | grep -qv 'not playable'; then
    echo "ERROR: after, $part"
    code=1
  fi
done
{
  echo "## Before"
  cat "$out"/before-*.md | grep '^| ' | sort -u
  echo "## After"
  cat "$out"/after-*.md | grep '^| ' | sort -u
  echo "## How many"
  grep -H '^[0-9]* cases, ' "$out"/after-*.md | sed 's|.*/after-||'
} > "$out/tables.md"
exit "$code"
