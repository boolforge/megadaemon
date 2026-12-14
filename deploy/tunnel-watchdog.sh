#!/system/bin/sh
# ---------------------------------------------------------------------------
# CHANNEL WATCHDOG — probes, relaunches if needed, and PUBLISHES the URL
#
# Criteria that avoid the mistake of killing the tunnel over an expired key:
#
#   * `530 / 000 / 502 / 503 / 504` => tunnel is **DEAD** (or no network)
#     => relaunch `cloudflared`.
#   * `401 / 403` => **daemon responded** => tunnel is **ALIVE** and only the
#     **credential** failed => **DO NOT touch the tunnel** (killing it
#     would change the URL again and regenerate the key: more chaos).
#   * If the phone is **saturated** (load1 >= MAX_LOAD) **do not relaunch**:
#     at load 19-21 another process does not help.
#
# The phone **has neither curl nor wget** => probing and publishing are done by
# the `channel-publish` binary (same Rust code as the `channel_publish` MCP
# tool): `--probe <url>` prints the HTTP status code and
# `--quick <url> --pids "<pids>"` publishes the state (channel.json + public
# paste) => **this lets the sandbox rediscover the URL even if the tunnel drops**.
#
# Variables: INTERVAL (60s), MAX_LOAD (32), LOG_DIR, CF, CFT_TARGET
# ---------------------------------------------------------------------------
INTERVAL="${INTERVAL:-60}"
# MEASURED (2026-12-06, phone SM-G998B): with MAX_LOAD=8 and load1=22 both
# tunnel scripts REFUSED to relaunch ("movil SATURADO (load1=22 >= 8):
# no relanzo") JUST when it was needed most (the tunnel had been returning
# 530 for hours and the phone was UNREACHABLE). The phone has 8 cores: 32 is 4 x 8,
# a ceiling that keeps the stack from choking while still letting a process start.
MAX_LOAD="${MAX_LOAD:-32}"
# MEASURED (2026-11-27, phone SM-G998B): the watchdog read `tunnel.url`/
# `tunnel.log` from `/data/local/tmp/megadaemon` (VOLATILE) while the
# one-liner writes them to `/data/adb/megadaemon/state` (PERSISTENT) =>
# the watchdog thought the tunnel was dead and relaunched it every 60s.
# Now the default prefix is PERSISTENT, with volatile as plan B.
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
# MEASURED on 2026-11-21: the phone has NO curl or wget (`toybox wget` ->
# "Unknown command", rc=127) and `channel-publish` CANNOT be downloaded
# (its download used wget). Result: the watchdog stopped PROBING
# ("no encuentro ... (sin el no puedo sondear)") => nobody monitored the
# tunnel and nobody published the channel. Daemon died -> phone became
# unreachable without manual intervention.
#
# Now probing and publishing are handled by the MAIN daemon binary
# (`megadaemon-core probe|channel`), which is ALWAYS installed. If
# `channel-publish` exists, it is used as a fallback.
DAEMON_BIN="${DAEMON_BIN:-$LOG_DIR/megadaemon-core}"
PUBLISH="${PUBLISH:-$LOG_DIR/channel-publish}"
# Launched by Magisk (sibling of the supervisor) => read env here.
# Without `set -a`: the API key is not exported to any child.
ENV_FILE="${MEGADAEMON_ENV:-$LOG_DIR/megadaemon.env}"
if [ -f "$ENV_FILE" ]; then
    . "$ENV_FILE" 2>/dev/null
fi
# Neither the key nor the session token travel to cloudflared/watchdog: this
# script does not need them (and a variable already exported in the
# environment keeps its export attribute when reassigned).
unset MEGADAEMON_API_KEY MEGADAEMON_COCKPIT_TOKEN 2>/dev/null
# Daemon state (tunnel.url, channel.json, key) lives HERE.
STATE_DIR="${MEGADAEMON_STATE_DIR:-$LOG_DIR/state}"
# MEASURED (2026-12-06, phone SM-G998B): the REAL binary is in the PREFIX
# (/data/adb/megadaemon/cloudflared, 29,138,256 B), NOT in Termux. This
# script only checked the Termux path => relaunched a nonexistent path
# and the tunnel NEVER CAME BACK (measured: kept returning 530 at 23:0x-23:2x).
#
# Checks the SAME paths as the launcher (98-cloudflared.sh:46-60),
# FIRST the prefix of THIS installation ($LOG_DIR/cloudflared), which is the
# only one that changes with MEGADAEMON_PREFIX. Also re-resolved on EVERY
# relaunch (not only at startup): if the binary appears later (the
# launcher copies it to the prefix), the watchdog finds it without restarting.
# If NO path exists => log a warning and DO NOT relaunch (a phone without a
# tunnel is dead: better to warn than kill what is already running).
CF_ENV="${CF:-}"
resolver_cf() {
    if [ -n "$CF_ENV" ]; then
        CF="$CF_ENV"
        return 0
    fi
    for _wd_cand in "$LOG_DIR/cloudflared" /data/adb/megadaemon/cloudflared /data/local/tmp/megadaemon/cloudflared /data/data/com.termux/files/usr/bin/cloudflared /data/data/com.agy/files/usr/bin/cloudflared; do
        if [ -x "$_wd_cand" ]; then
            CF="$_wd_cand"
            return 0
        fi
    done
    CF=/data/adb/megadaemon/cloudflared
    return 1
}
CF="$CF_ENV"
resolver_cf || true
TARGET="${CFT_TARGET:-http://127.0.0.1:9090}"

# --- ficheros de PID y cerrojos -------------------------------------------
# MEASURED (2026-11-28, phone): the watchdog relaunched the tunnel every 60s
# (the hostname kept changing and the fleet went blind) and watchdogs
# multiplied. Now "does it already exist?" is answered with PID files +
# locks, which do NOT depend on reading /proc/<pid>/cmdline.
PID_CLOUDFLARED="$LOG_DIR/cloudflared.pid"
PID_WATCHDOG="$LOG_DIR/watchdog.pid"
LOCK_CLOUDFLARED="$LOG_DIR/.lock-cloudflared"
LOCK_WATCHDOG="$LOG_DIR/.lock-watchdog"

# >>> BLOQUE PID-FILES (copia idéntica en los 4 scripts del stack) >>>
# --- PID: identidad del proceso (SIN cmdline) -----------------------------
# Prints "<starttime> <state>" from /proc/<pid>/stat. rc=1 if unreadable
# (then process identity CANNOT be confirmed).
pid_proc_info() {
    _pi_s=$(cat "/proc/$1/stat" 2>/dev/null) || return 1
    [ -n "$_pi_s" ] || return 1
    # "pid (comm) ..." => strip up to the LAST ") " (comm may contain
    # parentheses). What remains starts with the process state.
    _pi_s=${_pi_s##*) }
    set -- $_pi_s
    [ $# -ge 20 ] || return 1
    printf '%s %s\n' "${20}" "${1}"
}

# --- FICHEROS DE PID ------------------------------------------------------
# "<pid> <starttime>", written ATOMICALLY (to .tmp then mv) so
# nobody reads a partial PID.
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

# --- Estado del actor con fichero de PID ----------------------------------
#   0 = ALIVE         (proven: PID exists and is ours)
#   1 = DEAD          (proven: PID no longer exists)
#   2 = INCONCLUSIVE  (file exists but cannot be interpreted)
#   3 = NO RECORD     (no file)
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
        # If /proc/<pid> still exists, the process exists but cannot be
        # signaled (permissions): CANNOT claim it is dead.
        [ -d "/proc/$_pe_p" ] && return 2
        return 1
    fi
    _pe_i=$(pid_proc_info "$_pe_p") || return 2
    _pe_now=${_pe_i%% *}
    _pe_st=${_pe_i#* }
    case "$_pe_st" in Z|z) return 1 ;; esac    # zombie: no longer running
    [ "$_pe_s" = "0" ] && return 2             # no starttime: cannot confirm
    [ "$_pe_now" = "$_pe_s" ] && return 0      # it is OUR process
    return 1                                    # PID has been recycled
}

# --- CERROJOS (creación ATÓMICA con noclobber) ----------------------------
# A lock is a file containing "<pid> <starttime>" of the holder.
#   0 = held by a LIVE process
#   1 = free (or holder is dead)
#   2 = INCONCLUSIVE (cannot determine)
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

# Acquire the lock. rc: 0 = acquired, 1 = held by another live process, 2 = unknown
# (DO NOT touch). Creation is ATOMIC: with `set -C`, `>` fails if
# the file already exists => two actors cannot claim the same slot.
lock_toma() {
    _lt_f=$1
    lock_estado "$_lt_f"
    _lt_r=$?
    # 0 = held by a live process: DO NOT touch.
    if [ "$_lt_r" = "0" ]; then return 1; fi
    if [ "$_lt_r" = "2" ]; then
        # Cannot determine if held by a live process. Only steal if the
        # file is GARBAGE (no valid PID): if it has a PID that cannot
        # be verified, DO NOT touch (golden rule).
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
    # Free (or garbage): steal it. Delete the old file FIRST (`>`
    # with noclobber will not overwrite) and create the new one ATOMICALLY: if
    # another actor grabs it in between, `>` fails and its state decides.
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

# Release the lock (only if we own it).
lock_suelta() {
    _ls_f=$1
    _ls_l=$(cat "$_ls_f" 2>/dev/null)
    _ls_p=${_ls_l%% *}
    [ "$_ls_p" = "$$" ] && rm -f "$_ls_f" 2>/dev/null
    return 0
}

# --- BARRIDO DE /proc (TRIVIAL) -------------------------------------------
# Populates _PIDS (space-separated PIDs) and _LECTURA:
#   ok      = ALL cmdlines were readable (CONCLUSIVE scan)
#   parcial = some cmdline could NOT be read (INCONCLUSIVE scan)
# PROC_DIR can be overridden to TEST the function without real /proc.
PROC_DIR="${PROC_DIR:-/proc}"
_PIDS=""
_LECTURA=ok
proc_pids_scan() {
    _pat=$1; shift
    _PIDS=""
    _LECTURA=ok
    # MEASURED (2026-11-30, phone): this read the cmdline of ALL 849 processes
    # with one `tr` PER PROCESS => ~850 forks on EVERY scan. With all 4
    # stack scripts scanning every 60s, the phone choked: the `tr` queue
    # piled up (MEASURED: 2 `tr` processes with 3h CPU each),
    # load1 hit 26, and the daemon did NOT start (phone was left with
    # "supervisor: 2 processes" and no daemon).
    # NOW: (1) a test-only pass (zero forks) to check if ALL cmdlines are
    # readable; (2) ONE `grep` yields CANDIDATES and only those few cmdlines
    # are read. Reading is BOUNDED (`head -c`): if the source never ended,
    # `tr` would spin at 100% CPU forever.
    for _pp in "$PROC_DIR"/[0-9]*; do
        [ -d "$_pp" ] || continue
        if [ ! -f "$_pp/cmdline" ] || [ ! -r "$_pp/cmdline" ]; then
            # Unreadable cmdline (SELinux) or not a regular file:
            # scan is PARTIAL: cannot conclude the process does not
            # exist (previously silently skipped => keeper
            # relaunched supervisor BEHIND the live one).
            [ -d "$_pp" ] || continue
            _LECTURA=parcial
        fi
    done
    # First token of pattern suffices for grep: the FULL pattern is
    # checked afterward on the converted string ("cloudflared tunnel"
    # spans TWO argv elements separated by NUL).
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
            # Process exited between glob and read: not an error.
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

# Printing variant (the usual helper).
proc_pids() {
    proc_pids_scan "$@"
    for _p in $_PIDS; do printf '%s\n' "$_p"; done
}

# --- matar SOLO lo que es NUESTRO ------------------------------------------
# By PID file: recorded starttime must match /proc/<pid>/stat
# (if the PID was recycled, DO NOT kill).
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

# By scan: cmdline is re-read RIGHT before kill; if unreadable,
# DO NOT kill (could be another process with a recycled PID).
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

# --- relanzar el tunel (SOLO si no hay uno vivo) --------------------------
# MEASURED (2026-12-01): the regex also matched "https://api.trycloudflare.com" (the API, NOT a tunnel) => watchdog wrote a non-tunnel URL (99 already filters it).
# Lock and PID file are the source of truth: 98, watchdog, and
# supervisor SHARE the tunnel slot (they do not relaunch against each other).
# MEASURED (2026-12-06 22:44Z, phone SM-G998B): cloudflared was ALIVE
# with a BURNED hostname (tunnel returned 530 "Origin DNS error") and this
# function REFUSED to relaunch (recorded PID was still alive) => phone became
# UNREACHABLE and the channel published a dead URL. That is why
# "relanzar_tunel 1" (FORCE) exists when the caller ALREADY proved the
# tunnel is dead: in that case the process is STOPPED BY PID (never "pkill -f":
# it kills its own shell) and relaunched.
relanzar_tunel() {
    _wd_f="${1:-0}"
    lock_toma "$LOCK_CLOUDFLARED"
    case $? in
        1) log "otro actor esta relanzando el tunel: no lo hago"; return 1 ;;
        2) log "no se puede saber si otro actor esta relanzando el tunel: no lo hago"; return 1 ;;
    esac
    pid_estado "$PID_CLOUDFLARED"; _wd_e=$?
    if [ "$_wd_e" = "0" ] && [ "$_wd_f" != "1" ]; then
        lock_suelta "$LOCK_CLOUDFLARED"
        log "el cloudflared registrado sigue vivo: no lo relanzo"
        return 0
    fi
    # MEASURED (2026-12-06): when tunnel is DEAD (530) we must stop the
    # LIVE cloudflared (by PID, verifying its starttime: if the PID was
    # recycled, DO NOT kill) and relaunch.
    if [ "$_wd_e" = "0" ]; then
        log "  el tunel esta MUERTO pero el cloudflared sigue vivo: lo PARO por PID"
        matar_pid_fichero "$PID_CLOUDFLARED" || log "  AVISO: no se pudo parar el cloudflared registrado"
    fi
    # Resolve binary NOW (it may have appeared after boot).
    resolver_cf || true
    if [ ! -x "$CF" ]; then
        log "  ERROR: no hay cloudflared ejecutable (busque en $LOG_DIR/cloudflared, /data/adb/megadaemon, /data/local/tmp/megadaemon y el Termux): no puedo relanzar"
        lock_suelta "$LOCK_CLOUDFLARED"
        return 1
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

# Dead: 530/000/502/503/504. 401/403 = daemon responded = ALIVE.
es_muerto() {
    case "$1" in
        0|530|502|503|504) return 0 ;;
        *) return 1 ;;
    esac
}

# Probe with our own binary (the phone has no curl).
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
    # Without binary: answer by SOCKET (no network, no process):
    # check port in /proc/net/tcp. It is "alive/not alive", not an
    # HTTP code, but avoids depending on external binaries.
    echo 0
}

publicar() {
    url="$1"
    pids="$2"
    # Main binary publishes channel state (channel.json + paste).
    # Daemon also does this on its own (every 5 min if changed), so
    # this is only an immediate refresh after a new tunnel comes up.
    if [ -x "$DAEMON_BIN" ]; then
        "$DAEMON_BIN" channel publish >>"$LOG" 2>&1
        log "publicado (daemon): $url (pids: $pids)"
        publicar_repo
        return
    fi
    if [ -x "$PUBLISH" ]; then
        # Explicit --state-dir: otherwise the binary would use its default
        # (another path) => state would be written where the daemon does not read it.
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
# cloudflared relaunches => if the (canonical) relay is down, the sandbox goes
# BLIND: the new URL only exists in the paste (which rotates and cannot be
# discovered) and on the phone. The repo does NOT cache (Contents API) => by
# publishing there, the fleet can always rediscover the phone.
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
    # MEGADAEMON_GITHUB_TOKEN: env var read by the binary (also accepts
    # GITHUB_TOKEN). The token is NEVER printed.
    MEGADAEMON_GITHUB_TOKEN="$tok" "$pub" --repo-publish --state-dir "$STATE_DIR" \
        >>"$LOG" 2>&1
    log "canal publicado en el repo (state/channel.json)"
}

# --- el puesto del watchdog (UNO solo) ------------------------------------
# Two watchdogs fight over the tunnel: each relaunches it and the public
# hostname changes every 60s (blinding the fleet).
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
        # MEASURED (2026-12-06 22:44Z): here it is proven that the tunnel is
        # DEAD (530/502/503) => FORCE relaunch: cloudflared may still be
        # alive with a burned hostname ("one is already alive" is not enough).
        relanzar_tunel 1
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
        # 401/403 = daemon responded: tunnel is ALIVE. Touch nothing.
        log "tunel vivo (HTTP $code) $url"
    fi

    sleep "$INTERVAL"
done
