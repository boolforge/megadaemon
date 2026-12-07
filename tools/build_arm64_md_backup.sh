#!/bin/sh
# Compila el binario `md-backup` para ARM64 (Android) con el NDK r26c.
#
# USA EL CRATE DELGADO (`rust-core/md-backup-crate`), que compila **los mismos
# source files** from the backup engine but without the 200+ daemon modules.
#
# WHY (measured 2026-11-22 on this 3 GB sandbox): Build the crate
# integer for ARM64 asked for ~2.2 GB from rustc ⇒ the OOM killer killed it (6
# SIGKILL). With the slim crate the peak is ~400 MB.
#
# The profile knobs are those of the CI (`.github/workflows/build.yml`).
set -eu

NDK=/workspace/ndk/android-ndk-r26c
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$BIN/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$BIN/aarch64-linux-android26-clang"
export AR_aarch64_linux_android="$BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$BIN/llvm-ranlib"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/workspace/md-target-bk2}"

cd "$(dirname "$0")/../rust-core/md-backup-crate"
exec cargo build --release --target aarch64-linux-android --bin md-backup "$@"
