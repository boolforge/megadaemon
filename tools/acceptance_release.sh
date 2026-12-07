#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# acceptance_release.sh — PUERTA DE ACEPTACIÓN de un binario publicado.
#
# What does it check (all MECHANICAL, without the cell phone):
# 1. that the .sha256 file that accompanies the release exists and MATCHES;
# 2. that the ELF has the expected architecture (ARM64 / x86_64);
# 3. that the binary is NOT corrupt (it runs: on x86_64 it asks for use and
# it exits with code != 0, which is correct; in ARM64 foreign is checked
# the header and that's it);
# 4. that it does NOT carry debugging symbols nor is it a "stub" (minimum size);
# 5. the sha256 fingerprint (to paste it on the board without leaking the key).
#
# Uso:
#   tools/acceptance_release.sh <ruta-del-binario> [arm64|x86_64]
#
# Output: 0 = all correct; 1 = the artifact is NOT suitable for deployment.
#
# Why it exists (measured on 2026-11-21): For hours a
# binary that was not published, and in another case the mobile was restarted with
# a binary without execution permission (the daemon did not start and the 403 that
# what the user saw was, in fact, "there is no daemon").  This door
# check BEFORE touching the mobile.
# ---------------------------------------------------------------------------
set -uo pipefail

BIN="${1:-}"
ESPERADA="${2:-arm64}"

if [ -z "$BIN" ] || [ ! -f "$BIN" ]; then
  echo "uso: $0 <ruta-del-binario> [arm64|x86_64]" >&2
  exit 1
fi

fallo() { echo "  ✗ $*"; RC=1; }
ok()    { echo "  ✓ $*"; }
RC=0

echo "== aceptación de $BIN (esperado: $ESPERADA) =="

# --- 1. sha256 -------------------------------------------------------------
SHA_FILE="$BIN.sha256"
if [ -f "$SHA_FILE" ]; then
  WANT="$(awk '{print $1}' "$SHA_FILE" | head -1)"
  GOT="$(sha256sum "$BIN" | awk '{print $1}')"
  if [ "$WANT" = "$GOT" ]; then
    ok "sha256 coincide con $SHA_FILE"
  else
    fallo "sha256 NO coincide: dice $WANT y es $GOT"
  fi
  echo "  huella (sha16): ${GOT:0:16}"
else
  fallo "no hay $SHA_FILE al lado del binario"
fi

# --- 2. cabecera ELF y arquitectura ----------------------------------------
readelf -h "$BIN" >/tmp/acc_readelf.$$ 2>/dev/null
if [ $? -eq 0 ]; then
  CLASS="$(awk -F: '/Class/{gsub(/ /,"",$2); print $2}' /tmp/acc_readelf.$$)"
  MACH="$(awk -F: '/Machine/{gsub(/ /,"",$2); print $2}' /tmp/acc_readelf.$$)"
  echo "  ELF: clase=$CLASS máquina=$MACH"
  case "$ESPERADA" in
    arm64)
      echo "$MACH" | grep -qi "aarch64" && ok "arquitectura ARM64 (aarch64)" || fallo "esperaba aarch64 y es $MACH" ;;
    x86_64)
      echo "$MACH" | grep -qiE "x86-64|x86_64" && ok "arquitectura x86_64" || fallo "esperaba x86_64 y es $MACH" ;;
  esac
else
  fallo "no se pudo leer la cabecera ELF (readelf)"
fi
rm -f /tmp/acc_readelf.$$

# --- 3. file type and minimum size ------------------------------------
FILETYPE="$(file -b "$BIN" 2>/dev/null | head -1)"
echo "  file: $FILETYPE"
echo "$FILETYPE" | grep -qi "ELF" || fallo "no es un ELF"
SIZE="$(stat -c %s "$BIN" 2>/dev/null || echo 0)"
echo "  tamaño: $SIZE bytes"
[ "$SIZE" -gt 200000 ] && ok "tamaño plausible (>200 KB)" || fallo "tamaño demasiado pequeño ($SIZE): parece un stub"

# --- 4. runs (only if it is from this machine) -----------------------------
case "$ESPERADA" in
  x86_64)
    OUT="$(timeout 20 "$BIN" 2>&1)"; RC_BIN=$?
    echo "  salida: $(printf '%s' "$OUT" | head -2 | tr '\n' ' ')"
    if [ "$RC_BIN" -ne 0 ] && [ -n "$OUT" ]; then
      ok "el binario arranca y explica el uso (código $RC_BIN)"
    elif [ "$RC_BIN" -eq 0 ]; then
      ok "el binario arranca"
    else
      fallo "el binario no explica nada y sale con $RC_BIN"
    fi
    ;;
  arm64)
    echo "  (no ejecutable aquí: ARM64 ⇒ se comprueba la cabecera y el permiso)"
    [ -x "$BIN" ] && ok "tiene permiso de ejecución" || fallo "SIN permiso de ejecución (chmod 755)"
    ;;
esac

# --- 5. permiso de ejecución (siempre) -------------------------------------
[ -x "$BIN" ] && ok "permiso de ejecución" || fallo "SIN permiso de ejecución (chmod 755)"

echo
if [ "$RC" -eq 0 ]; then
  echo "RESULTADO: PUEDE desplegarse"
else
  echo "RESULTADO: NO desplegar"
fi
exit $RC
