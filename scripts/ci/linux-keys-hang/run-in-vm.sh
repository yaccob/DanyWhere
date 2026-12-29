#!/usr/bin/env bash
# On a throwaway Linux computer (a GitHub runner), with sudo: starts a small virtual machine, puts the measuring program
# into it and runs it there as root. Nothing touches the computer's own keyboards.
#
#   run-in-vm.sh <program> <out folder> [pattern of the cases' names]
set -euo pipefail
program=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
pattern=${3:-}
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
scp "${options[@]}" -P 28851 "$program" tester@127.0.0.1:hang
in_vm 'sudo modprobe uinput || true; uname -a; ls -l /dev/uinput; cat /sys/power/state /sys/power/mem_sleep; cat /proc/bus/input/devices' > "$out/system.txt" 2>&1

# In parts, so that one that hangs takes no other along; the sleep, from which the machine may not wake, comes last.
code=0
parts=(nothing SIGSTOP SIGTSTP reader all-others debugger app-thread cgroup-freeze cpu-1-percent crash-dump kill
  watchman-ungrab watchman-revoke watchman-blind watchman-last limit sleep-freeze sleep-mem)
for part in "${parts[@]}"; do
  if [ -n "$pattern" ] && ! [[ $part =~ $pattern ]]; then
    continue
  fi
  echo "== $part"
  if ! timeout 300 ssh "${options[@]}" -p 28851 tester@127.0.0.1 \
    "sudo RUST_BACKTRACE=1 timeout -k 5 240 ./hang all $part" > "$out/$part.md" 2>&1; then
    echo "ERROR: $part ended with an error" | tee -a "$out/$part.md"
    code=1
    timeout 30 ssh "${options[@]}" -p 28851 tester@127.0.0.1 'sudo pkill -CONT hang; sudo pkill -KILL hang' || true
  fi
  cat "$out/$part.md"
done
exit "$code"
