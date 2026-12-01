#!/bin/sh
# ===========================================================================
# crear-movil-autocontenido.sh — el one-liner del móvil CON EL PAQUETE DENTRO
# ===========================================================================
# Qué hace: arma UN SOLO fichero ejecutable que lleva dentro (comprimido) el
# paquete del móvil (el daemon ARM64, el núcleo forense, el stack de Magisk)
# y los dos scripts que lo instalan.  Es la idea del instalador `.run` de los
# drivers de NVIDIA o de las apps proprietarias de Linux: te descargas UN
# fichero y se descomprime solo.
#
# POR QUÉ (MEASURED 2026-11-30, móvil): la instalación normal son TRES pasos de
# red (el script del raw, el bundle y su sha256).  Con cualquiera de los tres
# caído, el móvil se queda sin daemon.  Con este fichero: UNA descarga y
# CERO red después, y el contenido exacto que se probó (el sha256 va
# escrito dentro y se comprueba al extraer).
#
# CÓMO SE USA:
#   tools/crear-movil-autocontenido.sh dist/megadaemon-movil.tar.gz \
#                                     dist/megadaemon-movil-autocontenido.sh
#
# (el CI lo hace así y lo publica como asset de la release)
#
# El fichero resultante:
#   * cabecera POSIX-sh (extrae el payload, lo verifica y llama al
#     instalador con `--bundle-dir`: sin resolver release y sin descargar);
#   * detrás, pegado, el payload (un tar.gz con pkg/ y md/).
# ===========================================================================
set -u

BUNDLE="${1:-}"
SALIDA="${2:-}"
SED="${3:-}"
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
PLANTILLA="$RAIZ/tools/megadaemon-movil-autocontenido.sh.in"

if [ -z "$BUNDLE" ] || [ -z "$SALIDA" ]; then
  echo "uso: $0 <bundle.tar.gz> <salida.sh>" >&2
  exit 2
fi
if [ ! -f "$BUNDLE" ]; then
  echo "ERROR: no existe el bundle: $BUNDLE" >&2
  exit 2
fi
# Ruta ABSOLUTA: el `tar` se ejecuta dentro de otro directorio.
case "$BUNDLE" in /*) ;; *) BUNDLE="$(cd "$(dirname "$BUNDLE")" && pwd)/$(basename "$BUNDLE")" ;; esac
if [ ! -f "$PLANTILLA" ]; then
  echo "ERROR: no existe la plantilla: $PLANTILLA" >&2
  exit 2
fi

WORK="$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/mdauto.$$")"
trap 'rm -rf "$WORK" 2>/dev/null' EXIT INT TERM
mkdir -p "$WORK/pkg" "$WORK/md" || { echo "ERROR: no se pudo crear el temporal" >&2; exit 2; }

# --- el paquete (lo que trae el bundle) -------------------------------------
# ⚠️ El bundle se extrae con `tar xzf -`: el `tar` de toybox (Android) NO
# acepta `-C` con una ruta que no existe todavia, asi que se extrae aqui y
# se copia despues.
( cd "$WORK/pkg" && tar xzf "$BUNDLE" ) || {
  echo "ERROR: no se pudo extraer el bundle: $BUNDLE" >&2
  exit 2
}
if [ ! -f "$WORK/pkg/bin/megadaemon-core" ]; then
  echo "ERROR: el bundle no trae bin/megadaemon-core" >&2
  exit 2
fi

# --- los dos scripts --------------------------------------------------------
cp -f "$RAIZ/deploy/megadaemon-oneliner.sh" "$WORK/md/oneliner.sh" || exit 2
cp -f "$RAIZ/tools/megadaemon-movil.sh" "$WORK/md/movil.sh" || exit 2
# El 3er argumento es un script de `sed` que se aplica a los dos scripts
# (lo usa el BANCO, que reescribe las rutas del movil por las del
# laboratorio; y sirve para cualquier reescritura puntual).
if [ -n "$SED" ] && [ -f "$SED" ]; then
  sed -f "$SED" "$WORK/md/oneliner.sh" > "$WORK/md/oneliner.sh.n" && mv "$WORK/md/oneliner.sh.n" "$WORK/md/oneliner.sh" || exit 2
  sed -f "$SED" "$WORK/md/movil.sh" > "$WORK/md/movil.sh.n" && mv "$WORK/md/movil.sh.n" "$WORK/md/movil.sh" || exit 2
fi
chmod 755 "$WORK/md/oneliner.sh" "$WORK/md/movil.sh"

# --- el payload (un tar.gz con todo) ---------------------------------------
PAY="$WORK/payload.tar.gz"
( cd "$WORK" && tar czf "$PAY" pkg md ) || { echo "ERROR: no se pudo armar el payload" >&2; exit 2; }
PB=$(wc -c < "$PAY" | tr -d ' ')
PS=$(sha256sum "$PAY" 2>/dev/null | cut -d' ' -f1)
if [ -z "$PS" ]; then
  echo "ERROR: no hay sha256sum: no se puede verificar el payload" >&2
  exit 2
fi

# --- la cabecera con los datos del payload ----------------------------------
sed -e "s|^#PAYLOAD_BYTES=0\$|#PAYLOAD_BYTES=$PB|" \
    -e "s|^#PAYLOAD_SHA256=\"\"|#PAYLOAD_SHA256=\"$PS\"|" \
    "$PLANTILLA" > "$WORK/cabecera.sh"
grep -q "^#PAYLOAD_BYTES=$PB\$" "$WORK/cabecera.sh" || {
  echo "ERROR: la cabecera no quedo bien (no aparece #PAYLOAD_BYTES=$PB)" >&2
  exit 2
}
grep -q "^#PAYLOAD_SHA256=\"$PS\"\$" "$WORK/cabecera.sh" || {
  echo "ERROR: la cabecera no quedo bien (no aparece el sha256)" >&2
  exit 2
}

# --- el fichero final: cabecera + payload -----------------------------------
mkdir -p "$(dirname "$SALIDA")" 2>/dev/null
cat "$WORK/cabecera.sh" "$PAY" > "$SALIDA" || { echo "ERROR: no se pudo escribir $SALIDA" >&2; exit 2; }
chmod 755 "$SALIDA"
sha256sum "$SALIDA" > "$SALIDA.sha256"

TOTAL=$(wc -c < "$SALIDA" | tr -d ' ')
echo "autocontenido: $SALIDA"
echo "  total:    $TOTAL B"
echo "  payload:  $PB B (sha256 $PS)"
echo "  ficheros: $(tar tzf "$PAY" | wc -l | tr -d ' ') dentro del payload"
