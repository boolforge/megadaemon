#!/system/bin/sh
# ===========================================================================
# verify-movil-dentro.sh — ONE pass of checks INSIDE the mobile
# ===========================================================================
# QUÉ HACE
# --------
# Check, in one sitting, what the boss has to look at next
# to install: that there are no duplicates, that the ports are the ones they should,
# that the tunnel URL is the good one, that the base has the measured scheme and
# that the daemon that runs is the new one.
#
# DOES NOT kill anything, DOES NOT restart anything, DOES NOT download anything, DOES NOT write anything: it is
# read only.  To START/COMPARE what is needed is the restorer
# (`tools/restaurar-movil.sh`).
#
# LAS DOS VERIFICACIONES (no se confunden)
# ----------------------------------------
#   * `tools/verificar-movil.sh`       -> se ejecuta DESDE EL PC, contra la
#                                         URL del túnel (curl + python3).
#   * `tools/verificar-movil-dentro.sh`-> se ejecuta DENTRO del móvil, como
# root (this file).
#
# POR QUÉ EXISTE
# --------------
# The checklist was spread across 4 places in the document.
# verification (the 7 of the installer, the 5 of §3.5, the 5 of Antigravity and
# the 3 from §7) and the boss had to execute them one by one in the shell
# Android, donde no hay `curl`, ni `wget`, ni `pgrep`, ni `sqlite3`.
# Here it is all in one command and a verdict comes out with counters.
#
# Uso (desde Termux):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/verificar-movil-dentro.sh -o $HOME/verificar.sh
#   su -mm -c "sh $HOME/verificar.sh"
#
# MEASURED (2026-11-28, mobile): Android shell does NOT bring `curl`/`wget`/
# `pgrep`/`sha256sum`; this script uses none of the four.  The ports
# se leen de `/proc/net/tcp` con `awk` y los procesos de `/proc/<pid>/cmdline`
# element by element (the canonical path as PREFIX is not enough: the copy
# `.bak-50k` la tiene y por eso se compara el elemento ENTERO).
#
# MEASURED (2026-11-28, mobile, 2nd round): WRAPPERS (`setsid nohup sh …`,
# `sh -c …`) are NOT the role: they are the launcher.  Count them as the role gave
# Phantom "3 supervisors" (real supervisor was 1).  Now they are excluded.
#
# MEASURED (2026-11-28, mobile, 2nd round): `printf '%s' "$json"` with the
# ENTIRE diagnosis was bursting with "Argument list too long" (the JSON carries the
# app logs: hundreds of KB).  Now the diagnosis circulates through the pipeline and
# Integer is never saved in a variable.
# ===========================================================================
set -u

PREFIX="${MD_PREFIX:-/data/adb/megadaemon}"
SVC="${MD_SVC:-/data/adb/service.d}"
STATE="${MD_STATE:-$PREFIX/state}"
LOG="${MD_LOG:-/sdcard/megadaemon.log}"
PROC="${MD_PROC:-/proc}"
CANON="$SVC/99-megadaemon.sh"

OK=0
FALLO=0
SINDATOS=0
TOTAL=0
DETALLE=""

if [ "$(id -u)" != "0" ]; then
  echo "necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

res() {
  # $1 = PASA|FALLA|SINDATOS ; $2 = texto
  TOTAL=$((TOTAL + 1))
  case "$1" in
    PASA)    OK=$((OK + 1));       printf '  [PASA]      %s\n' "$2" ;;
    FALLA)   FALLO=$((FALLO + 1));  printf '  [FALLA]     %s\n' "$2" ;;
    *)  SINDATOS=$((SINDATOS + 1)); printf '  [SIN DATOS] %s\n' "$2" ;;
  esac
}

# --- a single pass through /proc ----------------------------------------------
# MEASURED (2026-11-28): the first version had one role per pass and with
# `cat|tr|grep` per process => 3 forks x N processes x 5 roles.  on mobile
# (hundreds of processes) that's thousands of forks: slow.  Now it becomes ONE
# passed and the comparisons are from the shell (without fork).
C_SUP=0; C_KEE=0; C_WAT=0; C_CFL=0; C_DAE=0
P_SUP=""; SUP_CANONICO=0

# MEASURED (2026-11-30, movil): el `2>/dev/null` va ANTES de la redireccion de
# input: if the file cannot be opened, the SHELL error is output
# stderr already redirected (with the opposite order seen on the screen).
argv_de() { tr '\000' '\n' 2>/dev/null < "$PROC/$1/cmdline"; }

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

# --- veredicto --------------------------------------------------------------
echo ""
echo "=== VEREDICTO: $OK PASA / $FALLO FALLA / $SINDATOS SIN DATOS (de $TOTAL) ==="
if [ "$FALLO" = "0" ]; then
  echo "el móvil está BIEN"
else
  echo "el móvil NO está bien: mira los [FALLA] de arriba"
  echo "(para arreglarlo SIN reiniciar: tools/restaurar-movil.sh)"
fi
exit 0
