# !/system/bin/sh
# ---------------------------------------------------------------------------
# SINGLE and INDEPENDENT CLOUDFLARED of the daemon (Magisk service.d)
#
# Why does this file exist (measured on 2026-11-21):
#
# * The *quick tunnel* **regenerates the hostname on each reboot** ⇒ yes
#     `cloudflared` es hijo del daemon, **reiniciar el daemon tumba el túnel
# And change the URL** ⇒ the sandbox becomes blind to the mobile.
#   * Había **DOS `cloudflared` peleando** (pids 1934 y 7358) ⇒ el que se
# edge won it was random ⇒ the URL changed by itself and no one knew which one
# It was the good one.
#
# What this script does (mobile boot, OUTSIDE daemon):
#   1. mata TODOS los `cloudflared` y deja **exactamente uno**, lanzado con
#      `setsid nohup` ⇒ **no es hijo** del daemon ni del supervisor ⇒
# restarting the daemon does **not** take down the tunnel;
#   2. lee la URL del log y la escribe en `state/tunnel.url`;
#   3. lanza `tunnel-watchdog.sh` (el que sondea y relanza cuando toca).
#
# Installation: /data/adb/service.d/98-cloudflared.sh (Magisk runs it)
# Variables:    CFT_TARGET (por defecto http://127.0.0.1:9090)
# MAX_LOAD (default 8: with the mobile saturated it DOES NOT relaunch)
# ---------------------------------------------------------------------------
# MEASURED (2026-11-27, movil SM-G998B): el tunel escribia su `tunnel.log` y su
# `tunnel.url` en `/data/local/tmp/megadaemon` (VOLATIL: se borra al
# reiniciar) mientras el one-liner los busca en `/data/adb/megadaemon/state`
# (PERSISTENTE) => el movil quedaba "sin URL de tunel" y el watchdog
# It restarted the tunnel every 60s for no reason.  Now the default prefix is
# the PERSISTENT, with the volatile as plan B.
if [ -z "${MEGADAEMON_PREFIX:-}" ]; then
    if [ -d /data/adb/megadaemon ] || [ -d /data/adb ]; then
        MEGADAEMON_PREFIX=/data/adb/megadaemon
    else
        MEGADAEMON_PREFIX=/data/local/tmp/megadaemon
    fi
fi
PREFIX="$MEGADAEMON_PREFIX"
LOG_DIR="$PREFIX"
# The tunnel CANNOT depend on Termux (it is an app: if the user closes it
# or reinstall it, the tunnel falls down and the cell phone is left without a public channel).
# Ver MEASURED el 2026-11-21.  Orden: prefijo propio -> copia migrada desde
# Termux -> Termux como ultimo recurso.
CF="${CF:-}"
if [ -z "$CF" ]; then
    for cand in "$PREFIX/cloudflared" \
                /data/local/tmp/megadaemon/cloudflared \
                /data/data/com.termux/files/usr/bin/cloudflared \
                /data/data/com.agy/files/usr/bin/cloudflared; do
        [ -x "$cand" ] && { CF="$cand"; break; }
    done
fi
# If it is only in Termux, it is copied to the prefix (root can read it).
if [ -n "$CF" ] && [ "$CF" != "$PREFIX/cloudflared" ] \
   && [ -x "$CF" ] && [ ! -x "$PREFIX/cloudflared" ]; then
    mkdir -p "$PREFIX" 2>/dev/null
    cp -f "$CF" "$PREFIX/cloudflared.new" 2>/dev/null \
        && chmod 755 "$PREFIX/cloudflared.new" 2>/dev/null \
        && mv -f "$PREFIX/cloudflared.new" "$PREFIX/cloudflared" 2>/dev/null \
        && CF="$PREFIX/cloudflared"
fi
[ -n "$CF" ] || CF=/data/data/com.termux/files/usr/bin/cloudflared
TARGET="${CFT_TARGET:-http://127.0.0.1:9090}"
URL_FILE="$LOG_DIR/tunnel.url"
# ⚠️ El daemon lee su estado de AQUÍ (cockpit_server::state_dir()) ⇒ la URL
# del túnel tiene que estar en el MISMO directorio o el `quick` del
# /channel.json is never populated (measured: the script wrote to the log_dir
# y el daemon leía en otro sitio ⇒ el `quick` salía vacío siempre).
# ⚠️ Este script lo ejecuta **Magisk** (service.d) => es HERMANO del
# supervisor, no hijo suyo => NO hereda su entorno => hay que leer el env
# aquí (sin `set -a`: la API key no se exporta a cloudflared ni al watchdog).
ENV_FILE="${MEGADAEMON_ENV:-$PREFIX/megadaemon.env}"
if [ -f "$ENV_FILE" ]; then
    . "$ENV_FILE" 2>/dev/null
fi
# Neither the key nor the session token travel to cloudflared/watchdog: this
# script does not need them (and a variable that was already exported in the
# environment maintains its export attribute when reassigning it).
unset MEGADAEMON_API_KEY MEGADAEMON_COCKPIT_TOKEN 2>/dev/null
# El valor por defecto es el del despliegue (`install-phone.sh`): en el móvil
# the state lives in /data/local/tmp/megadaemon/state.
STATE_DIR="${MEGADAEMON_STATE_DIR:-$PREFIX/state}"
STATE_URL_FILE="$STATE_DIR/tunnel.url"
# Channel Publisher (optional): Uploading the tunnel publishes the status
# so that the swarm knows the new URL without manual intervention.
PUBLISH="${MEGADAEMON_PUBLISH:-$PREFIX/channel-publish}"
TUNNEL_LOG="$LOG_DIR/tunnel.log"
# MEASURED (2026-12-07): the NATIVE tunnel watcher goes INSIDE the daemon
# (the guardian, mobile/keeper.rs).  This shell script remains as BACKUP
# legacy and the stack installs it with the suffix ".completo" (the same pattern as
# 99/97/98): that's why it's launched from there.
WATCHDOG="$LOG_DIR/tunnel-watchdog.sh.completo"
# MEASURED (2026-12-06, mobile SM-G998B): with MAX_LOAD=8 and load1=22 this
# script se negaba a relanzar el cloudflared ("movil SATURADO (load1=22 >= 8):
# "I don't recast cloudflared") JUST when the tunnel was dead (530 at
# 22:44Z) and the UNREACHABLE cell phone.  The mobile has 8 cores: 32 = 4 x 8.
MAX_LOAD="${MAX_LOAD:-32}"

# --- ficheros de PID y cerrojos -------------------------------------------
# MEASURED (2026-11-28, mobile): 98, the watchdog and the supervisor were relaunched
# the tunnel BETWEEN THEM (each relaunch changes the public hostname and leaves
# blinds the fleet) and also the guardian multiplied the entire stack (load
# 58).  Now the "does it already exist?" It responds with PID files + locks,
# que NO dependen de leer /proc/<pid>/cmdline.
PID_CLOUDFLARED="$PREFIX/cloudflared.pid"
PID_WATCHDOG="$PREFIX/watchdog.pid"
LOCK_CLOUDFLARED="$PREFIX/.lock-cloudflared"
LOCK_WATCHDOG="$PREFIX/.lock-watchdog"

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


mkdir -p "$LOG_DIR" 2>/dev/null

log() {
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] 98-cloudflared: $*" >> "$LOG_DIR/cloudflared.log"
}

# --- cloudflared pids (without depending on pidof) --------------------------
cf_pids() {
    ps -A -o PID,NAME 2>/dev/null | grep -i cloudflared | grep -v grep | awk '{print $1}'
}

# --- ¿el móvil está saturado? ---------------------------------------------
load1() {
    if [ -r /proc/loadavg ]; then
        set -- $(cat /proc/loadavg)
        echo "${1%%.*}"
    else
        echo 0
    fi
}

# --- leaves EXACTLY ONE cloudflared ---------------------------------------
reiniciar_cloudflared() {
    L=$(load1)
    if [ "$L" -ge "$MAX_LOAD" ] 2>/dev/null; then
        log "movil SATURADO (load1=$L >= $MAX_LOAD): no relanzo cloudflared"
        return 1
    fi
    # --- is there already a live cloudflared? (PID file: NOT cmdline) -------
    # Relanzar el tunel REGENERA el hostname publico => si ya hay uno vivo no
    # is touched (it is what leaves the fleet blind).
    pid_estado "$PID_CLOUDFLARED"; _cf_e=$?
    if [ "$_cf_e" = "0" ]; then
        log "ya hay un cloudflared vivo: no lo relanzo (el hostname se conserva)"
        return 0
    fi
    # --- the lock: if another actor is relaunching, nothing is done ------
    lock_toma "$LOCK_CLOUDFLARED"
    case $? in
        1) log "otro actor esta relanzando el tunel: no lo hago"; return 0 ;;
        2) log "no se puede saber si otro actor esta relanzando el tunel: no lo hago"; return 0 ;;
    esac
    # Inside the bolt: it is checked again (another may have relaunched
    # while we took the bolt).
    pid_estado "$PID_CLOUDFLARED"; _cf_e=$?
    if [ "$_cf_e" = "0" ]; then
        lock_suelta "$LOCK_CLOUDFLARED"
        log "otro actor relanzo el tunel: no lo hago"
        return 0
    fi
    for p in $(cf_pids); do
        log "matando cloudflared pid $p (dejamos solo uno)"
        kill -9 "$p" 2>/dev/null
    done
    sleep 1
    # setsid + nohup => proceso independiente del daemon y del supervisor.
    setsid nohup "$CF" tunnel --no-autoupdate --url "$TARGET" >> "$TUNNEL_LOG" 2>&1 &
    _cf_pid=$!
    sleep 1
    pid_escribe "$PID_CLOUDFLARED" "$_cf_pid" 2>/dev/null \
        || log "AVISO: no se pudo registrar el PID del cloudflared"
    lock_suelta "$LOCK_CLOUDFLARED"
    log "lanzado cloudflared -> $TARGET (load1=$L)"
    return 0
}

# MEASURED (2026-12-01): el regex cogia TAMBIEN "https://api.trycloudflare.com" (la API de Cloudflare, NO un tunel) => el daemon anunciaba a la flota una URL que no era el tunel.  El 99 ya lo filtra.
extraer_url() {
    grep -oE 'https://[a-z0-9-]+\.trycloudflare\.com' "$TUNNEL_LOG" 2>/dev/null | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1
}

# --- starts ----------------------------------------------------------------
reiniciar_cloudflared
i=0
while [ "$i" -lt 24 ]; do
    url=$(extraer_url)
    if [ -n "$url" ]; then
        echo "$url" > "$URL_FILE"
        # and in the state directory of the daemon (the one that reads the channel)
        mkdir -p "$STATE_DIR" 2>/dev/null
        if echo "$url" > "$STATE_URL_FILE" 2>/dev/null; then
            log "URL vigente: $url (también en $STATE_URL_FILE)"
        else
            log "URL vigente: $url (NO se pudo escribir $STATE_URL_FILE)"
        fi
        break
    fi
    sleep 5
    i=$((i + 1))
done

# --- publish the channel (so the swarm sees the new URL) -------------
# Best effort and in the background: the tunnel does NOT depend on this (also the
# mobile does not have PAT ⇒ it is published in a paste, not in the repo).
if [ -x "$PUBLISH" ] && [ -r "$STATE_URL_FILE" ]; then
    setsid nohup sh -c "'$PUBLISH' --state-dir '$STATE_DIR'" >>"$LOG_DIR/publish.log" 2>&1 &
    log "publicación del canal lanzada (paste; sin PAT no se publica en el repo)"
else
    log "sin publicador ($PUBLISH) o sin URL: no se publica (el /channel.json del daemon sigue siendo la vía principal)"
fi

# --- watchdog (sondeo + relanzado + publicación) ---------------------------
if [ -r "$WATCHDOG" ]; then
    # If there is already a watchdog alive, it is NOT relaunched: two watchdogs fight
    # through the tunnel (everyone repeats it and the hostname changes every 60 s).
    pid_estado "$PID_WATCHDOG"; _wd_e=$?
    if [ "$_wd_e" = "0" ]; then
        log "ya hay un watchdog vivo: no lo relanzo"
    else
        setsid nohup sh "$WATCHDOG" >> "$LOG_DIR/tunnel-watchdog.log" 2>&1 &
        log "watchdog lanzado"
    fi
else
    log "NO existe $WATCHDOG (copia deploy/tunnel-watchdog.sh al movil)"
fi

log "cloudflared pids: $(cf_pids | tr '\n' ' ')"
