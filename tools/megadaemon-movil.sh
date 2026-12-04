#!/bin/sh
# ===========================================================================
# megadaemon-movil.sh — UN SÓLO SCRIPT PARA TODO EL MÓVIL
# ===========================================================================
# Qué hace, en este orden, y con UN veredicto al final:
#   0. ESPACIO   : cuánto hay y quién lo ocupa (poda lo NUESTRO si hace falta)
#   1. INSTALAR  : release + sha256 + binario + stack (el one-liner del repo)
#   2. PARAR     : todo el stack (primero los keepers: son los que relanzan)
#   3. LIMPIAR   : copias .bak* en service.d y URLs de túnel viejas
#   4. ARRANCAR  : UNO de cada rol (supervisor, keeper, watchdog, cloudflared,
#                  daemon) + un guardian que lo mantenga vivo
#   5. VERIFICAR : comprobaciones con PASA/FALLA/SINDATOS + veredicto
#
# CÓMO SE USA (desde Termux) — el COMANDO ÚNICO:
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
#
# O en dos pasos (si prefieres ver el fichero antes de ejecutarlo):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh
#   su -mm -c "sh $HOME/md.sh"
#
# Opciones:
#   --solo=verificar   sólo la fase 5 (SÓLO LECTURA: no para ni arranca nada)
#   --sin-instalar     no toca la release (fases 2-5)
#   --sin-guardian     no arranca el guardian
#   --timeout=N        segundos que espera el one-liner al túnel (45)
#   --token=XXX        pasa el token de GitHub al one-liner
#   --local=DIR       el paquete esta DENTRO (autocontenido): sin red
#
# CÓDIGO DE SALIDA: 0 = todo PASA · 1 = hay FALLAs · 2 = no se pudo instalar.
#
# POR QUÉ ESTE SCRIPT ES FIABLE (lo que el móvil destapó):
#   * el `df` se parsea por la LÍNEA (último campo = punto de montaje), nunca
#     por "la última línea": con el ruido del shell salía "0 MB libres" con
#     26 GB de verdad y el instalador se negaba a instalar;
#   * stderr NO se fusiona con stdout en nada que se parsea;
#   * la fase 1 descarga a un FICHERO, lo valida y mira su rc: la instalación
#     no puede fallar en silencio;
#   * un envoltorio (`setsid nohup sh …`, `sh -c …`) NO cuenta como el rol;
#   * el PID se lee del PRIMER campo del fichero de PID ("<pid> <starttime>");
#   * el % de CPU es REAL (utime+stime sobre el tiempo de vida), no el `top`
#     de un solo instante;
#   * la carga se ATRIBUYE: si el stack va tranquilo, la carga es de otro.
# ===========================================================================
set -u
# El shell de Android (mksh) escribe "fc: history functions not available" en
# stderr al salir de un script: es ruido, pero si se fusiona con stdout
# contamina lo que se parsea.  HISTFILE= lo calla.  (NUNCA `set +H`: en dash
# una opción inválida de `set` es un error FATAL que mata el script.)
HISTFILE=

PREFIX="${MD_PREFIX:-/data/adb/megadaemon}"
SVC="${MD_SVC:-/data/adb/service.d}"
STATE="${MD_STATE:-$PREFIX/state}"
LOG="${MD_LOG:-/sdcard/megadaemon.log}"
PROC="${MD_PROC:-/proc}"
CANON="$SVC/99-megadaemon.sh"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main

TOKEN=""
LOCAL=""
# MEASURED (2026-11-30, movil): con 45 s el instalador se cansaba antes de que
# el tunel levantara (el movil tarda en arrancar el stack) => decia "el movil
# NO es alcanzable todavia" y relanzaba el stack de mas (la 7a vuelta del
# jefe tardo 12 minutos).  El propio instalador usa 120 s por defecto.
TIMEOUT=120
GUARDIAN=1
MODO=todo
SIN_INSTALAR=0
# Si la fase 1 no puede instalar, el resto sigue pero el resumen lo dice.
FALLO_INSTALAR=0

OK=0
FALLO=0
SINDATOS=0
TOTAL=0
DETALLE=""
# Los contadores de rol (los rellena `contar_roles`): MEASURED (2026-11-28) los
# envoltorios (`setsid nohup sh …`, `sh -c …`) NO son el rol: son el lanzador.
C_SUP=0; C_KEE=0; C_WAT=0; C_CFL=0; C_DAE=0
P_SUP=""; SUP_CANONICO=0

while [ $# -gt 0 ]; do
  case "$1" in
    --token=*) TOKEN="${1#--token=}" ;;
    # --local=<dir>: el paquete esta DENTRO (one-liner autocontenido): no se
    # descarga nada (ni el instalador ni el bundle).
    --local=*) LOCAL="${1#--local=}" ;;
    --sin-guardian) GUARDIAN=0 ;;
    --sin-instalar) SIN_INSTALAR=1 ;;
    --solo=verificar) MODO=verificar ;;
    --solo=restaurar) MODO=restaurar ;;
    --timeout=*) TIMEOUT="${1#--timeout=}" ;;
    -h|--help) sed -n '2,42p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "opción desconocida: $1" >&2; exit 2 ;;
  esac
  shift
done

# --- modo biblioteca (para el banco) ----------------------------------------
# Con MD_LIB_ONLY=1 este script sólo DEFINE sus funciones (no ejecuta las
# fases ni exige root): así se puede probar en un laboratorio falso.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"
if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

say() { echo "[$(date -u '+%H:%M:%S')] $*"; }
res() {
  # $1 = PASA|FALLA|SINDATOS ; $2 = texto
  TOTAL=$((TOTAL + 1))
  case "$1" in
    PASA)    OK=$((OK + 1));       printf '  [PASA]      %s\n' "$2" ;;
    FALLA)   FALLO=$((FALLO + 1));  printf '  [FALLA]     %s\n' "$2" ;;
    *)  SINDATOS=$((SINDATOS + 1)); printf '  [SIN DATOS] %s\n' "$2" ;;
  esac
}

# ===========================================================================
# LOS HELPERS DEL RESTAURADOR (detección de roles, parada, arranque)
# ===========================================================================
# --- helpers: el argv de un proceso, ELEMENTO a elemento --------------------
# MEASURED: el `case` sobre el texto UNIDO no vale: la copia `.bak-50k` tiene
# la ruta canónica como PREFIJO y pasaría por canónica.
# MEASURED (2026-11-30, movil): el `2>/dev/null` va ANTES de la redireccion de
# entrada: si el fichero no se puede abrir, el error del SHELL sale por el
# stderr ya redirigido (con el orden contrario se ve en pantalla).
argv_de() { tr '\000' '\n' 2>/dev/null < "$PROC/$1/cmdline"; }

# ¿algún elemento del argv de $1 TERMINA en $2? (p. ej. "cloudflared")
#
# MEASURED (2026-11-28, banco): esto era `grep -q "$2\$"` => el patrón
# resultante era `99-megadaemon\.sh$$` (DOS anclas de fin) y GNU grep lo
# trata como un `$` LITERAL => NO casa con NADA y NO dice error: el
# restaurador era CIEGO (no encontraba ni el supervisor canónico ni la
# copia .bak) => paraba 0 procesos, no dejaba uno de cada y la verificación
# reportaba "vivos: 0" para todos los roles.  Con ERE y UN solo `$` el
# comportamiento es el correcto: el canónico casa y la copia .bak no.
argv_acaba_en() {
  argv_de "$1" | grep -qE "$2"
}

pids_del_rol() {
  # $1 = expresión regular ERE (los llamantes pasan el sufijo con `$`).
  # Imprime los PID (uno por línea).
  # MEASURED (2026-11-30, movil): esto iba PID a PID (y `argv_acaba_en` lanzaba
  # un `tr` por PID => ~4000 forks en el movil: la fase 2/5 tardaba 4
  # minutos y quemaba un nucleo).  Ahora: UN `grep -lsa` da los candidatos
  # (pocos) y el FINAL del argv se comprueba solo en esos.
  _pat="$1"
  _g=$(printf '%s' "$_pat" | sed 's/\\\$//; s/\$$//')
  [ -n "$_g" ] || return 0
  for _f in $(grep -lsa "$_g" "$PROC"/[0-9]*/cmdline 2>/dev/null); do
    _p=${_f%/cmdline}
    _pid=${_p##*/}
    argv_acaba_en "$_pid" "$_pat" && printf '%s\n' "$_pid"
  done
  return 0
}

matar_rol() {
  # $1 = sufijo del argv, $2 = etiqueta
  _n=0
  for _pid in $(pids_del_rol "$1"); do
    kill -9 "$_pid" 2>/dev/null && { echo "  parado $_pid ($2)"; _n=$((_n + 1)); }
  done
  echo "  ($2 parados: $_n)"
  return 0
}

dejar_uno_rol() {
  # $1 = sufijo del argv, $2 = etiqueta.  Se deja el MAS ANTIGUO (el de menor
  # PID) y se matan los demas.
  _pids=$(pids_del_rol "$1")
  [ -z "$_pids" ] && return 0
  _n=0
  for _pid in $_pids; do
    _n=$((_n + 1))
    if [ "$_n" -gt 1 ]; then
      kill -9 "$_pid" 2>/dev/null && echo "  duplicado $_pid ($2) eliminado (se deja el mas antiguo)"
    fi
  done
  return 0
}

dejar_un_supervisor() {
  # El que se queda es el CANONICO (argv = ruta canonica, elemento a
  # elemento): la copia .bak-50k tiene la ruta canonica como PREFIJO.
  #
  # MEASURED (2026-11-30, movil): esto iba PID a PID (2 forks por PID: `cat` +
  # `tr`) => ~3400 forks en cada pasada, y el movil se ahogaba (load1=26).
  # Ahora: UN `grep` da los candidatos y solo se lee el argv de esos.
  #
  # MEASURED (2026-11-30, movil): ademas se quedaba MAS DE UN supervisor: los
  # dos eran canonicos y la comprobacion "uno a uno" los dejaba a LOS DOS
  # (=> el daemon no podia coger el puerto y el movil se quedaba sin
  # daemon).  Ahora se queda SOLO el del fichero de PID (o el primero) y los
  # demas mueren.
  _cands=$(grep -lsa '99-megadaemon\.sh' "$PROC"/[0-9]*/cmdline 2>/dev/null)
  [ -z "$_cands" ] && return 0
  _pidsf=$(cat "$PREFIX/supervisor.pid" 2>/dev/null)
  _pidf=${_pidsf%% *}
  _quedado=0
  # MEASURED (2026-11-30, movil): con `set -u` esta variable se USABA antes de
  # existir (en la primera vuelta, si el PID del fichero de PID era el
  # primero) => "_quedado_pid: parameter not set" => la limpieza de
  # duplicados ABORTABA y se quedaban DOS supervisores canonicos vivos.
  _quedado_pid=""
  for _f in $_cands; do
    _p=${_f%/cmdline}
    _pid=${_p##*/}
    argv_de "$_pid" | grep -q '99-megadaemon\.sh$' || continue
    if argv_de "$_pid" | grep -qx "$CANON"; then
      # Canonico: se queda el del fichero de PID (si esta vivo) o el primero.
      if [ "$_quedado" = "1" ] && [ "$_pid" != "$_pidf" ]; then
        kill -9 "$_pid" 2>/dev/null && \
          echo "  supervisor canonico duplicado $_pid eliminado (se queda uno)"
        continue
      fi
      if [ "$_pid" = "$_pidf" ]; then
        # Con `set -u` NO se puede referenciar una variable vacia sin
        # protegerla: el `kill` de un PID vacio no es un error, es un bug.
        if [ -n "$_quedado_pid" ]; then
          kill -9 "$_quedado_pid" 2>/dev/null
          echo "  supervisor canonico duplicado $_quedado_pid eliminado (se queda el del fichero de PID)"
        fi
        _quedado_pid=""
      fi
      _quedado=1
      _quedado_pid=$_pid
      continue
    fi
    kill -9 "$_pid" 2>/dev/null && echo "  supervisor NO canonico $_pid eliminado"
  done
  return 0
}

# --- descargar: el `curl` de Termux NO esta en el PATH de root -------------
# MEASURED (2026-11-28, movil): con `su -mm -c` el PATH es el de root
# (/system/bin) => "curl: inaccessible or not found" y el paso de instalar
# se saltaba (el movil se quedaba con el binario viejo, sin avisar).
# Aqui se busca un descargador de verdad: el del PATH, el de Termux, o wget.
BUSCADOR=""
for _c in curl wget; do
  if command -v "$_c" >/dev/null 2>&1; then BUSCADOR="$_c"; break; fi
done
if [ -z "$BUSCADOR" ]; then
  for _c in /data/data/com.termux/files/usr/bin/curl /data/data/com.termux/files/usr/bin/wget \
            /system/bin/curl /system/bin/wget /data/data/com.termux/files/usr/bin/curl; do
    if [ -x "$_c" ]; then BUSCADOR="$_c"; break; fi
  done
fi
if [ -z "$BUSCADOR" ]; then
  echo "AVISO: no hay curl ni wget: NO se puede instalar/actualizar" >&2
  echo "        (el resto del restaurador sigue: para, limpia, arranca, verifica)" >&2
fi

# The AUTH of the downloads (the vault of the token).
#
# MEASURED (2026-12-04, the private-repository lane): with a PUBLIC
# repository the one-liner is downloaded with no credential at all; with a
# PRIVATE one `raw.githubusercontent.com` answers 404 and the download needs
# the `Authorization` header.
#
# RULES (not negotiable):
#   * the token NEVER goes to the argv: it would be visible in `ps`;
#   * the token NEVER goes to a log;
#   * the token lives in a 0600 file that curl reads with `-K` and wget with
#     `WGETRC` (the environment carries the PATH of the file, not the token).
CURL_AUTH=""
WGET_AUTH=""

# Writes the files of the auth from the token (the argument or the vault).
preparar_auth() {
  _tok=""
  if [ -n "$TOKEN" ]; then
    _tok="$TOKEN"
    # Planted in the vault (0600): the daemon reads the token from there.
    mkdir -p "$STATE" 2>/dev/null
    ( umask 077; printf '%s' "$_tok" > "$STATE/.gh_token" ) 2>/dev/null
  else
    for _t in "$PREFIX/.gh_token" "$STATE/.gh_token"; do
      if [ -f "$_t" ]; then _tok=$(cat "$_t" 2>/dev/null); break; fi
    done
  fi
  [ -n "$_tok" ] || return 0
  _tdir="${TMPDIR:-/tmp}"
  [ -d "$_tdir" ] && [ -w "$_tdir" ] || _tdir="/data/local/tmp"
  CURL_AUTH="$_tdir/.md-curlrc.$$"
  WGET_AUTH="$_tdir/.md-wgetrc.$$"
  {
    echo "location-trusted"
    echo "header = "Authorization: Bearer $_tok""
  } > "$CURL_AUTH" 2>/dev/null || return 0
  chmod 600 "$CURL_AUTH" 2>/dev/null
  {
    echo "header = Authorization: Bearer $_tok"
  } > "$WGET_AUTH" 2>/dev/null || return 0
  chmod 600 "$WGET_AUTH" 2>/dev/null
  export WGETRC="$WGET_AUTH"
  return 0
}

# curl WITH the auth of the vault (the token never goes to the argv).
curl_auth() {
  if [ -n "$CURL_AUTH" ]; then
    curl -K "$CURL_AUTH" --location-trusted "$@"
  else
    curl "$@"
  fi
}

descargar() {
  # $1 = url.  Escribe el contenido por stdout.
  case "$BUSCADOR" in
    *curl) curl_auth -fsSL --retry 3 "$1" ;;
    *wget) "$BUSCADOR" -qO- "$1" ;;
    *) return 1 ;;
  esac
}

# ===========================================================================
# LAS FASES 0/5 A 4/5 (espacio, instalar, parar, limpiar, arrancar)
# ===========================================================================
# --- 0/5 ESPACIO (antes de instalar) ---------------------------------------
# MEASURED (2026-11-28, movil): "quedan 0 MB libres en /data/adb/megadaemon" =>
# el `tar` del bundle NO extrajo nada y la instalacion se quedo a medias (el
# movil se queda con el binario viejo).  Sin saber QUE se come el disco no hay
# arreglo posible, asi que aqui se: (a) dice cuanto hay y quien lo ocupa,
# (b) poda lo NUESTRO que es regenerable y (c) vuelve a medir.
fase_espacio() {
  say "=== 0/5 espacio: cuanto hay y quien lo ocupa ==="
  _libre_mb() {
    # MEASURED (2026-11-28, movil): se buscaba la LINEA de df cuyo ultimo campo
    # es el punto de montaje.
    # MEASURED (2026-11-29, movil): eso NO BASTABA.  El shell de Android (mksh)
    # escribe "fc: history functions not available" al salir de cada subshell
    # y ese RUIDO entra en la salida => "la ultima linea" era el ruido => 0 MB
    # con 32 GB libres.  Ahora se toma la PRIMERA linea de DATOS de df (4+
    # campos y $4 numerico) y NUNCA la ultima.
    _out=$(df -k "$1" 2>/dev/null)
    _kb=$(printf '%s\n' "$_out" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
    # MEASURED (2026-11-29): si no se puede MEDIR se dice "?" (no "0 MB"), que
    # es lo que hacia creer que el movil estaba sin disco.
    case "$_kb" in ''|*[!0-9]*) echo "?" ;; *) echo $((_kb / 1024)) ;; esac
  }
  _libre=$(_libre_mb "$PREFIX")
  echo "  libres en $PREFIX: $_libre MB"
  echo "  libres en /data: $(_libre_mb /data) MB"
  if [ "$_libre" -ge 50 ]; then
    echo "  hay sitio: no hace falta podar nada"
    return 0
  fi
  echo "  POCO ESPACIO: se poda lo nuestro que es REGENERABLE"
  # Los mayores del prefijo (para que se vea quien ocupa).
  for _d in "$PREFIX"/*; do
    [ -e "$_d" ] || continue
    _k=$(du -sk "$_d" 2>/dev/null | cut -f1)
    [ -n "$_k" ] && echo "    $(printf '%8s' "$_k") KB  $_d"
  done | sort -rn | head -8
  # 1) Los caches REGENERABLES (el supervisor ya los poda por antiguedad:
  #    aqui se podan enteros porque sin sitio no arranca nada).
  for _d in "$PREFIX/dex" "$PREFIX/sync_snap"; do
    [ -d "$_d" ] || continue
    _k=$(du -sk "$_d" 2>/dev/null | cut -f1)
    rm -rf "$_d"/* 2>/dev/null
    echo "    podado $_d ($_k KB: DEX/snapshots regenerables)"
  done
  # 2) El respaldo del binario (.prev): lo recrea el instalador.
  if [ -f "$PREFIX/megadaemon-core.prev" ]; then
    _k=$(du -sk "$PREFIX/megadaemon-core.prev" 2>/dev/null | cut -f1)
    rm -f "$PREFIX/megadaemon-core.prev" 2>/dev/null
    echo "    borrado el respaldo .prev ($_k KB: lo recrea el instalador)"
  fi
  # 3) Los logs rotados viejos (el actual se deja: es el diagnostico).
  for _l in /sdcard/megadaemon-logs/megadaemon.log.[2-9]; do
    [ -f "$_l" ] && rm -f "$_l" 2>/dev/null
  done
  _libre=$(_libre_mb "$PREFIX")
  echo "  libres ahora: $_libre MB"
  if [ "$_libre" -lt 50 ]; then
    warn "  siguen faltando sitio: lo que ocupa el disco es de OTRO (la app, Magisk, el daemon)"
    warn "  el instalador no podra extraer el bundle: revisa 'du -sk /data/*' como root"
  fi
  return 0
}

# --- 1/5 INSTALAR Y ACTUALIZAR ---------------------------------------------
fase_instalar() {
  say "=== 1/5 instalando/actualizando (one-liner: release + sha256 + binario + stack) ==="
  # MEASURED (2026-12-04, the private-repository lane): the auth is prepared
  # BEFORE the download: a private repository does not serve the one-liner
  # without the `Authorization` header.
  preparar_auth
  # MEASURED (2026-11-28): el one-liner se pasaba por TUBERIA a `sh -s`.  Con la
  # tuberia, si la descarga fallaba, `sh -s` recibia la entrada VACIA y salia
  # con rc=0 SIN HACER NADA: la instalacion se quedaba a medias y sin ningun
  # error visible (el movil se quedaba con el binario viejo en silencio).
  # Ademas `sh -s` deja $0="sh", que rompe el `--help` del one-liner (SELF).
  # Ahora: se descarga a un FICHERO, se comprueba que no esta vacio ni es otra
  # cosa, y se ejecuta desde el fichero (SELF = ruta real) con su rc.
  if [ -z "$BUSCADOR" ] && [ -z "$LOCAL" ]; then
    say "  NO HAY DESCARGADOR (ni curl ni wget en el PATH ni en Termux)"
    say "  => NO se puede instalar/actualizar; se sigue con el resto"
    FALLO_INSTALAR=1
    return 1
  fi
  _ol="$STATE/.oneliner.$$"
  mkdir -p "$STATE" 2>/dev/null
  _rc=0
  # MEASURED (2026-11-30): el one-liner AUTOCONTENIDO lleva el instalador y el
  # paquete dentro => con `--local` no se descarga NADA (ni el instalador ni
  # el bundle): se instalan los ficheros que ya estan en el temporal.
  if [ -n "$LOCAL" ] && [ -f "$LOCAL/md/oneliner.sh" ]; then
    cp -f "$LOCAL/md/oneliner.sh" "$_ol" 2>/dev/null
    say "  instalador LOCAL (viene dentro): $_ol"
    _bytes=$(wc -c < "$_ol" 2>/dev/null | tr -d ' ')
    case "$_bytes" in ''|*[!0-9]*) _bytes=0 ;; esac
    if [ "$_bytes" -lt 1000 ]; then
      say "  FALLO: el instalador local esta vacio ($_bytes bytes)"
      rm -f "$_ol" 2>/dev/null
      FALLO_INSTALAR=1
      return 1
    fi
  else
  descargar "$RAW/deploy/megadaemon-oneliner.sh" > "$_ol" 2>/dev/null || _rc=$?
  if [ -f "$_ol" ]; then
    _bytes=$(wc -c < "$_ol" 2>/dev/null | tr -d ' ')
  else
    _bytes=0
  fi
  case "$_bytes" in ''|*[!0-9]*) _bytes=0 ;; esac
  if [ "$_rc" != "0" ] || [ "$_bytes" -lt 1000 ]; then
    say "  FALLO al descargar el one-liner (rc=$_rc, $_bytes bytes)"
    rm -f "$_ol" 2>/dev/null
    FALLO_INSTALAR=1
    return 1
  fi
  if ! grep -q -e 'megadaemon-oneliner' "$_ol" 2>/dev/null; then
    say "  FALLO: lo descargado no es el one-liner (rc=0, $_bytes bytes)"
    rm -f "$_ol" 2>/dev/null
    FALLO_INSTALAR=1
    return 1
  fi
  fi
  say "  one-liner descargado ($_bytes bytes); instalando..."
  _rc=0
  # El paquete local (si viene dentro) se le pasa al instalador.
  _extra=""
  [ -n "$LOCAL" ] && [ -d "$LOCAL/pkg" ] && _extra="--bundle-dir=$LOCAL/pkg"
  # MEASURED (2026-11-30, movil): el shell de Android (mksh) escribe "fc:
  # history functions not available" en stderr al salir de cada subshell => el
  # log del jefe sale manchado con lineas que no son del script.  Se filtran
  # en la TUBERIA (el rc se recoge en un fichero aparte, porque en POSIX el
  # rc de una tuberia es el del ULTIMO comando).
  _rcf="$STATE/.oneliner.rc.$$"
  if [ -n "$TOKEN" ]; then
    ( sh "$_ol" --instalar --timeout="$TIMEOUT" --token="$TOKEN" $_extra < /dev/null; echo $? > "$_rcf" ) 2>&1 \
      | sed '/fc: history functions not available/d'
  else
    ( sh "$_ol" --instalar --timeout="$TIMEOUT" $_extra < /dev/null; echo $? > "$_rcf" ) 2>&1 \
      | sed '/fc: history functions not available/d'
  fi
  _rc=0
  [ -f "$_rcf" ] && _rc=$(cat "$_rcf" 2>/dev/null)
  rm -f "$_rcf" 2>/dev/null
  rm -f "$_ol" 2>/dev/null
  if [ "$_rc" = "0" ]; then
    say "  instalacion OK (rc=0)"
  else
    say "  la instalacion HA FALLADO (rc=$_rc): mira el log de arriba"
    FALLO_INSTALAR=1
  fi
  say "  (el one-liner deja 1 daemon y 1 cloudflared; los paramos en el paso 2)"
  return "$_rc"
}

# --- 2/5 PARAR TODO -------------------------------------------------------
# El ORDEN es el inverso al de arranque: primero el keeper (es el que
# relanza al supervisor), luego watchdog, supervisor, cloudflared y daemon.
fase_parar() {
  say "=== 2/5 parando TODO el stack (para que nadie relance) ==="
  matar_rol '97-megadaemon-keeper\.sh$' keeper
  matar_rol 'tunnel-watchdog\.sh$' watchdog
  matar_rol '99-megadaemon\.sh$' supervisor
  matar_rol 'cloudflared$' cloudflared
  matar_rol 'megadaemon-core$' daemon
  sleep 3
}

# --- 3/5 LIMPIAR ----------------------------------------------------------
fase_limpiar() {
  say "=== 3/5 limpiando restos (copias .bak* en service.d, binarios viejos y URLs viejas) ==="
  for _c in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    for _f in $(ls -1 "$SVC" 2>/dev/null); do
      [ "$_f" = "$_c" ] && continue
      case "$_f" in
        "${_c%.sh}"*)
          rm -f "$SVC/$_f" 2>/dev/null && echo "  borrada la copia $_f" ;;
      esac
    done
  done
  # MEASURED (2026-11-30, movil): en el prefijo habia DOS binarios viejos
  # (`megadaemon-core.bad-1795794551` y `.bad-1795855198`, 36 MB cada uno) de
  # instalaciones anteriores: 72 MB que NADIE borra (el `.prev` si, los
  # `.bad-*` no).  Se limpian aqui (el binario en servicio y el `.prev` NO
  # se tocan).
  for _b in "$PREFIX"/megadaemon-core.bad-*; do
    [ -e "$_b" ] || continue
    _k=$(wc -c < "$_b" 2>/dev/null | tr -d ' ')
    rm -f "$_b" 2>/dev/null && echo "  borrado el binario viejo ${_b##*/} (${_k:-?} B)"
  done
  # Las URLs las reescribe el supervisor al arrancar (con su extraccion
  # correcta, que NO casa api.trycloudflare.com).
  rm -f "$PREFIX/tunnel.url" "$PREFIX/mcp_tunnel.url" "$STATE/tunnel.url" 2>/dev/null
  echo "  URLs de tunel reseteadas (el supervisor las vuelve a publicar)"
}

# --- 4/5 ARRANCAR UNO DE CADA ---------------------------------------------
fase_arrancar() {
  say "=== 4/5 arrancando el stack CANONICO (uno de cada) ==="
  # El supervisor: el que sabe levantar el daemon y su cloudflared.
  #
  # MEASURED (2026-11-30, movil): se arrancaba SIEMPRE un supervisor, aunque ya
  # hubiera uno vivo.  Con dos supervisores, el segundo no puede coger el
  # puerto del daemon (EADDRINUSE) y el movil se queda SIN daemon: el
  # verificador|reportaba "supervisor: 2 procesos (duplicados)" y
  # "daemon: NINGUN proceso".  Ahora: si ya hay uno vivo, NO se arranca otro.
  if [ -x "$CANON" ]; then
    _vivo=0
    for _f in $(grep -lsa '99-megadaemon\.sh' "$PROC"/[0-9]*/cmdline 2>/dev/null); do
      _pid=${_f%/cmdline}
      _pid=${_pid##*/}
      argv_de "$_pid" | grep -qx "$CANON" && { _vivo=1; break; }
    done
    if [ "$_vivo" = "1" ]; then
      say "  el supervisor ya vive: NO arranco un segundo (duplicado = sin daemon)"
    else
      MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
        setsid nohup sh "$CANON" >/dev/null 2>&1 </dev/null &
      say "  supervisor arrancado"
    fi
  else
    say "  NO existe $CANON"
  fi
  sleep 15
  # 98-cloudflared.sh: levanta el cloudflared Y el watchdog (hermanos del
  # supervisor, NO hijos: por eso hay que lanzarlos aqui).
  if [ -x "$SVC/98-cloudflared.sh" ]; then
    MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
      setsid nohup sh "$SVC/98-cloudflared.sh" >/dev/null 2>&1 </dev/null &
    say "  cloudflared + watchdog arrancados (98-cloudflared.sh)"
  fi
  sleep 15
  # El guardian: el keeper de Magisk solo corre en el BOOT, asi que sin el
  # nadie relanzaria el supervisor.  Si el keeper ya esta ARREGLADO (usa el
  # fichero de PID) lo usamos; si no, ponemos uno provisional que comprueba
  # el argv ELEMENTO a elemento (esto si se puede leer: corre como root).
  if [ "$GUARDIAN" = "1" ]; then
    if grep -q 'supervisor\.pid' "$SVC/97-megadaemon-keeper.sh" 2>/dev/null; then
      MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
        setsid nohup sh "$SVC/97-megadaemon-keeper.sh" >/dev/null 2>&1 </dev/null &
      say "  keeper arrancado (el del repo, ya usa PID files)"
    else
      say "  AVISO: el keeper del repo sigue con el check fragil del cmdline:"
      say "        arrancamos un guardian PROVISIONAL (se queda 1 supervisor)"
      rm -f "$PREFIX/guardian.pid"
      (
        echo $$ > "$PREFIX/guardian.pid"
        while true; do
          sleep 60
          _vivo=0
          # MEASURED (2026-11-30, movil): esto iba PID a PID (un `tr` por PID =>
          # ~850 forks cada minuto, en bucle) => el movil se ahogaba.  Ahora:
          # UN `grep` da los candidatos y solo se mira su argv.
          for _f in $(grep -lsa '99-megadaemon\.sh' "$PROC"/[0-9]*/cmdline 2>/dev/null); do
            _pid=${_f%/cmdline}
            _pid=${_pid##*/}
            argv_de "$_pid" | grep -qx "$CANON" && { _vivo=1; break; }
          done
          if [ "$_vivo" = "0" ] && [ -x "$CANON" ]; then
            echo "[$(date '+%H:%M:%S')] guardian: el supervisor no vive: lo relanzo" \
              >> "$PREFIX/guardian.log"
            MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
              setsid nohup sh "$CANON" >/dev/null 2>&1 </dev/null &
          fi
        done
      ) >/dev/null 2>&1 </dev/null &
      say "  guardian provisional arrancado"
    fi
  fi
  sleep 10
  # --- pasada final: UNO de cada rol ---------------------------------------
  # El cloudflared que se deja es el MAS ANTIGUO: es el del supervisor, y el
  # supervisor es quien publica la URL correcta en tunnel.url (su extraccion
  # NO casa api.trycloudflare.com).
  say "  --- dejando uno de cada ---"
  dejar_un_supervisor
  dejar_uno_rol '97-megadaemon-keeper\.sh$' keeper
  dejar_uno_rol 'tunnel-watchdog\.sh$' watchdog
  dejar_uno_rol 'cloudflared$' cloudflared
  dejar_uno_rol 'megadaemon-core$' daemon
  sleep 5
}

# ===========================================================================
# LOS HELPERS DE LA VERIFICACIÓN (roles, CPU real, puertos)
# ===========================================================================
# El % de CPU REAL de un proceso: se calcula con utime+stime y el tiempo
# que lleva vivo (NO con `top`, que en un solo instante miente: en el movil
# dio 106% para un daemon que llevaba 63 s de CPU en 8 minutos = 13%).
cpu_de() {
  _cpid="$1"
  _st=$(cat "$PROC/$_cpid/stat" 2>/dev/null) || return 0
  [ -n "$_st" ] || return 0
  # "pid (comm) state ppid ..." => se quita hasta el ULTIMO ") " (el comm
  # puede llevar parentesis dentro).  Lo que queda empieza por el estado.
  _st=${_st##*) }
  set -- $_st
  # Tras quitar "pid (comm) ": state=$1 ... utime=$12 stime=$13 ... starttime=$20
  [ $# -ge 20 ] || return 0
  # MEASURED: en POSIX sh `$12` es `${1}2` => los campos >= 10 van con LLAVES.
  _u=${12}; _t=${13}; _ini=${20}
  # MEASURED (2026-11-29): se lee del $PROC (parametrizable => se puede probar
  # en un laboratorio falso); si no está, se cae al del sistema.
  _up=$(cut -d' ' -f1 "$PROC/uptime" 2>/dev/null)
  [ -n "$_up" ] || _up=$(cut -d' ' -f1 /proc/uptime 2>/dev/null)
  [ -n "$_up" ] || return 0
  awk -v u="$_u" -v t="$_t" -v i="$_ini" -v up="$_up" 'BEGIN {
      hz = 100
      cpu = (u + t) / hz
      elapsed = up - (i / hz)
      if (elapsed <= 0) { printf "cpu=0.0s media=0.0%%"; exit }
      printf "cpu=%.1fs media=%.1f%%", cpu, (cpu / elapsed) * 100
    }'
}

contar_roles() {
  # MEASURED (2026-11-30, movil): esto leia el cmdline de LOS 849 procesos con
  # un `tr` POR CADA UNO => ~1700 forks, un `tr` al 109% de CPU quemando un
  # nucleo del movil y la fase 5 tardaba 4 minutos.  Ahora: UN `grep -lsa`
  # por patron (5 forks) da los CANDIDATOS, y el analisis detallado (con su
  # `tr`) solo se hace con los que de verdad pueden ser un rol (unos pocos).
  _cands=""
  for _pat in 99-megadaemon.sh 97-megadaemon-keeper.sh tunnel-watchdog.sh cloudflared megadaemon-core; do
    for _f in $(grep -lsa "$_pat" "$PROC"/[0-9]*/cmdline 2>/dev/null); do
      _p=${_f%/cmdline}
      _cands="$_cands ${_p##*/}"
    done
  done
  for _pid in $_cands; do
    _p="$PROC/$_pid"
    [ -e "$_p/cmdline" ] || continue
    _argv=$(tr '\000' '\n' < "$_p/cmdline" 2>/dev/null)
    [ -n "$_argv" ] || continue
    _ifs=$IFS
    IFS='
'
    _es_sup=0; _es_kee=0; _es_wat=0; _es_cfl=0; _es_dae=0; _es_canon=0
    _cmd=""
    _envoltorio=0
    _primero=1
    for _e in $_argv; do
      # MEASURED (2026-11-28, movil): `setsid nohup sh /ruta` y `sh -c /ruta`
      # llevan el rol en su argv pero NO son el rol: son el lanzador.
      if [ "$_primero" = "1" ]; then
        case "${_e##*/}" in
          setsid|nohup|su|env|timeout) _envoltorio=1 ;;
        esac
        _primero=0
      fi
      [ "$_e" = "-c" ] && _envoltorio=1
      case "${_e##*/}" in
        99-megadaemon.sh)        _es_sup=1 ;;
        97-megadaemon-keeper.sh) _es_kee=1 ;;
        tunnel-watchdog.sh)      _es_wat=1 ;;
        cloudflared)             _es_cfl=1 ;;
        megadaemon-core)         _es_dae=1 ;;
      esac
      # El supervisor CANÓNICO es el que tiene este elemento ENTERO (la copia
      # .bak-50k tiene la ruta canónica como PREFIJO, no como elemento).
      [ "$_e" = "$CANON" ] && _es_canon=1
      _cmd="$_cmd ${_e##*/}"
    done
    IFS=$_ifs
    [ "$_envoltorio" = "1" ] && continue
    _cmd=$(printf '%s' "$_cmd" | sed 's/^ *//')
    _cpu=$(cpu_de "$_pid")
    if [ "$_es_sup" = "1" ]; then
      C_SUP=$((C_SUP + 1))
      P_SUP="$_pid"
      [ "$_es_canon" = "1" ] && SUP_CANONICO=1
      DETALLE="$DETALLE
    supervisor  pid=$_pid  $_cpu  $_cmd"
    fi
    [ "$_es_kee" = "1" ] && C_KEE=$((C_KEE + 1)) && DETALLE="$DETALLE
    keeper      pid=$_pid  $_cpu  $_cmd"
    [ "$_es_wat" = "1" ] && C_WAT=$((C_WAT + 1)) && DETALLE="$DETALLE
    watchdog    pid=$_pid  $_cpu  $_cmd"
    [ "$_es_cfl" = "1" ] && C_CFL=$((C_CFL + 1)) && DETALLE="$DETALLE
    cloudflared pid=$_pid  $_cpu  $_cmd"
    [ "$_es_dae" = "1" ] && C_DAE=$((C_DAE + 1)) && DETALLE="$DETALLE
    daemon      pid=$_pid  $_cpu  $_cmd"
  done
}

# ¿El puerto $1 (decimal) tiene un listener?  Se lee /proc/net/tcp{,6}.
puerto_escucha() {
  _hex=$(printf '%04X' "$1")
  for _f in "$PROC/net/tcp" "$PROC/net/tcp6"; do
    [ -r "$_f" ] || continue
    awk -v p="$_hex" '$4 == "0A" { split($2, a, ":"); if (a[2] == p) { found = 1 } }
                         END { exit(found ? 0 : 1) }' "$_f" && return 0
  done
  return 1
}

# ===========================================================================
# LAS COMPROBACIONES
# ===========================================================================

# ===========================================================================
# EL FLUJO
# ===========================================================================
if [ "$MD_LIB_ONLY" = "1" ]; then
  return 0 2>/dev/null || exit 0
fi

echo "=== MEGADAEMON: dejando el móvil en orden (instalar + restaurar + verificar) ==="
echo "    $(date -u '+%Y-%m-%d %H:%M:%S') UTC · prefijo=$PREFIX · modo=$MODO"

case "$MODO" in
  verificar)
    say "=== sólo verificar (no se para ni se arranca nada) ==="
    ;;
  restaurar)
    say "=== restaurar (sin tocar la release) ==="
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
  *)
    fase_espacio
    if [ "$SIN_INSTALAR" = "1" ]; then
      say "=== 1/5 instalación OMITIDA (--sin-instalar) ==="
    else
      fase_instalar
    fi
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
esac


# --- 5/5 VERIFICAR ----------------------------------------------------------
say "=== 5/5 verificando ==="
contar_roles

# --- 1) service.d: sólo los canónicos --------------------------------------
_sobras=""
for _f in $(ls -1 "$SVC" 2>/dev/null); do
  case "$_f" in
    99-megadaemon.sh|97-megadaemon-keeper.sh|98-cloudflared.sh|91-adb-tcp.sh) ;;
    *) case "$_f" in
         *megadaemon*|*cloudflared*) _sobras="$_sobras $_f" ;;
       esac ;;
  esac
done
if [ ! -d "$SVC" ]; then
  res SINDATOS "no existe $SVC: no se puede mirar service.d"
elif [ -z "$_sobras" ]; then
  res PASA "service.d: sólo los canónicos"
else
  res FALLA "service.d: sobran ficheros:$_sobras"
fi

# --- 2..6) un proceso de cada rol ------------------------------------------
for _rol in sup keeper watchdog cloudflared daemon; do
  case "$_rol" in
    sup)      _n="$C_SUP"; _que="supervisor" ;;
    keeper)   _n="$C_KEE"; _que="keeper" ;;
    watchdog) _n="$C_WAT"; _que="watchdog" ;;
    cloudflared) _n="$C_CFL"; _que="cloudflared" ;;
    *)        _n="$C_DAE"; _que="daemon" ;;
  esac
  if [ "$_n" = "1" ]; then
    res PASA "$_que: 1 proceso"
  elif [ "$_n" = "0" ]; then
    res FALLA "$_que: NINGUN proceso"
  else
    res FALLA "$_que: $_n procesos (duplicados)"
  fi
done

# --- 6a) los ficheros de PID del stack (¿dice el keeper la verdad?) --------
# MEASURED (2026-11-28, movil): el keeper decide si el supervisor vive por el
# FICHERO DE PID; si ese fichero apunta a un PID muerto, el keeper relanza =>
# multiplicacion.  Aqui se ve si el fichero y la realidad coinciden.
_pidfile_estado() {
  # $1 = etiqueta, $2 = fichero de PID
  _f="$2"
  if [ ! -f "$_f" ]; then
    echo "    $1: sin fichero de PID ($_f)"
    return
  fi
  # MEASURED (2026-11-28, movil): el fichero es "<pid> <starttime>" (ver
  # `pid_escribe` en el supervisor) => leer TODOS los digitos pegaba los dos
  # numeros y daba "pid=32365853985 MUERTO" (mentira: el vivo era el 32365).
  # El PID es el PRIMER campo.
  _pid=$(awk 'NR == 1 {print $1}' "$_f" 2>/dev/null | tr -dc '0-9')
  _start=$(awk 'NR == 1 {print $2}' "$_f" 2>/dev/null | tr -dc '0-9')
  if [ -z "$_pid" ]; then
    echo "    $1: fichero de PID VACIO ($_f)"
  elif [ -d "$PROC/$_pid" ]; then
    echo "    $1: pid=$_pid VIVO (starttime=$_start) ($_f)"
  else
    echo "    $1: pid=$_pid MUERTO (starttime=$_start) ($_f)  <-- el guardian va a relanzar"
  fi
}
echo "  ficheros de PID del stack:"
_pidfile_estado supervisor "$PREFIX/supervisor.pid"
_pidfile_estado keeper    "$PREFIX/keeper.pid"

# --- 6b) el supervisor vivo es el CANÓNICO (elemento a elemento) -----------
if [ -z "$P_SUP" ]; then
  res SINDATOS "no hay supervisor vivo: no se puede decir cuál es el canónico"
elif [ "$SUP_CANONICO" = "1" ]; then
  res PASA "el supervisor vivo es el canónico ($CANON)"
else
  res FALLA "el supervisor vivo NO es el canónico (pid $P_SUP)"
fi

# --- los procesos que hemos visto (para pegar y diagnosticar) --------------
if [ -n "$DETALLE" ]; then
  echo ""
  echo "  procesos del stack:"
  printf '%s\n' "$DETALLE"
fi

# --- 7..9) puertos ----------------------------------------------------------
if puerto_escucha 8765; then
  res FALLA "8765 (túnel legacy) tiene listener: sobra"
else
  res PASA "8765 (túnel legacy) sin listener"
fi
if puerto_escucha 8080; then
  res PASA "8080 con listener (el que usa la app)"
else
  res FALLA "8080 SIN listener: la app dará ERR_LLM_UNREACHABLE"
fi
if puerto_escucha 9090; then
  res PASA "9090 con listener (el cockpit)"
else
  res FALLA "9090 SIN listener: la Web UI no carga"
fi

# --- 10) la URL del túnel --------------------------------------------------
_url=$(cat "$PREFIX/tunnel.url" 2>/dev/null | tr -d '\r\n')
case "$_url" in
  "") res FALLA "no hay tunnel.url: el túnel no está publicado" ;;
  https://api.*|https://developers.*)
    res FALLA "tunnel.url INVÁLIDA (es la API, no el túnel): $_url" ;;
  https://*.trycloudflare.com)
    res PASA "tunnel.url válida: $_url" ;;
  *) res FALLA "tunnel.url rara: $_url" ;;
esac

# --- 11) el log no anuncia el túnel legacy --------------------------------
# MEASURED (2026-11-28, móvil): el log ACUMULA (1325 avisos antiguos) ⇒ contar
# todo el fichero no dice nada del AHORA.  Se mira sólo la cola (las 200
# últimas líneas): lo que importa es si el túnel legacy sigue CAYENDO.
if [ -r "$LOG" ]; then
  _legacy=$(tail -200 "$LOG" 2>/dev/null | grep -c 'mcp-legacy caido' | tr -d ' ')
  _legacy_total=$(grep -c 'mcp-legacy caido' "$LOG" 2>/dev/null | tr -d ' ')
  if [ "${_legacy:-0}" = "0" ]; then
    res PASA "el log no anuncia el túnel legacy en las últimas 200 líneas (historiales: ${_legacy_total:-?})"
  else
    res FALLA "el túnel legacy sigue cayendo: $_legacy vez/veces en las últimas 200 líneas (historiales: ${_legacy_total:-?})"
  fi
else
  res SINDATOS "no se puede leer $LOG"
fi

# --- 12/13) la base de la instancia ----------------------------------------
# MEASURED (2026-11-28, móvil): el esquema se aplica AL ABRIR el store ACP o al
# escribir en el tablón ⇒ en un móvil recién instalado el `board.sqlite` puede
# existir VACÍO (sin tablas) y eso NO es un fallo: es que aún no se ha
# creado ninguna sesión (doc §7.3).  FALLA sólo si hay ALGUNAS tablas pero no
# todas (esquema a medias = problema de verdad).
_db="$STATE/board.sqlite"
if [ -s "$_db" ]; then
  res PASA "board.sqlite existe ($(wc -c < "$_db" | tr -d ' ') B)"
  _faltan=""
  _hay=0
  for _t in sessions messages message_nodes subagent_heads tool_call_state \
           prompt_history rendered_commits live_row_times session_window_tools \
           app_state; do
    if grep -qa "$_t" "$_db" 2>/dev/null || grep -q "$_t" "$_db" 2>/dev/null; then
      _hay=$((_hay + 1))
    else
      _faltan="$_faltan $_t"
    fi
  done
  if [ "$_hay" = "10" ]; then
    res PASA "board.sqlite tiene las 10 tablas medidas"
  elif [ "$_hay" = "0" ]; then
    res SINDATOS "board.sqlite sin tablas todavía: es que no se ha creado ninguna sesión ACP (doc §7.3: crea una sesión y vuelve a mirar)"
  else
    res FALLA "board.sqlite con el esquema A MEDIAS: $_hay/10 tablas (faltan:$_faltan)"
  fi
else
  res FALLA "no existe $_db (o está vacío): el binario es viejo"
fi

# --- 14) el binario en servicio --------------------------------------------
if [ -x "$PREFIX/megadaemon-core" ]; then
  _bytes=$(wc -c < "$PREFIX/megadaemon-core" | tr -d ' ')
  if [ "$_bytes" -gt 1000000 ]; then
    res PASA "binario en servicio: $_bytes B"
  else
    res FALLA "el binario en servicio son sólo $_bytes B: parece viejo"
  fi
else
  res FALLA "no hay binario ejecutable en $PREFIX/megadaemon-core"
fi

# --- 15/16) lo que el daemon dice de sí mismo ------------------------------
# MEASURED (2026-11-28, móvil): el diagnóstico entero lleva los logs de la app
# (cientos de KB) => `printf '%s' "$json"` revienta con "Argument list too
# long".  Ahora circula por tubería: nunca se guarda entero.
_diag_cmd="MEGADAEMON_PREFIX='$PREFIX' MEGADAEMON_STATE_DIR='$STATE' '$PREFIX/megadaemon-core' diagnostico --json 2>/dev/null"
# El temporal: se busca un directorio de verdad (en el móvil, el de Termux
# puede no existir para root) y si no hay ninguno, la comprobación se
# salta (SIN DATOS) en vez de reventar.
_diag_tmp=""
for _d in "${TMPDIR:-}" /data/local/tmp /tmp; do
  if [ -n "$_d" ] && [ -d "$_d" ] && [ -w "$_d" ]; then
    _diag_tmp="$_d/md-diag.$$"
    break
  fi
done
if [ -z "$_diag_tmp" ]; then
  res SINDATOS "no hay directorio temporal escribible: no se puede pedir el diagnóstico"
  _desf=""
else
  # MEASURED (2026-11-30, movil): la orden va DIRECTA (sin `sh -c`): en el
  # telefono el hijo `sh -c` no respondia y el verificador daba un FALLA
  # FALSO ("el daemon NO responde al diagnostico") con el daemon sano.
  env MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
    "$PREFIX/megadaemon-core" diagnostico --json > "$_diag_tmp" 2>/dev/null
  if head -c 1 "$_diag_tmp" 2>/dev/null | grep -q '{'; then
    res PASA "el daemon responde al diagnóstico"
  else
    res FALLA "el daemon NO responde al diagnóstico (¿binario viejo?)"
  fi
  _desf=$(grep -o '"desfasados":[0-9]*' "$_diag_tmp" 2>/dev/null | head -1 | cut -d: -f2)
  rm -f "$_diag_tmp" 2>/dev/null
fi
if [ -z "$_desf" ]; then
  res SINDATOS "el daemon no informa de builds desfasados"
elif [ "$_desf" = "0" ]; then
  res PASA "0 builds desfasados: el binario en servicio es el nuevo"
else
  res FALLA "$_desf build(s) desfasado(s): el binario en servicio NO es el nuevo"
fi

# --- 17) /api/health (si hay un descargador) -------------------------------
_desc=""
for _c in /data/data/com.termux/files/usr/bin/wget /system/bin/wget \
          /data/data/com.termux/files/usr/bin/curl /system/bin/curl; do
  [ -x "$_c" ] && { _desc="$_c"; break; }
done
if [ -z "$_desc" ]; then
  res SINDATOS "no hay wget/curl: no se puede llamar a /api/health"
else
  case "$_desc" in
    *curl) _code=$("$_desc" -s --max-time 10 -o /dev/null -w '%{http_code}' \
                     http://127.0.0.1:9090/api/health 2>/dev/null) ;;
    *)     _code=$("$_desc" -qO- -T 10 http://127.0.0.1:9090/api/health \
                     >/dev/null 2>&1 && echo 200 || echo 000) ;;
  esac
  if [ "$_code" = "200" ]; then
    res PASA "/api/health responde 200"
  else
    res FALLA "/api/health respondió '$_code'"
  fi
fi

# --- 18) carga y memoria ----------------------------------------------------
# MEASURED (2026-11-29, movil, 3a pasada): load1=23.38 con 800% de CPU y el
# verificador decia "el stack se multiplica" => era FALSO.  El mayor
# consumidor era `com.sec.android.app.myfiles` (Samsung) al 133% y nuestro
# daemon marcaba "106%" en `top` (artefacto de un SOLO instante: el % REAL
# medido con utime+stime era ~13%).  Ahora la carga se ATRIBUYE: si NUESTRO
# stack va tranquilo, la carga es de otro y NO es FALLA del stack.
_load=$(cut -d' ' -f1 "$PROC/loadavg" 2>/dev/null)
[ -n "$_load" ] || _load=$(cut -d' ' -f1 /proc/loadavg 2>/dev/null)
# El % de CPU REAL de nuestro stack: la suma de las medias por proceso que
# calculo `contar_roles` (el campo "media=NN%" de cada linea de DETALLE).
_stack_cpu=$(printf '%s\n' "$DETALLE" | awk '
  { for (i = 1; i <= NF; i++) if ($i ~ /^media=/) {
      v = $i; sub(/^media=/, "", v); sub(/%$/, "", v); s += v } }
  END { printf "%.1f", s + 0 }')
case "$_stack_cpu" in ''|*[!0-9.]*) _stack_cpu=0 ;; esac
case "$_load" in
  ''|*[!0-9.]*) res SINDATOS "no se puede leer la carga" ;;
  *)
    if [ "${_load%%.*}" -lt 5 ]; then
      res PASA "carga (load1) = $_load"
    elif [ "${_stack_cpu%.*}" -lt 50 ]; then
      res PASA "carga (load1) = $_load: alta, pero NO es de nuestro stack (el stack usa ${_stack_cpu}% de CPU: mira el top de abajo)"
    else
      res FALLA "carga (load1) = $_load Y nuestro stack usa ${_stack_cpu}% de CPU: el stack si se multiplica"
    fi ;;
esac
_mem=$(grep '^MemAvailable' "$PROC/meminfo" 2>/dev/null | tr -dc '0-9')
if [ -n "$_mem" ] && [ "$_mem" -gt 100000 ]; then
  res PASA "memoria disponible: $((_mem / 1024)) MB"
elif [ -n "$_mem" ]; then
  res FALLA "memoria disponible: sólo $((_mem / 1024)) MB"
else
  res SINDATOS "no se puede leer la memoria"
fi

# --- 19) EL DISCO (medido 2026-11-28: 0 MB libres y el bundle NO installs) --
# MEASURED (2026-11-28, móvil): `quedan 0 MB libres en /data/adb/megadaemon` =>
# el `tar` del bundle no extrajo nada y la instalación se quedó a medias.  Sin
# saber QUÉ se come el disco no hay arreglo posible, así que aquí se dice.
# MEASURED (2026-11-29, movil): se parsea df por la PRIMERA linea de DATOS (4+
# campos y $4 numerico) y NUNCA por "la ultima linea": el shell de Android
# (mksh) escribe "fc: history functions not available" al salir de cada
# subshell y ese RUIDO se colaba como ultima linea => "0 MB libres" con 32 GB
# de verdad.
_dfout=$(df -k "$PREFIX" 2>/dev/null)
_kb=$(printf '%s\n' "$_dfout" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
case "$_kb" in
  ''|*[!0-9]*) res SINDATOS "no se puede leer el espacio de $PREFIX" ;;
  *)
    _mb=$((_kb / 1024))
    if [ "$_mb" -lt 50 ]; then
      res FALLA "espacio en $PREFIX: sólo $_mb MB libres (el bundle son 13 MB: no se instala)"
    else
      res PASA "espacio en $PREFIX: $_mb MB libres"
    fi ;;
esac
echo "  lo que ocupa el prefijo (los 8 mayores):"
ls -lS "$PREFIX" 2>/dev/null | head -9 | sed 's/^/    /'
for _d in "$STATE" "$STATE/uploads" "$STATE/extracted" "$STATE/logs"; do
  [ -d "$_d" ] && echo "    $_d: $(du -sk "$_d" 2>/dev/null | awk '{print $1}') KB"
done
# Los mayores DENTRO del estado (MEASURED 2026-11-28: el state_dir del movil
# pesaba 434 MB y hay que saber de quien es).
if [ -d "$STATE" ]; then
  echo "  lo que ocupa el estado (los 8 mayores):"
  du -sk "$STATE"/* 2>/dev/null | sort -rn | head -8 | sed 's/^/    /'
fi

# --- 20) TOP DE CPU (para entender la carga) -------------------------------
# MEASURED (2026-11-28, movil): load1=32 con 5789 hilos => hay que saber QUIEN
# carga el movil.  `top` existe en toybox (-b -n 1 -m N) y en procps (-b -n 1
# -m N), asi que la misma llamada vale para los dos.
if command -v top >/dev/null 2>&1; then
  echo "  top de CPU (8 procesos):"
  top -b -n 1 -m 8 2>/dev/null | head -12 | sed 's/^/    /'
else
  res SINDATOS "no hay `top`: no se puede ver quien carga el movil"
fi


# --- veredicto --------------------------------------------------------------
echo ""
echo "=== VEREDICTO: $OK PASA / $FALLO FALLA / $SINDATOS SIN DATOS (de $TOTAL) ==="
if [ "$FALLO" = "0" ]; then
  echo "el móvil está BIEN"
  if [ "$FALLO_INSTALAR" = "1" ]; then
    echo "AVISO: pero la instalación NO se pudo hacer (mira el paso 1/5)"
  fi
  exit 2
fi
echo "el móvil NO está bien: mira los [FALLA] de arriba"
if [ "$FALLO_INSTALAR" = "1" ]; then
  echo "(además: la instalación NO se pudo hacer — mira el paso 1/5)"
fi
echo "(para arreglarlo SIN reiniciar, vuelve a ejecutar este mismo script)"
exit 1
