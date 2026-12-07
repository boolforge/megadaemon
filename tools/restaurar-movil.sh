#!/bin/sh
# ===========================================================================
# restore-movil.sh — leaves the mobile FUNCTIONAL and UPDATED, WITHOUT RESETTING
# ===========================================================================
# MEASURED (2026-11-28, Samsung mobile + Magisk): the "cake" of processes (4
# supervisores, 4 watchdogs, 5 cloudflared, 6 daemons, load1=58) NO es un
# residuo: se RELANZA.  La causa está en `97-megadaemon-keeper.sh`:
# `[ -r "$_pp/cmdline" ] || continue` ⇒ si el cmdline no es legible, el
# process is counted as DEAD ⇒ the keeper relaunches the supervisor behind the
# who is already alive ⇒ N supervisors ⇒ N cloudflared + N watchdogs + N
# daemons ⇒ load 58 ⇒ el túnel no arranca (HTTP 0).
#
# This script DOES NOT restart the mobile.  Does, in this order:
#   1. INSTALAR/ACTUALIZAR (el one-liner: release, sha256, binario, stack,
#      núcleo forense).
# 2. STOP the entire stack (first the keepers: they are the ones who relaunch).
#   3. LIMPIAR (copias .bak* en service.d, URLs de túnel obsoletas).
# 4. BOOT one of each: canonical supervisor + 98-cloudflared (which
#      levanta cloudflared + watchdog) + un guardian.
# 5. CHECK (count by role, tunnel URL, build, /health).
#
# Uso (desde Termux):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/restaurar-movil.sh -o $HOME/restaurar.sh
#   su -mm -c "sh $HOME/restaurar.sh"
#
# Opciones:
#   --token=XXX   pasa el token de GitHub al one-liner (canal al repo).
# --sin-guardian does not start the guardian (if you do not want it to restart the
#                 supervisor).
# --timeout=N seconds that the one-liner waits for the tunnel (default 45).
# ===========================================================================
set -u

PREFIX=/data/adb/megadaemon
SVC=/data/adb/service.d
STATE="$PREFIX/state"
# MEASURED (2026-11-28, banco): el `/proc` es parametrizable para poder probar
# the detection of roles in a false laboratory (MD_PROC).  On mobile it is
# el de verdad.
PROC="${MD_PROC:-/proc}"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main
CANON="$SVC/99-megadaemon.sh"
TOKEN=""
TIMEOUT=45
GUARDIAN=1
# If phase 1 cannot install (no downloader or broken download), the rest
# It goes on (stop, clean, start, check) but the final summary says so.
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

# --- library mode (for bank) ----------------------------------------
# MEASURED (2026-11-28): with MD_LIB_ONLY=1 this script only DEFINES its
# functions (the bank tests them against a false /proc) and does NOT execute the
# phases nor does it require root.  On mobile, without that variable, it behaves the same as
# always.  The guard is AT THE END (just before the phases) so that the
# functions exist when loaded in library mode.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"

if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

# MEASURED (2026-11-28, mobile): one-liner prints time in UTC (`date -u`)
# y el restaurador en hora local => los dos seemed un desfase de 1 HORA que
# It made me think of a 60-minute hang (there wasn't one).  Now both
# usan UTC.
say() { echo "[$(date -u '+%H:%M:%S')] $*"; }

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

# --- library mode: here it is cut (the rest are the phases) ---------------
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
