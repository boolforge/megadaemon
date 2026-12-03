#!/usr/bin/env bash
# check-nativo.sh — MEDIDOR y GATE de la nativización de MegaDaemon.
#
# QUÉ MIDE
# --------
# El objetivo (2026-11-30) es "maximizar la nativización al máximo posible,
# al 100 %". Este script lo convierte en algo VERIFICABLE en el CI:
#
#   * LISTA BLANCA CERRADA: todo `.sh` de `deploy/` y `tools/` tiene que estar
#     en `tools/nativo-allowlist.txt`. Si aparece uno nuevo sin declarar, el
#     CI falla: no se puede "colar" shell nuevo.
#   * RATCHET: un fichero marcado `pendiente` (producto que tiene que pasar a
#     nativo) NO puede CRECER. Cada fase que lo nativiza baja su techo y el
#     medidor sube. El shell no vuelve.
#   * MEDIDOR: imprime cuántas líneas de shell quedan por nativizar.
#
# POR QUÉ QUEDA SHELL (y por qué es poco)
# --------------------------------------
#   * `deploy/megadaemon-oneliner.sh` — el PORTÓN: es lo PRIMERO que corre en
#     el móvil, cuando todavía no hay binario que instalar. Irreducible.
#   * el BANCO (`tools/test-oneliner*.sh`, `tools/test-renovar-drive.sh`) —
#     falsifica el móvil (su `grep` y su `kill` son de mentira): un banco en
#     Rust no podría montar el mismo escenario.
#   * la INFRA del CI — no se instala en el móvil ni en el servidor.
#
# Lo que se INSTALA y se EJECUTA (el móvil, el servidor, el PC) tiene que ser
# 100 % nativo: ese es el objetivo, y este gate lo mantiene así.
#
# Uso:  bash tools/check-nativo.sh          (sale 1 si hay un error)

set -u

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
LISTA="$RAIZ/tools/nativo-allowlist.txt"

errores=0
avisas=0

if [ ! -f "$LISTA" ]; then
  echo "ERROR: no existe $LISTA"
  exit 1
fi

# --- 1) todo .sh tiene que estar declarado --------------------------------
# Solo se miran los ficheros VERSIONADOS (`git ls-files`): el gate mide el
# REPO, no el árbol de trabajo (que puede tener ficheros de otro agente).
listar_sh() {
  if git -C "$RAIZ" rev-parse --git-dir >/dev/null 2>&1; then
    git -C "$RAIZ" ls-files 'deploy/*.sh' 'tools/*.sh'
  else
    find "$RAIZ/deploy" "$RAIZ/tools" -maxdepth 1 -name '*.sh' 2>/dev/null |
      sed "s|^$RAIZ/||"
  fi
}

while IFS= read -r rel; do
  [ -n "$rel" ] || continue
  if ! awk -F'|' -v r="$rel" '$1==r{found=1} END{exit !found}' "$LISTA"; then
    echo "ERROR: $rel NO está en la lista blanca de shell"
    echo "       si es arnés o infra, decláralo en tools/nativo-allowlist.txt;"
    echo "       si es producto, pásalo a nativo (no hay excepción)."
    errores=$((errores + 1))
  fi
done <<EOF
$(listar_sh)
EOF

# --- 2) ratchet + inventario ----------------------------------------------
total=0
queda=0
pendiente=0
fich_queda=0
fich_pend=0

while IFS='|' read -r rel max estado motivo; do
  case "$rel" in '' | '#'*) continue ;; esac
  ruta="$RAIZ/$rel"
  if [ ! -f "$ruta" ]; then
    echo "AVISO: $rel ya no existe (¿nativizado?): quítalo de la lista"
    avisas=$((avisas + 1))
    continue
  fi
  lineas=$(wc -l < "$ruta" 2>/dev/null | tr -d ' ')
  lineas=${lineas:-0}
  if [ "$lineas" -gt "$max" ]; then
    echo "ERROR: $rel tiene $lineas líneas y su techo es $max"
    echo "       el shell no puede CRECER: nativiza en vez de crecer."
    errores=$((errores + 1))
  fi
  total=$((total + lineas))
  if [ "$estado" = "queda" ]; then
    queda=$((queda + lineas))
    fich_queda=$((fich_queda + 1))
  else
    pendiente=$((pendiente + lineas))
    fich_pend=$((fich_pend + 1))
  fi
done < "$LISTA"

# --- 3) el medidor ---------------------------------------------------------
if [ "$total" -gt 0 ]; then
  pct=$(( (total - pendiente) * 100 / total ))
else
  pct=100
fi
echo "nativización: ${pct}% · shell por nativizar: ${pendiente} de ${total} líneas (${fich_pend} ficheros)"
echo "  irreducible (portón + banco + infra): ${queda} líneas (${fich_queda} ficheros)"

if [ "$errores" -gt 0 ]; then
  echo "NATIVIZACIÓN ROTA: ${errores} error(es)"
  exit 1
fi
echo "nativización OK${avisas:+ (${avisas} aviso(s))}"
exit 0
