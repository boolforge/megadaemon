#!/system/bin/sh
# 97-megadaemon-keeper.sh — GUARDIÁN del supervisor (Magisk service.d)
#
# Se instala en: /data/adb/service.d/97-megadaemon-keeper.sh (chmod 755)
#
# WHY IT EXISTS (measured on 2026-11-23 on the user's Samsung):
# The supervisor (99-megadaemon.sh) is the only thing that relaunches the daemon if
# this one dies.  If the ALSO supervisor dies, the mobile is left without a daemon
# And without a supervisor: the Cloudflare tunnel is still alive (held by another
# service.d script) but it responds 502 forever, and there is no one
# reinstall anything.  MEASURED: 1644 daemon restarts due to false positive
# of the watchdog, and then the supervisor died without leaving ANYONE to
#   resucitara => móvil inalcanzable hasta un reinicio manual.
#
# This script is the watchdog's watchdog: every 60s it checks that the
#   supervisor siga vivo y, si no, lo relanza.  Es un script hermano de
# service.d (not a child of the supervisor), so it does not inherit its environment or
#   muere con él.
#
# MEASURED (2026-11-28, Samsung+Magisk mobile): THIS GUARDIAN WAS THE ONE WHO
# I MULTIPLIED THE MOBILE.  I decided if the supervisor lived by READING the cmdline:
#       [ -r "$_pp/cmdline" ] || continue        <-- FALSO NEGATIVO
# With SELinux the cmdline of a process from another domain/UID CANNOT be
#   leer => el proceso se descartaba en silencio => el guardián creía que el
# supervisor was DEAD and was relaunched BEHIND the one who was already alive.
#   Cascada: N supervisores => N cloudflared + N daemons + N watchdogs =>
#   load1=58 => "movil SATURADO (load1=58 >= 8): no relanzo" y "tunel MUERTO
# (HTTP 0)". MEASURED in BOTH executions of the one-liner: supervisor=4
#   watchdog=4 cloudflared=5, daemons=6 y load1=58 (idéntico en las dos).
#
# NOW the check does NOT depend on the cmdline: it uses the PID FILE of the
# supervisor and his LOCK (PID-FILES BLOCK below) and, when necessary
#   mirar /proc, el barrido es TRIVIAL ("no se pudo leer" NO es "no existe").
#
# REGLAS:
#   * NO reinicia el daemon directamente: de eso se encarga el supervisor.
# * Wait for the system to settle (boot) before acting.
# * It is idempotent: if there is already a supervisor, it does nothing.
# * If the check is INCONCLUSIVE, DO NOT repeat ANYTHING (golden rule:
#     es preferible quedarse sin supervisor a tener seis).
# * Writes to /sdcard/megadaemon.log (same log as the supervisor).
#
# IF A FORCE RESTART NEEDS TO BE FORCED (by hand): the supervisor's position is
# guarda en $PREFIX/.lock-supervisor y su PID en $PREFIX/supervisor.pid.
# With the supervisor alive but STUCK, a new one does not start (there can be no
# two): the two files are deleted and the supervisor is launched by hand.

LOG="${MEGADAEMON_LOG:-/sdcard/megadaemon.log}"
SUPERVISOR="${MEGADAEMON_SUPERVISOR:-/data/adb/service.d/99-megadaemon.sh}"
# MEASURED (2026-11-23): ruta PERSISTENTE (la vieja, /data/local/tmp, es
# volatile and restarting the phone took away the binary).
PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
# Configurable times (to be able to TEST the script without waiting minutes).
START_WAIT="${KEEPER_START_WAIT:-90}"
INTERVAL="${KEEPER_INTERVAL:-60}"
RETRY_WAIT="${KEEPER_RETRY_WAIT:-20}"
# Ficheros de PID y cerrojos (prefijo PERSISTENTE).
PID_SUPERVISOR="$PREFIX/supervisor.pid"
PID_KEEPER="$PREFIX/keeper.pid"
LOCK_KEEPER="$PREFIX/.lock-keeper"
LOCK_SUPERVISOR="$PREFIX/.lock-supervisor"

log() {
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] keeper: $*" >> "$LOG" 2>/dev/null
}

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


# --- is the supervisor alive? (THREE states) ---------------------------
#   0 = VIVO   1 = MUERTO   2 = INCONCLUYENTE
supervisor_estado() {
    # The signals WITHOUT cmdline command: the lock (who has the position) and
    # the PID file (pid + starttime).
    lock_estado "$LOCK_SUPERVISOR"; _se_l=$?
    pid_estado "$PID_SUPERVISOR"; _se_p=$?
    [ "$_se_l" = "0" ] && return 0
    [ "$_se_p" = "0" ] && return 0
    # El cerrojo libre Y el PID registrado ya no existe => muerto (prueba
    # without cmdline: every supervisor takes the lock on boot).
    if [ "$_se_l" = "1" ] && [ "$_se_p" = "1" ]; then
        return 1
    fi
    # Without clear evidence: decide the sweep, and ONLY if it is CONCLUSIVE.
    proc_pids_scan "service.d/99-megadaemon.sh"
    if [ -n "$_PIDS" ]; then
        set -- $_PIDS
        pid_escribe "$PID_SUPERVISOR" "$1" 2>/dev/null
        return 0
    fi
    [ "$_LECTURA" = "ok" ] && return 1
    return 2
}

# --- the LEFTOVER supervisors (never the other way around) --------------------------
# If the sweep is CONCLUSIVE and there is more than one supervisor, the
# canonical (the one in the PID file; if not, the oldest) and the
# others.  Before each kill the cmdline is reread: if it can no longer be read, NO
# is killed (the PID could already be another process).
matar_duplicados() {
    proc_pids_scan "service.d/99-megadaemon.sh"
    [ "$_LECTURA" = "ok" ] || return 0
    [ -n "$_PIDS" ] || return 0
    # Who stays: the one who has the POSITION (the lock), if not the one in charge.
    # PID file, if not the oldest.  They NEVER all kill each other.
    _md_lk=$(cat "$LOCK_SUPERVISOR" 2>/dev/null)
    _md_keep=${_md_lk%% *}
    _md_found=0
    for _md_p in $_PIDS; do
        [ "$_md_p" = "$_md_keep" ] && _md_found=1
    done
    if [ "$_md_found" != "1" ]; then
        _md_l=$(cat "$PID_SUPERVISOR" 2>/dev/null)
        _md_keep=${_md_l%% *}
        for _md_p in $_PIDS; do
            [ "$_md_p" = "$_md_keep" ] && _md_found=1
        done
    fi
    if [ "$_md_found" != "1" ]; then
        set -- $_PIDS
        _md_keep=$1
    fi
    for _md_p in $_PIDS; do
        [ "$_md_p" = "$_md_keep" ] && continue
        if matar_pid_barrido "$_md_p" "service.d/99-megadaemon.sh"; then
            log "supervisor duplicado PID $_md_p eliminado (se queda el canónico)"
        fi
    done
    return 0
}

# --- the position of the keeper (ONE only) --------------------------------------
mkdir -p "$PREFIX" 2>/dev/null
lock_toma "$LOCK_KEEPER"
case $? in
    0) : ;;
    1) log "ya hay un keeper vivo: no arranco"; exit 0 ;;
    2) log "AVISO: no se puede saber si hay otro keeper vivo: sigo (el puesto del supervisor es el que cuenta)";;
esac
pid_escribe "$PID_KEEPER" "$$"

# On boot, Magisk launches ALL service.d scripts at once: give
# room for the supervisor to settle in and the system to settle.
sleep "$START_WAIT"

while true; do
    sleep "$INTERVAL"
    supervisor_estado
    _ke=$?
    case "$_ke" in
        0)
            # The supervisor lives: NOTHING is relaunched.  If the sweep is
            # conclusive and there is more than one, the leftovers are killed.
            matar_duplicados
            ;;
        1)
            log "el supervisor no esta vivo: lo relanzo"
            if [ -x "$SUPERVISOR" ]; then
                setsid nohup sh "$SUPERVISOR" >/dev/null 2>&1 &
                sleep "$RETRY_WAIT"
                supervisor_estado
                _kr=$?
                if [ "$_kr" = "0" ]; then
                    log "supervisor relanzado"
                elif [ "$_kr" = "2" ]; then
                    log "AVISO: el supervisor se lanzo pero no se puede comprobar si vive"
                else
                    log "AVISO: el supervisor no arranco"
                fi
            else
                log "ERROR: no existe $SUPERVISOR (no se puede relanzar)"
            fi
            ;;
        2)
            # REGLA DE ORO: comprobación INCONCLUYENTE (no se pudo leer el
            # cmdline de un proceso que podría ser el supervisor) => NO se
            # relaunches NOTHING.  We prefer to be left without a supervisor than to have
            # seis: un falso positivo se cura solo, un falso negativo
            # multiplica.
            log "no se puede comprobar si el supervisor vive (cmdline ilegible): NO relanzo"
            ;;
    esac
done
