#!/system/bin/sh
# ---------------------------------------------------------------------------
# 96-megadaemon-cuidado.sh — Automatic care for the MegaDaemon stack.
#
# Runs from Magisk service.d at boot and performs three idempotent tasks:
#   1. Installs the `megadaemon` shim into writable non-AGY PATH directories.
#   2. Refreshes Google Drive credentials via native `drive-oauth` (or curl)
#      and saves rotated refresh_token values atomically (0600 + .bak).
#   3. Writes credential status to state/credenciales.json and channel.
#
# Rules:
# * Non-destructive, idempotent, never prints secrets (only sha16).
# * Never injects shims or touches files inside /data/user/0/com.agy/.
#
# Usage:
#   96-megadaemon-cuidado.sh            (single pass)
#   96-megadaemon-cuidado.sh --status   (show last run status)
# ---------------------------------------------------------------------------
set -u

PREFIXO="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
ESTADO="${MEGADAEMON_STATE_DIR:-$PREFIXO/state}"
SERVICED="${MEGADAEMON_SERVICE_D:-/data/adb/service.d}"
LOG="${MEGADAEMON_CUIDADO_LOG:-$PREFIXO/cuidado.log}"
STATUS_FILE="$PREFIXO/cuidado.status"
SHIM_NOMBRE="megadaemon"

# Writable PATH directories for the MegaDaemon shim.
# v15 rule: NEVER inject shims or touch files inside /data/user/0/com.agy/
# (Antigravity's private sandbox must remain 100% untouched and fail-open).
SHIM_DIRS=""
for d in \
  "/data/adb/megadaemon/bin" \
  "/data/local/bin" \
  "/data/data/com.termux/files/usr/bin"; do
  [ -d "$d" ] && [ -w "$d" ] && SHIM_DIRS="$SHIM_DIRS $d"
done

say() {
  printf '[%s] [cuidado] %s\n' "$(date '+%Y-%m-%dT%H:%M:%S%z' 2>/dev/null)" "$*" >> "$LOG" 2>/dev/null
}

sha16() { sha256sum "$1" 2>/dev/null | cut -c1-16; }

leer_json() {
  [ -f "$1" ] || return 1
  tr -d '\n' < "$1" | sed -n 's/.*"'"$2"'"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1
}

# --- 1) the shim in all environments ---------------------------------------
instalar_shim() {
  _src="$PREFIXO/$SHIM_NOMBRE"
  [ -s "$_src" ] || return 1
  _n=0
  for d in $SHIM_DIRS; do
    if cmp -s "$_src" "$d/$SHIM_NOMBRE" 2>/dev/null; then
      _n=$((_n + 1))
      continue
    fi
    if cp -f "$_src" "$d/$SHIM_NOMBRE" 2>/dev/null; then
      chmod 755 "$d/$SHIM_NOMBRE" 2>/dev/null
      _n=$((_n + 1))
      say "shim instalado en $d/$SHIM_NOMBRE"
    fi
  done
  say "shim en $_n entorno(s)"
  return 0
}

# --- 2) Google credential ---------------------------------------------
# Write the credentials file ATOMICLY (0600 + .bak).
guardar_credencial() {
  _f="$1"; _new="$2"
  [ -n "$_f" ] && [ -n "$_new" ] && [ -f "$_f" ] || return 1
  _cid="$(leer_json "$_f" client_id)"
  _sec="$(leer_json "$_f" client_secret)"
  _typ="$(leer_json "$_f" type)"
  [ -n "$_typ" ] || _typ="authorized_user"
  cp -f "$_f" "$_f.bak" 2>/dev/null || true
  _tmp="$_f.nuevo.$$"
  {
    printf '{\n'
    printf '  "client_id": "%s",\n' "$_cid"
    printf '  "client_secret": "%s",\n' "$_sec"
    printf '  "refresh_token": "%s",\n' "$_new"
    printf '  "type": "%s"\n' "$_typ"
    printf '}\n'
  } > "$_tmp" 2>/dev/null
  chmod 600 "$_tmp" 2>/dev/null
  mv -f "$_tmp" "$_f" 2>/dev/null || { rm -f "$_tmp" 2>/dev/null; return 1; }
  chmod 600 "$_f" 2>/dev/null
  return 0
}

cuidar_drive() {
  _c="$ESTADO/gdrive_credentials.json"
  [ -s "$_c" ] || { say "no hay credencial de Drive que cuidar"; return 1; }
  for _bin in "$PREFIXO/drive-oauth" "$PREFIXO/md-drive-oauth"; do
    if [ -x "$_bin" ]; then
      if "$_bin" refresh --credentials "$_c" >/dev/null 2>&1; then
        say "credencial Drive refrescada via Rust nativo ($_bin)"
        return 0
      fi
    fi
  done
  _CURL="$(command -v curl 2>/dev/null || true)"
  if [ -z "$_CURL" ] && [ -x "/data/data/com.termux/files/usr/bin/curl" ]; then
    export LD_LIBRARY_PATH="/data/data/com.termux/files/usr/lib:${LD_LIBRARY_PATH:-}"
    export CURL_CA_BUNDLE="/data/data/com.termux/files/usr/etc/tls/cert.pem"
    _CURL="/data/data/com.termux/files/usr/bin/curl"
  elif [ -z "$_CURL" ] && [ -x "/data/user/0/com.agy/files/usr/bin/curl" ]; then
    _CURL="/data/user/0/com.agy/files/usr/bin/curl"
  fi
  [ -n "$_CURL" ] || { say "sin drive-oauth ni curl: no se puede refrescar"; return 1; }
  _cid="$(leer_json "$_c" client_id)"
  _sec="$(leer_json "$_c" client_secret)"
  _rt="$(leer_json "$_c" refresh_token)"
  [ -n "$_rt" ] || { say "la credencial no tiene refresh_token"; return 1; }
  _r="$("$_CURL" -fsSL --max-time 25 -X POST "https://oauth2.googleapis.com/token" \
        -d "client_id=$_cid" -d "client_secret=$_sec" -d "refresh_token=$_rt" \
        -d "grant_type=refresh_token" 2>/dev/null)"
  if printf '%s' "$_r" | grep -q '"access_token"'; then
    _nuevo="$(printf '%s' "$_r" | tr ',' '\n' | sed -n 's/.*"refresh_token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
    if [ -n "$_nuevo" ] && [ "$_nuevo" != "$_rt" ]; then
      if guardar_credencial "$_c" "$_nuevo"; then
        say "Google ha rotado el refresh_token: guardado (0600, con .bak)"
      else
        say "Google ha rotado el refresh_token pero no se pudo guardar"
      fi
    else
      say "la credencial de Drive sigue viva (sha16 $(sha16 "$_c"))"
    fi
    return 0
  fi
  if printf '%s' "$_r" | grep -q 'invalid_grant'; then
    say "la credencial de Drive esta REVOCADA (invalid_grant): hay que renovarla a mano"
  else
    say "no se pudo refrescar la credencial (sin red o error de Google)"
  fi
  return 1
}

# --- 3) the status of the credentials for the nodes ------------------------
publicar_credenciales() {
  _c="$ESTADO/gdrive_credentials.json"
  _g="$PREFIXO/.gh_token"
  _d="false"; _gh="false"
  [ -s "$_c" ] && _d="true"
  [ -s "$_g" ] && _gh="true"
  _json="{\"drive\":{\"ok\":$_d},\"github\":{\"ok\":$_gh}}"
  printf '%s\n' "$_json" > "$ESTADO/credenciales.json" 2>/dev/null
  chmod 600 "$ESTADO/credenciales.json" 2>/dev/null
  _pub="$PREFIXO/channel-publish"
  if [ -x "$_pub" ]; then
    "$_pub" --state-dir "$ESTADO" --campo "credenciales=$_json" >/dev/null 2>&1 && \
      say "estado de las credenciales publicado en el canal"
  fi
}

case "${1:-}" in
  --status)
    [ -f "$STATUS_FILE" ] && cat "$STATUS_FILE"
    exit 0 ;;
  --help|-h)
    sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
    exit 0 ;;
esac

{
  printf 'ts=%s\n' "$(date '+%Y-%m-%dT%H:%M:%S%z' 2>/dev/null)"
  printf 'shim=%s\n' "$(instalar_shim >/dev/null 2>&1 && echo ok || echo fallo)"
  printf 'drive=%s\n' "$(cuidar_drive >/dev/null 2>&1 && echo ok || echo pendiente)"
  printf 'credenciales=%s\n' "$(publicar_credenciales >/dev/null 2>&1 && echo ok || echo fallo)"
} > "$STATUS_FILE" 2>/dev/null

say "pasada completa"
exit 0
