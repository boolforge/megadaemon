#!/system/bin/sh
# =============================================================================
# 91-adb-tcp.sh — Persistent ADB over TCP for Samsung (MASTER instance)
#
# POR QUÉ
# The user wants several devices (PC, another mobile) to connect to the
#   Samsung a la vez por ADB:  `adb connect <IP_DEL_MOVIL>:5555`.
#
#   El truco de `setprop service.adb.tcp.port 5555` + `stop adbd; start adbd`
#   funciona, pero NO es estable: cada vez que algo reinicia `adbd` (un
#   `stop adbd`, un cambio de red o el propio sistema) el puerto se cae y
# adbd listens again only on the local USB socket.  This script
#   deja PERMANENTE:
#
#     * Magisk ejecuta todo lo que hay en service.d al arrancar -> se aplica
# only on each restart (without touching the mobile by hand).
# * A watchdog checks every 60 s that adbd is still listening on 5555 and
#       lo vuelve a levantar si se ha caído.
#
# SEGURIDAD (importante)
#   `adbd` por TCP da control del dispositivo a quien se conecte (y con `su`,
#   control root).  Por eso:
# * port can be limited to an IP with MEGADAEMON_ADB_ALLOW_FROM
# (iptables rule; without variable, local network is accepted);
#     * se puede apagar en cualquier momento: `sh 91-adb-tcp.sh off`.
#
# VARIABLES
#   MEGADAEMON_ADB_PORT           puerto (por defecto 5555)
#   MEGADAEMON_ADB_ALLOW_FROM     IP o CIDR permitida (opcional)
# MEGADAEMON_ADB_WATCH=0 disables the watch (active by default)
# =============================================================================

PORT="${MEGADAEMON_ADB_PORT:-5555}"
ALLOW="${MEGADAEMON_ADB_ALLOW_FROM:-}"
WATCH="${MEGADAEMON_ADB_WATCH:-1}"
LOG=/sdcard/megadaemon-adb.log

log() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] $*" >> "$LOG" 2>/dev/null; }

listening() {
    # ss no está en todas las versiones: se mira /proc/net/tcp{,6}.
    grep -qiE ":$(printf '%04X' "$PORT") " /proc/net/tcp /proc/net/tcp6 2>/dev/null
}

enable() {
    setprop service.adb.tcp.port "$PORT" 2>/dev/null
    if [ -n "$ALLOW" ]; then
        iptables -I INPUT -p tcp --dport "$PORT" -s "$ALLOW" -j ACCEPT 2>/dev/null
        iptables -I INPUT -p tcp --dport "$PORT" ! -s "$ALLOW" -j DROP 2>/dev/null
    fi
    # Restarting adbd is what causes adbd to open the TCP socket.
    stop adbd 2>/dev/null
    start adbd 2>/dev/null
    sleep 2
    if listening; then
        log "ADB TCP habilitado en $PORT${ALLOW:+ (sólo desde $ALLOW)}"
    else
        log "ADB TCP: el puerto $PORT no quedó escuchando"
    fi
}

disable() {
    setprop service.adb.tcp.port -1 2>/dev/null
    iptables -D INPUT -p tcp --dport "$PORT" 2>/dev/null
    stop adbd 2>/dev/null
    start adbd 2>/dev/null
    log "ADB TCP desactivado"
}

case "${1:-on}" in
    off) disable ;;
    on|enable) enable ;;
    status)
        echo "port=$(getprop service.adb.tcp.port 2>/dev/null)"
        listening && echo "listening=yes" || echo "listening=no"
        ;;
    *)
        # No arguments: behaves like service.d (enable + watch).
        enable
        if [ "$WATCH" != "0" ]; then
            (
                while true; do
                    sleep 60
                    listening || enable
                done
            ) &
        fi
        ;;
esac
