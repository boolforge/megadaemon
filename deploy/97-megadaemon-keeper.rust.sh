#!/system/bin/sh
# =============================================================================
# 97-megadaemon-keeper.sh — the supervisor KEEPER, now in RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, the boss): the keeper (the guardian who kills duplicates and
# relaunch the supervisor) was in shell and its Rust equivalent already exists
# (`movil/keeper.rs::correr`).  Ahora es `megadaemon-core keeper`.
# REVERSIBLE: with MD_KEEPER_SHELL=1, or without binary, the full script is used.
# =============================================================================
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"

if [ -x "$BIN" ] && [ "${MD_KEEPER_SHELL:-0}" != "1" ]; then
    exec "$BIN" keeper "$@"
fi

if [ -f "$PREFIX/97-megadaemon-keeper.sh.completo" ]; then
    exec /system/bin/sh "$PREFIX/97-megadaemon-keeper.sh.completo" "$@"
fi
exit 0
