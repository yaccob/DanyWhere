#!/usr/bin/env bash
# Builds what run-in-vm.sh plays into a folder: the check (check.rs) with the keyboard library DanyWhere pins
# (check-before) and with handy-keys-watchman.patch on top (check-after), and the patched library's own tests, which it
# also runs here, as far as they need no keyboard.
#
#   build-library-checks.sh <folder for the programs>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
programs=$(cd "$1" && pwd)
work=$(mktemp -d)

bash "$here/patched-library.sh" "$work/handy-keys"
cd "$work/handy-keys"
# The library keeps no lockfile; this one is what the check was built with first.
cp "$here/Cargo.lock" .
cp "$here/check.rs" examples/

git apply --reverse "$here/handy-keys-watchman.patch"
cargo build --locked --example check
cp "${CARGO_TARGET_DIR:-target}/debug/examples/check" "$programs/check-before"

git apply "$here/handy-keys-watchman.patch"
RUSTFLAGS="--cfg watchman" cargo build --locked --example check
cp "${CARGO_TARGET_DIR:-target}/debug/examples/check" "$programs/check-after"

cargo test --locked --lib
# The program of a test, as cargo names it.
program_of() {
  cargo test --locked "$@" --no-run --message-format=json \
    | jq -r 'select(.executable != null) | .executable' | tail -n 1
}
cp "$(program_of --lib)" "$programs/library-tests"
for tests in linux_sluice synthetic_input; do
  cp "$(program_of --test "$tests")" "$programs/$tests"
done
