#!/usr/bin/env sh
# =============================================================================
# test-mddoctor.sh — forensic core testbench in C (mddoctor)
# =============================================================================
#
# WHY THIS SCRIPT EXISTS
#   --------------------------
#   `mddoctor` se publica en el móvil y se usa CUANDO el daemon está roto.
# If your SHA-256 or HTTP client were wrong, the
# build in service is the new" would give false confidence: WORSE than not
# verify.  That's why the bank checks the hash against `sha256sum`, the
# HTTP client against a real server and the tunnel parser against a log
# with traps (api.trycloudflare.com is NOT a tunnel).
#
# No network needed: the server is a local python.
#
#   USO:  tools/test-mddoctor.sh
# OUTPUT: 0 if all green; 1 if there is any error.
# =============================================================================

set -eu
RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
TMP="${TMPDIR:-/tmp}/mddoctor-t$$"
PUERTO="${MDDOCTOR_TEST_PORT:-18099}"
mkdir -p "$TMP"
trap 'rm -rf "$TMP"; [ -n "${SRV_PID:-}" ] && kill "$SRV_PID" 2>/dev/null || true' EXIT

CC="${CC:-gcc}"

# --- Fixtures --------------------------------------------------------------
: > "$TMP/vacio"
printf 'abc' > "$TMP/abc"
head -c 100000 /dev/urandom > "$TMP/grande"
i=1
: > "$TMP/lineas"
while [ "$i" -le 20 ]; do echo "linea$i" >> "$TMP/lineas"; i=$((i + 1)); done

# A trapped tunnel.log - Cloudflare API is NOT a tunnel and there are two
# good candidates (the one that counts is the LAST one, like the `tail -1` of the script).
mkdir -p "$TMP/prefix/state" "$TMP/service"
cat > "$TMP/prefix/tunnel.log" <<'EOF'
2026-11-20T10:00:00Z | url: https://api.trycloudflare.com/tunnel
2026-11-20T10:00:01Z | url: https://abc-def.trycloudflare.com
2026-11-20T10:05:00Z | url: https://segundo-tunel.trycloudflare.com
EOF
printf 'https://abc-def.trycloudflare.com\n' > "$TMP/prefix/tunnel.url"
printf '#!/system/bin/sh\n' > "$TMP/service/99-megadaemon.sh"
printf '#!/system/bin/sh\n' > "$TMP/service/97-megadaemon-keeper.sh"

# --- Test HTTP Server ----------------------------------------------
cat > "$TMP/srv.py" <<EOF
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        b = json.dumps({"status": "ok", "build": {"short": "abc1234", "sha": "deadbeef"}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)
    def log_message(self, *a):
        pass
HTTPServer(("127.0.0.1", $PUERTO), H).serve_forever()
EOF
python3 "$TMP/srv.py" &
SRV_PID=$!
# Active wait: if the server does not wake up, the test would say that the HTTP fails
# and not that the bank is poorly prepared.
i=0
while [ "$i" -lt 40 ]; do
    if python3 -c "import socket,sys; s=socket.socket(); s.settimeout(0.3); sys.exit(0 if s.connect_ex(('127.0.0.1',$PUERTO))==0 else 1)"; then
        break
    fi
    i=$((i + 1))
    sleep 0.1
done

# --- Compilar y ejecutar ---------------------------------------------------
"$CC" -O2 -Wall -o "$TMP/test" "$RAIZ/tools/test-mddoctor.c"
# A real ELF to test the header (the binary itself works).
cp "$TMP/test" "$TMP/elf_real"
MDDOCTOR_TEST_FIX="$TMP" MDDOCTOR_TEST_PORT="$PUERTO" "$TMP/test"

# --- GATE DE TAMAÑO -------------------------------------------------------
# The user set a STRICT limit of 100 KB for the forensic binary (goes to
# cell phone with a `cat`, and the cell phone is the one that has just the right amount of RAM).
# MEASURED 2026-11-27: 43,576 B with optimized flags.
# The SAME flags as tools/build-mddoctor.sh: if the gate measured with others,
# It would measure a binary that does not exist.
"$CC" -O2 -s -flto -ffunction-sections -fdata-sections -Wl,--gc-sections \
    -fmerge-all-constants -fno-ident -fno-plt -Wl,--as-needed \
    -fno-unwind-tables -fno-asynchronous-unwind-tables -Wl,-z,noseparate-code \
    -o "$TMP/md" "$RAIZ/tools/mddoctor.c"
TAM=$(wc -c < "$TMP/md")
echo "mddoctor: $TAM B (tope: 102400 B)"
if [ "$TAM" -gt 102400 ]; then
    echo "FALLO: mddoctor pesa $TAM B y el tope es 102400 B" >&2
    exit 1
fi

# --- `todo --apply`: REPARA, RECUPERA y RE-AUDITA --------------------------
# MEASURED (2026-12-01): la rama `todo` del CLI leia `--apply` pero NO lo
# usaba => `mddoctor todo --apply` (el comando del rescate del movil
# broken) did not repair ANYTHING: it only audited again.  This test fixes it.
#
# Es HERMETICO: `MDDOCTOR_PREFIX` y `MDDOCTOR_SERVICE_D` apuntan al
# laboratory, and the service directory is EMPTY (with a supervisor
# presente, `--apply` lo relanzaria de verdad).
mkdir -p "$TMP/servicio_vacio" "$TMP/state_apply"
printf '#!/bin/sh\nexit 0\n' > "$TMP/prefix/megadaemon-core"
chmod 755 "$TMP/prefix/megadaemon-core"

MD_TODO="MDDOCTOR_PREFIX=$TMP/prefix MDDOCTOR_SERVICE_D=$TMP/servicio_vacio MEGADAEMON_STATE_DIR=$TMP/state_apply"

# `todo` a secas NO repara.
SIN_APPLY="$(env $MD_TODO "$TMP/md" todo 2>&1 || true)"
case "$SIN_APPLY" in
  *REPARACION*|*RECUPERACION*)
    echo "FALLO: 'mddoctor todo' (sin --apply) esta reparando" >&2
    exit 1 ;;
  *) echo "ok: 'todo' sin --apply no repara" ;;
esac

# `todo --apply` repara, recupera y vuelve a auditar.
# (If there is a live megaemon-core on this machine, the plan would kill it:
#  no se prueba en ese caso.)
if ps -A -o ARGS 2>/dev/null | grep -q '[m]egadaemon-core'; then
  echo "ok: hay un megadaemon-core vivo: se omite 'todo --apply' (el plan lo mataria)"
else
  CON_APPLY="$(env $MD_TODO "$TMP/md" todo --apply 2>&1 || true)"
  case "$CON_APPLY" in
    *REPARACION*) echo "ok: 'todo --apply' repara" ;;
    *) echo "FALLO: 'todo --apply' no repara" >&2; exit 1 ;;
  esac
  case "$CON_APPLY" in
    *RECUPERACION*) echo "ok: 'todo --apply' recupera" ;;
    *) echo "FALLO: 'todo --apply' no recupera" >&2; exit 1 ;;
  esac
fi

# --- the resolution of the routes (MEASURED 2026-12-01, mobile boss) ---------
# FAILURE WITH OLD CODE: the default state was
# `/data/user/0/com.agy/files/state` (le faltaba el componente `megadaemon/`)
# y el prefijo por defecto era `/data/local/tmp/megadaemon` (que Android
# erased on reboot).  On the real mobile that said "no channel", "no
# tunnel.url" and "there is no binary" with the SANO mobile: false negatives that
# They sent the rescue to "repair" what was not broken.
#
# Aquí: con `MDDOCTOR_PREFIX` puesto y SIN `MEGADAEMON_STATE_DIR`, el estado
# que se mira tiene que ser `<prefijo>/state`.
RUTAS="$(
  MDDOCTOR_PREFIX="$TMP/prefix" \
  MDDOCTOR_SERVICE_D="$TMP/service" \
  env -u MEGADAEMON_STATE_DIR \
  "$TMP/md" doctor 2>&1 || true
)"
case "$RUTAS" in
  *"$TMP/prefix/state"*) echo "ok: el estado se resuelve en <prefijo>/state" ;;
  *) echo "FALLO: el estado no se resuelve en <prefijo>/state" >&2
     printf '%s\n' "$RUTAS" | grep -i "estado" >&2 || true
     exit 1 ;;
esac
case "$RUTAS" in
  *com.agy*) echo "FALLO: el estado apunta a la ruta de la app (le falta megadaemon/)" >&2; exit 1 ;;
  *) echo "ok: el estado NO es la ruta de la app" ;;
esac

# Y el binario en servicio se busca en el prefijo (no en el legacy).
BINARIO="$(
  MDDOCTOR_PREFIX="$TMP/prefix" \
  MDDOCTOR_SERVICE_D="$TMP/service" \
  env -u MEGADAEMON_STATE_DIR \
  "$TMP/md" repair 2>&1 || true
)"
case "$BINARIO" in
  *"binario: $TMP/prefix/megadaemon-core"*)
    echo "ok: el binario se busca en el prefijo" ;;
  *)
    echo "FALLO: el binario no se busca en el prefijo" >&2
    printf '%s\n' "$BINARIO" | grep -i "binario" >&2 || true
    exit 1 ;;
esac

# --- the SELF-TEST: a DIRECTORY is not a broken probe (MEASURED 2026-12-01) ---
# FALLA CON EL CÓDIGO VIEJO: el autotest leía sus rutas con `open`+`read`; en
# un DIRECTORIO (`/sys/class/thermal`, ...) `read` falla con EISDIR => las
# three /sys probes ALWAYS came out "broken".  On the boss's cell phone that was
# "autotest: 6/9 probes respond" and the exit code 1 (failure) although the
# forensic work (the doctor did read the thermal and the battery: he read the
# FILES inside).  A directory EXISTS: what must be readable
# It is a FILE.
AUTOTEST="$("$TMP/md" selftest 2>&1 || true)"
case "$AUTOTEST" in
  *"[FALLO] power_supply"*)
    echo "FALLO: el autotest cuenta un DIRECTORIO como sonda rota" >&2
    printf '%s\n' "$AUTOTEST" >&2
    exit 1 ;;
  *) echo "ok: el autotest no cuenta los directorios como sondas rotas" ;;
esac
case "$AUTOTEST" in
  *"[ OK  ] thermal"*)
    echo "ok: la sonda thermal (/sys/class/thermal) responde" ;;
  *)
    echo "FALLO: la sonda thermal no responde (es un directorio: debe EXISTIR, no leerse)" >&2
    printf '%s\n' "$AUTOTEST" >&2
    exit 1 ;;
esac

# --- the BOGUS URL of the tunnel is not accepted (MEASURED 2026-12-01) --------
# `state/tunnel.url` llegó a valer "https://api.trycloudflare.com" (la URL
# of the Cloudflare API, NOT a tunnel) and the doctor thought it was GOOD
# ("OK · Tunnel URL published").  Now you have to come out as CRITICAL.
mkdir -p "$TMP/state_bogus"
printf 'https://api.trycloudflare.com\n' > "$TMP/state_bogus/tunnel.url"
BOGUS="$(
  MDDOCTOR_PREFIX="$TMP/prefix" \
  MDDOCTOR_SERVICE_D="$TMP/service" \
  MEGADAEMON_STATE_DIR="$TMP/state_bogus" \
  "$TMP/md" doctor 2>&1 || true
)"
case "$BOGUS" in
  *"NO es una URL de tunel"*)
    echo "ok: la URL de la API de Cloudflare NO se da por un túnel" ;;
  *)
    echo "FALLO: la URL de la API de Cloudflare se da por un túnel válido" >&2
    printf '%s\n' "$BOGUS" | grep -i "tunel" >&2 || true
    exit 1 ;;
esac
