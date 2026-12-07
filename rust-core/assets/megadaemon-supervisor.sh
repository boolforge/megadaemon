#!/system/bin/sh
# =============================================================================
# megadaemon-supervisor.sh — the mobile SUPERVISOR launcher (the logic is Rust)
# -----------------------------------------------------------------------------
# MEASURED (2026-12-07, lane N3): this file was 228 shell lines that
# reimplemented, in shell, what `movil/supervisor.rs` already does in Rust
# (start the daemon, auto-rollback, power policy, log rotation, cache
# pruning, tunneling and channel publishing).
#
# The supervisor is `megadaemon-core supervisor`: no forks, no external
# dependencies and the same binary that serves the cockpit.  The canonical
# launcher of the phone is `deploy/99-megadaemon.rust.sh`; this is the copy
# that travels with the assets of the crate.
#
# REVERSIBLE: without the binary, or with MD_SUPERVISOR_SHELL=1, the full
# script is used (it is kept in the prefix, not in service.d, so Magisk does
# not run it on its own).
#
# EXIT CODES (the rule of the repo: a failure NEVER exits 0):
#   0  the supervisor ran (or the shell fallback took over)
#   70 neither the binary nor the fallback is there: the boot path is broken
# =============================================================================
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"
FALLBACK="$PREFIX/99-megadaemon.sh.completo"

if [ -x "$BIN" ] && [ "${MD_SUPERVISOR_SHELL:-0}" != "1" ]; then
    exec "$BIN" supervisor "$@"
fi
if [ -f "$FALLBACK" ]; then
    exec /system/bin/sh "$FALLBACK" "$@"
fi
echo "megadaemon-supervisor: ERROR: no binary at $BIN and no fallback at $FALLBACK" >&2
exit 70
