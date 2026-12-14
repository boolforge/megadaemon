#!/bin/sh
# ===========================================================================
# restaurar-movil.sh — leaves the phone FUNCTIONAL and UPDATED, WITHOUT REBOOTING
# ===========================================================================
# MEASURED (2026-11-28, Samsung + Magisk): the process pileup (4 supervisors,
# 4 watchdogs, 5 cloudflared, 6 daemons, load1=58) was NOT stale leftovers:
# it kept RESPAWNING. Cause in `97-megadaemon-keeper.sh`:
# `[ -r "$_pp/cmdline" ] || continue` => unreadable cmdline counted as DEAD
# => keeper relaunched supervisor behind live one => N supervisors => load 58.
#
# Does NOT reboot the phone. Runs in order:
#   1. INSTALL/UPDATE (one-liner: release, sha256, binary, stack, forensic core).
#   2. STOP entire stack (keepers first, since they respawn others).
#   3. CLEAN (`.bak*` copies in service.d, stale tunnel URLs).
#   4. START one of each: canonical supervisor + 98-cloudflared (cloudflared +
#      watchdog) + one keeper.
#   5. VERIFY (counts by role, tunnel URL, build, /health).
#
# Usage (from Termux):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/restaurar-movil.sh -o $HOME/restaurar.sh
#   su -mm -c "sh $HOME/restaurar.sh"
#
# Options:
#   --token=XXX      pass GitHub token to the one-liner (repo channel).
#   --sin-guardian   do not start keeper (if you do not want supervisor restarts).
#   --timeout=N      seconds one-liner waits for tunnel (default 45).
# ===========================================================================
set -u

PREFIX=/data/adb/megadaemon
SVC=/data/adb/service.d
STATE="$PREFIX/state"
# MEASURED (2026-11-28, bench): `/proc` is parameterizable for fake-lab role
# tests (MD_PROC). On the phone it uses real `/proc`.
PROC="${MD_PROC:-/proc}"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main
CANON="$SVC/99-megadaemon.sh"
TOKEN=""
TIMEOUT=45
GUARDIAN=1
# If phase 1 cannot install (no downloader or failed download), continue
# remaining phases (stop, clean, start, verify) and report it in the summary.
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
# MEASURED (2026-11-28): with MD_LIB_ONLY=1, only DEFINE functions (for fake
# `/proc` bench tests) without running phases or requiring root. Guard sits
# AT THE END right before phase calls.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"

if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

# MEASURED (2026-11-28, phone): one-liner logs UTC (`date -u`); restorer
# logged local time, looking like a 1h hang. Both now use UTC.
say() { echo "[$(date -u '+%H:%M:%S')] $*"; }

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
