#!/system/bin/sh
# =====================================================================
# mitm-sqlite.sh — MITM REAL de la base de datos de Antigravity.
#
# What it does (and why each step):
#
#   1. ¿QUÉ FICHERO SE SUSTITUYE?
#      La DB de Antigravity:
#        /data/user/0/com.agy/files/.gemini/antigravity-app/conversation_summaries.db
# or, in the variant with subfolder:
#        .../antigravity-app/conversations/conversation_summaries.db
# The script AUTO-DETECTS which of the two exists (MEASURED 2026-11-22: the
# conversation index is at the top level of the app dir;
#      `sqlite_mitm.rs` asumía la subcarpeta `conversations/` ⇒ el MITM
# would have mounted a non-existent file).
#
# It is replaced with a FILE BIND-MOUNT:
#          mount -o bind <served.db> <original.db>
#      ⇒ la app escribe en <served.db> y el fichero ORIGINAL queda intacto
#      en su partición (intacto = recuperable).
#
#   2. ¿CÓMO SE CAPTURAN LAS ESCRITURAS?
# The bind-mount makes the original PATH point to the served DB.  He
#      motor de réplica ya existente (`sqlite_mitm::replicar`, lectura
#      SOLO LECTURA + busy_timeout 2000 ms) lee por ESA ruta ⇒ captura
# automatically what the app writes, without touching the original.
# So that the reader does NOT block the writer, the served DB is prepared
# in WAL mode (the same mode used by the app): in WAL the reader and the
#      escritor conviven.
#
#   3. ¿CÓMO SE RESTAURA?
#      `umount <original.db>` ⇒ la ruta vuelve a ser el FICHERO REAL.
#      Los ficheros `-wal`/`-shm` de la original se apartan ANTES de montar
# (if not, the app would try to reproduce an old WAL over the DB
#      servida => "database disk image is malformed") y se dejan COPIADOS
# in the backup directory (they are never destroyed).
#      Tras el `umount`, el daemon re-mergea las filas servidas en la
#      original ⇒ Antigravity no pierde ninguna conversación.
#
# USO:
#   mitm-sqlite.sh activar    [--original RUTA] [--served RUTA] [--estado RUTA]
#   mitm-sqlite.sh desactivar [--original RUTA] [--served RUTA] [--estado RUTA]
#   mitm-sqlite.sh estado     [--original RUTA] [--served RUTA] [--estado RUTA]
#
# Prints ONE JSON object per stdout.  Outputs 0 if the action completed,
# with 1 if it failed (the reason is in the JSON).
# =====================================================================
set -u

STATE_DIR="${MEGADAEMON_STATE_DIR:-/data/local/tmp/megadaemon/state}"
APP_DIR="${MEGADAEMON_AGY_DIR:-/data/user/0/com.agy/files/.gemini/antigravity-app}"

ORIGINAL=""
SERVED=""
ESTADO=""

ACCION="${1:-estado}"
[ $# -gt 0 ] && shift

while [ $# -gt 0 ]; do
  case "$1" in
    --original) ORIGINAL="${2:-}"; shift 2 ;;
    --served)   SERVED="${2:-}";   shift 2 ;;
    --estado)   ESTADO="${2:-}";   shift 2 ;;
    --original=*) ORIGINAL="${1#*=}"; shift ;;
    --served=*)   SERVED="${1#*=}";   shift ;;
    --estado=*)   ESTADO="${1#*=}";   shift ;;
    *) shift ;;
  esac
done

[ -n "$ESTADO" ] || ESTADO="$STATE_DIR/mitm/estado.json"
[ -n "$SERVED" ] || SERVED="$STATE_DIR/mitm/antigravity_servida.db"

json_esc() {
  # Escape the minimum for a JSON value (quotes, slashes, control).
  printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/\t/\\t/g' | tr -d '\r\n'
}

# MEASURED (2026-11-23, movil): `json_esc` escapa el CONTENIDO pero no pone
# las comillas => con un valor VACIO el JSON quedaba roto
# (`"estado_previo":}`) y el daemon decia "el helper no devolvio JSON".
# `json_str` mete las comillas: un valor vacio da `""` (JSON valido).
json_str() {
  printf '"%s"' "$(json_esc "$1")"
}

# Is there already a mount point on THIS route?
es_montado() {
  awk -v p="$1" '$5==p {f=1} END{exit !f}' /proc/self/mountinfo 2>/dev/null
}

# Detecta la DB real de Antigravity (dos ubicaciones posibles).
detectar_original() {
  if [ -n "$ORIGINAL" ]; then
    printf '%s' "$ORIGINAL"
    return 0
  fi
  for c in \
    "$APP_DIR/conversation_summaries.db" \
    "$APP_DIR/conversations/conversation_summaries.db" \
    "/data/user/0/com.agy/files/.gemini/antigravity-app/conversation_summaries.db" \
    "/data/user/0/com.agy/files/.gemini/antigravity-app/conversations/conversation_summaries.db"
  do
    if [ -f "$c" ]; then printf '%s' "$c"; return 0; fi
  done
  printf '%s' ""
  return 1
}

leer_estado() {
  [ -f "$ESTADO" ] || return 1
  cat "$ESTADO" 2>/dev/null
}

# --- Activar -----------------------------------------------------------------
do_activar() {
  orig="$(detectar_original)"
  if [ -z "$orig" ]; then
    printf '{"ok":false,"accion":"activar","error":"no encuentro la DB de Antigravity (ni %s ni %s/conversations/...)"}\n' \
      "$APP_DIR" "$APP_DIR"
    return 1
  fi
  if [ ! -f "$SERVED" ]; then
    printf '{"ok":false,"accion":"activar","error":"la DB servida no existe: %s (la genera el daemon: sqlite_mitm servir/activar)"}\n' "$SERVED"
    return 1
  fi

  mkdir -p "$(dirname "$SERVED")" 2>/dev/null
  mkdir -p "$(dirname "$ESTADO")" 2>/dev/null
  BACKUP_DIR="$(dirname "$ESTADO")/backup"
  mkdir -p "$BACKUP_DIR" 2>/dev/null

  if es_montado "$orig"; then
    printf '{"ok":true,"accion":"activar","ya_montado":true,"original":"%s","served":"%s","montaje":"mount -o bind %s %s"}\n' \
      "$(json_esc "$orig")" "$(json_esc "$SERVED")" "$(json_esc "$SERVED")" "$(json_esc "$orig")"
    return 0
  fi

  # 1) La app debe poder ESCRIBIR la DB servida => mismo uid/gid y modo.
  own="$(stat -c '%u:%g' "$orig" 2>/dev/null)"
  [ -n "$own" ] && chown "$own" "$SERVED" 2>/dev/null
  perm="$(stat -c '%a' "$orig" 2>/dev/null)"
  [ -n "$perm" ] && chmod "$perm" "$SERVED" 2>/dev/null

  # 2) Remove the -wal/-shm from the ORIGINAL (COPIED, never deleted):
  # If the app found them, it would try to reproduce transactions from the
  #    DB original sobre la DB servida => corrupcion.
  wal="$orig-wal"; shm="$orig-shm"
  bwal="$BACKUP_DIR/$(basename "$orig").wal.bak"
  bshm="$BACKUP_DIR/$(basename "$orig").shm.bak"
  had_wal=0; had_shm=0
  if [ -f "$wal" ]; then
    cp -f "$wal" "$bwal" 2>/dev/null && rm -f "$wal" && had_wal=1
  fi
  if [ -f "$shm" ]; then
    cp -f "$shm" "$bshm" 2>/dev/null && rm -f "$shm" && had_shm=1
  fi

  # 3) El bind-mount.
  if ! mount -o bind "$SERVED" "$orig" 2>/dev/null; then
    # We retry with the long form (util-linux/busybox).
    if ! mount --bind "$SERVED" "$orig" 2>/dev/null; then
      # The -wal/-shm that we set aside are restored (the MITM has not started).
      [ "$had_wal" = "1" ] && cp -f "$bwal" "$wal" 2>/dev/null
      [ "$had_shm" = "1" ] && cp -f "$bshm" "$shm" 2>/dev/null
      printf '{"ok":false,"accion":"activar","error":"mount -o bind fallo: no se puede montar %s sobre %s","original":"%s","served":"%s"}\n' \
        "$(json_esc "$SERVED")" "$(json_esc "$orig")" "$(json_esc "$orig")" "$(json_esc "$SERVED")"
      return 1
    fi
  fi

  ts="$(date +%s 2>/dev/null)"
  cat > "$ESTADO" <<EOF
{
  "accion": "activar",
  "ts": $ts,
  "original": "$(json_esc "$orig")",
  "served": "$(json_esc "$SERVED")",
  "backup_wal": "$(json_esc "$bwal")",
  "backup_shm": "$(json_esc "$bshm")",
  "had_wal": $had_wal,
  "had_shm": $had_shm,
  "montado": true
}
EOF
  chmod 600 "$ESTADO" 2>/dev/null

  printf '{"ok":true,"accion":"activar","original":"%s","served":"%s","montaje":"mount -o bind %s %s","backup_wal":"%s","had_wal":%s,"had_shm":%s,"ts":%s}\n' \
    "$(json_esc "$orig")" "$(json_esc "$SERVED")" "$(json_esc "$SERVED")" "$(json_esc "$orig")" \
    "$(json_esc "$bwal")" "$had_wal" "$had_shm" "$ts"
  return 0
}

# --- Desactivar --------------------------------------------------------------
do_desactivar() {
  orig="$(detectar_original)"
  if [ -z "$orig" ]; then
    printf '{"ok":false,"accion":"desactivar","error":"no encuentro la DB de Antigravity"}\n'
    return 1
  fi

  montado=0
  if es_montado "$orig"; then
    if umount "$orig" 2>/dev/null || umount -l "$orig" 2>/dev/null; then
      montado=1
    fi
  fi

  # The -wal/-shm sections are NOT restored: the served DB has already been
  # re-merged into the original and playing an old WAL over it would be
  # corrupt it.  Backup copies are kept for forensics.
  ts="$(date +%s 2>/dev/null)"
  cat > "$ESTADO" <<EOF
{
  "accion": "desactivar",
  "ts": $ts,
  "original": "$(json_esc "$orig")",
  "served": "$(json_esc "$SERVED")",
  "montado": false,
  "desmontado": $montado
}
EOF
  chmod 600 "$ESTADO" 2>/dev/null

  printf '{"ok":true,"accion":"desactivar","original":"%s","desmontado":%s,"nota":"la DB servida se re-mergea en la original desde el daemon; los -wal/-shm apartados quedan como copia en el directorio de respaldo"}\n' \
    "$(json_esc "$orig")" "$montado"
  return 0
}

# --- Estado ------------------------------------------------------------------
do_estado() {
  orig="$(detectar_original)"
  montado=0
  [ -n "$orig" ] && es_montado "$orig" && montado=1
  st="$(leer_estado)"
  printf '{"ok":true,"accion":"estado","original":%s,"served":%s,"montado":%s,"served_existe":%s,"estado_previo":%s}\n' \
    "$(json_str "$orig")" "$(json_str "$SERVED")" "$montado" \
    "$([ -f "$SERVED" ] && echo true || echo false)" \
    "$(json_str "${st:-}")"
  return 0
}

case "$ACCION" in
  activar|activate|on)    do_activar ;;
  desactivar|deactivate|off) do_desactivar ;;
  estado|status)            do_estado ;;
  *)
    printf '{"ok":false,"error":"accion desconocida: %s (usa activar|desactivar|estado)"}\n' "$ACCION"
    exit 1 ;;
esac
