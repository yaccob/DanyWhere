# The versions scripts/check-windows/setup.sh installs and check.sh uses.
# Sourced by both; change a version here and its checksum together.
# shellcheck shell=bash

WINDOWS_TARGETS="x86_64-pc-windows-msvc aarch64-pc-windows-msvc"

LLVM_VERSION=23.1.8
LLVM_ASSET_X64=LLVM-23.1.8-Linux-X64.tar.zst
LLVM_SHA256_X64=d14d3b1a4aa77813d489e79ea27c9dd8f9d560f6be416ece307dffaf8e3a4c0b
LLVM_ASSET_ARM64=LLVM-23.1.8-Linux-ARM64.tar.zst
LLVM_SHA256_ARM64=788ba56506544d98bb5a29e59ac1c80055d879faeb5b1c6c74c199a39ad68f38

CARGO_XWIN_VERSION=0.25.0
CARGO_XWIN_ASSET_X64=cargo-xwin-v0.25.0.x86_64-unknown-linux-musl.tar.gz
CARGO_XWIN_SHA256_X64=0f09f9df77889309550cf868f38172b3adc103f6509078c1130c145fc3016a85
CARGO_XWIN_ASSET_ARM64=cargo-xwin-v0.25.0.aarch64-unknown-linux-musl.tar.gz
CARGO_XWIN_SHA256_ARM64=879a31f9ca6b6384a2ceb5f041265487d1e26bf73beb482e9b756ff52a8fe706

NINJA_VERSION=1.13.2
NINJA_ASSET_X64=ninja-linux.zip
NINJA_SHA256_X64=5749cbc4e668273514150a80e387a957f933c6ed3f5f11e03fb30955e2bbead6
NINJA_ASSET_ARM64=ninja-linux-aarch64.zip
NINJA_SHA256_ARM64=fd2cacc8050a7f12a16a2e48f9e06fca5c14fc4c2bee2babb67b58be17a607fc

# Microsoft's files as cargo-xwin fetches them: Visual Studio 17's manifest,
# with the SDK and the CRT named so that a later manifest changes nothing.
XWIN_VERSION=17
XWIN_SDK_VERSION=10.0.26100
XWIN_CRT_VERSION=14.44.17.14
MICROSOFT_LICENSE_URL=https://go.microsoft.com/fwlink/?LinkId=2086102

check_windows_home() {
  echo "${DANYWHERE_CHECK_WINDOWS_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/danywhere-check-windows}"
}

# export_xwin_env <home>: what cargo-xwin is to fetch and where it keeps it.
export_xwin_env() {
  export XWIN_CACHE_DIR="$1/xwin"
  export XWIN_VERSION XWIN_SDK_VERSION XWIN_CRT_VERSION
  export XWIN_ARCH="x86_64,aarch64"
  export XWIN_CROSS_COMPILER=clang-cl
}
