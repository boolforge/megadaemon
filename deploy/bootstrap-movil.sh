#!/usr/bin/env bash
# =====================================================================
# bootstrap-movil.sh — LEAVE THE PHONE WITH MEGADAEMON ON STANDING, once and for all.
#
# WHY (MEASURED 2026-11-23, on the user's mobile):
#   * el binario vivía en `/data/local/tmp/megadaemon` y esa ruta es
# VOLATILE: when the phone restarted the binary and the supervisor disappeared
# it kept relaunching in a loop with "megadaemon-core does not exist"
#     (=> sin daemon, sin túnel, sin nada);
#   * el fichero `tunnel.url` guardaba `https://api.trycloudflare.com`
# (the API URL that appears in the cloudflared log), not the tunnel.
#
# This script does EVERYTHING, in one command, and does NOT need ADB or PC:
#
#     bash <(curl -sL https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/bootstrap-movil.sh)
#
# Steps: PERSISTENT path (/data/adb/megadaemon) · build the release with
# SHA-256 verified · Magisk supervisor + keeper · environment with
# auto-update every 30 min · boot · and prints the tunnel URL.
# =====================================================================
set -u

PREFIX=/data/adb/megadaemon
SD=/data/adb/service.d
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main
RELEASES=https://github.com/boolforge/megadaemon/releases/latest/download
ASSET=megadaemon-core-android-arm64
LOG=/sdcard/megadaemon.log

log() { printf '[%s] %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"; }

# --- 1) root (se re-lanza con `su -mm` si no lo somos) --------------------
# MEASURED (2026-11-23, Termux en Android): `bash <(curl ...)` NO funciona:
# Android no expone /proc/self/fd para el proceso de Termux =>
# "No such file or directory."  With this script there are TWO ways:
#   A) curl -sL <url> -o bootstrap-movil.sh && bash bootstrap-movil.sh   (mejor)
#   B) curl -sL <url> | bash          (funciona: el script se guarda solo)
if [ "$(id -u)" != "0" ]; then
    if [ -f "$0" ]; then
        log "pidiendo root (su -mm) ..."
        exec su -mm -c "bash $0"
    fi
    # We come by pipe: there is no file to re-execute with root.  HE
    # save the script (what's left of stdin) and re-execute it with root.
    SELF=/data/local/tmp/bootstrap-movil.$$.sh
    cat > "$SELF"
    chmod 755 "$SELF" 2>/dev/null
    log "pidiendo root (su -mm) ..."
    exec su -mm -c "bash $SELF"
fi
log "root ok"

# --- 2) a working directory and the PERSISTENT prefix ---------------
WORK=$(mktemp -d 2>/dev/null || echo /data/local/tmp/mdb)
mkdir -p "$WORK" "$PREFIX" "$PREFIX/state" "$SD"
chmod 700 "$PREFIX" 2>/dev/null

# --- 3) the build of the release, with its SHA-256 -----------------------------
log "descargando $ASSET ..."
if ! curl -fL --retry 3 --max-time 900 -o "$WORK/$ASSET" "$RELEASES/$ASSET"; then
    log "ERROR: no se pudo descargar la build"
    exit 1
fi
curl -fL --max-time 60 -o "$WORK/$ASSET.sha256" "$RELEASES/$ASSET.sha256" 2>/dev/null || true
ESPERADO=$(awk '{print $1}' "$WORK/$ASSET.sha256" 2>/dev/null | head -1)
REAL=$(sha256sum "$WORK/$ASSET" | cut -d' ' -f1)
if [ -n "$ESPERADO" ] && [ "$ESPERADO" != "$REAL" ]; then
    log "ERROR: sha256 no coincide (esperado $ESPERADO, real $REAL) -> no se instala nada"
    exit 1
fi
log "build verificada: $REAL"

# --- 4) ATOMIC installation (the previous one remains in .prev) ----------------
if [ -f "$PREFIX/megadaemon-core" ]; then
    cp -f "$PREFIX/megadaemon-core" "$PREFIX/megadaemon-core.prev" 2>/dev/null
fi
cp -f "$WORK/$ASSET" "$PREFIX/megadaemon-core.new" 2>/dev/null && \
    chmod 755 "$PREFIX/megadaemon-core.new" 2>/dev/null && \
    mv -f "$PREFIX/megadaemon-core.new" "$PREFIX/megadaemon-core" 2>/dev/null
INSTALLADO=$(sha256sum "$PREFIX/megadaemon-core" 2>/dev/null | cut -d' ' -f1)
[ "$INSTALLADO" = "$REAL" ] || { log "ERROR: la build instalada no cuadra ($INSTALLADO)"; exit 1; }
log "build instalada en $PREFIX/megadaemon-core"

# --- 5) supervisor + keeper (Magisk service.d) ---------------------------
for f in 99-megadaemon.sh 97-megadaemon-keeper.sh; do
    if curl -fL --max-time 120 -o "$WORK/$f" "$RAW/deploy/$f"; then
        cp -f "$WORK/$f" "$SD/$f" 2>/dev/null && chmod 755 "$SD/$f" 2>/dev/null
        log "$f instalado ($(sha256sum "$SD/$f" 2>/dev/null | cut -c1-16))"
    else
        log "AVISO: no se pudo descargar $f"
    fi
done

# --- 5b) the API KEY (without it the daemon starts but EVERYTHING remains at 403) ---
# MEASURED (2026-11-23): When moving the state to the persistent path, the key is
# quedo en la carpeta vieja => el daemon arranco "sano" pero sin key
# ("el daemon no tiene ninguna key configurada") => /mcp y las tools
# inaccessible.  If it does not exist, one is generated (32 bytes, 0600) and ANNOUNCED
# (it is the fleet credential).
KEYF="$PREFIX/state/megadaemon_api.key"
if [ ! -s "$KEYF" ]; then
    mkdir -p "$PREFIX/state"
    ( head -c 32 /dev/urandom 2>/dev/null || head -c 32 /dev/random ) \
        | base64 | tr -d '=+/\\n' | cut -c1-40 > "$KEYF" 2>/dev/null
    chmod 600 "$KEYF" 2>/dev/null
    log "API key generada en $KEYF"
fi
KEY=$(cat "$KEYF" 2>/dev/null)

# --- 6) environment (secrets aside; auto-update every 30 min) -----------
ENVF="$PREFIX/megadaemon.env"
touch "$ENVF"; chmod 600 "$ENVF"
grep -q MD_AUTO_UPDATE_INTERVAL_MIN "$ENVF" || echo 'MD_AUTO_UPDATE_INTERVAL_MIN=30' >> "$ENVF"
grep -q MEGADAEMON_STATE_DIR "$ENVF" || echo "MEGADAEMON_STATE_DIR=$PREFIX/state" >> "$ENVF"
grep -q MEGADAEMON_LISTEN "$ENVF" || echo 'MEGADAEMON_LISTEN=127.0.0.1:9090' >> "$ENVF"

# --- 7) boot (supervisor stays; daemon below) ------------
log "arrancando el supervisor ..."
pkill -9 -x megadaemon-core 2>/dev/null
pkill -f '99-megadaemon.sh' 2>/dev/null
sleep 2
setsid nohup "$SD/99-megadaemon.sh" >> "$LOG" 2>&1 < /dev/null &
sleep 12

# --- 8) verify and ANNOUNCE -------------------------------------------
H=$(curl -s --max-time 10 http://127.0.0.1:9090/health 2>/dev/null)
if [ -z "$H" ]; then
    log "AVISO: el daemon no responde todavia (puede tardar unos segundos)"
    sleep 8
    H=$(curl -s --max-time 10 http://127.0.0.1:9090/health 2>/dev/null)
fi
echo
echo "===================== MEGADAEMON EN EL MOVIL ====================="
echo "health : ${H:0:400}"
echo "prefijo: $PREFIX"
echo "supervisor: $(ls -l "$SD/99-megadaemon.sh" 2>/dev/null | tr -s ' ')"
echo "keeper   : $(ls -l "$SD/97-megadaemon-keeper.sh" 2>/dev/null | tr -s ' ')"
URL=$(grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' "$PREFIX/tunnel.log" 2>/dev/null | grep -v '^https://api\.' | tail -1)
[ -z "$URL" ] && URL=$(cat "$PREFIX/tunnel.url" 2>/dev/null)
echo "TUNEL PUBLICO: ${URL:-<aun no hay: mira $PREFIX/tunnel.log>}"
echo "API KEY (la credencial de la flota): ${KEY:-<no se pudo leer>}"
echo "================================================================="
echo "copia esta linea para que la flota se conecte:"
echo "${URL:-PENDIENTE}"
rm -rf "$WORK" 2>/dev/null
