#!/usr/bin/env sh
# =============================================================================
# md-rescate.sh — EL COMANDO DE RESCATE para un móvil con el Termux averiado.
#
#   sh md-rescate.sh            # TODO: instala, recupera, repara, diagnostica,
#                               #       renueva Drive, arregla el token de GitHub
#   sh md-rescate.sh --solo-auditar   # NO toca nada: diagnóstico puro
#   sh md-rescate.sh --auto           # nunca pregunta (tuberías/CI)
#   sh md-rescate.sh --json           # veredicto final en JSON
#
# LA IDEA: el stack de MegaDaemon vive en Magisk (/data/adb/service.d), NO en
# Termux.  Un Termux averiado no tiene por qué ser un móvil averiado: esto
# sube a root (su), arregla el entorno local SIN RED y luego instala,
# recupera, repara, audita y resuelve las dos credenciales.  NO reinicia.
#
# EL NUDO (MEASURED en el móvil del jefe, 2026-12-01; dossier completo en
# docs/RESCATE-TERMUX.md): `tunnel-watchdog.sh:65` busca cloudflared SÓLO en
# la ruta de Termux, pero el binario está en /data/adb/megadaemon/cloudflared
# => con Termux roto el watchdog no relanza el túnel; y con MAX_LOAD=8 y
# load1=58 tampoco.  El túnel muerto es lo que hace que el móvil "parezca
# caído" (2.194 "connection refused" en tunnel.log).
#
# LA REPARTICIÓN (aquí no se reimplementa nada):
#   * NATIVO (crate megadaemon-forense): `mddoctor` audita, repara, recupera
#     y re-audita (`todo --apply`), y da el forense/testing.
#   * EXISTENTE: deploy/mdo.sh (release por valor), deploy/md-doctor.sh,
#     deploy/recover_channels.sh, tools/renovar-drive.sh.
#   * AQUÍ SOLO: el arranque HTTPS (release/OAuth/GitHub), que hace falta
#     antes de que exista binario nativo, y la reparación del megadaemon.env
#     (CF y MAX_LOAD) que nadie más hace.
#
# GARANTÍAS: ningún secreto se imprime (sólo sha16); `--solo-auditar` no
# escribe nada; un paso que falla no corta el rescate; el código de salida es
# el PEOR de todos (0 OK · 1 avisos · 2 críticos · 3 uso); es idempotente.
# =============================================================================

set -u

# Los argumentos originales: hacen falta para reejecutarse como root.
ARGS_ORIG="$*"

REPO="boolforge/megadaemon"
RAW="https://raw.githubusercontent.com/$REPO/main"

# --- ajustes -----------------------------------------------------------------
PREFIXO="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
SERVICED="${MEGADAEMON_SERVICE_D:-/data/adb/service.d}"
ESTADO="${MEGADAEMON_STATE_DIR:-$PREFIXO/state}"
PUERTO="${MEGADAEMON_PUERTO:-9090}"
ESPERA="${MD_ESPERA:-5}"
SOLO_AUDITAR=0
AUTO=0
SALIDA_JSON=0
HACER_DRIVE=1
HACER_GITHUB=1
PEOR_RC=0
# Techos de tiempo de los pasos que pueden tardar (MEASURED: sin techo, un
# instalador que se queda esperando cuelga el rescate entero).  El banco los
# baja con MD_TECHO_*; en el móvil valen estos.
TECHO_RECUPERAR="${MD_TECHO_RECUPERAR:-240}"
TECHO_INSTALAR="${MD_TECHO_INSTALAR:-420}"
# Cada cuántos segundos se recuerda que el paso sigue trabajando (latido).
# Sin esto, un paso largo deja el terminal mudo y parece colgado.
LATIDO="${MD_LATIDO:-15}"
# Cuánto se espera tras relanzar algo en las estrategias del "a saco".
# El banco lo baja a 0 para que la CI no tarde minutos.
ESPERA_ESTRATEGIA="${MD_ESPERA_ESTRATEGIA:-3}"

log()  { printf '%s\n' "$*"; }
paso() { printf '\n=== %s ===\n' "$*"; }
nota() { printf '    %s\n' "$*"; }
aviso(){ printf '    [AVISO] %s\n' "$*" >&2; }
critico() { printf '    [CRITICO] %s\n' "$*" >&2; }
acumula() {
  # El código de un paso se ACOTA a 0..3 (0 ok · 1 avisos · 2 críticos ·
  # 3 uso).  MEASURED: sin acotar, un paso cortado por el techo de tiempo
  # devolvía 143 (128+SIGTERM) y el veredicto final decía "código 143",
  # que no significa nada para quien lee.
  _rc="$1"
  case "$_rc" in ''|*[!0-9]*) _rc=1 ;; esac
  [ "$_rc" -gt 3 ] && _rc=1
  if [ "$_rc" -gt "$PEOR_RC" ]; then PEOR_RC="$_rc"; fi
}

# --- ayuda (no depende de que el script esté en un fichero) ------------------
for a in "$@"; do
  case "$a" in
    -h|--help)
      cat <<'AYUDA'
md-rescate.sh — rescate completo de un móvil MegaDaemon con el Termux averiado.

  sh md-rescate.sh                 TODO (instala, recupera, repara, audita,
                                   renueva Drive, arregla el token de GitHub)
  sh md-rescate.sh --solo-auditar  no toca nada: diagnóstico puro
  sh md-rescate.sh --auto          nunca pregunta nada
  sh md-rescate.sh --json          veredicto final en JSON
  sh md-rescate.sh --sin-drive     no toca la credencial de Google Drive
  sh md-rescate.sh --sin-github    no toca el token de github.com
  sh md-rescate.sh --espera N      margen para /health (def. 5 s)

NO reinicia el móvil.  Sube a root solo (su) si hace falta.
AYUDA
      exit 0 ;;
  esac
done

while [ $# -gt 0 ]; do
  case "$1" in
    --solo-auditar|--solo) SOLO_AUDITAR=1 ;;
    --auto)                AUTO=1 ;;
    --json)                SALIDA_JSON=1 ;;
    --sin-drive)           HACER_DRIVE=0 ;;
    --sin-github)          HACER_GITHUB=0 ;;
    --espera) shift; ESPERA="${1:-5}" ;;
    --espera=*) ESPERA="${1#*=}" ;;
    *) aviso "opción desconocida: $1 (mira --help)" ;;
  esac
  shift
done

# --- 0) autodetección -------------------------------------------------------
es_movil() { [ -d /data/adb ] || [ -f /system/build.prop ]; }
ES_MOVIL=0; es_movil && ES_MOVIL=1
ES_ROOT=0; [ "$(id -u 2>/dev/null || echo 1)" = "0" ] && ES_ROOT=1
# Ganchos de prueba (el banco falsea un móvil): el script NO cambia de
# comportamiento si no se los pasan.
[ -n "${MEGADAEMON_ES_MOVIL:-}" ] && ES_MOVIL="$MEGADAEMON_ES_MOVIL"
[ -n "${MEGADAEMON_ES_ROOT:-}" ] && ES_ROOT="$MEGADAEMON_ES_ROOT"
TIENE_CURL=0; command -v curl >/dev/null 2>&1 && TIENE_CURL=1
TIENE_WGET=0; command -v wget >/dev/null 2>&1 && TIENE_WGET=1
ARQ="$(uname -m 2>/dev/null || echo '?')"

# El subconjunto de Android no tiene curl ni wget (MEASURED en el propio repo:
# crates/forense/src/net.rs).  Se buscan en los sitios habituales.
if [ "$TIENE_CURL" = "0" ]; then
  for c in /data/data/com.termux/files/usr/bin/curl /system/bin/curl \
           /data/adb/megadaemon/curl; do
    [ -x "$c" ] && { TIENE_CURL=1; CURL_ABS="$c"; break; }
  done
fi
if [ "$TIENE_WGET" = "0" ]; then
  for c in /data/data/com.termux/files/usr/bin/wget /system/bin/wget \
           /data/adb/megadaemon/wget; do
    [ -x "$c" ] && { TIENE_WGET=1; WGET_ABS="$c"; break; }
  done
fi

paso "0. ENTORNO"
nota "movil: $ES_MOVIL   root: $ES_ROOT   arq: $ARQ"
nota "prefijo: $PREFIXO   estado: $ESTADO"
nota "curl: $TIENE_CURL   wget: $TIENE_WGET   red: $( [ "$TIENE_CURL" = 1 ] || [ "$TIENE_WGET" = 1 ] && echo posible || echo 'sin descargador')"

# --- dónde escribir los temporales -------------------------------------------
# MEASURED (2026-12-01, móvil del jefe): en Android NO existe /tmp (ni /data/tmp)
# y, al subir con `su`, el TMPDIR de Termux puede no venir.  Un `> /tmp/...`
# falla y el paso se cae.  Aquí se busca el PRIMER directorio que exista Y sea
# escribible, y se comprueba de verdad (se crea un fichero dentro).
DIR_TMP=""
for _d in "${TMPDIR:-}" /data/data/com.termux/files/usr/tmp /data/local/tmp \
          /tmp "${HOME:-}" .; do
  [ -n "$_d" ] || continue
  [ -d "$_d" ] && [ -w "$_d" ] || continue
  if : > "$_d/.md-rescate.$$.probe" 2>/dev/null; then
    rm -f "$_d/.md-rescate.$$.probe" 2>/dev/null
    DIR_TMP="$_d"
    break
  fi
done

# --- subir a root (sin root no se toca /data/adb) ----------------------------
# MEASURED: si `su` NO da root (lo deniega el usuario), el script se re-escalaba
# en bucle para siempre.  El marcador MD_RESCATE_RAIZ lo impide: una vez
# intentada la escalada, no se vuelve a intentar.
if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "0" ] && [ -z "${MD_RESCATE_RAIZ:-}" ]; then
  if command -v su >/dev/null 2>&1; then
    _yo="${DIR_TMP:-.}/md-rescate.$$.sh"
    if [ -f "$0" ] && [ -r "$0" ]; then cp "$0" "$_yo"; else
      # llegó por tubería: se copia a disco lo que se pueda leer de $0
      cat "$0" > "$_yo" 2>/dev/null || true
    fi
    if [ -s "$_yo" ]; then
      chmod 755 "$_yo" 2>/dev/null || true
      nota "subiendo a root (su)..."
      MD_RESCATE_RAIZ=1 exec su -c "MD_RESCATE_RAIZ=1 sh $_yo $ARGS_ORIG"
    fi
    aviso "no me puedo copiar a disco para subir a root"
    aviso "bájalo a un fichero y ejecútalo así:"
    aviso "  curl -fsSL <url> -o \"\$HOME/md-rescate.sh\" && su -c \"sh \$HOME/md-rescate.sh\""
  else
    aviso "no hay 'su': sin root no se puede tocar /data/adb"
  fi
fi

# --- utilidades --------------------------------------------------------------
descargar() {
  # descargar URL DESTINO ; 0 = ok.  Verifica que el fichero no está vacío.
  _u="$1"; _d="$2"
  [ -n "$_u" ] && [ -n "$_d" ] || return 1
  if [ "$TIENE_CURL" = "1" ]; then
    if [ -n "${CURL_ABS:-}" ]; then "$CURL_ABS" -fsSL --retry 3 --connect-timeout 15 --max-time 120 -o "$_d" "$_u" 2>/dev/null
    else curl -fsSL --retry 3 --connect-timeout 15 --max-time 120 -o "$_d" "$_u" 2>/dev/null; fi
  elif [ "$TIENE_WGET" = "1" ]; then
    if [ -n "${WGET_ABS:-}" ]; then "$WGET_ABS" -q -T 30 -O "$_d" "$_u" 2>/dev/null
    else wget -q -T 30 -O "$_d" "$_u" 2>/dev/null; fi
  else
    return 1
  fi
  [ -s "$_d" ]
}

sha16() { sha256sum "$1" 2>/dev/null | cut -c1-16; }

# Ejecuta un comando y MUESTRA su salida sin perder el código de salida.
# MEASURED: con `cmd | sed` el `$?` es el de `sed` (siempre 0) => el veredicto
# mentía.  Aquí se captura la salida primero y el estado después.
#
# MEASURED (2026-12-01, móvil del jefe): con `salida=$(cmd 2>&1)` la salida se
# BUFFERIZA hasta que el comando TERMINA.  La fase de instalación tarda
# MINUTOS (14 MB que descomprimir e instalar en un móvil saturado, load1=58)
# => el terminal se quedaba en silencio y el rescate PARECÍA COLGADO.  Aquí la
# salida se vuelca EN VIVO, con un latido cada 15 s para que se vea que sigue
# trabajando.
#
# MEASURED 2: el volcado va por LÍNEAS (no por bytes) para no partir una línea
# por la mitad.  La última línea puede llegar sin `\n` (un instalador que
# muere a media frase): `wc -l` NO la cuenta, así que el volcado final no
# puede fiarse del recuento y tiene que volcar el resto entero.
#
# MEASURED 3: `TECHO` es el presupuesto de segundos.  El kit de canales espera
# hasta 150 s a que aparezca la URL del túnel y el instalador tiene su propio
# health-check (120 s): en un rescate, esperar sin límite NO vale.  Cuando el
# techo vence se CORTA el paso y se sigue (no se cuelga el rescate entero).
TECHO=""
VISTOS=0
IMPRESO=0
FICH_TMP=""

_vuelca() {
  # Vuelca lo NUEVO del fichero de salida (por líneas) e indenta.
  IMPRESO=0
  [ -n "$FICH_TMP" ] || return 0
  [ -f "$FICH_TMP" ] || return 0
  _vc=$(wc -l < "$FICH_TMP" 2>/dev/null)
  case "$_vc" in ''|*[!0-9]*) _vc=0 ;; esac
  if [ "$_vc" -gt "$VISTOS" ]; then
    sed -n "$((VISTOS + 1)),${_vc}p" "$FICH_TMP" 2>/dev/null | sed 's/^/    /'
    VISTOS=$_vc
    IMPRESO=1
  fi
  return 0
}

_vuelca_final() {
  # El resto ENTERO: aquí cabe la última línea sin `\n`, que `wc -l` no cuenta.
  IMPRESO=0
  [ -n "$FICH_TMP" ] || return 0
  [ -f "$FICH_TMP" ] || return 0
  sed -n "$((VISTOS + 1)),\$p" "$FICH_TMP" 2>/dev/null | sed 's/^/    /'
  # Si lo último no era un salto de línea, se añade: si no, el siguiente
  # mensaje (o el latido) sale pegado a la línea anterior.
  if [ -s "$FICH_TMP" ]; then
    _nl=$(tail -c 1 "$FICH_TMP" 2>/dev/null | wc -l 2>/dev/null)
    case "$_nl" in ''|*[!0-9]*) _nl=1 ;; esac
    [ "$_nl" = "0" ] && printf '\n'
  fi
  return 0
}

correr() {
  # $@ = comando.  Muestra su salida EN VIVO y devuelve su código de salida.
  # SIN techo de tiempo.
  TECHO=""
  _correr "$@"
}

correr_con_limite() {
  # $1 = techo en segundos; el resto = comando.
  TECHO="$1"; shift
  _correr "$@"
}

_correr() {
  # El cuerpo de verdad.  `TECHO` (vacío = sin techo) lo pone el llamante.
  if [ -z "$FICH_TMP" ]; then
    # Sin sitio donde escribir (no debería pasar): modo ANTIGUO, bufferizado.
    # Es peor (parece un cuelgue), pero no se cae el paso.
    _buf="$("$@" 2>&1)"
    _rc=$?
    [ -n "$_buf" ] && printf '%s\n' "$_buf" | sed 's/^/    /'
    return $_rc
  fi
  VISTOS=0
  _t0=$(date +%s 2>/dev/null || echo 0)
  _tini=$_t0
  _cortado=0
  "$@" > "$FICH_TMP" 2>&1 &
  _pid=$!
  # El techo se comprueba AQUÍ, en el propio bucle (que gira cada segundo):
  # así no hace falta ningún proceso en segundo plano y no queda ningún
  # `sleep` huérfano por el camino (MEASURED: con un guardián aparte, los
  # `sleep` del techo se quedaban vivos al terminar el paso).
  while kill -0 "$_pid" 2>/dev/null; do
    _vuelca
    _ahora=$(date +%s 2>/dev/null || echo 0)
    if [ -n "$TECHO" ] && [ $((_ahora - _tini)) -ge "$TECHO" ]; then
      _cortado=1
      kill "$_pid" 2>/dev/null
      # Si el paso ignora el SIGTERM, se le acaba la paciencia (3 s) y se
      # le mata.  Un paso bien portado muere enseguida: sin penalización.
      _n=0
      while [ "$_n" -lt 3 ] && kill -0 "$_pid" 2>/dev/null; do
        sleep 1
        _n=$((_n + 1))
      done
      kill -9 "$_pid" 2>/dev/null
      break
    fi
    if [ "$IMPRESO" = "0" ] && [ $((_ahora - _t0)) -ge "$LATIDO" ]; then
      if [ -n "$TECHO" ]; then
        printf '    ...sigue (%ss, techo %ss)\n' "$((_ahora - _t0))" "$TECHO"
      else
        printf '    ...sigue (%ss)\n' "$((_ahora - _t0))"
      fi
      _t0=$_ahora
    fi
    sleep 1
  done
  wait "$_pid" 2>/dev/null
  _rc=$?
  _vuelca_final
  if [ "$_cortado" = "1" ]; then
    printf '    [AVISO] el paso se paso del tiempo (techo %ss): se corta\n' "$TECHO" >&2
  elif [ "$_rc" -ge 128 ] && [ -n "$TECHO" ]; then
    printf '    [AVISO] el paso se paso del tiempo (techo %ss): se corta\n' "$TECHO" >&2
  fi
  return $_rc
}

# Fija una clave en un fichero KEY=VALUE sin `sed -i` (que no es igual en
# toybox, busybox ni GNU): se reescribe el fichero entero.
set_env() {
  _f="$1"; _k="$2"; _v="$3"
  [ -f "$_f" ] || : > "$_f"
  _tmp="$_f.rescate.$$"
  if grep -q "^$_k=" "$_f" 2>/dev/null; then
    sed "s|^$_k=.*|$_k=$_v|" "$_f" > "$_tmp" 2>/dev/null || : > "$_tmp"
  else
    cp "$_f" "$_tmp" 2>/dev/null || : > "$_tmp"
    printf '%s=%s\n' "$_k" "$_v" >> "$_tmp"
  fi
  cat "$_tmp" > "$_f" 2>/dev/null || true
  rm -f "$_tmp" 2>/dev/null || true
}

leer_json() {
  # leer_json FICHERO CLAVE  -> valor (o vacío).  Sin jq: es un campo simple.
  [ -f "$1" ] || return 1
  tr -d '\n' < "$1" | sed -n 's/.*"'"$2"'"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1
}

preguntar() {
  # preguntar TEXTO -> respuesta por /dev/tty (el stdin puede ser un tubo)
  _p="$1"
  if [ -r /dev/tty ]; then
    printf '%s' "$_p" > /dev/tty
    IFS= read -r _r < /dev/tty 2>/dev/null || _r=""
    printf '%s\n' "$_r"
  else
    printf '%s' "$_p"
    IFS= read -r _r 2>/dev/null || _r=""
    printf '%s\n' "$_r"
  fi
}

# --- el portón, PERSISTENTE --------------------------------------------------
# MEASURED (2026-12-01): el portón se quedaba en $HOME (que en Android es
# TEMPORAL) o en /data/local/tmp (que Android borra al reiniciar).  Con eso,
# la Web UI (`/api/rescate`) no encontraba nada que lanzar y el rescate sólo
# se podía repetir pegando el comando a mano.
#
# Aquí se copia el portón a `<prefijo>/md-rescate.sh`, que sí sobrevive al
# reinicio (es el directorio que usa Magisk/service.d).  Con eso, el mismo
# comando que se pegó una vez se puede lanzar DESDE EL NAVEGADOR.
#
# Con el cuidado de no copiarse encima de sí mismo (la Web UI lo invoca
# DESDE ahí: un `cp` a sí mismo lo truncaría a cero).
instalar_porton_persistente() {
  _yo="$1"
  _dest="$PREFIXO/md-rescate.sh"
  [ -n "$_yo" ] && [ -f "$_yo" ] || return 1
  [ "$_yo" = "$_dest" ] && return 0
  mkdir -p "$PREFIXO" 2>/dev/null || return 1
  if cp "$_yo" "$_dest.nuevo" 2>/dev/null; then
    chmod 755 "$_dest.nuevo" 2>/dev/null || true
    if mv -f "$_dest.nuevo" "$_dest" 2>/dev/null; then
      nota "portón instalado en $_dest (persistente: la web UI puede lanzarlo)"
      return 0
    fi
  fi
  rm -f "$_dest.nuevo" 2>/dev/null
  return 1
}

# --- 1) el entorno local: lo que NO necesita red -----------------------------
# Éste es el núcleo del rescate de un Termux averiado: el móvil tiene que
# funcionar aunque Termux esté muerto y aunque no haya red.
paso "1. REPARAR EL ENTORNO LOCAL (sin red)"
if [ "$SOLO_AUDITAR" = "1" ]; then
  nota "omitido (--solo-auditar no escribe nada)"
elif [ "$ES_MOVIL" != "1" ]; then
  nota "no es un móvil: no se toca /data/adb"
else
  if [ "$ES_ROOT" != "1" ]; then
    critico "sin root: no se puede reparar /data/adb"
    acumula 2
  else
    mkdir -p "$PREFIXO" "$ESTADO" 2>/dev/null || true
    ENVF="$PREFIXO/megadaemon.env"
    mkdir -p "$(dirname "$ENVF")" 2>/dev/null || true
    [ -f "$ENVF" ] || : > "$ENVF"

    # (0) el portón se queda en el prefijo (persistente).  Con esto, la Web UI
    #     puede lanzar el rescate sin que nadie pegue el comando a mano.
    if instalar_porton_persistente "$0"; then
      :
    else
      aviso "no se pudo dejar el portón en $PREFIXO (la web UI no podrá lanzarlo)"
      acumula 1
    fi

    # (a) el prefijo: el móvil real usa /data/adb/megadaemon (PERSISTENTE).
    #     /data/local/tmp se BORRA al reiniciar (MEASURED, lo dice el propio repo).
    set_env "$ENVF" MEGADAEMON_STATE_DIR "$ESTADO"
    set_env "$ENVF" MEGADAEMON_LISTEN "127.0.0.1:$PUERTO"

    # (b) CLOUDFLARED: el watchdog mira SÓLO en la ruta de Termux
    #     (tunnel-watchdog.sh:65).  Con Termux roto, el watchdog no puede
    #     relanzar el túnel.  Se le da la ruta REAL, que además existe.
    CF_REAL=""
    for c in "$PREFIXO/cloudflared" /data/data/com.termux/files/usr/bin/cloudflared \
             /data/local/tmp/megadaemon/cloudflared; do
      [ -x "$c" ] && { CF_REAL="$c"; break; }
    done
    if [ -n "$CF_REAL" ]; then
      set_env "$ENVF" CF "$CF_REAL"
      nota "CF -> $CF_REAL (MEASURED: el watchdog sólo miraba en Termux)"
    else
      aviso "no encuentro cloudflared: el watchdog no podrá relanzar el túnel"
      acumula 1
    fi

    # (c) MAX_LOAD: con el guard de 8 y load1=58 el watchdog NUNCA recupera
    #     el túnel (MEASURED en tunnel-watchdog.log).  Se sube el listón.
    set_env "$ENVF" MAX_LOAD 64
    nota "MAX_LOAD=64 (antes 8: con load1=58 no relanzaba el túnel)"

    # (d) el tope de RSS del daemon: el supervisor lo mataba al crecer.
    set_env "$ENVF" MEGADAEMON_DAEMON_RSS_MAX_KB 393216
    nota "tope de RSS del daemon -> 384 MB (antes 200 MB)"

    # (e) la URL del túnel: "api.trycloudflare.com" NO es un túnel (es la API
    #     de Cloudflare) y el watchdog la daba por VIVA con un 403.
    for u in "$PREFIXO/tunnel.url" "$ESTADO/tunnel.url"; do
      if [ -f "$u" ]; then
        _v="$(tr -d '\r\n' < "$u" 2>/dev/null)"
        case "$_v" in
          https://api.trycloudflare.com*|"")
            : > "$u" 2>/dev/null || true
            nota "tunnel.url bogus vacío: $_v (no era un túnel)"
            ;;
        esac
      fi
    done

    # (f) el stack en service.d (sobrevive a un reinicio del móvil).
    for s in 97-megadaemon-keeper.sh 98-cloudflared.sh 99-megadaemon.sh; do
      if [ ! -f "$SERVICED/$s" ]; then
        aviso "falta $SERVICED/$s (el stack no arrancará solo al reiniciar)"
        acumula 1
      fi
    done
    nota "megadaemon.env: $(wc -c < "$ENVF" 2>/dev/null | tr -d ' ') bytes"
  fi
fi

# --- 2) las herramientas: de donde salen ------------------------------------
paso "2. HERRAMIENTAS (forense nativo + scripts del repo)"
# MEASURED: `/tmp` no existe en Android; el directorio de trabajo tiene que
# estar en un sitio escribible DE VERDAD (DIR_TMP ya lo ha comprobado).
TRABAJO="${DIR_TMP:-.}/md-rescate.$$"
mkdir -p "$TRABAJO" 2>/dev/null || TRABAJO="."
# El fichero de la salida EN VIVO: en el directorio de trabajo (ya probado).
if : > "$TRABAJO/salida.out" 2>/dev/null; then
  FICH_TMP="$TRABAJO/salida.out"
else
  FICH_TMP=""
  aviso "sin sitio para la salida en vivo: los pasos saldrán a la vez (bufferizados) y parecerán colgados"
fi
# Si el script vive dentro de un repo, se usan sus artefactos (PC).
RAIZ=""
case "$0" in
  */*) RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." 2>/dev/null && pwd)" ;;
esac
MDDOCTOR_BIN=""
# MEASURED (2026-12-01): el orden importa.  El forense que hay en el movil
# puede ser VIEJO (el jefe lo ejecuto a mano desde /data/adb/megadaemon), y
# el binario que acaba de instalar el instalador va a otro sitio.  El
# primero que se usa es el recien descargado de la release, verificado por
# valor: si el rescate dice una cosa del movil, tiene que ser con el
# codigo nuevo.
for c in "${MDDOCTOR:-}" "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" \
         "$PREFIXO/mddoctor" "${RAIZ:+$RAIZ/dist/mddoctor}" \
         "${RAIZ:+$RAIZ/dist/mddoctor-rust-host}" "${RAIZ:+$RAIZ/tools/mddoctor}"; do
  [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
done
if [ -z "$MDDOCTOR_BIN" ] && [ "$TIENE_CURL" = "1" ]; then
  # La release del forense, verificada por valor.
  _tag="$(curl -fsSL --max-time 20 "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null \
          | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
  if [ -n "$_tag" ]; then
    if [ "$ARQ" = "aarch64" ]; then _u="https://github.com/$REPO/releases/download/$_tag/mddoctor-android-arm64"
    else _u="https://github.com/$REPO/releases/download/$_tag/mddoctor"; fi
    if descargar "$_u" "$TRABAJO/mddoctor" && [ -s "$TRABAJO/mddoctor" ]; then
      chmod 755 "$TRABAJO/mddoctor" 2>/dev/null || true
      MDDOCTOR_BIN="$TRABAJO/mddoctor"
      nota "forense descargado de la release $_tag (sha16 $(sha16 "$MDDOCTOR_BIN"))"
    fi
  fi
fi
# Si no hay binario pero hay compilador, se compila el forense de C
# (tools/mddoctor.c): en un PC es la unica forma de tener auditoria
# forense (en el movil esta el asset de la release).
if [ -z "$MDDOCTOR_BIN" ]; then
  CC_BIN=""
  for c in cc gcc clang; do command -v "$c" >/dev/null 2>&1 && { CC_BIN="$c"; break; }; done
  if [ -n "$CC_BIN" ] && descargar "$RAW/tools/mddoctor.c" "$TRABAJO/mddoctor.c"; then
    if "$CC_BIN" -O2 -o "$TRABAJO/mddoctor" "$TRABAJO/mddoctor.c" >/dev/null 2>&1; then
      chmod 755 "$TRABAJO/mddoctor" 2>/dev/null || true
      MDDOCTOR_BIN="$TRABAJO/mddoctor"
      nota "forense compilado aqui ($CC_BIN)"
    fi
  fi
fi
if [ -n "$MDDOCTOR_BIN" ]; then
  nota "forense: $MDDOCTOR_BIN ($("$MDDOCTOR_BIN" --version 2>/dev/null | head -1))"
else
  aviso "no hay forense: no habra auditoria forense (en el movil sale de la release)"
  acumula 1
fi

# El instalador de UNA SOLA descarga (paquete embebido, cero red después).
# (En modo auditoría no se baja: son 14 MB que no se usan.)
if [ "$SOLO_AUDITAR" = "0" ] && [ ! -s "$TRABAJO/autocontenido.sh" ]; then
  if descargar "https://github.com/$REPO/releases/latest/download/megadaemon-movil-autocontenido.sh" \
              "$TRABAJO/autocontenido.sh"; then
    chmod 755 "$TRABAJO/autocontenido.sh" 2>/dev/null || true
    nota "traído: el instalador autocontenido (una descarga)"
  else
    nota "no se pudo traer el autocontenido (se probará con mdo.sh)"
  fi
fi

# Los scripts del repo que hacen el trabajo pesado (se reutilizan, no se
# reimplementan).  Se descargan sueltos: el tarball del repo pesa ~100 MB.
for f in deploy/mdo.sh deploy/md-doctor.sh deploy/recover_channels.sh \
         tools/renovar-drive.sh deploy/96-megadaemon-cuidado.sh; do
  _dest="$TRABAJO/$(basename "$f")"
  [ -s "$_dest" ] && continue
  if descargar "$RAW/$f" "$_dest"; then
    chmod 755 "$_dest" 2>/dev/null || true
    nota "traído: $f"
  else
    nota "no se pudo traer: $f (se sigue sin él)"
  fi
done

# --- el shim: el stack presente en CUALQUIER entorno ------------------------
# MEASURED (2026-12-01, móvil del jefe): el stack de MegaDaemon vive en
# /data/adb/megadaemon (Magisk, root) y ese directorio NO está en el PATH de
# los entornos de las apps: ni en el de Antigravity (/data/user/0/com.agy/
# files/runtime/bin), ni en el de Termux, ni en el de cualquier otra app.
# Por eso "tener Antigravity" y "tener el móvil" son cosas distintas.
#
# El shim es un script POSIX minúsculo que se instala en el PATH de TODOS
# los entornos que encuentra.  Al ejecutarse:
#   1) si el prefijo real es legible => ejecuta el binario de verdad;
#   2) si no (sandbox de app sin root) => sube con `su` y ejecuta de verdad;
#   3) si tampoco => habla con el túnel (curl) => sirve desde FUERA.
SHIM_NOMBRE="megadaemon"
SHIM_DIRS=""
shim_cuerpo() {
  # El contenido del shim.  Se escribe con un 'cat' a fichero (sin `sed -i`:
  # no es portable en toybox) y se instala donde haya PATH.
  cat <<'SHIMEOF'
#!/system/bin/sh
# megadaemon — SHIM: encuentra el stack real de MegaDaemon y lo usa.
#
# MEASURED (2026-12-01): el stack vive en /data/adb/megadaemon (Magisk, root)
# y ese directorio NO está en el PATH de los entornos de las apps (ni en el
# de Antigravity, ni en el de Termux, ni en el de ninguna otra).  Este shim
# se instala en todos esos PATH y lo deja utilizable:
#   1) prefijo legible  -> se ejecuta el binario de verdad;
#   2) sin root         -> `su` y el binario de verdad;
#   3) sin nada de eso  -> el túnel (curl): sirve desde FUERA del móvil.
set -u
PREFIXOS="/data/adb/megadaemon /data/local/tmp/megadaemon ${MEGADAEMON_PREFIX:-}"
STADO=""
for p in $PREFIXOS; do
  [ -n "$p" ] || continue
  if [ -d "$p" ]; then STADO="$p"; break; fi
done

# La URL del túnel: del estado (o del canal).  Con esto el shim sirve
# desde FUERA del móvil (por HTTPS), que es lo que pedía el jefe.
TUNEL="${MEGADAEMON_TUNEL:-}"
if [ -z "$TUNEL" ] && [ -n "$STADO" ]; then
  for u in "$STADO/state/tunnel.url" "$STADO/tunnel.url"; do
    [ -f "$u" ] || continue
    _t="$(tr -d '\r\n' < "$u" 2>/dev/null)"
    case "$_t" in https://*.trycloudflare.com) TUNEL="$_t"; break ;; esac
  done
fi

ver() {
  printf 'megadaemon (shim)\n'
  printf '  prefijo:    %s\n' "${STADO:-<no encontrado>}"
  printf '  root:       %s\n' "$([ "$(id -u 2>/dev/null || echo 1)" = "0" ] && echo si || echo no)"
  printf '  su:         %s\n' "$(command -v su >/dev/null 2>&1 && echo si || echo no)"
  printf '  curl:       %s\n' "$(command -v curl >/dev/null 2>&1 && echo si || echo no)"
  printf '  tunel:      %s\n' "${TUNEL:-<desconocido>}"
}

estado() {
  if [ -n "$STADO" ] && [ -r "$STADO/state/channel.json" ]; then
    printf 'canal (local):\n'; cat "$STADO/state/channel.json" 2>/dev/null; return 0
  fi
  if command -v curl >/dev/null 2>&1 && [ -n "${TUNEL:-}" ]; then
    printf 'salud (por el tunel %s):\n' "$TUNEL"
    curl -fsSL --max-time 15 "$TUNEL/health" 2>/dev/null || printf 'el tunel no responde\n'
    return 0
  fi
  printf 'no hay ni estado local ni tunel: no se puede consultar\n'
  return 1
}

[ $# -gt 0 ] || { ver; exit 0; }
CMD="$1"; shift

case "$CMD" in
  ver|version|--version) ver; exit 0 ;;
  estado|status|health|canal) estado; exit $? ;;
  instalar|install) shift; exec "${MEGADAEMON_SHIM:-/data/adb/megadaemon/megadaemon-shim.sh}" instalar "$@" ;;
esac

# 1) el binario real, si este entorno puede leerlo
for p in $PREFIXOS; do
  [ -n "$p" ] || continue
  for b in "$p/$CMD" "$p/bin/$CMD"; do
    if [ -x "$b" ]; then exec "$b" "$@"; fi
  done
done

# 2) sin acceso directo: con `su` se puede
if command -v su >/dev/null 2>&1; then
  for p in $PREFIXOS; do
    [ -n "$p" ] || continue
    for b in "$p/$CMD" "$p/bin/$CMD"; do
      if [ -e "$b" ]; then exec su -c "'$b' $*" ; fi
    done
  done
fi

# 3) ni local ni root: el túnel (si hay curl y URL)
if command -v curl >/dev/null 2>&1 && [ -n "${TUNEL:-}" ]; then
  case "$CMD" in
    estado|status|health|canal|channel)
      curl -fsSL --max-time 20 "$TUNEL/channel.json" 2>/dev/null && exit 0 ;;
  esac
fi

printf 'megadaemon: no encuentro "%s" (ni en el prefijo, ni con su, ni por el tunel)\n' "$CMD" >&2
exit 127
SHIMEOF
}

shim_dirs() {
  # Los PATH de los entornos que existen en ESTE móvil.  Cada uno es un
  # directorio de verdad: si no existe, no se toca.
  #
  # MD_SHIM_DIRS: el banco falsea el móvil y pasa aquí la lista (con
  # espacios).  Si está puesta, SUSTITUYE a la lista real.
  SHIM_DIRS=""
  if [ -n "${MD_SHIM_DIRS:-}" ]; then
    for d in $MD_SHIM_DIRS; do
      [ -d "$d" ] && [ -w "$d" ] && SHIM_DIRS="$SHIM_DIRS $d"
    done
    return 0
  fi
  for d in \
    "/data/adb/megadaemon/bin" \
    "/data/local/bin" \
    "/data/user/0/com.agy/files/runtime/bin" \
    "/data/user/0/com.agy/files/usr/bin" \
    "/data/user/0/com.agy/files/home/.local/bin" \
    "/data/data/com.termux/files/usr/bin" \
    "/sdcard/megadaemon/bin"; do
    [ -d "$d" ] && [ -w "$d" ] && SHIM_DIRS="$SHIM_DIRS $d"
  done
  # El HOME del que ejecuta esto, si está en el PATH de verdad.
  [ -n "${HOME:-}" ] && [ -d "${HOME}/.local/bin" ] && [ -w "${HOME}/.local/bin" ] && \
    SHIM_DIRS="$SHIM_DIRS ${HOME}/.local/bin"
  [ -n "${HOME:-}" ] && [ -d "${HOME}/bin" ] && [ -w "${HOME}/bin" ] && \
    SHIM_DIRS="$SHIM_DIRS ${HOME}/bin"
}

fase_shim() {
  # Instala el shim en todos los entornos.  Idempotente.
  paso "SHIM: el stack presente en TODOS los entornos"
  shim_dirs
  if [ -z "$SHIM_DIRS" ]; then
    aviso "no hay ningún directorio de PATH escribible: el shim no se instala"
    acumula 1
    return 1
  fi
  _shim_src="$TRABAJO/$SHIM_NOMBRE"
  shim_cuerpo > "$_shim_src" 2>/dev/null
  chmod 755 "$_shim_src" 2>/dev/null
  # Se guarda también junto al stack (para poder reinstallarlo).
  if [ -d "$PREFIXO" ] && [ -w "$PREFIXO" ]; then
    cp -f "$_shim_src" "$PREFIXO/$SHIM_NOMBRE" 2>/dev/null && \
      chmod 755 "$PREFIXO/$SHIM_NOMBRE" 2>/dev/null && \
      nota "shim en $PREFIXO/$SHIM_NOMBRE"
  fi
  # El cuidado automático: se instala en service.d para que, tras cada
  # reinicio, el shim vuelva a estar en todos los entornos y la credencial
  # de Google se refresque sola (MEASURED: el token se quedaba obsoleto y
  # nadie se enteraba).
  if [ -s "$TRABAJO/96-megadaemon-cuidado.sh" ] && [ -d "$SERVICED" ] && [ -w "$SERVICED" ]; then
    if cp -f "$TRABAJO/96-megadaemon-cuidado.sh" "$SERVICED/96-megadaemon-cuidado.sh" 2>/dev/null; then
      chmod 755 "$SERVICED/96-megadaemon-cuidado.sh" 2>/dev/null
      nota "cuidado automático instalado en $SERVICED/96-megadaemon-cuidado.sh"
      # Y se ejecuta ahora (no espera al próximo reinicio).
      correr sh "$SERVICED/96-megadaemon-cuidado.sh"
    else
      aviso "no se pudo instalar el cuidado automático en $SERVICED"
    fi
  fi
  _n=0
  for d in $SHIM_DIRS; do
    if cp -f "$_shim_src" "$d/$SHIM_NOMBRE" 2>/dev/null; then
      chmod 755 "$d/$SHIM_NOMBRE" 2>/dev/null
      nota "shim en $d/$SHIM_NOMBRE"
      _n=$((_n + 1))
    else
      aviso "no se pudo instalar el shim en $d"
    fi
  done
  # Los enlaces a los binarios reales, en el mismo directorio, para que
  # `mddoctor`, `channel-publish`... también estén disponibles.
  _n2=0
  for d in $SHIM_DIRS; do
    for b in mddoctor channel-publish megadaemon-core; do
      [ -x "$PREFIXO/$b" ] || [ -x "$PREFIXO/bin/$b" ] || continue
      _real="$PREFIXO/$b"; [ -x "$_real" ] || _real="$PREFIXO/bin/$b"
      ln -sf "$_real" "$d/$b" 2>/dev/null && _n2=$((_n2 + 1))
    done
  done
  [ "$_n2" -gt 0 ] && nota "$_n2 enlace(s) a los binarios reales"
  nota "en total: $_n entorno(s) con el shim"
  [ "$_n" -gt 0 ] && return 0
  acumula 1
  return 1
}

# --- 3) los canales: PRIMERO recuperar (para que el daemon ya esté vivo) ---
if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  if [ -s "$TRABAJO/recover_channels.sh" ]; then
    paso "3. RECUPERAR: túnel + daemon + URL (antes de instalar: así el instalador encuentra /health respondiendo)"
    # Con el prefijo que usa el móvil de verdad, y con techo de tiempo.
    MEGADAEMON_PREFIX="$PREFIXO" correr_con_limite "$TECHO_RECUPERAR" \
      sh "$TRABAJO/recover_channels.sh"
    acumula $?
  else
    nota "sin recover_channels.sh: se omite la recuperación de canales"
  fi
fi

# --- 4) instalar lo último ---------------------------------------------------
# MEASURED (2026-12-01, móvil del jefe): la fase de instalación duraba MINUTOS
# y el terminal se quedaba MUDO => parecía colgado.  Ahora la salida sale en
# vivo (con latido cada 15 s) y hay un techo de 420 s: o acaba, o se corta.
if [ "$SOLO_AUDITAR" = "0" ] && [ "$ES_MOVIL" = "1" ]; then
  nota "esto puede tardar varios minutos (14 MB que descomprimir e instalar); la salida sale EN VIVO: no lo mates"
fi
if [ "$SOLO_AUDITAR" = "1" ]; then
  paso "4. INSTALAR"
  nota "omitido (--solo-auditar)"
elif [ "$ES_MOVIL" != "1" ]; then
  paso "4. INSTALAR"
  nota "omitido (no es un móvil)"
elif [ -s "$TRABAJO/autocontenido.sh" ]; then
  # El AUTOCONTENIDO: UNA descarga con el paquete dentro y CERO red después
  # (MEASURED 2026-11-30: con cualquiera de los tres pasos de red caído, el
  # móvil se quedaba sin daemon).
  paso "4. INSTALAR (autocontenido: una descarga, cero red después)"
  # MD_PREFIX: el autocontenido usa ese nombre (tools/megadaemon-movil-
  # autocontenido.sh.in:33), no MEGADAEMON_PREFIX.
  # MEASURED: el autocontenido IGNORA los argumentos posicionales: sólo
  # reenvía `${MD_ARGS:-}` al instalador de verdad (tools/megadaemon-movil-
  # autocontenido.sh.in:98) => pasarle `--timeout=60` NO hace nada.  Por eso
  # el presupuesto real es el TECHO de aquí (420 s) y no se toca el interno
  # (120 s): bajarlo en un móvil saturado daría un fallo FALSO (y, por el
  # camino, un rollback a una instalación peor).
  # El techo de 420 s NO es un adorno: sin él, un instalador que se queda
  # esperando deja el rescate colgado para siempre (MEASURED: el jefe lo viu).
  MD_PREFIX="$PREFIXO" correr_con_limite "$TECHO_INSTALAR" \
    sh "$TRABAJO/autocontenido.sh"
  rc=$?
  acumula "$rc"
  [ "$rc" = "0" ] && nota "instalado (autocontenido)"
  # Se vuelve a buscar: ahora puede haber uno nuevo en <prefijo>/bin, pero
  # el recien descargado de la release sigue siendo el mas nuevo.
  for c in "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" "$PREFIXO/mddoctor"; do
    [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
  done
elif [ -s "$TRABAJO/mdo.sh" ]; then
  paso "4. INSTALAR LA ÚLTIMA RELEASE (por valor, atómico, con rollback)"
  # Sin bajar el presupuesto interno del health-check (120 s): en un móvil
  # saturado un corte antes de tiempo daría un fallo FALSO y el instalador
  # haría ROLLBACK a una instalación peor.  El corte lo pone el techo de 420 s.
  correr_con_limite "$TECHO_INSTALAR" sh "$TRABAJO/mdo.sh"
  rc=$?
  acumula "$rc"
  [ "$rc" = "0" ] && nota "release instalada"
  # El bundle meta deja el forense en <prefijo>/bin: se vuelve a buscar.
  # Se vuelve a buscar: ahora puede haber uno nuevo en <prefijo>/bin, pero
  # el recien descargado de la release sigue siendo el mas nuevo.
  for c in "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" "$PREFIXO/mddoctor"; do
    [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
  done
else
  paso "4. INSTALAR"
  aviso "sin mdo.sh (no hay red): no se puede instalar la release"
  acumula 1
fi

# --- 5) recuperar + reparar + diagnosticar (NATIVO) --------------------------
paso "5. FORENSE: recuperar, reparar y re-auditar (mddoctor todo --apply)"
if [ -n "$MDDOCTOR_BIN" ]; then
  if [ "$SOLO_AUDITAR" = "1" ]; then
    correr "$MDDOCTOR_BIN" todo --espera "$ESPERA"
    acumula $?
  else
    correr "$MDDOCTOR_BIN" todo --apply --espera "$ESPERA"
    acumula $?
  fi
  paso "5.b. PRUEBAS DEL FORENSE (selftest)"
  correr "$MDDOCTOR_BIN" selftest
  acumula $?
else
  critico "sin forense: no hay diagnóstico forense"
  acumula 2
fi

# --- 6) los canales (otra vez, ya con lo nuevo instalado) -------------------
if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  if [ -s "$TRABAJO/recover_channels.sh" ]; then
    paso "6. CANALES otra vez (túnel + daemon + URL, ya con lo nuevo instalado)"
    # Con el prefijo que usa el móvil de verdad, y con techo de tiempo.
    MEGADAEMON_PREFIX="$PREFIXO" correr_con_limite "$TECHO_RECUPERAR" \
      sh "$TRABAJO/recover_channels.sh"
    acumula $?
  else
    nota "sin recover_channels.sh: se omite la recuperación de canales"
  fi
fi

# --- 7) GOOGLE DRIVE ---------------------------------------------------------
# MEASURED (2026-12-01, móvil del jefe): la credencial de Drive estaba
# REVOCADA (invalid_grant) y, además, el `refresh_token` RENOVADO se
# TIRABA: la respuesta de Google traía un token nuevo y el script lo
# descartaba.  Si Google rota el refresh_token, el fichero acaba con un
# token muerto y el siguiente refresco falla otra vez.
guardar_credencial_drive() {
  # guardar_credencial_drive FICHERO REFRESH_TOKEN_NUEVO
  # Reescribe el fichero de credenciales de forma ATÓMICA, con copia de
  # seguridad y 0600.  Nunca imprime el secreto.
  _f="$1"; _new="$2"
  [ -n "$_f" ] && [ -n "$_new" ] && [ -f "$_f" ] || return 1
  _cid="$(leer_json "$_f" client_id)"
  _sec="$(leer_json "$_f" client_secret)"
  _typ="$(leer_json "$_f" type)"
  [ -n "$_typ" ] || _typ="authorized_user"
  _uni="$(leer_json "$_f" universe_domain)"
  cp -f "$_f" "$_f.bak" 2>/dev/null || true
  _tmp="$_f.nuevo.$$"
  {
    printf '{\n'
    printf '  "client_id": "%s",\n' "$_cid"
    printf '  "client_secret": "%s",\n' "$_sec"
    printf '  "refresh_token": "%s",\n' "$_new"
    printf '  "type": "%s"' "$_typ"
    [ -n "$_uni" ] && printf ',\n  "universe_domain": "%s"' "$_uni"
    printf '\n}\n'
  } > "$_tmp" 2>/dev/null
  chmod 600 "$_tmp" 2>/dev/null
  mv -f "$_tmp" "$_f" 2>/dev/null || { rm -f "$_tmp" 2>/dev/null; return 1; }
  chmod 600 "$_f" 2>/dev/null
  return 0
}

publicar_estado_credenciales() {
  # El ESTADO de las credenciales del nodo, SIN secretos: es lo que leen
  # los nodos (va en el canal público).  Con esto la flota sabe que este
  # móvil tiene Drive y GitHub, y si le falta alguna.
  _drive_ok="false"; _drive_sha=""; _github_ok="false"; _github_sha=""
  _c="$ESTADO/gdrive_credentials.json"
  [ -f "$_c" ] && _drive_sha="$(sha16 "$_c")"
  _g="$PREFIXO/.gh_token"
  [ -s "$_g" ] && _github_sha="$(sha16 "$_g")"
  [ "${DRIVE_VALIDA:-0}" = "1" ] && _drive_ok="true"
  [ "${GITHUB_VALIDO:-0}" = "1" ] && _github_ok="true"
  _json="{\"drive\":{\"ok\":$_drive_ok,\"sha16\":\"$_drive_sha\"},\"github\":{\"ok\":$_github_ok,\"sha16\":\"$_github_sha\"}}"
  printf '%s\n' "$_json" > "$ESTADO/credenciales.json" 2>/dev/null
  chmod 600 "$ESTADO/credenciales.json" 2>/dev/null
  # Y al canal, que es lo que se publica en el repo (lo leen los nodos).
  _pub="$PREFIXO/channel-publish"
  [ -x "$_pub" ] && "$_pub" --state-dir "$ESTADO" --campo "credenciales=$_json" \
    >>"$TRABAJO/canal.log" 2>&1
  # Y se REPUBLICA el canal: la fase 8 lo publicó antes de que el estado de
  # las credenciales estuviera en el fichero, así que sin esto los nodos se
  # quedarían con el canal viejo (sin las credenciales).
  if [ -x "$_pub" ] && [ -n "${TOK_GITHUB:-}" ]; then
    if MEGADAEMON_GITHUB_TOKEN="$TOK_GITHUB" "$_pub" --repo-publish --state-dir "$ESTADO" \
         >>"$TRABAJO/canal.log" 2>&1; then
      nota "canal republicado CON el estado de las credenciales"
    else
      aviso "no se pudo republicar el canal (mira $TRABAJO/canal.log)"
    fi
  fi
  nota "estado de las credenciales publicado (drive=$_drive_ok github=$_github_ok)"
}

paso "7. GOOGLE DRIVE"
CRED="$ESTADO/gdrive_credentials.json"
[ -f "$CRED" ] || CRED="/data/local/tmp/megadaemon/state/gdrive_credentials.json"
if [ "$HACER_DRIVE" = "0" ]; then
  nota "omitido (--sin-drive)"
elif [ "$ES_MOVIL" != "1" ]; then
  nota "omitido (no es un móvil: aquí no se tocan credenciales)"
elif [ ! -f "$CRED" ]; then
  aviso "no hay credencial de Drive en $CRED: nada que renovar"
  acumula 1
else
  # (a) ¿sirve?  Se pregunta a la API real: un 400 invalid_grant = revocada.
  _dt=""
  if [ "$TIENE_CURL" = "1" ]; then
    _dt="$(curl -fsSL --max-time 25 -X POST \
      "https://oauth2.googleapis.com/token" \
      -d "client_id=$(leer_json "$CRED" client_id)" \
      -d "client_secret=$(leer_json "$CRED" client_secret)" \
      -d "refresh_token=$(leer_json "$CRED" refresh_token)" \
      -d "grant_type=refresh_token" 2>/dev/null)"
  fi
  if [ -n "$_dt" ] && printf '%s' "$_dt" | grep -q '"access_token"'; then
    DRIVE_VALIDA=1
    nota "la credencial de Drive SIRVE (access token renovado; no se imprime)"
    # MEASURED (2026-12-01): si Google rota el refresh_token, hay que
    # GUARDARLO.  Antes se tiraba la respuesta => el fichero se quedaba con
    # un token muerto y el siguiente refresco volvia a fallar.
    _nuevo_rt="$(printf '%s' "$_dt" | tr ',' '\n' | sed -n 's/.*"refresh_token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
    _viejo_rt="$(leer_json "$CRED" refresh_token)"
    if [ -n "$_nuevo_rt" ] && [ "$_nuevo_rt" != "$_viejo_rt" ]; then
      if guardar_credencial_drive "$CRED" "$_nuevo_rt"; then
        nota "Google ha rotado el refresh_token: guardado (0600, con copia .bak)"
      else
        aviso "Google ha rotado el refresh_token pero no se pudo guardar: el fichero bueno se conserva"
      fi
    else
      nota "el refresh_token no ha cambiado (sigue siendo el bueno)"
    fi
    nota "sha16 de la credencial: $(sha16 "$CRED")"
  else
    if printf '%s' "$_dt" | grep -q 'invalid_grant'; then
      critico "la credencial de Drive está REVOCADA (invalid_grant)"
    else
      aviso "no se pudo renovar el token de Drive (sin red o error de Google)"
    fi
    acumula 2
    if [ "$SOLO_AUDITAR" = "0" ] && [ -s "$TRABAJO/renovar-drive.sh" ]; then
      nota "renovando (pega el código de autorización que te dé Google)..."
      correr sh "$TRABAJO/renovar-drive.sh" --cred="$CRED"
      rc=$?
      acumula "$rc"
      if [ "$rc" = "0" ]; then nota "credencial de Drive renovada"; else
        aviso "no se pudo renovar (el fichero bueno se conserva intacto)"
      fi
    else
      nota "para renovarla a mano:"
      nota "  su -c 'sh tools/renovar-drive.sh --cred=$CRED'"
    fi
  fi
fi

# --- 8) GITHUB ---------------------------------------------------------------
paso "8. GITHUB (token de escritura del canal)"
GHT="$PREFIXO/.gh_token"
if [ "$HACER_GITHUB" = "0" ]; then
  nota "omitido (--sin-github)"
elif [ "$ES_MOVIL" != "1" ]; then
  nota "omitido (no es un móvil: aquí no se plantan tokens)"
else
  # (a) buscar el token: fichero del móvil, entorno, o el gh CLI.
  TOK=""
  # Los MISMOS candidatos que busca el watchdog (tunnel-watchdog.sh:436):
  # si el token acaba en un sitio que el watchdog no mira, no se publica.
  for f in "$GHT" "$PREFIXO/github.token" "$ESTADO/.gh_token" \
           "$ESTADO/github.token" "$HOME/.mavis/github.token" \
           "$HOME/.gh_token" "$HOME/.config/gh/hosts.yml"; do
    [ -s "$f" ] || continue
    if [ "${f##*/}" = "hosts.yml" ]; then
      _t="$(sed -n 's/^[[:space:]]*oauth_token:[[:space:]]*//p' "$f" 2>/dev/null | head -1)"
      [ -n "$_t" ] && { TOK="$_t"; ORIGEN="$f"; break; }
    else
      TOK="$(tr -d '\r\n' < "$f" 2>/dev/null)"; ORIGEN="$f"; break
    fi
  done
  [ -z "$TOK" ] && [ -n "${GH_TOKEN:-}" ] && { TOK="$GH_TOKEN"; ORIGEN="entorno"; }
  [ -z "$TOK" ] && [ -n "${GITHUB_TOKEN:-}" ] && { TOK="$GITHUB_TOKEN"; ORIGEN="entorno"; }

  # (b) ¿sirve?  Se pregunta a la API real.  12 bytes no son un token.
  VALIDO=0
  if [ -n "$TOK" ] && [ "$TIENE_CURL" = "1" ]; then
    _code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 25 \
             -H "Authorization: Bearer $TOK" \
             -H "Accept: application/vnd.github+json" \
             "https://api.github.com/user" 2>/dev/null)"
    [ "$_code" = "200" ] && VALIDO=1
    nota "token en $ORIGEN: $(printf '%s' "$TOK" | wc -c | tr -d ' ') bytes, la API de GitHub responde ${_code:-sin respuesta}"
  else
    nota "no hay token de GitHub en el móvil"
  fi

  if [ "$VALIDO" = "1" ]; then
    GITHUB_VALIDO=1
    TOK_GITHUB="$TOK"
    nota "el token de GitHub SIRVE (no se imprime)"
    if [ "$SOLO_AUDITAR" = "1" ]; then
      nota "(--solo-auditar: el token NO se planta)"
    elif [ "$ORIGEN" != "$GHT" ]; then
      printf '%s' "$TOK" > "$GHT" 2>/dev/null && chmod 600 "$GHT" 2>/dev/null
      nota "plantado en $GHT (0600)"
    fi
    # La publicación la hace el binario NATIVO `channel-publish` (el mismo
    # que usa el watchdog): aquí no se reimplementa la escritura en el repo.
    PUB="$PREFIXO/channel-publish"
    [ "$SOLO_AUDITAR" = "1" ] && PUB=""
    if [ -x "$PUB" ]; then
      if MEGADAEMON_GITHUB_TOKEN="$TOK" "$PUB" --repo-publish --state-dir "$ESTADO" \
           >>"$TRABAJO/canal.log" 2>&1; then
        nota "canal publicado en el repo (state/channel.json)"
      else
        aviso "el canal no se pudo publicar (mira $TRABAJO/canal.log)"
        acumula 1
      fi
    else
      nota "sin channel-publish: el watchdog publicará el canal solo"
    fi
  else
    if [ -n "$TOK" ]; then
      critico "el token de GitHub NO sirve (o no es un token: revócalo y crea otro)"
    else
      critico "no hay token de GitHub: el canal nunca se publica"
    fi
    acumula 2
    if [ "$SOLO_AUDITAR" = "0" ] && [ "$AUTO" = "0" ]; then
      _t="$(preguntar 'Pega un token de github.com (pat con permiso repo): ')"
      if [ -n "$_t" ]; then
        _code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 25 \
                 -H "Authorization: Bearer $_t" \
                 -H "Accept: application/vnd.github+json" \
                 "https://api.github.com/user" 2>/dev/null)"
        if [ "$_code" = "200" ]; then
          printf '%s' "$_t" > "$GHT" 2>/dev/null && chmod 600 "$GHT" 2>/dev/null
          nota "token plantado en $GHT (0600) y VERIFICADO contra la API"
        else
          critico "ese token no vale (la API responde ${_code:-nada}): no se ha plantado nada"
        fi
      else
        nota "sin token: se queda como estaba"
      fi
    else
      nota "para plantarlo:  printf '%s' '<pat>' > $GHT && chmod 600 $GHT"
    fi
  fi
fi

# --- 10) A SACO: todas las formas de arreglarlo + el volcado -------------
# MEASURED (2026-12-01, móvil del jefe): "al darle, inténtalo a saco de mil
# formas de recuperar el sistema y dame stdout la ostia de logs e información
# del sistema".  Aquí hay 30 estrategias, cada una DICTA lo que ha hecho y por
# qué (hecha / ya estaba / no aplicaba / falló), y al final el volcado
# completo del estado del sistema para diagnosing y optimizar.
ESTRATEGIAS=0
estrategia() {
  ESTRATEGIAS=$((ESTRATEGIAS + 1))
  printf '  [%02d] %-58s ' "$ESTRATEGIAS" "$1"
}
res_estrategia() { printf '%s\n' "$1"; }

# Un fichero del log del stack (los hay en varios sitios).
log_de() {
  for f in "$PREFIXO/$1" "$ESTADO/$1" "/sdcard/$1" "/sdcard/megadaemon-logs/$1" \
           "/data/local/tmp/megadaemon/$1"; do
    [ -f "$f" ] && { printf '%s\n' "$f"; return 0; }
  done
  return 1
}

estrategias_a_saco() {
  # 1) el prefijo real
  estrategia "el prefijo del stack"
  if [ -d "$PREFIXO" ]; then
    res_estrategia "ya está ($PREFIXO)"
  elif [ -d "/data/adb/megadaemon" ]; then
    res_estrategia "ya está (/data/adb/megadaemon)"
  else
    res_estrategia "no existe (lo instala la fase 4)"
  fi

  # 2) el directorio de estado
  estrategia "el directorio de estado"
  if [ -d "$ESTADO" ]; then
    if [ -w "$ESTADO" ]; then res_estrategia "ya está y se puede escribir ($ESTADO)"
    else chmod 700 "$ESTADO" 2>/dev/null && res_estrategia "arreglado el permiso"
    fi
  else
    mkdir -p "$ESTADO" 2>/dev/null && chmod 700 "$ESTADO" 2>/dev/null && \
      res_estrategia "creado ($ESTADO)" || res_estrategia "no se pudo crear"
  fi

  # 3) el binario del daemon
  estrategia "el binario del daemon en servicio"
  _bin="$PREFIXO/megadaemon-core"; [ -x "$_bin" ] || _bin="$PREFIXO/bin/megadaemon-core"
  if [ -x "$_bin" ]; then
    _elf="$(head -c 20 "$_bin" 2>/dev/null | od -An -c 2>/dev/null | tr -d ' \n' | grep -q ELF && echo ELF || echo '?')"
    res_estrategia "ok ($_bin, $_elf, sha16 $(sha16 "$_bin"))"
  else
    res_estrategia "NO está (sha16 $PREFIXO/megadaemon-core)"
  fi

  # 4) ¿vivo el daemon?
  estrategia "el proceso del daemon"
  _ps="$(ps -A -o ARGS 2>/dev/null | grep '[m]egadaemon-core' | head -1)"
  if [ -n "$_ps" ]; then
    res_estrategia "vivo"
  else
    _sup="$SERVICED/99-megadaemon.sh"
    if [ -x "$_sup" ]; then
      setsid nohup "$_sup" >/dev/null 2>&1 &
      sleep "$ESPERA_ESTRATEGIA"
      _ps="$(ps -A -o ARGS 2>/dev/null | grep '[m]egadaemon-core' | head -1)"
      [ -n "$_ps" ] && res_estrategia "no estaba: relanzado con el supervisor" || \
        res_estrategia "no estaba: el supervisor no lo levantó"
    else
      res_estrategia "no está y no hay supervisor en $_sup"
    fi
  fi

  # 5) ¿responde /health?  (el cuelgue medido: 68 veces en 49 h)
  estrategia "el daemon responde a /health"
  _h="$(curl -fsSL --max-time 12 "http://127.0.0.1:$PUERTO/health" 2>/dev/null | head -c 120)"
  if [ -n "$_h" ]; then
    res_estrategia "sí (${_h})"
  else
    _ps="$(ps -A -o ARGS 2>/dev/null | grep '[m]egadaemon-core' | head -1)"
    if [ -n "$_ps" ]; then
      _pid="$(printf '%s' "$_ps" | awk '{print $1}')"
      kill -9 "$_pid" 2>/dev/null
      _sup="$SERVICED/99-megadaemon.sh"
      [ -x "$_sup" ] && { setsid nohup "$_sup" >/dev/null 2>&1 & sleep "$((ESPERA_ESTRATEGIA * 2))"; }
      _h="$(curl -fsSL --max-time 12 "http://127.0.0.1:$PUERTO/health" 2>/dev/null | head -c 120)"
      [ -n "$_h" ] && res_estrategia "estaba COLGADO: reiniciado y ahora responde" || \
        res_estrategia "estaba COLGADO: reiniciado, pero sigue sin responder"
    else
      res_estrategia "no responde (y no hay daemon: mira la estrategia 4)"
    fi
  fi

  # 6) la memoria del daemon (el cuelgue por RSS)
  estrategia "la memoria del daemon (RSS)"
  _rss="$(cat /proc/"$_pid"/status 2>/dev/null | awk '/VmRSS/{print $2}')"
  if [ -n "$_rss" ] && [ "$_rss" -gt 0 ]; then
    res_estrategia "$((_rss / 1024)) MB (tope configurado: ${MEGADAEMON_DAEMON_RSS_MAX_KB:-200000} KB)"
  else
    res_estrategia "no se pudo medir"
  fi

  # 7) el puerto
  estrategia "el puerto $PUERTO"
  if grep -q ":$(printf '%04X' "$PUERTO" 2>/dev/null) " /proc/net/tcp 2>/dev/null; then
    res_estrategia "escuchando"
  else
    res_estrategia "nadie escucha (el daemon no ha levantado el cockpit)"
  fi

  # 8) cloudflared
  estrategia "el túnel (cloudflared)"
  _cf="$(ps -A -o ARGS 2>/dev/null | grep '[c]loudflared' | head -1)"
  if [ -n "$_cf" ]; then
    res_estrategia "vivo"
  else
    _cfbin="$PREFIXO/cloudflared"
    if [ -x "$_cfbin" ] || [ -x "/data/adb/megadaemon/cloudflared" ]; then
      _cfbin="$_cfbin"; [ -x "$_cfbin" ] || _cfbin="/data/adb/megadaemon/cloudflared"
      setsid nohup "$_cfbin" tunnel --no-autoupdate --url "http://127.0.0.1:$PUERTO" \
        >> "$PREFIXO/tunnel.log" 2>&1 &
      sleep "$((ESPERA_ESTRATEGIA * 2))"
      res_estrategia "no estaba: relanzado a mano"
    else
      res_estrategia "no está y no hay cloudflared en el prefijo"
    fi
  fi

  # 9) la URL del túnel
  estrategia "la URL pública del túnel"
  _u="$(tr -d '\r\n' < "$ESTADO/tunnel.url" 2>/dev/null)"
  case "$_u" in
    https://*.trycloudflare.com) res_estrategia "válida ($_u)" ;;
    "") res_estrategia "vacía (el root no tiene entrada al móvil)" ;;
    *) res_estrategia "BOGUS ($_u): no es un túnel" ;;
  esac

  # 10) el watchdog del túnel
  estrategia "el watchdog del túnel"
  _wd="$(ps -A -o ARGS 2>/dev/null | grep '[t]unnel-watchdog' | head -1)"
  [ -n "$_wd" ] && res_estrategia "vivo" || res_estrategia "no está (nadie relanza el túnel)"

  # 11) el keeper
  estrategia "el keeper"
  _kp="$(ps -A -o ARGS 2>/dev/null | grep '[k]eeper' | head -1)"
  [ -n "$_kp" ] && res_estrategia "vivo" || res_estrategia "no está (nadie reinstala el daemon)"

  # 12) el supervisor instalado
  estrategia "el supervisor en service.d"
  _sup="$SERVICED/99-megadaemon.sh"
  if [ -x "$_sup" ]; then
    res_estrategia "instalado y ejecutable"
  else
    res_estrategia "NO está en $SERVICED"
  fi

  # 13) la carga
  estrategia "la carga del sistema"
  _l="$(cut -d' ' -f1 /proc/loadavg 2>/dev/null)"
  _l0="$(printf '%s' "$_l" | cut -d. -f1)"
  if [ -n "$_l0" ]; then
    if [ "$_l0" -ge 64 ]; then res_estrategia "load1=$_l: CRÍTICA (el watchdog con MAX_LOAD=8 no relanzaba)"
    elif [ "$_l0" -ge 8 ]; then res_estrategia "load1=$_l: alta"
    else res_estrategia "load1=$_l: normal"; fi
  else
    res_estrategia "no se pudo leer"
  fi

  # 14) la memoria del sistema
  estrategia "la memoria del sistema"
  _mt="$(awk '/MemTotal/{print $2}' /proc/meminfo 2>/dev/null)"
  _ma="$(awk '/MemAvailable/{print $2}' /proc/meminfo 2>/dev/null)"
  [ -n "$_mt" ] && res_estrategia "$(( _mt / 1024 )) MB totales, $(( ${_ma:-0} / 1024 )) MB libres" || \
    res_estrategia "no se pudo leer"

  # 15) el disco
  estrategia "el espacio en /data"
  _df="$(df -k /data 2>/dev/null | awk 'NR==2{print $4}')"
  [ -n "$_df" ] && res_estrategia "$(( _df / 1024 )) MB libres" || res_estrategia "no se pudo leer"

  # 16) la temperatura
  estrategia "la temperatura del SoC"
  _t="$(cat /sys/class/thermal/thermal_zone*/temp 2>/dev/null | head -1)"
  if [ -n "$_t" ]; then
    _tc=$(( _t / 1000 ))
    [ "$_tc" -ge 45 ] && res_estrategia "${_tc}°C: CRÍTICA (>=45°C el SoC se para solo)" || \
      res_estrategia "${_tc}°C"
  else
    res_estrategia "no se pudo leer"
  fi

  # 17) la batería
  estrategia "la batería"
  _b="$(cat /sys/class/power_supply/battery/capacity 2>/dev/null)"
  [ -n "$_b" ] && res_estrategia "$_b%" || res_estrategia "no se pudo leer"

  # 18) SELinux
  estrategia "SELinux"
  _se="$(getenforce 2>/dev/null)"
  [ -n "$_se" ] && res_estrategia "$_se" || res_estrategia "no se pudo leer"

  # 19) el reloj (un reloj roto rompe el TLS)
  estrategia "el reloj (si va mal, el TLS falla)"
  _d="$(date +%s 2>/dev/null)"
  if [ -n "$_d" ]; then
    _delta=$(( _d - 1783000000 ))
    if [ "$_delta" -lt 0 ] || [ "$_delta" -gt 40000000 ]; then
      res_estrategia "MUY desviado (epoch $_d): el TLS va a fallar"
    else
      res_estrategia "en hora ($(date 2>/dev/null))"
    fi
  else
    res_estrategia "no se pudo leer"
  fi

  # 20) DNS
  estrategia "DNS"
  if [ "$TIENE_CURL" = "1" ]; then
    _code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 12 https://api.github.com/ 2>/dev/null)"
    [ "$_code" = "200" ] || [ "$_code" = "401" ] && res_estrategia "resuelve y hay red (HTTP $_code)" || \
      res_estrategia "sin red o DNS roto (HTTP ${_code:-000})"
  else
    res_estrategia "sin curl: no se puede comprobar"
  fi

  # 21) los locks rancios del estado
  estrategia "los locks rancios del estado"
  _locks="$(find "$ESTADO" -maxdepth 1 -name '*.lock' -mmin +60 2>/dev/null | head -5)"
  if [ -n "$_locks" ]; then
    _n=0
    for l in $_locks; do rm -f "$l" 2>/dev/null && _n=$((_n + 1)); done
    res_estrategia "$_n borrado(s)"
  else
    res_estrategia "ninguno"
  fi

  # 22) la credencial de Drive
  estrategia "la credencial de Drive"
  _c="$ESTADO/gdrive_credentials.json"
  if [ -f "$_c" ]; then
    res_estrategia "existe (sha16 $(sha16 "$_c"))"
  else
    res_estrategia "NO está (sin ella no hay telemetría ni backup)"
  fi

  # 23) el token de GitHub
  estrategia "el token de GitHub"
  _g="$PREFIXO/.gh_token"
  if [ -s "$_g" ]; then
    res_estrategia "existe (sha16 $(sha16 "$_g"), $(wc -c < "$_g" 2>/dev/null) B)"
  else
    res_estrategia "NO está (el canal nunca se publica)"
  fi

  # 24) el canal
  estrategia "el canal (channel.json)"
  if [ -s "$ESTADO/channel.json" ]; then
    res_estrategia "publicado (sha16 $(sha16 "$ESTADO/channel.json"))"
  else
    res_estrategia "sin publicar"
  fi

  # 25) el registro del nodo
  estrategia "el registro del nodo (instance.json)"
  if [ -s "$ESTADO/instance.json" ]; then
    res_estrategia "registrado (sha16 $(sha16 "$ESTADO/instance.json"))"
  else
    res_estrategia "sin registrar: el nodo no se ha dado de alta"
  fi

  # 26) el shim en los entornos
  estrategia "el shim en los entornos"
  shim_dirs
  _c2=0
  for d in $SHIM_DIRS; do [ -x "$d/$SHIM_NOMBRE" ] && _c2=$((_c2 + 1)); done
  [ "$_c2" -gt 0 ] && res_estrategia "instalado en $_c2 entorno(s)" || \
    res_estrategia "no está en ningún entorno"

  # 27) el forense
  estrategia "el forense (mddoctor)"
  if [ -n "$MDDOCTOR_BIN" ]; then
    res_estrategia "disponible ($MDDOCTOR_BIN)"
  else
    res_estrategia "NO disponible"
  fi

  # 28) la auditoría
  estrategia "la auditoría del forense"
  if [ -n "$MDDOCTOR_BIN" ]; then
    _aud="$($MDDOCTOR_BIN todo 2>/dev/null | tail -3 | tr '\n' ' ')"
    res_estrategia "${_aud:-sin salida}"
  else
    res_estrategia "no se puede auditar"
  fi

  # 29) el espacio en / (la partición del sistema)
  estrategia "el espacio en la raíz"
  _dr="$(df -k / 2>/dev/null | awk 'NR==2{print $4}')"
  [ -n "$_dr" ] && res_estrategia "$(( _dr / 1024 )) MB libres" || res_estrategia "no se pudo leer"

  # 30) los procesos en D (I/O bloqueado) y los zombies
  estrategia "los procesos en D (I/O bloqueado) y los zombies"
  _d2="$(ps -A -o STAT 2>/dev/null | grep -c 'D' 2>/dev/null)"
  _z2="$(ps -A -o STAT 2>/dev/null | grep -c 'Z' 2>/dev/null)"
  res_estrategia "${_d2:-0} en D, ${_z2:-0} zombies"
}

volcado_masivo() {
  # EL volcado: todo lo que sirve para diagnosticar y optimizar.  A stdout
  # (lo que el jefe pide) y a un fichero (para poder mandarlo).
  _out="$TRABAJO/volcado.txt"
  {
  echo "############################################################"
  echo "# VOLCADO DEL SISTEMA (generado por md-rescate.sh)"
  echo "# fecha: $(date 2>/dev/null)"
  echo "# host: $(hostname 2>/dev/null)"
  echo "############################################################"
  echo
  echo "=== IDENTIDAD ==="
  echo "uid=$(id -u 2>/dev/null) euid=$(id 2>/dev/null)"
  echo "uname: $(uname -a 2>/dev/null)"
  echo "hora:  $(date 2>/dev/null)"
  echo "uptime: $(cat /proc/uptime 2>/dev/null)"
  echo
  echo "=== CARGA Y MEMORIA ==="
  cat /proc/loadavg 2>/dev/null
  head -12 /proc/meminfo 2>/dev/null
  echo
  echo "=== CPU ==="
  grep -c ^processor /proc/cpuinfo 2>/dev/null | sed 's/^/núcleos: /'
  head -30 /proc/cpuinfo 2>/dev/null
  echo
  echo "=== PROCESOS (los 40 primeros) ==="
  ps -A -o PID,PPID,STAT,RSS,ETIME,ARGS 2>/dev/null | head -40
  echo
  echo "=== LOS DE MEGADAEMON ==="
  ps -A -o PID,PPID,STAT,RSS,ETIME,ARGS 2>/dev/null | grep -E '[m]egadaemon|[c]loudflared|[w]atchdog|[k]eeper' | head -30
  echo
  echo "=== DISCOS ==="
  df -h 2>/dev/null | head -20
  echo
  echo "=== MONTAJES (losinteresting) ==="
  grep -E '/data|/system|/sdcard' /proc/mounts 2>/dev/null | head -20
  echo
  echo "=== RED (interfaces) ==="
  cat /proc/net/dev 2>/dev/null | head -15
  echo "--- escucha ---"
  cat /proc/net/tcp 2>/dev/null | head -12
  echo
  echo "=== TEMPERATURA Y BATERÍA ==="
  for z in /sys/class/thermal/thermal_zone*; do
    [ -f "$z/temp" ] && echo "$z: $(cat "$z/temp" 2>/dev/null)"
    [ -f "$z/type" ] && echo "  tipo: $(cat "$z/type" 2>/dev/null)"
  done
  for b in /sys/class/power_supply/*; do
    [ -d "$b" ] || continue
    echo "$b: $(cat "$b/capacity" 2>/dev/null)% $(cat "$b/status" 2>/dev/null)"
  done
  echo
  echo "=== EL ENTORNO (megadaemon.env, SIN secretos) ==="
  if [ -f "$PREFIXO/megadaemon.env" ]; then
    sed -E 's/^(.*(KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL)[^=]*)=.*/\1=<redactado>/I' \
      "$PREFIXO/megadaemon.env" 2>/dev/null
  else
    echo "(no existe)"
  fi
  echo
  echo "=== EL ESTADO (json) ==="
  for f in channel.json instance.json instalacion.json gdrive_credentials.json; do
    if [ -f "$ESTADO/$f" ]; then
      echo "--- $ESTADO/$f ---"
      if [ "$f" = "gdrive_credentials.json" ]; then
        echo "(sha16 $(sha16 "$ESTADO/$f"): no se imprime el secreto)"
      else
        cat "$ESTADO/$f" 2>/dev/null | head -40
      fi
    fi
  done
  echo
  echo "=== LOS LOGS DEL STACK (últimas líneas) ==="
  for l in megadaemon.log tunnel.log tunnel-watchdog.log mcp_tunnel.log reinicios.log \
           auto_update.log supervisor.log keeper.log; do
    _f="$(log_de "$l")"
    if [ -n "$_f" ]; then
      echo "--- $_f (últimas 40) ---"
      tail -40 "$_f" 2>/dev/null
    fi
  done
  echo
  echo "=== LOGCAT (el log del sistema, últimas 120) ==="
  logcat -d -t 120 2>/dev/null | tail -120 || echo "(logcat no disponible)"
  echo
  echo "=== DMESG (últimas 40) ==="
  dmesg 2>/dev/null | tail -40 || echo "(dmesg no disponible)"
  echo
  echo "=== SHA-256 DE LOS BINARIOS ==="
  for b in megadaemon-core mddoctor cloudflared; do
    for p in "$PREFIXO/$b" "$PREFIXO/bin/$b"; do
      [ -f "$p" ] && echo "$p: $(sha16 "$p") ($(wc -c < "$p" 2>/dev/null) B)"
    done
  done
  echo
  echo "=== LOS SERVICIOS DE MAGISK ==="
  ls -la "$SERVICED" 2>/dev/null
  echo
  echo "=== FIN DEL VOLCADO ==="
  } > "$_out" 2>/dev/null
  cat "$_out"
  echo
  echo "(el volcado completo está en $_out)"
}

fase_a_saco() {
  paso "A SACO: todas las formas de arreglarlo"
  estrategias_a_saco
  echo
  paso "A SACO: el volcado del sistema"
  volcado_masivo
}

# Que lo SEPAN los nodos: el estado de las credenciales va al canal, que es
# lo que se publica en el repo (state/channel.json) y lo que lee la flota.
# Nunca va el secreto: sólo ok/sha16.
if [ "$ES_MOVIL" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  publicar_estado_credenciales
fi

# --- 9) SHIM: el stack en TODOS los entornos --------------------------------
# MEASURED (2026-12-01): el stack vive en /data/adb/megadaemon (Magisk) y ese
# directorio NO está en el PATH de los entornos de las apps (Antigravity,
# Termux, cualquier otra).  Con el shim, "tener Antigravity" y "tener el
# móvil" dejan de ser cosas distintas.
if [ "$SOLO_AUDITAR" = "1" ]; then
  paso "9. SHIM"
  nota "omitido (--solo-auditar: no se instala nada)"
elif [ "$ES_MOVIL" != "1" ]; then
  paso "9. SHIM"
  nota "omitido (no es un móvil)"
else
  fase_shim
fi

# --- 10) A SACO: todas las formas de arreglarlo + el volcado ---------------
if [ "$SOLO_AUDITAR" = "1" ]; then
  paso "10. A SACO"
  nota "omitido (--solo-auditar)"
else
  fase_a_saco
fi

# --- 11) veredicto ------------------------------------------------------------
paso "11. VEREDICTO"
VIDA=0
if [ "$ES_MOVIL" = "1" ]; then
  if grep -q ':2382 ' /proc/net/tcp 2>/dev/null || grep -q ':2382 ' /proc/net/tcp6 2>/dev/null; then
    nota "cockpit: escuchando en 127.0.0.1:$PUERTO"
  else
    critico "cockpit: NO escucha en 127.0.0.1:$PUERTO"
    VIDA=2
  fi
  _u="$(tr -d '\r\n' < "$PREFIXO/tunnel.url" 2>/dev/null)"
  case "$_u" in
    https://*.trycloudflare.com) nota "túnel: $_u" ;;
    "") critico "túnel: sin URL (no hay salida pública)"; VIDA=2 ;;
    *) aviso "túnel: $_u (no parece un quick-tunnel)"; VIDA=1 ;;
  esac
  [ "$VIDA" -gt "$PEOR_RC" ] && PEOR_RC="$VIDA"
  nota "NO se ha reiniciado el móvil: todo se ha hecho en caliente."
fi
case "$PEOR_RC" in
  0) nota "TODO VERDE (0)" ;;
  1) nota "hay AVISOS (1)" ;;
  2) nota "hay CRÍTICOS (2): el móvil va, pero le falta una credencial" ;;
  *) nota "código $PEOR_RC (3 = uso incorrecto)" ;;
esac
if [ "$SALIDA_JSON" = "1" ]; then
  printf '{"rc":%s,"movil":%s,"root":%s,"prefijo":"%s","estado":"%s"}\n' \
    "$PEOR_RC" "$ES_MOVIL" "$ES_ROOT" "$PREFIXO" "$ESTADO"
fi
# --- limpieza ---------------------------------------------------------------
# El fichero de la salida en vivo no se deja detrás (puede contener texto del
# instalador; no secretos, pero tampoco hace falta).
[ -n "${FICH_TMP:-}" ] && rm -f "$FICH_TMP" 2>/dev/null
exit "$PEOR_RC"
