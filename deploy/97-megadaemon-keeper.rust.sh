#!/system/bin/sh
# =============================================================================
# 97-megadaemon-keeper.sh — el KEEPER del supervisor, ahora en RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, el jefe): el keeper (el guardián que mata duplicados y
# relanza el supervisor) estaba en shell y su equivalente Rust ya existe
# (`movil/keeper.rs::correr`).  Ahora es `megadaemon-core keeper`.
# REVERSIBLE: con MD_KEEPER_SHELL=1, o sin binario, se usa el script completo.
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
