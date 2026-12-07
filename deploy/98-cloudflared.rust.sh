#!/system/bin/sh
# 98-cloudflared.rust.sh — the TUNNEL launcher (the logic is Rust)
# MEASURED (2026-12-04, the boss): the tunnel (cloudflared + the watchdog + the
# channel post) was 460 + 528 shell lines; its Rust equivalent already exists
# (`movil/supervisor.rs::correr_tunel`).  Now `megadaemon-core tunel`.
# REVERSIBLE: with MD_TUNEL_SHELL=1, or without the binary, the full script is
# used (it is kept in the prefix).
# EXIT CODES (a failure NEVER exits 0): 0 = it ran (or the shell fallback took
# over); 70 = neither the binary nor the fallback is there.
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
BIN="$PREFIX/megadaemon-core"
FALLBACK="$PREFIX/98-cloudflared.sh.completo"
if [ -x "$BIN" ] && [ "${MD_TUNEL_SHELL:-0}" != "1" ]; then
    exec "$BIN" tunel "$@"
fi
if [ -f "$FALLBACK" ]; then
    exec /system/bin/sh "$FALLBACK" "$@"
fi
echo "megadaemon-tunnel: ERROR: no binary at $BIN and no fallback at $FALLBACK" >&2
exit 70
