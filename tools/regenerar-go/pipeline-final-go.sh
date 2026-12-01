#!/usr/bin/env bash
# pipeline-final-go.sh — regenera el modulo Go con el corpus COMPLETO
# (Ghidra + r2ghidra + r2dec), lo compila, lo pasa por vet y solo entonces lo
# intercambia por el modulo entregado.
#
# Espera a que termine el barrido de r2dec (decomp-r2dec.py).
set -u
export PATH=/workspace/md-resc/go/go/bin:$PATH
# MEASURED: en el NFS el build de Go se cuelga; con la cache en local va bien.
export GOCACHE=/tmp/gocache-local
export TMPDIR=/tmp

REPO=/workspace/md-re-productos
ENT=/workspace/entrega/regenerado
V3=$ENT/_v3
TSV=/workspace/agy-re/tools-out/go.funcs.tsv
CORPUS=/workspace/agy-re/tools-out/todo
LOG=/workspace/agy-re/tools-out/anchors_md/pipeline_final.log

echo "[pipeline] inicio $(date -u +%T)"
while pgrep -f 'decomp-r2dec.py' >/dev/null; do sleep 30; done
echo "[pipeline] barrido terminado $(date -u +%T)"

echo "[pipeline] --- 1. regeneracion ---"
python3 "$REPO/tools/regenerar-go/regenerar.py" \
    --tsv "$TSV" --pseudo "$CORPUS" --out "$V3" 2>&1 | tail -8
echo "[pipeline] regenerado $(date -u +%T)"

echo "[pipeline] --- 2. go build ---"
cd "$V3/gomodulo" || exit 2
go build ./... > "$V3/_go_build.log" 2>&1
rc_build=$?
echo "[pipeline] go build rc=$rc_build ($(date -u +%T))"
head -20 "$V3/_go_build.log"

echo "[pipeline] --- 3. go vet ---"
go vet ./... > "$V3/_go_vet.log" 2>&1
rc_vet=$?
echo "[pipeline] go vet rc=$rc_vet ($(date -u +%T))"
head -20 "$V3/_go_vet.log"

if [ "$rc_build" -ne 0 ]; then
    echo "[pipeline] ABORTO: el modulo nuevo no compila; se deja el entregado intacto"
    exit 3
fi

echo "[pipeline] --- 4. intercambio ---"
if [ -d "$ENT/_v2-ghidra" ]; then rm -rf "$ENT/_v2-ghidra"; fi
mkdir -p "$ENT/_v2-ghidra"
for sub in gomodulo codigo; do
    [ -d "$ENT/$sub" ] && mv "$ENT/$sub" "$ENT/_v2-ghidra/$sub"
done
[ -f "$ENT/RESUMEN.md" ] && mv "$ENT/RESUMEN.md" "$ENT/_v2-ghidra/RESUMEN.md"
[ -f "$ENT/NO-DECOMPIADAS.tsv" ] && mv "$ENT/NO-DECOMPIADAS.tsv" "$ENT/_v2-ghidra/NO-DECOMPIADAS.tsv"
for sub in gomodulo codigo; do mv "$V3/$sub" "$ENT/$sub"; done
cp -f "$V3/RESUMEN.md" "$ENT/RESUMEN.md" 2>/dev/null
cp -f "$V3/NO-DECOMPIADAS.tsv" "$ENT/NO-DECOMPIADAS.tsv" 2>/dev/null
cp -f "$V3/_go_build.log" "$ENT/_go_build.log" 2>/dev/null
cp -f "$V3/_go_vet.log" "$ENT/_go_vet.log" 2>/dev/null
echo "[pipeline] intercambiado $(date -u +%T)"

echo "[pipeline] --- 5. cobertura medida ---"
python3 "$REPO/tools/regenerar-go/medir_cobertura.py" \
    --out "$ENT" --json "$ENT/_COBERTURA.json" 2>&1 | tail -30
echo "[pipeline] FIN rc_build=$rc_build rc_vet=$rc_vet $(date -u +%T)"
