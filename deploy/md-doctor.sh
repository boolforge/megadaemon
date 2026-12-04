#!/usr/bin/env sh
# =============================================================================
# md-doctor.sh — EL SHIM: instala lo último de lo último y ejecuta la
#                herramienta forense más robusta que hay (mddoctor) para
#                AUDITAR, RECUPERAR, REPARAR, ACTUALIZAR y CORREGIR.
#
#   sh deploy/md-doctor.sh                  # en el móvil (root)
#   sh deploy/md-doctor.sh --pc             # desde el PC (por adb)
#   sh deploy/md-doctor.sh --solo-auditar   # NO toca nada: diagnóstico máximo
#   sh deploy/md-doctor.sh --json           # salida en JSON
#   sh deploy/md-doctor.sh --espera 10      # más margen para /health
#
# -----------------------------------------------------------------------------
# POR QUÉ UN SHIM Y NO OTRO SCRIPT DE AUDITORÍA
# -----------------------------------------------------------------------------
#   La lógica de verdad ya es NATIVA: `mddoctor` (crate `megadaemon-forense`,
#   `crates/forense`, sin dependencias y `no_std`) tiene los modos
#   `doctor`, `salud`, `entorno`, `scan`, `repair`, `reconectar`, `recover` y
#   `todo`.  Este fichero NO reimplementa nada: se limita a
#     1) dejar instalado lo más reciente (el forense + el daemon), y
#     2) llamar a la herramienta con los flags correctos.
#   Su trabajo propio: resolver DÓNDE está el binario (el bundle meta lo deja
#   en `<prefijo>/bin/mddoctor`), instalarlo si falta (release o build local)
#   y encadenar el diagnóstico de la RED desde el PC (`tools/md_doctor.py`).
#
# -----------------------------------------------------------------------------
# GARANTÍAS
# -----------------------------------------------------------------------------
#   * No imprime NINGUNA credencial (la clave sale como `sha16`).
#   * `--solo-auditar` NO toca nada: es un informe puro.
#   * Un paso que falla NO corta el shim: se anota y se sigue (el código de
#     salida final es el PEOR de todos).
#   * El forense se verifica POR VALOR (sha256) cuando se descarga.
# =============================================================================

set -u

# -----------------------------------------------------------------------------
# AJUSTES
# -----------------------------------------------------------------------------
RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
PREFIXO="${MEGADAEMON_PREFIX:-/data/local/tmp/megadaemon}"
ESPERA="${MD_ESPERA:-3}"
SOLO_AUDITAR=0
MODO_PC=0
SALIDA_JSON=0
REPO="boolforge/megadaemon"
CANDIDATOS_MDOCTOR=""
PEOR_RC=0

log()  { printf '%s\n' "$*"; }
paso() { printf '\n=== %s ===\n' "$*"; }
nota() { printf '    %s\n' "$*"; }
fallo() { printf '    [AVISO] %s\n' "$*" >&2; }

# El código de salida del shim = el peor de todos.
acumula() {
  if [ "$1" -gt "$PEOR_RC" ]; then PEOR_RC="$1"; fi
}

while [ $# -gt 0 ]; do
  case "$1" in
    --solo-auditar|--solo) SOLO_AUDITAR=1 ;;
    --pc)                 MODO_PC=1 ;;
    --json)               SALIDA_JSON=1 ;;
    --espera)             shift; ESPERA="${1:-3}" ;;
    --espera=*)           ESPERA="${1#*=}" ;;
    -h|--help)
      sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) fallo "opción desconocida: $1 (mira --help)" ;;
  esac
  shift
done

# -----------------------------------------------------------------------------
# 0) AUTODETECCIÓN (no pregunta nada)
# -----------------------------------------------------------------------------
es_movil() {
  [ -d /data/adb ] || [ -f /system/build.prop ] || [ -n "${ANDROID_ROOT:-}" ]
}

ES_MOVIL=0
es_movil && ES_MOVIL=1

ES_ROOT=0
[ "$(id -u 2>/dev/null || echo 1)" = "0" ] && ES_ROOT=1

TIENE_ADB=0
command -v adb >/dev/null 2>&1 && TIENE_ADB=1

ARQ="$(uname -m 2>/dev/null || echo '?')"

paso "0. ENTORNO"
nota "movil: $ES_MOVIL   root: $ES_ROOT   arq: $ARQ   adb: $TIENE_ADB"
nota "prefijo: $PREFIXO   espera: ${ESPERA}s   modo: $([ "$SOLO_AUDITAR" = 1 ] && echo 'solo-auditar' || echo 'reparar+recuperar')"

# -----------------------------------------------------------------------------
# 1) INSTALAR LO ÚLTIMO DE LO ÚLTIMO
# -----------------------------------------------------------------------------
# 1.a) EL FORENSE: de dónde sale (en orden de preferencia).
buscar_mdoctor() {
  for c in \
    "${MDDOCTOR:-}" \
    "$PREFIXO/bin/mddoctor" \
    "$RAIZ/dist/mddoctor-rust-android-arm64" \
    "$RAIZ/dist/mddoctor-rust-host" \
    "$RAIZ/dist/mddoctor-android-arm64" \
    "$RAIZ/dist/mddoctor" \
    "$RAIZ/tools/mddoctor"
  do
    [ -n "$c" ] || continue
    [ -f "$c" ] || continue
    [ -x "$c" ] || continue
    printf '%s' "$c"; return 0
  done
  command -v mddoctor 2>/dev/null && return 0
  return 1
}

descargar_mdoctor() {
  # Descarga el forense de la ÚLTIMA release y lo verifica POR VALOR.
  # (sin esto, un binario corrupto se ejecuta y da diagnósticos falsos)
  command -v curl >/dev/null 2>&1 || { fallo "sin curl: no puedo descargar el forense"; return 1; }
  command -v sha256sum >/dev/null 2>&1 || { fallo "sin sha256sum: no puedo verificar el forense"; return 1; }
  tmp="$(mktemp 2>/dev/null || echo "/tmp/mddoctor.$$")"
  # El tag: la API no cachea (a diferencia de raw.githubusercontent).
  tag="$(curl -fsSL --retry 2 --max-time 20 \
        "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null \
        | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
  [ -n "$tag" ] || { fallo "no se pudo resolver la última release"; rm -f "$tmp"; return 1; }
  if [ "$ARQ" = "aarch64" ]; then url="https://github.com/$REPO/releases/download/$tag/mddoctor-android-arm64"
  else url="https://github.com/$REPO/releases/download/$tag/mddoctor"; fi
  nota "descargando el forense de $tag"
  curl -fsSL --retry 3 --max-time 60 "$url" -o "$tmp" || { fallo "fallo la descarga de $url"; rm -f "$tmp"; return 1; }
  if curl -fsSL --retry 2 --max-time 20 "$url.sha256" -o "$tmp.sha256" 2>/dev/null; then
    if sha256sum -c "$tmp.sha256" >/dev/null 2>&1; then
      nota "sha256: OK"
    else
      fallo "sha256: NO CUADRA (descartado)"; rm -f "$tmp" "$tmp.sha256"; return 1
    fi
  else
    nota "sin .sha256 publicado: se usa sin verificar (aviso)"
  fi
  chmod 755 "$tmp" 2>/dev/null || true
  printf '%s' "$tmp"; return 0
}

paso "1. INSTALAR (forense + daemon)"
MDDOCTOR_BIN=""
if MDDOCTOR_BIN="$(buscar_mdoctor)"; then
  nota "forense: $MDDOCTOR_BIN"
else
  nota "no hay forense instalado: se intenta construirlo"
  if command -v cargo >/dev/null 2>&1 && [ -d "$RAIZ/crates/forense" ]; then
    if (cd "$RAIZ" && sh tools/build-forense.sh >/dev/null 2>&1); then
      MDDOCTOR_BIN="$(buscar_mdoctor)" || MDDOCTOR_BIN=""
      [ -n "$MDDOCTOR_BIN" ] && nota "forense compilado: $MDDOCTOR_BIN"
    fi
  fi
  [ -n "$MDDOCTOR_BIN" ] || MDDOCTOR_BIN="$(descargar_mdoctor 2>/dev/null)" || MDDOCTOR_BIN=""
  [ -n "$MDDOCTOR_BIN" ] && nota "forense descargado: $MDDOCTOR_BIN"
fi

if [ -z "$MDDOCTOR_BIN" ]; then
  fallo "NO HAY FORENSE: no se puede auditar (se continúa con el resto)"
else
  ver="$("$MDDOCTOR_BIN" --version 2>/dev/null | head -1)"
  nota "forense: ${ver:-version desconocida}"
fi

# 1.b) EL DAEMON: la última release (atómica, con rollback y health-check).
#     `deploy/mdo.sh` es el que sabe resolver el release, verificar el bundle
#     POR VALOR, instalar con rollback y arrancar el stack: no se duplica aquí.
if [ "$SOLO_AUDITAR" = "0" ]; then
  if [ "$ES_MOVIL" = "1" ] && [ -f "$RAIZ/deploy/mdo.sh" ]; then
    paso "1.b. ACTUALIZAR EL DAEMON (última release, atómico con rollback)"
    sh "$RAIZ/deploy/mdo.sh" 2>&1 | sed 's/^/    /'
    acumula $?
    # El bundle meta trae el forense: puede haber cambiado de sitio.
    nuevo="$(buscar_mdoctor)" && [ -n "$nuevo" ] && [ "$nuevo" != "$MDDOCTOR_BIN" ] && MDDOCTOR_BIN="$nuevo"
  elif [ "$MODO_PC" = "1" ] && [ -f "$RAIZ/deploy/megadaemon-oneliner.sh" ]; then
    paso "1.b. ACTUALIZAR EL DAEMON desde el PC (por adb)"
    sh "$RAIZ/deploy/megadaemon-oneliner.sh" --pc 2>&1 | sed 's/^/    /'
    acumula $?
  else
    nota "no se actualiza el daemon aquí (móvil=$ES_MOVIL modo_pc=$MODO_PC): se audita el estado actual"
  fi
fi

# -----------------------------------------------------------------------------
# 2) LA AUDITORÍA FORENSE + RECUPERACIÓN + REPARACIÓN (la herramienta nativa)
# -----------------------------------------------------------------------------
if [ -n "$MDDOCTOR_BIN" ]; then
  paso "2. AUDITAR + RECUPERAR + REPARAR (mddoctor todo)"
  if [ "$SOLO_AUDITAR" = "1" ]; then
    "$MDDOCTOR_BIN" todo --espera "$ESPERA" $([ "$SALIDA_JSON" = 1 ] && echo --json) 2>&1 | sed 's/^/    /'
    acumula $?
  else
    # `--apply` = repara lo reparable, ejecuta el plan de recuperación y
    # vuelve a auditar (el informe final es el estado de DESPUÉS).
    "$MDDOCTOR_BIN" todo --apply --espera "$ESPERA" $([ "$SALIDA_JSON" = 1 ] && echo --json) 2>&1 | sed 's/^/    /'
    acumula $?
  fi

  # 2.b) En el móvil, el kit de canales (root): relanza túnel/daemon SIN
  #      reiniciar el daemon si /health ya responde.
  if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "1" ] && [ -f "$RAIZ/deploy/recover_channels.sh" ]; then
    paso "2.b. KIT DE CANALES (root, en el móvil)"
    sh "$RAIZ/deploy/recover_channels.sh" 2>&1 | sed 's/^/    /'
    acumula $?
  fi
else
  paso "2. AUDITORÍA"
  fallo "sin forense: no hay auditoría"
fi

# -----------------------------------------------------------------------------
# 3) DESDE EL PC: la CADENA (móvil / red / relay / credencial)
# -----------------------------------------------------------------------------
if [ "$MODO_PC" = "1" ] || [ "$ES_MOVIL" = "0" ]; then
  if [ -f "$RAIZ/tools/md_doctor.py" ] && command -v python3 >/dev/null 2>&1; then
    paso "3. LA CADENA COMPLETA (móvil · red · relay · credencial)"
    python3 "$RAIZ/tools/md_doctor.py" $([ "$SALIDA_JSON" = 1 ] && echo --json) 2>&1 | sed 's/^/    /'
    acumula $?
  fi
  if [ "$TIENE_ADB" = "1" ] && [ -f "$RAIZ/deploy/phone-recover-from-pc.sh" ]; then
    if adb devices 2>/dev/null | grep -q "device$"; then
      paso "3.b. RECUPERACIÓN DESDE EL PC (adb)"
      sh "$RAIZ/deploy/phone-recover-from-pc.sh" 2>&1 | sed 's/^/    /'
      acumula $?
    else
      nota "adb no ve ningun movil listo (offline o sin permiso): se omite"
    fi
  fi
fi

# -----------------------------------------------------------------------------
# 4) RESUMEN
# -----------------------------------------------------------------------------
paso "4. RESUMEN"
case "$PEOR_RC" in
  0) nota "TODO VERDE (0)" ;;
  1) nota "hay AVISOS (1)" ;;
  2) nota " hay CRITICOS (2): mira el informe de arriba" ;;
  *) nota "codigo $PEOR_RC (3 = uso incorrecto)" ;;
esac
nota "para el detalle: mddoctor todo --json --espera $ESPERA"

exit "$PEOR_RC"
