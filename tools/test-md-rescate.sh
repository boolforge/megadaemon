#!/usr/bin/env bash
# ===========================================================================
# test-md-rescate.sh — banco del comando de RESCATE (deploy/md-rescate.sh)
# ===========================================================================
# POR QUÉ existe este banco: `md-rescate.sh` es el ÚNICO camino que hay para
# dejar vivo un móvil con el Termux averiado, SIN reiniciar.  Si se rompe, el
# jefe se queda sin móvil y sin forma de recuperarlo desde fuera (el ADB está
# bloqueado a nivel de `adbd`).
#
# Lo que falsea:
#   * un móvil entero en $LAB/phone (prefijo, estado, cloudflared, service.d);
#   * un `curl` FALSO en el PATH que imita a Google y a GitHub.
#
# Los escenarios (8):
#   1. el entorno local se repara: CF apunta al binario REAL, MAX_LOAD sube
#      y el tope de RSS del daemon se levanta;
#   2. un `tunnel.url` BOGUS ("api.trycloudflare.com", la API de Cloudflare)
#      se vacía; uno REAL se conserva;
#   3. `--solo-auditar` NO escribe nada;
#   4. un token de GitHub INVÁLIDO no se planta (y se avisa);
#   5. un token de GitHub VÁLIDO se planta con 0600;
#   6. una credencial de Drive REVOCADA se detecta (invalid_grant) y el
#      fichero bueno NO se destruye;
#   7. ningún secreto sale por la salida (ni el token ni el refresh_token);
#   8. el script es idempotente: dos veces = el mismo estado.
#
# Uso: bash tools/test-md-rescate.sh
# ===========================================================================
set -uo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
LAB="${MD_LAB_BASE:-/tmp/md-lab-rescate}"
SCRIPT="$RAIZ/deploy/md-rescate.sh"

OK=0
FALLO=0
CASOS=0

# Marcadores: si alguno sale por la salida, el script ha filtrado un secreto.
export GH_MALO="GH_MALO_MARCADOR_1111111111"
export GH_BUENO="GH_BUENO_MARCADOR_2222222222"
export REFRESH_MALO="REFRESH_MALO_MARCADOR_3333333333"

say() { res; printf '\n== %s ==\n' "$*"; }
ok()  { OK=$((OK + 1)); printf '  OK    %s\n' "$*"; }
mal() { FALLO=$((FALLO + 1)); printf '  FALLO %s\n' "$*"; }
res() { CASOS=$((CASOS + 1)); }

# --- el curl FALSO ----------------------------------------------------------
mkdir -p "$LAB/bin"
cat > "$LAB/bin/curl" <<'FAKE'
#!/bin/sh
# Falso de curl: imita a GitHub y a Google.  Los knobs del entorno deciden.
url=""
form=""
code=""
while [ $# -gt 0 ]; do
  case "$1" in
    -d) shift; form="$form&$1" ;;
    -w) shift; code="$1" ;;
    -o) shift ;;
    -H|--header) shift; form="$form&$1" ;;
    http*://*) url="$1" ;;
  esac
  shift
done
case "$url" in
  *api.github.com/user*)
    case "$form" in
      *"Bearer $GH_BUENO"*) r=200 ;;
      *) r=401 ;;
    esac
    [ -n "$code" ] && printf '%s' "$r"
    exit 0 ;;
  *oauth2.googleapis.com/token*)
    # El refresh_token del marcador es el revocado.
    case "$form" in
      *"$REFRESH_MALO"*)
        printf '{"error":"invalid_grant","error_description":"Token has been expired or revoked."}'
        exit 0 ;;
      *) printf '{"access_token":"ACCESO_MARCADOR_4444","expires_in":3599}'; exit 0 ;;
    esac ;;
esac
# Todo lo demás (raw.githubusercontent, releases) NO existe en el banco: sin red.
[ -n "$code" ] && printf '000'
exit 1
FAKE
chmod 755 "$LAB/bin/curl"

# El `su` FALSO: como el de Magisk, ejecuta el comando que le pasan.
cat > "$LAB/bin/su" <<'FAKESU'
#!/bin/sh
# Falso de su: se queda con lo que va después de -c y lo ejecuta.
while [ $# -gt 0 ]; do
  if [ "$1" = "-c" ]; then shift; break; fi
  shift
done
[ $# -eq 0 ] && exit 1
# Como el `su` de Magisk: el comando sale con uid 0 de verdad.
MEGADAEMON_ES_ROOT=1 exec /bin/sh -c "$*"
FAKESU
chmod 755 "$LAB/bin/su"

# --- el móvil falso ---------------------------------------------------------
montar_movil() {
  rm -rf "$LAB/phone" "$LAB/service.d"
  mkdir -p "$LAB/phone/state" "$LAB/service.d"
  printf '#!/bin/sh\n' > "$LAB/phone/cloudflared"
  chmod 755 "$LAB/phone/cloudflared"
  for s in 97-megadaemon-keeper.sh 98-cloudflared.sh 99-megadaemon.sh; do
    printf '#!/bin/sh\n' > "$LAB/service.d/$s"
    chmod 755 "$LAB/service.d/$s"
  done
  printf 'MEGADAEMON_STATE_DIR=%s/state\nMEGADAEMON_LISTEN=127.0.0.1:9090\n' \
    "$LAB/phone" > "$LAB/phone/megadaemon.env"
}

correr() {
  # correr [args...] -> salida en $OUT, código en $RC
  # El TMPDIR es propio del banco: si no, se pilla el /tmp de una ejecución
  # anterior (con sus ficheros ya bajados) y el banco mide otra cosa.
  mkdir -p "$LAB/tmp"
  OUT="$(PATH="$LAB/bin:$PATH" \
    TMPDIR="$LAB/tmp" \
    MEGADAEMON_PREFIX="$LAB/phone" \
    MEGADAEMON_STATE_DIR="$LAB/phone/state" \
    MEGADAEMON_SERVICE_D="$LAB/service.d" \
    MEGADAEMON_ES_MOVIL=1 \
    MEGADAEMON_ES_ROOT=1 \
    MD_ESPERA=1 \
    sh "$SCRIPT" "$@" 2>&1)"
  RC=$?
}

# ===========================================================================
say "1. el entorno local se repara (CF, MAX_LOAD, tope de RSS)"
montar_movil
correr --auto --sin-drive --sin-github
ENVF="$LAB/phone/megadaemon.env"
if grep -q "^CF=$LAB/phone/cloudflared" "$ENVF" 2>/dev/null; then
  ok "CF apunta al cloudflared REAL (no a la ruta de Termux)"
else
  mal "CF no se fijó (MEDIDO: el watchdog sólo miraba en Termux)"
  grep '^CF=' "$ENVF" 2>/dev/null || true
fi
if grep -q '^MAX_LOAD=64' "$ENVF" 2>/dev/null; then
  ok "MAX_LOAD=64 (con load1=58 el guard de 8 no relanzaba el túnel)"
else
  mal "MAX_LOAD no se subió"
fi
if grep -q '^MEGADAEMON_DAEMON_RSS_MAX_KB=393216' "$ENVF" 2>/dev/null; then
  ok "tope de RSS del daemon a 384 MB"
else
  mal "el tope de RSS no se levantó"
fi
if grep -q "^MEGADAEMON_STATE_DIR=$LAB/phone/state" "$ENVF" 2>/dev/null; then
  ok "el prefijo persistente queda declarado"
else
  mal "MEGADAEMON_STATE_DIR no se declaró"
fi

# ===========================================================================
say "2. el tunnel.url BOGUS se vacía y el REAL se conserva"
montar_movil
printf 'https://api.trycloudflare.com' > "$LAB/phone/state/tunnel.url"
printf 'https://computer-trivia-cnet-null.trycloudflare.com' > "$LAB/phone/tunnel.url"
correr --auto --sin-drive --sin-github
if [ ! -s "$LAB/phone/state/tunnel.url" ]; then
  ok "el tunnel.url bogus (la API de Cloudflare) quedó vacío"
else
  mal "el tunnel.url bogus sigue ahí"
fi
if grep -q 'computer-trivia-cnet-null' "$LAB/phone/tunnel.url" 2>/dev/null; then
  ok "el tunnel.url real se conservó"
else
  mal "el tunnel.url real se borró por error"
fi

# ===========================================================================
say "3. --solo-auditar NO escribe nada"
montar_movil
cp "$LAB/phone/megadaemon.env" "$LAB/env.antes"
correr --auto --solo-auditar --sin-drive --sin-github
if cmp -s "$LAB/env.antes" "$LAB/phone/megadaemon.env"; then
  ok "el entorno quedó intacto"
else
  mal "--solo-auditar MODIFICÓ el entorno"
fi

# ===========================================================================
say "4. un token de GitHub INVÁLIDO no se planta"
montar_movil
printf '%s' "$GH_MALO" > "$LAB/phone/.gh_token"
correr --auto --sin-drive
if [ "$(cat "$LAB/phone/.gh_token" 2>/dev/null)" = "$GH_MALO" ]; then
  ok "el token inválido se dejó como estaba (no se plantó otro)"
else
  mal "el token inválido cambió"
fi
if printf '%s' "$OUT" | grep -q 'NO sirve'; then
  ok "avisa de que el token no sirve"
else
  mal "no avisó del token inválido"
fi

# ===========================================================================
say "5. un token de GitHub VÁLIDO se planta con 0600"
montar_movil
printf '%s' "$GH_BUENO" > "$LAB/phone/github.token"
correr --auto --sin-drive
if [ "$(cat "$LAB/phone/.gh_token" 2>/dev/null)" = "$GH_BUENO" ]; then
  ok "el token válido se plantó en .gh_token"
else
  mal "el token válido NO se plantó"
fi
perm="$(stat -c '%a' "$LAB/phone/.gh_token" 2>/dev/null || echo '?')"
if [ "$perm" = "600" ]; then
  ok "plantado con 0600"
else
  mal "permisos $perm (deberían ser 600)"
fi

# ===========================================================================
say "6. la credencial de Drive REVOCADA se detecta y no se destruye"
montar_movil
cat > "$LAB/phone/state/gdrive_credentials.json" <<'CRED'
{
  "client_id": "cliente.apps.googleusercontent.com",
  "client_secret": "secreto",
  "refresh_token": "REFRESH_MALO_MARCADOR_3333333333",
  "type": "authorized_user"
}
CRED
cp "$LAB/phone/state/gdrive_credentials.json" "$LAB/cred.antes"
correr --auto --sin-github
if printf '%s' "$OUT" | grep -q 'REVOCADA'; then
  ok "detectada la credencial revocada (invalid_grant)"
else
  mal "no detectó la credencial revocada"
fi
if cmp -s "$LAB/cred.antes" "$LAB/phone/state/gdrive_credentials.json"; then
  ok "el fichero de credenciales quedó INTACTO"
else
  mal "el fichero de credenciales se modificó (no debería)"
fi

# ===========================================================================
say "7. ningún secreto sale por la salida"
montar_movil
printf '%s' "$GH_BUENO" > "$LAB/phone/.gh_token"
cp "$LAB/phone/state/gdrive_credentials.json" "$LAB/cred.antes" 2>/dev/null || true
correr --auto
if printf '%s' "$OUT" | grep -q "$GH_BUENO"; then
  mal "el token de GitHub apareció en la salida"
else
  ok "el token de GitHub no aparece en la salida"
fi
if printf '%s' "$OUT" | grep -q 'REFRESH_MALO_MARCADOR'; then
  mal "el refresh_token de Drive apareció en la salida"
else
  ok "el refresh_token de Drive no aparece en la salida"
fi

# ===========================================================================
say "8. idempotencia: dos veces = el mismo estado"
montar_movil
correr --auto --sin-drive --sin-github
cp "$LAB/phone/megadaemon.env" "$LAB/env.1"
correr --auto --sin-drive --sin-github
if cmp -s "$LAB/env.1" "$LAB/phone/megadaemon.env"; then
  ok "el entorno es el mismo tras dos ejecuciones"
else
  mal "el entorno cambió entre ejecuciones"
fi

# ===========================================================================
say "9. --solo-auditar NO planta el token de GitHub"
montar_movil
printf '%s' "$GH_BUENO" > "$LAB/phone/github.token"
correr --auto --solo-auditar --sin-drive
if [ -f "$LAB/phone/.gh_token" ]; then
  mal "--solo-auditar PLANTÓ el token (no debe escribir nada)"
else
  ok "--solo-auditar no plantó el token"
fi

# ===========================================================================
say "10. la escalada a root ocurre UNA vez (y no en bucle)"
montar_movil
OUT="$(PATH="$LAB/bin:$PATH" \
  TMPDIR="$LAB/tmp" \
  MEGADAEMON_PREFIX="$LAB/phone" \
  MEGADAEMON_STATE_DIR="$LAB/phone/state" \
  MEGADAEMON_SERVICE_D="$LAB/service.d" \
  MEGADAEMON_ES_MOVIL=1 \
  MEGADAEMON_ES_ROOT=0 \
  MD_ESPERA=1 \
  sh "$SCRIPT" --auto --sin-drive --sin-github 2>&1)"
RC=$?
if printf '%s' "$OUT" | grep -q 'subiendo a root'; then
  ok "intenta subir a root con 'su'"
else
  mal "no intentó subir a root"
fi
if printf '%s' "$OUT" | grep -q 'subiendo a root.*subiendo a root'; then
  mal "se escaló más de una vez (bucle)"
else
  ok "no hay bucle de escalada"
fi
if grep -q '^CF=' "$LAB/phone/megadaemon.env" 2>/dev/null; then
  ok "el entorno se reparó DENTRO de la escalada (root)"
else
  mal "la escalada no llegó a reparar el entorno"
fi

# ===========================================================================
printf '\n== RESULTADO ==\n'
printf '  casos: %s   OK: %s   FALLO: %s\n' "$CASOS" "$OK" "$FALLO"
if [ "$FALLO" -gt 0 ]; then
  echo "BANCO ROTO: $FALLO fallo(s)"
  exit 1
fi
echo "banco del rescate OK"
exit 0
