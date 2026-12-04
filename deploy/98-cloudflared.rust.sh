#!/system/bin/sh
# =============================================================================
# 98-cloudflared.sh — el TÚNEL, ahora en RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, el jefe): el túnel (cloudflared + el watchdog + la
# publicación del canal) eran 460 + 528 líneas de shell; su equivalente Rust ya
# existe (`movil/supervisor.rs::correr_tunel`, con `asegurar_tunel` y
# `publicar_canal`).  Ahora es `megadaemon-core tunel`.
# REVERSIBLE: con MD_TUNEL_SHELL=1, o sin binario, se usa el script completo.
# =============================================================================
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"

if [ -x "$BIN" ] && [ "${MD_TUNEL_SHELL:-0}" != "1" ]; then
    exec "$BIN" tunel "$@"
fi

if [ -f "$PREFIX/98-cloudflared.sh.completo" ]; then
    exec /system/bin/sh "$PREFIX/98-cloudflared.sh.completo" "$@"
fi
exit 0
