#!/usr/bin/env bash
# decomp-ghidra-pclntab.sh — 4th engine: Ghidra headless with BODY
# forced function from the pclntab (see docs/RE_FUNCIONES_IRRECONSTRUIBLES.md).
#
# El camino de decompilacion de `ImportGoRetoolSymbols.java` usa `f.getBody()`
# (the extension that Ghidra GUESSES); for the 103 functions that fail that
# divination is wrong (Ghidra claimed a body 6.54x larger than the real one)
# and the decompiler dies with "Cannot properly adjust input varnodes".
# Este script usa `DecompileCuerpoPclntab.java`, que fuerza el cuerpo a
# [va, va+size) with size = next VA - VA of the pclntab.
#
# uso: decomp-ghidra-pclntab.sh <lista.tsv> <outDir> <report.tsv>
set -u
LISTA="${1:-/workspace/agy-re/tools-out/anchors_md/lista_103_pclntab.tsv}"
OUT="${2:-/workspace/agy-re/tools-out/anchors_md/ghidra_pclntab_103}"
REPORT="${3:-/workspace/agy-re/tools-out/anchors_md/ghidra_pclntab_103/_decompile_report.tsv}"

export JAVA_HOME=/workspace/agy-re/tools-out/jdk-21.0.13.1+2-jre
export PATH="$JAVA_HOME/bin:$PATH"
export MAXMEM=1600M          # MEASURED: el import anterior murio por OOM
GH=/workspace/agy-re/tools-out/ghidra_11.2.1_PUBLIC
PROJ=/workspace/agy-re/tools-out/gh2/proj
SCRIPTS=/workspace/md-re-productos/tools/regenerar-go/ghidra

mkdir -p "$OUT"
echo "[ghidra-pclntab] $(date -u +%T) lista=$LISTA out=$OUT"

# 1 single thread and bounded heap: NEVER 2 JVMs in this 2 CPU / 3 GB sandbox.
timeout 5400 "$GH/support/analyzeHeadless" "$PROJ" Go \
  -process liblanguage_server.so \
  -noanalysis -max-cpu 1 -readOnly \
  -scriptPath "$SCRIPTS" \
  -postScript DecompileCuerpoPclntab.java "$LISTA" "$OUT" "$REPORT" 300 \
  2>&1 | tail -40
rc=${PIPESTATUS[0]}
echo "[ghidra-pclntab] fin rc=$rc $(date -u +%T)"
echo "--- resumen del informe ---"
if [ -f "$REPORT" ]; then
    awk -F'\t' 'NR>1 {n++; if ($6=="true") ok++} END {printf "  funciones=%d ok=%d fallo=%d\n", n, ok, n-ok}' "$REPORT"
    grep -c 'dec_ok' "$REPORT" >/dev/null 2>&1
    echo "  .c generados: $(find "$OUT" -name '*.c' -size +0c | wc -l)"
fi
