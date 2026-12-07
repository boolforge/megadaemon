#!/system/bin/sh
# =====================================================================
# uninstall.sh — the module is uninstalled: the bind-mount is UNMOUNTED and
# Leave the phone as it was (the real Antigravity DB, untouched).
#
# It is always dismantled, even if the state does not exist: there may be a
# bind-mount orphaned from a previous session.
# =====================================================================
MODDIR=/data/adb/modules/megadaemon_mitm_sqlite
STATE_DIR="${MEGADAEMON_STATE_DIR:-/data/local/tmp/megadaemon/state}"
LOG="/data/local/tmp/megadaemon/mitm_sqlite.log"

log() { echo "[megadaemon-mitm] $*" >> "$LOG" 2>/dev/null; }

OUT="$(sh "$MODDIR/mitm-sqlite.sh" desactivar 2>&1)"
log "desmontado: $OUT"

# In case the script was not there (half module), it is dismantled bareback.
for d in \
  "/data/user/0/com.agy/files/.gemini/antigravity-app/conversation_summaries.db" \
  "/data/user/0/com.agy/files/.gemini/antigravity-app/conversations/conversation_summaries.db"
do
  umount "$d" 2>/dev/null && log "umount directo de $d"
done
exit 0
