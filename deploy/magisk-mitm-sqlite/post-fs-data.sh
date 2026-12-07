#!/system/bin/sh
# =====================================================================
# post-fs-data.sh — EARLY phase (before zygote).
#
# Nothing is mounted here: in this phase /data may not yet be
# decrypted and a failure would leave the mobile without a session database.
# Only routes are prepared (idempotent and without effects).
# =====================================================================
MODDIR=/data/adb/modules/megadaemon_mitm_sqlite
STATE_DIR="${MEGADAEMON_STATE_DIR:-/data/local/tmp/megadaemon/state}"

mkdir -p "$STATE_DIR/mitm" 2>/dev/null
mkdir -p "$STATE_DIR/mitm/backup" 2>/dev/null
mkdir -p "$MODDIR" 2>/dev/null
exit 0
