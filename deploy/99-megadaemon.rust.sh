#!/system/bin/sh
# =============================================================================
# 99-megadaemon.sh — the mobile SUPERVISOR, now in RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, the boss: "replace the shell with Rust and integrate it into
# MegaDaemon"): this file was 1,927 shell lines that reimplemented,
# en shell, lo que `movil/supervisor.rs` ya hace en Rust (arrancar el daemon,
# auto-rollback, power policy, log rotation, log pruning
# caches, tunneling, and channel publishing).
#
# Ahora el supervisor es `megadaemon-core supervisor`: cero forks, cero
# external dependencies and the same binary that serves the cockpit.
#
# REVERSIBLE: if the binary is not there, or if the shell is requested with
# MD_SUPERVISOR_SHELL=1, the full script is used, which follows in the prefix.
# =============================================================================
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"

if [ -x "$BIN" ] && [ "${MD_SUPERVISOR_SHELL:-0}" != "1" ]; then
    exec "$BIN" supervisor "$@"
fi

# Respaldo: el supervisor de shell completo (en el prefijo, no en service.d,
# so Magisk doesn't run it on its own).
if [ -f "$PREFIX/99-megadaemon.sh.completo" ]; then
    exec /system/bin/sh "$PREFIX/99-megadaemon.sh.completo" "$@"
fi
echo "megadaemon: sin binario en $BIN y sin respaldo en $PREFIX" >&2
exit 0
