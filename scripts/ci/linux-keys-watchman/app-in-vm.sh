#!/usr/bin/env bash
# Plays app-keys.py in a virtual machine (vm.sh) with a graphical session: the released package, and the same with the
# program built with the patched keyboard library in its place.
#
#   MODEL_FILE=… MODEL_ID=… app-in-vm.sh <package.deb> <patched program> <folder with the model and jfk.wav> \
#     <out folder> <pattern of the runs' names>
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/ci/linux-keys-watchman/vm.sh
. "$here/vm.sh"
package=$1 program=$2 speech=$3 pattern=$5
mkdir -p "$4"
out=$(realpath "$4")

start_vm "$out" 4 8192 16
in_vm 'mkdir -p kit'
into_vm "$here/app-keys.py" "$here/app-install.sh" "$speech/$MODEL_FILE" "$speech/jfk.wav" kit/
into_vm "$package" kit/danywhere.deb
into_vm "$program" kit/danywhere-watchman
if ! in_vm 'sudo bash kit/app-install.sh > kit/install.log 2>&1'; then
  in_vm 'cat kit/install.log' > "$out/install.log"
  tail -n 40 "$out/install.log" >&2
  exit 1
fi

code=0
# Ended before the job's own limit, so that the results are fetched all the same.
in_vm "sudo timeout --kill-after=30 9600 env MEASURE_MODEL=/home/tester/kit/$MODEL_FILE MEASURE_MODEL_ID=$MODEL_ID \
  MEASURE_WAV=/home/tester/kit/jfk.wav MEASURE_RELEASED=/home/tester/kit/danywhere-released \
  MEASURE_WATCHMAN=/home/tester/kit/danywhere-watchman \
  python3 kit/app-keys.py kit/out --only '$pattern'" 2>&1 | tee "$out/measure.log" || code=$?
# The logs and the results.
in_vm 'sudo chown -R tester: kit/out; tar -C kit -cz out install.log system.txt' | tar -xz -C "$out" || code=1
exit "$code"
