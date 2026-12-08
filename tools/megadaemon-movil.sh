#!/bin/sh
# ===========================================================================
# megadaemon-movil.sh — ONE SCRIPT FOR THE ENTIRE MOBILE
# ===========================================================================
# What it does, in this order, and with ONE verdict at the end:
# 0. SPACE: how much there is and who occupies it (prune OURS if necessary)
# 1. INSTALL: release + sha256 + binary + stack (the one-liner of the repo)
# 2. STOP: the entire stack (first the keepers: they are the ones who relaunch)
# 3. CLEAN : .bak* copies in service.d and old tunnel URLs
# 4. START: ONE of each role (supervisor, keeper, watchdog, cloudflared,
# daemon) + a guardian to keep it alive
# 5. VERIFY: checks with PASS/FAIL/SIGNMENTS + verdict
#
# HOW TO USE (from Termux) — the SINGLE COMMAND:
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
#
# Or in two steps (if you prefer to see the file before running it):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh
#   su -mm -c "sh $HOME/md.sh"
#
# Options:
# --only=check only phase 5 (READ ONLY: nothing stops or starts)
# --without-install does not touch the release (phases 2-5)
# --without-guardian the guardian does not start
# --timeout=N seconds that the one-liner waits for the tunnel (45)
# --token=XXX passes the GitHub token to the one-liner
# --local=DIR the packet is INSIDE (self-contained): no network
#
# EXIT CODE: 0 = everything PASS · 1 = there are FAULTS · 2 = could not be installed.
#
# WHY THIS SCRIPT IS RELIABLE (what the mobile phone uncovered):
#   * el `df` se parsea por la LÍNEA (último campo = punto de montaje), nunca
# for "the last line": with the shell noise it came out "0 MB free" with
# 26 GB really and the installer refused to install;
# * stderr is NOT merged with stdout in anything that is parsed;
# * phase 1 downloads to a FILE, validates it and looks at its rc: the installation
# cannot fail silently;
#   * un envoltorio (`setsid nohup sh …`, `sh -c …`) NO cuenta como el rol;
#   * el PID se lee del PRIMER campo del fichero de PID ("<pid> <starttime>");
#   * el % de CPU es REAL (utime+stime sobre el tiempo de vida), no el `top`
# of a single moment;
# * the load is ATTRIBUTED: if the stack is going smoothly, the load belongs to someone else.
# ===========================================================================
set -u
# The Android shell (mksh) writes "fc: history functions not available" in
# stderr when exiting a script: it's noise, but if merged with stdout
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
# MEASURED (2026-11-30, mobile): with 45 s the installer got tired before
# el tunel levantara (el movil tarda en arrancar el stack) => decia "el movil
# "is NOT achievable yet" and relaunched the extra stack (the 7th round of the
# boss took 12 minutes).  The installer itself uses 120 s by default.
TIMEOUT=120
GUARDIAN=1
MODO=todo
SIN_INSTALAR=0
# If phase 1 fails to install, the rest follows but the summary says so.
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
    # downloads nothing (neither the installer nor the bundle).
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

# --- library mode (for bank) ----------------------------------------
# With MD_LIB_ONLY=1 this script only DEFINES its functions (it does not execute the
# phases nor does it require root): this way it can be tested in a fake laboratory.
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
# --- helpers: the argv of a process, ELEMENT by element --------------------
# MEASURED: el `case` sobre el texto UNIDO no vale: la copia `.bak-50k` tiene
# the canonical route as PREFIX and would pass as canonical.
# MEASURED (2026-11-30, movil): el `2>/dev/null` va ANTES de la redireccion de
# input: if the file cannot be opened, the SHELL error is output
# stderr already redirected (with the opposite order seen on the screen).
argv_de() { tr '\000' '\n' 2>/dev/null < "$PROC/$1/cmdline"; }

# ¿algún elemento del argv de $1 TERMINA en $2? (p. ej. "cloudflared")
#
# MEASURED (2026-11-28, bank): this was `grep -q "$2\$"` => the pattern
# resultante era `99-megadaemon\.sh$$` (DOS anclas de fin) y GNU grep lo
# trata como un `$` LITERAL => NO casa con NADA y NO dice error: el
# restorer was BLIND (he could not find either the canonical supervisor or the
# copy .bak) => it stopped 0 processes, it did not leave one of each and the verification
# reportaba "vivos: 0" para todos los roles.  Con ERE y UN solo `$` el
# Behavior is correct: the canonical home and the .bak copy does not.
argv_acaba_en() {
  argv_de "$1" | grep -qE "$2"
}

pids_del_rol() {
  # $1 = ERE regular expression (callers pass the suffix with `$`).
  # Print the PIDs (one per line).
  # MEASURED (2026-11-30, movil): esto iba PID a PID (y `argv_acaba_en` lanzaba
  # a `tr` per PID => ~4000 forks on mobile: phase 2/5 took 4
  # minutos y quemaba un nucleo).  Ahora: UN `grep -lsa` da los candidatos
  # (few) and the END of the argv is checked only on those.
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
  # The one that remains is the CANONICAL (argv = canonical path, element a
  # element): the .bak-50k copy has the canonical path as PREFIX.
  #
  # MEASURED (2026-11-30, movil): esto iba PID a PID (2 forks por PID: `cat` +
  # `tr`) => ~3400 forks in each pass, and the phone was drowning (load1=26).
  # Ahora: UN `grep` da los candidatos y solo se lee el argv de esos.
  #
  # MEASURED (2026-11-30, mobile): in addition, MORE THAN ONE supervisor stayed: the
  # two were canonical and the "one by one" verification left them BOTH
  # (=> el daemon no podia coger el puerto y el movil se quedaba sin
  # daemon).  Now ONLY the one in the PID file is left (or the first one) and the
  # demas mueren.
  _cands=$(grep -lsa '99-megadaemon\.sh' "$PROC"/[0-9]*/cmdline 2>/dev/null)
  [ -z "$_cands" ] && return 0
  _pidsf=$(cat "$PREFIX/supervisor.pid" 2>/dev/null)
  _pidf=${_pidsf%% *}
  _quedado=0
  # MEASURED (2026-11-30, movil): con `set -u` esta variable se USABA antes de
  # exist (on the first round, if the PID of the PID file was the
  # primero) => "_quedado_pid: parameter not set" => la limpieza de
  # duplicados ABORTABA y se quedaban DOS supervisores canonicos vivos.
  _quedado_pid=""
  for _f in $_cands; do
    _p=${_f%/cmdline}
    _pid=${_p##*/}
    argv_de "$_pid" | grep -q '99-megadaemon\.sh$' || continue
    if argv_de "$_pid" | grep -qx "$CANON"; then
      # Canonical: the one from the PID file remains (if it is alive) or the first one.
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

# --- download: Termux's `curl` is NOT in the root PATH -------------
# MEASURED (2026-11-28, movil): con `su -mm -c` el PATH es el de root
# (/system/bin) => "curl: inaccessible or not found" y el paso de instalar
# it was skipped (the cell phone stayed with the old binary, without warning).
# Here you are looking for a real downloader: the PATH one, the Termux one, or wget.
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

# ===========================================================================
# LAS FASES 0/5 A 4/5 (espacio, instalar, parar, limpiar, arrancar)
# ===========================================================================
# --- 0/5 ESPACIO (antes de instalar) ---------------------------------------
# MEASURED (2026-11-28, movil): "quedan 0 MB libres en /data/adb/megadaemon" =>
# the `tar` of the bundle did NOT extract anything and the installation was left halfway (the
# mobile is left with the old binary).  Without knowing WHAT the disk eats, there is no
# possible arrangement, so here it is: (a) it says how much there is and who occupies it,
# (b) prune OURs that are regenerable and (c) measure again.
fase_espacio() {
  say "=== 0/5 espacio: cuanto hay y quien lo ocupa ==="
  _libre_mb() {
    # MEASURED (2026-11-28, movil): se buscaba la LINEA de df cuyo ultimo campo
    # es el punto de montaje.
    # MEASURED (2026-11-29, movil): eso NO BASTABA.  El shell de Android (mksh)
    # writes "fc: history functions not available" when exiting each subshell
    # y ese RUIDO entra en la salida => "la ultima linea" era el ruido => 0 MB
    # with 32 GB free.  Now the FIRST line of DATA is taken from df (4+
    # campos y $4 numerico) y NUNCA la ultima.
    _out=$(df -k "$1" 2>/dev/null)
    _kb=$(printf '%s\n' "$_out" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
    # MEASURED (2026-11-29): if you cannot MEASURE, say "?" (not "0 MB"), which
    # This is what made it believe that the phone was without a disk.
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
  # The elders of the prefix (so that it can be seen who occupies).
  for _d in "$PREFIX"/*; do
    [ -e "$_d" ] || continue
    _k=$(du -sk "$_d" 2>/dev/null | cut -f1)
    [ -n "$_k" ] && echo "    $(printf '%8s' "$_k") KB  $_d"
  done | sort -rn | head -8
  # 1) REGENERABLE caches (the supervisor already prunes them by age:
  # Here they were pruned whole because without space nothing starts).
  for _d in "$PREFIX/dex" "$PREFIX/sync_snap"; do
    [ -d "$_d" ] || continue
    _k=$(du -sk "$_d" 2>/dev/null | cut -f1)
    rm -rf "$_d"/* 2>/dev/null
    echo "    podado $_d ($_k KB: DEX/snapshots regenerables)"
  done
  # 2) The backup of the binary (.prev): it is recreated by the installer.
  if [ -f "$PREFIX/megadaemon-core.prev" ]; then
    _k=$(du -sk "$PREFIX/megadaemon-core.prev" 2>/dev/null | cut -f1)
    rm -f "$PREFIX/megadaemon-core.prev" 2>/dev/null
    echo "    borrado el respaldo .prev ($_k KB: lo recrea el instalador)"
  fi
  # 3) The old rotated logs (the current one is left: it is the diagnosis).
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
  # with rc=0 WITHOUT DOING ANYTHING: the installation was left halfway and without any
  # visible error (the phone stayed with the old binary in silence).
  # Additionally `sh -s` leaves $0="sh", which breaks the `--help` of the one-liner (SELF).
  # Now: it is downloaded to a FILE, it is checked that it is not empty or something else
  # thing, and is executed from the file (SELF = actual path) with its rc.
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
  # the bundle): the files that are already in the temporary are installed.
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
  # The local package (if included) is passed to the installer.
  _extra=""
  [ -n "$LOCAL" ] && [ -d "$LOCAL/pkg" ] && _extra="--bundle-dir=$LOCAL/pkg"
  # MEASURED (2026-11-30, movil): el shell de Android (mksh) escribe "fc:
  # history functions not available" in stderr when exiting each subshell => the
  # The boss's log comes out stained with lines that are not from the script.  They filter
  # in the PIPING (the rc is collected in a separate file, because in POSIX the
  # rc of a pipe is that of the LAST command).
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
# The ORDER is the inverse of the starting order: first the keeper (it is the one that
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
  # The URLs are rewritten by the supervisor at startup (with its extraction
  # correcta, que NO casa api.trycloudflare.com).
  rm -f "$PREFIX/tunnel.url" "$PREFIX/mcp_tunnel.url" "$STATE/tunnel.url" 2>/dev/null
  echo "  URLs de tunel reseteadas (el supervisor las vuelve a publicar)"
}

# --- 4/5 ARRANCAR UNO DE CADA ---------------------------------------------
fase_arrancar() {
  say "=== 4/5 arrancando el stack CANONICO (uno de cada) ==="
  # The supervisor: the one who knows how to raise the daemon and its cloudflared.
  #
  # MEASURED (2026-11-30, mobile): a supervisor was ALWAYS started, although it was already
  # there was one alive.  With two supervisors, the second cannot take the lead.
  # daemon port (EADDRINUSE) and the mobile is left WITHOUT daemon: the
  # verificador|reportaba "supervisor: 2 procesos (duplicados)" y
  # "daemon: NO process."  Now: if there is already one alive, another is NOT uprooted.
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
  # 98-cloudflared.sh: raise the cloudflared AND the watchdog (brothers of the
  # supervisor, NOT children: that's why you have to throw them here).
  if [ -x "$SVC/98-cloudflared.sh" ]; then
    MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
      setsid nohup sh "$SVC/98-cloudflared.sh" >/dev/null 2>&1 </dev/null &
    say "  cloudflared + watchdog arrancados (98-cloudflared.sh)"
  fi
  sleep 15
  # The Guardian: Magisk's keeper only runs in the BOOT, so without it
  # no one would relaunch the supervisor.  If the keeper is already FIXED (use the
  # PID file) we use it; If not, we put a provisional one that checks
  # the argv ELEMENT by element (this can be read: run as root).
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
          # ~850 forks every minute, in a loop) => the phone was drowning.  Now:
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
  # The cloudflared that is left is the OLDEST: it is that of the supervisor, and the
  # supervisor is the one who publishes the correct URL in tunnel.url (its extraction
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
  # can have parentheses inside).  What remains begins with the state.
  _st=${_st##*) }
  set -- $_st
  # Tras quitar "pid (comm) ": state=$1 ... utime=$12 stime=$13 ... starttime=$20
  [ $# -ge 20 ] || return 0
  # MEASURED: en POSIX sh `$12` es `${1}2` => los campos >= 10 van con LLAVES.
  _u=${12}; _t=${13}; _ini=${20}
  # MEASURED (2026-11-29): read from $PROC (parameterizable => can be tested
  # in a fake laboratory); If it is not there, it falls out of the system.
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
  # MEASURED (2026-11-30, mobile): this read the cmdline of THE 849 processes with
  # un `tr` POR CADA UNO => ~1700 forks, un `tr` al 109% de CPU quemando un
  # nucleo del movil y la fase 5 tardaba 4 minutos.  Ahora: UN `grep -lsa`
  # by pattern (5 forks) gives the CANDIDATES, and the detailed analysis (with its
  # `tr`) is only done with those that can really be a role (a few).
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
      # They carry the role in their argv but they are NOT the role: they are the caster.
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
      # The CANONICAL supervisor is the one that has this INTEGER element (the copy
      # .bak-50k has the canonical path as a PREFIX, not an element).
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

# Does port $1 (decimal) have a listener?  /proc/net/tcp{,6} is read.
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
# THE FLOW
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


# --- 5/5 VERIFY ----------------------------------------------------------
say "=== 5/5 verificando ==="
contar_roles

# --- 1) service.d: only the canonical ones --------------------------------------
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

# --- 2..6) a process for each role ------------------------------------------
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

# --- 6a) the stack PID files (is the keeper telling the truth?) --------
# MEASURED (2026-11-28, mobile): the keeper decides if the supervisor lives by the
# FICHERO DE PID; si ese fichero apunta a un PID muerto, el keeper relanza =>
# multiplication.  Here you can see if the file and reality match.
_pidfile_estado() {
  # $1 = etiqueta, $2 = fichero de PID
  _f="$2"
  if [ ! -f "$_f" ]; then
    echo "    $1: sin fichero de PID ($_f)"
    return
  fi
  # MEASURED (2026-11-28, mobile): the file is "<pid> <starttime>" (see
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

# --- the processes we have seen (to paste and diagnose) --------------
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

# --- 10) the tunnel URL --------------------------------------------------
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
# MEASURED (2026-11-28, mobile): the log ACCUMULATES (1325 old notices) ⇒ count
# The entire file says nothing about NOW.  You only look at the tail (the 200
# last lines): what matters is if the legacy tunnel keeps DOWN.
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
# MEASURED (2026-11-28, mobile): the scheme is applied WHEN OPEN the ACP store or when
# write to the board ⇒ on a newly installed mobile the `board.sqlite` can
# exist EMPTY (without tables) and that is NOT a failure: it is that it has not yet been
# created no session (doc §7.3).  FAILS only if there are SOME tables but no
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

# --- 15/16) what the daemon says about itself ------------------------------
# MEASURED (2026-11-28, mobile): the entire diagnosis contains the app logs
# (cientos de KB) => `printf '%s' "$json"` revienta con "Argument list too
# long". Now it circulates through a pipe: it is never saved in its entirety.
_diag_cmd="MEGADAEMON_PREFIX='$PREFIX' MEGADAEMON_STATE_DIR='$STATE' '$PREFIX/megadaemon-core' diagnostico --json 2>/dev/null"
# The temporary one: a real directory is searched (on the mobile, the Termux one
# may not exist for root) and if there are none, the check is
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
  # FALSE ("the daemon does NOT respond to the diagnosis") with the healthy daemon.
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

# --- 17) /api/health (if there is a downloader) -------------------------------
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
# The stack is going smoothly, the load belongs to someone else and it is NOT a FAILURE of the stack.
_load=$(cut -d' ' -f1 "$PROC/loadavg" 2>/dev/null)
[ -n "$_load" ] || _load=$(cut -d' ' -f1 /proc/loadavg 2>/dev/null)
# The % of REAL CPU of our stack: the sum of the averages per process that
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

# --- 19) THE DISK (measured 2026-11-28: 0 MB free and the bundle NO installs) --
# MEASURED (2026-11-28, móvil): `quedan 0 MB libres en /data/adb/megadaemon` =>
# The `tar` of the bundle did not extract anything and the installation was left halfway.  Without
# knowing WHAT eats the disk there is no possible fix, so here it is said.
# MEASURED (2026-11-29, mobile): df is parsed by the FIRST line of DATA (4+
# campos y $4 numerico) y NUNCA por "la ultima linea": el shell de Android
# (mksh) writes "fc: history functions not available" when exiting each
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
# The oldest WITHIN the state (MEASURED 2026-11-28: the state_dir of the mobile
# It weighed 434 MB and you have to know who it belongs to).
if [ -d "$STATE" ]; then
  echo "  lo que ocupa el estado (los 8 mayores):"
  du -sk "$STATE"/* 2>/dev/null | sort -rn | head -8 | sed 's/^/    /'
fi

# --- 20) TOP OF CPU (to understand the load) -------------------------------
# MEASURED (2026-11-28, movil): load1=32 con 5789 hilos => hay que saber QUIEN
# carga el movil.  `top` existe en toybox (-b -n 1 -m N) y en procps (-b -n 1
# -m N), so the same call works for both.
if command -v top >/dev/null 2>&1; then
  echo "  top de CPU (8 procesos):"
  top -b -n 1 -m 8 2>/dev/null | head -12 | sed 's/^/    /'
else
  res SINDATOS "no hay `top`: no se puede ver quien carga el movil"
fi


# --- verdict --------------------------------------------------------------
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
