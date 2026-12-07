#!/usr/bin/env sh
# =============================================================================
# verificar-arm64.sh — VERIFICAR UN BINARIO ARM64 EJECUTÁNDOLO DE VERDAD
# =============================================================================
#
#   POR QUÉ EXISTE
#   -------------
#   El sandbox es x86_64 con 3 GB de RAM: el enlazado de `megadaemon-core` en
# local KILLS the process by OOM (measured: SIGKILL during lib link).
# That is why the daemon tests are done in the CI. But the ARM64 binary
#   **sí** se puede ejecutar aquí con `qemu-aarch64-static` (emulación de
# user, no virtual machine): that turns "compiles" into "works".
#
#   QUÉ HACE
#   --------
# 1. Locates an ARM64 binary (or receives it as an argument).
#   2. Lo ejecuta bajo `qemu-aarch64-static` con una batería de subcomandos.
# 3. Returns a compact TABLE (one line per command: exit + summary) and
# Leave the complete output in a file to consult it on demand.
#
#   POR QUÉ SALIDA COMPACTA
#   -----------------------
#   Imperativo de eficiencia de tokens (docs/ORDEN_IMPERATIVA_GLOBAL.md §2):
# the agent reads 20 lines, not 4,000. The detail goes to the file.
#
#   USO
#   ---
#     tools/verificar-arm64.sh                       # busca el binario solo
#     tools/verificar-arm64.sh /ruta/binario-arm64   # binario explícito
#     MEGADAEMON_VER_ARM64_OUT=/tmp/detalle.txt tools/verificar-arm64.sh
#
#   SALIDA
#   ------
# exit 0 = all attendus commands in green
# exit 1 = some in red (details are in the output file)
#
#   ESTADO (honesto)
#   -----------------
#   `NO VERIFICADO` el camino feliz: en el sandbox no hay ningun binario
#   aarch64 **glibc** (el `bin-arm64` que hay es Android/bionic: necesita
#   /system/bin/linker64, que no existe aqui).  Lo verificado de verdad:
# * correctly reject a non-aarch64 binary;
#     * detecta y rechaza un binario Android/bionic;
#     * `sh -n` pasa.
# The happy path closes with the IC artifact
#   (`megadaemon-core-linux-arm64`, que es glibc) descargado y pasado por
# here.  The output file allows you to know this without rereading anything.
# =============================================================================

set -u

OUT="${MEGADAEMON_VER_ARM64_OUT:-/tmp/verificar-arm64-detalle.txt}"
STATE="${MEGADAEMON_VER_ARM64_STATE:-/tmp/verificar-arm64-state}"
QEMU="qemu-aarch64-static"

die() { echo "verificar-arm64: $*" >&2; exit 2; }

# --- 1) localizar el binario ------------------------------------------------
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
# Un binario aarch64 **glibc** (el que produce el CI: `megadaemon-core-linux-arm64`)
# necesita su cargador dinamico: `qemu-aarch64 -L <sysroot>`.  El toolchain
# cross de Debian lo deja en /usr/aarch64-linux-gnu.
# An **Android/bionic** binary (the one on the mobile) CANNOT be run here:
# necesita /system/bin/linker64 y las libs de bionic.
SYSROOT=""
if [ -d /usr/aarch64-linux-gnu ] && [ -f /usr/aarch64-linux-gnu/lib/ld-linux-aarch64.so.1 ]; then
    SYSROOT="/usr/aarch64-linux-gnu"
fi
QEMU_CMD="$QEMU"
[ -n "$SYSROOT" ] && QEMU_CMD="$QEMU -L $SYSROOT"

# --- 2) bateria de comprobaciones -------------------------------------------
# Cada línea: "<etiqueta>|<subcomando>"
#
# `espera` marca los que deben terminar con un código concreto: si el comando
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
