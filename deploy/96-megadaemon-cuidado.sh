#!/system/bin/sh
# ---------------------------------------------------------------------------
# 96-megadaemon-cuidado.sh — el CUIDADO AUTOMÁTICO del stack de MegaDaemon.
#
# POR QUÉ EXISTE (petición del jefe, 2026-12-01):
#
#   "que sea fácil, muy fácil, se integre automáticamente en MegaDaemon".
#
#   El stack de MegaDaemon vive en Magisk (/data/adb/service.d), NO en
#   Termux.  MEASURED en el móvil del jefe: el directorio del stack
#   (/data/adb/megadaemon) NO está en el PATH de los entornos de las apps
#   (Antigravity → /data/user/0/com.agy/files/runtime/bin, Termux, ni
#   cualquier otra) ⇒ "tener Antigravity" y "tener el móvil" eran cosas
#   distintas, y el token de Google se quedaba obsoleto sin que nadie se
#   enterase.
#
#   Este script se arranca SOLO con el móvil (Magisk service.d) y:
#     1. deja el SHIM (`megadaemon`) en el PATH de TODOS los entornos que
#        encuentra, para que el stack se pueda usar desde cualquiera de
#        ellos, incluso desde fuera (el shim cae al túnel si no hay root);
#     2. mira la credencial de Google Drive: si el `refresh_token` sigue
#        vivo, refresca y GUARDA el token (Google a veces lo rota: si no se
#        guarda, el fichero se queda con un token muerto);
#     3. publica el ESTADO de las credenciales en el canal, que es lo que
#        leen los nodos (nunca el secreto, sólo ok/sha16).
#
# REGLAS:
#   * NO reinicia el móvil y NO reinstala nada (eso es del instalador).
#   * Es IDEMPOTENTE: se puede ejecutar cada día sin consequence.
#   * Si no hay red, no hace nada destructivo: sólo lo deja dicho.
#   * Los secretos NUNCA se imprimen: sólo su sha16.
#
# Uso:  96-megadaemon-cuidado.sh            (una pasada)
#       96-megadaemon-cuidado.sh --status    (qué ha hecho la última vez)
# ---------------------------------------------------------------------------
set -u

PREFIXO="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
ESTADO="${MEGADAEMON_STATE_DIR:-$PREFIXO/state}"
SERVICED="${MEGADAEMON_SERVICE_D:-/data/adb/service.d}"
LOG="${MEGADAEMON_CUIDADO_LOG:-$PREFIXO/cuidado.log}"
STATUS_FILE="$PREFIXO/cuidado.status"
SHIM_NOMBRE="megadaemon"

# Los PATH de los entornos donde el shim tiene que estar.  Cada uno se
# comprueba de verdad (que exista y se pueda escribir).
SHIM_DIRS=""
for d in \
  "/data/adb/megadaemon/bin" \
  "/data/local/bin" \
  "/data/user/0/com.agy/files/runtime/bin" \
  "/data/user/0/com.agy/files/usr/bin" \
  "/data/user/0/com.agy/files/home/.local/bin" \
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

# --- 1) el shim en todos los entornos ---------------------------------------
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

# --- 2) la credencial de Google ---------------------------------------------
# Escribe el fichero de credenciales de forma ATÓMICA (0600 + .bak).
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
  command -v curl >/dev/null 2>&1 || { say "sin curl: no se puede refrescar"; return 1; }
  _cid="$(leer_json "$_c" client_id)"
  _sec="$(leer_json "$_c" client_secret)"
  _rt="$(leer_json "$_c" refresh_token)"
  [ -n "$_rt" ] || { say "la credencial no tiene refresh_token"; return 1; }
  _r="$(curl -fsSL --max-time 25 -X POST "https://oauth2.googleapis.com/token" \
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

# --- 3) el estado de las credenciales para los nodos ------------------------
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
    sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'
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
