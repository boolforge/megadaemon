#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# verify_canal.sh — verifies, AT ONCE, that the swarm channel is alive
#
# What for: after the 3 steps (tunnel on mobile · new release ·
# relay + 443→PC on the router) you must confirm that the canonical responds
# and that brings the live URL of the tunnel. Before that required 4 separate commands and
# a human eye; Here an OK/FAIL appears for each point.
#
# It is **read only**: it does not write anything, it does not publish anything, it does not touch the mobile
# nor the repo. It does NOT print secrets (neither the key nor the token).
#
# Uso:
#     tools/verify_canal.sh                      # dominio por defecto
#     tools/verify_canal.sh --dominio mdtmfnc.duckdns.org
#     tools/verify_canal.sh --canonico http://127.0.0.1:8099/channel.json
# tools/verify_canal.sh --json # just the JSON summary
#
# Exit codes: 0 = all OK · 1 = some fault · 2 = incorrect use
# ---------------------------------------------------------------------------
set -u

DOMAIN="${MEGADAEMON_DOMAIN:-mdtmfnc.duckdns.org}"
CANON="${MEGADAEMON_CANONICAL_URL:-https://${DOMAIN}/channel.json}"
TIMEOUT="${TIMEOUT:-10}"
LECTOR_TIMEOUT="${LECTOR_TIMEOUT:-45}"
SOLO_JSON=0
FALLS=0
RES=""

while [ $# -gt 0 ]; do
    case "$1" in
        --dominio)  DOMAIN="$2"; CANON="https://${DOMAIN}/channel.json"; shift 2 ;;
        --canonico) CANON="$2"; shift 2 ;;
        --json)     SOLO_JSON=1; shift ;;
        -h|--help)  sed -n '2,22p' "$0"; exit 2 ;;
        *) echo "opción desconocida: $1" >&2; exit 2 ;;
    esac
done

say() { [ "$SOLO_JSON" -eq 1 ] || echo "==> $*"; }
ok()  { [ "$SOLO_JSON" -eq 1 ] || echo "    OK    $1"; RES="$RES\"$2\":$3,"; }
fail() {
    [ "$SOLO_JSON" -eq 1 ] || echo "    FAIL  $1"
    FALLS=$((FALLS + 1)); RES="$RES\"$2\":\"ko\","
}
info() { [ "$SOLO_JSON" -eq 1 ] || echo "    ..    $*"; }

# timed curl; returns HTTP code (000 if no response)
http_code() {
    local url="$1" code
    code="$(curl -s -m "$TIMEOUT" -o /dev/null -w '%{http_code}' "$url" 2>/dev/null)"
    [ -n "$code" ] || code=000
    printf '%s' "$code"
}

# DoH Resolver (JSON): Print the IP A of the name or nothing.
doh_status() {
    curl -s -m "$TIMEOUT" -H 'accept: application/dns-json' "$1" 2>/dev/null | python3 -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    print("|err|"); raise SystemExit
st = d.get("Status")
ip = ""
if st == 0:
    for a in (d.get("Answer") or []):
        if a.get("type") == 1 and a.get("data"):
            ip = a["data"]; break
print("|%s|%s" % (st, ip))
' 2>/dev/null
}

# ── 1) DNS: the A record of the domain ───────────────────────────────────────
say "1) DNS de $DOMAIN"
# NIVEL: auto (dig -> getent -> DoH) | local (solo dig/getent) | doh (solo DoH).
# To TRY each level on any machine (e.g. on a mobile where
# `getent` puede fallar y dejaria un falso negativo).
NIVEL="${VERIFY_CANAL_DNS:-auto}"
A_IP=""; DNS_COMO=""; DNS_ESTADO=""
if [ "$NIVEL" != "doh" ] && command -v dig >/dev/null 2>&1; then
    A_IP="$(dig +short "$DOMAIN" A 2>/dev/null | head -1)"
elif [ "$NIVEL" != "doh" ] && command -v getent >/dev/null 2>&1; then
    A_IP="$(getent hosts "$DOMAIN" 2>/dev/null | awk '{print $1}' | head -1)"
    [ -n "$A_IP" ] && DNS_COMO="getent"
fi
# Without `dig` (the sandbox does NOT have it) nor `getent` => DoH by JSON.
# MEASURED 2026-11-21: ambos resolvers (Google y Cloudflare) responden.
if [ -z "$A_IP" ] && command -v curl >/dev/null 2>&1 && command -v python3 >/dev/null 2>&1; then
    D1="$(doh_status "https://dns.google/resolve?name=${DOMAIN}&type=A")"
    ST1="${D1#|*}"; ST1="${ST1%%|*}"; IP1="${D1##*|}"
    if [ -n "$IP1" ]; then
        A_IP="$IP1"; DNS_COMO="DoH(google)"
    else
        D2="$(doh_status "https://cloudflare-dns.com/dns-query?name=${DOMAIN}&type=A")"
        ST2="${D2#|*}"; ST2="${ST2%%|*}"; IP2="${D2##*|}"
        if [ -n "$IP2" ]; then
            A_IP="$IP2"; DNS_COMO="DoH(cloudflare)"
        else
            case "$ST2" in
                3) DNS_ESTADO="nxdomain" ;;
                *) DNS_ESTADO="sin-respuesta" ;;
            esac
            DNS_COMO="DoH"
        fi
    fi
    [ -n "$A_IP" ] && info "A record vía DoH (sin dig/getent)"
fi
if [ -n "$A_IP" ]; then
    ok "$DOMAIN -> $A_IP (vía ${DNS_COMO:-DNS})" "dns" "\"ok\""
    RES="$RES\"dns_ip\":\"$A_IP\",\"dns_como\":\"${DNS_COMO:-DNS}\","
elif [ "$DNS_ESTADO" = "nxdomain" ]; then
    fail "$DOMAIN NO EXISTE en DNS (NXDOMAIN) ⇒ el subdominio no está registrado en la cuenta de DuckDNS (o el relay no lo ha publicado todavía)" "dns"
else
    fail "$DOMAIN NO resuelve (¿arrancó el relay? ¿se publicó el A record?)" "dns"
fi

# ── 2) the canonical over HTTPS ─────────────────────── ───────────────────────
say "2) canónico $CANON"
BODY_FILE="$(mktemp 2>/dev/null || echo /tmp/.verify_canal.$$)"
CODE="$(curl -s -m "$TIMEOUT" -o "$BODY_FILE" -w '%{http_code}' "$CANON" 2>/dev/null)"
[ -n "$CODE" ] || CODE=000
BODY="$(cat "$BODY_FILE" 2>/dev/null)"; rm -f "$BODY_FILE" 2>/dev/null
CNUM="$CODE"; case "$CNUM" in ''|*[!0-9]*) CNUM=0 ;; 000) CNUM=0 ;; esac
case "$CODE" in
    200) ok "HTTP 200" "canonico" "\"ok\"" ;;
    000) fail "sin respuesta (000): no resuelve o no hay ruta; el relay no está arriba" "canonico" ;;
    *)   fail "HTTP $CODE" "canonico" ;;
esac
RES="$RES\"canonico_http\":$CNUM,"

# ── 3) the payload: does it include the URLs and the 'quick'? ────────────────────────────
QUICK=""; DUCK=""; TS=""
if [ -n "$BODY" ] && command -v python3 >/dev/null 2>&1; then
    EVAL="$(printf '%s' "$BODY" | python3 -c '
import json,sys
try:
    d = json.load(sys.stdin)
except Exception:
    print("|maljson"); raise SystemExit
if not isinstance(d, dict):
    print("|noobj"); raise SystemExit
print("|ok|%s|%s|%s" % (d.get("quick") or "", d.get("duckdns") or "", d.get("ts") or ""))
' 2>/dev/null)"
    case "$EVAL" in
        "|ok|"*)
            REST="${EVAL#|ok|}"; QUICK="${REST%%|*}"; REST="${REST#*|}"
            DUCK="${REST%%|*}"; TS="${REST#*|}"
            ok "payload legible (ts=$TS)" "payload" "\"ok\""
            RES="$RES\"ts\":\"$TS\","
            ;;
        *) fail "el payload no es un JSON con campos" "payload" ;;
    esac
fi

if [ -n "$QUICK" ]; then
    ok "quick presente: $QUICK" "quick" "\"$QUICK\""
else
    fail "el payload NO trae 'quick' ⇒ el móvil no ha publicado el túnel" "quick"
fi
if [ -n "$DUCK" ]; then
    ok "duckdns presente: $DUCK" "duckdns" "\"$DUCK\""
else
    info "sin 'duckdns' en el payload (normal si el canónico es el relay)"
    RES="$RES\"duckdns\":\"\","
fi

# ── 4) Do you live in the tunnel that announces the 'quick'? ─────────────────────────────
if [ -n "$QUICK" ]; then
    say "4) sondeo del túnel anunciado"
    QCODE="$(http_code "$QUICK/mcp")"
    QNUM="$QCODE"; case "$QNUM" in ''|*[!0-9]*) QNUM=0 ;; 000) QNUM=0 ;; esac
    case "$QCODE" in
        000)        fail "el túnel '$QUICK' no responde (000)" "tunel" ;;
        401|403)    ok "el túnel '$QUICK' responde ($QCODE = el daemon exige credencial)" "tunel" "\"ok\"" ;;
        *)          ok "el túnel '$QUICK' responde ($QCODE)" "tunel" "\"ok\"" ;;
    esac
    RES="$RES\"tunel_http\":$QNUM,"
fi

# ── 5) the official fleet reader ──────────────────────────────────────
say "5) lector oficial (tools/channel_discover.py)"
LECTOR="$(dirname "$0")/channel_discover.py"
if [ -f "$LECTOR" ] && command -v python3 >/dev/null 2>&1; then
    if command -v timeout >/dev/null 2>&1; then
        OUT="$(timeout "$LECTOR_TIMEOUT" python3 "$LECTOR" --duckdns "$DOMAIN" --no-guardar 2>/dev/null)"
    else
        OUT="$(python3 "$LECTOR" --duckdns "$DOMAIN" --no-guardar 2>/dev/null)"
    fi
    SRC="$(printf '%s' "$OUT" | python3 -c '
import json,sys
try:
    d=json.load(sys.stdin)
except Exception:
    print("ko"); raise SystemExit
print(d.get("_fuente") or "ok")
' 2>/dev/null)"
    case "$SRC" in
        *"$DOMAIN"*) ok "el lector encontró el canónico ($SRC)" "lector" "\"canonico\"" ;;
        "")           fail "el lector no devolvió nada" "lector" ;;
        *)
            RES="$RES\"lector_fuente\":\"$SRC\","
            CANON_DEF="https://${DOMAIN}/channel.json"
            if [ "$CNUM" = "200" ] && [ "$CANON" = "$CANON_DEF" ]; then
                # The canonical answers 200 but the official reader does NOT use it
                # => the swarm would not find the mobile phone on the road
                # principal => "CANAL OK" no seria verdad.  => FAIL.
                fail "el canónico responde 200 pero el lector cayó al respaldo ($SRC)" "lector"
            else
                info "el lector cayó al respaldo (fuente: $SRC) — esperable: el canónico no responde ($CNUM)"
            fi
            ;;
    esac
else
    info "channel_discover.py no está junto a este script"
fi

# ── resumen ────────────────────────────────────────────────────────────────
if [ "$FALLS" -eq 0 ]; then VERDAD=true; TEXTO="canal OK"; else VERDAD=false; TEXTO="canal con fallos"; fi
RES="${RES%,}"
echo "{\"ok\":$VERDAD,\"fallos\":$FALLS,\"dominio\":\"$DOMAIN\",\"canonico_url\":\"$CANON\",$RES}"
if [ "$FALLS" -eq 0 ]; then
    say "CANAL OK — el enjambre encuentra el móvil"
    exit 0
fi
say "CANAL CON FALLOS ($FALLS) — mira los FAIL de arriba"
exit 1
