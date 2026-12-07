#!/system/bin/sh
# DIAGNOSIS of the mobile phone via the Drive bus (read only).
# Guard: if it's not the cell phone, it doesn't do anything.
[ -d /data/adb/megadaemon ] || { echo "NO_ES_MOVIL"; exit 0; }

echo "=== loadavg ==="
cat /proc/loadavg
echo "=== uptime/mem ==="
cat /proc/uptime
grep -E "MemTotal|MemAvailable" /proc/meminfo 2>/dev/null

echo "=== procesos del stack ==="
for p in /proc/[0-9]*; do
  c=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null)
  case "$c" in
    *megadaemon-core*|*99-megadaemon*|*97-megadaemon*|*98-cloudflared*|*cloudflared*|*tunnel-watchdog*)
      case "$c" in
        *"tr "*) : ;;   # el propio bucle de diagnóstico
        *) echo "$(basename "$p") $c" ;;
      esac ;;
  esac
done

echo "=== estado (ficheros) ==="
ls -l /data/adb/megadaemon/state/ 2>/dev/null | head -25
echo "=== prefijo ==="
ls -l /data/adb/megadaemon/ 2>/dev/null | head -25

echo "=== tunnel.url ==="
cat /data/adb/megadaemon/tunnel.url 2>/dev/null; echo
cat /data/adb/megadaemon/state/tunnel.url 2>/dev/null; echo

echo "=== logs ==="
for f in /data/adb/megadaemon/logs/tunnel.log /data/adb/megadaemon/logs/tunnel-watchdog.log /data/adb/megadaemon/logs/daemon.log /data/adb/megadaemon/logs/supervisor.log; do
  echo "--- $f"; tail -n 15 "$f" 2>/dev/null
done

echo "=== token gh ==="
ls -l /data/adb/megadaemon/.gh_token 2>/dev/null || echo "NO_HAY_TOKEN"

echo "=== binario ==="
ls -l /data/adb/megadaemon/megadaemon-core 2>/dev/null
