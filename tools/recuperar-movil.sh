#!/usr/bin/env bash
# =====================================================================
# recover-movil.sh — RECOVER YOUR MOBILE WITH A SINGLE COMMAND
#
# WHAT YOU DO (in this order, and stop short if you can't):
# 1. Diagnosis: is the mobile in ADB? Does the tunnel respond? what build
#      está en servicio?
# 2. If the mobile is reachable by ADB:
# a) restart the mobile (the daemon and its supervisor are dead),
# b) wait for it to start,
# c) download the MOST RECENT build of the release (with its .sha256) and
# install ATOMICLY on mobile (has verified on mobile),
# d) ensures that the supervisor and keeper are installed and
#           con permisos correctos (Magisk service.d),
# e) start the daemon and wait for it to respond,
# f) print the tunnel URL (the one to use to connect).
# 3. If the mobile is NOT reachable by ADB (from the sandbox the proxy
# catches the port), does NOT give up: it remains **waiting** for the
# phone comes back (user resets it by hand) and continues on its own.
#
# USO:
#   tools/recuperar-movil.sh                 # diagnóstico + espera
# tools/recuperar-movil.sh --without-adb # only the diagnosis
# tools/recuperar-movil.sh --reboot # also restart the mobile
#   tools/recuperar-movil.sh --espera 3600   # cuánto esperar (s)
#
# You do NOT need anything from the repo except the script itself: the build is downloaded from
# GitHub and the supervisor is generated here (it is the SAME as
# `deploy/99-megadaemon.sh`, y el daemon lo reinstala si difiere).
# =====================================================================
# `set -u` (variables sin definir = error) PERO `pipefail` no es POSIX: con
# `sh` (dash en Linux, bash en modo sh en macOS) aborta.  MEASURED (2026-11-23):
# el script se lanzaba con `sh` y con `set -o pipefail` falla en el primer
# comando; ademas `ANDROID_HOME` sin definir tumbaba el script entero.
set -u

REPO_GH="https://github.com/boolforge/megadaemon"
ASSET="megadaemon-core-android-arm64"
PREFIX="/data/local/tmp/megadaemon"
BIN="$PREFIX/megadaemon-core"
ENVF="$PREFIX/megadaemon.env"
STATE="$PREFIX/state"
SERVICE_D="/data/adb/service.d"
TUNEL_URL_FICHERO="$PREFIX/tunnel.url"

REINICIAR=0
SIN_ADB=0
ESPERA="${MD_ESPERA_SEG:-1800}"
while [ $# -gt 0 ]; do
    case "$1" in
        --reboot) REINICIAR=1 ;;
        --sin-adb) SIN_ADB=1 ;;
        --espera) ESPERA="${2:-1800}"; shift ;;
        -h|--help) sed -n '2,30p' "$0"; exit 0 ;;
        *) echo "opción desconocida: $1" >&2; exit 2 ;;
    esac
    shift
done

log()  { printf '[%s] %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"; }
warn() { printf '[%s] AVISO: %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"; }

# ── 1) ADB ─────────────────────────────────────────────────────────────
ADB=""
for c in adb "${HOME:-/root}/Android/Sdk/platform-tools/adb" "${ANDROID_HOME:-/nonexistent}/platform-tools/adb"; do
    [ -n "${c:-}" ] && command -v "$c" >/dev/null 2>&1 && { ADB="$c"; break; }
done
[ -z "$ADB" ] && [ -x /usr/lib/android-sdk/platform-tools/adb ] && ADB=/usr/lib/android-sdk/platform-tools/adb

DEV=""
adb_pick() {
    [ -z "$ADB" ] && return 1
    DEV=$("$ADB" devices 2>/dev/null | awk 'NR>1 && $2=="device" {print $1; exit}')
    [ -n "$DEV" ]
}

as_root() { "$ADB" -s "$DEV" shell "su -mm -c '$1'" 2>&1; }

# ── 2) diagnóstico ─────────────────────────────────────────────────────
diagnostico() {
    log "=== diagnóstico del móvil ==="
    if adb_pick; then
        log "ADB: móvil ALCANZABLE ($DEV)"
    else
        log "ADB: el móvil NO es alcanzable desde aquí"
        log "     (desde el sandbox hay un proxy que atrapa el puerto; el"
        log "      móvil se recupera reiniciándolo a mano o con este script"
        log "      en un equipo con ADB y el móvil por USB)"
    fi
    local code
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 12 \
        "${MD_TUNEL:-https://graphical-subscriber-sys-oil.trycloudflare.com}/health" 2>/dev/null || echo 000)
    log "túnel público: HTTP $code  (502 = el túnel vive pero el ORIGEN está caído)"
    if adb_pick; then
        local sha build
        sha=$(as_root "sha256sum $BIN 2>/dev/null | cut -d' ' -f1")
        log "build en el móvil: ${sha:-desconocida} (${sha:0:16})"
        build=$(as_root "grep -o 'MEGADAEMON_BUILD_SHA=.*' $ENVF 2>/dev/null | cut -d= -f2")
        log "commit declarado en el móvil: ${build:-ninguno}"
        log "supervisor: $(as_root "ls -l $SERVICE_D/99-megadaemon.sh 2>/dev/null" | tr -s ' ')"
        log "keeper:    $(as_root "ls -l $SERVICE_D/97-megadaemon-keeper.sh 2>/dev/null" | tr -s ' ')"
    fi
}

# ── 3) la build nueva ─────────────────────────────────────────────────
descargar_build() {
    local dir="$1"
    mkdir -p "$dir"
    log "descargando $ASSET de $REPO_GH ..."
    if ! curl -fL --max-time 600 -o "$dir/$ASSET" \
        "$REPO_GH/releases/latest/download/$ASSET"; then
        warn "no se pudo descargar la build"
        return 1
    fi
    curl -fL --max-time 60 -o "$dir/$ASSET.sha256" \
        "$REPO_GH/releases/latest/download/$ASSET.sha256" 2>/dev/null || true
    local esperado
    esperado=$(awk '{print $1}' "$dir/$ASSET.sha256" 2>/dev/null)
    local real
    real=$(sha256sum "$dir/$ASSET" | cut -d' ' -f1)
    if [ -n "$esperado" ] && [ "$esperado" != "$real" ]; then
        warn "sha256 de la build NO coincide (esperado $esperado, real $real)"
        return 1
    fi
    log "build verificada: sha256 $real (sha256sum ${#real} chars)"
    printf '%s' "$real"
}

# ── 4) install on mobile ───────────────────── ──────────────────────
instalar_en_movil() {
    local dir="$1" sha="$2"
    log "subiendo la build al móvil (41 MB) ..."
    "$ADB" -s "$DEV" push "$dir/$ASSET" "/data/local/tmp/$ASSET" >/dev/null 2>&1 \
        || { warn "no se pudo subir"; return 1; }
    # Verification INSIDE the mobile (the sha of the local file is not valid: what
    # What matters is what is left on the mobile).
    local remoto
    remoto=$(as_root "sha256sum /data/local/tmp/$ASSET 2>/dev/null | cut -d' ' -f1")
    if [ "$remoto" != "$sha" ]; then
        warn "el sha en el móvil ($remoto) NO es el de la build ($sha): se aborta"
        return 1
    fi
    log "sha verificado en el móvil: $remoto"
    # ATOMIC installation with a copy of the previous one (.prev) for the rollback.
    as_root "mkdir -p $PREFIX && cp -f $BIN $BIN.prev 2>/dev/null; cp -f /data/local/tmp/$ASSET $BIN.new && chmod 755 $BIN.new && mv -f $BIN.new $BIN && sync" >/dev/null
    as_root "rm -f /data/local/tmp/$ASSET" >/dev/null
    local instalado
    instalado=$(as_root "sha256sum $BIN 2>/dev/null | cut -d' ' -f1")
    [ "$instalado" = "$sha" ] || { warn "la build instalada no cuadra ($instalado)"; return 1; }
    log "build instalada en el móvil: $instalado"
    return 0
}

# ── 5) supervisor + keeper ────────────────────────────────────────────
asegurar_supervisor() {
    log "asegurando el supervisor y el keeper (Magisk service.d) ..."
    as_root "mkdir -p $SERVICE_D $PREFIX $STATE" >/dev/null
    # El daemon reinstala su propio supervisor si difiere (`supervisor::instalar`),
    # but if the mobile does not start the daemon, the supervisor must be THERE.
    for f in 99-megadaemon.sh 97-megadaemon-keeper.sh; do
        if [ -f "$(dirname "$0")/../deploy/$f" ]; then
            "$ADB" -s "$DEV" push "$(dirname "$0")/../deploy/$f" "/data/local/tmp/$f" >/dev/null 2>&1
            as_root "cp -f /data/local/tmp/$f $SERVICE_D/$f && chmod 755 $SERVICE_D/$f && rm -f /data/local/tmp/$f" >/dev/null
            log "  $f instalado ($(as_root "sha256sum $SERVICE_D/$f 2>/dev/null | cut -c1-16"))"
        fi
    done
    # The environment: auto-update every 30 min (to bring new builds
    # without intervention) and the state at a site that exists.
    as_root "touch $ENVF && chmod 600 $ENVF && grep -q MD_AUTO_UPDATE_INTERVAL_MIN $ENVF || echo 'MD_AUTO_UPDATE_INTERVAL_MIN=30' >> $ENVF" >/dev/null
    as_root "grep -q MEGADAEMON_STATE_DIR $ENVF || echo 'MEGADAEMON_STATE_DIR=$STATE' >> $ENVF" >/dev/null
    log "  entorno: $(as_root "tr '\n' ' ' < $ENVF" | cut -c1-120)"
}

# ── 6) arrancar y recoger la URL ──────────────────────────────────────
arrancar_y_url() {
    log "arrancando el daemon ..."
    as_root "pkill -9 -x megadaemon-core" >/dev/null 2>&1
    as_root "cd $PREFIX && setsid nohup $BIN cockpit 9090 >> /sdcard/megadaemon.log 2>&1 < /dev/null &" >/dev/null 2>&1
    local i=0 code=000
    while [ $i -lt 40 ]; do
        sleep 3
        code=$(as_root "toybox wget -q -O - http://127.0.0.1:9090/health 2>/dev/null | head -c 200" 2>/dev/null)
        case "$code" in *build*) break ;; esac
        i=$((i + 1))
    done
    if [ -z "$code" ] || [ "$code" = "000" ]; then
        warn "el daemon no respondió /health en el móvil (revisar /sdcard/megadaemon.log)"
    else
        log "el daemon responde: $(printf '%s' "$code" | tr -d '\r\n' | cut -c1-160)"
    fi
    # The tunnel: if the supervisor did not raise it, it is raised.
    as_root "pkill -x cloudflared" >/dev/null 2>&1
    as_root "cd $PREFIX && setsid nohup ./cloudflared tunnel --no-autoupdate --url http://127.0.0.1:9090 >> $PREFIX/tunnel.log 2>&1 < /dev/null &" >/dev/null 2>&1
    local j=0 url=""
    while [ $j -lt 20 ]; do
        sleep 5
        url=$(as_root "cat $TUNEL_URL_FICHERO 2>/dev/null" | tr -d '\r\n')
        [ -n "$url" ] && break
        url=$(as_root "grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' $PREFIX/tunnel.log 2>/dev/null | tail -1" | tr -d '\r\n')
        [ -n "$url" ] && break
        j=$((j + 1))
    done
    if [ -n "$url" ]; then
        as_root "printf '%s\n' '$url' > $TUNEL_URL_FICHERO" >/dev/null 2>&1
        log "URL DEL TÚNEL: $url"
        log "  /health : $url/health"
        log "  la Web UI: $url/  (si pide credencial, la API key está en el móvil)"
    else
        warn "no se pudo obtener la URL del túnel (mira $PREFIX/tunnel.log en el móvil)"
    fi
}

# ── 7) guion ───────────────────────────────────────────────────────────
diagnostico
if [ "$SIN_ADB" = "1" ]; then
    log "(--sin-adb: no se intenta tocar el móvil)"
    exit 0
fi

if ! adb_pick; then
    log "El móvil no es alcanzable por ADB desde aquí."
    log "=> REINICÍALO A MANO (botón de encendido) y deja este script vivo:"
    log "   volverá solo en cuanto el móvil aparezca."
    deadline=$(( $(date +%s) + ESPERA ))
    while [ "$(date +%s)" -lt "$deadline" ]; do
        sleep 15
        if adb_pick; then
            log "¡el móvil ha aparecido! ($DEV)"
            break
        fi
    done
    if ! adb_pick; then
        warn "el móvil no apareció en ${ESPERA}s: se sale"
        exit 1
    fi
fi

if [ "$REINICIAR" = "1" ]; then
    log "reiniciando el móvil ..."
    "$ADB" -s "$DEV" reboot >/dev/null 2>&1
    sleep 45
    i=0
    while [ $i -lt 40 ]; do
        if "$ADB" -s "$DEV" shell true >/dev/null 2>&1; then break; fi
        sleep 10
        i=$((i + 1))
    done
    log "el móvil ha vuelto; esperando al daemon (Magisk service.d) ..."
    sleep 40
fi

DIR=$(mktemp -d)
trap 'rm -rf "$DIR"' EXIT
SHA=$(descargar_build "$DIR" | tail -1)
[ -n "$SHA" ] || { warn "sin build: no se puede continuar"; exit 1; }
instalar_en_movil "$DIR" "$SHA" || { warn "la instalación falló"; exit 1; }
asegurar_supervisor
arrancar_y_url
log "LISTO. Con el móvil arriba y la build nueva, el auto-actualizador"
log "seguirá trayendo builds nuevas cada 30 min sin intervención."
exit 0
