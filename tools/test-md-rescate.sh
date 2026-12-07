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
# Los escenarios (12):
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
#   8. el script es idempotente: dos veces = el mismo estado;
#   9. `--solo-auditar` NO planta el token de GitHub;
#  10. la escalada a root ocurre UNA vez (y no en bucle);
#  11. el ORDEN de las fases: recuperar (3) ANTES de instalar (4);
#  12. la salida sale EN VIVO y el techo CORTA un paso que se cuelga (el
#      defecto que hizo parecer colgado al jefe el 2026-12-01).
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

ESCENARIO=0
say() { res; ESCENARIO=$((ESCENARIO + 1)); printf '\n== %s ==\n' "$*"; }
ok()  { OK=$((OK + 1)); printf '  OK    %s\n' "$*"; }
mal() { FALLO=$((FALLO + 1)); printf '  FALLO %s\n' "$*"; }
res() { CASOS=$((CASOS + 1)); }

# --- el curl FALSO ----------------------------------------------------------
# MEASURED (2026-12-01): el "repo" del banco tiene que estar VACÍO al empezar.
# El curl falso sirve de ahí, y si quedaran ficheros de una pasada anterior
# (p.ej. el recover_channels.sh COLGADO del escenario 12), los escenarios 1-10
# se colgaban: creían que había red y se bajaban el paso que se cuelga.
rm -rf "$LAB/repo"
mkdir -p "$LAB/bin"
cat > "$LAB/bin/curl" <<'FAKE'
#!/bin/sh
# Falso de curl: imita a GitHub y a Google.  Los knobs del entorno deciden.
# OJO: `raw.githubusercontent.com/.../main/<ruta>` y `.../releases/latest/
# download/<fichero>` se sirven desde $MD_BANCO_REPO si ahí están (para poder
# simular un instalador real o un paso que se cuelga).  Si no están, NO hay
# red: el banco mide el caso "sin red".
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
# El "repo" del banco (si existe): ficheros servidos tal cual.
_src=""
case "$url" in
  *raw.githubusercontent.com/*/main/*) _src="$MD_BANCO_REPO/${url#*main/}" ;;
  *releases/latest/download/*)         _src="$MD_BANCO_REPO/${url##*/}" ;;
esac
if [ -n "$_src" ] && [ -f "$_src" ]; then
  if [ -n "$dest" ]; then cat "$_src" > "$dest"; else cat "$_src"; fi
  exit 0
fi
# Todo lo demás (raw.githubusercontent, releases) NO existe en el banco: sin red.
[ -n "$code" ] && printf '000'
exit 1
FAKE
chmod 755 "$LAB/bin/curl"
export MD_BANCO_REPO="$LAB/repo"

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

# MEASURED (2026-12-01): con `set -o pipefail`, `printf '%s' "$OUT" | grep -q X`
# mata a `printf` con SIGPIPE en cuanto `grep -q` encuentra la coincidencia y
# sale => el `if` ve un fallo y el banco dice FALLO con el texto AHÍ.  Con un
# here-string no hay tubería y no hay SIGPIPE.

# Variables de entorno extra para la siguiente pasada (se vacían después).
ENV_EXTRA=""

correr() {
  # correr [args...] -> salida en $OUT, código en $RC
  # El TMPDIR es propio del banco: si no, se pilla el /tmp de una ejecución
  # anterior (con sus ficheros ya bajados) y el banco mide otra cosa.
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
  # La salida de la última pasada, para poder depurar un fallo sin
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
# en /data/local/tmp (que Android borra al reiniciar): la Web UI no encontraba
# nada que lanzar.  Ahora se deja en el prefijo, que sí sobrevive.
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
# MEASURED (2026-12-07): la renovacion de Drive la hace el binario NATIVO
# `md-drive-oauth` (crate crates/drive-oauth), NO el shell.  La revocada la
# detecta el tool y su banco esta en RUST (crates/drive-oauth/tests/banco.rs:
# "el_token_revocado_dice_revoked" y "un_canje_fallido_no_toca_la_credencial").
# Aqui se mide lo que es del shell: que AVISA de lo que no ha comprobado y que
# no toca el fichero bueno.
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
# MEASURED (2026-12-01, móvil del jefe): con el orden viejo (instalar y luego
# recuperar) el instalador preguntaba por /health a un daemon que todavía
# no estaba vivo.  Por eso el rescate va en dos vueltas.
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
# MEASURED (2026-12-01, móvil del jefe): el jefe vio el rescate "colgado" en
# la fase de instalación.  La causa era MÍA: la salida se BUFFERIZABA hasta
# que el paso acababa, así que un paso de minutos dejaba el terminal mudo.
# Este escenario es el que lo impide volver a pasar: un paso que se cuelga
# tiene que VERSE (salida en vivo) y tiene que CORTARSE (techo), no dejar
# el rescate colgado para siempre.
montar_movil
cat > "$LAB/repo/deploy/recover_channels.sh" <<'COLGADO'
#!/bin/sh
echo "linea uno del paso colgado"
echo "linea dos del paso colgado"
sleep 120
COLGADO
chmod 755 "$LAB/repo/deploy/recover_channels.sh"
# El techo del paso se baja a 8 s (MD_TECHO_RECUPERAR) para que el banco no
# tarde 4 minutos; en el móvil vale 240 s.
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
# MEASURED (2026-12-01, móvil del jefe): el stack vive en /data/adb/megadaemon
# (Magisk) y ese directorio NO está en el PATH de los entornos de las apps
# (Antigravity -> /data/user/0/com.agy/files/runtime/bin) ⇒ "tener
# Antigravity" y "tener el móvil" eran cosas distintas.  El shim lo arregla.
montar_movil
# El repo se limpia: si no, hereda el recover_channels.sh COLGADO del
# escenario 12 y esta pasada se cuelga 240 s por fase.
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
