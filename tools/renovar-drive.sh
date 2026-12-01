#!/bin/sh
# ===========================================================================
# renovar-drive.sh — RENUEVA el token de Google Drive EN EL MÓVIL
# ===========================================================================
# POR QUÉ (MEASURED 2026-11-30): el `refresh_token` de Drive está REVOCADO en
# los dos lados (el del móvil y el de `/workspace/md-secrets`): el token de
# Google responde `invalid_grant` ("Token has been expired or revoked").
# ADB está bloqueado a nivel de `adbd`, así que el jefe NO puede empujar un
# fichero nuevo al móvil desde fuera.  Este script renueva el token AHÍ MISMO:
# el móvil pide el código de autorización a Google, el jefe lo aprueba en el
# navegador (con la cuenta que él quiera), y el token nuevo se escribe en el
# MISMO fichero, 0600, sin salir del teléfono.
#
# Principio ya documentado en tools/kernel_backup_drive.sh: la credencial
# nunca pasa por el túnel ni por este repo (que es público).
#
# Uso (desde Termux, en el móvil):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/renovar-drive.sh -o $HOME/renovar.sh
#   su -mm -c "sh $HOME/renovar.sh"
#
# Opciones:
#   --cred=FICHERO      dónde está (y queda) la credencial.  Por defecto se
#                       busca en los sitios canónicos (ver CANDIDATOS).
#   --client-id=ID      cliente OAuth.  Por defecto: el que ya está en el
#                       fichero de credenciales.
#   --client-secret=S   idem para el secreto (no hace falta en modo
#                       `dispositivo`; en modo `pega` sí, si el cliente es WEB).
#   --scope=SCOPE       por defecto: https://www.googleapis.com/auth/drive
#   --modo=MODO         `pega` (por defecto) o `dispositivo`.
#   --redirect-uri=URI  URI de redirección (sólo en modo `pega`).
#   --ayuda
#
# MODO `pega` (por defecto): el script imprime la URL de autorización; el
# jefe la abre en el navegador, aprueba, Google devuelve a `redirect_uri`; de
# ahí se copia el `code` y se pega aquí.  Sirve con un cliente OAuth de tipo
# WEB (que es el nuestro: MEASURED 2026-11-30, el flujo de device code responde
# `invalid_client` / "Invalid client type.").
#
# MODO `dispositivo`: el flujo automático de Google (el móvil da URL y código;
# el jefe teclea el código en su navegador y no hay que pegar nada).  Sólo
# funciona con un cliente OAuth de tipo ESCRITORIO/TV.
#
# LO QUE NUNCA SE IMPRIME: el `refresh_token`, el `client_secret` ni el token
# de acceso.  Del token de acceso sólo se imprime su huella (sha16).
# ===========================================================================
set -u

CRED=""
CID=""
CSEC=""
SCOPE="https://www.googleapis.com/auth/drive"
MODO="pega"
REDIRECTO=""
AYUDA=0

# --- los sitios donde puede estar la credencial ------------------------------
# MEASURED (2026-11-30): el daemon la lee de `$STATE_DIR/gdrive_credentials.json`
# (rust-core/src/google_auth.rs: credentials_path) y, por compatibilidad, de
# la ruta LEGADA (`/data/local/tmp/...`, que Android BORRA al reiniciar) y de
# la de la app (com.agy).  Se prueban en orden.
STATE_DIR="${MEGADAEMON_STATE_DIR:-/data/adb/megadaemon/state}"
CANDIDATOS="${MEGADAEMON_GDRIVE_CREDENTIALS:-}
$STATE_DIR/gdrive_credentials.json
/data/adb/megadaemon/state/gdrive_credentials.json
/data/local/tmp/megadaemon/state/gdrive_credentials.json
/data/user/0/com.agy/files/megadaemon/state/gdrive_credentials.json"

TOKEN_URL="https://oauth2.googleapis.com/token"
DEVICE_URL="https://oauth2.googleapis.com/device/code"
AUTH_URL="https://accounts.google.com/o/oauth2/auth"
DRIVE_URL="https://www.googleapis.com/drive/v3/files"

while [ $# -gt 0 ]; do
  case "$1" in
    --cred=*)          CRED="${1#*=}" ;;
    --client-id=*)     CID="${1#*=}" ;;
    --client-secret=*) CSEC="${1#*=}" ;;
    --scope=*)         SCOPE="${1#*=}" ;;
    --modo=*)          MODO="${1#*=}" ;;
    --redirect-uri=*)  REDIRECTO="${1#*=}" ;;
    --ayuda|-h)        AYUDA=1 ;;
    *) printf 'opción desconocida: %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done

if [ "$AYUDA" = "1" ]; then
  sed -n '2,45p' "$0" | sed 's/^# \{0,1\}//'
  exit 0
fi

# --- utilidades -------------------------------------------------------------
# Extrae un valor STRING de un JSON.
# ⚠️ MEASURED (2026-11-30): el fichero de credenciales REAL va "bonito" (con
# saltos de línea y ESPACIO tras los dos puntos):
#   {\n  "client_id": "5355...apps.googleusercontent.com",\n  ...
# Un parser que exija `"clave":"valor"` (sin espacio) NO encuentra nada y el
# script dice "no sé el client_id".  Por eso se admiten espacios y saltos.
json_str() {
  # $1 = json ; $2 = clave
  printf '%s' "$1" | tr '\n' ' ' | sed -n "s/.*\"$2\"[[:space:]]*:[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p"
}

# Extrae un valor NÚMERO de un JSON.
json_num() {
  printf '%s' "$1" | tr '\n' ' ' | sed -n "s/.*\"$2\"[[:space:]]*:[[:space:]]*\\([0-9][0-9]*\\).*/\\1/p"
}

# Decodifica lo mínimo de un %-encoding (códigos de Google: %2F, %3D, %26).
urldec() {
  printf '%s' "$1" | sed -e 's/%2F/\//g' -e 's/%2f/\//g' -e 's/%3D/=/g' \
                  -e 's/%3d/=/g' -e 's/%26/\&/g' -e 's/%3F/?/g' -e 's/%3f/?/g'
}

# Codifica un valor para meterlo en la query de la URL de autorización.
# El '%' va PRIMERO (si no, se codificaría dos veces).
urlenc() {
  printf '%s' "$1" | sed -e 's|%|%25|g' -e 's|:|%3A|g' -e 's|/|%2F|g' \
                  -e 's| |%20|g' -e 's|?|%3F|g' -e 's|\&|%26|g' -e 's|=|%3D|g'
}

# Huella (sha16) de un secreto: para poder decir "este token" sin verlo.
huella() {
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s' "$1" | sha256sum 2>/dev/null | cut -c1-16
  else
    printf 'sin-sha256sum'
  fi
}

die() {
  printf 'ERROR: %s\n' "$*" >&2
  exit 1
}

# POST al endpoint de token.  Con `client_secret` (clientes WEB) se manda
# TODO de una vez: si no, se hacen DOS peticiones y la primera siempre falla
# (`invalid_client`), que es ruido.
post_token() {
  if [ -n "$CSEC" ]; then
    curl -s -X POST "$TOKEN_URL" \
      --data-urlencode "client_id=$CID" \
      --data-urlencode "client_secret=$CSEC" \
      "$@"
  else
    curl -s -X POST "$TOKEN_URL" \
      --data-urlencode "client_id=$CID" \
      "$@"
  fi
}

# --- 1) DÓNDE ESTÁ (o va a estar) la credencial -----------------------------
_CRED_DADO=0
if [ -n "$CRED" ]; then
  _CRED_DADO=1
  if [ ! -f "$CRED" ]; then
    die "el fichero de credenciales $CRED no existe.
  Si es la primera vez, copia ahí el fichero con client_id y client_secret
  (0600) y vuelve a ejecutar este script."
  fi
else
  _c=""
  while IFS= read -r _line; do
    [ -z "$_line" ] && continue
    if [ -f "$_line" ]; then _c="$_line"; break; fi
  done <<EOF
$CANDIDATOS
EOF
  if [ -z "$_c" ]; then
    die "no encuentro la credencial de Drive.  Se espera en uno de estos sitios:
  \${MEGADAEMON_GDRIVE_CREDENTIALS}
  $STATE_DIR/gdrive_credentials.json
  /data/adb/megadaemon/state/gdrive_credentials.json
  /data/local/tmp/megadaemon/state/gdrive_credentials.json
  /data/user/0/com.agy/files/megadaemon/state/gdrive_credentials.json
Si no existe todavía, copia ahí el fichero de credenciales (con client_id y
client_secret) y vuelve a ejecutar este script."
  fi
  CRED="$_c"
fi

if [ ! -d "$(dirname "$CRED")" ]; then
  die "el directorio de $CRED no existe: créalo antes (mkdir -p) y vuelve a intentarlo"
fi

# --- 2) EL CLIENTE ----------------------------------------------------------
# El `client_id` se lee del propio fichero de credenciales: así se reutiliza
# la MISMA app que ya usa el móvil (que es la que puede escribir en la carpeta
# de Drive).  Si no está, se puede pasar por `--client-id`.
if [ -f "$CRED" ]; then
  _raw=$(cat "$CRED" 2>/dev/null)
  [ -n "$CID" ] || CID=$(json_str "$_raw" client_id)
  [ -n "$CSEC" ] || CSEC=$(json_str "$_raw" client_secret)
fi
[ -n "$CID" ] || die "no sé el client_id: pásalo con --client-id=... o ponlo en $CRED"

printf '== renovar el token de Drive ==\n'
printf 'credencial: %s\n' "$CRED"
printf 'cliente:    %s...%s (client_id)\n' "$(printf '%s' "$CID" | cut -c1-10)" "$(printf '%s' "$CID" | tail -c 9)"
printf 'scope:      %s\n' "$SCOPE"

# --- 3) EL FLUJO ------------------------------------------------------------
REFRESH=""

# MODO `dispositivo`: el automático de Google.
modo_dispositivo() {
  _resp=$(curl -s -X POST "$DEVICE_URL" \
            --data-urlencode "client_id=$CID" \
            --data-urlencode "scope=$SCOPE" 2>&1) || {
    # MEASURED (2026-11-30): el error de curl se queda en la respuesta; si no
    # se enseña, el jefe ve un "curl falló" sin saber por qué (sin red, DNS,
    # TLS...).  Se enseña el texto LITERAL.
    printf 'no se pudo pedir el device code (curl falló): %s\n' \
      "$(printf '%s' "$_resp" | tr '\n' ' ' | cut -c1-200)" >&2
    return 1
  }
  _err=$(json_str "$_resp" error)
  if [ -n "$_err" ]; then
    printf 'el flujo de device code NO sirve con este cliente: %s (%s)\n' \
      "$_err" "$(json_str "$_resp" error_description)" >&2
    return 2
  fi
  _dc=$(json_str "$_resp" device_code)
  _uc=$(json_str "$_resp" user_code)
  _url=$(json_str "$_resp" verification_url)
  _int=$(json_num "$_resp" interval)
  [ -n "$_int" ] || _int=5
  _exp=$(json_num "$_resp" expires_in)
  [ -n "$_exp" ] || _exp=1800
  [ -n "$_dc" ] || { printf 'Google no devolvió device_code\n' >&2; return 1; }

  printf '\n1) abre esta URL en el navegador (con la cuenta que quieras usar para Drive):\n   %s\n' "$_url"
  printf '2) teclea este código cuando te lo pida: %s\n\n' "$_uc"
  printf 'esperando la aprobación (máximo %s s)...\n' "$_exp"

  _i=0
  _lim=$((_exp / _int))
  while [ "$_i" -lt "$_lim" ]; do
    _r=$(post_token \
           --data-urlencode "device_code=$_dc" \
           --data-urlencode "grant_type=urn:ietf:params:oauth:grant-type:device_code" 2>&1)
    _e=$(json_str "$_r" error)
    case "$_e" in
      "")
        _rt=$(json_str "$_r" refresh_token)
        if [ -n "$_rt" ]; then REFRESH="$_rt"; return 0; fi
        printf 'respuesta sin refresh_token: %s\n' "$(printf '%s' "$_r" | cut -c1-120)" >&2
        return 1
        ;;
      authorization_pending) : ;;
      slow_down) _int=$((_int + 5)) ;;
      access_denied) printf 'el jefe ha denegado el acceso\n' >&2; return 1 ;;
      expired_token) printf 'el código ha caducado antes de aprobarse\n' >&2; return 1 ;;
      *) printf 'fallo del flujo: %s (%s)\n' "$_e" "$(json_str "$_r" error_description)" >&2; return 1 ;;
    esac
    sleep "$_int"
    _i=$((_i + 1))
  done
  printf 'se agotó el tiempo del código de autorización\n' >&2
  return 1
}

# MODO `pega`: authorization code; el jefe abre la URL y pega el `code`.
modo_pega() {
  _ru="${REDIRECTO:-http://localhost}"
  # Candidatos: el primero que se pruebe y funcione es el que se acaba
  # usando (de él se deduce el `redirect_uri` al pegar la URL).  Google
  # comprueba el `redirect_uri` ANTES del login y avisa con
  # "redirect_uri_mismatch" si no está autorizado => probando se llega al
  # bueno sin necesidad de mirar la consola de Google Cloud.
  _cands="${REDIRECTO:-}
http://localhost
http://localhost:8080
http://localhost:3000
http://127.0.0.1:8765
http://127.0.0.1"
  _n=0
  _base="client_id=$(urlenc "$CID")"
  _base="$_base&response_type=code"
  _base="$_base&scope=$(urlenc "$SCOPE")"
  _base="$_base&access_type=offline&prompt=consent&state=megadaemon"
  printf '\nAbre ESTA URL en el navegador y aprueba el acceso:\n'
  while IFS= read -r _r; do
    [ -z "$_r" ] && continue
    _n=$((_n + 1))
    printf '  %s) %s?%s&redirect_uri=%s\n' "$_n" "$AUTH_URL" "$_base" "$(urlenc "$_r")"
  done <<EOF
$_cands
EOF
  printf '\n(la 1ª es la que se usa por defecto; si Google dice "redirect_uri_mismatch",\n'
  printf ' prueba la siguiente: son las que se autorizan normalmente)\n'
  printf '\ntras aprobar, COPIA el código de la barra de direcciones (o la URL\n'
  printf 'entera) y pégalo aquí:\n\n'
  printf 'código (pégalo aquí): '
  _in=""
  read _in || _in=""
  _in=$(printf '%s' "$_in" | tr -d '\n')
  if [ -z "$_in" ]; then
    printf 'no se pegó nada\n' >&2
    return 1
  fi
  _code=$(printf '%s' "$_in" | sed -n 's/.*[?&]code=\([^&]*\).*/\1/p')
  if [ -z "$_code" ]; then _code="$_in"; fi
  _code=$(urldec "$_code")
  [ -n "$_code" ] || { printf 'no se pudo sacar el código\n' >&2; return 1; }
  # Si lo pegado era la URL ENTERA, el `redirect_uri` se deduce de ella: así
  # el intercambio usa EXACTAMENTE la misma que la del authorize (Google
  # exige que coincidan, puerto incluido).
  _ru_pegado=$(printf '%s' "$_in" | sed -n 's|^\(https\{0,1\}://[^/?]*\).*|\1|p')
  if [ -n "$_ru_pegado" ] && [ "$_ru_pegado" != "$_ru" ]; then
    printf '  (uso el redirect_uri de lo que pegaste: %s)\n' "$_ru_pegado"
    _ru="$_ru_pegado"
  fi

  _r=$(post_token \
         --data-urlencode "code=$_code" \
         --data-urlencode "grant_type=authorization_code" \
         --data-urlencode "redirect_uri=$_ru" \
         --data-urlencode "access_type=offline" 2>&1)
  _e=$(json_str "$_r" error)
  if [ -n "$_e" ]; then
    printf 'el intercambio falló: %s (%s)\n' "$_e" "$(json_str "$_r" error_description)" >&2
    if [ "$_e" = "redirect_uri_mismatch" ]; then
      printf '  => ese redirect_uri NO está autorizado en el cliente OAuth.\n' >&2
      printf '     Mira los "URIs de redirección autorizados" del cliente en la consola\n' >&2
      printf '     de Google Cloud y pásalo con --redirect-uri=...\n' >&2
    fi
    return 1
  fi
  _rt=$(json_str "$_r" refresh_token)
  if [ -z "$_rt" ]; then
    # Si no es JSON, es que curl falló (red, DNS, TLS): se enseña la
    # respuesta LITERAL en vez de un "no devolvió refresh_token" que miente.
    printf 'Google no devolvió refresh_token.  Respuesta cruda: %s\n' \
      "$(printf '%s' "$_r" | tr '\n' ' ' | cut -c1-240)" >&2
    printf '  (si eso no es JSON, falló la RED: no hay salida a internet, o\n' >&2
    printf '   Google no responde)\n' >&2
    return 1
  fi
  REFRESH="$_rt"
  return 0
}

case "$MODO" in
  dispositivo)
    modo_dispositivo
    _rc=$?
    # MEASURED (2026-11-30): con el cliente WEB de este proyecto el flujo de
    # device code responde `invalid_client` ("Invalid client type") => se cae
    # al modo `pega`, que sí funciona con un cliente web.
    if [ "$_rc" = "2" ]; then
      printf '\n-> cambio al modo "pega" (el cliente OAuth es de tipo WEB)\n\n' >&2
      modo_pega || exit 1
    elif [ "$_rc" != "0" ]; then
      exit 1
    fi
    ;;
  pega)
    modo_pega || exit 1
    ;;
  *)
    die "modo desconocido: $MODO (usa 'pega' o 'dispositivo')"
    ;;
esac

# --- 4) COMPROBAR EL TOKEN NUEVO (ANTES de tocar el fichero) ---------------
# MEASURED (2026-11-30): si se escribe primero y se comprueba después, un
# refresh_token MUERTO deja el móvil peor que antes (el fichero bueno, con el
# token viejo que al menos funcionaba, se pierde).  Así que primero se
# comprueba y sólo después se escribe.
printf '\n-- comprobando el token nuevo --\n'
_vr=$(post_token \
        --data-urlencode "refresh_token=$REFRESH" \
        --data-urlencode "grant_type=refresh_token" 2>&1)
_at=$(json_str "$_vr" access_token)
if [ -z "$_at" ]; then
  printf '  el refresh_token NUEVO no sirve: %s (%s)\n' \
    "$(json_str "$_vr" error)" "$(json_str "$_vr" error_description)" >&2
  printf '  el fichero de credenciales NO se ha tocado (sigue el viejo)\n' >&2
  exit 1
fi
printf '  token de acceso: OK (huella %s)\n' "$(huella "$_at")"

# --- 5) ESCRIBIR LA CREDENCIAL (0600, en el mismo sitio) --------------------
# Se escribe a un temporal y se renombra: si se corta a mitad, el fichero
# viejo (con el token muerto) sigue intacto.
_tmp="${CRED}.nuevo.$$"
{
  printf '{"type":"authorized_user"'
  printf ',"client_id":"%s"' "$CID"
  [ -n "$CSEC" ] && printf ',"client_secret":"%s"' "$CSEC"
  printf ',"refresh_token":"%s"' "$REFRESH"
  printf ',"universe_domain":"googleapis.com"}'
} > "$_tmp" || die "no se pudo escribir $_tmp"
chmod 600 "$_tmp" || die "no se pudo poner 0600 a $_tmp"
mv "$_tmp" "$CRED" || die "no se pudo renombrar $_tmp a $CRED"
printf '\ncredencial escrita: %s (0600, %s B)\n' "$CRED" "$(wc -c < "$CRED" | tr -d ' ')"

# --- 5.b) AVISO: si hay OTRA credencial en otro sitio -----------------------
# MEASURED (2026-11-30): el daemon lee la credencial de `MEGADAEMON_GDRIVE_CREDENTIALS`
# (que el bootstrap pone a `/data/adb/megadaemon/state/...`) y, si esa env var
# no está, del state dir de Android (`/data/user/0/com.agy/files/megadaemon/state`).
# Si existen las DOS, renovar una deja la otra con el token muerto => el
# daemon puede seguir sin acceso.  Se avisa (no se copia el secreto a otro
# sitio por la espalda).
_otras=""
while IFS= read -r _line; do
  [ -z "$_line" ] && continue
  [ "$_line" = "$CRED" ] && continue
  if [ -f "$_line" ]; then _otras="$_otras$_line
"; fi
done <<EOF
$CANDIDATOS
EOF
if [ -n "$_otras" ]; then
  printf '\nATENCIÓN: hay credenciales de Drive en OTRO sitio (con el token viejo):\n'
  printf '%s' "$_otras" | sed 's/^/  /'
  printf '  Si el daemon lee esa, dime cuál y la renuevo:\n'
  printf '    su -mm -c "sh %s --cred=<esa ruta>"\n' "$0"
fi

# --- 6) VERIFICAR QUE DRIVE RESPONDE (sin imprimir el token) ----------------
_list=$(curl -s -H "Authorization: Bearer $_at" "$DRIVE_URL?fields=files(id,name)&pageSize=5" 2>&1)
_n=$(printf '%s' "$_list" | grep -o '"id"' 2>/dev/null | wc -l | tr -d ' ')
printf '  Drive responde: %s fichero(s) en las primeras 5 posiciones\n' "${_n:-?}"
printf '\nLISTO: el móvil vuelve a poder publicar en Drive.\n'
printf '  el daemon NO necesita reinicio: al refreshing (o tras un 401) relee\n'
printf '  este mismo fichero y ya usa el token nuevo.\n'
exit 0
