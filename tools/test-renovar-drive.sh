#!/usr/bin/env bash
# ===========================================================================
# test-renovar-drive.sh — banco del script que RENUEVA el token de Drive
# ===========================================================================
# POR QUÉ existe este banco: `tools/renovar-drive.sh` es el ÚNICO camino que
# hay para dejar el móvil con acceso a Drive sin ADB (que está bloqueado a
# nivel de `adbd`).  Si este script se rompe, el jefe se queda sin telemetría
# y sin poder arreglarlo desde fuera.  Un script que habla con Google por
# HTTP necesita pruebas de sus cuatro ramas: sin credencial, el flujo pegando el
# código, el flujo automático (device code), el cliente que NO admite device
# code y el intercambio que falla.
#
# El banco usa un `curl` FALSO (en el PATH) que imita a Google:
#   * device/code      -> device_code + user_code + verification_url
#   * token (device)   -> authorization_pending ... y luego OK
#   * token (code)     -> refresh_token nuevo
#   * token (refresh)  -> access_token
#   * drive/v3/files   -> la lista de ficheros
#
# Se prueba, además, que el secreto NUNCA se imprime (ni el refresh_token
# nuevo, ni el client_secret, ni el token de acceso): sólo su huella.
#
# Uso: bash tools/test-renovar-drive.sh
# ===========================================================================
set -uo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
LAB="${MD_LAB_BASE:-/tmp/md-lab-renovar}"
SCRIPT="$RAIZ/tools/renovar-drive.sh"

OK=0
FALLO=0
CASOS=0

# Los marcadores: si alguno aparece en la salida, el script ha filtrado un
# secreto y el banco falla.
REF="${MD_LAB_REFRESH:-REFRESH_MARCADOR_1234567890}"
SEC="${MD_LAB_SECRET:-SECRETO_MARCADOR_9876543210}"
ACC="${MD_LAB_ACCESS:-ACCESO_MARCADOR_5555555555}"
# Los marcadores se EXPORTAN: el curl falso los usa para fabricar las
# respuestas de Google, y el banco los busca en la salida (para comprobar
# que el script NO los imprime).
export MD_LAB_REFRESH="$REF" MD_LAB_ACCESS="$ACC" MD_LAB_SECRET="$SEC"

say()  { printf '\n== %s ==\n' "$*"; }
ok()   { OK=$((OK + 1)); printf '  OK    %s\n' "$*"; }
mal()  { FALLO=$((FALLO + 1)); printf '  FALLO %s\n' "$*"; }
res()  { CASOS=$((CASOS + 1)); }

# --- el curl FALSO ----------------------------------------------------------
mkdir -p "$LAB/bin"
cat > "$LAB/bin/curl" <<'FAKE'
#!/bin/sh
# Falso de curl para el banco: imita a Google (device code, token, files).
# Los knobs (env) deciden qué responde:
#   MD_LAB_DEVICE=invalid_client  -> el device code NO sirve (cliente WEB)
#   MD_LAB_CODE=redirect_uri_mismatch -> el intercambio del code falla
#   MD_LAB_REFRESH=invalid_grant  -> el refresh_token nuevo no sirve
url=""
form=""
skip=""
while [ $# -gt 0 ]; do
  case "$1" in
    --data-urlencode) shift; form="$form&$1" ;;
    -H) shift; skip=1 ;;
    -X|-w|-o) shift ;;
    http*://*) url="$1" ;;
  esac
  skip=0
  shift
done
case "$url" in
  *device/code*)
    if [ "${MD_LAB_DEVICE:-ok}" = "invalid_client" ]; then
      printf '{"error":"invalid_client","error_description":"Invalid client type."}'
    else
      printf '{"device_code":"DEVICECODE_MARCADOR","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_in":1800,"interval":1}'
    fi
    exit 0
    ;;
  *oauth2.googleapis.com/token*)
    # La RED CAE (sin salida a internet, DNS, TLS...): curl no llega.
    if [ "${MD_LAB_RED:-}" = "caida" ]; then
      printf 'curl: (6) Could not resolve host: oauth2.googleapis.com' >&2
      exit 6
    fi
    case "$form" in
      *grant_type=urn:ietf:params:oauth:grant-type:device_code*)
        # Primero "pending", luego OK (el movil va sonriendo con cada intento).
        _c="${MD_LAB_PENDING_FILE:-/dev/null}"
        _n=0
        [ -f "$_c" ] && _n=$(cat "$_c" 2>/dev/null)
        _n=$((_n + 1))
        printf '%s' "$_n" > "$_c" 2>/dev/null
        if [ "$_n" -lt 3 ]; then
          printf '{"error":"authorization_pending","error_description":"waiting"}'
        else
          printf '{"access_token":"%s","expires_in":3599,"refresh_token":"%s","token_type":"Bearer"}' \
            "${MD_LAB_ACCESS:-ACCESO_MARCADOR}" "${MD_LAB_REFRESH:-REFRESH_MARCADOR}"
        fi
        ;;
      *grant_type=authorization_code*)
        if [ "${MD_LAB_CODE:-ok}" = "redirect_uri_mismatch" ]; then
          printf '{"error":"redirect_uri_mismatch","error_description":"Bad Request"}'
        else
          printf '{"access_token":"%s","expires_in":3599,"refresh_token":"%s","token_type":"Bearer"}' \
            "${MD_LAB_ACCESS:-ACCESO_MARCADOR}" "${MD_LAB_REFRESH:-REFRESH_MARCADOR}"
        fi
        ;;
      *grant_type=refresh_token*)
        if [ "${MD_LAB_REFRESH_FALLO:-}" = "invalid_grant" ]; then
          printf '{"error":"invalid_grant","error_description":"Token has been expired or revoked."}'
        else
          printf '{"access_token":"%s","expires_in":3599,"token_type":"Bearer"}' \
            "${MD_LAB_ACCESS:-ACCESO_MARCADOR}"
        fi
        ;;
      *) printf '{"error":"unsupported_grant_type"}' ;;
    esac
    exit 0
    ;;
  *drive/v3/files*)
    printf '{"files":[{"id":"ID_UNO","name":"uno"},{"id":"ID_DOS","name":"dos"}]}'
    exit 0
    ;;
esac
printf '{"error":"unknown_url"}'
exit 0
FAKE
chmod 755 "$LAB/bin/curl"

# --- helpers ----------------------------------------------------------------
preparar() {
  # Crea un laboratorio limpio con una credencial (o sin ella).
  rm -rf "$LAB/work"
  mkdir -p "$LAB/work/state"
  CRED="$LAB/work/state/gdrive_credentials.json"
  if [ "${1:-con}" = "con" ]; then
    printf '{"type":"authorized_user","client_id":"CLIENTE_MARCADOR_1234","client_secret":"%s","refresh_token":"REF_VIEJO_MARCADOR"}' \
      "$SEC" > "$CRED"
    chmod 600 "$CRED"
  fi
  OUT="$LAB/work/salida.txt"
}

ejecutar() {
  # Ejecuta el script con el curl falso; $@ = args extra.
  # La entrada se toma de $PIPE_IN (lo que "pega" el jefe).
  : > "$OUT"
  if [ -n "${PIPE_IN:-}" ]; then
    printf '%s\n' "$PIPE_IN" | env PATH="$LAB/bin:$PATH" MD_LAB_PENDING_FILE="$LAB/work/pending" \
      sh "$SCRIPT" "$@" > "$OUT" 2>&1
  else
    env PATH="$LAB/bin:$PATH" MD_LAB_PENDING_FILE="$LAB/work/pending" \
      sh "$SCRIPT" "$@" > "$OUT" 2>&1
  fi
  return $?
}

sin_secreto() {
  if grep -qF "$1" "$OUT" 2>/dev/null; then
    mal "NO se filtra el secreto [$2]"
  else
    ok "no se filtra el secreto ($2)"
  fi
}

# =============================================================================
say "caso 1: sin credencial en ningun sitio -> dice DONDE la espera"
# =============================================================================
res
preparar sin
ejecutar
if [ $? -ne 0 ] && grep -q "no encuentro la credencial" "$OUT"; then
  ok "falla y explica dónde espera el fichero"
else
  mal "debería fallar diciendo dónde espera la credencial"
fi
if grep -q "gdrive_credentials.json" "$OUT"; then
  ok "nombra el fichero que espera"
else
  mal "no nombra el fichero que espera"
fi

# =============================================================================
say "caso 2: modo 'pega' -> renueva y escribe 0600"
# =============================================================================
res
preparar
PIPE_IN="4/0CODIGO_PEGADO_MARCADOR" ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "4/0CODIGO_PEGADO_MARCADOR" "$OUT"; then
  mal "el código pegado NO debería imprimirse"
else
  ok "el código pegado no se imprime"
fi
if grep -q "LISTO" "$OUT"; then
  ok "dice que está listo"
else
  mal "no dice que está listo"
fi
if [ "$(stat -c '%a' "$CRED" 2>/dev/null)" = "600" ]; then
  ok "la credencial queda 0600"
else
  mal "la credencial NO queda 0600 ($(stat -c '%a' "$CRED" 2>/dev/null))"
fi
if grep -q "CLIENTE_MARCADOR_1234" "$CRED" && grep -q "\"type\":\"authorized_user\"" "$CRED"; then
  ok "conserva el client_id y el tipo"
else
  mal "no conserva el client_id o el tipo"
fi
if grep -q "$REF" "$CRED"; then
  ok "guarda el refresh_token NUEVO"
else
  mal "no guarda el refresh_token nuevo"
fi
sin_secreto "$REF" "refresh_token nuevo"
sin_secreto "$SEC" "client_secret"
sin_secreto "$ACC" "token de acceso"
if grep -q "Drive responde: 2" "$OUT"; then
  ok "comprueba que Drive responde"
else
  mal "no comprueba que Drive responde"
fi

# =============================================================================
say "caso 3: el fichero NO se toca si el token nuevo no sirve"
# =============================================================================
res
preparar
cp "$CRED" "$LAB/work/cred.antigua"
PIPE_IN="4/0CODIGO" MD_LAB_REFRESH_FALLO=invalid_grant ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" -ne 0 ]; then
  ok "falla (rc!=0)"
else
  mal "debería fallar si el token nuevo no sirve"
fi
if grep -qi "no se ha tocado" "$OUT"; then
  ok "dice que el fichero viejo sigue intacto"
else
  mal "no dice que el fichero viejo sigue intacto"
fi
if cmp -s "$CRED" "$LAB/work/cred.antigua"; then
  ok "la credencial vieja NO se ha tocado"
else
  mal "la credencial se ha tocado con un token que no sirve"
fi

# =============================================================================
say "caso 4: cliente WEB (device code NO sirve) -> cae al modo 'pega'"
# =============================================================================
res
preparar
PIPE_IN="4/0CODIGO" MD_LAB_DEVICE=invalid_client ejecutar --cred="$CRED" --modo=dispositivo
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0 tras el cambio de modo"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "invalid_client" "$OUT"; then
  ok "dice LITERALMENTE por qué no sirve el device code"
else
  mal "no dice por qué no sirve el device code"
fi
if grep -q "cambio al modo" "$OUT"; then
  ok "avisa de que cambia al modo 'pega'"
else
  mal "no avisa de que cambia al modo 'pega'"
fi

# =============================================================================
say "caso 5: flujo automático (device code) -> sin pegar nada"
# =============================================================================
res
preparar
ejecutar --cred="$CRED" --modo=dispositivo
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "ABCD-EFGH" "$OUT"; then
  ok "muestra el código que tiene que teclear el jefe"
else
  mal "no muestra el código de usuario"
fi
if grep -q "google.com/device" "$OUT"; then
  ok "muestra la URL de verificación"
else
  mal "no muestra la URL de verificación"
fi
if grep -q "$REF" "$CRED"; then
  ok "guarda el refresh_token nuevo"
else
  mal "no guarda el refresh_token nuevo"
fi
sin_secreto "$REF" "refresh_token (device code)"
sin_secreto "$ACC" "token de acceso (device code)"

# =============================================================================
say "caso 6: redirect_uri no autorizado -> lo dice y sugiere --redirect-uri"
# =============================================================================
res
preparar
PIPE_IN="4/0CODIGO" MD_LAB_CODE=redirect_uri_mismatch ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" -ne 0 ]; then
  ok "falla (rc!=0)"
else
  mal "debería fallar si el redirect_uri no está autorizado"
fi
if grep -q "redirect_uri_mismatch" "$OUT"; then
  ok "nombra el error literal"
else
  mal "no nombra el error literal"
fi
if grep -q "redirect-uri" "$OUT"; then
  ok "sugiere la opción --redirect-uri"
else
  mal "no sugiere la opción --redirect-uri"
fi

# =============================================================================
say "caso 7: sin client_secret (cliente de escritorio) -> funciona igual"
# =============================================================================
res
preparar
printf '{"type":"authorized_user","client_id":"CLIENTE_ESCRITORIO_9999","refresh_token":"REF_VIEJO"}' > "$CRED"
chmod 600 "$CRED"
PIPE_IN="4/0CODIGO" ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "$REF" "$CRED"; then
  ok "guarda el refresh_token nuevo"
else
  mal "no guarda el refresh_token nuevo"
fi

# =============================================================================
say "caso 8: --cred a un fichero que NO existe -> lo dice"
# =============================================================================
res
preparar sin
ejecutar --cred="$LAB/work/state/inexistente.json"
if [ $? -ne 0 ] && grep -q "no existe" "$OUT"; then
  ok "falla diciendo que el fichero no existe"
else
  mal "debería fallar diciendo que el fichero no existe"
fi

# =============================================================================
say "caso 9: hay otra credencial en otro sitio -> avisa"
# =============================================================================
res
preparar
# Se pone una credencial "vieja" en el segundo sitio canonico.
mkdir -p "$LAB/work/com.agy"
printf '{"type":"authorized_user","client_id":"CLIENTE_OTRO_7777","refresh_token":"REF_OTRO"}' \
  > "$LAB/work/com.agy/gdrive_credentials.json"
# El segundo sitio se busca con la env var (asi el laboratorio no toca /data).
export MEGADAEMON_GDRIVE_CREDENTIALS="$LAB/work/com.agy/gdrive_credentials.json"
PIPE_IN="4/0CODIGO" ejecutar --cred="$CRED" --modo=pega
unset MEGADAEMON_GDRIVE_CREDENTIALS
if grep -q "ATENCIÓN" "$OUT" && grep -q "com.agy/gdrive_credentials.json" "$OUT"; then
  ok "avisa de que hay otra credencial con el token viejo"
else
  mal "debería avisar de la otra credencial"
fi

# =============================================================================
say "caso 10: pega la URL ENTERA -> deduce el redirect_uri de ella"
# =============================================================================
res
preparar
# El jefe copia la URL de la barra de direcciones (con su redirect_uri).
PIPE_IN="http://localhost:8080/?code=4/0CODIGO_EN_LA_URL&scope=x" \
  ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "redirect_uri de lo que pegaste: http://localhost:8080" "$OUT"; then
  ok "deduce el redirect_uri de la URL pegada"
else
  mal "no deduce el redirect_uri de la URL pegada"
fi
if grep -q "$REF" "$CRED"; then
  ok "guarda el refresh_token nuevo"
else
  mal "no guarda el refresh_token nuevo"
fi

# =============================================================================
say "caso 11: credencial en formato BONITO (el real) -> la lee igual"
# =============================================================================
res
preparar
# MEASURED (2026-11-30): el fichero REAL de credenciales va pretty-printed:
#   {
#     "account": "",
#     "client_id": "5355...apps.googleusercontent.com",
#     ...
#   }
# Un parser que exija "clave":"valor" sin espacio NO encuentra el client_id.
printf '{\n  "account": "",\n  "client_id": "CLIENTE_BONITO_4321",\n  "client_secret": "%s",\n  "refresh_token": "REF_VIEJO",\n  "type": "authorized_user"\n}\n' \
  "$SEC" > "$CRED"
chmod 600 "$CRED"
PIPE_IN="4/0CODIGO" ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" = "0" ]; then
  ok "termina con rc=0"
else
  mal "debería terminar con rc=0 (salida: $(tail -3 "$OUT" | tr '\n' ' '))"
fi
if grep -q "CLIENTE_BONITO_4321" "$OUT"; then
  ok "lee el client_id del JSON bonito"
else
  mal "no lee el client_id del JSON bonito"
fi
if grep -q "$REF" "$CRED"; then
  ok "guarda el refresh_token nuevo"
else
  mal "no guarda el refresh_token nuevo"
fi

# =============================================================================
say "caso 12: imprime VARIAS URLs de authorization (para probar en orden)"
# =============================================================================
res
preparar
PIPE_IN="4/0CODIGO" ejecutar --cred="$CRED" --modo=pega
_n=$(grep -c "accounts.google.com/o/oauth2/auth?client_id=" "$OUT")
if [ "$_n" -ge 3 ]; then
  ok "imprime $_n URLs de authorization (una por redirect_uri candidato)"
else
  mal "debería imprimir varias URLs (imprimió $_n)"
fi
if grep -q "redirect_uri=http%3A%2F%2Flocalhost$" "$OUT"; then
  ok "la 1a candidata es http://localhost (sin puerto)"
else
  mal "la 1ª candidata no es http://localhost"
fi
if grep -q "redirect_uri_mismatch" "$OUT" || grep -q "prueba la siguiente" "$OUT"; then
  ok "dice qué hacer si Google rechaza la URI"
else
  mal "no dice qué hacer si Google rechaza la URI"
fi

# =============================================================================
say "caso 13: la RED CAE -> lo dice con el error LITERAL y no toca el fichero"
# =============================================================================
res
preparar
cp "$CRED" "$LAB/work/cred.antigua"
PIPE_IN="4/0CODIGO" MD_LAB_RED=caida ejecutar --cred="$CRED" --modo=pega
_rc=$?
if [ "$_rc" -ne 0 ]; then
  ok "falla (rc!=0)"
else
  mal "debería fallar si no hay red"
fi
if grep -q "Could not resolve host" "$OUT"; then
  ok "enseña el error LITERAL de curl"
else
  mal "no enseña el error literal de curl"
fi
if cmp -s "$CRED" "$LAB/work/cred.antigua"; then
  ok "la credencial NO se ha tocado"
else
  mal "la credencial se ha tocado sin red"
fi

# =============================================================================
printf '\n===== BANCO DE RENOVAR-DRIVE: %d escenario(s), %d fallo(s) =====\n' "$CASOS" "$FALLO"
[ "$FALLO" -eq 0 ] || exit 1
exit 0
