#!/system/bin/sh
# 97-megadaemon-keeper.rust.sh — the KEEPER launcher (the logic is Rust)
# MEASURED (2026-12-04, the boss): the keeper (the guardian that kills the
# duplicates and relaunches the supervisor) was shell and its Rust equivalent
# already exists (`movil/keeper.rs::correr`).  Now `megadaemon-core keeper`.
# REVERSIBLE: with MD_KEEPER_SHELL=1, or without the binary, the full script
# is used (it is kept in the prefix).
# EXIT CODES (a failure NEVER exits 0): 0 = it ran (or the shell fallback took
# over); 70 = neither the binary nor the fallback is there.
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"
FALLBACK="$PREFIX/97-megadaemon-keeper.sh.completo"
if [ -x "$BIN" ] && [ "${MD_KEEPER_SHELL:-0}" != "1" ]; then
    exec "$BIN" keeper "$@"
fi
if [ -f "$FALLBACK" ]; then
    exec /system/bin/sh "$FALLBACK" "$@"
fi
echo "megadaemon-keeper: ERROR: no binary at $BIN and no fallback at $FALLBACK" >&2
exit 70
