#!/system/bin/sh
# recuperar-en-movil.sh -- PHONE RECOVERY, RUN ON THE PHONE.
#
# WHY IT EXISTS (measured on 2026-11-25):
# The phone was on (Antigravity opened, with a 404 from the backend) but
# the daemon did NOT run: the Drive board had ONE letter, dated 11-23-2026
# 10:22 (heartbeat of the `samsung` node), and the Cloudflare tunnel had
# expired (NXDOMAIN).  That is to say: the cell phone does not repair itself.
#
# From the sandbox there is no ADB or tunnel, so recovery has to
# can be done **from your mobile phone**, without a PC.
#
# WHAT IT DOES (all idempotent, nothing destructive outside of the prefix):
#   1. Diagnostics: daemon? tunnel? binary? state?
#   2. Relanza el daemon (cockpit 3000, gateway 9090).
# 3. Relaunch the Cloudflare tunnel and WAIT for the URL to respond.
# 4. Publish/verify the URL and display the NDJSON of the shim (to see what
#      rutas pide Antigravity).
# 5. Leave the state at `$PREFIX/state/` for the Web UI to see.
#
# USAGE (from Termux or any rooted shell):
#   su -mm -c 'sh /data/local/tmp/recuperar-en-movil.sh'
#   su -mm -c 'sh /data/local/tmp/recuperar-en-movil.sh --diagnostico'
#
# MEASURED 2026-11-25: `sudo` on Android is NOT root; for one-shot root, use `su -mm -c`.

PREFIX=/data/adb/megadaemon
STATE="$PREFIX/state"
BIN="$PREFIX/megadaemon-core"
ENV_FILE="$PREFIX/megadaemon.env"
LOG=/sdcard/megadaemon.log

# MEASURED (2026-11-25, phone): the daemon does NOT serve on 3000. The supervisor
# (deploy/99-megadaemon.sh) starts it with "cockpit $PORT", and its default
# PORT is **9090** (configurable via MEGADAEMON_COCKPIT_PORT in
# megadaemon.env).  With 3000 the script started a daemon that no one
# listened and declared a live cockpit dead => false negative.
PORT=9090
if [ -f "$ENV_FILE" ]; then
    p=$(sed -n 's/^MEGADAEMON_COCKPIT_PORT=//p' "$ENV_FILE" 2>/dev/null | head -1 | tr -d '\r"')
    case "$p" in
        ''|*[!0-9]*) ;;
        *) PORT="$p";;
    esac
fi
GW="$PORT"

log() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] recuperar: $*" >> "$LOG" 2>/dev/null; echo "$*"; }

daemon_vivo() {
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        c=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null)
        case "$c" in *megadaemon-core*) echo "$p"; return 0;; esac
    done
    return 1
}

health() {
    # MEASURED: /health responds without credential; 401/403 also means alive.
    #
    # MEASURED (2026-11-25, 23:25, phone): this check used
    # `toybox wget`, which **DOES NOT EXIST** on this phone ("toybox: Unknown
    # command wget"). Since `toybox` errored, `health()` ALWAYS
    # failed => script printed "live daemon not responding" and "AVISO:
    # the cockpit did not respond after 50 s" with the SANO daemon (measured:
    # uptime 25439 s and /health status ok).  That's why he didn't trust anything.
    # Now uses `descargar()`, which tries real curl and wget.
    descargar "http://127.0.0.1:$PORT/health" "$STATE/health-probe.bin" 6 >/dev/null 2>&1
}

diagnostico() {
    echo "== daemon"
    if d=$(daemon_vivo); then echo "  vivo: $d ($(tr '\0' ' ' < "$d/cmdline"))"; else echo "  NO CORRE"; fi
    echo "== binario"
    if [ -x "$BIN" ]; then echo "  $BIN ($(stat -c %s "$BIN") B, sha16 $(sha256sum "$BIN" 2>/dev/null | cut -c1-16))"; else echo "  FALTA $BIN"; fi
    echo "== previous"
    if [ -f "$BIN.prev" ]; then
        echo "  hay .prev (sha16 $(sha256sum "$BIN.prev" 2>/dev/null | cut -c1-16))"
    else
        echo "  no hay .prev"
    fi
    echo "== tunel"
    [ -f "$PREFIX/tunnel.url" ] && echo "  url: $(cat "$PREFIX/tunnel.url")" || echo "  sin tunnel.url"
    echo "== estado"
    [ -f /sdcard/megadaemon.state ] && cat /sdcard/megadaemon.state
    echo "== ultimas lineas del log"
    [ -f "$LOG" ] && tail -n 15 "$LOG"
    echo "== shim (ultimas rutas pedidas)"
    if [ -f "$STATE/agyshim.ndjson" ]; then
        tail -n 12 "$STATE/agyshim.ndjson" | cut -c1-300
    else
        echo "  no hay $STATE/agyshim.ndjson"
    fi
}

if [ "$1" = "--diagnostico" ]; then
    diagnostico
    exit 0
fi

mkdir -p "$STATE" 2>/dev/null
log "=== recuperacion manual"

# 0) BINARY: if it is missing, or if its SHA-256 is not the one in the release, it is
# downloads, VERIFIES and installs (with a copy of the previous .prev).
#
# MEASURED 2026-11-25: the mobile binary was from 2026-11-23 (d7d72f1)
# and your `update`_was looking for the binary in the old VOLATIL path => it was not
# never updated.  That's why here it is done by hand, with verification.
#
# Download with the available tools: `curl` (Termux) or `wget`
#    (toybox). With `toybox wget` the exit code is 0.
REPO_RELEASE=https://github.com/boolforge/megadaemon/releases/latest/download
ASSET=megadaemon-core-android-arm64

descargar() {
    # $1 = url, $2 = dest, $3 = timeout in seconds (default 600)
    tmo="${3:-600}"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --max-time "$tmo" -o "$2" "$1" && return 0
    fi
    if command -v wget >/dev/null 2>&1; then
        wget -q -T "$tmo" -O "$2" "$1" && return 0
    fi
    toybox wget -q -O "$2" "$1" 2>/dev/null && return 0
    return 1
}

sha256_de() { sha256sum "$1" 2>/dev/null | cut -d' ' -f1; }

instalar_nuevo() {
    echo "== binario: comprobando release"
    if ! descargar "$REPO_RELEASE/$ASSET.sha256" "$STATE/asset.sha256"; then
        log "AVISO: no se pudo descargar el .sha256 (sin red?): se usa el binario actual"
        return 1
    fi
    esperado=$(cut -d' ' -f1 < "$STATE/asset.sha256" 2>/dev/null | tr -d '\r\n')
    case "$esperado" in
        [0-9a-f][0-9a-f]*) ;;
        *) log "AVISO: el .sha256 no es valido ('$esperado'): no se toca el binario"; return 1;;
    esac
    actual=""
    [ -f "$BIN" ] && actual=$(sha256_de "$BIN")
    if [ "$actual" = "$esperado" ]; then
        echo "  el binario ya es el de la release ($esperado)"
        return 0
    fi
    echo "  descargando el binario de la release (sha256 $esperado)..."
    if ! descargar "$REPO_RELEASE/$ASSET" "$STATE/megadaemon-core.new"; then
        log "ERROR: no se pudo descargar el binario: no se toca el actual"
        return 1
    fi
    got=$(sha256_de "$STATE/megadaemon-core.new")
    if [ "$got" != "$esperado" ]; then
        log "ERROR: SHA-256 no coincide (esperado $esperado, obtenido $got): no se instala"
        rm -f "$STATE/megadaemon-core.new"
        return 1
    fi
    [ -f "$BIN" ] && cp -f "$BIN" "$BIN.prev"
    chmod 755 "$STATE/megadaemon-core.new"
    mv -f "$STATE/megadaemon-core.new" "$BIN"
    echo "  instalado (sha256 verificado)"
    return 0
}

instalar_nuevo

# 0) SUPERVISOR: updating it is part of recovery.
#
#    MEASURED (2026-11-25, phone, supervisor log):
#      "ERROR: no existe /data/local/tmp/megadaemon/megadaemon-core (y no hay
#       despliegue en curso)"
#    The supervisor INSTALLED on the phone was an OLD version whose PREFIX
# was the VOLATILE path (/data/local/tmp/megadaemon); the canonical binary
#    lives in /data/adb/megadaemon => supervisor could not find it and COULD
#    NOT relaunch the daemon => phone was left without daemon (UI and
#    gateway down) in a restart loop.
#    Also, the supervisor started the daemon on 9090 while this script
#    started it on 3000 => two daemons competing on different ports
#    and the supervisor killing the one on 3000 for not
#    responder /health".
#
#    Fix: this script installs the CURRENT supervisor (and keeper) from
#    the repo, resets the stack, and lets the supervisor be the ONLY one
#    starting the daemon on the real port.
SERVICED=/data/adb/service.d
SUPERVISOR_NUEVO="$STATE/99-megadaemon.sh"
KEEPER_NUEVO="$STATE/97-megadaemon-keeper.sh"
REPO_RAW=https://raw.githubusercontent.com/boolforge/megadaemon
REF="${MEGADAEMON_REF:-main}"

actualizar_supervisor() {
    echo "== supervisor: comprobando version"
    mkdir -p "$STATE" 2>/dev/null
    if ! descargar "$REPO_RAW/$REF/deploy/99-megadaemon.sh" "$SUPERVISOR_NUEVO"; then
        log "AVISO: no se pudo descargar el supervisor (sin red?): se deja el que hay"
        return 1
    fi
    # The new supervisor MUST point to the persistent prefix.
    if ! grep -q '^PREFIX=/data/adb/megadaemon' "$SUPERVISOR_NUEVO"; then
        log "AVISO: el supervisor descargado no usa el prefijo persistente: no se instala"
        return 1
    fi
    if [ -f "$SERVICED/99-megadaemon.sh" ] && cmp -s "$SUPERVISOR_NUEVO" "$SERVICED/99-megadaemon.sh"; then
        echo "  el supervisor ya es el actual"
    else
        mkdir -p "$SERVICED" 2>/dev/null
        # MEASURED (2026-11-28, mobile): the backup CANNOT be left
        # inside `service.d/`: Magisk executes EVERYTHING executable in that
        # directory => `.bak` was a SECOND supervisor (measured:
        # `99-megadaemon.sh.bak-50k` alongside canonical) => two supervisors
        # fighting over the daemon and relaunching `mcp-legacy` in a loop.
        # Backup goes to STATE (outside `service.d`) and old backups from
        # earlier installs are cleaned up.
        [ -f "$SERVICED/99-megadaemon.sh" ] && cp -f "$SERVICED/99-megadaemon.sh" "$STATE/99-megadaemon.sh.bak"
        rm -f "$SERVICED"/99-megadaemon.sh.bak* 2>/dev/null
        cp -f "$SUPERVISOR_NUEVO" "$SERVICED/99-megadaemon.sh" && chmod 755 "$SERVICED/99-megadaemon.sh"
        log "supervisor actualizado en $SERVICED/99-megadaemon.sh (copia .bak en el estado)"
        echo "  supervisor actualizado"
    fi
    # Keeper too (watches the supervisor: without it, the phone loses the
    # supervisor after a reboot).
    if descargar "$REPO_RAW/$REF/deploy/97-megadaemon-keeper.sh" "$KEEPER_NUEVO"; then
        mkdir -p "$SERVICED" 2>/dev/null
        cp -f "$KEEPER_NUEVO" "$SERVICED/97-megadaemon-keeper.sh" 2>/dev/null && \
            chmod 755 "$SERVICED/97-megadaemon-keeper.sh" 2>/dev/null
        echo "  keeper actualizado"
    fi
    return 0
}
actualizar_supervisor

# 0.b) Restart the stack: the old supervisor must be killed so that
# load the new one (Magisk only launches them when starting the phone).
supervisor_vivo() {
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        c=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null)
        case "$c" in *99-megadaemon.sh*) echo "$p"; return 0;; esac
    done
    return 1
}
# MEASURED (2026-11-25, phone): THERE WERE TWO LIVE SUPERVISORS
#   4808 sh /data/adb/service.d/99-megadaemon.sh
#   4823 sh /data/adb/service.d/99-megadaemon.sh.bak-50k
# With two, one restarts the daemon while the other kills it => loop
# restarts ("daemon does not respond to /health or /api/power (fail 3/3)").
# ALL are killed (the pkill -f pattern is substring: it also takes the
# .bak-50k) and the keeper relaunches the canonical one.
pkill -9 -f 'service.d/99-megadaemo[n].sh' 2>/dev/null
sleep 2
supervisores_vivos() {
    n=0
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        c=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null)
        case "$c" in *99-megadaemon.sh*) n=$((n + 1));; esac
    done
    echo "$n"
}
log "supervisores tras la limpieza: $(supervisores_vivos) (0 = el keeper lo relanza)"

# 1) Daemon: you have to REALLY kill him and wait for the port to be free.
#
# MEASURED (2026-11-25, mobile): with a simple "kill + 2 s" the NEW daemon
#    started and failed with "Failed to bind Rust Cockpit on 0.0.0.0:3000:
#    Address already in use" => the OLD daemon kept serving the UI (the
# V1, without the Antigravity view) and the user believed that the UI had
# "lost things."  The supervisor already did it right (SIGKILL + wait for
# make /proc/net/tcp stop showing the port in LISTEN); here it is copied
#    esa tecnica.
# MEASURED (2026-11-25, phone): script KILLED the healthy daemon and then
# I started another one by hand => the new one failed with "Failed to bind Rust
# Cockpit on 0.0.0.0:9090: Address already in use" (supervisor had
# relaunched theirs) and the mobile was left without a daemon in 9090.
#
# Now: if the running daemon ALREADY USES the new binary, it is not touched.  HE
# check with /proc/<pid>/exe (if the file was replaced, the symlink
# shows as "(deleted)" => process runs the OLD binary => must
# reiniciarlo).
daemon_usa_binario_nuevo() {
    d=$1
    exe=$(readlink "/proc/$(basename "$d")/exe" 2>/dev/null)
    case "$exe" in
        *"(deleted)") return 1;;   # running old binary
        "$BIN") return 0;;          # running on-disk (new) binary
        "") return 0;;              # cannot tell: leave untouched
        *) return 0;;
    esac
}
# Epoch (seconds) when process `pid` started.
#
# `starttime` from /proc/<pid>/stat (field 22) are jiffies from boot;
# with `btime` from /proc/stat and HZ=100 gives epoch. SAME criterion
# What does the daemon use to know if the language server has the binary?
# old.
arranque_epoch() {
    pid="$1"
    st=$(cat "/proc/$pid/stat" 2>/dev/null) || return 1
    # The process name is enclosed in parentheses and may contain spaces:
    # It starts with the LAST ")".
    rest=${st##*) }
    # shellcheck disable=SC2086
    set -- $rest
    starttime=${20}
    btime=$(awk '/^btime /{print $2; exit}' /proc/stat 2>/dev/null)
    [ -n "$starttime" ] && [ -n "$btime" ] || return 1
    echo $(( btime + starttime / 100 ))
}

# Does the daemon run the binary that is on disk?
#
# MEASURED (2026-11-25, 23:19, phone): `readlink /proc/<pid>/exe` does NOT mark
# "(deleted)" when the binary is REPLACED overwriting the file
# on site (same inode): process continues executing OLD code
# in memory while the symlink points to the new binary.  The script
# thought the daemon was up to date and did NOT restart it => phone stayed
# 7 HOURS with the old binary (measured: uptime 25439 s, and the shim was still
# resolving `/v1internal/` locally, which is exactly what broke
# language server startup and login).
#
# THE RELIABLE CRITERION: if the binary on disk is NEWER than the process,
# process runs the old code => must restart it.
daemon_usa_binario_nuevo() {
    d="$1"
    pid=$(basename "$d")
    exe=$(readlink "/proc/$pid/exe" 2>/dev/null)
    case "$exe" in
        *"(deleted)") return 1;;   # running old binary
        "$BIN") ;;
        "") return 0;;             # cannot tell: leave untouched
        *) return 0;;
    esac
    mtime=$(stat -c %Y "$BIN" 2>/dev/null)
    arr=$(arranque_epoch "$pid")
    [ -n "$mtime" ] && [ -n "$arr" ] || return 0
    if [ "$mtime" -gt "$arr" ]; then
        log "el binario en disco (mtime $mtime) es mas nuevo que el arranque del daemon ($arr): corre el codigo VIEJO"
        return 1
    fi
    return 0
}

REINICIAR_DAEMON=1
if d=$(daemon_vivo); then
    if daemon_usa_binario_nuevo "$d"; then
        REINICIAR_DAEMON=0
        log "el daemon ($d) ya usa el binario actual: NO lo toco"
    else
        log "el daemon ($d) corre el binario VIEJO: lo reinicio"
        kill -9 $(echo "$d" | tr '\n' ' ') 2>/dev/null
    fi
fi
puerto_libre() {
    hp=$(printf '%04X' "$PORT")
    ! grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6 2>/dev/null
}
i=0
while [ $i -lt 30 ]; do
    puerto_libre && break
    i=$((i + 1)); sleep 1
done
if ! puerto_libre; then
    log "el puerto $PORT sigue ocupado: mato por nombre"
    pkill -9 -x megadaemon-core 2>/dev/null
    sleep 3
fi
log "puerto $PORT libre"
if [ ! -x "$BIN" ]; then
    log "ERROR: no hay binario en $BIN"
    exit 1
fi

# MEASURED (2026-11-25): daemon must be started BY THE SUPERVISOR (it manages
# power, tunnel, auto-update, and watchdog). This script only starts
# it if the supervisor does not.
arrancar_daemon_a_mano() {
    export MEGADAEMON_BIN="$BIN"
    export MEGADAEMON_STATE_DIR="$STATE"
    export MEGADAEMON_INSTANCE_NAME=samsung
    export MEGADAEMON_INSTANCE_ROLE=primary
    export MEGADAEMON_COCKPIT_PORT="$PORT"
    cd "$PREFIX" || return 1
    setsid nohup "$BIN" cockpit "$PORT" >> "$LOG" 2>&1 < /dev/null &
    log "daemon arrancado a mano (pid $!)"
}
i=0
while [ $i -lt 45 ]; do
    if health; then log "el supervisor levanto el daemon (cockpit responde)"; break; fi
    i=$((i + 1)); sleep 2
done
if [ $i -ge 45 ]; then
    if [ "$REINICIAR_DAEMON" = "1" ]; then
        # Only if there is really no one listening: if the port is
        # busy, there is a live daemon and starting another one is an error.
        if ! puerto_libre; then
            log "el puerto $PORT esta ocupado pero el cockpit no responde: hay un daemon atascado"
            log "lo mato por nombre y espero a que suelte el puerto"
            pkill -9 -x megadaemon-core 2>/dev/null
            i=0
            while [ $i -lt 30 ]; do
                puerto_libre && break
                i=$((i + 1)); sleep 1
            done
        fi
        log "el supervisor no levanto el daemon en 90 s: lo arranco yo"
        arrancar_daemon_a_mano
        i=0
        while [ $i -lt 25 ]; do
            if health; then break; fi
            i=$((i + 1)); sleep 2
        done
        health || log "AVISO: el cockpit sigue sin responder"
    else
        log "el daemon vivo no responde: el supervisor lo reiniciara"
    fi
fi

# 2) Wait for it to respond and CHECK that it is the NEW daemon.
# MEASURED (2026-11-25, 23:25): with the mobile at 66 C and "thermal" class the
# daemon startup takes more than 50 s => the warning was a false positive
# (plus `health` used toybox wget, which does not exist). Now it
# esperan 90 s.
i=0
while [ $i -lt 45 ]; do
    if health; then log "cockpit responde en $PORT"; break; fi
    i=$((i+1)); sleep 2
done
if [ $i -ge 45 ]; then
    log "AVISO: el cockpit no respondio tras 90 s"
else
    # MEASURED (2026-11-25): you must check that the person responding is the NEW one:
    # if the old one survives, the UI you see is the OLD one (and it looks like "the UI
    # has lost his sight Antigravity").
    d2=$(daemon_vivo)
    log "daemon en marcha: ${d2:-desconocido}"
    h=$(tr ',' '\n' < "$STATE/health-probe.bin" 2>/dev/null | head -c 500)
    log "health: $h"
    # The build that DECLARES the daemon: if it is not the disk binary, the
    # process continues with another code in memory.
    log "build declarado por el daemon: $(tr ',' '\n' < "$STATE/health-probe.bin" 2>/dev/null \
        | sed -n 's/.*"short":"\([0-9a-f]*\)".*/\1/p' | head -1)"
fi

# 2.b) The instrumented LS, AFTER the patch.
#
# MEASURED (2026-11-25, mobile): the app RE-EXTRATES files/runtime/ in EVERY
#      boot => patched .so is lost. What works is KILLING the
# LS (libloader.so) AFTER the daemon has re-applied the
# patch: the app relaunches it in ~1 s and the new LS loads the .so now
# patched => the passthrough fix (the route with two dots) reaches the
# LS.  If killed BEFORE, the LS is relaunched with the unpatched .so and the
#      parche posterior no surte efecto.
#
# The daemon applies the instrumentation on its automatic cycle (60 s per
#      default), so we wait here for it to happen.
ESPERA_INSTRUMENTACION="${ESPERA_INSTRUMENTACION:-75}"
ls_vivo() {
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        c=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null)
        case "$c" in *libloader.so*) echo "$p"; return 0;; esac
    done
    return 1
}
log "esperando $ESPERA_INSTRUMENTACION s a que el daemon re-aplique el parche del .so"
sleep "$ESPERA_INSTRUMENTACION"
if l=$(ls_vivo); then
    log "el LS instrumentado esta vivo ($l): lo mato para que recargue el .so parcheado"
    kill -9 $(echo "$l" | tr '\n' ' ') 2>/dev/null
    i=0
    while [ $i -lt 10 ]; do
        if ls_vivo >/dev/null 2>&1; then i=$((i + 1)); sleep 1; else break; fi
    done
    if ls_vivo >/dev/null 2>&1; then
        log "el LS se ha relanzado (eso es lo normal: la app lo vuelve a levantar)"
    else
        log "el LS esta muerto: la app lo relanzara con el .so parcheado"
    fi
else
    log "no hay ningun LS vivo (la app lo relanzara al abrirla)"
fi

# 3) Tunnel: relaunched by watchdog (98) or daemon itself; wait here
# until there is a valid URL.
i=0
while [ $i -lt 30 ]; do
    if [ -s "$PREFIX/tunnel.url" ]; then
        u=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
        case "$u" in https://*) log "tunel: $u"; break;; esac
    fi
    i=$((i+1)); sleep 2
done
[ $i -ge 30 ] && log "AVISO: no hay URL de tunel (el watchdog deberia levantarlo)"

# 3) Tunnel: relaunched by watchdog (98) or daemon itself; wait here
# that there is a valid URL AND that it really responds.
#
#    MEASURED (2026-11-25): tunnel was DEAD (DNS down => 000) and the
#    supervisor did NOT relaunch it (only counted 530/521/522). Supervisor
# new already treats 000 as dead; here, so as not to depend on him,
# relaunch cloudflared if the saved URL is not responding.
tunel_responde() {
    u=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
    case "$u" in https://*) ;; *) return 1;; esac
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 12 "$u/health" 2>/dev/null)
    if [ -z "$code" ] || [ "$code" = "000" ]; then
        code=$(wget -q -S -O /dev/null --timeout=12 "$u/health" 2>&1 | grep -m1 -o 'HTTP/[0-9.]* [0-9]*' | awk '{print $2}')
    fi
    case "$code" in 200|401|403|502|503) return 0;; esac
    return 1
}
i=0
while [ $i -lt 30 ]; do
    if [ -s "$PREFIX/tunnel.url" ]; then
        u=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
        case "$u" in https://*) log "tunel: $u"; break;; esac
    fi
    i=$((i+1)); sleep 2
done
[ $i -ge 30 ] && log "AVISO: no hay URL de tunel (el watchdog deberio levantarlo)"
if ! tunel_responde; then
    log "el tunel NO responde: relanzo cloudflared"
    pkill -f 'cloudflared tunnel .*9090' 2>/dev/null
    sleep 2
    # MEASURED (2026-11-25, mobile): cloudflared is NOT in the prefix
    # persistent but in the legacy path (/data/local/tmp/megadaemon) and the
    # script only checked prefix => "no cloudflared" and the phone
    # he was left without a tunnel.  Both routes are searched and copied to the
    # prefix (which is where the supervisor leaves it).
    CF=""
    for c in "$PREFIX/cloudflared" /data/local/tmp/megadaemon/cloudflared \
             /data/data/com.termux/files/usr/bin/cloudflared \
             /data/data/com.agy/files/usr/bin/cloudflared; do
        if [ -x "$c" ]; then CF="$c"; break; fi
    done
    if [ -n "$CF" ]; then
        if [ "$CF" != "$PREFIX/cloudflared" ]; then
            mkdir -p "$PREFIX" 2>/dev/null
            cp -f "$CF" "$PREFIX/cloudflared.new" 2>/dev/null && \
                chmod 755 "$PREFIX/cloudflared.new" 2>/dev/null && \
                mv -f "$PREFIX/cloudflared.new" "$PREFIX/cloudflared" 2>/dev/null
            log "cloudflared migrado al prefijo persistente (estaba en $CF)"
            CF="$PREFIX/cloudflared"
        fi
        setsid nohup "$CF" tunnel --no-autoupdate \
            --url "http://127.0.0.1:$PORT" >> "$PREFIX/tunnel.log" 2>&1 < /dev/null &
        sleep 14
        u=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
        log "tunel relanzado: ${u:-sin-url}"
    else
        log "AVISO: no hay cloudflared en ninguna ruta"
    fi
fi

diagnostico

# 4) Publish the DIAGNOSIS to Drive: root reads it from the sandbox with
# tools/leer-diagnostico.py (without ADB and without pasting text into the chat).
if [ -x "$BIN" ]; then
    echo "== publicando el diagnostico en Drive"
    if "$BIN" diagnostico --publicar >/dev/null 2>&1; then
        log "diagnostico publicado en Drive (MegaDaemon/diagnostico/<nodo>/)"
        echo "  OK: el root lo lee con tools/leer-diagnostico.py"
    else
        log "AVISO: no se pudo publicar el diagnostico en Drive"
    fi
    # 4.b) The logs of the Antigravity app ITSELF: this is where the error is
    # of the login ("Continue with Google"), which does not even leave the log of the
    #      supervisor or shim NDJSON.
    echo "== publicando los logs de la app de Antigravity"
    if "$BIN" agy-logs --publicar >/dev/null 2>&1; then
        log "logs de la app publicados en Drive"
        echo "  OK: el root los lee con tools/leer-diagnostico.py"
    else
        log "AVISO: no se pudieron publicar los logs de la app"
    fi

    # 4.c) RE-ENABLE Antigravity instrumentation.
    #
    # MEASURED (2026-11-25, mobile): it had to be DISABLED manually (via HTTP)
    # so that the language server reached "core ready": with the shim, the
    # LS requested `/v1internal/` 32 times and the app was left without core
    # ("core did not become ready within 60000ms").  The cause was that the
    # shim resolved locally a route that does NOT exist on Google; that's it
    # corrected (shim is transparent).  Here it reactivates itself, to
    # that the user does not have to touch anything.
    #
    # MEASURED (2026-11-26, 01:45): without exporting MEGADAEMON_STATE_DIR, the
    # binary writes config to `/data/user/0/com.agy/files/megadaemon/
    # state` (its default STATE_DIR) instead of `/data/adb/megadaemon/state`
    # (where the daemon reads it) => the `config-set` said "reactivated" and the
    # instrumentacion seguia DESACTIVADA (medido: `activa: false`,
    # `modo_so: "ninguno"`). Now state_dir is exported and the effective
    # value is verified.
    export MEGADAEMON_STATE_DIR="$STATE"
    if "$BIN" config-set instrumentacion_agy.activa true >/dev/null 2>&1; then
        log "instrumentacion de Antigravity reactivada (en $STATE/config.json)"
    else
        log "AVISO: no se pudo reactivar la instrumentacion (config-set)"
    fi
    "$BIN" config-set instrumentacion_agy.modo_so '"falso"' >/dev/null 2>&1
    "$BIN" config-set instrumentacion_agy.relanzar_ls true >/dev/null 2>&1
    "$BIN" config-set instrumentacion_agy.payload_frida false >/dev/null 2>&1
    log "instrumentacion ahora: $("$BIN" config-get instrumentacion_agy 2>/dev/null | tr -d '\n ' | head -c 200)"
fi
