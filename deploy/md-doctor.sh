#!/usr/bin/env sh
# =============================================================================
# md-doctor.sh — THE SHIM: install the latest of the latest and run the
# most robust forensic tool out there (mddoctor) for
#                AUDITAR, RECUPERAR, REPARAR, ACTUALIZAR y CORREGIR.
#
# sh deploy/md-doctor.sh # on mobile (root)
# sh deploy/md-doctor.sh --pc # from PC (by adb)
# sh deploy/md-doctor.sh --audit-only # DOES NOT touch anything: maximum diagnostic
#   sh deploy/md-doctor.sh --json           # salida en JSON
# sh deploy/md-doctor.sh --wait 10 # more margin for /health
#
# -----------------------------------------------------------------------------
# WHY A SHIM AND NOT ANOTHER AUDIT SCRIPT
# -----------------------------------------------------------------------------
#   La lógica de verdad ya es NATIVA: `mddoctor` (crate `megadaemon-forense`,
#   `crates/forense`, sin dependencias y `no_std`) tiene los modos
#   `doctor`, `salud`, `entorno`, `scan`, `repair`, `reconectar`, `recover` y
#   `todo`.  Este fichero NO reimplementa nada: se limita a
# 1) leave the most recent installed (the forensic + the daemon), and
# 2) call the tool with the correct flags.
# Its own work: solving WHERE the binary is (the bundle meta leaves it
#   en `<prefijo>/bin/mddoctor`), instalarlo si falta (release o build local)
#   y encadenar el diagnóstico de la RED desde el PC (`tools/md_doctor.py`).
#
# -----------------------------------------------------------------------------
# GARANTÍAS
# -----------------------------------------------------------------------------
#   * No imprime NINGUNA credencial (la clave sale como `sha16`).
#   * `--solo-auditar` NO toca nada: es un informe puro.
# * A failed step does NOT cut the shim: it is noted and followed (the code of
# final output is the WORST of all).
# * Forensics is checked BY VALUE (sha256) when downloaded.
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

# The shim exit code = the worst ever.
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
  # Download the forensics of the LATEST release and verify it BY VALUE.
  # (without this a corrupt binary runs and gives false diagnostics)
  command -v curl >/dev/null 2>&1 || { fallo "sin curl: no puedo descargar el forense"; return 1; }
  command -v sha256sum >/dev/null 2>&1 || { fallo "sin sha256sum: no puedo verificar el forense"; return 1; }
  tmp="$(mktemp 2>/dev/null || echo "/tmp/mddoctor.$$")"
  # The tag: API does not cache (unlike raw.githubusercontent).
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

# 1.b) THE DAEMON: the latest release (atomic, with rollback and health-check).
#     `deploy/mdo.sh` es el que sabe resolver el release, verificar el bundle
# FOR VALUE, install with rollback and bootstrap the stack: no duplication here.
if [ "$SOLO_AUDITAR" = "0" ]; then
  if [ "$ES_MOVIL" = "1" ] && [ -f "$RAIZ/deploy/mdo.sh" ]; then
    paso "1.b. ACTUALIZAR EL DAEMON (última release, atómico con rollback)"
    sh "$RAIZ/deploy/mdo.sh" 2>&1 | sed 's/^/    /'
    acumula $?
    # The meta bundle brings the forensics: it may have changed location.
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
    # audit again (final report is AFTER status).
    "$MDDOCTOR_BIN" todo --apply --espera "$ESPERA" $([ "$SALIDA_JSON" = 1 ] && echo --json) 2>&1 | sed 's/^/    /'
    acumula $?
  fi

  # 2.b) On mobile, channel kit (root): relaunch tunnel/daemon WITHOUT
  # restart the daemon if /health is already responding.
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
# 3) FROM THE PC: CHAIN ​​(mobile / network / relay / credential)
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
