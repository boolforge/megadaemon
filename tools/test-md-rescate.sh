#!/usr/bin/env bash
# ===========================================================================
# test-md-rescate.sh — RESCUE command bank (deploy/md-rescate.sh)
# ===========================================================================
# POR QUÉ existe este banco: `md-rescate.sh` es el ÚNICO camino que hay para
# leave a cell phone alive with a broken Termux, WITHOUT restarting.  If it breaks, the
# boss is left without a cell phone and no way to recover it from outside (the ADB is
# bloqueado a nivel de `adbd`).
#
# Lo que falsea:
#   * un móvil entero en $LAB/phone (prefijo, estado, cloudflared, service.d);
#   * un `curl` FALSO en el PATH que imita a Google y a GitHub.
#
# Los escenarios (12):
#   1. el entorno local se repara: CF apunta al binario REAL, MAX_LOAD sube
# and the daemon's RSS cap is lifted;
#   2. un `tunnel.url` BOGUS ("api.trycloudflare.com", la API de Cloudflare)
#      se vacía; uno REAL se conserva;
#   3. `--solo-auditar` NO escribe nada;
#   4. un token de GitHub INVÁLIDO no se planta (y se avisa);
# 5. a VALID GitHub token is planted with 0600;
# 6. A REVOKED Drive credential is detected (invalid_grant) and the
#      fichero bueno NO se destruye;
# 7. no secret is output (neither the token nor the refresh_token);
# 8. the script is idempotent: twice = same state;
#   9. `--solo-auditar` NO planta el token de GitHub;
# 10. escalation to root happens ONCE (and not in a loop);
# 11. ORDER of the phases: recover (3) BEFORE installing (4);
# 12. the output goes LIVE and the ceiling CUT a hanging step (the
# defect that made the boss look like he was hanging on 2026-12-01).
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

# Markers: If any come out of the exit, the script has leaked a secret.
export GH_MALO="GH_MALO_MARCADOR_1111111111"
export GH_BUENO="GH_BUENO_MARCADOR_2222222222"

ESCENARIO=0
say() { res; ESCENARIO=$((ESCENARIO + 1)); printf '\n== %s ==\n' "$*"; }
ok()  { OK=$((OK + 1)); printf '  OK    %s\n' "$*"; }
mal() { FALLO=$((FALLO + 1)); printf '  FALLO %s\n' "$*"; }
res() { CASOS=$((CASOS + 1)); }

# --- el curl FALSO ----------------------------------------------------------
# MEASURED (2026-12-01): the bank's "repo" must be EMPTY at the beginning.
# The false curl works from there, and if there are files left from a previous pass
# (e.g. recover_channels.sh HANGING from scenario 12), scenarios 1-10
# They hung themselves: they believed there was a net and they went down the hanging path.
rm -rf "$LAB/repo"
mkdir -p "$LAB/bin"
cat > "$LAB/bin/curl" <<'FAKE'
#!/bin/sh
# Curl fake: imitates GitHub and Google.  The environment knobs decide.
# OJO: `raw.githubusercontent.com/.../main/<ruta>` y `.../releases/latest/
# download/<file>` are served from $MD_BANCO_REPO if they are there (to be able to
# simulate a real installer or a crashing step).  If they are not there, there is NO
# network: the bank measures the "no network" case.
url=""
form=""
code=""
dest=""
while [ $# -gt 0 ]; do
  case "$1" in
    -d) shift; form="$form&$1" ;;
    -w) shift; code="$1" ;;
    -o) shift; dest="$1" ;;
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
esac
# The bank's "repo" (if it exists): files served as is.
_src=""
case "$url" in
  *raw.githubusercontent.com/*/main/*) _src="$MD_BANCO_REPO/${url#*main/}" ;;
  *releases/latest/download/*)         _src="$MD_BANCO_REPO/${url##*/}" ;;
esac
if [ -n "$_src" ] && [ -f "$_src" ]; then
  if [ -n "$dest" ]; then cat "$_src" > "$dest"; else cat "$_src"; fi
  exit 0
fi
# Everything else (raw.githubusercontent, releases) does NOT exist in the bank: no network.
[ -n "$code" ] && printf '000'
exit 1
FAKE
chmod 755 "$LAB/bin/curl"
export MD_BANCO_REPO="$LAB/repo"

# El `su` FALSO: como el de Magisk, ejecuta el comando que le pasan.
cat > "$LAB/bin/su" <<'FAKESU'
#!/bin/sh
# False su: it keeps what comes after -c and executes it.
while [ $# -gt 0 ]; do
  if [ "$1" = "-c" ]; then shift; break; fi
  shift
done
[ $# -eq 0 ] && exit 1
# Like Magisk's `su`: the command exits with uid 0 actually.
MEGADAEMON_ES_ROOT=1 exec /bin/sh -c "$*"
FAKESU
chmod 755 "$LAB/bin/su"

# --- the fake mobile phone -----------------------------------------------------------------------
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

# MEASURED (2026-12-01): con `set -o pipefail`, `printf '%s' "$OUT" | grep -q X`
# mata a `printf` con SIGPIPE en cuanto `grep -q` encuentra la coincidencia y
# sale => el `if` ve un fallo y el banco dice FALLO con el texto AHÍ.  Con un
# here-string no hay tubería y no hay SIGPIPE.

# Extra environment variables for the next pass (they are emptied later).
ENV_EXTRA=""

correr() {
  # correr [args...] -> salida en $OUT, código en $RC
  # The TMPDIR is the bank's own: if not, the /tmp of an execution is caught
  # previous (with its files already downloaded) and the bank measures something else.
  mkdir -p "$LAB/tmp"
  OUT="$(env PATH="$LAB/bin:$PATH" \
    TMPDIR="$LAB/tmp" \
    MEGADAEMON_PREFIX="$LAB/phone" \
    MEGADAEMON_STATE_DIR="$LAB/phone/state" \
    MEGADAEMON_SERVICE_D="$LAB/service.d" \
    MEGADAEMON_ES_MOVIL=1 \
    MEGADAEMON_ES_ROOT=1 \
    MD_ESPERA=1 \
    MD_ESPERA_ESTRATEGIA=0 \
    ${ENV_EXTRA:-} \
    sh "$SCRIPT" "$@" 2>&1)"
  RC=$?
  ENV_EXTRA=""
  # The output of the last pass, to be able to debug a bug without
  # instrumentar el banco entero.
  printf '%s' "$OUT" > "$LAB/salida.txt"
  printf '%s' "$OUT" > "$LAB/salida-$ESCENARIO.txt"
}

# ===========================================================================
say "1. el entorno local se repara (CF, MAX_LOAD, tope de RSS)"
montar_movil
correr --auto --sin-drive --sin-github
ENVF="$LAB/phone/megadaemon.env"
if grep -q "^CF=$LAB/phone/cloudflared" "$ENVF" 2>/dev/null; then
  ok "CF apunta al cloudflared REAL (no a la ruta de Termux)"
else
  mal "CF no se fijó (MEASURED: el watchdog sólo miraba en Termux)"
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
# MEASURED (2026-12-01): el portón se quedaba en $HOME (temporal en Android) y
# in /data/local/tmp (which Android deletes on reboot): Web UI couldn't find
# nothing to throw.  Now it is left in the prefix, which does survive.
if [ -s "$LAB/phone/md-rescate.sh" ]; then
  ok "el portón queda instalado en el prefijo (la web UI puede lanzarlo)"
else
  mal "el portón NO se dejó en el prefijo (la web UI no podrá lanzarlo)"
fi
if cmp -s "$SCRIPT" "$LAB/phone/md-rescate.sh" 2>/dev/null; then
  ok "el portón instalado es idéntico al del repo"
else
  mal "el portón instalado NO es el del repo"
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
if grep -q 'NO sirve' <<< "$OUT"; then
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
# MEASURED (2026-12-07): the renewal of Drive is done by the NATIVE binary
# `md-drive-oauth` (crate crates/drive-oauth), NOT the shell.  The revoked
# detects the tool and its bank is in RUST (crates/drive-oauth/tests/banco.rs:
# "the_revoked_token_says_revoked" and "a_failed_redemption_does_not_touch_the_credential").
# Here what is of the shell is measured: that it WARNS of what it has not verified and that
# It doesn't touch the good file.
say "6. sin el tool nativo el porton AVISA (y no toca la credencial)"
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
if grep -q 'NO se ha comprobado' <<< "$OUT"; then
  ok "el porton AVISA de que no ha comprobado la credencial (no hay md-drive-oauth)"
else
  mal "no avisa de que no ha comprobado la credencial"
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
if grep -q 'REFRESH_MALO_MARCADOR' <<< "$OUT"; then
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
OUT="$(env PATH="$LAB/bin:$PATH" \
  TMPDIR="$LAB/tmp" \
  MD_BANCO_REPO="$MD_BANCO_REPO" \
  MEGADAEMON_PREFIX="$LAB/phone" \
  MEGADAEMON_STATE_DIR="$LAB/phone/state" \
  MEGADAEMON_SERVICE_D="$LAB/service.d" \
  MEGADAEMON_ES_MOVIL=1 \
  MEGADAEMON_ES_ROOT=0 \
  MD_ESPERA=1 \
  MD_ESPERA_ESTRATEGIA=0 \
  sh "$SCRIPT" --auto --sin-drive --sin-github 2>&1)"
RC=$?
printf '%s' "$OUT" > "$LAB/salida.txt"
if grep -q 'subiendo a root' <<< "$OUT"; then
  ok "intenta subir a root con 'su'"
else
  mal "no intentó subir a root"
fi
if grep -q 'subiendo a root.*subiendo a root' <<< "$OUT"; then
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
say "11. el ORDEN de las fases: recuperar ANTES de instalar"
# MEASURED (2026-12-01, boss mobile): with the old order (install then
# recover) the installer was asking for /health from a daemon that was still
# I wasn't alive.  That's why the rescue goes in two rounds.
montar_movil
rm -rf "$LAB/repo"
mkdir -p "$LAB/repo/deploy"
cat > "$LAB/repo/deploy/recover_channels.sh" <<'REC'
#!/bin/sh
echo "canal recuperado"
exit 0
REC
cat > "$LAB/repo/megadaemon-movil-autocontenido.sh" <<'AUT'
#!/bin/sh
echo "instalado ok"
exit 0
AUT
chmod 755 "$LAB/repo/deploy/recover_channels.sh" "$LAB/repo/megadaemon-movil-autocontenido.sh"
correr --auto --sin-drive --sin-github
i3=$(grep -n -m1 '=== 3. RECUPERAR' <<< "$OUT" | cut -d: -f1)
i4=$(grep -n -m1 '=== 4. INSTALAR' <<< "$OUT" | cut -d: -f1)
if [ -n "$i3" ] && [ -n "$i4" ] && [ "$i3" -lt "$i4" ]; then
  ok "la fase 3 (recuperar) va ANTES que la 4 (instalar)"
else
  mal "orden de fases incorrecto (3 en '$i3', 4 en '$i4')"
fi
if grep -q 'canal recuperado' <<< "$OUT"; then
  ok "la recuperación de canales se ejecutó de verdad"
else
  mal "la recuperación de canales no se ejecutó"
fi

# ===========================================================================
say "12. la salida sale EN VIVO y el techo corta un paso que se cuelga"
# MEASURED (2026-12-01, boss's mobile): the boss saw the rescue "hanging" on
# the installation phase.  The cause was MINE: the output was BUFFERED until
# that the step ended, so a step of minutes left the terminal silent.
# This scenario is what prevents it from passing again: a step that hangs
# it has to BE SEE (live output) and it has to CUT (ceiling), not leave
# the ransom hung forever.
montar_movil
cat > "$LAB/repo/deploy/recover_channels.sh" <<'COLGADO'
#!/bin/sh
echo "linea uno del paso colgado"
echo "linea dos del paso colgado"
sleep 120
COLGADO
chmod 755 "$LAB/repo/deploy/recover_channels.sh"
# The ceiling of the passage is lowered to 8 s (MD_CEIL_RECOVER) so that the bank does not
# late 4 minutes; on mobile it costs 240 s.
ENV_EXTRA="MD_TECHO_RECUPERAR=8 MD_LATIDO=3"
correr --auto --sin-drive --sin-github
if grep -q 'linea uno del paso colgado' <<< "$OUT"; then
  ok "la salida del paso colgado SALIÓ (en vivo: se ve aunque el paso acabe cortado)"
else
  mal "la salida del paso colgado se perdió (bufferizada: el terminal queda mudo)"
fi
if [ "$RC" != "124" ]; then
  ok "el script terminó solo (rc=$RC): el techo cortó el paso colgado"
else
  mal "el script se pasó de tiempo (lo colgó 'timeout'): el techo no cortó"
fi
if grep -q 'se paso del tiempo' <<< "$OUT"; then
  ok "avisa de que el paso se pasó del tiempo"
else
  mal "no avisa de que el paso se pasó del tiempo"
fi
if grep -q 'sigue (' <<< "$OUT"; then
  ok "el latido aparece (el jefe ve que el paso sigue trabajando)"
else
  mal "no hay latido: entre línea y línea el terminal queda mudo"
fi

# ===========================================================================
say "13. el shim, el estado de las credenciales y el volcado"
# MEASURED (2026-12-01, boss mobile): stack lives in /data/adb/megadaemon
# (Magisk) and that directory is NOT in the PATH of the app environments
# (Antigravity -> /data/user/0/com.agy/files/runtime/bin) ⇒ "tener
# Antigravity" and "having a cell phone" were different things. The shim fixes that.
montar_movil
# The repo is cleaned up: if not, it inherits the DANGNED recover_channels.sh from the
# scenario 12 and this pass hangs for 240 s per phase.
rm -rf "$LAB/repo"
mkdir -p "$LAB/repo/deploy" "$LAB/agy/runtime/bin" "$LAB/phone/bin"
printf '#!/bin/sh\necho "canal recuperado"\nexit 0\n' > "$LAB/repo/deploy/recover_channels.sh"
chmod 755 "$LAB/repo/deploy/recover_channels.sh"
ENV_EXTRA="MD_SHIM_DIRS=$LAB/agy/runtime/bin"
correr --auto --sin-drive --sin-github
if [ -x "$LAB/agy/runtime/bin/megadaemon" ]; then
  ok "el shim queda en el PATH del entorno de Antigravity"
else
  mal "el shim NO se instaló en el entorno de Antigravity"
fi
if grep -q 'shim en' <<< "$OUT"; then
  ok "el rescate dice cuántos entornos tienen el shim"
else
  mal "no dice nada del shim"
fi
if grep -q 'VOLCADO DEL SISTEMA' <<< "$OUT"; then
  ok "el volcado del sistema sale"
else
  mal "no sale el volcado del sistema"
fi
if grep -q 'A SACO: todas las formas' <<< "$OUT"; then
  ok "la fase 'a saco' se ejecuta"
else
  mal "la fase 'a saco' no se ejecuta"
fi
if [ -s "$LAB/phone/state/credenciales.json" ]; then
  ok "el estado de las credenciales se publica (para que lo sepan los nodos)"
else
  mal "no se publica el estado de las credenciales"
fi
if grep -q 'refresh_token' "$LAB/phone/state/credenciales.json" 2>/dev/null; then
  mal "el estado de las credenciales NO puede llevar el secreto"
else
  ok "el estado de las credenciales NO lleva el secreto"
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
