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
# MEASURED: `case` on joined text fails because `.bak-50k` shares canonical prefix.
# MEASURED (2026-11-30, phone): `2>/dev/null` MUST precede `<` redirection so
# shell open errors are also silenced.
argv_de() { tr '\000' '\n' 2>/dev/null < "$PROC/$1/cmdline"; }

# Does any argv element of $1 END with $2? (e.g. "cloudflared")
# MEASURED (2026-11-28, bench): `grep -q "$2\$"` produced `99-megadaemon\.sh$$`
# (TWO end anchors), which GNU grep treated as literal `$` => matched NOTHING.
# With ERE and a single `$`, canonical matches and `.bak` does not.
argv_acaba_en() {
  argv_de "$1" | grep -qE "$2"
}

pids_del_rol() {
  # $1 = ERE pattern (callers pass `$` suffix). Prints PIDs (one per line).
  # MEASURED (2026-11-30, phone): PID-by-PID spawned ~4000 forks (4 min).
  # Now ONE `grep -lsa` finds candidates and only those are checked.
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
  # $1 = argv suffix, $2 = label
  _n=0
  for _pid in $(pids_del_rol "$1"); do
    kill -9 "$_pid" 2>/dev/null && { echo "  parado $_pid ($2)"; _n=$((_n + 1)); }
  done
  echo "  ($2 parados: $_n)"
  return 0
}

dejar_uno_rol() {
  # $1 = argv suffix, $2 = label. Keeps OLDEST (lowest PID) and kills the rest.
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
  # Keep the CANONICAL supervisor (exact argv element match; `.bak-50k` only
  # matches prefix).
  # MEASURED (2026-11-30, phone): PID-by-PID spawned ~3400 forks. Now ONE `grep`
  # finds candidates. Also deduplicates multiple canonicals: keep PID-file one
  # (or first) and kill the rest.
  _cands=$(grep -lsa '99-megadaemon\.sh' "$PROC"/[0-9]*/cmdline 2>/dev/null)
  [ -z "$_cands" ] && return 0
  _pidsf=$(cat "$PREFIX/supervisor.pid" 2>/dev/null)
  _pidf=${_pidsf%% *}
  _quedado=0
  # MEASURED (2026-11-30, phone): under `set -u`, using `_quedado_pid` before
  # init aborted dedup and left TWO canonical supervisors alive.
  _quedado_pid=""
  for _f in $_cands; do
    _p=${_f%/cmdline}
    _pid=${_p##*/}
    argv_de "$_pid" | grep -q '99-megadaemon\.sh$' || continue
    if argv_de "$_pid" | grep -qx "$CANON"; then
      # Canonical: keep PID-file instance (if alive) or first one.
      if [ "$_quedado" = "1" ] && [ "$_pid" != "$_pidf" ]; then
        kill -9 "$_pid" 2>/dev/null && \
          echo "  supervisor canonico duplicado $_pid eliminado (se queda uno)"
        continue
      fi
      if [ "$_pid" = "$_pidf" ]; then
        # Under `set -u`, guard against empty variable before calling `kill`.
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
# MEASURED (2026-11-28, phone): under `su -mm -c`, root PATH (/system/bin)
# lacked curl => install skipped silently. Search PATH, Termux, and wget.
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
  # $1 = url. Writes response body to stdout.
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
# MEASURED (2026-11-28, phone): at 0 MB free, bundle `tar` extracted nothing.
# Report free space/top consumers, prune our regenerable caches, and re-measure.
fase_espacio() {
  say "=== 0/5 espacio: cuanto hay y quien lo ocupa ==="
  _libre_mb() {
    # MEASURED (2026-11-29, phone): mksh stderr noise ("fc: history functions
    # not available") polluted the last line => match FIRST valid `df` data row.
    _out=$(df -k "$1" 2>/dev/null)
    _kb=$(printf '%s\n' "$_out" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
    # MEASURED (2026-11-29): return "?" if unmeasurable (not "0").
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
  # Largest entries in prefix (to show what uses space).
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
  # MEASURED (2026-11-28): piping the one-liner to `sh -s` exited rc=0 on empty
  # download and broke `--help` (`$0="sh"`). Download to a FILE, verify size
  # and marker, then execute from the file with its real exit code.
  if [ -z "$BUSCADOR" ] && [ -z "$LOCAL" ]; then
    say "  NO HAY DESCARGADOR (ni curl ni wget en el PATH ni en Termux)"
    say "  => NO se puede instalar/actualizar; se sigue con el resto"
    FALLO_INSTALAR=1
    return 1
  fi
  _ol="$STATE/.oneliner.$$"
  mkdir -p "$STATE" 2>/dev/null
  _rc=0
  # MEASURED (2026-11-30): self-contained one-liner bundles installer + package
  # inside => with `--local`, download NOTHING and install from temp files.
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
  # Pass local package (if bundled) to the installer.
  _extra=""
  [ -n "$LOCAL" ] && [ -d "$LOCAL/pkg" ] && _extra="--bundle-dir=$LOCAL/pkg"
  # MEASURED (2026-11-30, phone): mksh emits "fc: history functions not
  # available" on stderr; filter it in the pipe while saving real rc to a file.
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
# ORDER is reverse of boot: keeper first (it respawns supervisor), then
# watchdog, supervisor, cloudflared, and daemon.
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
  # MEASURED (2026-11-30, phone): old `.bad-*` binaries (36 MB each) lingered
  # in prefix. Clean them here (active binary and `.prev` are untouched).
  for _b in "$PREFIX"/megadaemon-core.bad-*; do
    [ -e "$_b" ] || continue
    _k=$(wc -c < "$_b" 2>/dev/null | tr -d ' ')
    rm -f "$_b" 2>/dev/null && echo "  borrado el binario viejo ${_b##*/} (${_k:-?} B)"
  done
  # URLs are rewritten by supervisor on boot (excluding api.trycloudflare.com).
  rm -f "$PREFIX/tunnel.url" "$PREFIX/mcp_tunnel.url" "$STATE/tunnel.url" 2>/dev/null
  echo "  URLs de tunel reseteadas (el supervisor las vuelve a publicar)"
}

# --- 4/5 ARRANCAR UNO DE CADA ---------------------------------------------
fase_arrancar() {
  say "=== 4/5 arrancando el stack CANONICO (uno de cada) ==="
  # Supervisor: starts daemon and its cloudflared.
  # MEASURED (2026-11-30, phone): starting a second supervisor caused
  # EADDRINUSE and left NO daemon. Skip if canonical supervisor is already alive.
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
  # 98-cloudflared.sh: starts cloudflared AND watchdog (siblings of supervisor).
  if [ -x "$SVC/98-cloudflared.sh" ]; then
    MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" \
      setsid nohup sh "$SVC/98-cloudflared.sh" >/dev/null 2>&1 </dev/null &
    say "  cloudflared + watchdog arrancados (98-cloudflared.sh)"
  fi
  sleep 15
  # Keeper: Magisk only runs service.d at boot. Use repo keeper if it already
  # uses PID files; otherwise launch a provisional one checking argv element-wise.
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
          # MEASURED (2026-11-30, phone): ONE `grep` yields candidates instead
          # of ~850 `tr` forks per minute.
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
  # Keep the OLDEST cloudflared (the supervisor's, which filters api.trycloudflare.com).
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
# REAL CPU% of a process from utime+stime over process lifetime (unlike `top`,
# whose single-instant snapshot showed 106% for 63s CPU over 8 min = 13%).
cpu_de() {
  _cpid="$1"
  _st=$(cat "$PROC/$_cpid/stat" 2>/dev/null) || return 0
  [ -n "$_st" ] || return 0
  # "pid (comm) state ppid ..." => strip up to LAST ") " (comm may contain parens).
  _st=${_st##*) }
  set -- $_st
  # After stripping "pid (comm) ": state=$1 ... utime=$12 stime=$13 ... starttime=$20
  [ $# -ge 20 ] || return 0
  # MEASURED: in POSIX sh `$12` is `${1}2` => fields >= 10 require braces.
  _u=${12}; _t=${13}; _ini=${20}
  # MEASURED (2026-11-29): read from $PROC (overridable in test lab); fallback to /proc.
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
  # MEASURED (2026-11-30, phone): reading all 849 cmdlines with one `tr` EACH
  # spawned ~1700 forks and took 4 min. Now ONE `grep -lsa` per pattern (5 forks)
  # yields only candidate PIDs for detailed argv inspection.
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
      # MEASURED (2026-11-28, phone): `setsid nohup sh /path` and `sh -c /path`
      # include the role in argv but are wrappers, not the role itself.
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
      # CANONICAL supervisor has this EXACT argv element (`.bak-50k` only shares prefix).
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

# Does port $1 (decimal) have a listener? Reads /proc/net/tcp{,6}.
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
# MEASURED (2026-11-28, phone): keeper checks supervisor liveness via PID FILE;
# if stale, keeper relaunches and multiplies the stack. Show file vs reality.
_pidfile_estado() {
  # $1 = label, $2 = PID file
  _f="$2"
  if [ ! -f "$_f" ]; then
    echo "    $1: sin fichero de PID ($_f)"
    return
  fi
  # MEASURED (2026-11-28, phone): format is "<pid> <starttime>" (`pid_escribe`);
  # reading all digits concatenated both numbers. PID is the FIRST field.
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
# MEASURED (2026-11-28, phone): the log ACCUMULATES (1,325 old entries) =>
# counting the whole file says nothing about NOW. Check only the last 200 lines.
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
# MEASURED (2026-11-28, phone): schema is applied when opening the ACP store or
# writing to the board => on a fresh install `board.sqlite` may exist EMPTY
# (no tables yet, doc §7.3). FAIL only if SOME tables exist (partial schema).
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
# MEASURED (2026-11-28, phone): full diagnostics include app logs (hundreds of
# KB) => `printf '%s' "$json"` hit E2BIG. Stream to a temp file instead.
_diag_cmd="MEGADAEMON_PREFIX='$PREFIX' MEGADAEMON_STATE_DIR='$STATE' '$PREFIX/megadaemon-core' diagnostico --json 2>/dev/null"
# Find a real writable temp dir (Termux TMPDIR may not exist for root);
# skip with SINDATOS instead of failing if none exists.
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
  # MEASURED (2026-11-30, phone): invoke DIRECTLY (no `sh -c`): child `sh -c`
  # failed on the device and gave a FALSE failure on a healthy daemon.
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
# MEASURED (2026-11-29, phone, 3rd pass): load1=23.38 was caused by Samsung
# `com.sec.android.app.myfiles` (133%), while our daemon's real utime+stime
# average was ~13%. Attribute load: if OUR stack is light, do not fail.
_load=$(cut -d' ' -f1 "$PROC/loadavg" 2>/dev/null)
[ -n "$_load" ] || _load=$(cut -d' ' -f1 /proc/loadavg 2>/dev/null)
# Real CPU% of our stack: sum of per-process averages (`media=NN%` in DETALLE).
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
# MEASURED (2026-11-28, phone): at 0 MB free, bundle `tar` extracted nothing.
# MEASURED (2026-11-29, phone): parse FIRST valid `df` data row (never tail -1,
# which got polluted by mksh "fc: history functions not available").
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
# Largest entries WITHIN state (MEASURED 2026-11-28: state_dir reached 434 MB).
if [ -d "$STATE" ]; then
  echo "  lo que ocupa el estado (los 8 mayores):"
  du -sk "$STATE"/* 2>/dev/null | sort -rn | head -8 | sed 's/^/    /'
fi

# --- 20) TOP OF CPU (to understand the load) -------------------------------
# MEASURED (2026-11-28, phone): load1=32 with 5789 threads => show WHO drives
# the load. `top -b -n 1 -m 8` works in both toybox and procps.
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
