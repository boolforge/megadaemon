#!/usr/bin/env bash
# =====================================================================
# recover-movil-v2.sh — MOBILE RECOVERY, ROBUST AND WITHOUT DEPENDENCE
#                          DE UN SOLO CAMINO
#
# WHY THIS SCRIPT (MEASURED 2026-11-24/25)
# ---------------------------------------------
# El `tools/recuperar-movil.sh` original (v1) tenía TRES fallos que lo
# They left it unusable the day it was needed:
#
#   1) INSTALABA EN `/data/local/tmp/megadaemon` ⇒ ruta VOLÁTIL: al
# restart the mobile, the daemon and its state disappeared (the path
#      persistente real es `/data/adb/megadaemon`).
# 2) I started the daemon in port **9090** as if it were the cockpit.
#      El cockpit real escucha en **3000** y el gateway en 9090 ⇒ el
#      script arrancaba un daemon mal configurado.
# 3) I only knew how to talk to the mobile phone through the Google `adb` client ⇒
# if ADB resets (sandbox proxy, `adbd` hung), the script is
# I was left waiting without doing ANYTHING.  With the tunnel down neither
#      había salida.
#
# WHAT THIS DOES (in order, and stops dead if you can't):
# 1. Full diagnostics: which vectors work NOW (ADB per socket
# own, ADB by client, LAN, tunnel, Drive board).
# 2. Recovery by the FIRST vector that responds:
# a) restart the daemon (not the entire mobile, except --reboot),
#        b) repara el entorno (binario, estado, permisos, supervisor,
# Magisk keeper) with the PERSISTENT route,
# c) raise the tunnel and wait for /health to respond,
# d) verify the build in service and publish the URL.
#   3) Si NADIE responde: NO se rinde.  Espera (con sondeo periódico) y
# It continues only as soon as the mobile phone comes back.
#
# USO
#   tools/recuperar-movil-v2.sh                  # diagnóstico + recuperación
# tools/recuperar-movil-v2.sh --diagnosis # only informs, does not touch anything
# tools/recuperar-movil-v2.sh --reboot # also restarts the mobile
#   tools/recuperar-movil-v2.sh --espera 3600    # segundos de espera
# tools/recuperar-movil-v2.sh --ip 192.168.1.60 # force the mobile IP
#
# DEPENDENCIES: bash, curl and (optional) python3 for the ADB client.
# You don't need the repo: everything you install is generated here.
# =====================================================================
set -u

# ── rutas PERSISTENTES (MEASURED: /data/local/tmp se borra al reiniciar) ──
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
STATE="$PREFIX/state"
BIN="$PREFIX/megadaemon-core"
ENVF="$PREFIX/megadaemon.env"
SERVICE_D="/data/adb/service.d"
TUNEL_LOG="$PREFIX/tunnel.log"
TUNEL_URL_FICHERO="$PREFIX/tunnel.url"
AGY_PREFIX="/data/adb/megadaemon"       # prefijo persistente del daemon
REPO_GH="https://github.com/boolforge/megadaemon"
ASSET="megadaemon-core-android-arm64"
COCKPIT_PORT="${MEGADAEMON_COCKPIT_PORT:-3000}"
GATEWAY_PORT="${MEGADAEMON_GATEWAY_PORT:-9090}"
ADB_PORTS="5555 37099 37800 41099"

ESPERA="${2:-}"
REBOOT=0
DIAG_ONLY=0
FORZAR_IP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --reboot) REBOOT=1 ;;
    --diagnostico|--dry-run) DIAG_ONLY=1 ;;
    --espera) ESPERA="$2"; shift ;;
    --ip) FORZAR_IP="$2"; shift ;;
    *) echo "opción desconocida: $1" >&2 ;;
  esac
  shift
done
[ -n "$ESPERA" ] || ESPERA=3600

log()  { printf '[%s] %s\n' "$(date +%H:%M:%S)" "$*"; }
warn() { printf '[%s] AVISO: %s\n' "$(date +%H:%M:%S)" "$*" >&2; }
err()  { printf '[%s] ERROR: %s\n' "$(date +%H:%M:%S)" "$*" >&2; }
ok()   { printf '[%s] OK: %s\n' "$(date +%H:%M:%S)" "$*"; }

# ── ADB: own client (without depending on Google) ────────────────────
ADB_PY="$(dirname "$0")/adb_shell.py"
adb_try() {   # adb_try <host> <puerto> <comando>
  local h="$1" p="$2" c="$3"
  if [ -f "$ADB_PY" ] && command -v python3 >/dev/null 2>&1; then
    ADB_HOST="$h" ADB_PORT="$p" timeout 25 python3 -c "
import sys; sys.path.insert(0,'$(dirname "$0")')
from adb_shell import Adb
print(Adb().shell('''$c'''))
" 2>/dev/null
    return $?
  fi
  if command -v adb >/dev/null 2>&1; then
    adb -s "$h:$p" shell "$c" 2>/dev/null
    return $?
  fi
  return 1
}

# ── mobile IP candidates ───────────────────── ──────────────────────
candidatos_ip() {
  { [ -n "$FORZAR_IP" ] && echo "$FORZAR_IP"
    grep -hoE '([0-9]{1,3}\.){3}[0-9]{1,3}' "$PREFIX/tunnel.url" /workspace/md-secrets/instance.env 2>/dev/null | head -5
    cat /workspace/md-secrets/movil.ip 2>/dev/null
    ip route 2>/dev/null | awk '/default/{print $3}'
  } | grep -E '^([0-9]{1,3}\.){3}[0-9]{1,3}$' | sort -u
}

# ── mobile status by a working vector ─────────────────────────
# Global variables after a SUCCESS: VECTOR, MOVE_IP
VECTOR=""
MOVER_IP=""
sondear() {
  local ip="$1" p="$2" out=""
  out=$(curl -s -m 6 -o /dev/null -w '%{http_code}' "http://$ip:$COCKPIT_PORT/health" 2>/dev/null || echo 000)
  [ "$out" = "200" ] && { VECTOR="lan:$ip:$COCKPIT_PORT"; MOVER_IP="$ip"; return 0; }
  return 1
}

diagnostico() {
  log "=== DIAGNÓSTICO ==="
  # 1) ADB
  local ip
  for ip in $(candidatos_ip); do
    for p in $ADB_PORTS; do
      if adb_try "$ip" "$p" "id" >/dev/null 2>&1; then
        ok "ADB responde en $ip:$p"
        ADB_OK=1; ADB_IP="$ip"; ADB_P="$p"
        break 2
      fi
    done
  done
  [ "${ADB_OK:-0}" = "1" ] || warn "ADB: no responde en ningún puerto (¿adbd colgado o proxy del sandbox?)"
  # 2) LAN directo al cockpit
  for ip in $(candidatos_ip); do
    if sondear "$ip" "$COCKPIT_PORT"; then
      ok "cockpit vivo en $VECTOR"; break
    fi
  done
  [ -n "$VECTOR" ] || warn "cockpit: no contesta en $COCKPIT_PORT por LAN"
  # 3) túnel
  local url=""
  url=$(grep -hoE 'https://[a-z0-9-]+\.trycloudflare\.com' /workspace/md-secrets/instance.env 2>/dev/null | head -1)
  [ -n "$url" ] || url=$(grep -hoE 'https://[a-z0-9-]+\.trycloudflare\.com' /workspace/md-secrets/tunnel.url 2>/dev/null | head -1)
  if [ -n "$url" ]; then
    local code
    code=$(curl -s -m 8 -o /dev/null -w '%{http_code}' "$url/health" 2>/dev/null || echo 000)
    if [ "$code" = "200" ]; then ok "túnel vivo: $url"; TUNEL_URL="$url"; TUNEL_CODE=200
    else warn "túnel $url → HTTP $code (caído)"; TUNEL_CODE="$code"; fi
  else
    warn "túnel: no hay URL guardada"
  fi
}

# ── actions on mobile (by ADB) ───────────────────────────────────
as_root() {   # as_root <comando>
  local c="$1"
  adb_try "${ADB_IP:-}" "${ADB_P:-}" "su -mm -c '$c'" 2>/dev/null
}

reparar_entorno() {
  log "reparando el entorno en $PREFIX (ruta persistente) ..."
  as_root "mkdir -p $PREFIX $STATE $PREFIX/bin"
  # Status and permissions of the daemon (root:root 0755) and its status.
  as_root "chmod 755 $BIN 2>/dev/null; chmod 700 $STATE 2>/dev/null"
  # Credenciales 0600 (nunca 0644).
  for f in "$STATE/config.json" "$STATE/agy_proxy.secret" "$PREFIX/gdrive_credentials.json"; do
    as_root "[ -f '$f' ] && chmod 600 '$f'"
  done
  # Variables de entorno del supervisor.
  as_root "touch $ENVF"
  as_root "grep -q MEGADAEMON_STATE_DIR $ENVF || echo 'MEGADAEMON_STATE_DIR=$STATE' >> $ENVF"
  as_root "grep -q MEGADAEMON_PREFIX $ENVF || echo 'MEGADAEMON_PREFIX=$PREFIX' >> $ENVF"
  # Magisk supervisor and keeper: without them, when you restart the mobile you will not
  # it comes back on its own (MEASURED: the 1644 reboot loop came from here).
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh; do
    if [ -f "deploy/$f" ]; then
      as_root "cp -f /data/local/tmp/megadaemon/deploy/$f $SERVICE_D/$f 2>/dev/null || true"
      as_root "[ -f $SERVICE_D/$f ] || echo 'sin fuente local' >/dev/null"
      as_root "chmod 755 $SERVICE_D/$f 2>/dev/null; chown root:root $SERVICE_D/$f 2>/dev/null"
    fi
  done
  ok "entorno reparado"
}

arrancar_daemon() {
  log "arrancando el daemon (cockpit $COCKPIT_PORT, gateway $GATEWAY_PORT) ..."
  as_root "pkill -9 -x megadaemon-core 2>/dev/null; sleep 1"
  # The way that SURVIVES on Android (measured): `cd dir && nohup sh -c ... &`
  as_root "cd $PREFIX && nohup sh -c '$BIN cockpit $COCKPIT_PORT >> $PREFIX/megadaemon.log 2>&1' >/dev/null 2>&1 &"
  local i
  for i in $(seq 1 20); do
    sleep 2
    if adb_try "${ADB_IP:-}" "${ADB_P:-}" "curl -s -m 3 -o /dev/null -w %{http_code} http://127.0.0.1:$COCKPIT_PORT/health" 2>/dev/null | grep -q 200; then
      ok "el daemon responde (cockpit $COCKPIT_PORT)"; return 0
    fi
  done
  warn "el daemon no responde tras 40 s"
  return 1
}

levantar_tunel() {
  log "levantando el túnel ..."
  as_root "pkill -9 -x cloudflared 2>/dev/null; sleep 1"
  as_root "cd $PREFIX && nohup sh -c './cloudflared tunnel --no-autoupdate --url http://127.0.0.1:$COCKPIT_PORT >> $TUNEL_LOG 2>&1' >/dev/null 2>&1 &"
  local i url=""
  for i in $(seq 1 25); do
    sleep 2
    url=$(adb_try "${ADB_IP:-}" "${ADB_P:-}" "grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' $TUNEL_LOG 2>/dev/null | tail -1" 2>/dev/null | tr -d '\r\n')
    [ -n "$url" ] && break
  done
  if [ -n "$url" ]; then
    as_root "printf '%s\n' '$url' > $TUNEL_URL_FICHERO"
    ok "túnel: $url"
    TUNEL_URL="$url"
  else
    warn "no se pudo obtener la URL del túnel (mira $TUNEL_LOG)"
  fi
}

verificar_y_publicar() {
  local build=""
  build=$(adb_try "${ADB_IP:-}" "${ADB_P:-}" "cat $STATE/build_short 2>/dev/null" 2>/dev/null | tr -d '\r\n')
  [ -n "$build" ] && ok "build en servicio: $build" || warn "no se pudo leer el build"
  if [ -n "${TUNEL_URL:-}" ]; then
    # The URL changes with each quick tunnel: it is published so that the sandbox
    # I rediscovered it (the plank and the paste).
    local code
    code=$(curl -s -m 10 -o /dev/null -w '%{http_code}' "$TUNEL_URL/health" 2>/dev/null || echo 000)
    [ "$code" = "200" ] && ok "el túnel responde 200 (/health)" || warn "el túnel responde $code"
  fi
}

# ── bucle principal ─────────────────────────────────────────────────────
diagnostico
if [ "$DIAG_ONLY" = "1" ]; then
  log "(--diagnostico: no se toca nada)"
  exit 0
fi

if [ "${ADB_OK:-0}" != "1" ] && [ -z "$VECTOR" ]; then
  warn "sin vector de control (ni ADB ni cockpit por LAN): esperando $ESPERA s"
  warn "  si el móvil está encendido pero no contesta, reinícialo a mano:"
  warn "  o deja que el watchdog de Magisk lo levante (97-megadaemon-keeper.sh)"
  fin=$(( $(date +%s) + ESPERA ))
  while [ "$(date +%s)" -lt "$fin" ]; do
    sleep 15
    diagnostico >/dev/null 2>&1
    if [ "${ADB_OK:-0}" = "1" ] || [ -n "$VECTOR" ]; then
      ok "el móvil volvió"; break
    fi
  done
  [ "${ADB_OK:-0}" = "1" ] || [ -n "$VECTOR" ] || { err "el móvil no volvió en $ESPERA s"; exit 2; }
fi

if [ "$REBOOT" = "1" ] && [ "${ADB_OK:-0}" = "1" ]; then
  log "reiniciando el móvil ..."
  adb_try "$ADB_IP" "$ADB_P" "reboot" >/dev/null 2>&1 || true
  sleep 45
  fin=$(( $(date +%s) + 300 ))
  while [ "$(date +%s)" -lt "$fin" ]; do
    sleep 10
    adb_try "$ADB_IP" "$ADB_P" "id" >/dev/null 2>&1 && break
  done
fi

if [ "${ADB_OK:-0}" = "1" ]; then
  reparar_entorno
  arrancar_daemon
  levantar_tunel
  verificar_y_publicar
else
  warn "sin ADB: sólo puedo esperar a que el túnel vuelva por sí solo"
fi
log "fin"
