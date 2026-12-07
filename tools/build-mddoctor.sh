#!/usr/bin/env sh
# =============================================================================
# build-mddoctor.sh — compiles the `mddoctor` forensic core (C)
# =============================================================================
#
# WHY A BINARY IN C AND NOT A RUST MODULE
#   -------------------------------------------
#   1. COMPILA SIEMPRE: `gcc -O2` tarda menos de un segundo y usa ~10 MB de
# RAM.  In this sandbox (2 CPU, 3 GB without swap) the linked crate
# 160 MB Rust DIES by OOM (SIGKILL measured).  A diagnosis has
# that can be built where there is no RAM.
#   2. ES DIMINUTO: ~26 KB.  Se sube al móvil con un `cat` y arranca en
# any Android/Termux, with or without root.
# 3. IT DOES NOT DEPEND ON MEGADAEMON: it just has to work when the
# daemon is broken, which is when it's needed.
#
#   USO
#     tools/build-mddoctor.sh              # binario nativo (host)
#     tools/build-mddoctor.sh aarch64      # ARM64 (Android o Linux)
#
# For Android/ARM64 use the NDK clang if available; if not, the gcc cross.
# =============================================================================

set -eu
RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

# SIZE FLAGS (MEASURED 2026-11-27): the binary WITHOUT these flags weighs
# 57.536 B y CON ellos 43.384 B (-25%), con las MISMAS capacidades y SIN
# perder rapidez ni robustez.
# -O2 + LTO + --gc-sections : unused code is not generated
# -fmerge-all-constants – a single copy of each repeated string
# -fno-plt: no PLT springboards (lighter boot)
# -fno-asynchronous-unwind-tables: no unwind table (no C++
#                                    que desenrollar: es C puro)
#   -s + objcopy               : sin tabla de simbolos ni .comment
# The code also has the attributes MD_HOT (O3) and MD_COLD (Os) for
# function: SPEED on the critical path (sha256, HTTP) and SIZE on the
# bulky, run-once, I/O-dependent functions.
# MEASURED: in the hot bench the differences between -O2/-Os/mixed fall
# WITHIN the noise of the sandbox, so you choose the one that gains the most size
# without touching the speed.  The protective stack (robustness), the
# comprobaciones de rango y el enlazado dinamico (el estatico pesa 762 KB:
# 13x more and with the SAME RAM).
OPT="-O2 -s -flto -ffunction-sections -fdata-sections -Wl,--gc-sections"
OPT="$OPT -fmerge-all-constants -fno-ident -fno-plt -Wl,--as-needed"
OPT="$OPT -fno-unwind-tables -fno-asynchronous-unwind-tables"
# -z noseparate-code: el enlazador pone .text y .rodata en segmentos de
# different pages and leaves ~8 KB of FILLER in between (MEASURED: 51,576 B
# with, 43,384 B without).  It is transferred here and NOT in the main daemon, which is
# a network daemon: W^X protects against code injection, and this
# binary is a local tool that already runs as root.
OPT="$OPT -Wl,-z,noseparate-code"

recortar() {
    # Remove .comment and .note.gnu.build-id: they are noise for the phone.
    command -v objcopy >/dev/null 2>&1 || return 0
    objcopy --remove-section=.comment --remove-section=.note.gnu.build-id "$1" 2>/dev/null || true
}
SRC="$RAIZ/tools/mddoctor.c"
DEST="${1:-}"

[ -f "$SRC" ] || { echo "build-mddoctor: no existe $SRC" >&2; exit 1; }

compilar_host() {
    cc="${CC:-gcc}"
    command -v "$cc" >/dev/null 2>&1 || { echo "build-mddoctor: falta $cc" >&2; exit 1; }
    out="$RAIZ/tools/mddoctor"
    "$cc" $OPT -Wall -o "$out" "$SRC"
    recortar "$out"
    chmod +x "$out"
    echo "  $out ($(wc -c < "$out") B)"
}

compilar_aarch64() {
    out="$RAIZ/tools/mddoctor-arm64"
    # 1) NDK clang (it is the one used by the CI)
    ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
    if [ -n "$ndk" ] && [ -x "$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android21-clang" ]; then
        "$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android21-clang" \
            $OPT -Wall -o "$out" "$SRC"
        recortar "$out"
        chmod +x "$out"
        echo "  $out ($(wc -c < "$out") B, NDK)"
        return 0
    fi
    # 2) gcc cross de Debian
    if command -v aarch64-linux-gnu-gcc >/dev/null 2>&1; then
        aarch64-linux-gnu-gcc $OPT -Wall -static -o "$out" "$SRC"
        recortar "$out"
        chmod +x "$out"
        echo "  $out ($(wc -c < "$out") B, gcc cross)"
        return 0
    fi
    echo "build-mddoctor: no hay NDK ni aarch64-linux-gnu-gcc" >&2
    return 1
}

case "${DEST:-host}" in
    aarch64|arm64) compilar_aarch64 ;;
    *)             compilar_host ;;
esac
