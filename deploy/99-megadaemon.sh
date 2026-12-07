#!/system/bin/sh
# =====================================================================
# 99-megadaemon.sh — MegaDaemon boot monitor (Magisk)
#
# It is installed in: /data/adb/service.d/99-megadaemon.sh (chmod 755)
# Magisk executes everything in service.d when the mobile starts.
#
# Garantías:
# * megadaemon boots as a DECOUPLED daemon (setsid + nohup): does not die
# when closing Termux nor the shell session that launched it;
# * if the process crashes, it is relaunched (supervisor with backoff);
#   * log rotativo: 10 MB por fichero, 5 ficheros (=> 50 MB máx.);
# * the API key and the rest of the secrets are read from a file 600, NEVER
# from the command line (it would be in /proc/*/cmdline).
#
# v13.2.5 — https://github.com/boolforge/megadaemon
# =====================================================================

# MEASURED (2026-11-23, movil): `/data/local/tmp` es VOLATIL: al reiniciar el
# movil desaparece el binario => el supervisor se quedaba relanzando y
# failing with "megadaemon-core does not exist" (no daemon, no tunnel, no
# nada).  Ahora todo vive en `/data/adb/megadaemon` (persistente, root).
# MEASURED (2026-11-28): prefix can be changed by environment (the others
# stack scripts already do it: 98-cloudflared.sh, tunnel-watchdog.sh and the
# guardian read MEGADAEMON_PREFIX).  The default value does not change.
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
# If the mobile has the binary in the old path (installed by hand), it will
# migrates on first boot.
LEGACY_PREFIX=/data/local/tmp/megadaemon
BIN="$PREFIX/megadaemon-core"
# v15: old known-good binary (for auto-rollback if the new one doesn't boot).
PREV_BIN="$PREFIX/megadaemon-core.prev"
ENV_FILE="$PREFIX/megadaemon.env"
# ⚠️ The environment is read HERE, in the header, and not just before starting the
# daemon: Sibling scripts that are launched separately (Magisk service.d:
# 98-cloudflared.sh y su watchdog) son hermanos del supervisor, NO hijos =>
# no heredan su entorno => leen el env por su cuenta. Y todo hijo del
# supervisor necesita `MEGADAEMON_STATE_DIR` (tunnel.url, channel.json,
# peers.json, audit.ndjson, board.sqlite and the key: ALL in the same place).
if [ -f "$ENV_FILE" ]; then
    . "$ENV_FILE" 2>/dev/null
fi
# The defaults are ALWAYS exported, not only when the env file exists.
# BUG MEASURED (2026-11-21): con el export dentro del `if`, si el móvil no
# tiene $ENV_FILE el daemon caía al default DEL CRATE RUST
# (/data/user/0/com.agy/files/megadaemon/state), which does NOT exist on the mobile
# => la key, tunnel.url, channel.json, peers.json, audit.ndjson y
# board.sqlite se dispersaban => 403 global y /channel.json sin 'quick'.
# Only NON-secret variables are exported to children: the API key is
# exports below, only to the daemon (same as before).
export MEGADAEMON_STATE_DIR="${MEGADAEMON_STATE_DIR:-$PREFIX/state}"
# MEASURED (2026-11-23): the daemon took the binary path of a
# constante hardcodeada que apuntaba a la ruta VOLATIL /data/local/tmp =>
# the auto-updater did not find the binary ("could not calculate the
# sha256") and the phone was NEVER updated. Here the prefix and
# the true path: a single source of truth for the supervisor, the daemon,
# the self-updater and the environment repairer.
export MEGADAEMON_PREFIX="$PREFIX"
export MEGADAEMON_BIN="$PREFIX/megadaemon-core"
export MEGADAEMON_LISTEN="${MEGADAEMON_LISTEN:-127.0.0.1:9090}"
# MEASURED (2026-11-27, mobile capture): the local LLM (llama-server) lived
# on port 8080, which is the SAME port the daemon uses as the cockpit ALIAS
# (the new binary serves 3000/3030/8090/8080 and the web bridge takes 80/8080).
# Dos procesos peleando por el mismo puerto => EADDRINUSE => el daemon se
# fell when starting; and if the llama-server won, the cockpit disappeared from the
# 8080 (the UI gave ERR_CONNECTION_REFUSED).
# The local LLM now has ITS OWN port (8081) and this export says which
# is.  Without it, the daemon uses its default, which is 8081 itself.
export SEERE_LLM="${SEERE_LLM:-http://127.0.0.1:8081}"
# The log is configurable (to be able to TEST the supervisor without /sdcard).
LOG="${MEGADAEMON_LOG:-/sdcard/megadaemon.log}"
LOG_DIR=/sdcard/megadaemon-logs
MAX_BYTES=$((10 * 1024 * 1024))
KEEP=5
# Cockpit port.  Configurable by MEGADAEMON_COCKPIT_PORT (read from
# environment file); the default value is the one used by the current deployment.
PORT=9090
URL_FILE="${MEGADAEMON_URL_FILE:-/sdcard/megadaemon.url}"
STATE_FILE="${MEGADAEMON_STATE_FILE:-/sdcard/megadaemon.state}"
# Fallos de arranque seguidos => se considera fallo de código y el supervisor
# stops (before it retried in infinite loop and ate the battery).
MAX_FAST_FAILS=3
fast_fails=0

# Daemon state for the user: a file with the last known line.
write_state() {
    printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" > "$STATE_FILE" 2>/dev/null
}

# Real cockpit URL: the user does not have to guess the port.
write_url() {
    {
        echo "# MegaDaemon - cockpit (generado por 99-megadaemon.sh)"
        echo "URL=http://localhost:$PORT/"
        echo "HEALTH=http://localhost:$PORT/health"
    } > "$URL_FILE" 2>/dev/null
}

# System python3 interpreter (Termux or the Antigravity sandbox):
# they use Antigravity's web bridge and MCP bridge synchronization.
# It is solved ONE time: the phone runs out of RAM.
PY_BIN=""
for cand in /data/data/com.termux/files/usr/bin/python3 \
            /data/data/com.agy/files/usr/bin/python3 \
            /system/bin/python3; do
    [ -x "$cand" ] && { PY_BIN="$cand"; break; }
done
URL_FILE="${MEGADAEMON_URL_FILE:-/sdcard/megadaemon.url}"
STATE_FILE="${MEGADAEMON_STATE_FILE:-/sdcard/megadaemon.state}"
# Fallos de arranque seguidos => se considera fallo de código y el supervisor
# stops (before it retried in infinite loop and ate the battery).
MAX_FAST_FAILS=3
fast_fails=0

# Daemon state for the user: a file with the last known line.
write_state() {
    printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" > "$STATE_FILE" 2>/dev/null
}

# Real cockpit URL: the user does not have to guess the port.
#
# NOTE (P0, 2026-11-19): port 9090 is protected by the API key gate
# y el NAVEGADOR NO PUEDE mandar la cabecera X-API-Key -> en Chrome / sale un
# 401 with a JSON error, not the interface.  URLs that really work
# in the browser are the aliases (80/3000/3030/8090/8080): they are served by the
# web bridge with old binaries and the daemon itself with the new binary.
write_url() {
    {
        echo "# MegaDaemon - cockpit (generado por 99-megadaemon.sh)"
        echo "# ABRE EN EL MOVIL (Chrome) - cualquiera de estos funciona:"
        for p in 80 3000 3030 8090 8080; do
            hp=$(printf '%04X' "$p")
            # Only those who are really listening (if not, the browser
            # da ERR_CONNECTION_REFUSED).
            if grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
                echo "UI=http://localhost:$p/"
            fi
        done
        echo "HEALTH=http://localhost:$PORT/health"
        echo "# Cockpit puro (solo loopback, EXIGE cabecera X-API-Key):"
        echo "RAW=http://127.0.0.1:$PORT/"
        tun=$(cat "$WEB_TUNNEL_URL_FILE" 2>/dev/null)
        if [ -n "$tun" ]; then
            echo "# Tunel publico (URL EFIMERA: se regenera al reiniciar el tunel):"
            echo "PUBLIC=$tun/"
            echo "PUBLIC_HEALTH=$tun/health"
        fi
    } > "$URL_FILE" 2>/dev/null
}

log() {
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] $*" >> "$LOG"
}

# --- log rotation -----------------------------------------------------
rotate() {
    [ -f "$LOG" ] || return 0
    sz=$(stat -c %s "$LOG" 2>/dev/null || echo 0)
    [ "$sz" -gt "$MAX_BYTES" ] || return 0
    mkdir -p "$LOG_DIR" 2>/dev/null
    # renombra .4 -> .5, .3 -> .4 ... .1 -> .2 y el actual a .1
    i=$((KEEP - 1))
    while [ "$i" -ge 1 ]; do
        [ -f "$LOG_DIR/megadaemon.log.$i" ] && mv -f "$LOG_DIR/megadaemon.log.$i" "$LOG_DIR/megadaemon.log.$((i + 1))"
        i=$((i - 1))
    done
    mv -f "$LOG" "$LOG_DIR/megadaemon.log.1"
    log "log rotado (tamaño máximo $MAX_BYTES bytes)"
}

# --- PODA DE CACHES (v17) --------------------------------------------------
# MEASURED on 2026-11-21 on mobile: /data/local/tmp/megadaemon occupied 257 MB,
# of which 90 MB were REGENERABLE caches:
#   * dex/       (29 MB) -> DEX decompilados: se regeneran al vuelo;
#   * sync_snap/ (60 MB) -> snapshots de conversaciones sincronizadas: se
# They regenerate, and the old ones do not contribute anything.
#
# They are pruned by AGE (the recent is not touched) and only once a day:
# At rest it costs NOTHING.
PRUNE_DIAS_DEX=${MEGADAEMON_PRUNE_DIAS_DEX:-7}
PRUNE_DIAS_SNAP=${MEGADAEMON_PRUNE_DIAS_SNAP:-14}
last_prune=0
prune_caches() {
    now=$(date +%s)
    [ $((now - last_prune)) -lt 86400 ] && return 0
    last_prune=$now
    _liberado=0
    for d in "$PREFIX/dex" "$PREFIX/sync_snap"; do
        [ -d "$d" ] || continue
        case "$d" in
            *dex) dias=$PRUNE_DIAS_DEX ;;
            *)     dias=$PRUNE_DIAS_SNAP ;;
        esac
        _antes=$(du -sk "$d" 2>/dev/null | cut -f1)
        # ficheros con mas de $dias de antiguedad
        find "$d" -type f -mtime "+$dias" -delete 2>/dev/null
        _despues=$(du -sk "$d" 2>/dev/null | cut -f1)
        if [ -n "$_antes" ] && [ -n "$_despues" ] && [ "$_antes" -gt "$_despues" ]; then
            log "poda: $d ${_antes}KB -> ${_despues}KB (ficheros de mas de ${dias} dias)"
        fi
    done
    # Empty directories left after pruning
    find "$PREFIX/dex" "$PREFIX/sync_snap" -type d -empty -delete 2>/dev/null
    return 0
}

# --- web interface: template has to exist BEFORE starting -------
# El cockpit busca la plantilla en $MEGADAEMON_WEB_TEMPLATE, <bin>/web/,
# ./web/ and in the private path of the app.  On mobile the binary lives in
# /data/local/tmp/megadaemon and the deployment did NOT leave the template there:
# el cockpit servía un <h1> de 45 bytes y la UI "no funcionaba" sin que
# no error came out.  Here it is copied to the first place where it appears.
ensure_web_template() {
    # MEASURED (2026-11-23): cockpit_template.html was served (V1: 7 views,
    # SIN nodos, SIN logs, SIN configuracion) => "la web UI es lo peor del
    # project". Now the **V2** materializes (cockpit_v2.html: 12
    # vistas) y la V1 se queda disponible en `/legacy`.
    #
    # V2 is embedded in the binary, so if there is none on disk it will be
    # Embedding serves: the UI never falls into the placeholder.
    if [ -f "$PREFIX/web/cockpit_v2.html" ]; then
        export MEGADAEMON_WEB_TEMPLATE_V2="$PREFIX/web/cockpit_v2.html"
    else
        mkdir -p "$PREFIX/web" 2>/dev/null
        for src in \
            /data/user/0/com.agy/files/megadaemon/web/cockpit_v2.html \
            /sdcard/megadaemon/web/cockpit_v2.html \
            /sdcard/Download/megadaemon/web/cockpit_v2.html
        do
            if [ -f "$src" ]; then
                cp -f "$src" "$PREFIX/web/cockpit_v2.html" 2>/dev/null && {
                    export MEGADAEMON_WEB_TEMPLATE_V2="$PREFIX/web/cockpit_v2.html"
                    log "plantilla web V2 copiada desde $src"
                    break
                }
            fi
        done
    fi
    # V1 (legacy) is left where it was: the daemon serves it in /legacy.
    if [ -f "$PREFIX/web/cockpit_template.html" ]; then
        export MEGADAEMON_WEB_TEMPLATE="$PREFIX/web/cockpit_template.html"
    fi
    [ -n "${MEGADAEMON_WEB_TEMPLATE_V2:-}" ] && return 0
    log "AVISO: no hay cockpit_v2.html en disco; se servira la V2 embebida"
    return 0
}

# --- detection of alias ports already served ------------------------------
# The new binary (v13.4+) listens to the cockpit at 0.0.0.0 and also at
# alias ports 3000/3030/8090/8080.  If the daemon already serves them, the bridge
# excess web and starting it would be fighting for the bind (EADDRINUSE), which can
# tumbar al daemon nuevo al arrancar.  Se lee /proc/net/tcp{,6}: sin forks y
# without extra processes (the phone uses only RAM).
#   80=0050  3000=0BB8  3030=0BC6  8080=1F90  8090=1F9A   (hex)
alias_ports_listening() {
    for hp in 0050 0BB8 0BC6 1F90 1F9A; do
        # <local>:<puerto> <remoto> 0A   (0A = estado LISTEN)
        if grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
            return 0
        fi
    done
    return 1
}

# --- web bridge (old binaries without alias ports) ---------------------
# Until a binary is deployed that listens on 3000/3030/8090 (alias),
# the real cockpit only listens on 9090 and the navigator receives 401 (the gate of
# API key needs headers which Chrome doesn't send).  This local bridge
# reenvía 3000/3030/8090/8080 -> 9090 e inyecta la X-API-Key del propio
# device, so that the UI loads the same on mobile.
BRIDGE="$PREFIX/web_bridge.py"

# Alias ​​ports that the bridge can pick up.  The new daemon serves 3000/3030/
# 8090 (and 9090); the bridge should only stay with those that the daemon DOES NOT
# serves (80 and 8080).  Less ports = less threads = less RAM on the phone.
BRIDGE_CANDIDATES="80 3000 3030 8090 8080"

# Alias ​​ports that NO ONE is serving yet: these are the ones that the bridge should
# take.  If the daemon already serves them, it gives them to you (if not, EADDRINUSE and the
# new daemon crashes on startup).
alias_ports_free() {
    out=""
    for p in $BRIDGE_CANDIDATES; do
        hp=$(printf '%04X' "$p")
        if ! grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
            if [ -z "$out" ]; then out="$p"; else out="$out,$p"; fi
        fi
    done
    echo "$out"
}

# --- PID FILES AND STACK LOCKS ----------------------------------
# MEASURED (2026-11-28, movil Samsung+Magisk): el stack se MULTIPLICABA (4
# supervisors, 5 cloudflared, 4 watchdogs, 6 daemons, load1=58) because the
# "¿esta vivo?" se contestaba LEYENDO /proc/<pid>/cmdline: con SELinux ese
# cmdline no se puede leer => el proceso se descartaba => el guardian
# He believed that the supervisor was dead and relaunched him BEHIND the live one.
# Ahora: ficheros de PID (pid + starttime) + cerrojos atomicos + `kill -0`
# (which DO NOT read the cmdline).  See the PID-FILES BLOCK below.
PID_SUPERVISOR="$PREFIX/supervisor.pid"
PID_DAEMON="$PREFIX/daemon.pid"
PID_CLOUDFLARED="$PREFIX/cloudflared.pid"
PID_CLOUDFLARED_LEGACY="$PREFIX/cloudflared-legacy.pid"
LOCK_SUPERVISOR="$PREFIX/.lock-supervisor"
LOCK_CLOUDFLARED="$PREFIX/.lock-cloudflared"

# >>> BLOQUE PID-FILES (copia idéntica en los 4 scripts del stack) >>>
# --- PID: process identity (WITHOUT cmdline) -----------------------------
# Imprime "<starttime> <estado>" de /proc/<pid>/stat.  rc=1 si no se puede
# read (then the identity of the process CANNOT be confirmed).
pid_proc_info() {
    _pi_s=$(cat "/proc/$1/stat" 2>/dev/null) || return 1
    [ -n "$_pi_s" ] || return 1
    # "pid (comm) ..." => se quita hasta el ÚLTIMO ") " (el comm puede llevar
    # parentheses inside).  What remains begins with the state.
    _pi_s=${_pi_s##*) }
    set -- $_pi_s
    [ $# -ge 20 ] || return 1
    printf '%s %s\n' "${20}" "${1}"
}

# --- FICHEROS DE PID ------------------------------------------------------
# "<pid> <starttime>", escritos de forma ATÓMICA (a .tmp y mv) para que
# no one reads a PID halfway.
pid_escribe() {
    _pe_f=$1
    _pe_p=$2
    case "$_pe_p" in ''|*[!0-9]*) return 1 ;; esac
    _pe_i=$(pid_proc_info "$_pe_p") || _pe_i="0 ?"
    _pe_s=${_pe_i%% *}
    [ -n "$_pe_s" ] || _pe_s=0
    printf '%s %s\n' "$_pe_p" "$_pe_s" > "$_pe_f.tmp" 2>/dev/null || return 1
    mv -f "$_pe_f.tmp" "$_pe_f" 2>/dev/null || {
        rm -f "$_pe_f.tmp" 2>/dev/null
        return 1
    }
    return 0
}

# --- Actor status with PID file ----------------------------------
# 0 = LIVE (proven: the PID exists and is ours)
# 1 = DEAD (demonstrated: PID no longer exists)
# 2 = INCONCLUSIVE (the file exists but cannot be interpreted)
# 3 = NO REGISTRATION (no file)
pid_estado() {
    _pe_f=$1
    if [ ! -e "$_pe_f" ]; then return 3; fi
    if [ ! -r "$_pe_f" ]; then return 2; fi
    _pe_l=$(cat "$_pe_f" 2>/dev/null) || return 2
    _pe_p=${_pe_l%% *}
    case "$_pe_p" in ''|*[!0-9]*) return 2 ;; esac
    case "$_pe_l" in
        *" "*) _pe_s=${_pe_l#* } ;;
        *) _pe_s=0 ;;
    esac
    if ! kill -0 "$_pe_p" 2>/dev/null; then
        # Si /proc/<pid> sigue ahí, el proceso existe pero no se puede
        # point(permissions): CANNOT be claimed to be dead.
        [ -d "/proc/$_pe_p" ] && return 2
        return 1
    fi
    _pe_i=$(pid_proc_info "$_pe_p") || return 2
    _pe_now=${_pe_i%% *}
    _pe_st=${_pe_i#* }
    case "$_pe_st" in Z|z) return 1 ;; esac    # zombie: ya no hace nada
    [ "$_pe_s" = "0" ] && return 2             # sin starttime: no se confirma
    [ "$_pe_now" = "$_pe_s" ] && return 0      # es NUESTRO proceso
    return 1                                    # el PID se ha reciclado
}

# --- LOCKS (ATOMIC creation with noclobber) ----------------------------
# Un cerrojo es un fichero con "<pid> <starttime>" de quien lo tiene.
# 0 = a LIVE process has it
# 1 = free (or the owner is dead)
# 2 = INCONCLUSIVE (cannot be known)
lock_estado() {
    _le_f=$1
    if [ ! -e "$_le_f" ]; then return 1; fi
    if [ ! -r "$_le_f" ]; then return 2; fi
    _le_l=$(cat "$_le_f" 2>/dev/null) || return 2
    _le_p=${_le_l%% *}
    case "$_le_p" in ''|*[!0-9]*) return 2 ;; esac
    case "$_le_l" in
        *" "*) _le_s=${_le_l#* } ;;
        *) _le_s=0 ;;
    esac
    if ! kill -0 "$_le_p" 2>/dev/null; then
        [ -d "/proc/$_le_p" ] && return 2
        return 1
    fi
    [ "$_le_s" = "0" ] && return 2
    _le_i=$(pid_proc_info "$_le_p") || return 2
    _le_now=${_le_i%% *}
    if [ "$_le_now" = "$_le_s" ]; then return 0; fi
    return 1
}

# Take the lock.  rc: 0 = taken, 1 = someone else has it (alive), 2 = could not
# saber (NO se toca).  La creación es ATÓMICA: con `set -C` el `>` falla si
# el fichero ya existe => dos actores no pueden tomar el mismo puesto.
lock_toma() {
    _lt_f=$1
    lock_estado "$_lt_f"
    _lt_r=$?
    # 0 = a living person has it: it is NOT touched.
    if [ "$_lt_r" = "0" ]; then return 1; fi
    if [ "$_lt_r" = "2" ]; then
        # You can't know if anyone alive has it.  It is only stolen if the
        # file is GARBAGE (does not have a valid PID): if it has a PID but no
        # It can be checked, it is NOT touched (golden rule).
        if [ -r "$_lt_f" ]; then
            _lt_e=$(cat "$_lt_f" 2>/dev/null)
            _lt_p=${_lt_e%% *}
            case "$_lt_p" in
                ''|*[!0-9]*) : ;;
                *) return 2 ;;
            esac
        else
            return 2
        fi
    fi
    # Libre (o basura): se roba.  El fichero viejo se borra ANTES (el `>`
    # with noclobber you don't step) and the new creation is ATOMIC: if someone else does it
    # toma entre medias, el `>` falla y su estado decide.
    [ -e "$_lt_f" ] && rm -rf "$_lt_f" 2>/dev/null
    _lt_s=$(pid_proc_info "$$") || _lt_s="0 ?"
    _lt_st=${_lt_s%% *}
    [ -n "$_lt_st" ] || _lt_st=0
    if ( set -C; printf '%s %s\n' "$$" "$_lt_st" > "$_lt_f" ) 2>/dev/null; then
        return 0
    fi
    lock_estado "$_lt_f"
    _lt_r=$?
    [ "$_lt_r" = "0" ] && return 1
    return 2
}

# Release the bolt (only if we have it).
lock_suelta() {
    _ls_f=$1
    _ls_l=$(cat "$_ls_f" 2>/dev/null)
    _ls_p=${_ls_l%% *}
    [ "$_ls_p" = "$$" ] && rm -f "$_ls_f" 2>/dev/null
    return 0
}

# --- SWEEP /proc (TRIVIAL) -------------------------------------------
# Fill in _PIDS (PIDs separated by spaces) and _READ:
# ok = ALL cmdlines could be read (CONCLUSIVE sweep)
# partial = some cmdline could NOT be read (INCONCLUSIVE sweep)
# PROC_DIR can be changed to be able to TEST the function without actual /proc.
PROC_DIR="${PROC_DIR:-/proc}"
_PIDS=""
_LECTURA=ok
proc_pids_scan() {
    _pat=$1; shift
    _PIDS=""
    _LECTURA=ok
    # MEASURED (2026-11-30, mobile): this read the cmdline of THE 849 processes
    # con un `tr` POR CADA UNO => ~850 forks en CADA barrido.  Con los 4
    # stack scripts sweeping every 60 s, the phone was drowning: the queue
    # `tr` se acumulaba (MEASURED: 2 procesos `tr` con 3 h de CPU cada uno), el
    # load1 reached 26 and the daemon did NOT start (the mobile phone was left with
    # "supervisor: 2 processes" and no daemon).
    # NOW: (1) a pass of ONLY tests (without forks) to see if it can be done
    # leer TODO; (2) UN `grep` da los CANDIDATOS y solo se lee el cmdline de
    # esos (unos pocos).  La lectura va ACOTADA (`head -c`): si la fuente no
    # terminara, el `tr` se quedaria al 100% de CPU para siempre.
    for _pp in "$PROC_DIR"/[0-9]*; do
        [ -d "$_pp" ] || continue
        if [ ! -f "$_pp/cmdline" ] || [ ! -r "$_pp/cmdline" ]; then
            # The cmdline cannot be read (SELinux) or is not a normal file:
            # the sweep is PARTIAL: it cannot be concluded that this process is not
            # existe (y antes se descartaba en silencio => el guardian
            # the supervisor relaunched BEHIND the live).
            [ -d "$_pp" ] || continue
            _LECTURA=parcial
        fi
    done
    # The first token of the pattern is enough for the grep: the ENTIRE pattern is
    # then check the converted string ("cloudflared tunnel"
    # occupies TWO elements of the argv, separated by NUL).
    _pat1=${_pat%% *}
    for _f in $(grep -lsaF "$_pat1" "$PROC_DIR"/[0-9]*/cmdline 2>/dev/null); do
        _pp=${_f%/cmdline}
        [ -d "$_pp" ] || continue
        if [ ! -f "$_pp/cmdline" ] || [ ! -r "$_pp/cmdline" ]; then
            [ -d "$_pp" ] || continue
            _LECTURA=parcial
            continue
        fi
        _pc=$(head -c 4096 "$_pp/cmdline" 2>/dev/null | tr '\0' ' ')
        if [ -z "$_pc" ]; then
            # The process is gone between the glob and now: it's not a problem.
            [ -d "$_pp" ] || continue
            _LECTURA=parcial
            continue
        fi
        case "$_pc" in
            "sh -c "*|*/sh\ -c\ *) continue ;;
        esac
        _ok=1
        case "$_pc" in *"$_pat"*) ;; *) _ok=0 ;; esac
        for _x in "$@"; do
            case "$_pc" in *"$_x"*) ;; *) _ok=0 ;; esac
        done
        [ "$_ok" = "1" ] && _PIDS="$_PIDS ${_pp##*/}"
    done
    return 0
}

# The version that prints (the usual one).
proc_pids() {
    proc_pids_scan "$@"
    for _p in $_PIDS; do printf '%s\n' "$_p"; done
}

# --- kill ONLY what is OURS ------------------------------------------
# By PID file: the registered starttime has to match that of
# /proc/<pid>/stat (si el PID se ha reciclado, NO se mata).
matar_pid_fichero() {
    _mf_f=$1
    _mf_l=$(cat "$_mf_f" 2>/dev/null) || return 1
    _mf_p=${_mf_l%% *}
    case "$_mf_p" in ''|*[!0-9]*) return 1 ;; esac
    case "$_mf_l" in
        *" "*) _mf_s=${_mf_l#* } ;;
        *) _mf_s=0 ;;
    esac
    [ "$_mf_s" = "0" ] && return 1
    _mf_i=$(pid_proc_info "$_mf_p") || return 1
    _mf_now=${_mf_i%% *}
    [ "$_mf_now" = "$_mf_s" ] || return 1
    kill -9 "$_mf_p" 2>/dev/null
}

# By sweep: the cmdline is reread JUST before the kill; if it is no longer possible
# read, it is NOT killed (it could be another process with the recycled PID).
matar_pid_barrido() {
    _mb_p=$1
    _mb_pat=$2
    _mb_c=$(tr '\0' ' ' 2>/dev/null < "$PROC_DIR/$_mb_p/cmdline") || return 1
    case "$_mb_c" in *"$_mb_pat"*) ;; *) return 1 ;; esac
    kill -9 "$_mb_p" 2>/dev/null
}
# <<< BLOQUE PID-FILES (fin de la copia) <<<


proc_vivo() { [ -n "$(proc_pids "$@")" ]; }

# --- is there ANOTHER supervisor alive (other than me)? ---------------------------
# Used when the lock cannot be read: if the sweep finds another
# supervisor, this does NOT start (nothing is restarted blindly).
otro_supervisor_vivo() {
    proc_pids_scan "service.d/99-megadaemon.sh"
    for _os_p in $_PIDS; do
        [ "$_os_p" = "$$" ] && continue
        return 0
    done
    return 1
}

# --- is the daemon alive? (THREE states) ----------------------------------
# 0 = ALIVE 1 = DEAD 2 = INCONCLUSIVE
daemon_estado() {
    pid_estado "$PID_DAEMON"; _de_p=$?
    # Our daemon is still alive (PID + starttime): no doubt.
    [ "$_de_p" = "0" ] && return 0
    if [ "$_de_p" = "1" ]; then
        # OUR daemon no longer exists (try WITHOUT cmdline).  but can
        # there is another one (the one that started the installer): it is searched for and adopted.
        proc_pids_scan "megadaemon-core" "cockpit"
        if [ -n "$_PIDS" ]; then
            set -- $_PIDS
            pid_escribe "$PID_DAEMON" "$1" 2>/dev/null
            return 0
        fi
        return 1
    fi
    # No record (3) or unreadable file (2): decides the sweep, and ONLY if
    # is CONCLUSIVE ("could not be read" is NOT "does not exist").
    proc_pids_scan "megadaemon-core" "cockpit"
    if [ -n "$_PIDS" ]; then
        set -- $_PIDS
        pid_escribe "$PID_DAEMON" "$1" 2>/dev/null
        return 0
    fi
    [ "$_LECTURA" = "ok" ] && return 1
    return 2
}

# Registra el PID del cloudflared recien arrancado.  `setsid` puede hacer
# fork (entonces $! no es el cloudflared): se comprueba /proc/<pid> y, si no
# exists, the cloudflared of that port is searched and adopted.
registrar_cloudflared() {
    _rc_f=$1; _rc_p=$2; _rc_pat=$3
    if [ -d "/proc/$_rc_p" ]; then
        pid_escribe "$_rc_f" "$_rc_p" 2>/dev/null && return 0
    fi
    proc_pids_scan "cloudflared tunnel" "$_rc_pat"
    set -- $_PIDS
    [ $# -gt 0 ] || return 1
    pid_escribe "$_rc_f" "$1" 2>/dev/null
}

ensure_web_bridge() {
    [ -f "$BRIDGE" ] || return 0
    if proc_vivo "web_bridge.py"; then
        return 0
    fi
    # If the daemon is ALREADY listening on the alias ports (v13.4+ binary: 3000/3030/
    # 8090), the bridge is over and also collides with (EADDRINUSE).  It is checked
    # with ss and, if it does not exist, with a toybox connect().
    if ss -ltn 2>/dev/null | grep -q ":3000"; then
        return 0
    fi
    if printf '' | timeout 1 toybox nc -w 1 127.0.0.1 3000 > /dev/null 2>&1; then
        return 0
    fi
    # The daemon already serves the aliases (new binary): the bridge is unnecessary and only
    # would cause an EADDRINUSE that knocks down the daemon.
    if alias_ports_listening; then
        free=$(alias_ports_free)
        if [ -z "$free" ]; then
            log "el daemon sirve TODOS los puertos alias: no hace falta puente web (ahorra RAM)"
            return 0
        fi
        # The bridge list is separated by COMMAS (see read_ports()).
        export MEGADAEMON_BRIDGE_PORTS="$free"
        log "el daemon ya escucha los puertos alias: el puente solo cogera $MEGADAEMON_BRIDGE_PORTS"
    fi
    py="$PY_BIN"
    if [ -z "$py" ]; then
        for cand in /data/data/com.termux/files/usr/bin/python3 \
                    /data/data/com.agy/files/usr/bin/python3 \
                    /system/bin/python3; do
            [ -x "$cand" ] && { py="$cand"; break; }
        done
    fi
    if [ -z "$py" ]; then
        log "AVISO: sin python3 no se puede arrancar el puente web ($BRIDGE)"
        return 1
    fi
    # Keeper: If the bridge dies (killed by an agent shell, OOM, or
    # reset), gets up again in 5 s.  Before it took up to 60 s and the
    # user saw ERR_CONNECTION_REFUSED in the browser.
    setsid nohup sh -c "while true; do '$py' '$BRIDGE' >>'$PREFIX/bridge.log' 2>&1; sleep 5; done" >/dev/null 2>&1 </dev/null &
    log "puente web arrancado (con keeper): 3000/3030/8090/8080/80 -> 127.0.0.1:$PORT (python3: $py)"
    return 0
}

# --- Local LLM (llama-server) ----------------------------------------------
#
# MEASURED (2026-11-27, cell phone capture): the chat died with
#   ERR_LLM_UNREACHABLE:
# LLM_UNREACHABLE:127.0.0.1:8080:Connection refused (error 111)
# because the call-server ** WAS NOT STARTED **: no one picked it up.  He
# supervisor keeps the daemon, web bridge, and tunnels alive, but
# llama-server there was no trace (grep "llama" in this script: 0 results
# real; the 4 hits were the word "call" in comments).
#
# With the local LLM down, the waterfall is left WITHOUT CLOUD (all
# free providers on pause due to quota) and the chat goes dead.
#
# The local LLM uses port 8081 (NOT 8080: that is the cockpit alias).
ensure_llama_server() {
    LLM_PORT=8081
    # If there is already SOMETHING listening on the port, it is not touched (someone else has it).
    hp=$(printf '%04X' "$LLM_PORT")
    if grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
        return 0
    fi
    if proc_vivo "llama-server"; then
        return 0
    fi
    # El binario vive en el sandbox de Antigravity (stub -> binario real).
    LLAMA=""
    for cand in /data/data/com.agy/files/runtime/bin/llama-server \
                /data/data/com.agy/files/usr/bin/llama-server \
                "$PREFIX/runtime/bin/llama-server"; do
        [ -x "$cand" ] && { LLAMA="$cand"; break; }
    done
    if [ -z "$LLAMA" ]; then
        # There is no llama-server on this mobile: it is NOT a supervisor failure
        # (cloud waterfall is still the normal path).  ONE is notified
        # time (marker prevents 5s loop spam).
        if [ ! -f "$PREFIX/state/.llama-aviso" ]; then
            mkdir -p "$PREFIX/state" 2>/dev/null
            echo "sin llama-server" > "$PREFIX/state/.llama-aviso" 2>/dev/null
            log "AVISO: no hay llama-server (LLM local off): el chat usara solo los proveedores de nube"
        fi
        return 0
    fi
    # Local model: the winner of the 2026-12-05 measurement (Qwen3-1.7B), then
    # Qwen3-0.6B and, if it is not there, the one with 0.5B.  Without model the petaria llama-server.
    MODEL=""
    for cand in /data/data/com.agy/files/models/Qwen3-1.7B-Q4_K_M.gguf /data/data/com.agy/files/models/Qwen3-0.6B-Q4_K_M.gguf /data/data/com.agy/files/models/Qwen2.5-Coder-0.5B-Q4_K_M.gguf \
                /data/data/com.agy/files/models/*.gguf \
                "$PREFIX/models/"*.gguf; do
        [ -f "$cand" ] && { MODEL="$cand"; break; }
    done
    if [ -z "$MODEL" ]; then
        if [ ! -f "$PREFIX/state/.llama-aviso" ]; then
            mkdir -p "$PREFIX/state" 2>/dev/null
            echo "sin modelo" > "$PREFIX/state/.llama-aviso" 2>/dev/null
            log "AVISO: hay llama-server pero NO hay modelo .gguf: el LLM local no arranca"
        fi
        return 0
    fi
    rm -f "$PREFIX/state/.llama-aviso" 2>/dev/null
    # Keeper: If the llama-server dies (OOM, restart), it gets back up.
    # The phone only has RAM: 4 threads, context 4096, without GPU (ngl 0).
    setsid nohup sh -c "while true; do '$LLAMA' -m '$MODEL' --host 127.0.0.1 --port $LLM_PORT -c 4096 -t 4 -ngl 0 >>'$PREFIX/llama.log' 2>&1; sleep 5; done" >/dev/null 2>&1 </dev/null &
    log "LLM local arrancado (con keeper): 127.0.0.1:$LLM_PORT (modelo: $MODEL)"
    return 0
}

# --- túneles públicos (cloudflared) ---------------------------------------
# The URL of a trycloudflare fast tunnel is EPHEMERAL - it changes every
# boot.  If the mobile is left without a tunnel, EVERYONE who has the URL
# hardcoded they drop to 530. That's why:
# * the supervisor keeps the tunnel alive (watchdog),
#   * la URL vigente se escribe SIEMPRE en $PREFIX/tunnel.url (y en
# /sdcard/megadaemon.url), which is the source of truth,
# * the protocol is the default one (QUIC): MEASURED on this mobile, the
# legacy 8765 tunnel takes 9 hours with QUIC and 0 cuts, while with
#     --protocol http2 el de 9090 perdia la conexion con el edge cada
#     ~50 s (=> 530 para la flota).  Los fallos de QUIC que se vieron eran
# from the OOM incident (184 MB free), not from the network.
# CLOUDFLARED: FIRST the own prefix (independent of Termux).
#
# MEASURED el 2026-11-21: `cloudflared` vivia en el directorio PRIVADO de
# Termux.  Termux is an app: when the user closes it, they kill it; when
# reinstall it, it is lost.  With the tunnel inside Termux, the mobile
# It is left without a PUBLIC channel as soon as Termux is touched.
#
# Now the binary is COPIED to the prefix (root can read it) and from there
# It no longer depends on any app.  Termux remains as a last resort.
CLOUDFLARED=""
for cand in "$PREFIX/cloudflared" \
            /data/local/tmp/megadaemon/cloudflared; do
    [ -x "$cand" ] && { CLOUDFLARED="$cand"; break; }
done
# MEASURED (2026-11-25, mobile): if cloudflared was on the LEGACY route
# (/data/local/tmp/megadaemon, VOLATIL) was used from there and was NOT migrated
# => al reiniciar el movil, /data/local/tmp se limpiava y el movil se
# was WITHOUT TUNNEL (measured: the process ran from
# /data/local/tmp/megadaemon/cloudflared).  Now it is MIGRATED to the prefix
# persistent as soon as it is found.
if [ -n "$CLOUDFLARED" ] && [ "$CLOUDFLARED" != "$PREFIX/cloudflared" ]; then
    if cp -f "$CLOUDFLARED" "$PREFIX/cloudflared.new" 2>/dev/null; then
        chmod 755 "$PREFIX/cloudflared.new" 2>/dev/null
        if mv -f "$PREFIX/cloudflared.new" "$PREFIX/cloudflared" 2>/dev/null; then
            log "cloudflared MIGRADO al prefijo persistente (estaba en $CLOUDFLARED)"
            CLOUDFLARED="$PREFIX/cloudflared"
        else
            rm -f "$PREFIX/cloudflared.new" 2>/dev/null
        fi
    fi
fi
if [ -z "$CLOUDFLARED" ]; then
    for cand in /data/data/com.termux/files/usr/bin/cloudflared \
                /data/data/com.agy/files/usr/bin/cloudflared; do
        if [ -x "$cand" ]; then
            # MIGRATION: the prefix is ​​copied and the copy is used.  From
            # Here, even if Termux dies, the tunnel continues.
            if cp -f "$cand" "$PREFIX/cloudflared.new" 2>/dev/null; then
                chmod 755 "$PREFIX/cloudflared.new" 2>/dev/null
                mv -f "$PREFIX/cloudflared.new" "$PREFIX/cloudflared" 2>/dev/null \
                    && log "cloudflared MIGRADO al prefijo (ya no depende de Termux)" \
                    || rm -f "$PREFIX/cloudflared.new" 2>/dev/null
            fi
            [ -x "$PREFIX/cloudflared" ] && { CLOUDFLARED="$PREFIX/cloudflared"; break; }
            CLOUDFLARED="$cand"
            break
        fi
    done
fi
TUNNEL_CURL=""
for cand in /data/data/com.termux/files/usr/bin/curl \
            /data/data/com.agy/files/usr/bin/curl; do
    [ -x "$cand" ] && { TUNNEL_CURL="$cand"; break; }
done
WEB_TUNNEL_LOG=$PREFIX/tunnel.log
WEB_TUNNEL_URL_FILE=$PREFIX/tunnel.url
MCP_TUNNEL_LOG=$PREFIX/mcp_tunnel.log
MCP_TUNNEL_URL_FILE=$PREFIX/mcp_tunnel.url

tunnel_url_from_log() {
    # MEASURED (2026-11-23, movil): el grep cogia "https://api.trycloudflare.com"
    # (la URL de la API que el propio cloudflared escribe en su log) => el
    # fichero tunnel.url guardaba una URL que NO es el tunel => el movil se
    # there was "no public URL" and the Web UI was unreachable from the outside.
    # Now: Only FAST TUNNEL hosts are accepted and the API is excluded.
    grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' "$1" 2>/dev/null \
        | grep -v '^https://api\.' \
        | grep -v '^https://developers\.' \
        | tail -1
}

# URL of the main log and, if it does not appear, the backup log (the tunnel
# legacy lo escribe en el home de Termux, no en $PREFIX).
tunnel_url_any() {
    u=$(tunnel_url_from_log "$1")
    [ -n "$u" ] || u=$(tunnel_url_from_log "$2")
    echo "$u"
}

# The process may be alive and the tunnel is DOWN (530): the process alone does not
# Enough.  The real tunnel is checked (hairpin from the mobile itself).
# VERY important: on this mobile the network to Cloudflare is UNSTABLE
# (DNS and UDP timeouts).  That is why the tunnel is ONLY restarted when the
# response is an EXPLICIT tunnel error (530/502/503/504): a timeout or
# a failed DNS are NOT touched (otherwise each micro-network outage would change the
# URL and would leave the entire fleet with a 530).
tunnel_status() {
    url=$1
    [ -n "$url" ] || { echo "sin-url"; return; }
    [ -x "$TUNNEL_CURL" ] || { echo "sin-curl"; return; }
    code=$("$TUNNEL_CURL" -s -m 15 -o /dev/null -w '%{http_code}' "$url/health" 2>/dev/null)
    [ -n "$code" ] || code="000"
    echo "$code"
}

# A DOWN tunnel returns 530. A 502/503/504 means something else: the
# tunel esta bien pero el ORIGEN (el daemon) no responde -> no hay que
# touch the tunnel (the supervisor already relaunches the daemon).  Restart the tunnel
# That's why it changes the public URL and leaves the entire fleet with a 530.
#
# MEASURED (2026-11-25, mobile): the tunnel was DEAD and no one was relaunching it.
# The cloudflared process was still alive (pid 28610) but its host was no longer
# resolvia (NXDOMAIN) => `curl` devolvia 000 => la funcion decia "esta
# vivo" => el tunel NUNCA se reiniciaba => el movil era inalcanzable desde
# out until someone relaunched it by hand.
#
# 000 = no hay ni edge ni origen (DNS/TCP caidos) => el tunel esta MUERTO.
# The reboot still requires TWO checks in a row (tunnel_strikes),
# so a specific network failure does not change the public URL.
tunnel_is_dead() {
    case "$1" in
        000|530|521|522) return 0 ;;
        *) return 1 ;;
    esac
}

# Active connections to the edge according to cloudflared metrics.  It is the
# RELIABLE SIGNAL: the process can stay alive without any connection (that is
# exactly what happened and returned 530 to the entire fleet).  The port of
# metrics are announced by cloudflared in its own log.
tunnel_ha_connections() {
    t_mlog=$1
    t_mport=$(grep -ao "Starting metrics server on 127.0.0.1:[0-9]*" "$t_mlog" 2>/dev/null | tail -1 | cut -d: -f2)
    [ -n "$t_mport" ] || return 1
    [ -x "$TUNNEL_CURL" ] || return 1
    t_mval=$("$TUNNEL_CURL" -s -m 6 "http://127.0.0.1:$t_mport/metrics" 2>/dev/null | awk "/^cloudflared_tunnel_ha_connections /{print \$2}")
    [ -n "$t_mval" ] || return 1
    echo "$t_mval"
    return 0
}

# ensure_tunnel <puerto_origen> <log> <fichero_url> <etiqueta> <dedup>
tunnel_strikes=0

# ─────────────────────────────────────────────────────────────────────────────
# MCP LEGACY tunnel (port 8765): DISABLED by default.
#
# MEASURED (2026-11-23, S21): MCP is already served by the daemon on the SAME port
# que el cockpit ($PORT).  El puerto 8765 no tiene NADIE escuchando => ese
# tunnel can never work, and yet the supervisor restarted it
# every ~30 s: the log was filled with "the new URL is NOT responding" and the mobile
# It was in "thermal" class (53-62 C) due to the consumption of that loop.
#
# By default it is turned OFF (and any existing ones are killed), and you can turn it back on.
# turn on with MD_MCP_LEGACY_TUNNEL=1 (in case any old client is still
# pointing to 8765).
# ─────────────────────────────────────────────────────────────────────────────
mcp_legacy_enabled() {
    [ "${MD_MCP_LEGACY_TUNNEL:-0}" = "1" ] || return 1
    # MEASURED (2026-11-25, mobile): even if MD_MCP_LEGACY_TUNNEL was at 1,
    # the tunnel for the 8765 may NOT work (the daemon serves the MCP on the
    # MISMO puerto que el cockpit, $PORT) y el supervisor lo relanzaba cada
    # ~30 s: cloudflared writing logs, quic, temperature and battery.
    # El movil estaba al 30 % de bateria descargando por esto.
    #
    # Here you CHECK that 8765 is actually used by someone (it is in
    # LISTEN).  If no one is listening, the tunnel turns off by itself, even if the
    # variable say 1.
    hp=$(printf '%04X' 8765)
    if grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
        return 0
    fi
    return 1
}

mcp_legacy_stop() {
    pids=$(proc_pids "cloudflared tunnel" "127.0.0.1:8765")
    for p in $pids; do
        kill "$p" 2>/dev/null && log "tunel mcp-legacy: instance obsoleta PID $p eliminada (8765 ya no lo sirve el daemon)"
    done
    # The URL left was that of the cloudflared API
    # (https://api.trycloudflare.com): no es un túnel y confundía a la flota.
    _ml_url=$(cat "$MCP_TUNNEL_URL_FILE" 2>/dev/null)
    case "$_ml_url" in
        https://api.*|https://developers.*)
            # It is only warned if there WAS an obsolete URL: if the file is already
            # It was empty, the warning is not repeated on each lap (noise).
            : > "$MCP_TUNNEL_URL_FILE" 2>/dev/null
            log "tunel mcp-legacy: URL obsoleta limpiada de $MCP_TUNNEL_URL_FILE"
            ;;
    esac
}

ensure_mcp_legacy_tunnel() {
    if mcp_legacy_enabled; then
        ensure_tunnel 8765 "$MCP_TUNNEL_LOG" "$MCP_TUNNEL_URL_FILE" "mcp-legacy" 0 \
            /data/data/com.termux/files/home/android-mcp/cloudflared.log
    else
        mcp_legacy_stop
    fi
}

ensure_tunnel() {
    t_port=$1; t_log=$2; t_urlfile=$3; t_tag=$4; t_dedup=${5:-1}; t_fallback=${6:-}
    [ -x "$CLOUDFLARED" ] || return 0
    t_url=$(cat "$t_urlfile" 2>/dev/null)
    # The tunnel PID file for this port: the "live?" does NOT depend on
    # read the cmdline (with SELinux you cannot).
    if [ "$t_port" = "$PORT" ]; then
        t_pidfile="$PID_CLOUDFLARED"
    else
        t_pidfile="$PID_CLOUDFLARED_LEGACY"
    fi
    t_pids=$(proc_pids "cloudflared tunnel" "127.0.0.1:$t_port")
    t_n=0
    for p in $t_pids; do t_n=$((t_n + 1)); done

    if [ "$t_n" -eq 0 ]; then
        # Is there a LIVE cloudflared of this port?  (PID file, without
        # cmdline).  If there is, it is NOT relaunched: relaunching it changes the hostname
        # public and leaves the fleet blind.
        pid_estado "$t_pidfile"; t_pe=$?
        if [ "$t_pe" = "0" ]; then
            log "tunel $t_tag: el cloudflared registrado sigue vivo: no lo relanzo"
        else
            # The tunnel position is SHARED with the 98 and the watchdog: yes
            # another actor is relaunching it, nothing is done (if not, the three
            # They kill the tunnel between them and the public hostname changes).
            lock_toma "$LOCK_CLOUDFLARED"
            _tl=$?
            if [ "$_tl" = "1" ]; then
                log "tunel $t_tag: otro actor esta relanzando el tunel: no lo hago"
            elif [ "$_tl" = "2" ]; then
                log "tunel $t_tag: no se puede saber si otro actor esta relanzando el tunel: no lo hago"
            else
                # Inside the bolt: check again (another may
                # having relaunched while we were taking it).
                pid_estado "$t_pidfile"; _tl2=$?
                if [ "$_tl2" = "0" ]; then
                    log "tunel $t_tag: otro actor relanzo el tunel: no lo hago"
                else
                    log "tunel $t_tag caido: arrancando cloudflared (quic) -> 127.0.0.1:$t_port"
                    setsid nohup "$CLOUDFLARED" tunnel --no-autoupdate \
                        --url "http://127.0.0.1:$t_port" >>"$t_log" 2>&1 </dev/null &
                    t_newpid=$!
                    sleep 6
                    registrar_cloudflared "$t_pidfile" "$t_newpid" "127.0.0.1:$t_port" \
                        || log "AVISO: no se pudo registrar el PID del tunel $t_tag"
                fi
                lock_suelta "$LOCK_CLOUDFLARED"
            fi
        fi
    elif [ "$t_dedup" -eq 1 ] && [ "$t_n" -gt 1 ]; then
        # Multiple instances for the SAME origin: more than one and each one
        # It consumes RAM on a mobile phone that is doing just fine.  The CANONICA remains (that of the
        # PID file; if not, the oldest) and the others are killed
        # (checking the cmdline just before the kill).
        t_kl=$(cat "$t_pidfile" 2>/dev/null)
        t_keep=${t_kl%% *}
        t_found=0
        for p in $t_pids; do
            [ "$p" = "$t_keep" ] && t_found=1
        done
        [ "$t_found" = "1" ] || t_keep=$(echo "$t_pids" | head -1)
        for p in $t_pids; do
            [ "$p" = "$t_keep" ] && continue
            if matar_pid_barrido "$p" "cloudflared tunnel"; then
                log "tunel $t_tag: instance duplicada PID $p eliminada"
            fi
        done
    fi

    # The current URL: from the log if it has just started, otherwise from the file.
    # After booting, wait for cloudflared to publish it (it takes ~10 s).
    t_wait=0
    while [ "$t_wait" -lt 6 ]; do
        t_new=$(tunnel_url_any "$t_log" "$t_fallback")
        [ -n "$t_new" ] && break
        sleep 4
        t_wait=$((t_wait + 1))
    done
    if [ -n "$t_new" ] && [ "$t_new" != "$t_url" ]; then
        # MEASURED (2026-11-23): the URL was published without checking that the
        # tunel responde => un host equivocado (o un tunel recien salido)
        # it was saved as "current URL" and the fleet was left out.
        # Now it is polled: if it responds (200/401/403 = the source is alive),
        # is published; If not, the previous one is kept and it is said in the log.
        _tc=$(tunnel_status "$t_new")
        case "$_tc" in
            200|401|403)
                printf '%s\n' "$t_new" > "$t_urlfile" 2>/dev/null
                log "tunel $t_tag URL VIGENTE: $t_new  (guardada en $t_urlfile, sondeada: HTTP $_tc)"
                ;;
            *)
                log "tunel $t_tag: la URL nueva ($t_new) NO responde (HTTP $_tc): se conserva la anterior"
                ;;
        esac
    fi
    t_url=$(cat "$t_urlfile" 2>/dev/null)

    # I live the process but tunnel is down (530 explicit): it restarts, but
    # only after TWO consecutive checks: with the mobile network
    # unstable, a single failure can be a false positive and restart the
    # tunnel changes the public URL (and leaves the fleet with a 530).
    if [ "$t_n" -gt 0 ]; then
        t_code=$(tunnel_status "$t_url")
        t_ha=$(tunnel_ha_connections "$t_log")
        if [ -n "$t_ha" ] && [ "$t_ha" -gt 0 ] 2>/dev/null; then
            # There is a connection with the edge: the tunnel is LIVE.  A 530 here
            # may be a false positive from the hairpin itself (the tunnel
            # acaba de arrancar y aun no se propagó) -> no se toca nada.
            tunnel_strikes=0
            t_code="edge-ok"
        elif [ -n "$t_ha" ]; then
            # 0 connections to the edge: the tunnel is really DOWN.
            t_code="0-edge"
        fi
        if tunnel_is_dead "$t_code" || [ "$t_code" = "0-edge" ]; then
            tunnel_strikes=$((tunnel_strikes + 1))
            log "tunel $t_tag sin conexion (HTTP $t_code) [$tunnel_strikes/2]"
            if [ "$tunnel_strikes" -ge 2 ]; then
                tunnel_strikes=0
                log "tunel $t_tag caido de verdad: reiniciando"
                for p in $t_pids; do kill "$p" 2>/dev/null; done
                sleep 2
                setsid nohup "$CLOUDFLARED" tunnel --no-autoupdate \
                    --url "http://127.0.0.1:$t_port" >>"$t_log" 2>&1 </dev/null &
                sleep 8
                t_new=$(tunnel_url_any "$t_log" "$t_fallback")
                if [ -n "$t_new" ]; then
                    printf '%s\n' "$t_new" > "$t_urlfile" 2>/dev/null
                    log "tunel $t_tag URL VIGENTE: $t_new  (guardada en $t_urlfile)"
                fi
            fi
        else
            [ "$tunnel_strikes" -gt 0 ] && log "tunel $t_tag recuperado (HTTP $t_code)"
            tunnel_strikes=0
        fi
    fi
}

# --- bridge with Antigravity (MCP client) ---------------------------------
# Antigravity (package com.agy) is an MCP CLIENT: its config
# .gemini/config/mcp_config.json can point to a Streamable HTTP server
# with headers.  The daemon exposes POST /mcp and accepts the SESSION TOKEN
# (X-Seere-Auth-Token); the API key alone DOES NOT open /mcp (measured: 403).
#
# El token de sesion se materializa al arrancar el daemon => en cada
# I restart the value that is in the Antigravity config is expired and the
# bridge breaks in silence.  Therefore, after each startup of the daemon,
# re-synchronizes the config with the current token.  It is IDEMPOTENT: it is not
# duplicates nothing, only the local HTTP server header is rewritten, and
# The rest of the config (providers, other servers) are respected.
ANTIGRAVITY_PKG=com.agy
ANTIGRAVITY_CFG=/data/user/0/$ANTIGRAVITY_PKG/files/.gemini/config/mcp_config.json

sync_antigravity_bridge() {
    [ -f "$ANTIGRAVITY_CFG" ] || return 0
    [ -x "$PY_BIN" ] || return 0
    tok=$(cat "$PREFIX/state/cockpit_token" 2>/dev/null)
    [ -n "$tok" ] || return 0
    # Python is only launched when it may be necessary: ​​if the token changes OR if
    # the config file was modified from the outside (another tool, the IDE,
    # a deployment).  This way the mobile does not drag a python per minute and the
    # The bridge also repairs itself.
    cur=$(printf "%s" "$tok" | sha256sum 2>/dev/null | cut -c1-16)
    prev=$(cat "$PREFIX/state/agy_bridge.sha16" 2>/dev/null)
    cfg_mtime=$(stat -c %Y "$ANTIGRAVITY_CFG" 2>/dev/null)
    prev_mtime=$(cat "$PREFIX/state/agy_bridge.mtime" 2>/dev/null)
    if [ -n "$cur" ] && [ "$cur" = "$prev" ] && [ -n "$cfg_mtime" ] && [ "$cfg_mtime" = "$prev_mtime" ]; then
        return 0
    fi
    "$PY_BIN" - "$ANTIGRAVITY_CFG" "$tok" <<'PYEOF' 2>/dev/null
import json, os, sys
cfg, tok = sys.argv[1], sys.argv[2]
try:
    with open(cfg, "r", encoding="utf-8") as f:
        data = json.load(f)
except Exception:
    sys.exit(0)
servers = data.get("mcpServers")
if not isinstance(servers, dict):
    sys.exit(0)
changed = False
for name, spec in servers.items():
    if not isinstance(spec, dict):
        continue
    url = str(spec.get("url", ""))
    if "127.0.0.1:9090/mcp" not in url and "localhost:9090/mcp" not in url:
        continue
    headers = spec.setdefault("headers", {})
    if headers.get("X-Seere-Auth-Token") != tok:
        headers["X-Seere-Auth-Token"] = tok
        changed = True
if not changed:
    # The token was already fine, but the file can have the mode or the
    # wrong owner (written by root): the app must be able to read it
    # y gestionarlo.
    try:
        st = os.stat("/data/user/0/com.agy")
        os.chown(cfg, st.st_uid, st.st_gid)
    except Exception:
        pass
    try:
        os.chmod(cfg, 0o600)
    except Exception:
        pass
    sys.exit(0)
tmp = cfg + ".tmp"
with open(tmp, "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
os.replace(tmp, cfg)
try:
    st = os.stat("/data/user/0/com.agy")
    os.chown(cfg, st.st_uid, st.st_gid)
except Exception:
    pass
os.chmod(cfg, 0o600)
PYEOF
    [ -n "$cur" ] && printf "%s" "$cur" > "$PREFIX/state/agy_bridge.sha16" 2>/dev/null
    stat -c %Y "$ANTIGRAVITY_CFG" 2>/dev/null > "$PREFIX/state/agy_bridge.mtime" 2>/dev/null
    return 0
}

# --- instance identity ----------------------------------------------
# The Samsung mobile is the MASTER instance (primary role): it is the one that distributes
# tasks, decide and synchronize.  The Linux PC and the rest are workers.
export MEGADAEMON_INSTANCE_ROLE="${MEGADAEMON_INSTANCE_ROLE:-primary}"
export MEGADAEMON_INSTANCE_NAME="${MEGADAEMON_INSTANCE_NAME:-samsung}"
export MEGADAEMON_INSTANCE_DEVICE="${MEGADAEMON_INSTANCE_DEVICE:-samsung}"

# --- start -------------------------------------------------------------
# ---------------------------------------------------------------------------
# v15: RESPONSIVENESS watchdog (not "live").
#
# `pgrep` sólo dice que el proceso existe.  Con un mutex envenenado por un
# panic, el proceso sigue vivo pero CADA petición muere a medias => el
# Cloudflare tunnel sees 502 and the phone seems "down" without being down.
# The real question here is: does /health answer for localhost?  With TWO
# consecutive failures (the mobile network gives false positives) it restarts.
# The poll is LOCAL (127.0.0.1): exit to the internet and return through the tunnel
# would give false positives and does not measure what matters.
# ---------------------------------------------------------------------------
# v15: RESPONSIVENESS watchdog (not "live").
#
# `pgrep` sólo dice que el proceso existe.  Con un mutex envenenado por un
# panic, el proceso sigue vivo pero CADA petición muere a medias => el
# Cloudflare tunnel sees 502 and the phone seems "down" without being down.
#
# Rules (important, learned hot): polling is LOCAL
# (127.0.0.1): going out to the internet and returning through the tunnel would give false
# positive.  NOT polled in fast loop: during a boot /health no
# contesta y eso NO es un fallo => se exige 1 sondeo cada 30 s y 3 fallos
# FOLLOWED before restarting, and after restarting it WAITS for it to return
# (if not, the watchdog itself triggers in a loop and knocks down the phone by itself).
daemon_unresponsive_streak=0
last_resp_check=0
# ONE route probe.  Returns 0 if you answer 200.
# Use 127.0.0.3 as source IP when possible (rate limit cube
# own: the tunnel's is 127.0.0.1).  If the bind fails, the normal one is used.
# Returns the HTTP code of the probe (or "000" if there was no response).
probe_code() {
    local port="$1" path="$2" out code
    out=$("$TUNNEL_CURL" -s -m 8 ${PROBE_IFACE:+--interface $PROBE_IFACE} \
        -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port$path" 2>/dev/null)
    code=$(echo "$out" | tr -dc '0-9')
    [ -n "$code" ] || code=000
    echo "$code"
}

probe_path() {
    local port="$1" path="$2" code
    code=$(probe_code "$port" "$path")
    # 200 = OK.  401/403 = el servidor RESPONDIO (pide credencial) => esta
    # ALIVE: it is not a failure of life.
    #
    # BUG MEASURED (2026-11-23, mobile): before 200 was required and the probe
    # usaba /api/power, que con la API key obligatoria responde 401 => el
    # watchdog contaba "el daemon no responde" 3 veces => lo reiniciaba, y
    # el proceso nuevo no encontraba los puertos alias => la Web UI
    # she was dead.  Measured result: 1644 restarts in the log.
    case "$code" in
        200|401|403) return 0 ;;
        *) return 1 ;;
    esac
}

# Detects only once if the own polling interface is available.
probe_iface_init() {
    [ -n "$PROBE_IFACE" ] && return 0
    [ -x "$TUNNEL_CURL" ] || return 0
    if "$TUNNEL_CURL" -s -m 5 --interface 127.0.0.3 -o /dev/null \
        "http://127.0.0.1:$PORT/health" 2>/dev/null; then
        PROBE_IFACE="127.0.0.3"
    fi
}

daemon_responsive() {
    local port="${1:-9090}"
    # TWO probes, not one:
    #   /health      -> ¿vive el servidor HTTP?
    #   /api/power   -> ¿responde el ESTADO compartido (mutex/caché)?
    # A daemon with a poisoned mutex can still reply /health
    # with 200 while /api/power bursts: that's why you have to look at both.
    if [ -x "$TUNNEL_CURL" ]; then
        probe_path "$port" "/health" || return 1
        # /api/live: MINIMAL and PUBLIC probe (does not require API key) which also
        # toca el estado compartido => sigue detectando un mutex envenenado
        # without needing credentials.  If the current binary is older and
        # It does not have it, it responds 404 and is ignored (it is not a life failure).
        code=$(probe_code "$port" "/api/live")
        case "$code" in
            200|401|403) ;;
            404) ;;
            *) return 1 ;;
        esac
        return 0
    fi
    if [ -x /data/data/com.termux/files/usr/bin/python3 ]; then
        /data/data/com.termux/files/usr/bin/python3 -c \
            "import http.client,sys
try:
    c=http.client.HTTPConnection('127.0.0.1',$port,timeout=8)
    c.request('GET','/health')
    sys.exit(0 if c.getresponse().status==200 else 1)
except Exception:
    sys.exit(1)" >/dev/null 2>&1 && return 0
        return 1
    fi
    return 0   # sin sonda: no se puede afirmar nada => no se reinicia
}

wait_daemon_responsive() {
    local port="${1:-9090}" i=0
    while [ $i -lt 15 ]; do
        if daemon_responsive "$port"; then return 0; fi
        i=$((i + 1)); sleep 3
    done
    return 1
}

check_daemon_responsive() {
    local port="${1:-9090}" now
    now=$(date +%s)
    # At most one check every 30 s.
    [ $((now - last_resp_check)) -lt 30 ] && return 0
    last_resp_check=$now
    if daemon_responsive "$port"; then
        daemon_unresponsive_streak=0
        # Tope de RAM: el daemon no puede inflarse (el móvil va al 98 % de
        # RAM and the OOM killer has already carried the tunnel twice).
        rss=$(energy_daemon_rss_kb)
        if [ -n "$rss" ] && [ "$rss" -gt "$ENERGY_DAEMON_RSS_MAX_KB" ]; then
            log "el daemon usa ${rss}kB (tope ${ENERGY_DAEMON_RSS_MAX_KB}kB): lo reinicio para no empujar al OOM killer"
            pkill -x megadaemon-core 2>/dev/null
            sleep 3
            start_daemon
            wait_daemon_responsive "$port" || log "el daemon no respondio tras el reinicio por RSS"
        fi
        return 0
    fi
    daemon_unresponsive_streak=$((daemon_unresponsive_streak + 1))
    log "el daemon no responde /health ni /api/power (fallo $daemon_unresponsive_streak/3)"
    if [ "$daemon_unresponsive_streak" -ge 3 ]; then
        daemon_unreachable=1
        daemon_unresponsive_streak=0
        log "el daemon esta VIVO pero NO responde /health: lo reinicio (puede ser un mutex envenenado por un panic)"
        # Immediate death and WAIT for the port to be free.
        #
        # BUG MEASURED (2026-11-23): con `pkill` (SIGTERM) + 3 s de espera el
        # proceso anterior seguia escuchando los puertos alias => el daemon
        # nuevo no los podia enlazar ("Address already in use") => la Web UI
        # (3000/3030/8090) was DEAD.  Now: SIGKILL + actual wait for
        # make /proc/net/tcp stop showing the port in LISTEN.
        pkill -9 -x megadaemon-core 2>/dev/null
        i=0
        while [ $i -lt 20 ]; do
            hp=$(printf '%04X' "$port")
            if ! grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
                break
            fi
            i=$((i + 1)); sleep 1
        done
        start_daemon
        wait_daemon_responsive "$port" || log "el daemon no respondio tras el reinicio (sigue el supervisor)"
    fi
    return 0
}

# ---------------------------------------------------------------------------
# v15 (F3): PERSISTENT root shell for the agentic loop.
#
# The agentic loop CANNOT open a 'su' per call: on this mobile each
# call creates 2+ processes (su -mm -c sh -c ...) and the machine goes to the limit
# (load 17,65, 876 procesos) => un bucle cerrado tumba el movil.  Con UN
# live shell per unix socket, calls cost 0 processes.
#
# The socket goes 0600 (root access) and destructive actions require
# 'confirm: true' explicit (voice veto policy).
#
# BUG MEASURED (2026-11-21): esta funcion usaba $P, que NO existe en este
# script (la variable es $PREFIX).  Con $P vacio => socket en /state/... y
# el test `[ -x "$P/md-shell-serve" ]` era SIEMPRE falso => el shell root
# persistente NUNCA se arranco => el bucle agentico seguia abriendo un 'su'
# per call (the saturation incident that this function avoids).
SHELL_SOCK="$PREFIX/state/shell.sock"
ensure_shell_service() {
    [ -x "$PREFIX/md-shell-serve" ] || return 0
    if proc_vivo "md-shell-serve"; then
        return 0
    fi
    mkdir -p "$PREFIX/state" 2>/dev/null
    log "F3: arrancando el shell root persistente (socket $SHELL_SOCK)"
    setsid sh -c "su -mm -c '$PREFIX/md-shell-serve $SHELL_SOCK'" > /dev/null 2>&1 < /dev/null &
}

start_daemon() {
    # v15: si el binario existe pero NO es ejecutable (un `mv` sin `chmod`
    # leaves it at 644), the daemon never starts and the supervisor says
    # "does not exist", which sends the diagnosis where it does not belong.  Now I know
    # SELF-REPAIR and the log tells the truth.
    # Migration: if the binary is in the old VOLATIL path (installed
    # by hand) and the new prefix is ​​empty, it is copied (the mobile phone restarted
    # and took the binary).
    if [ ! -f "$BIN" ] && [ -f "$LEGACY_PREFIX/megadaemon-core" ]; then
        mkdir -p "$PREFIX" 2>/dev/null
        cp -f "$LEGACY_PREFIX/megadaemon-core" "$BIN.new" 2>/dev/null && \
            chmod 755 "$BIN.new" 2>/dev/null && mv -f "$BIN.new" "$BIN" 2>/dev/null && \
            log "migrado el binario de $LEGACY_PREFIX a $PREFIX (ruta persistente)"
    fi
    if [ ! -f "$BIN" ]; then
        # v15 (W5): during an installation the binary may be ABSENT
        # (el `mv` de megadaemon-core.new -> megadaemon-core deja una
        # seconds window).  Measured on 2026-11-20 02:54: the supervisor
        # saw "does not exist" 4 times, spent his retries and, as the
        # The installer restarted ONLY the daemon, the phone was left without a daemon
        # NI supervisor => 502 (origen caido, no saturacion).
        # Now: if there is a binary in progress (.new / .restore) it WAITS for
        # terminate the deployment without counting this as a boot failure.
        if [ -f "$BIN.new" ] || [ -f "$BIN.restore" ]; then
            log "AVISO: $BIN ausente pero hay un despliegue en curso (.new/.restore): esperando 30 s"
            sleep 30
            if [ ! -f "$BIN" ]; then
                log "ERROR: $BIN sigue ausente tras esperar al despliegue"
                return 1
            fi
            log "el binario aparecio al terminar el despliegue: continuando"
        else
            log "ERROR: no existe $BIN (y no hay despliegue en curso)"
            return 1
        fi
    fi
    if [ ! -x "$BIN" ]; then
        chmod 755 "$BIN" 2>/dev/null
        if [ -x "$BIN" ]; then
            log "AVISO: $BIN no era ejecutable (permisos); chmod 755 aplicado"
        else
            log "ERROR: $BIN existe pero no se puede hacer ejecutable"
            return 1
        fi
    fi
    if [ -f "$ENV_FILE" ]; then
        # set -a to export everything defined and have it read by the children
        set -a
        . "$ENV_FILE"
        set +a
    else
        log "AVISO: no hay $ENV_FILE (arranque sin secretos externos)"
    fi
    # La identidad se define antes de exportar el env: `set -a` ya ha
    # Once the file is exported, these variables are added on top.
    export MEGADAEMON_INSTANCE_ROLE="${MEGADAEMON_INSTANCE_ROLE:-primary}"
    export MEGADAEMON_INSTANCE_NAME="${MEGADAEMON_INSTANCE_NAME:-samsung}"
    export MEGADAEMON_INSTANCE_DEVICE="${MEGADAEMON_INSTANCE_DEVICE:-samsung}"
    ensure_web_template
    cd "$PREFIX" || return 1
    # The port can come from the environment file (it is loaded right above).
    PORT="${MEGADAEMON_COCKPIT_PORT:-$PORT}"
    setsid nohup "$BIN" cockpit "$PORT" >> "$LOG" 2>&1 < /dev/null &
    pid=$!
    log "megadaemon-core arrancado PID $pid (cockpit en 127.0.0.1:$PORT, instancia=$MEGADAEMON_INSTANCE_NAME/$MEGADAEMON_INSTANCE_ROLE)"
    # MEASURED (2026-11-25): the text log is truncated to 46 lines in the
    # diagnosis and it was not seen if the daemon restarted in a loop.  This
    # registry is dedicated and is read by the diagnostic.
    # MEASURED (2026-11-25): with the sha16 of the binary you know at a glance
    # which CODE is in service (the build can be on disk and the
    # process with another: this is how the 7-hour lag was detected).
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] arrancado PID $pid puerto=$PORT sha16=$(sha256sum "$BIN" 2>/dev/null | cut -c1-16)" \
        >> "$PREFIX/reinicios.log" 2>/dev/null

    # --- lmkd / OOM killer: the daemon should NOT be the first victim -----
    # MEASURED (2026-11-23): the phone fell deterministically because
    # lmkd killed the daemon (the one that uses the most RAM) and with it the tunnel fell
    # (502 = origen caido) => la flota entera se caia.
    # `oom_score_adj` negativo lo deja como la ULTIMA victima: el kernel
    # It kills the user's apps before it kills the daemon.
    echo -800 > "/proc/$pid/oom_score_adj" 2>/dev/null \
        && log "daemon con oom_score_adj=-800 (lmkd lo mata el ultimo)"
    # The supervisor should not die for the same either.
    echo -900 > "/proc/$$/oom_score_adj" 2>/dev/null
    # glibc (Rust's allocator) retains the freed memory in its cache:
    # with these limits it returns the pages to the OS before lmkd looks.
    export MALLOC_ARENA_MAX=2
    export MALLOC_TRIM_THRESHOLD_=131072
    export MALLOC_MMAP_THRESHOLD_=131072

    # Is he still alive at 3s?  If it dies immediately it is not a network failure:
    # it's a boot failure (broken binary, template busting, etc.).
    sleep 3
    if ! kill -0 "$pid" 2>/dev/null; then
        fast_fails=$((fast_fails + 1))
        log "ERROR: megadaemon-core ha muerto al arrancar (fallo rapido #$fast_fails/$MAX_FAST_FAILS)"
        log "----- últimas líneas del log -----"
        tail -n 25 "$LOG" 2>/dev/null | while IFS= read -r l; do log "  | $l"; done
        log "-------------------------------"
        write_state "FALLO_ARRANQUE: el binario muere al arrancar (fallo #$fast_fails/$MAX_FAST_FAILS)"
        # v15 · AUTO-ROLLBACK: before, after MAX_FAST_FAILS the supervisor toward
        # `exit 0` => el movil se quedaba SIN daemon Y SIN supervisor y NADIE
        # I launched it again (the swarm channel died forever).
        # Now, if there is a previous known-good binary, it is restored and
        # sigue; el supervisor NUNCA se rinde (ver el `rc -eq 2` del bucle).
        if [ "$fast_fails" -ge "$MAX_FAST_FAILS" ] && [ -f "$PREV_BIN" ]; then
            log "AUTO-ROLLBACK: restaurando el binario anterior ($PREV_BIN)"
            cp -a "$BIN" "$BIN.bad-$(date +%s)" 2>/dev/null || true
            # MEASURED 2026-11-25 (auto-update WITHOUT loops): when restoring
            # the previous binary, the auto-updater would reinstall the
            # MISMO asset (que es el que acaba de morir al arrancar) => bucle
            # infinite installs and reboots.  The SHA-256 of the
            # binary that has failed and the auto-updater skips it.
            _malo=$(sha256sum "$BIN" 2>/dev/null | cut -d' ' -f1)
            if [ -n "$_malo" ]; then
                mkdir -p "$MEGADAEMON_STATE_DIR" 2>/dev/null
                echo "$_malo" > "$MEGADAEMON_STATE_DIR/binario_malo.sha256" 2>/dev/null && \
                    log "binario marcado como malo (sha16 ${_malo:0:16}): el auto-actualizador lo saltara"
            fi
            # MEASURED el 2026-11-21: estos `.bad-*` se acumulaban SIN
            # limit (12 files, 104 MB on mobile).  The rollback alone
            # you need the LAST one: all but the most recent are pruned.
            _nbad=$(ls -1t "$BIN".bad-* 2>/dev/null | tail -n +3)
            [ -n "$_nbad" ] && echo "$_nbad" | xargs rm -f 2>/dev/null
            cp -a "$PREV_BIN" "$BIN.restore" 2>/dev/null || true
            if [ -f "$BIN.restore" ]; then
                mv "$BIN.restore" "$BIN"
                log "AUTO-ROLLBACK: binario restaurado (sha16 $(sha256sum "$BIN" 2>/dev/null | cut -c1-16))"
                write_state "AUTO-ROLLBACK: binario restaurado; reintentando"
                fast_fails=0
                return 1
            fi
            log "AUTO-ROLLBACK: no se pudo restaurar $PREV_BIN"
        fi
        if [ "$fast_fails" -ge "$MAX_FAST_FAILS" ]; then
            write_state "FALLO_CODIGO: el binario muere al arrancar; se reintentara cada 5 min"
            log "ERROR: $MAX_FAST_FAILS fallos de arranque seguidos => el supervisor NO se rinde (reintenta cada 5 min)."
            log "       Estado en $STATE_FILE ; log en $LOG ; URL en $URL_FILE"
            return 2
        fi
        write_state "FALLO_ARRANQUE: reintentando (fallo #$fast_fails/$MAX_FAST_FAILS)"
        return 1
    fi
    fast_fails=0
    # The live daemon is registered (PID + starttime): from here,
    # "does the daemon live?" It does NOT depend on reading your cmdline.
    if [ -d "/proc/$pid" ]; then
        pid_escribe "$PID_DAEMON" "$pid" 2>/dev/null \
            && log "daemon registrado en $PID_DAEMON (PID $pid)"
    else
        log "AVISO: no se pudo registrar el PID del daemon (setsid habra hecho fork?)"
    fi
    ensure_web_bridge
    ensure_llama_server
    sync_antigravity_bridge
    write_state "OK: cockpit vivo en http://localhost:$PORT/"
    write_url
    log "cockpit verificado vivo -> http://localhost:$PORT/ (URL guardada en $URL_FILE)"
    return 0
}


# --- v15: power policy + RAM/disk guards ------------------------
#
# THRESHOLDS (measured on this SM-G998B on 2026-11-20; configurable by environment
# so you don't have to recompile the daemon on mobile):
#   carga 80 % | aviso térmico 45 °C | crítico 55 °C | techo duro 80 °C
#   batería < 20 % => SELLAR | brillo máx 60 | suelo de RAM 512 MB
# disk floor 1 GB | daemon max RSS 200 MB | 2 snapshots are saved
#
# NOTA HONESTA: este kernel NO expone `charge_control_end_threshold`
# (checked 2026-11-20), so the upload limit CANNOT be forced
# by sysfs.  It registers as NOT SUPPORTED instead of pretending that it applies.
ENERGY_CHARGE_LIMIT=${MEGADAEMON_CHARGE_LIMIT_PCT:-80}
ENERGY_THERMAL_WARN=${MEGADAEMON_THERMAL_WARN_C:-45}
ENERGY_THERMAL_CRIT=${MEGADAEMON_THERMAL_CRIT_C:-55}
ENERGY_THERMAL_HARD=${MEGADAEMON_THERMAL_HARD_C:-80}
ENERGY_SEAL_BELOW=${MEGADAEMON_SEAL_BELOW_PCT:-20}
ENERGY_BRIGHTNESS_MAX=${MEGADAEMON_BRIGHTNESS_MAX:-60}
ENERGY_RAM_FLOOR_KB=${MEGADAEMON_RAM_FLOOR_KB:-524288}
ENERGY_DISK_FLOOR_KB=${MEGADAEMON_DISK_FLOOR_KB:-1048576}
#
# HYSTERESIS of energy class.
#
# MEASURED (2026-11-27, SM-G998B, Android 14): the brightness of the mobile was going
# 247 -> 60 -> 247 cada ~75 s.  NO era el sensor de luz ambiente (el modo
# was in MANUAL all the time): it was THIS script.  The energy class
# flashed between "normal" and a restrictive one (free RAM crossed the
# suelo de 512 MB un momento, o la temperatura cruzaba los 45 °C) => el
# daemon set the limit of 60, saved 247, and a minute later he
# restored.  That zigzag IS the "my brightness is changed to random".
#
# With hysteresis, to RELAX the class you need a margin: 3 °C, 64 MB
# de RAM y 5 % de batería.  ESCALAR sigue siendo inmediato (una temperatura
# criticism takes effect instantly): the margin only goes into relaxation.
ENERGY_HYST_C=${MEGADAEMON_ENERGY_HYST_C:-3}
ENERGY_HYST_RAM_KB=${MEGADAEMON_ENERGY_HYST_RAM_KB:-65536}
ENERGY_HYST_PCT=${MEGADAEMON_ENERGY_HYST_PCT:-5}
# Daemon RSS stop.
#
# MEASURED (2026-11-23): the FIXED 200 MB cap was the CAUSE of the death of the
# mobile.  With the Google Live IDE (language server ~251 MB + app ~156 MB,
# load average 19.85 and 3.9 GB free) the daemon easily touches that limit,
# y el propio supervisor lo mata (bloque `check_daemon_responsive`:
# "el daemon usa <rss>kB (tope ...kB): lo reinicio para no empujar al OOM
# killer"). With the mobile phone saturated, the relaunch did not prosper: the
# origen (127.0.0.1:9090) se quedaba MUERTO mientras `cloudflared` seguía
# vivo => el túnel respondía 502 y la flota veía el móvil "caído".
#
# Now the limit is ADAPTIVE: 1/8 of the free RAM, limited to [200 MB,
# 512 MB].  It can be set with MEGADAEMON_DAEMON_RSS_MAX_KB (environment or
# $PREFIX/megadaemon.env, que el supervisor carga al arrancar).
if [ -z "${MEGADAEMON_DAEMON_RSS_MAX_KB:-}" ]; then
  _md_mem_free_kb=$(awk '/MemAvailable/{print $2}' /proc/meminfo 2>/dev/null)
  if [ -n "$_md_mem_free_kb" ] && [ "$_md_mem_free_kb" -gt 0 ]; then
    ENERGY_DAEMON_RSS_MAX_KB=$(( _md_mem_free_kb / 8 ))
    [ "$ENERGY_DAEMON_RSS_MAX_KB" -lt 204800 ] && ENERGY_DAEMON_RSS_MAX_KB=204800
    [ "$ENERGY_DAEMON_RSS_MAX_KB" -gt 512000 ] && ENERGY_DAEMON_RSS_MAX_KB=512000
  else
    ENERGY_DAEMON_RSS_MAX_KB=204800
  fi
else
  ENERGY_DAEMON_RSS_MAX_KB="$MEGADAEMON_DAEMON_RSS_MAX_KB"
fi
ENERGY_STATE_KEEP=${MEGADAEMON_STATE_KEEP:-2}
ENERGY_STATE_FILE="$PREFIX/energy_state"
# MEASURED (2026-11-27): the brightness cut is carried out by the brightness module
# (100% manual, sin cambios); aqui solo se informa del techo.
ENERGY_BRIGHT_CAP="$PREFIX/brightness_cap"

# Polling interface: 127.0.0.3 so the watchdog has ITS OWN bucket
# of the rate limit (the tunnel one is 127.0.0.1 and the browser one is 127.0.0.2).
# Previously, watchdog polling competed with remote agent polling.
PROBE_IFACE=""

energy_battery_pct() {
    v=$(cat /sys/class/power_supply/battery/capacity 2>/dev/null | tr -dc '0-9')
    [ -n "$v" ] && echo "$v" || echo ""
}
energy_battery_status() {
    cat /sys/class/power_supply/battery/status 2>/dev/null | tr -d '\r\n'
}
energy_battery_temp_c() {
    v=$(cat /sys/class/power_supply/battery/temp 2>/dev/null | tr -dc '0-9')
    [ -n "$v" ] || return 1
    if [ "$v" -gt 1000 ]; then echo $((v / 1000)); else echo "$v"; fi
}
# Maximum system temperature (°C) between all thermal zones.
energy_max_temp_c() {
    max=0
    for z in /sys/class/thermal/thermal_zone*/temp; do
        [ -r "$z" ] || continue
        v=$(cat "$z" 2>/dev/null | tr -dc '0-9')
        [ -n "$v" ] || continue
        [ "$v" -gt "$max" ] && max=$v
    done
    [ "$max" -gt 0 ] && echo $((max / 1000)) || echo ""
}
energy_ram_available_kb() {
    awk '/^MemAvailable:/ {print $2}' /proc/meminfo 2>/dev/null
}
energy_disk_free_kb() {
    df -k /storage/emulated/0 2>/dev/null | awk 'NR==2 {print $4}'
}
energy_daemon_rss_kb() {
    pid=$(proc_pids "megadaemon-core cockpit" | head -1)
    [ -n "$pid" ] || return 1
    awk '/^VmRSS:/ {print $2}' "/proc/$pid/status" 2>/dev/null
}

# Classify status: normal | conserve | thermal | signal
energy_classify() {   # $1=pct $2=temp_c $3=ram_kb $4=charging [$5=clase_anterior]
    [ -n "$1" ] || return 0
    prev=${5:-normal}
    # --- ENTRY thresholds (the usual ones, without margin) -------------------
    # Scaling is immediate: a critical temperature or a battery in the
    # The latter are applied instantly, without waiting for any margin.
    if [ "$1" -lt "$ENERGY_SEAL_BELOW" ]; then echo seal; return 0; fi
    if [ -n "$2" ] && [ "$2" -ge "$ENERGY_THERMAL_HARD" ]; then echo seal; return 0; fi
    if [ -n "$2" ] && [ "$2" -ge "$ENERGY_THERMAL_CRIT" ]; then echo thermal; return 0; fi
    # --- RELAXATION thresholds (with margin if we came from restrictive) ----
    # MEASURED (2026-11-27): without this margin the class flickered and the brightness
    # iba 247 -> 60 -> 247 cada ~75 s.  Con margen, sólo se vuelve a
    # "normal" when the value is CLEARLY okay.
    if [ "$prev" != "normal" ]; then
        t_low=$((ENERGY_THERMAL_WARN - ENERGY_HYST_C))
        ram_low=$((ENERGY_RAM_FLOOR_KB + ENERGY_HYST_RAM_KB))
        p_low=$((35 + ENERGY_HYST_PCT))
    else
        t_low=$ENERGY_THERMAL_WARN
        ram_low=$ENERGY_RAM_FLOOR_KB
        p_low=35
    fi
    if [ -n "$2" ] && [ "$2" -ge "$t_low" ]; then echo thermal; return 0; fi
    if [ -n "$3" ] && [ "$3" -gt 0 ] && [ "$3" -lt "$ram_low" ]; then echo conserve; return 0; fi
    if [ "$4" != "Charging" ] && [ "$1" -lt "$p_low" ]; then echo conserve; return 0; fi
    echo normal
}

# Apply the policy.  Each action is VERIFIED and recorded with numbers.
apply_energy_policy() {
    pct=$(energy_battery_pct)
    [ -n "$pct" ] || pct=100
    status=$(energy_battery_status)
    temp=$(energy_max_temp_c)
    btemp=$(energy_battery_temp_c)
    ram=$(energy_ram_available_kb)
    disk=$(energy_disk_free_kb)
    prev=""
    [ -f "$ENERGY_STATE_FILE" ] && prev=$(cat "$ENERGY_STATE_FILE" 2>/dev/null)
    # MEASURED (2026-11-27): PREVIOUS class is passed to the classifier for
    # that relaxation requires a margin (hysteresis).  Without this the shine
    # parpadeaba 247 -> 60 -> 247 cada ~75 s en el SM-G998B.
    cls=$(energy_classify "$pct" "$temp" "$ram" "$status" "$prev")

    # --- actions (only if the class has changed: no system hammering) ---
    if [ "$cls" != "$prev" ]; then
        case "$cls" in
            seal|thermal)
                cmd appops set com.google.android.youtube RUN_ANY_IN_BACKGROUND ignore >/dev/null 2>&1
                cmd appops set com.android.chrome RUN_ANY_IN_BACKGROUND ignore >/dev/null 2>&1
                settings put global low_power 1 >/dev/null 2>&1
                for g in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do
                    [ -w "$g" ] && echo powersave > "$g" 2>/dev/null
                done
                ;;
            conserve)
                cmd appops set com.google.android.youtube RUN_ANY_IN_BACKGROUND ignore >/dev/null 2>&1
                ;;
            normal)
                settings put global low_power 0 >/dev/null 2>&1
                # MEASURED (2026-11-27, SM-G998B): before the
                # saved brightness.  That, together with the cut below, produced
                # el serrucho 247 -> 60 -> 247 cada ~75 s (el "brillo se me
                # changes to random"). The brightness is NO longer touched by the policy of
                # energy: governed by the brightness module
                # (rust-core/src/brightness.rs), 100% manual y sin cambios.
                ;;
        esac
        echo "$cls" > "$ENERGY_STATE_FILE" 2>/dev/null
    fi

    # --- brightness: energy policy does NOT write it ---
    # MEASURED (2026-11-27, SM-G998B): the cut to 60 and its restoration
    # posterior producian el serrucho 247 -> 60 -> 247 cada ~75 s: eso era,
    # exactly, the "the brightness changes to random" that the
    # user.  Brightness is a USABILITY decision, not energy.
    #
    # Ahora: 100% manual (screen_brightness_mode=0, lo gobierna el modulo de
    # brightness) and WITHOUT changes by the system.  Here only INFORMATION is provided about
    # ceiling that the policy would have, for the diagnosis to say.
    if [ "$cls" != "normal" ]; then
        cap=$ENERGY_BRIGHTNESS_MAX
        [ "$cls" = "seal" ] && cap=$((ENERGY_BRIGHTNESS_MAX - 20))
        echo "$cap" > "$ENERGY_BRIGHT_CAP" 2>/dev/null
    fi

    # --- disk: if we are below the ground, we prun our state ---
    if [ -n "$disk" ] && [ "$disk" -gt 0 ] && [ "$disk" -lt "$ENERGY_DISK_FLOOR_KB" ]; then
        prune_state
    fi

    # --- record with NUMBERS (not adjectives) ---
    charge_lim="NO_SOPORTADO"
    [ -r /sys/class/power_supply/battery/charge_control_end_threshold ] && \
        charge_lim="leido=$(cat /sys/class/power_supply/battery/charge_control_end_threshold 2>/dev/null)"
    log "energia: clase=$cls (antes=$prev) bateria=${pct}% estado=$status temp_sistema=${temp:-?}C temp_bat=${btemp:-?}C ram_disponible=${ram:-?}kB disco_libre=${disk:-?}kB rss_daemon=$(energy_daemon_rss_kb || echo ?)kB carga80=$charge_lim brillo=$(settings get system screen_brightness 2>/dev/null | tr -dc '0-9')"
}

# Prune the daemon state so that it does NOT grow without limit (measured: sync_snap
# 59,860 kB + state/inventory 11,170 kB with snapshots of 9,104 kB).
prune_state() {
    kept=$ENERGY_STATE_KEEP
    for d in "$PREFIX/state/inventory" "$PREFIX/sync_snap"; do
        [ -d "$d" ] || continue
        tmp="$PREFIX/.prune.$$"
        ls -1 "$d" 2>/dev/null | sort > "$tmp"
        total=$(wc -l < "$tmp" 2>/dev/null)
        total=$(echo "$total" | tr -dc '0-9')
        [ -n "$total" ] || continue
        i=0
        while IFS= read -r f; do
            [ -n "$f" ] || continue
            i=$((i + 1))
            if [ "$i" -le "$((total - kept))" ]; then
                rm -f "$d/$f" 2>/dev/null
            fi
        done < "$tmp"
        rm -f "$tmp"
    done
}

# --- supervisor loop --------------------------------------------------
last_update=0
# The auto-update is checked every 6 hours (21600 s).  It is done OUT of the way
# critical: If it fails, the daemon continues serving the previous version.
UPDATE_EVERY=${MEGADAEMON_UPDATE_EVERY:-21600}

# MEASURED (2026-12-03, mobile): the NATIVE updater is the only one that can
# funcionar aquí: el móvil NO tiene `curl` ni `wget` (MEDIDO 2026-11-21) =>
# el script `auto-update.sh` no podía descargar NADA y el móvil se quedaba en
# its version forever (measured: it continued in 77303fc with new releases).
# Now the supervisor calls BINARY: manifest + SHA-256 + self-test.
try_update() {
    now=$(date +%s)
    [ $((now - last_update)) -lt "$UPDATE_EVERY" ] && return 0
    last_update=$now
    # MEASURED (2026-12-07, the phone): the daemon can LISTEN on 9090 and not
    # answer /health, and this call had NO timeout: a hung binary blocked the
    # supervisor forever, so the supervisor never started the daemon and the
    # phone stayed without a door (the tunnel answered 502 because the origin
    # refused).  toybox provides timeout; the same line, bounded.
    if [ -x "$BIN" ] && timeout 180 "$BIN" movil auto-update >>"$LOG" 2>&1; then
        log "auto-update: el actualizador nativo terminó bien"
        return 0
    fi
    log "auto-update: no se pudo actualizar (se mantiene la version actual)"
    return 0
}

mkdir -p "$PREFIX" "$STATE" 2>/dev/null
# MEASURED (2026-11-28, mobile): Magisk runs EVERYTHING executable
# `/data/adb/service.d/`, asi que la "copia de seguridad" del supervisor
# (`99-megadaemon.sh.bak-50k`) era un SEGUNDO supervisor: los dos se
# fought over the daemon ("daemon not responding /health (failure 3/3)" every
# ~5 min) y el viejo relanzaba el tunel `mcp-legacy` en bucle (medido: 12
# reboots/15 min) against a port (8765) that no one was listening to.
# When starting up, the canonical kills the duplicate and deletes its file:
# Next Magisk boot will only launch the canonical one.
_service_d="$(dirname "$PREFIX")/service.d"
for _pid in $(proc_pids "99-megadaemon.sh.bak"); do
    kill -9 "$_pid" 2>/dev/null && log "supervisor: duplicado obsoleto PID $_pid eliminado"
done
for _bak in "$_service_d"/99-megadaemon.sh.bak*; do
    [ -f "$_bak" ] || continue
    rm -f "$_bak" 2>/dev/null && log "supervisor: copia obsoleta borrada ($_bak)"
done
# --- the position of the supervisor (ONE only) -----------------------------------
# MEASURED (2026-11-28, movil): 4 supervisores vivos => 4 daemons + 4
# cloudflared + 4 watchdogs => load1=58 => el tunel no arranca (HTTP 0) y
# The cell phone is saturated.  The position is taken with an ATOMIC lock: if another
# supervisor lo tiene (y vive), este NO arranca => no puede haber pastel.
lock_toma "$LOCK_SUPERVISOR"
case $? in
    0) : ;;
    1) log "ya hay un supervisor vivo: no arranco (el canonico manda; para forzar uno nuevo: rm -f $LOCK_SUPERVISOR $PID_SUPERVISOR)"; exit 0 ;;
    2)
        # It is not possible to know if there is another supervisor: it is only started if the
        # sweep does NOT find any (and the sweep is conclusive).
        if otro_supervisor_vivo; then
            log "hay otro supervisor vivo: no arranco (el canonico manda)"
            exit 0
        fi
        if [ "$_LECTURA" != "ok" ]; then
            log "no se puede saber si hay otro supervisor (cmdline ilegible): no arranco"
            exit 0
        fi
        lock_toma "$LOCK_SUPERVISOR"
        case $? in
            0) : ;;
            *) log "no se pudo tomar el puesto de supervisor: no arranco"; exit 0 ;;
        esac
        ;;
esac
pid_escribe "$PID_SUPERVISOR" "$$"
log "supervisor arrancado (PID $$), puesto tomado"
i=0
last_update=0
write_state "ARRANCANDO: supervisor activo, puerto $PORT (prefijo $PREFIX)"
# Tunnels are raised BEFORE starting the daemon: the public URL (and the
# of the MCP legacy) do not depend on the cockpit being ready, and thus the tunnel
# It's done when the daemon takes a few seconds.
ensure_tunnel "$PORT" "$WEB_TUNNEL_LOG" "$WEB_TUNNEL_URL_FILE" "web" 1
ensure_mcp_legacy_tunnel
while true; do
    rotate
    prune_caches
    daemon_estado
    _da=$?
    if [ "$_da" = "2" ]; then
        # INCONCLUSIVE: cannot tell if the daemon lives (cmdline
        # unreadable).  It is NOT relaunched (golden rule) and NOTHING is touched.
        log "no se puede comprobar si el daemon vive (cmdline ilegible): no relanzo"
    fi
    if [ "$_da" = "1" ]; then
        log "megadaemon no está corriendo: relanzando (intento $i)"
        start_daemon
        rc=$?
        if [ "$rc" -eq 2 ]; then
            # v15: el supervisor NO se detiene nunca.  Antes `exit 0` dejaba el
            # movil sin daemon y sin supervisor => nadie relanzaba nunca.
            # Now wait 5 min and retry (1 attempt/5 min = zero cost in
            # a cell phone with 390 MB free) and thus the channel returns only when it is
            # install a good binary.
            log "fallo de codigo al arrancar: el supervisor espera 5 min y reintenta (ver $LOG y $STATE_FILE)"
            i=0
            sleep 300
        fi
        i=$((i + 1))
        # backoff: 10s, 20s, 40s... up to 300s
        s=$((10 * (1 << (i < 5 ? i : 5))))
        [ "$s" -gt 300 ] && s=300
        sleep "$s"
    else
        i=0
        # v15: vivo != funcional (mutex envenenado => 502 con el proceso
        # vivo).  Dos fallos seguidos de /health => se reinicia.
        probe_iface_init
        check_daemon_responsive "$PORT" || true
        apply_energy_policy
        ensure_web_bridge
        ensure_llama_server
        sync_antigravity_bridge
        ensure_tunnel "$PORT" "$WEB_TUNNEL_LOG" "$WEB_TUNNEL_URL_FILE" "web" 1
        ensure_mcp_legacy_tunnel
        write_url
        try_update
        # Watch every 5 s instead of every 60 s: if the daemon or the bridge
        # die, they are relaunched almost instantly (previously the user could see themselves
        # ERR_CONNECTION_REFUSED for one full minute).
        k=0
        while [ $k -lt 12 ]; do
            sleep 5
            k=$((k + 1))
            ensure_web_bridge
            ensure_llama_server
            daemon_estado
            _dk=$?
            # The loop is only exited if the daemon is truly DEAD; Yeah
            # The verification is inconclusive, we are still waiting.
            [ "$_dk" = "1" ] && break
        done
        # ROBUSTNESS: monitor RESPONSIVENESS, not just the EXISTENCE of the process.
        # A live but poisoned daemon (panic-poisoned mutex) or
        # hanging continued giving 502 from the tunnel while the watchdog, which
        # I only looked at pgrep, I thought it was good. Now you are asked about
        # true: if /health doesn't respond, it reboots.
        # MEASURED (2026-11-25, mobile): the probe used PY_BIN (the python3 of
        # TERMUX).  If Termux is cold, turned off or your python3 crashes, the probe
        # it gave "no response" and the supervisor KILLED a HEALTHY daemon
        # (measured: "daemon ALIVE but NOT RESPONSING: restarts" and the daemon
        # was relaunched, but /health responded well).  Also, if Termux does not
        # is installed, the probe could NEVER pass and the supervisor
        # It restarted the daemon without stopping.
        #
        # Now the probe uses NATIVE SYSTEM TOOLS (toybox wget /
        # busybox wget / curl), without depending on any app.  If there is not
        # none, /proc/net/tcp is used (the daemon listens even though /health
        # late): is an indicator of "someone is listening on the port".
        probe_health() {
            local u="http://127.0.0.1:$PORT/health"
            for cand in /system/bin/toybox /data/adb/megadaemon/busybox \
                        /data/adb/magisk/busybox /data/local/tmp/megadaemon/busybox \
                        /data/data/com.termux/files/usr/bin/curl \
                        /data/data/com.termux/files/usr/bin/wget; do
                [ -x "$cand" ] || continue
                case "$cand" in
                    */toybox) "$cand" wget -O /dev/null -T 4 "$u" >/dev/null 2>&1 && return 0 ;;
                    */busybox) "$cand" wget -q -O /dev/null -T 4 "$u" >/dev/null 2>&1 && return 0 ;;
                    */curl)   "$cand" -fsS -m 4 -o /dev/null "$u" >/dev/null 2>&1 && return 0 ;;
                    */wget)   "$cand" -q -T 4 -O /dev/null "$u" >/dev/null 2>&1 && return 0 ;;
                esac
            done
            # Without tools: look at /proc/net/tcp (port at LISTEN = 0A).
            local hexport
            hexport=$(printf '%04X' "$PORT")
            if [ -r /proc/net/tcp ] && grep -qi ":$hexport .*0A" /proc/net/tcp 2>/dev/null; then
                return 0
            fi
            return 1
        }
        miss=0
        i=0
        while [ $i -lt 3 ]; do
            i=$((i + 1))
            if probe_health; then
                miss=0
                break
            fi
            miss=$((miss + 1))
            log "daemon sin responder en /health (intento $miss/3)"
            sleep 2
        done
        if [ "$miss" -ge 3 ]; then
            log "daemon VIVO pero NO RESPONDE: se reinicia (antes se quedaba en 502 para siempre)"
            # First the registered daemon (verified by its starttime) and
            # then those that appear in the sweep (verified by their
            # cmdline): You never kill a PID without checking that it is yours.
            matar_pid_fichero "$PID_DAEMON" 2>/dev/null
            for p in $(proc_pids "megadaemon-core cockpit"); do
                matar_pid_barrido "$p" "megadaemon-core" 2>/dev/null
            done
            sleep 3
        fi
    fi
done
