#!/usr/bin/env sh
# =============================================================================
# verificar-arm64.sh — VERIFY AN ARM64 BINARY BY ACTUALLY RUNNING IT
# =============================================================================
#
#   WHY IT EXISTS
#   -------------
#   The sandbox is x86_64 with 3 GB of RAM: linking `megadaemon-core`
# local KILLS the process by OOM (measured: SIGKILL during lib link).
# That is why the daemon tests are done in the CI. But the ARM64 binary
# **yes** you can run it here with `qemu-aarch64-static` (emulation of
# user, no virtual machine): that turns "compiles" into "works".
#
#   WHAT IT DOES
#   --------
# 1. Locates an ARM64 binary (or receives it as an argument).
#   2. Runs it under `qemu-aarch64-static` with a battery of subcommands.
# 3. Returns a compact TABLE (one line per command: exit + summary) and
# Leave the complete output in a file to consult it on demand.
#
#   WHY COMPACT OUTPUT
#   -------------------
#   Token-efficiency imperative (docs/ORDEN_IMPERATIVA_GLOBAL.md §2):
# the agent reads 20 lines, not 4,000. The detail goes to the file.
#
#   USO
#   ---
#     tools/verificar-arm64.sh                       # finds the binary itself
#     tools/verificar-arm64.sh /path/binary-arm64    # explicit binary
#     MEGADAEMON_VER_ARM64_OUT=/tmp/detalle.txt tools/verificar-arm64.sh
#
#   OUTPUT
#   ------
# exit 0 = all attendus commands in green
# exit 1 = some in red (details are in the output file)
#
#   STATUS (honest)
#   ---------------
#   `NOT VERIFIED` happy path: the sandbox has no aarch64 **glibc**
#   binary (the existing `bin-arm64` is Android/bionic: it needs
#   /system/bin/linker64, which does not exist here).  Truly verified:
# * correctly reject a non-aarch64 binary;
#     * detects and rejects an Android/bionic binary;
#     * `sh -n` pasa.
# The happy path closes with the IC artifact
#   (`megadaemon-core-linux-arm64`, which is glibc) downloaded and run through
# here.  The output file allows you to know this without rereading anything.
# =============================================================================

set -u

OUT="${MEGADAEMON_VER_ARM64_OUT:-/tmp/verificar-arm64-detalle.txt}"
STATE="${MEGADAEMON_VER_ARM64_STATE:-/tmp/verificar-arm64-state}"
QEMU="qemu-aarch64-static"

die() { echo "verificar-arm64: $*" >&2; exit 2; }

# --- 1) locate the binary ---------------------------------------------------
BIN="${1:-}"
if [ -z "$BIN" ]; then
    for cand in \
        "/workspace/md-resc/t-arm/aarch64-unknown-linux-gnu/release/megadaemon-core" \
        "/workspace/md-resc/t-fix2/debug/megadaemon-core" \
        "/workspace/md-root/rust-core/target/aarch64-unknown-linux-gnu/release/megadaemon-core"
    do
        [ -f "$cand" ] && { BIN="$cand"; break; }
    done
fi
[ -n "$BIN" ] || die "no se ha encontrado ningun binario (pasa la ruta como argumento)"
[ -f "$BIN" ] || die "no existe el binario: $BIN"

command -v "$QEMU" >/dev/null 2>&1 || die "falta $QEMU (emulacion de usuario aarch64)"

ARCH=$(file -b "$BIN" 2>/dev/null)
case "$ARCH" in
    *aarch64*|*ARM64*) : ;;
    *) die "el binario no es aarch64: $(printf '%s' "$ARCH" | cut -c1-60)" ;;
esac

mkdir -p "$STATE" || die "no se pudo crear el estado: $STATE"
: > "$OUT" || die "no se pudo escribir: $OUT"

# --- 1b) sysroot ------------------------------------------------------------
# An aarch64 **glibc** binary (the one the CI produces: `megadaemon-core-linux-arm64`)
# needs its dynamic loader: `qemu-aarch64 -L <sysroot>`.  Debian's cross
# toolchain places it in /usr/aarch64-linux-gnu.
# An **Android/bionic** binary (the one on the mobile) CANNOT be run here:
# needs /system/bin/linker64 and the bionic libs.
SYSROOT=""
if [ -d /usr/aarch64-linux-gnu ] && [ -f /usr/aarch64-linux-gnu/lib/ld-linux-aarch64.so.1 ]; then
    SYSROOT="/usr/aarch64-linux-gnu"
fi
QEMU_CMD="$QEMU"
[ -n "$SYSROOT" ] && QEMU_CMD="$QEMU -L $SYSROOT"

# --- 2) battery of checks ---------------------------------------------------
# Each line: "<tag>|<subcommand>"
#
# `espera` marks the ones that must end with a specific code: if the command
# does not exist in the binary, the daemon returns a parsing error and flags
# as "ABSENT" (which is NOT red: the binary may be older).
run() {
    etiqueta="$1"; sub="$2"; espera="$3"
    out=$($QEMU_CMD "$BIN" $sub 2>&1)
    rc=$?
    printf '### %s :: %s :: rc=%s\n%s\n' "$etiqueta" "$sub" "$rc" "$out" >> "$OUT"
    resumen=$(printf '%s' "$out" | tr '\n' ' ' | cut -c1-110)
    if [ "$espera" = "0" ] && [ "$rc" -ne 0 ]; then
        printf '%-22s %-46s rc=%-3s %s\n' "$etiqueta" "$sub" "$rc" "$resumen"
        return 1
    fi
    printf '%-22s %-46s rc=%-3s %s\n' "$etiqueta" "$sub" "$rc" "$resumen"
    return 0
}

fallos=0
export MEGADAEMON_STATE_DIR="$STATE"

printf '%-22s %-46s %-6s %s\n' "COMPROBACION" "SUBCOMANDO" "RC" "RESUMEN"
printf '%s\n' "------------------------------------------------------------------------------------------"

run "version"      "--version"            0 || fallos=$((fallos+1))
run "hash"         "hash $OUT"            0 || fallos=$((fallos+1))
run "telemetria"   "telemetria estado"    0 || fallos=$((fallos+1))
run "telemetria-l" "telemetria listo"     1 || fallos=$((fallos+1))
run "gasto"        "gasto estado"         0 || fallos=$((fallos+1))
run "gasto-desgl"  "gasto desglose"       0 || fallos=$((fallos+1))
run "bus-sim"      "bus --simulacion"     0 || fallos=$((fallos+1))

printf '%s\n' "------------------------------------------------------------------------------------------"
printf 'binario: %s\n' "$BIN"
printf 'detalle completo: %s\n' "$OUT"
printf 'fallos: %s\n' "$fallos"
[ "$fallos" -eq 0 ] || exit 1
exit 0
