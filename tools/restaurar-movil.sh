#!/bin/sh
# ===========================================================================
# restaurar-movil.sh — deja el móvil FUNCIONAL y ACTUALIZADO, SIN REINICIAR
# ===========================================================================
# MEASURED (2026-11-28, móvil Samsung + Magisk): el "pastel" de procesos (4
# supervisores, 4 watchdogs, 5 cloudflared, 6 daemons, load1=58) NO es un
# residuo: se RELANZA.  La causa está en `97-megadaemon-keeper.sh`:
# `[ -r "$_pp/cmdline" ] || continue` ⇒ si el cmdline no es legible, el
# proceso se cuenta como MUERTO ⇒ el keeper relanza al supervisor detrás del
# que ya está vivo ⇒ N supervisores ⇒ N cloudflared + N watchdogs + N
# daemons ⇒ load 58 ⇒ el túnel no arranca (HTTP 0).
#
# Este script NO reinicia el móvil.  Hace, en este orden:
#   1. INSTALAR/ACTUALIZAR (el one-liner: release, sha256, binario, stack,
#      núcleo forense).
#   2. PARAR todo el stack (primero los keepers: son los que relanzan).
#   3. LIMPIAR (copias .bak* en service.d, URLs de túnel obsoletas).
#   4. ARRANCAR uno de cada: supervisor canónico + 98-cloudflared (que
#      levanta cloudflared + watchdog) + un guardian.
#   5. VERIFICAR (recuento por rol, URL del túnel, build, /health).
#
# Uso (desde Termux):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/restaurar-movil.sh -o $HOME/restaurar.sh
#   su -mm -c "sh $HOME/restaurar.sh"
#
# Opciones:
#   --token=XXX   pasa el token de GitHub al one-liner (canal al repo).
#   --sin-guardian no arranca el guardian (si no quieres que reinicie el
#                 supervisor).
#   --timeout=N   segundos que espera el one-liner al túnel (por defecto 45).
# ===========================================================================
set -u

PREFIX=/data/adb/megadaemon
SVC=/data/adb/service.d
STATE="$PREFIX/state"
# MEASURED (2026-11-28, banco): el `/proc` es parametrizable para poder probar
# la deteccion de roles en un laboratorio falso (MD_PROC).  En el movil es
# el de verdad.
PROC="${MD_PROC:-/proc}"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main
CANON="$SVC/99-megadaemon.sh"
TOKEN=""
TIMEOUT=45
GUARDIAN=1
# Si la fase 1 no puede instalar (sin descargador o descarga rota), el resto
# sigue (parar, limpiar, arrancar, verificar) pero el resumen final lo dice.
FALLO_INSTALAR=0

while [ $# -gt 0 ]; do
  case "$1" in
    --token=*) TOKEN="${1#--token=}" ;;
    --sin-guardian) GUARDIAN=0 ;;
    --timeout=*) TIMEOUT="${1#--timeout=}" ;;
    -h|--help) sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "opción desconocida: $1" >&2; exit 2 ;;
  esac
  shift
done

# --- modo biblioteca (para el banco) ----------------------------------------
# MEASURED (2026-11-28): con MD_LIB_ONLY=1 este script sólo DEFINE sus
# funciones (el banco las prueba contra un /proc falso) y NO ejecuta las
# fases ni exige root.  En el móvil, sin esa variable, se comporta igual que
# siempre.  El guard está AL FINAL (justo antes de las fases) para que las
# funciones existan cuando se carga en modo biblioteca.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"

if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

# MEASURED (2026-11-28, movil): el one-liner imprime la hora en UTC (`date -u`)
# y el restaurador en hora local => los dos seemed un desfase de 1 HORA que
# hacia pensar en un cuelgue de 60 minutos (no habia ninguno).  Ahora los dos
# usan UTC.
say() { echo "[$(date -u '+%H:%M:%S')] $*"; }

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

descargar() {
  # $1 = url.  Escribe el contenido por stdout.
  case "$BUSCADOR" in
    *curl) "$BUSCADOR" -fsSL --retry 3 "$1" ;;
    *wget) "$BUSCADOR" -qO- "$1" ;;
    *) return 1 ;;
  esac
}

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

# --- 5/5 VERIFICAR --------------------------------------------------------
fase_verificar() {
  say "=== 5/5 verificando ==="
  for _rol in '99-megadaemon\.sh$' '97-megadaemon-keeper\.sh$' 'tunnel-watchdog\.sh$' 'cloudflared$' 'megadaemon-core$'; do
    _n=$(pids_del_rol "$_rol" | wc -l | tr -d ' ')
    echo "  vivos ($_rol): $_n"
  done
  echo "  --- service.d ---"
  ls -1 "$SVC" 2>/dev/null | sed 's/^/    /'
  echo "  --- URL del tunel ---"
  _u=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
  case "$_u" in
    https://api.*|https://developers.*|"") echo "    (vacia o INVALIDA: $_u)" ;;
    *) echo "    $_u" ;;
  esac
  echo "  --- daemon ---"
  _d="$PREFIX/megadaemon-core"
  if [ -x "$_d" ]; then
    echo "    binario: $(wc -c < "$_d" | tr -d ' ') B"
    MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
      "$_d" diagnostico --json 2>/dev/null | head -c 400
    echo
  else
    echo "    NO hay binario en $_d"
  fi
  echo "  --- carga ---"
  cat "$PROC/loadavg" 2>/dev/null || cat /proc/loadavg
}

# --- modo biblioteca: aquí se corta (el resto son las fases) ---------------
if [ "$MD_LIB_ONLY" = "1" ]; then
  return 0 2>/dev/null || exit 0
fi

fase_espacio
fase_instalar
fase_parar
fase_limpiar
fase_arrancar
fase_verificar
if [ "$FALLO_INSTALAR" = "1" ]; then
  say "=== restaurado (sin reiniciar), pero SIN INSTALAR: el movil sigue con el binario viejo ==="
  say "    (revisa el paso 1/5 de arriba: sin curl ni wget no se puede descargar)"
else
  say "=== restaurado (sin reiniciar). El guardian mantendra UN supervisor vivo. ==="
fi
exit 0
