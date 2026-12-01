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
#   1. ESTÁ AUTÓNOMO A PROPÓSITO: diagnostica al daemon **CUANDO EL DAEMON
#      ESTÁ ROTO**.  Si dependiera del crate de 242 módulos (160 MB) no se
#      podría ni compilar en el móvil ni arrancar cuando el daemon no
#      funciona: que es justo cuando hace falta.
#   2. ES DIMINUTO: MEASURED (2026-11-30) el binario `no_std` pesa ~13 KB
#      (ARM64 estático) frente a los 43.384 B del binario en C ⇒ hay
#      HOLGURA de sobra para el gate de 100 KB.
#   3. COMPILA SIN RAM: el crate tiene una única dependencia (`libc`) y
#      `no_std`: el enlazado pide unos pocos MB, no los 2,2 GB que pedía
#      `rust-core` (que MORÍA por OOM en este sandbox: 2 CPU, 3 GB sin
#      swap).
#
#   USO
#     tools/build-forense.sh                # binario nativo (host)
#     tools/build-forense.sh aarch64        # ARM64 (Android o Linux)
#     tools/build-forense.sh aarch64-medido # ARM64 + medición con detalle
#
#   El gate de tamaño (100 KB) es un REQUISITO del usuario: si esto crece,
#   el script lo dice y falla.
# =============================================================================

set -eu
RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
CRATE="$RAIZ/crates/forense"

# -----------------------------------------------------------------------------
# LOS FLAGS
# -----------------------------------------------------------------------------
# El CI (`.github/workflows/build.yml`) compila el forense en C con ESTOS
# flags (MEASURED 2026-11-27: sin ellos el binario pesaba 57.536 B y con
# ellos 43.384 B, con las MISMAS capacidades).  Se replican UNO A UNO, cada
# uno con su equivalente en Rust:
#
#   C                          RUST (aquí)                        POR QUÉ
#   -------------------------  ---------------------------------  --------------------------
#   -O2                        -C opt-level=2                     el mismo nivel
#   -s                         -C strip=symbols                   sin tabla de símbolos
#   -ffunction-sections        (implícito)                        rustc las emite siempre
#   -fdata-sections            (implícito)                        ídem
#   -Wl,--gc-sections          -C link-arg=-Wl,--gc-sections      se descarta lo muerto
#   -fmerge-all-constants      (implícito)                        rustc ya funde constantes
#   -fno-ident                 (implícito)                        rustc no emite .comment
#   -fno-plt                   (implícito)                        el código Rust no usa PLT
#   -Wl,--as-needed            -C link-arg=-Wl,--as-needed        no carga libs sin usar
#   -fno-unwind-tables         -C panic=abort                     no hay C++ que desenrollar
#   -fno-asynchronous-unwind-  -C link-arg=-fno-asynchronous-      sin tabla de desenrollado
#     tables                     unwind-tables
#   -Wl,-z,noseparate-code    -C link-arg=-Wl,-z,noseparate-code  sin relleno entre segmentos
#
# `-C link-arg=-lc` NO está en la lista del C: es NECESARIO en Rust porque
# `no_std` + `-nodefaultlibs` deja la libc fuera (y sin ella no hay ni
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

# El tope del gate (el CI lo comprueba con 102400 B).
TOPE="${MDDOCTOR_TOPE:-102400}"

SALIDA_DIR="$RAIZ/dist"
OBJETIVO="mddoctor"
# El binario RUST sale con prefijo PROPIO: `dist/mddoctor-android-arm64`
# (y `dist/mddoctor`) son del binario en C que publica el CI
# (`.github/workflows/build.yml`) => si el forense escribiera ahí, pisaría
# el artefacto del CI y su `.sha256` dejaría de cuadrar.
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
  # 1) el clang del NDK (es el que usa el CI)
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
  # 2) rust-lld + la toolchain de Rust para aarch64-linux-android (sin NDK
  #    no hay bionic: se compila, pero NO se puede publicar para Android).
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
  # 3) aarch64-unknown-linux-musl (estático): sirve para MEDIR el tamaño
  #    en ARM64 sin NDK.  Es un TEORICO (incluye la libc dentro).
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
