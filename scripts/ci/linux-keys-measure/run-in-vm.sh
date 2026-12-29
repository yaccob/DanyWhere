#!/usr/bin/env bash
# On a throwaway Linux computer (a GitHub runner), with sudo: starts a small virtual machine, puts the package and the
# measurement into it and runs it there. Nothing touches the computer's own keyboards.
#
#   run-in-vm.sh <package.deb> <folder with the model and jfk.wav> <out folder> <pattern of the runs' names>
set -euo pipefail
package=$(realpath "$1")
speech=$(realpath "$2")
mkdir -p "$3"
out=$(realpath "$3")
pattern=$4
kit=$(cd "$(dirname "$0")" && pwd)
model=${MODEL_FILE:?}
model_id=${MODEL_ID:?}
image_url=https://cloud-images.ubuntu.com/minimal/releases/resolute/release-20261215/ubuntu-26.04-minimal-cloudimg-amd64.img
image_sha=6276f470cea9c21de7398fddc0bc4fece670cded8b054792a797e5f80586fd2b

sudo apt-get update -q
sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils genisoimage seabios
work=$(mktemp -d)
cd "$work"
curl --fail --silent --show-error --location --retry 3 -o image "$image_url"
echo "$image_sha  image" | sha256sum -c -
qemu-img create -q -f qcow2 -b "$work/image" -F qcow2 disk.qcow2 16G
ssh-keygen -q -t ed25519 -N '' -f key -C measure
cat > user-data << EOF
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
EOF
printf 'instance-id: measure-1\nlocal-hostname: measure\n' > meta-data
genisoimage -quiet -o seed.iso -V cidata -J -r user-data meta-data

accel="tcg,thread=multi"
cpu=max
if [ -e /dev/kvm ]; then
  accel=kvm
  cpu=host
fi
echo "virtual machine with $accel" | tee "$out/vm.txt"
sudo qemu-system-x86_64 -machine q35 -accel "$accel" -cpu "$cpu" -smp 4 -m 8192 \
  -drive file=disk.qcow2,if=virtio,cache=unsafe -drive file=seed.iso,if=virtio,format=raw,readonly=on \
  -netdev user,id=n,hostfwd=tcp:127.0.0.1:28850-:22 -device virtio-net-pci,netdev=n,romfile= \
  -device virtio-rng-pci -vga std -display none -serial "file:$out/serial.log" \
  -monitor unix:monitor,server,nowait > "$out/qemu.log" 2>&1 &

options=(-i key -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR
  -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=20)
in_vm() { ssh "${options[@]}" -p 28850 tester@127.0.0.1 "$@"; }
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
  cat "$out/qemu.log" >&2
  tail -n 40 "$out/serial.log" >&2
  exit 1
fi
in_vm 'sudo cloud-init status --wait > /dev/null 2>&1 || true; mkdir -p kit'
scp "${options[@]}" -P 28850 "$kit"/*.py "$kit"/*.sh "$speech/$model" "$speech/jfk.wav" tester@127.0.0.1:kit/
scp "${options[@]}" -P 28850 "$package" tester@127.0.0.1:kit/danywhere.deb
if ! in_vm 'sudo bash kit/guest-install.sh > kit/install.log 2>&1'; then
  in_vm 'tail -n 40 kit/install.log' >&2
  in_vm 'cat kit/install.log' > "$out/install.log"
  exit 1
fi

code=0
# Ended before the job's own limit, so that the results are fetched all the same.
in_vm "sudo timeout --kill-after=30 9000 env MEASURE_MODEL=/home/tester/kit/$model MEASURE_MODEL_ID=$model_id MEASURE_WAV=/home/tester/kit/jfk.wav \
  python3 kit/measure.py kit/out --only '$pattern'" 2>&1 | tee "$out/measure.log" || code=$?
# The logs and the results.
in_vm 'sudo chown -R tester: kit/out; tar -C kit -cz out install.log system.txt' | tar -xz -C "$out" || code=1
sudo pkill -f 'hostfwd=tcp:127.0.0.1:28850' || true
exit "$code"
