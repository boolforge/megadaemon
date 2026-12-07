#!/system/bin/sh
# =====================================================================
# service.sh — arranque TARDE (late_start service).
#
# This is where MITM is (re)applied after a reboot: the state lives in
#   $MEGADAEMON_STATE_DIR/mitm/estado.json
# and says if MITM was ACTIVE.  If it was and the DB served exists,
# is remounted (the bind-mount does NOT survive a reboot).
#
# It is idempotent: if MITM was not active, nothing is done.
# If the DB served no longer exists (deleted state), it is warned and left
# the mobile as it was (a non-existent file is never mounted).
# =====================================================================
MODDIR=/data/adb/modules/megadaemon_mitm_sqlite
STATE_DIR="${MEGADAEMON_STATE_DIR:-/data/local/tmp/megadaemon/state}"
ESTADO="$STATE_DIR/mitm/estado.json"
LOG="/data/local/tmp/megadaemon/mitm_sqlite.log"

log() { echo "[megadaemon-mitm] $*" >> "$LOG" 2>/dev/null; }

[ -x "$MODDIR/mitm-sqlite.sh" ] || { log "no hay mitm-sqlite.sh en el modulo"; exit 0; }
[ -f "$ESTADO" ] || { log "no hay estado: el MITM no estaba activo"; exit 0; }

# The active state has "mounted": true and the action "activate".
if ! grep -q '"accion"[[:space:]]*:[[:space:]]*"activar"' "$ESTADO" 2>/dev/null; then
  log "el estado dice que el MITM no estaba activo: no se toca nada"
  exit 0
fi

SERVED="$STATE_DIR/mitm/antigravity_servida.db"
if [ ! -f "$SERVED" ]; then
  log "la DB servida no existe ($SERVED): el MITM queda desactivado"
  exit 0
fi

OUT="$(sh "$MODDIR/mitm-sqlite.sh" activar 2>&1)"
log "reaplicado: $OUT"
exit 0
