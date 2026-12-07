#!/usr/bin/env bash
# =============================================================================
# build-forense.sh — compila el núcleo forense `mddoctor` (RUST NATIVO)
# =============================================================================
#
#   SUSTITUYE a `tools/build-mddoctor.sh` (que compila el C): el forense
#   ya no es C, es un crate Rust AUTÓNOMO (`crates/forense`).
#
#   POR QUÉ UN CRATE APARTE Y NO UN MÓDULO DE `rust-core`
#   -----------------------------------------------------
# 1. IT IS AUTONOMOUS ON PURPOSE: diagnoses the daemon **WHEN THE DAEMON
# IT'S BROKEN**.  If it depended on the crate of 242 modules (160 MB) it would not be
# could neither compile on mobile nor boot when the daemon does not
# It works: it's just when it's needed.
#   2. ES DIMINUTO: MEASURED (2026-11-30) el binario `no_std` pesa ~13 KB
# (static ARM64) compared to the 43,384 B of the binary in C ⇒ there is
# Plenty of CLEARANCE for the 100 KB gate.
#   3. COMPILA SIN RAM: el crate tiene una única dependencia (`libc`) y
# `no_std`: the link asks for a few MB, not the 2.2 GB it asked for
#      `rust-core` (que MORÍA por OOM en este sandbox: 2 CPU, 3 GB sin
#      swap).
#
#   USO
#     tools/build-forense.sh                # binario nativo (host)
#     tools/build-forense.sh aarch64        # ARM64 (Android o Linux)
# tools/build-forense.sh aarch64-measured #ARM64 + measurement with detail
#
# The gate size (100 KB) is a user REQUIREMENT: if this grows,
# the script says so and fails.
# =============================================================================

set -eu
RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
CRATE="$RAIZ/crates/forense"

# -----------------------------------------------------------------------------
# LOS FLAGS
# -----------------------------------------------------------------------------
# El CI (`.github/workflows/build.yml`) compila el forense en C con ESTOS
# flags (MEASURED 2026-11-27: without them the binary weighed 57,536 B and with
# them 43,384 B, with the SAME capacities).  They replicate ONE BY ONE, each
# one with its equivalent in Rust:
#
# C RUST (here) WHY
#   -------------------------  ---------------------------------  --------------------------
# -O2 -C opt-level=2 the same level
#   -s                         -C strip=symbols                   sin tabla de símbolos
# -ffunction-sections (implicit) rustc always emits them
#   -fdata-sections            (implícito)                        ídem
#   -Wl,--gc-sections          -C link-arg=-Wl,--gc-sections      se descarta lo muerto
#   -fmerge-all-constants      (implícito)                        rustc ya funde constantes
#   -fno-ident                 (implícito)                        rustc no emite .comment
# -fno-plt (implicit) Rust code does not use PLT
#   -Wl,--as-needed            -C link-arg=-Wl,--as-needed        no carga libs sin usar
# -fno-unwind-tables -C panic=abort no C++ to unwind
#   -fno-asynchronous-unwind-  -C link-arg=-fno-asynchronous-      sin tabla de desenrollado
#     tables                     unwind-tables
# -Wl,-z,noseparate-code -C link-arg=-Wl,-z,noseparate-code without padding between segments
#
# `-C link-arg=-lc` is NOT in the C list: it is REQUIRED in Rust because
# `no_std` + `-nodefaultlibs` leaves the libc out (and without it there is no
# `malloc` ni `getaddrinfo` ni `errno`).
RUSTFLAGS_COMUN=(
  "-C opt-level=2"
  "-C strip=symbols"
  "-C panic=abort"
  "-C link-arg=-Wl,--gc-sections"
  "-C link-arg=-Wl,--as-needed"
  "-C link-arg=-fno-asynchronous-unwind-tables"
  "-C link-arg=-Wl,-z,noseparate-code"
  "-C link-arg=-lc"
)

# The gate stop (the IC checks it with 102400 B).
TOPE="${MDDOCTOR_TOPE:-102400}"

SALIDA_DIR="$RAIZ/dist"
OBJETIVO="mddoctor"
# El binario RUST sale con prefijo PROPIO: `dist/mddoctor-android-arm64`
# (and `dist/mddoctor`) are from the C binary published by the CI
# (`.github/workflows/build.yml`) => if the forensics wrote there, it would step
# the CI artifact and its `.sha256` would no longer match.
PREFIX="mddoctor-rust"

# -----------------------------------------------------------------------------
# UTILIDADES
# -----------------------------------------------------------------------------
tam() { wc -c < "$1" | tr -d ' '; }

detallar() {
  local f="$1"
  echo "  detalle del binario:"
  if command -v size >/dev/null 2>&1; then
    size "$f" 2>/dev/null | sed 's/^/    /' || true
  fi
  if command -v readelf >/dev/null 2>&1; then
    readelf -S "$f" 2>/dev/null | grep -E '\.(text|rodata|data|bss|symtab|strtab)' | sed 's/^/    /' || true
  fi
}

comprobar_gate() {
  local f="$1"
  local t
  t="$(tam "$f")"
  echo "  $f ($t B)"
  if [ "$t" -gt "$TOPE" ]; then
    echo "::error::el forense pesa $t B y el tope es $TOPE B (100 KB)" >&2
    return 1
  fi
  echo "  gate de tamaño: OK ($t B <= $TOPE B)"
}

# -----------------------------------------------------------------------------
# COMPILACIÓN
# -----------------------------------------------------------------------------
compilar_host() {
  local out="$SALIDA_DIR/$PREFIX-host"
  mkdir -p "$SALIDA_DIR"
  echo "  compilando el forense (host)…"
  ( cd "$CRATE" && RUSTFLAGS="${RUSTFLAGS_COMUN[*]}" \
      cargo build --release --offline --target x86_64-unknown-linux-gnu )
  cp "$CRATE/target/x86_64-unknown-linux-gnu/release/$OBJETIVO" "$out"
  chmod +x "$out"
  comprobar_gate "$out"
  [ "${1:-}" = "medido" ] && detallar "$out"
  echo "$out"
}

compilar_aarch64() {
  mkdir -p "$SALIDA_DIR"
  # 1) the NDK clang (it is the one used by the CI)
  local ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
  if [ -n "$ndk" ] && [ -x "$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android21-clang" ]; then
    local out="$SALIDA_DIR/$PREFIX-android-arm64"
    echo "  compilando el forense (aarch64, NDK)…"
    ( cd "$CRATE" && RUSTFLAGS="${RUSTFLAGS_COMUN[*]} -C linker=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android21-clang" \
        cargo build --release --offline --target aarch64-linux-android )
    cp "$CRATE/target/aarch64-linux-android/release/$OBJETIVO" "$out"
    chmod 755 "$out"
    comprobar_gate "$out"
    [ "${1:-}" = "medido" ] && detallar "$out"
    echo "$out"
    return 0
  fi
  # 2) rust-lld + the Rust toolchain for aarch64-linux-android (without NDK
  # no bionic - it compiles, but CANNOT be published for Android).
  if rustc --print target-list 2>/dev/null | grep -qx aarch64-linux-android; then
    local out="$SALIDA_DIR/$PREFIX-aarch64-linux-android"
    echo "  compilando el forense (aarch64-linux-android, rust-lld; SIN NDK: no publicable)…"
    if ( cd "$CRATE" && RUSTFLAGS="${RUSTFLAGS_COMUN[*]} -C linker=rust-lld -C linker-flavor=ld.lld" \
        cargo build --release --offline --target aarch64-linux-android ) 2>/tmp/forense-aarch64.log; then
      cp "$CRATE/target/aarch64-linux-android/release/$OBJETIVO" "$out"
      chmod 755 "$out"
      comprobar_gate "$out"
      [ "${1:-}" = "medido" ] && detallar "$out"
      echo "$out"
      return 0
    fi
    echo "  (no se pudo enlazar sin NDK: se necesita el clang del NDK para bionic)" >&2
    sed -n '1,12p' /tmp/forense-aarch64.log >&2 || true
  fi
  # 3) aarch64-unknown-linux-musl (static): used to MEASURE the size
  # on ARM64 without NDK.  It is a THEORETICAL (includes the libc inside).
  if rustc --print target-list 2>/dev/null | grep -qx aarch64-unknown-linux-musl; then
    local out="$SALIDA_DIR/$PREFIX-aarch64-musl"
    echo "  compilando el forense (aarch64-unknown-linux-musl, estático: TEÓRICO)…"
    ( cd "$CRATE" && RUSTFLAGS="${RUSTFLAGS_COMUN[*]} -C linker=rust-lld -C linker-flavor=ld.lld" \
        cargo build --release --offline --target aarch64-unknown-linux-musl )
    cp "$CRATE/target/aarch64-unknown-linux-musl/release/$OBJETIVO" "$out"
    chmod 755 "$out"
    comprobar_gate "$out"
    [ "${1:-}" = "medido" ] && detallar "$out"
    echo "$out"
    return 0
  fi
  echo "build-forense: no hay NDK ni target aarch64" >&2
  return 1
}

case "${1:-host}" in
  aarch64|arm64|android) compilar_aarch64 "${2:-}" ;;
  *)                     compilar_host "${2:-}" ;;
esac
