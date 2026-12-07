#!/system/bin/sh
# ---------------------------------------------------------------------------
# KIT DE RECUPERACIÓN (Samsung / primary) — OOM killer se llevó daemon y túneles
#
# Run as root on mobile:
#     su -mm -c 'sh /data/local/tmp/megadaemon/recover_channels.sh'
#
# RULES (of the coordination bus, to avoid stepping on another agent):
# * DOES NOT restart the daemon if /health already responds 200 → only restarts
# cloudflared; if the daemon is dead, it does relaunch the supervisor.
#   * NO toca ni borra board.sqlite (5 tasks + 1 instancia + 7 eventos).
# * The tunnel URL is EXTRACTED from tunnel.log (cloudflared prints it there),
# it is never invented: it is written in a loop every 15 s until it appears.
# What does it do: live daemon? → relaunches cloudflared (9090) and legacy (8765)
#   si faltan → escribe tunnel.url / tunnel8765.url → imprime el estado.
# ---------------------------------------------------------------------------
# MEASURED (2026-12-01): the prefix was LEGACY (/data/local/tmp), which Android
# BORRA al reiniciar => el tunnel.url se escribía donde el daemon NO lo lee.
LOG="${MEGADAEMON_PREFIX:-/data/local/tmp/megadaemon}"
CF="${CF:-$LOG/cloudflared}"
[ -x "$CF" ] || CF=/data/adb/megadaemon/cloudflared
[ -x "$CF" ] || CF=/data/data/com.termux/files/usr/bin/cloudflared
SUP="${MEGADAEMON_SERVICE_D:-/data/adb/service.d}/99-megadaemon.sh"
URL_RE='https://[a-z0-9-]*\.trycloudflare\.com'

mkdir -p "$LOG" 2>/dev/null

listening() {
  # 9090 = 0x2382 ; 8765 = 0x2235  (lee /proc, sin forks)
  grep -q ':2382 ' /proc/net/tcp 2>/dev/null || grep -q ':2382 ' /proc/net/tcp6 2>/dev/null
}

# --- 1) ¿daemon vivo? -------------------------------------------------------
echo "== 1) daemon =="
if listening; then
  DAEMON_UP=1
  echo "   9090 escuchando → NO se toca el daemon (otro agente podría estar desplegando)"
else
  DAEMON_UP=0
  echo "   9090 mudo → hay que relanzar el supervisor"
fi

# --- 2) supervisor -----------------------------------------------------------
if [ "$DAEMON_UP" = "0" ] && [ -f "$SUP" ]; then
  echo "== 2) supervisor =="
  setsid sh "$SUP" >/dev/null 2>&1 &
  echo "   lanzado: $SUP"
  i=0
  while [ $i -lt 30 ]; do
    listening && { echo "   daemon en 9090 ✓"; break; }
    sleep 1
    i=$((i + 1))
  done
fi

# --- 3) túneles -------------------------------------------------------------
echo "== 3) túneles =="
U=$(grep -o "$URL_RE" "$LOG/tunnel.log" 2>/dev/null | head -1)
if [ -z "$U" ] && [ -x "$CF" ]; then
  echo "   sin URL en tunnel.log → arrancando cloudflared (9090)"
  : > "$LOG/tunnel.url"
  setsid "$CF" tunnel --no-autoupdate --url http://127.0.0.1:9090 >"$LOG/tunnel.log" 2>&1 &
fi
# MEASURED (2026-11-23): The MCP is already served by the daemon on the SAME port as the
# cockpit (9090).  El 8765 no tiene NADIE escuchando => ese túnel no puede
# work and only consumes RAM (and heat) on the mobile.  By default it is NOT
# relaunches; can be forced with MD_MCP_LEGACY_TUNNEL=1.
if [ "${MD_MCP_LEGACY_TUNNEL:-0}" = "1" ]; then
  if ! pgrep -f "cloudflared.*8765" >/dev/null 2>&1 && [ -x "$CF" ]; then
    echo "   MCP legacy 8765 → relanzando (es OTRO cloudflared)"
    : > "$LOG/tunnel8765.url"
    setsid "$CF" tunnel --no-autoupdate --url http://127.0.0.1:8765 >"$LOG/tunnel8765.log" 2>&1 &
  fi
else
  pids=$(pgrep -f "cloudflared.*8765" 2>/dev/null)
  for p in $pids; do kill "$p" 2>/dev/null; done
  [ -n "$pids" ] && echo "   MCP legacy 8765 desactivado (nadie lo sirve); instances terminadas"
fi

# --- 4) tunnel.url from the log, looping every 15 s -------------------------
echo "== 4) tunnel.url =="
i=0
while [ $i -lt 8 ]; do
  U=$(grep -o "$URL_RE" "$LOG/tunnel.log" 2>/dev/null | head -1)
  if [ -n "$U" ]; then
    printf '%s\n' "$U" > "$LOG/tunnel.url"
    echo "   tunnel.url = $U"
    break
  fi
  sleep 15
  i=$((i + 1))
done
[ -n "$U" ] || echo "   aún sin URL: revisa $LOG/tunnel.log"

if [ "${MD_MCP_LEGACY_TUNNEL:-0}" = "1" ]; then
  U2=$(grep -o "$URL_RE" "$LOG/tunnel8765.log" 2>/dev/null | head -1)
  if [ -n "$U2" ]; then
    printf '%s\n' "$U2" > "$LOG/tunnel8765.url"
    echo "   tunnel8765.url = $U2"
  fi
fi

# --- 5) estado ---------------------------------------------------------------
echo "== 5) estado =="
free -m 2>/dev/null | head -3
echo "-- procesos --"
ps -A -o PID,ARGS 2>/dev/null | grep -E 'megadaemon|cloudflared' | grep -v grep | head -8
echo "-- puertos --"
ss -ltn 2>/dev/null | grep -E ':(80|3000|3030|8080|8090|8765|9090)' | head -12
echo "== FIN =="
