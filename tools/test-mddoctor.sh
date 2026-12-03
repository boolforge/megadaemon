#!/usr/bin/env sh
# =============================================================================
# test-mddoctor.sh — banco de pruebas del núcleo forense en C (mddoctor)
# =============================================================================
#
#   POR QUÉ ESTE SCRIPT EXISTE
#   --------------------------
#   `mddoctor` se publica en el móvil y se usa CUANDO el daemon está roto.
#   Si su SHA-256 o su cliente HTTP estuvieran mal, el verificador de "la
#   build en servicio es la nueva" daría una falsa confianza: PEOR que no
#   verificar.  Por eso el banco contrasta el hash contra `sha256sum`, el
#   cliente HTTP contra un servidor real y el parser del túnel contra un log
#   con trampas (api.trycloudflare.com NO es un túnel).
#
#   No necesita red: el servidor es un python local.
#
#   USO:  tools/test-mddoctor.sh
#   SALIDA: 0 si todo verde; 1 si hay algun fallo.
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

# Un tunnel.log con trampas: la API de Cloudflare NO es un túnel y hay dos
# candidatos buenos (el que vale es el ÚLTIMO, como el `tail -1` del script).
mkdir -p "$TMP/prefix/state" "$TMP/service"
cat > "$TMP/prefix/tunnel.log" <<'EOF'
2026-11-20T10:00:00Z | url: https://api.trycloudflare.com/tunnel
2026-11-20T10:00:01Z | url: https://abc-def.trycloudflare.com
2026-11-20T10:05:00Z | url: https://segundo-tunel.trycloudflare.com
EOF
printf 'https://abc-def.trycloudflare.com\n' > "$TMP/prefix/tunnel.url"
printf '#!/system/bin/sh\n' > "$TMP/service/99-megadaemon.sh"
printf '#!/system/bin/sh\n' > "$TMP/service/97-megadaemon-keeper.sh"

# --- Servidor HTTP de prueba ----------------------------------------------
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
# Espera activa: si el servidor no levanta, el test diria que el HTTP falla
# y no que el banco esta mal preparado.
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
# Un ELF de verdad para probar la cabecera (el propio binario sirve).
cp "$TMP/test" "$TMP/elf_real"
MDDOCTOR_TEST_FIX="$TMP" MDDOCTOR_TEST_PORT="$PUERTO" "$TMP/test"

# --- GATE DE TAMAÑO -------------------------------------------------------
# El usuario fijó un tope ESTRICTO de 100 KB para el binario forense (va al
# movil con un `cat`, y el movil es el que tiene la RAM justa).
# MEASURED 2026-11-27: 43.576 B con los flags optimizados.
# Los MISMOS flags que tools/build-mddoctor.sh: si el gate midiera con otros,
# mediria un binario que no existe.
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
# averiado) no reparaba NADA: solo volvia a auditar.  Este test lo fija.
#
# Es HERMETICO: `MDDOCTOR_PREFIX` y `MDDOCTOR_SERVICE_D` apuntan al
# laboratorio, y el directorio de servicio está VACIO (con un supervisor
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
# (Si hay un megadaemon-core vivo en esta maquina, el plan lo mataria:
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

# --- la resolución de las rutas (MEASURED 2026-12-01, móvil del jefe) ---------
# FALLA CON EL CÓDIGO VIEJO: el estado por defecto era
# `/data/user/0/com.agy/files/state` (le faltaba el componente `megadaemon/`)
# y el prefijo por defecto era `/data/local/tmp/megadaemon` (que Android
# borra al reiniciar).  En el móvil real eso daba "sin canal", "sin
# tunnel.url" y "no hay binario" con el móvil SANO: falsos negativos que
# mandaban al rescate a "reparar" lo que no estaba roto.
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

# --- el AUTOTEST: un DIRECTORIO no es una sonda rota (MEASURED 2026-12-01) ---
# FALLA CON EL CÓDIGO VIEJO: el autotest leía sus rutas con `open`+`read`; en
# un DIRECTORIO (`/sys/class/thermal`, ...) `read` falla con EISDIR => las
# tres sondas de /sys salían "rotas" SIEMPRE.  En el móvil del jefe eso fue
# "autotest: 6/9 sondas responden" y el código de salida 1 (fallo) aunque el
# forense funcionara (el doctor sí leía la térmica y la batería: leía los
# FICHEROS de dentro).  Un directorio EXISTE: lo que tiene que poder leerse
# es un FICHERO.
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

# --- la URL BOGUS del túnel no se da por buena (MEASURED 2026-12-01) --------
# `state/tunnel.url` llegó a valer "https://api.trycloudflare.com" (la URL
# de la API de Cloudflare, NO un túnel) y el doctor lo daba por BUENO
# ("OK · URL del tunel publicada").  Ahora tiene que salir como CRÍTICO.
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
