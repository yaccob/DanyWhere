#!/usr/bin/env bash
# On a throwaway Linux computer (a GitHub runner), with sudo: starts a small virtual machine, puts the check of the
# keyboard library (built without the watchman, with its first version and with the present one) and the library's own
# tests into it and runs them there as root. Nothing touches the computer's own keyboards.
#
#   run-in-vm.sh <folder with the programs> <out folder>
set -euo pipefail
programs=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
image_url=https://cloud-images.ubuntu.com/minimal/releases/resolute/release-20261215/ubuntu-26.04-minimal-cloudimg-amd64.img
image_sha=6276f470cea9c21de7398fddc0bc4fece670cded8b054792a797e5f80586fd2b

sudo apt-get update -q
sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils genisoimage seabios
work=$(mktemp -d)
cd "$work"
curl --fail --silent --show-error --location --retry 3 -o image "$image_url"
echo "$image_sha  image" | sha256sum -c -
qemu-img create -q -f qcow2 -b "$work/image" -F qcow2 disk.qcow2 8G
ssh-keygen -q -t ed25519 -N '' -f key -C measure
cat > user-data << END
#cloud-config
hostname: measure
users:
  - name: tester
    uid: 1000
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: true
    ssh_authorized_keys: ["$(cat key.pub)"]
ssh_pwauth: false
END
printf 'instance-id: measure-1\nlocal-hostname: measure\n' > meta-data
genisoimage -quiet -o seed.iso -V cidata -J -r user-data meta-data

accel="tcg,thread=multi"
cpu=max
if [ -e /dev/kvm ]; then
  accel=kvm
  cpu=host
fi
echo "virtual machine with $accel" | tee "$out/vm.txt"
sudo qemu-system-x86_64 -machine q35 -accel "$accel" -cpu "$cpu" -smp 2 -m 1024 \
  -global ICH9-LPC.disable_s3=0 -rtc base=utc \
  -drive file=disk.qcow2,if=virtio,cache=unsafe -drive file=seed.iso,if=virtio,format=raw,readonly=on \
  -netdev user,id=n,hostfwd=tcp:127.0.0.1:28851-:22 -device virtio-net-pci,netdev=n,romfile= \
  -device virtio-rng-pci -vga std -display none -serial "file:$out/serial.log" > "$out/qemu.log" 2>&1 &
trap 'sudo pkill -f hostfwd=tcp:127.0.0.1:28851 || true' EXIT

options=(-i key -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR
  -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=8)
in_vm() { ssh "${options[@]}" -p 28851 tester@127.0.0.1 "$@"; }
up=0
for _ in $(seq 90); do
  if in_vm true 2> /dev/null; then
    up=1
    break
  fi
  sleep 5
done
if [ "$up" = 0 ]; then
  echo "ERROR: the virtual machine did not come up" >&2
  tail -n 40 "$out/serial.log" >&2
  exit 1
fi
in_vm 'sudo cloud-init status --wait > /dev/null 2>&1 || true'
in_vm 'sudo modprobe uinput || true; uname -a; ls -l /dev/uinput; cat /sys/power/state /sys/power/mem_sleep /sys/power/pm_test; cat /proc/bus/input/devices' > "$out/system.txt" 2>&1 || true

code=0
# run <file for the output> <program> <arguments>: one part, so that one that hangs takes no other along.
run() {
  local to=$1 program=$2
  shift 2
  echo "== $to"
  if ! timeout 1000 ssh "${options[@]}" -p 28851 tester@127.0.0.1 \
    "sudo RUST_BACKTRACE=1 timeout -k 5 940 ./$program $*" > "$out/$to.md" 2>&1; then
    echo "ended with an error" >> "$out/$to.md"
    # What a failed part leaves behind must not disturb the next one.
    timeout 30 ssh "${options[@]}" -p 28851 tester@127.0.0.1 \
      "sudo pkill -CONT $program; sudo pkill -KILL $program; sudo pkill -KILL keys-watchman" || true
  fi
  cat "$out/$to.md"
}
copy() { scp -q "${options[@]}" -P 28851 "$1" "tester@127.0.0.1:$2"; }

copy "$programs/check-before" check-before
copy "$programs/check-first" check-first
copy "$programs/check-after" check-after
copy "$programs/late-key-first" late-key-first
copy "$programs/late-key" late-key
copy "$programs/linux_sluice" linux_sluice
copy "$programs/synthetic_input" synthetic_input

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

# The watchman's first version (without handy-keys-watchman-late-keys.patch): a key read and not yet sent on came once
# the program went on. The check and the library's own test have to see just that.
late_key=platform::linux::listener::tests::a_key_read_before_the_keyboard_was_taken_away_never_comes
run first-read-and-not-sent check-first run read-and-not-sent
if [ "$(grep -c 'came after it went on' "$out/first-read-and-not-sent.md" || true)" != 2 ]; then
  echo "ERROR: first, read-and-not-sent: the late key was not seen"
  code=1
fi
run first-library-late-key late-key-first --exact "$late_key" --ignored
if ! grep -q 'a key came after the keyboard was free' "$out/first-library-late-key.md"; then
  echo "ERROR: first, the library's test: the late key was not seen"
  code=1
fi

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
run library-late-key late-key --exact "$late_key" --ignored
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
  echo "## First version"
  cat "$out"/first-*.md | grep '^| ' | sort -u
  echo "## After"
  cat "$out"/after-*.md | grep '^| ' | sort -u
  echo "## How many"
  grep -H '^[0-9]* cases, ' "$out"/after-*.md | sed 's|.*/after-||'
} > "$out/tables.md"
exit "$code"
