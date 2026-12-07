#!/usr/bin/env bash
# =============================================================================
# relay-pc.sh — CHANNEL RELAY on the user's PC (Linux)
#
# POR QUÉ
# The mobile (Samsung) is behind NAT on the LAN (192.168.1.124) and its
# Cloudflare *quick tunnel* **rotates hostname on every reboot** ⇒
# sandbox goes blind. The way out is for the **PC** to act as a relay:
#
# DuckDNS ──► router (443) ──► PC (this relay) ──► mobile (LAN:3000)
#
#   Así el dominio `mdtmfnc.duckdns.org` es **estable** y con TLS
# valid (Let's Encrypt by DNS-01, which is what DuckDNS allows), without
# depend on the quick tunnel being alive.
#
# USO
#   sudo ./deploy/relay-pc.sh --instalar          # instala y arranca
#   sudo ./deploy/relay-pc.sh --diagnostico       # sólo comprueba
#
# Exact flags (what the user can paste):
#     --instalar     : escribe Caddyfile (o config nginx), arranca el proxy
#                      y VERIFICA https://<dominio>/channel.json y /health.
# --diagnosis: check mobile, DNS, tools and token. DOES NOT touch anything.
#
#   Variables de entorno:
#     MEGADAEMON_PHONE_IP   (por defecto 192.168.1.124)
#     MEGADAEMON_PHONE_PORT (por defecto 3000)
#     MEGADAEMON_DOMAIN     (por defecto mdtmfnc.duckdns.org)
#     DUCKDNS_TOKEN         (token de DuckDNS; se lee de ~/.mavis/duckdns.token
# if not in the environment)
#
# REQUISITOS (en el PC)
# * caddy (recommended: Automatic TLS with DuckDNS DNS module) OR
#   * nginx + socat (respaldo manual)
# * optional adb: if the mobile is not on the same LAN, it is done
#     `adb reverse tcp:3000 tcp:3000` y el proxy apunta a 127.0.0.1.
#
# QUÉ HACE
#   1. Comprueba que el móvil responde (http://IP:PUERTO/health).
# 2. **Publish the DuckDNS A record** (with the token): without it the domain
# does not resolve and the canonical does not exist.  (The Caddy DNS module only
# manages the TXT of the ACME challenge, not the A record.)
# 3. Write the proxy configuration (Caddyfile or nginx), including the
# path /channel.json (the canonical one that the sandbox reads).
#   4. Arranca/recarga el proxy.
# 5. Check the channel through the domain and TELL WHAT TO OPEN.
#
# It DOES NOT touch the mobile: the relay is from the PC and the mobile does not need to change anything.
# =============================================================================
set -uo pipefail

PHONE_IP="${MEGADAEMON_PHONE_IP:-}"

# ── Mobile discovery by LAN beacon ─────────────────────────
# The mobile emits a broadcast UDP beacon (port 9099) with its IP.  The IP
# by DHCP CHANGES, so having it fixed in the relay is asking that one day
# stop working.  If the user does not set MEGADAEMON_PHONE_IP, it asks
# to the beacon If you do not answer, you are clearly notified (and the IPs are tested
# that the beacon mentions).
descubrir_phone_ip() {
    [ -n "$PHONE_IP" ] && { echo "$PHONE_IP"; return 0; }
    _ip=""
    if command -v python3 >/dev/null 2>&1; then
        # The beacon ALWAYS goes to 9099 (fixed UDP port of the protocol).
        _ip=$(python3 <<'PYEOF' 2>/dev/null
import socket, json
try:
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.settimeout(0.5)
    s.bind(("", 9099))
    import time
    deadline = time.time() + 12
    while time.time() < deadline:
        try:
            data, _ = s.recvfrom(4096)
        except socket.timeout:
            continue
        except OSError:
            break
        try:
            v = json.loads(data.decode("utf-8", "replace"))
        except Exception:
            continue
        if v.get("kind") != "megadaemon-beacon/v1":
            continue
        ips = v.get("ips") or []
        if ips:
            print(ips[0])
            break
except Exception:
    pass
PYEOF
)
    fi
    [ -n "$_ip" ] && { echo "$_ip"; return 0; }
    return 1
}

PHONE_PORT="${MEGADAEMON_PHONE_PORT:-3000}"
# !! THIS SCRIPT is the ONLY one that updates the A record: it does so from the
# PC, con la IP domestica correcta. `duckdns.org/update` pone el A record a
# la IP de QUIEN LLAMA => llamarlo desde el movil o desde el sandbox de un
# agent leaves the domain pointing to the wrong IP and breaks the relay
# (measured: it pointed to the datacenter's NAT).
#
# ⚠️ The subdomain MUST BE REGISTERED in the DuckDNS account:
# the API responds "OK" even though it doesn't create anything (measured: -s21 gave NXDOMAIN
# while the API said OK). Therefore, after publishing, the DNS is VERIFIED.
DOMAIN="${MEGADAEMON_DOMAIN:-mdtmfnc.duckdns.org}"
LISTEN_PORT="${LISTEN_PORT:-443}"
CADDY_DIR="${CADDY_DIR:-/etc/caddy}"
CADDYFILE="$CADDY_DIR/Caddyfile"
TOKEN_FILE="${TOKEN_FILE:-$HOME/.mavis/duckdns.token}"
MODE="${1:---diagnostico}"

say()  { echo "==> $*"; }
warn() { echo "AVISO: $*" >&2; }
die()  { echo "ERROR: $*" >&2; exit 1; }

# The mobile is discovered through the LAN beacon (the IP changes through DHCP).
if [ -z "$PHONE_IP" ]; then
    if _found=$(descubrir_phone_ip); then
        PHONE_IP="$_found"
        say "móvil descubierto por el beacon LAN: $PHONE_IP"
    else
        PHONE_IP="192.168.1.124"
        warn "no.contestó el beacon LAN (9099): uso $PHONE_IP por defecto"
        warn "  · ¿está el móvil en la misma red? · ¿está vivo el daemon?"
        warn "  · o fija MEGADAEMON_PHONE_IP=<ip> en el entorno del relay"
    fi
fi

# ── 0. DuckDNS token (for TLS DNS-01) ────────────────────────────────
DUCKDNS_TOKEN="${DUCKDNS_TOKEN:-}"
if [ -z "$DUCKDNS_TOKEN" ] && [ -r "$TOKEN_FILE" ]; then
    DUCKDNS_TOKEN="$(cat "$TOKEN_FILE" | tr -d '\r\n ')"
fi

# ── 1. Does the cell phone answer? ──────────────────────── ─────────────────────────
health() {
    curl -s -m 5 -o /dev/null -w '%{http_code}' "http://$1:$2/health" 2>/dev/null
}

CODE=$(health "$PHONE_IP" "$PHONE_PORT")
if [ "$CODE" != "200" ]; then
    warn "el móvil no responde en http://$PHONE_IP:$PHONE_PORT/health (HTTP $CODE)"
    warn "si el móvil no está en esta LAN: 'adb reverse tcp:$PHONE_PORT tcp:$PHONE_PORT'"
    warn "y pon MEGADAEMON_PHONE_IP=127.0.0.1"
else
    say "móvil OK en http://$PHONE_IP:$PHONE_PORT/health"
fi

# ── 1b. A record de DuckDNS ────────────────────────────────────────────────
# ⚠️ Caddy's DNS module (duckdns) only manages the **TXT** of the challenge
# ACME: **A record** has to be created by someone. Without it, the domain will NOT
# resolves ⇒ the "canonical" does not exist ⇒ nothing reaches the sandbox. That's why he
# relay publishes the A record itself (with the DuckDNS token).
publicar_ddns() {
    if [ -z "$DUCKDNS_TOKEN" ]; then
        warn "sin token de DuckDNS (DUCKDNS_TOKEN o $TOKEN_FILE): el dominio NO resolverá"
        return 1
    fi
    ip=$(curl -s -m 10 https://api.ipify.org 2>/dev/null | tr -d '\r\n ')
    if [ -z "$ip" ]; then
        warn "no se pudo descubrir la IP pública (api.ipify.org no responde)"
        return 1
    fi
    say "A record de $DOMAIN -> $ip"
    resp=$(curl -s -m 20 "https://www.duckdns.org/update?domains=$DOMAIN&token=$DUCKDNS_TOKEN&ip=$ip" 2>/dev/null | tr -d '\r\n ')
    case "$resp" in
        OK|ip\ updated|"ip%20updated") say "DuckDNS: OK" ;;
        "") warn "DuckDNS no respondió" ;;
        *) warn "DuckDNS respondió: $resp" ;;
    esac
    # ⚠️ "OK" does NOT prove that the domain exists: DuckDNS only creates the
    # subdomains registered in the account. The DNS is actually verified.
    sleep 2
    actual=$(getent hosts "$DOMAIN" 2>/dev/null | awk '{print $1}' | head -1)
    if [ -z "$actual" ]; then
        warn "$DOMAIN NO RESUELVE ⇒ el subdominio no está registrado en la cuenta de DuckDNS"
        warn "  (DuckDNS responde OK aunque no cree nada) ⇒ créalo en la UI de DuckDNS (10 s)"
        return 1
    fi
    if [ "$actual" != "$ip" ]; then
        warn "$DOMAIN -> $actual (la IP pública de este PC es $ip): la propagación puede tardar"
    else
        say "$DOMAIN -> $actual ✔ (A record correcto)"
    fi
    return 0
}

# ── 2. configuración ───────────────────────────────────────────────────────
escribir_caddy() {
    [ -n "$DUCKDNS_TOKEN" ] || die "falta el token de DuckDNS (DUCKDNS_TOKEN o $TOKEN_FILE)"
    mkdir -p "$CADDY_DIR"
    cat > "$CADDYFILE" <<EOF
# Generated by deploy/relay-pc.sh — channel relay to the mobile.
# TLS is issued with DuckDNS DNS-01 challenge (no open ports
# for ACME and with a stable domain).
$DOMAIN {
    tls {
        dns duckdns {
            token {$DUCKDNS_TOKEN}
        }
    }
    # The canonical of the channel: served by the daemon (PUBLIC, minimum payload).
    # El sandbox lee https://$DOMAIN/channel.json => URL estable, sin PAT y
    # without CDN cache (that's why GitHub 'raw' is NOT used).
    handle /channel.json {
        reverse_proxy $PHONE_IP:$PHONE_PORT
    }
    reverse_proxy $PHONE_IP:$PHONE_PORT
    header Strict-Transport-Security "max-age=31536000"
}
EOF
    say "Caddyfile escrito en $CADDYFILE"
}

escribir_nginx() {
    mkdir -p /etc/nginx/conf.d
    cat > /etc/nginx/conf.d/megadaemon-relay.conf <<EOF
# Generated by deploy/relay-pc.sh — channel relay to the mobile.
server {
    listen $LISTEN_PORT ssl;
    server_name $DOMAIN;
    ssl_certificate     /etc/ssl/megadaemon/$DOMAIN.pem;
    ssl_certificate_key /etc/ssl/megadaemon/$DOMAIN.key;
    # Channel Canonical: Served by the daemon (public, minimum payload).
    location = /channel.json {
        proxy_pass http://$PHONE_IP:$PHONE_PORT;
        proxy_set_header Host \$host;
        proxy_set_header X-Forwarded-Proto https;
    }
    location / {
        proxy_pass http://$PHONE_IP:$PHONE_PORT;
        proxy_set_header Host \$host;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto https;
    }
}
EOF
    say "config nginx escrita en /etc/nginx/conf.d/megadaemon-relay.conf"
    warn "el TLS en este modo es MANUAL: pide el certificado con certbot --dns-ducks"
}

arrancar() {
    if command -v caddy >/dev/null 2>&1; then
        systemctl reload caddy 2>/dev/null || systemctl restart caddy 2>/dev/null \
            || { say "arrancando caddy a mano"; nohup caddy run --config "$CADDYFILE" >/var/log/caddy-relay.log 2>&1 & }
        say "caddy en marcha"
    elif command -v nginx >/dev/null 2>&1; then
        nginx -t && systemctl reload nginx 2>/dev/null || systemctl restart nginx 2>/dev/null
        say "nginx en marcha"
    else
        die "no hay caddy ni nginx: instala uno de los dos (apt install caddy)"
    fi
}

# ── 3. verificación ────────────────────────────────────────────────────────
verificar() {
    sleep 2
    # The channel canonical: sandbox will read it here.
    ch=$(curl -s -m 10 "https://$DOMAIN/channel.json" 2>/dev/null | head -c 300)
    if [ -n "$ch" ]; then
        say "CANÓNICO del canal: https://$DOMAIN/channel.json -> $ch"
    else
        warn "https://$DOMAIN/channel.json no responde (¿el daemon lo sirve? ¿el daemon está vivo?)"
    fi
    code=$(curl -s -m 10 -o /dev/null -w '%{http_code}' "https://$DOMAIN/health" 2>/dev/null)
    if [ "$code" = "200" ]; then
        say "CANAL ESTABLE: https://$DOMAIN/health -> 200"
        say "  ⇒ ésa es la URL que deben usar los agentes (no el quick tunnel)"
    else
        warn "https://$DOMAIN/health -> $code (¿el router no reenvía $LISTEN_PORT? ¿DNS sin propagar?)"
        warn "  comprueba: 1) el A record de $DOMAIN apunta a la IP pública de casa"
        warn "           2) el router reenvía $LISTEN_PORT -> este PC"
        warn "           3) dig $DOMAIN +short"
    fi
}

case "$MODE" in
    --instalar|--install)
        # 1) the A record first: without it the domain does not exist
        publicar_ddns
        # 2) el proxy
        if command -v caddy >/dev/null 2>&1; then escribir_caddy
        else escribir_nginx; fi
        arrancar
        # 3) verificar
        verificar
        ;;
    --diagnostico|--diag|"")
        CODE=$(health "$PHONE_IP" "$PHONE_PORT")
        say "movil: http://$PHONE_IP:$PHONE_PORT/health -> $CODE"
        say "dominio: $DOMAIN -> $(dig +short "$DOMAIN" 2>/dev/null | tail -1)"
        say "A record: $(curl -s -m 10 https://api.ipify.org 2>/dev/null | tr -d '\r\n ') (el que deberia apuntar $DOMAIN)"
        say "caddy: $(command -v caddy || echo 'no instalado') | nginx: $(command -v nginx || echo 'no instalado')"
        say "token DuckDNS: $([ -n "$DUCKDNS_TOKEN" ] && echo 'disponible' || echo 'FALTA')"
        ;;
    *)
        die "uso: $0 [--instalar|--diagnostico]"
        ;;
esac
