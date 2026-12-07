#!/system/bin/sh
# =============================================================================
# 98-cloudflared.sh — TUNNEL, now in RUST
# -----------------------------------------------------------------------------
# MEASURED (2026-12-04, the boss): the tunnel (cloudflared + the watchdog + the
# channel post) were 460 + 528 shell lines; its Rust equivalent already
# existe (`movil/supervisor.rs::correr_tunel`, con `asegurar_tunel` y
# `publicar_canal`).  Ahora es `megadaemon-core tunel`.
# REVERSIBLE: with MD_TUNEL_SHELL=1, or without binary, the full script is used.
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
