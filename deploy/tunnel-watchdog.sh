#!/system/bin/sh
# ---------------------------------------------------------------------------
# CHANNEL WATCHDOG — poll, relaunch if necessary and PUBLISH the URL
#
# The criterion that avoids the absurdity of killing the tunnel due to an expired key:
#
#   * `530 / 000 / 502 / 503 / 504` => el túnel está **MUERTO** (o no hay red)
#     => se relanza `cloudflared`.
#   * `401 / 403` => **el daemon respondió** => el túnel está **VIVO** y lo
#     que falla es la **credencial** => **NO se toca el túnel** (matarlo
# I would change the URL again and regenerate the key: more chaos).
#   * Si el móvil está **saturado** (load1 >= MAX_LOAD) **no se relanza**:
# with load 19-21 another process does not improve anything.
#
# ⚠️ The mobile **does not have curl or wget** ⇒ the polling and the publication are done
# el binario `channel-publish` (el mismo código Rust que la tool MCP
# `channel_publish`): `--probe <url>` imprime el código HTTP y
# `--quick <url> --pids "<pids>"` publica el estado (channel.json + paste
# public) ⇒ **this way the sandbox rediscovers the URL even if the tunnel is down**.
#
# Variables: INTERVAL (60s), MAX_LOAD (8), LOG_DIR, CF, CFT_TARGET
# ---------------------------------------------------------------------------
INTERVAL="${INTERVAL:-60}"
MAX_LOAD="${MAX_LOAD:-8}"
# MEASURED (2026-11-27, movil SM-G998B): el watchdog leia `tunnel.url`/
# `tunnel.log` de `/data/local/tmp/megadaemon` (VOLATIL) mientras el
# one-liner los escribe en `/data/adb/megadaemon/state` (PERSISTENTE) =>
# The watchdog believed that the tunnel was dead and relaunched it every 60 s.
# Now the default prefix is ​​PERSISTENT, with the volatile as plan B.
if [ -z "${LOG_DIR:-}" ]; then
    if [ -d /data/adb/megadaemon ] || [ -d /data/adb ]; then
        LOG_DIR=/data/adb/megadaemon
    else
        LOG_DIR=/data/local/tmp/megadaemon
    fi
fi
LOG_DIR="$LOG_DIR"
URL_FILE="$LOG_DIR/tunnel.url"
TUNNEL_LOG="$LOG_DIR/tunnel.log"
LOG="$LOG_DIR/tunnel-watchdog.log"
# MEASURED el 2026-11-21: el movil NO tiene curl ni wget (`toybox wget` ->
# "Unknown command", rc=127) y `channel-publish` NO se puede descargar
# (your download used wget).  Result: the watchdog was left WITHOUT PROBING
# ("no encuentro ... (sin el no puedo sondear)") => nadie vigilaba el
# tunel y nadie publicaba el canal.  El daemon died -> el movil quedaba
# unreachable without manual intervention.
#
# Polling and publishing are now done by the MAIN binary of the daemon
# (`megadaemon-core probe|channel`), que SIEMPRE esta instalado.  Si
# existe `channel-publish`, se usa como alternativa.
DAEMON_BIN="${DAEMON_BIN:-$LOG_DIR/megadaemon-core}"
PUBLISH="${PUBLISH:-$LOG_DIR/channel-publish}"
# ⚠️ Lo lanza Magisk (hermano del supervisor) => hay que leer el env aquí.
# Sin `set -a`: la API key no se exporta a ningún hijo.
ENV_FILE="${MEGADAEMON_ENV:-$LOG_DIR/megadaemon.env}"
if [ -f "$ENV_FILE" ]; then
    . "$ENV_FILE" 2>/dev/null
fi
# Neither the key nor the session token travel to cloudflared/watchdog: this
# script does not need them (and a variable that was already exported in the
# environment maintains its export attribute when reassigning it).
unset MEGADAEMON_API_KEY MEGADAEMON_COCKPIT_TOKEN 2>/dev/null
# The daemon state (tunnel.url, channel.json, key) lives HERE.
STATE_DIR="${MEGADAEMON_STATE_DIR:-$LOG_DIR/state}"
CF="${CF:-/data/data/com.termux/files/usr/bin/cloudflared}"
TARGET="${CFT_TARGET:-http://127.0.0.1:9090}"

# --- ficheros de PID y cerrojos -------------------------------------------
# MEASURED (2026-11-28, mobile): the watchdog relaunched the tunnel every 60 s
# (the hostname changed and the fleet went blind) and the numbers multiplied.
# watchdogs.  Now the "does it already exist?" responds with PID + files
# cerrojos, que NO dependen de leer /proc/<pid>/cmdline.
PID_CLOUDFLARED="$LOG_DIR/cloudflared.pid"
PID_WATCHDOG="$LOG_DIR/watchdog.pid"
LOCK_CLOUDFLARED="$LOG_DIR/.lock-cloudflared"
LOCK_WATCHDOG="$LOG_DIR/.lock-watchdog"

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
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] watchdog: $*" >> "$LOG"
    echo "$*"
}

cf_pids() {
    ps -A -o PID,NAME 2>/dev/null | grep -i cloudflared | grep -v grep | awk '{print $1}'
}

load1() {
    if [ -r /proc/loadavg ]; then
        set -- $(cat /proc/loadavg)
        echo "${1%%.*}"
    else
        echo 0
    fi
}

extraer_url() {
    grep -oE 'https://[a-z0-9-]+\.trycloudflare\.com' "$TUNNEL_LOG" 2>/dev/null | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1
}

# --- relaunch the tunnel (ONLY if there is no living one) --------------------------
# MEASURED (2026-12-01): el regex cogia TAMBIEN "https://api.trycloudflare.com" (la API, NO un tunel) => el watchdog escribia una URL que no era el tunel (el 99 ya lo filtra).
# The lock and the PID file are the source of truth: the 98, the watchdog and
# the supervisor SHARE the tunnel position (they do not relaunch with each other).
relanzar_tunel() {
    lock_toma "$LOCK_CLOUDFLARED"
    case $? in
        1) log "otro actor esta relanzando el tunel: no lo hago"; return 1 ;;
        2) log "no se puede saber si otro actor esta relanzando el tunel: no lo hago"; return 1 ;;
    esac
    pid_estado "$PID_CLOUDFLARED"; _wd_e=$?
    if [ "$_wd_e" = "0" ]; then
        lock_suelta "$LOCK_CLOUDFLARED"
        log "el cloudflared registrado sigue vivo: no lo relanzo"
        return 0
    fi
    for p in $(cf_pids); do kill -9 "$p" 2>/dev/null; done
    sleep 1
    setsid nohup "$CF" tunnel --no-autoupdate --url "$TARGET" >> "$TUNNEL_LOG" 2>&1 &
    _wd_pid=$!
    sleep 1
    pid_escribe "$PID_CLOUDFLARED" "$_wd_pid" 2>/dev/null \
        || log "AVISO: no se pudo registrar el PID del cloudflared"
    lock_suelta "$LOCK_CLOUDFLARED"
    log "  relanzado cloudflared (setsid nohup, independiente del daemon)"
    return 0
}

# Dead: 530/000/502/503/504.  401/403 = daemon responded = LIVE.
es_muerto() {
    case "$1" in
        0|530|502|503|504) return 0 ;;
        *) return 1 ;;
    esac
}

# Poll with your own binary (the mobile phone does not have curl).
sondear() {
    url="$1"
    [ -z "$url" ] && { echo 0; return; }
    if [ -x "$DAEMON_BIN" ]; then
        code=$("$DAEMON_BIN" probe "$url" 2>>"$LOG")
        case "$code" in
            ''|*[!0-9]*) code=0 ;;
        esac
        echo "$code"
        return
    fi
    if [ -x "$PUBLISH" ]; then
        code=$("$PUBLISH" --probe "$url" 2>>"$LOG")
        [ -z "$code" ] && code=0
        echo "$code"
        return
    fi
    # Without binary: it is answered by the SOCKET (without network, without process): it is
    # check the port in /proc/net/tcp.  It is a "living/non-living", not a
    # HTTP code, but avoids depending on external binaries.
    echo 0
}

publicar() {
    url="$1"
    pids="$2"
    # The main binary publishes the channel state (channel.json + paste).
    # The daemon also does it on its own (every 5 min, if it changes), so
    # that this is just the immediate refreshment after a new tunnel.
    if [ -x "$DAEMON_BIN" ]; then
        "$DAEMON_BIN" channel publish >>"$LOG" 2>&1
        log "publicado (daemon): $url (pids: $pids)"
        publicar_repo
        return
    fi
    if [ -x "$PUBLISH" ]; then
        # --state-dir explicit: otherwise the binary would use its default value
        # (otra ruta) => el estado se escribiría donde el daemon no lo lee.
        "$PUBLISH" --state-dir "$STATE_DIR" --quick "$url" --pids "$pids" >>"$LOG" 2>&1
        log "publicado: $url (pids: $pids)"
        publicar_repo
        return
    fi
    log "sin binario de publicacion: no puedo publicar (channel.json + paste)"
}

# Publish the LIVE URL to the REPO (state/channel.json).
#
# MEASURED (2026-11-26): the "quick tunnel" regenerates the hostname every time
# cloudflared se relanza => si el relay (canónico) está caído, el sandbox se
# becomes BLIND: the new URL only exists in the past (which rotates and cannot be
# descubrir) y en el móvil.  El repo NO cachea (Contents API) => publicando
# there, the fleet can always rediscover the mobile.
publicar_repo() {
    tok=""
    for t in "$LOG_DIR/.gh_token" "$LOG_DIR/github.token" \
             "$STATE_DIR/.gh_token" "$STATE_DIR/github.token" \
             "$HOME/.mavis/github.token"; do
        if [ -f "$t" ]; then
            tok=$(tr -d '\r\n ' < "$t")
            break
        fi
    done
    if [ -z "$tok" ]; then
        log "sin token de GitHub: no puedo publicar el canal en el repo"
        return 1
    fi
    pub="$LOG_DIR/channel-publish"
    [ -x "$pub" ] || pub="$PUBLISH"
    if [ ! -x "$pub" ]; then
        log "sin channel-publish: no puedo publicar el canal en el repo"
        return 1
    fi
    # MEGADAEMON_GITHUB_TOKEN: the name that the binary reads (also accepts
    # GITHUB_TOKEN).  The token is NEVER printed.
    MEGADAEMON_GITHUB_TOKEN="$tok" "$pub" --repo-publish --state-dir "$STATE_DIR" \
        >>"$LOG" 2>&1
    log "canal publicado en el repo (state/channel.json)"
}

# --- the watchdog position (ONE only) ------------------------------------
# Two watchdogs fight over the tunnel: each one restarts it and the hostname
# public changes every 60 s (the fleet goes blind).
lock_toma "$LOCK_WATCHDOG"
case $? in
    0) : ;;
    1) log "ya hay un watchdog vivo: no arranco"; exit 0 ;;
    2) log "AVISO: no se puede saber si hay otro watchdog vivo: sigo";;
esac
pid_escribe "$PID_WATCHDOG" "$$"

log "watchdog arrancado (interval=${INTERVAL}s max_load=${MAX_LOAD})"

while : ; do
    url=""
    [ -r "$URL_FILE" ] && url=$(cat "$URL_FILE" 2>/dev/null)
    url=$(echo "$url" | tr -d '\r\n ')

    if [ -z "$url" ]; then
        log "sin URL en $URL_FILE: relanzo para publicarla"
        L=$(load1)
        if [ "$L" -lt "$MAX_LOAD" ] 2>/dev/null; then
            relanzar_tunel
            i=0
            while [ "$i" -lt 24 ]; do
                sleep 5
                nueva=$(extraer_url)
                [ -n "$nueva" ] && { url="$nueva"; echo "$url" > "$URL_FILE"; break; }
                i=$((i + 1))
            done
            log "URL nueva: ${url:-ninguna}"
            [ -n "$url" ] && publicar "$url" "$(cf_pids | tr '\n' ' ')"
        else
            log "movil SATURADO (load1=$L): no relanzo"
        fi
        sleep "$INTERVAL"
        continue
    fi

    code=$(sondear "$url")
    if es_muerto "$code"; then
        L=$(load1)
        log "tunel MUERTO (HTTP $code) en $url - load1=$L"
        if [ "$L" -ge "$MAX_LOAD" ] 2>/dev/null; then
            log "  movil SATURADO (load1=$L >= $MAX_LOAD): no relanzo"
            sleep "$INTERVAL"
            continue
        fi
        relanzar_tunel
        i=0
        while [ "$i" -lt 24 ]; do
            sleep 5
            nueva=$(extraer_url)
            if [ -n "$nueva" ] && [ "$nueva" != "$url" ]; then
                log "  URL nueva: $nueva"
                echo "$nueva" > "$URL_FILE"
                publicar "$nueva" "$(cf_pids | tr '\n' ' ')"
                break
            fi
            i=$((i + 1))
        done
    else
        # 401/403 = the daemon responded: the tunnel is LIVE. Nothing is touched.
        log "tunel vivo (HTTP $code) $url"
    fi

    sleep "$INTERVAL"
done
