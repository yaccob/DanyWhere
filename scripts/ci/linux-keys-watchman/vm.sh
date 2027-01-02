# shellcheck shell=bash
# Sourced by the scripts that play in a virtual machine: a small Ubuntu 26.04 with a kernel of its own, on a throwaway
# Linux computer (a GitHub runner) with sudo. Nothing touches the computer's own keyboards.
#
#   start_vm <out folder> <processors> <memory in MB> <disk in GB>   starts it and waits for it; it ends with the script
#   in_vm <command>                                                  runs a command there as the user "tester"
#   into_vm <file> … <folder or file there>                          copies files there
set -euo pipefail

image_url=https://cloud-images.ubuntu.com/minimal/releases/resolute/release-20261215/ubuntu-26.04-minimal-cloudimg-amd64.img
image_sha=6276f470cea9c21de7398fddc0bc4fece670cded8b054792a797e5f80586fd2b
vm_port=28850
vm_work=$(mktemp -d)
ssh_options=(-i "$vm_work/key" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR
  -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=20)

in_vm() { ssh "${ssh_options[@]}" -p "$vm_port" tester@127.0.0.1 "$@"; }
into_vm() { scp -q "${ssh_options[@]}" -P "$vm_port" "${@:1:$#-1}" "tester@127.0.0.1:${!#}"; }

start_vm() {
  local out=$1 processors=$2 memory=$3 disk=$4 accel="tcg,thread=multi" cpu=max
  sudo apt-get update -q
  sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils genisoimage seabios
  curl --fail --silent --show-error --location --retry 3 -o "$vm_work/image" "$image_url"
  echo "$image_sha  $vm_work/image" | sha256sum -c -
  qemu-img create -q -f qcow2 -b "$vm_work/image" -F qcow2 "$vm_work/disk.qcow2" "${disk}G"
  ssh-keygen -q -t ed25519 -N '' -f "$vm_work/key" -C measure
  cat > "$vm_work/user-data" << END
#cloud-config
hostname: measure
users:
  - name: tester
    uid: 1000
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: true
    ssh_authorized_keys: ["$(cat "$vm_work/key.pub")"]
ssh_pwauth: false
END
  printf 'instance-id: measure-1\nlocal-hostname: measure\n' > "$vm_work/meta-data"
  genisoimage -quiet -o "$vm_work/seed.iso" -V cidata -J -r "$vm_work/user-data" "$vm_work/meta-data"
  if [ -e /dev/kvm ]; then
    accel=kvm
    cpu=host
  fi
  echo "virtual machine with $accel" | tee "$out/vm.txt"
  sudo qemu-system-x86_64 -machine q35 -accel "$accel" -cpu "$cpu" -smp "$processors" -m "$memory" \
    -drive "file=$vm_work/disk.qcow2,if=virtio,cache=unsafe" \
    -drive "file=$vm_work/seed.iso,if=virtio,format=raw,readonly=on" \
    -netdev "user,id=n,hostfwd=tcp:127.0.0.1:$vm_port-:22" -device virtio-net-pci,netdev=n,romfile= \
    -device virtio-rng-pci -vga std -display none -serial "file:$out/serial.log" > "$out/qemu.log" 2>&1 &
  trap 'sudo pkill -f "hostfwd=tcp:127.0.0.1:$vm_port" || true' EXIT
  for _ in $(seq 90); do
    if in_vm true 2> /dev/null; then
      in_vm 'sudo cloud-init status --wait > /dev/null 2>&1 || true'
      return
    fi
    sleep 5
  done
  echo "ERROR: the virtual machine did not come up" >&2
  cat "$out/qemu.log" >&2
  tail -n 40 "$out/serial.log" >&2
  exit 1
}
