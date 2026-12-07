#!/system/bin/sh
# =============================================================================
# 99-megadaemon.sh — el SUPERVISOR del móvil, ahora en RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, el jefe: «sustituye el shell por Rust e intégralo en
# MegaDaemon»): este fichero eran 1.927 líneas de shell que reimplementaban,
# en shell, lo que `movil/supervisor.rs` ya hace en Rust (arrancar el daemon,
# el auto-rollback, la política de energía, la rotación del log, la poda de
# cachés, el túnel y la publicación del canal).
#
# Ahora el supervisor es `megadaemon-core supervisor`: cero forks, cero
# dependencias externas y el mismo binario que sirve el cockpit.
#
# REVERSIBLE: si el binario no está, o si se pide el shell con
# MD_SUPERVISOR_SHELL=1, se usa el script completo, que sigue en el prefijo.
# =============================================================================
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"

if [ -x "$BIN" ] && [ "${MD_SUPERVISOR_SHELL:-0}" != "1" ]; then
    exec "$BIN" supervisor "$@"
fi

# Respaldo: el supervisor de shell completo (en el prefijo, no en service.d,
# para que Magisk no lo ejecute por su cuenta).
if [ -f "$PREFIX/99-megadaemon.sh.completo" ]; then
    exec /system/bin/sh "$PREFIX/99-megadaemon.sh.completo" "$@"
fi
echo "megadaemon: sin binario en $BIN y sin respaldo en $PREFIX" >&2
exit 0
