#!/usr/bin/env bash
# launch_ls_online.sh — starts the REAL Language Server against the REAL endpoint
# from Google, with a local forwarder that imposes cadence, stop and stop.
#
# DIFERENCIA CON launch_ls.sh (que es 100% local y no toca la red):
#   - el servidor local es `online_forwarder.mjs`, que reenvía a
# cloudcode-pa.googleapis.com with human rhythm and only for routes
#     /v1internal:* ;
# - the rest of the LS destinations are pointed to CLOSED loopback ports
# (analytics, inference) or to loopback with the prefix blade:
#     => **la única vía de salida del proceso es el forwarder**.
# - the actual OAuth token is installed on an isolated HOME.
#
# USO
#   bash launch_ls_online.sh --port 8090 --timeout 180 \
#        --token-file /ruta/token.json --min-interval 25 --max-requests 10
set -uo pipefail

ROOT="/workspace/antigravity"
LS_BIN="${LS_BIN:-/workspace/agy-re/liblanguage_server.so}"
PORT="${PORT:-8090}"
TIMEOUT="${TIMEOUT:-180}"
EXTRA="${EXTRA:-}"
OUTDIR="$ROOT/recon/testruns"
LOCAL="${LOCAL:-/tmp/agy-harness}"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)

while [ $# -gt 0 ]; do
  case "$1" in
    --ls) LS_BIN="$2"; shift 2;;
    --port) PORT="$2"; shift 2;;
    --extra) EXTRA="$2"; shift 2;;
    --timeout) TIMEOUT="$2"; shift 2;;
    --token-file) TOKEN_FILE="$2"; export TOKEN_FILE; shift 2;;
    --out) LOG_OVERRIDE="$2"; export LOG_OVERRIDE; shift 2;;
    --home) HOME_OVERRIDE="$2"; export HOME_OVERRIDE; shift 2;;
    --min-interval) MIN_INTERVAL="$2"; shift 2;;
    --max-requests) MAX_REQUESTS="$2"; shift 2;;
    --upstream-host) UP_HOST="$2"; shift 2;;
    --upstream-base) UP_BASE="$2"; shift 2;;
    --forward-log) FWD_OVERRIDE="$2"; shift 2;;
    *) echo "opción desconocida: $1" >&2; exit 2;;
  esac
done

MIN_INTERVAL="${MIN_INTERVAL:-25}"
MAX_REQUESTS="${MAX_REQUESTS:-10}"
UP_HOST="${UP_HOST:-cloudcode-pa.googleapis.com}"
UP_BASE="${UP_BASE:-https://$UP_HOST}"

mkdir -p "$OUTDIR" "$LOCAL"
LOG="${LOG_OVERRIDE:-$OUTDIR/ls_online_$STAMP.log}"
FWD="${FWD_OVERRIDE:-$OUTDIR/online_forward_$STAMP.jsonl}"

# --- copia local del binario y del sysroot (requisitos medidos) -------------
if [ ! -x "$LOCAL/language_server" ] || [ "$LS_BIN" -nt "$LOCAL/language_server" ]; then
  cp -f "$LS_BIN" "$LOCAL/language_server" || exit 1
fi
chmod +x "$LOCAL/language_server"
if [ ! -d "$LOCAL/sysroot/lib/aarch64-linux-gnu" ]; then
  mkdir -p "$LOCAL/sysroot"
  cp -a "$ROOT/runtime/qemu/sysroot/." "$LOCAL/sysroot/" || exit 1
fi

# --- forwarder (ÚNICA vía de salida) --------------------------------------
node "$ROOT/tools/agy_harness/online_forwarder.mjs" \
  --port "$PORT" --upstream-host "$UP_HOST" --upstream-base "$UP_BASE" \
  --min-interval "$MIN_INTERVAL" --max-requests "$MAX_REQUESTS" \
  --out "$FWD" > "$OUTDIR/forwarder_$STAMP.log" 2>&1 &
FWD_PID=$!
sleep 1
if ! kill -0 $FWD_PID 2>/dev/null; then
  echo "FALLO: el forwarder no arranca" >&2
  cat "$OUTDIR/forwarder_$STAMP.log" >&2
  exit 1
fi
# listo = el puerto acepta conexiones
for i in $(seq 1 20); do
  if (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null; then exec 3<&- 3>&-; break; fi
  sleep 0.5
done
echo "== forwarder listo en 127.0.0.1:$PORT -> $UP_BASE (intervalo ${MIN_INTERVAL}s, tope $MAX_REQUESTS)"
echo "== registro de tráfico real: $FWD"

# --- HOME isolated with the actual token ---------------------------------------
export HOME="${HOME_OVERRIDE:-$LOCAL/home-online}"
rm -rf "$HOME/.gemini"
mkdir -p "$HOME/.gemini"
if [ -n "${TOKEN_FILE:-}" ]; then
  install -m 600 "$TOKEN_FILE" "$HOME/.gemini/jetski-standalone-oauth-token"
  echo "== token REAL instalado en el HOME aislado"
else
  echo "FALLO: hace falta --token-file" >&2
  kill $FWD_PID 2>/dev/null
  exit 1
fi

ARGS=(
  --standalone
  --override_ide_name antigravity
  --subclient_type hub
  --override_ide_version 2.4.1
  --override_user_agent_name antigravity
  --api_server_url "http://127.0.0.1:$PORT"
  --cloud_code_endpoint "http://127.0.0.1:$PORT"
  --analytics_server_url "http://127.0.0.1:1"
  --inference_api_server_url "http://127.0.0.1:1"
  --generative_service_addr "blade:127.0.0.1:443"
  --disable_telemetry
  --http_server_port 0
  --https_server_port 0
  --csrf_token local-harness
  --app_data_dir antigravity
  --enable_sidecars
)
[ -n "$EXTRA" ] && ARGS+=($EXTRA)

echo "== flags: ${ARGS[*]}"
timeout "$TIMEOUT" script -qec \
  "qemu-aarch64-static -L '$LOCAL/sysroot' '$LOCAL/language_server' ${ARGS[*]}" /dev/null \
  > "$LOG" 2>&1
RC=$?
sleep 1
kill -TERM $FWD_PID 2>/dev/null
wait $FWD_PID 2>/dev/null

echo "== rc=$RC  log=$LOG"
echo "== tráfico REAL reenviado (sólo /v1internal:*):"
python3 - "$FWD" <<'PY'
import json,sys
p=sys.argv[1]; fwd=0; blk=0
try:
    for line in open(p,encoding="utf-8"):
        line=line.strip()
        if not line: continue
        r=json.loads(line)
        k=r.get("kind")
        if k=="forward":
            fwd+=1
            print("  #%d %s %s -> %s (%s ms, %s B)" % (
                fwd, r["method"], r["path"], r["status"], r["latency_ms"], r["resp_bytes"]))
        elif k=="blocked":
            blk+=1
            print("  [BLOQUEADA local] %s %s (%s)" % (r["method"], r["path"], r["reason"]))
        elif k=="abort_trigger":
            print("  [PARADA AUTOMATICA] upstream %s" % r["status"])
except FileNotFoundError:
    print("  (sin registro)")
print("  total reenviadas=%d  bloqueadas=%d" % (fwd, blk))
PY
echo "== primeras lineas del log del LS:"
head -6 "$LOG" 2>/dev/null
exit 0
