#!/usr/bin/env bash
# Compiles DanyWhere's Rust code for Windows on Linux, with `cargo check` or
# `cargo clippy` in cargo-xwin's environment, so that a mistake in code under
# cfg(windows) shows before GitHub's Windows build. It compiles; it runs
# nothing, so it is no test.
#
#   scripts/check-windows/check.sh check  -p danywhere-platform --all-targets
#   scripts/check-windows/check.sh clippy -p danywhere --all-targets -- -D warnings
#   scripts/check-windows/check.sh check  --target aarch64-pc-windows-msvc -p danywhere-core
#
# The first word is `check` or `clippy`; everything after it goes to cargo as
# it is. Without --target it compiles for x86_64-pc-windows-msvc, as the
# releases do. It runs in src-tauri/ and keeps its build in a folder of its own,
# $DANYWHERE_WINDOWS_TARGET_DIR or src-tauri/target/check-windows, so that the
# Linux build isn't rebuilt. Install its tools once with
# scripts/check-windows/setup.sh. The last line is always
#   == Windows: compiled, not tested: exit <code>
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=pins.sh
. "$here/pins.sh"

finish() {
  echo "== Windows: compiled, not tested: exit $1"
  exit "$1"
}

if [ $# -eq 0 ] || [ "$1" = -h ] || [ "$1" = --help ]; then
  sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
  if [ $# -eq 0 ]; then finish 2; fi
  finish 0
fi

command="$1"
shift
case "$command" in
  check | clippy) ;;
  test | nextest | bench | run | build | rustc | doc)
    echo "cargo $command is refused: this script only compiles for Windows on Linux and can run nothing, so a pass here would say nothing about whether the code works on Windows; use check or clippy." >&2
    finish 2
    ;;
  *)
    echo "check.sh: the first word is check or clippy, not '$command'" >&2
    finish 2
    ;;
esac

home="$(check_windows_home)"
if [ ! -x "$home/bin/cargo-xwin" ] || [ ! -f "$home/.done-llvm-$LLVM_VERSION" ] ||
  [ ! -f "$home/.done-ninja-$NINJA_VERSION" ] ||
  [ ! -f "$home/.done-msvc-$XWIN_VERSION-$XWIN_SDK_VERSION-$XWIN_CRT_VERSION" ] ||
  [ ! -f "$home/xwin/xwin/DONE" ]; then
  echo "check.sh: the tools aren't installed in $home, or not in the pinned versions; run scripts/check-windows/setup.sh first" >&2
  finish 2
fi

target=""
previous=""
for arg in "$@"; do
  case "$arg" in
    --) break ;;
    --target=*) target="${arg#--target=}" ;;
  esac
  if [ "$previous" = --target ]; then target="$arg"; fi
  previous="$arg"
done
target_args=()
if [ -z "$target" ]; then
  target=x86_64-pc-windows-msvc
  target_args=(--target "$target")
fi
case "$target" in
  x86_64-pc-windows-msvc | aarch64-pc-windows-msvc) ;;
  *)
    echo "check.sh: the target is x86_64-pc-windows-msvc or aarch64-pc-windows-msvc, not '$target'" >&2
    finish 2
    ;;
esac

src_tauri="$(cd "$here/../../src-tauri" && pwd)"
cd "$src_tauri" || finish 2
export_xwin_env "$home"
export PATH="$home/llvm/bin:$home/bin:$PATH"
# The Linux build's settings for the C compiler don't apply to Windows.
unset CC CXX AR CFLAGS CXXFLAGS
# cargo-xwin's environment for the target: clang-cl, the CRT's and the SDK's
# headers, the CMake toolchain file. Its rustflags for the target are only
# the linker's, and nothing is linked for Windows here; left in, cargo hands
# them to the build scripts, and one that runs `cargo metadata` (ferrous-opencc,
# through cbindgen) gives them to the host's rustc, which fails.
env_lines="$("$home/bin/cargo-xwin" xwin env --target "$target")" || finish $?
eval "$env_lines"
target_var="$(echo "$target" | tr '[:lower:]-' '[:upper:]_')"
unset "CARGO_TARGET_${target_var}_RUSTFLAGS" "CARGO_TARGET_${target_var}_RUNNER"
if [ "$target" = aarch64-pc-windows-msvc ]; then
  # ring compiles for Windows on ARM with clang's GNU driver, not clang-cl,
  # and that driver doesn't know clang-cl's /imsvc. Both drivers read the
  # headers' folders from INCLUDE for an MSVC target, separated by ";" on
  # Linux too, so they go there.
  t="${target//-/_}"
  include=""
  for name in "CFLAGS_$t" "CXXFLAGS_$t"; do
    read -ra words <<< "${!name:-}"
    rest=()
    i=0
    while [ "$i" -lt "${#words[@]}" ]; do
      if [ "${words[i]}" = /imsvc ] && [ $((i + 1)) -lt "${#words[@]}" ]; then
        dir="${words[i + 1]}"
        case ";$include;" in *";$dir;"*) ;; *) include="${include:+$include;}$dir" ;; esac
        i=$((i + 2))
      else
        rest+=("${words[i]}")
        i=$((i + 1))
      fi
    done
    export "$name=${rest[*]}"
  done
  export INCLUDE="$include"
fi
export CARGO_TARGET_DIR="${DANYWHERE_WINDOWS_TARGET_DIR:-$src_tauri/target/check-windows}"

cargo "$command" "${target_args[@]}" "$@"
finish $?
