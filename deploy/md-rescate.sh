#!/usr/bin/env sh
# =============================================================================
# md-rescate.sh — THE RESCUE COMMAND for a mobile phone with broken Termux.
#
# sh md-rescate.sh # TODO: install, recover, repair, diagnose,
# # renew Drive, fix GitHub token
# sh md-rescate.sh --audit-only # DOES NOT touch anything: pure diagnostic
# sh md-rescate.sh --auto # never prompt (pipes/CI)
# sh md-rescate.sh --json # final verdict in JSON
#
# THE IDEA: the MegaDaemon stack lives in Magisk (/data/adb/service.d), NOT in
# Termux.  A broken Termux does not have to be a broken mobile: this
# go up to root (su), fix the local environment WITHOUT NETWORK and then install,
# recovers, repairs, audits and resolves both credentials.  DOES NOT restart.
#
# EL NUDO (MEASURED on the boss's cell phone, 2026-12-01; complete dossier on
# docs/RESCATE-TERMUX.md): `tunnel-watchdog.sh:65` busca cloudflared SÓLO en
# the Termux path, but the binary is in /data/adb/megadaemon/cloudflared
# => con Termux roto el watchdog no relanza el túnel; y con MAX_LOAD=8 y
# load1=58 neither.  The dead tunnel is what makes the cell phone "seem
# caído" (2.194 "connection refused" en tunnel.log).
#
# THE DISTRIBUTION (nothing is reimplemented here):
#   * NATIVO (crate megadaemon-forense): `mddoctor` audita, repara, recupera
#     y re-audita (`todo --apply`), y da el forense/testing.
# * EXISTING: deploy/mdo.sh (release by value), deploy/md-doctor.sh,
# deploy/recover_channels.sh (Drive renewal is now NATIVE:
# the md-drive-oauth binary, not a script).
# * HERE ONLY: the HTTPS boot (release/OAuth/GitHub), which is missing
# before the native binary exists, and repairing the megadaemon.env
# (CF and MAX_LOAD) that no one else does.
#
# GARANTÍAS: ningún secreto se imprime (sólo sha16); `--solo-auditar` no
# write nothing; a failed step does not cut off the rescue; the exit code is
# the WORST of all (0 OK · 1 warnings · 2 critical · 3 use); It is idempotent.
# =============================================================================

set -u

# The original arguments: are required to re-execute as root.
ARGS_ORIG="$*"

REPO="boolforge/megadaemon"
RAW="https://raw.githubusercontent.com/$REPO/main"

# --- settings -----------------------------------------------------------------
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
# Time ceilings of the steps that may take (MEASURED: without ceiling, a
# installer that is waiting hangs up the entire ransom).  The bank
# low with MD_ROOF_*; These are valid on mobile.
TECHO_RECUPERAR="${MD_TECHO_RECUPERAR:-240}"
TECHO_INSTALAR="${MD_TECHO_INSTALAR:-420}"
# Every how many seconds you are reminded that the step is still working (beat).
# Without this, a long step leaves the terminal silent and appears to hang.
LATIDO="${MD_LATIDO:-15}"
# How much is expected after relaunching something in the "sack" strategies.
# The bank lowers it to 0 so that the CI does not take minutes.
ESPERA_ESTRATEGIA="${MD_ESPERA_ESTRATEGIA:-3}"

log()  { printf '%s\n' "$*"; }
paso() { printf '\n=== %s ===\n' "$*"; }
nota() { printf '    %s\n' "$*"; }
aviso(){ printf '    [AVISO] %s\n' "$*" >&2; }
critico() { printf '    [CRITICO] %s\n' "$*" >&2; }
acumula() {
  # The one-step code is LIMITED to 0..3 (0 ok · 1 warning · 2 critical ·
  # 3 use).  MEASURED: unbounded, a step cut by the time ceiling
  # returned 143 (128+SIGTERM) and the final verdict said "code 143",
  # which means nothing to whoever reads.
  _rc="$1"
  case "$_rc" in ''|*[!0-9]*) _rc=1 ;; esac
  [ "$_rc" -gt 3 ] && _rc=1
  if [ "$_rc" -gt "$PEOR_RC" ]; then PEOR_RC="$_rc"; fi
}

# --- help (does not depend on the script being in a file) ------------------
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
# Test hooks (the bank fakes a mobile): the script does NOT change
# behavior if they are not passed on.
[ -n "${MEGADAEMON_ES_MOVIL:-}" ] && ES_MOVIL="$MEGADAEMON_ES_MOVIL"
[ -n "${MEGADAEMON_ES_ROOT:-}" ] && ES_ROOT="$MEGADAEMON_ES_ROOT"
TIENE_CURL=0; command -v curl >/dev/null 2>&1 && TIENE_CURL=1
TIENE_WGET=0; command -v wget >/dev/null 2>&1 && TIENE_WGET=1
ARQ="$(uname -m 2>/dev/null || echo '?')"

# The Android subset does not have curl or wget (MEASURED in the repo itself:
# crates/forensic/src/net.rs).  They are searched in the usual places.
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

# --- where to write the temps -------------------------------------------
# MEASURED (2026-12-01, boss's mobile): on Android there is NO /tmp (nor /data/tmp)
# y, al subir con `su`, el TMPDIR de Termux puede no venir.  Un `> /tmp/...`
# fails and the step falls.  Here we look for the FIRST directory that exists AND is
# writable, and it is actually checked (a file is created inside).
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

# --- upload to root (without root /data/adb is not touched) ----------------------------
# MEASURED: si `su` NO da root (lo deniega el usuario), el script se re-escalaba
# on loop forever.  The MD_RESCATE_ROOT flag prevents this: once
# Once the climb is attempted, it is not attempted again.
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
  # download DESTINATION URL ; 0 = ok.  Verify that the file is not empty.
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

# Executes a command and SHOWS its output without losing the exit code.
# MEASURED: con `cmd | sed` el `$?` es el de `sed` (siempre 0) => el veredicto
# I was lying.  Here the output is captured first and the state later.
#
# MEASURED (2026-12-01, móvil del jefe): con `salida=$(cmd 2>&1)` la salida se
# BUFFERS until the command ENDS.  The installation phase takes
# MINUTES (14 MB to unzip and install on a saturated mobile, load1=58)
# => el terminal se quedaba en silencio y el rescate PARECÍA COLGADO.  Aquí la
# output is dumped LIVE, with a beat every 15 s so that it can be seen that it is still
# working.
#
# MEASURED 2: the dump goes by LINES (not by bytes) so as not to break a line
# por la mitad.  La última línea puede llegar sin `\n` (un instalador que
# muere a media frase): `wc -l` NO la cuenta, así que el volcado final no
# You can trust the count and have to write down the entire rest.
#
# MEASURED 3: `TECHO` es el presupuesto de segundos.  El kit de canales espera
# up to 150 s for the tunnel URL to appear and the installer has its own
# health-check (120 s): in a rescue, waiting without limit is NOT worth it.  When the
# ceiling expires, CUT the step and continue (the entire rescue is not hung).
TECHO=""
VISTOS=0
IMPRESO=0
FICH_TMP=""

_vuelca() {
  # Dump the NEW from the output file (by lines) and indent.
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
  # If the last was not a line break, add: if not, the next
  # message (or the heartbeat) comes out attached to the previous line.
  if [ -s "$FICH_TMP" ]; then
    _nl=$(tail -c 1 "$FICH_TMP" 2>/dev/null | wc -l 2>/dev/null)
    case "$_nl" in ''|*[!0-9]*) _nl=1 ;; esac
    [ "$_nl" = "0" ] && printf '\n'
  fi
  return 0
}

correr() {
  # $@ = comando.  Muestra su salida EN VIVO y devuelve su código de salida.
  # NO time limit.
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
    # No place to write (should not happen): OLD mode, buffered.
    # It's worse (it looks like a crash), but the step doesn't fall.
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
  # The ceiling is checked HERE, in the loop itself (which rotates every second):
  # This way no background process is needed and there is no left
  # `sleep` huérfano por el camino (MEASURED: con un guardián aparte, los
  # `sleep` del techo se quedaban vivos al terminar el paso).
  while kill -0 "$_pid" 2>/dev/null; do
    _vuelca
    _ahora=$(date +%s 2>/dev/null || echo 0)
    if [ -n "$TECHO" ] && [ $((_ahora - _tini)) -ge "$TECHO" ]; then
      _cortado=1
      kill "$_pid" 2>/dev/null
      # If the step ignores the SIGTERM, it runs out of patience (3 s) and
      # it kills him.  A well-behaved step dies immediately: without penalty.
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
# toybox, busybox or GNU): the entire file is rewritten.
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

# --- the gate, PERSISTENT --------------------------------------------------
# MEASURED (2026-12-01): el portón se quedaba en $HOME (que en Android es
# TEMPORARY) or in /data/local/tmp (which Android deletes when restarting).  With that,
# la Web UI (`/api/rescate`) no encontraba nada que lanzar y el rescate sólo
# It could be repeated by pasting the command by hand.
#
# Aquí se copia el portón a `<prefijo>/md-rescate.sh`, que sí sobrevive al
# reboot (it is the directory that Magisk/service.d uses).  With that, the same
# command that was pasted once can be launched FROM THE BROWSER.
#
# Being careful not to copy over itself (the Web UI invokes it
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

# --- 1) the local environment: what does NOT need network -----------------------------
# This is the core of rescuing a damaged Termux: the mobile phone has to
# work even if Termux is dead and even if there is no network.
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

    # (0) the gate remains in the prefix (persistent).  With this, the Web UI
    # You can launch the rescue without anyone sticking the command by hand.
    if instalar_porton_persistente "$0"; then
      :
    else
      aviso "no se pudo dejar el portón en $PREFIXO (la web UI no podrá lanzarlo)"
      acumula 1
    fi

    # (a) the prefix: the real mobile uses /data/adb/megadaemon (PERSISTENT).
    # /data/local/tmp is DELETED upon reboot (MEASURED, the repo itself says so).
    set_env "$ENVF" MEGADAEMON_STATE_DIR "$ESTADO"
    set_env "$ENVF" MEGADAEMON_LISTEN "127.0.0.1:$PUERTO"

    # (b) CLOUDFLARED: the watchdog looks ONLY on the Termux route
    # (tunnel-watchdog.sh:65).  With Termux broken, the watchdog cannot
    # relaunch the tunnel.  You are given the REAL route, which also exists.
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

    # (c) MAX_LOAD: with the guard of 8 and load1=58 the watchdog NEVER recovers
    # the tunnel (MEASURED in tunnel-watchdog.log).  The bar is raised.
    set_env "$ENVF" MAX_LOAD 64
    nota "MAX_LOAD=64 (antes 8: con load1=58 no relanzaba el túnel)"

    # (d) the daemon's RSS limit: the supervisor killed it when it grew.
    set_env "$ENVF" MEGADAEMON_DAEMON_RSS_MAX_KB 393216
    nota "tope de RSS del daemon -> 384 MB (antes 200 MB)"

    # (e) the tunnel URL: "api.trycloudflare.com" is NOT a tunnel (it is the API
    # from Cloudflare) and the watchdog declared it ALIVE with a 403.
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

    # (f) the stack in service.d (survives a mobile reboot).
    for s in 97-megadaemon-keeper.sh 98-cloudflared.sh 99-megadaemon.sh; do
      if [ ! -f "$SERVICED/$s" ]; then
        aviso "falta $SERVICED/$s (el stack no arrancará solo al reiniciar)"
        acumula 1
      fi
    done
    nota "megadaemon.env: $(wc -c < "$ENVF" 2>/dev/null | tr -d ' ') bytes"
  fi
fi

# --- 2) the tools: where they come from ------------------------------------
paso "2. HERRAMIENTAS (forense nativo + scripts del repo)"
# MEASURED: `/tmp` no existe en Android; el directorio de trabajo tiene que
# be on a REAL writable site (DIR_TMP has already checked this).
TRABAJO="${DIR_TMP:-.}/md-rescate.$$"
mkdir -p "$TRABAJO" 2>/dev/null || TRABAJO="."
# The LIVE output file: in the working directory (already tested).
if : > "$TRABAJO/salida.out" 2>/dev/null; then
  FICH_TMP="$TRABAJO/salida.out"
else
  FICH_TMP=""
  aviso "sin sitio para la salida en vivo: los pasos saldrán a la vez (bufferizados) y parecerán colgados"
fi
# If the script lives inside a repo, its artifacts (PC) are used.
RAIZ=""
case "$0" in
  */*) RAIZ="$(CDPATH= cd -- "$(dirname -- "$0")/.." 2>/dev/null && pwd)" ;;
esac
MDDOCTOR_BIN=""
# MEASURED (2026-12-01): order matters.  The forensic in the cell phone
# it may be OLD (the boss ran it by hand from /data/adb/megadaemon), and
# the binary that the installer just installed goes somewhere else.  He
# The first one used is the one recently downloaded from the release, verified by
# value: if the rescue says one thing about the cell phone, it has to be with the
# new code.
for c in "${MDDOCTOR:-}" "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" \
         "$PREFIXO/mddoctor" "${RAIZ:+$RAIZ/dist/mddoctor}" \
         "${RAIZ:+$RAIZ/dist/mddoctor-rust-host}" "${RAIZ:+$RAIZ/tools/mddoctor}"; do
  [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
done
if [ -z "$MDDOCTOR_BIN" ] && [ "$TIENE_CURL" = "1" ]; then
  # The forensic release, verified by value.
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
# If there is no binary but there is a compiler, the C forensic is compiled
# (tools/mddoctor.c): on a PC it is the only way to have an audit
# forensic (the release asset is on the mobile).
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

# The SINGLE download installer (embedded package, zero network after).
# (In audit mode it is not downloaded: there are 14 MB that are not used.)
if [ "$SOLO_AUDITAR" = "0" ] && [ ! -s "$TRABAJO/autocontenido.sh" ]; then
  if descargar "https://github.com/$REPO/releases/latest/download/megadaemon-movil-autocontenido.sh" \
              "$TRABAJO/autocontenido.sh"; then
    chmod 755 "$TRABAJO/autocontenido.sh" 2>/dev/null || true
    nota "traído: el instalador autocontenido (una descarga)"
  else
    nota "no se pudo traer el autocontenido (se probará con mdo.sh)"
  fi
fi

# The repo scripts that do the heavy lifting (they are reused, not
# reimplement).  They are downloaded loose: the repo tarball weighs ~100 MB.
# MEASURED (2026-12-07): `tools/renovar-drive.sh` ya NO se descarga: la
# Drive credential renewal is the NATIVE binary
# `md-drive-oauth` (crate `crates/drive-oauth`), que va en el stack.
for f in deploy/mdo.sh deploy/md-doctor.sh deploy/recover_channels.sh \
         deploy/96-megadaemon-cuidado.sh; do
  _dest="$TRABAJO/$(basename "$f")"
  [ -s "$_dest" ] && continue
  if descargar "$RAW/$f" "$_dest"; then
    chmod 755 "$_dest" 2>/dev/null || true
    nota "traído: $f"
  else
    nota "no se pudo traer: $f (se sigue sin él)"
  fi
done

# --- the shim: the stack present in ANY environment ------------------------
# MEASURED (2026-12-01, boss mobile): MegaDaemon stack lives in
# /data/adb/megadaemon (Magisk, root) and that directory is NOT in the PATH of
# the app environments: nor in the Antigravity environment (/data/user/0/com.agy/
# files/runtime/bin), neither in Termux, nor in any other app.
# That's why "having Antigravity" and "having your cell phone" are different things.
#
# The shim is a tiny POSIX script that is installed in the EVERYONE PATH
# the environments it finds.  When executed:
#   1) si el prefijo real es legible => ejecuta el binario de verdad;
#   2) si no (sandbox de app sin root) => sube con `su` y ejecuta de verdad;
#   3) si tampoco => habla con el túnel (curl) => sirve desde FUERA.
SHIM_NOMBRE="megadaemon"
SHIM_DIRS=""
shim_cuerpo() {
  # El contenido del shim.  Se escribe con un 'cat' a fichero (sin `sed -i`:
  # It is not portable in toybox) and is installed wherever there is PATH.
  cat <<'SHIMEOF'
#!/system/bin/sh
# megadaemon — SHIM: Finds MegaDaemon's real stack and uses it.
#
# MEASURED (2026-12-01): the stack lives in /data/adb/megadaemon (Magisk, root)
# and that directory is NOT in the PATH of the apps' environments (nor in the
# of Antigravity, nor in that of Termux, nor in that of any other).  This shim
# It installs itself in all those PATHs and leaves it usable:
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

# The tunnel URL: of the state (or channel).  With this the shim serves
# from OUTSIDE the mobile (via HTTPS), which is what the boss asked for.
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

# 1) the actual binary, if this environment can read it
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

# 3) neither local nor root: the tunnel (if there is curl and URL)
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
  # The PATHs of the environments that exist on THIS mobile.  Each one is a
  # real directory: if it does not exist, it is not touched.
  #
  # MD_SHIM_DIRS: the bank fakes the mobile phone and passes the list here (with
  # spaces).  If set, REPLACES the actual list.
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
  # The HOME of the person executing this, if it is in the real PATH.
  [ -n "${HOME:-}" ] && [ -d "${HOME}/.local/bin" ] && [ -w "${HOME}/.local/bin" ] && \
    SHIM_DIRS="$SHIM_DIRS ${HOME}/.local/bin"
  [ -n "${HOME:-}" ] && [ -d "${HOME}/bin" ] && [ -w "${HOME}/bin" ] && \
    SHIM_DIRS="$SHIM_DIRS ${HOME}/bin"
}

fase_shim() {
  # Install the shim in all environments.  Idempotent.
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
  # It is also saved next to the stack (to be able to reinstall it).
  if [ -d "$PREFIXO" ] && [ -w "$PREFIXO" ]; then
    cp -f "$_shim_src" "$PREFIXO/$SHIM_NOMBRE" 2>/dev/null && \
      chmod 755 "$PREFIXO/$SHIM_NOMBRE" 2>/dev/null && \
      nota "shim en $PREFIXO/$SHIM_NOMBRE"
  fi
  # Automatic care: it is installed in service.d so that, after each
  # reboot, the shim is back in all environments and the credential
  # of Google refreshes itself (MEASURED: the token became obsolete and
  # no one knew).
  if [ -s "$TRABAJO/96-megadaemon-cuidado.sh" ] && [ -d "$SERVICED" ] && [ -w "$SERVICED" ]; then
    if cp -f "$TRABAJO/96-megadaemon-cuidado.sh" "$SERVICED/96-megadaemon-cuidado.sh" 2>/dev/null; then
      chmod 755 "$SERVICED/96-megadaemon-cuidado.sh" 2>/dev/null
      nota "cuidado automático instalado en $SERVICED/96-megadaemon-cuidado.sh"
      # And it runs now (it doesn't wait for the next reboot).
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
  # Links to the actual binaries, in the same directory, so that
  # `mddoctor`, `channel-publish`... también estén disponibles.
  _n2=0
  for d in $SHIM_DIRS; do
    for b in mddoctor channel-publish megadaemon-core md-drive-oauth; do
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

# --- 3) the channels: FIRST recover (so the daemon is already alive) ---
if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  if [ -s "$TRABAJO/recover_channels.sh" ]; then
    paso "3. RECUPERAR: túnel + daemon + URL (antes de instalar: así el instalador encuentra /health respondiendo)"
    # With the prefix that the real cell phone uses, and with a time limit.
    MEGADAEMON_PREFIX="$PREFIXO" correr_con_limite "$TECHO_RECUPERAR" \
      sh "$TRABAJO/recover_channels.sh"
    acumula $?
  else
    nota "sin recover_channels.sh: se omite la recuperación de canales"
  fi
fi

# --- 4) install the latest ---------------------------------------------------
# MEASURED (2026-12-01, boss mobile): the installation phase lasted MINUTES
# y el terminal se quedaba MUDO => parecía colgado.  Ahora la salida sale en
# alive (with a beat every 15 s) and there is a ceiling of 420 s: either it ends or it is cut off.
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
  # SELF-CONTENT: ONE download with the package inside and ZERO network afterwards
  # (MEASURED 2026-11-30: with any of the three network passes down, the
  # mobile was left without daemon).
  paso "4. INSTALAR (autocontenido: una descarga, cero red después)"
  # MD_PREFIX: the autocontent uses that name (tools/megadaemon-movil-
  # autocontenido.sh.in:33), no MEGADAEMON_PREFIX.
  # MEASURED: self-contained IGNORES positional arguments: only
  # reenvía `${MD_ARGS:-}` al instalador de verdad (tools/megadaemon-movil-
  # autocontenido.sh.in:98) => pasarle `--timeout=60` NO hace nada.  Por eso
  # The real budget is the CEILING here (420 s) and the internal one is not touched
  # (120 s): downloading it on a saturated mobile would give a FALSE error (and, therefore,
  # path, a rollback to a worse installation).
  # The 420 s ceiling is NOT an ornament: without it, an installer who is left
  # waiting leaves the ransom hanging forever (MEASURED: the boss saw him).
  MD_PREFIX="$PREFIXO" correr_con_limite "$TECHO_INSTALAR" \
    sh "$TRABAJO/autocontenido.sh"
  rc=$?
  acumula "$rc"
  [ "$rc" = "0" ] && nota "instalado (autocontenido)"
  # Se vuelve a buscar: ahora puede haber uno nuevo en <prefijo>/bin, pero
  # The one just downloaded from the release is still the newest.
  for c in "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" "$PREFIXO/mddoctor"; do
    [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
  done
elif [ -s "$TRABAJO/mdo.sh" ]; then
  paso "4. INSTALAR LA ÚLTIMA RELEASE (por valor, atómico, con rollback)"
  # Without lowering the internal budget of the health-check (120 s): on a mobile
  # saturated, a premature cut would give a FALSE fault and the installer
  # I would ROLLBACK to a worse installation.  The cut is made by the 420 s ceiling.
  correr_con_limite "$TECHO_INSTALAR" sh "$TRABAJO/mdo.sh"
  rc=$?
  acumula "$rc"
  [ "$rc" = "0" ] && nota "release instalada"
  # El bundle meta deja el forense en <prefijo>/bin: se vuelve a buscar.
  # Se vuelve a buscar: ahora puede haber uno nuevo en <prefijo>/bin, pero
  # The one just downloaded from the release is still the newest.
  for c in "$TRABAJO/mddoctor" "$PREFIXO/bin/mddoctor" "$PREFIXO/mddoctor"; do
    [ -n "$c" ] && [ -x "$c" ] && { MDDOCTOR_BIN="$c"; break; }
  done
else
  paso "4. INSTALAR"
  aviso "sin mdo.sh (no hay red): no se puede instalar la release"
  acumula 1
fi

# --- 5) recover + repair + diagnose (NATIVE) --------------------------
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

# --- 6) the channels (again, with the new installed) -------------------
if [ "$ES_MOVIL" = "1" ] && [ "$ES_ROOT" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  if [ -s "$TRABAJO/recover_channels.sh" ]; then
    paso "6. CANALES otra vez (túnel + daemon + URL, ya con lo nuevo instalado)"
    # With the prefix that the real cell phone uses, and with a time limit.
    MEGADAEMON_PREFIX="$PREFIXO" correr_con_limite "$TECHO_RECUPERAR" \
      sh "$TRABAJO/recover_channels.sh"
    acumula $?
  else
    nota "sin recover_channels.sh: se omite la recuperación de canales"
  fi
fi

# --- 7) GOOGLE DRIVE ---------------------------------------------------------
# MEASURED (2026-12-01, boss mobile): Drive credential was
# REVOCADA (invalid_grant) y, además, el `refresh_token` RENOVADO se
# THROWN: Google's response brought a new token and the script
# discarded  If Google rotates the refresh_token, the file ends up with a
# dead token and the next refresh fails again.
guardar_credencial_drive() {
  # save_credencial_drive FILE REFRESH_TOKEN_NEW
  # Rewrites the credentials file ATOMICLY, with a copy of
  # security and 0600. It never prints the secret.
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
  # The STATUS of the node credentials, WITHOUT secrets: it is what they read
  # the nodes (it goes on the public channel).  With this the fleet knows that this
  # mobile has Drive and GitHub, and if it is missing any.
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
  # And to the channel, which is what is published in the repo (it is read by the nodes).
  _pub="$PREFIXO/channel-publish"
  [ -x "$_pub" ] && "$_pub" --state-dir "$ESTADO" --campo "credenciales=$_json" \
    >>"$TRABAJO/canal.log" 2>&1
  # And the channel is REPUBLISHED: phase 8 published it before the state of
  # the credentials were in the file, so without this the nodes would be
  # They would be left with the old channel (without the credentials).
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
  # MEASURED (2026-12-07): the renewal is done by the NATIVE binary
  # `md-drive-oauth` (crate `crates/drive-oauth`), que sustituye al script
  # `tools/renovar-drive.sh` (429 lineas de shell, ya borrado): comprueba el
  # token (OK / EXPIRED / REVOKED), prints ONE authorization url (the
  # registered), redeem the code, VALIDATE the new token against the API
  # Drive and write the 0600 credential with atomic writing (if the exchange
  # fails, the good file remains INTACT).  The token is NEVER printed.
  _renovar="$PREFIXO/md-drive-oauth"
  [ -x "$_renovar" ] || _renovar="$PREFIXO/bin/md-drive-oauth"
  if [ -x "$_renovar" ]; then
    "$_renovar" verificar --credentials="$CRED" >/dev/null 2>&1
    _rc=$?
    if [ "$_rc" = "0" ]; then
      DRIVE_VALIDA=1
      nota "la credencial de Drive SIRVE (no se imprime el token)"
    elif [ "$_rc" = "1" ]; then
      critico "la credencial de Drive está REVOCADA o caducada"
      acumula 2
      if [ "$SOLO_AUDITAR" = "0" ]; then
        nota "renovando (pega el código de autorización que te dé Google)..."
        correr "$_renovar" autorizar --credentials="$CRED"
        rc=$?
        if [ "$rc" = "0" ]; then
          DRIVE_VALIDA=1
          nota "credencial de Drive renovada"
        else
          aviso "no se pudo renovar (el fichero bueno se conserva intacto)"
        fi
      else
        nota "para renovarla a mano:"
        nota "  md-drive-oauth autorizar --credentials=$CRED"
      fi
    else
      aviso "no se pudo comprobar el token de Drive (sin red o error de Google)"
      acumula 2
    fi
    nota "sha16 de la credencial: $(sha16 "$CRED")"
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
  # (a) search for the token: mobile file, environment, or the gh CLI.
  TOK=""
  # The SAME candidates that the watchdog (tunnel-watchdog.sh:436) is looking for:
  # If the token ends up somewhere the watchdog doesn't look at, it isn't published.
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

  # (b) is it useful?  It asks the actual API.  12 bytes is not a token.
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
    # that uses the watchdog): writing to the repo is not reimplemented here.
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

# --- 10) TO SACK: all the ways to fix it + the dump -------------
# MEASURED (2026-12-01, boss's mobile): "when you hit it, try hard
# ways to recover the system and give me stdout the load of logs and information
# of the system." Here are 30 strategies, each one DICTATES what you have done and therefore
# what (done / was already / did not apply / failed), and at the end the dump
# Complete system status for diagnosing and optimizing.
ESTRATEGIAS=0
estrategia() {
  ESTRATEGIAS=$((ESTRATEGIAS + 1))
  printf '  [%02d] %-58s ' "$ESTRATEGIAS" "$1"
}
res_estrategia() { printf '%s\n' "$1"; }

# A stack log file (there are several places).
log_de() {
  for f in "$PREFIXO/$1" "$ESTADO/$1" "/sdcard/$1" "/sdcard/megadaemon-logs/$1" \
           "/data/local/tmp/megadaemon/$1"; do
    [ -f "$f" ] && { printf '%s\n' "$f"; return 0; }
  done
  return 1
}

estrategias_a_saco() {
  # 1) the actual prefix
  estrategia "el prefijo del stack"
  if [ -d "$PREFIXO" ]; then
    res_estrategia "ya está ($PREFIXO)"
  elif [ -d "/data/adb/megadaemon" ]; then
    res_estrategia "ya está (/data/adb/megadaemon)"
  else
    res_estrategia "no existe (lo instala la fase 4)"
  fi

  # 2) the state directory
  estrategia "el directorio de estado"
  if [ -d "$ESTADO" ]; then
    if [ -w "$ESTADO" ]; then res_estrategia "ya está y se puede escribir ($ESTADO)"
    else chmod 700 "$ESTADO" 2>/dev/null && res_estrategia "arreglado el permiso"
    fi
  else
    mkdir -p "$ESTADO" 2>/dev/null && chmod 700 "$ESTADO" 2>/dev/null && \
      res_estrategia "creado ($ESTADO)" || res_estrategia "no se pudo crear"
  fi

  # 3) the daemon binary
  estrategia "el binario del daemon en servicio"
  _bin="$PREFIXO/megadaemon-core"; [ -x "$_bin" ] || _bin="$PREFIXO/bin/megadaemon-core"
  if [ -x "$_bin" ]; then
    _elf="$(head -c 20 "$_bin" 2>/dev/null | od -An -c 2>/dev/null | tr -d ' \n' | grep -q ELF && echo ELF || echo '?')"
    res_estrategia "ok ($_bin, $_elf, sha16 $(sha16 "$_bin"))"
  else
    res_estrategia "NO está (sha16 $PREFIXO/megadaemon-core)"
  fi

  # 4) is the daemon alive?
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

  # 5) does /health respond?  (measured hang: 68 times in 49 h)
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

  # 6) daemon memory (RSS crash)
  estrategia "la memoria del daemon (RSS)"
  _rss="$(cat /proc/"$_pid"/status 2>/dev/null | awk '/VmRSS/{print $2}')"
  if [ -n "$_rss" ] && [ "$_rss" -gt 0 ]; then
    res_estrategia "$((_rss / 1024)) MB (tope configurado: ${MEGADAEMON_DAEMON_RSS_MAX_KB:-200000} KB)"
  else
    res_estrategia "no se pudo medir"
  fi

  # 7) the port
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

  # 9) the tunnel URL
  estrategia "la URL pública del túnel"
  _u="$(tr -d '\r\n' < "$ESTADO/tunnel.url" 2>/dev/null)"
  case "$_u" in
    https://*.trycloudflare.com) res_estrategia "válida ($_u)" ;;
    "") res_estrategia "vacía (el root no tiene entrada al móvil)" ;;
    *) res_estrategia "BOGUS ($_u): no es un túnel" ;;
  esac

  # 10) the tunnel watchdog
  estrategia "el watchdog del túnel"
  _wd="$(ps -A -o ARGS 2>/dev/null | grep '[t]unnel-watchdog' | head -1)"
  [ -n "$_wd" ] && res_estrategia "vivo" || res_estrategia "no está (nadie relanza el túnel)"

  # 11) el keeper
  estrategia "el keeper"
  _kp="$(ps -A -o ARGS 2>/dev/null | grep '[k]eeper' | head -1)"
  [ -n "$_kp" ] && res_estrategia "vivo" || res_estrategia "no está (nadie reinstala el daemon)"

  # 12) installed supervisor
  estrategia "el supervisor en service.d"
  _sup="$SERVICED/99-megadaemon.sh"
  if [ -x "$_sup" ]; then
    res_estrategia "instalado y ejecutable"
  else
    res_estrategia "NO está en $SERVICED"
  fi

  # 13) the load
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

  # 14) system memory
  estrategia "la memoria del sistema"
  _mt="$(awk '/MemTotal/{print $2}' /proc/meminfo 2>/dev/null)"
  _ma="$(awk '/MemAvailable/{print $2}' /proc/meminfo 2>/dev/null)"
  [ -n "$_mt" ] && res_estrategia "$(( _mt / 1024 )) MB totales, $(( ${_ma:-0} / 1024 )) MB libres" || \
    res_estrategia "no se pudo leer"

  # 15) the disk
  estrategia "el espacio en /data"
  _df="$(df -k /data 2>/dev/null | awk 'NR==2{print $4}')"
  [ -n "$_df" ] && res_estrategia "$(( _df / 1024 )) MB libres" || res_estrategia "no se pudo leer"

  # 16) temperature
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

  # 19) the clock (a broken clock breaks TLS)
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

  # 21) the rancid state locks
  estrategia "los locks rancios del estado"
  _locks="$(find "$ESTADO" -maxdepth 1 -name '*.lock' -mmin +60 2>/dev/null | head -5)"
  if [ -n "$_locks" ]; then
    _n=0
    for l in $_locks; do rm -f "$l" 2>/dev/null && _n=$((_n + 1)); done
    res_estrategia "$_n borrado(s)"
  else
    res_estrategia "ninguno"
  fi

  # 22) Drive credential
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

  # 24) the channel
  estrategia "el canal (channel.json)"
  if [ -s "$ESTADO/channel.json" ]; then
    res_estrategia "publicado (sha16 $(sha16 "$ESTADO/channel.json"))"
  else
    res_estrategia "sin publicar"
  fi

  # 25) node registration
  estrategia "el registro del nodo (instance.json)"
  if [ -s "$ESTADO/instance.json" ]; then
    res_estrategia "registrado (sha16 $(sha16 "$ESTADO/instance.json"))"
  else
    res_estrategia "sin registrar: el nodo no se ha dado de alta"
  fi

  # 26) the shim in the environments
  estrategia "el shim en los entornos"
  shim_dirs
  _c2=0
  for d in $SHIM_DIRS; do [ -x "$d/$SHIM_NOMBRE" ] && _c2=$((_c2 + 1)); done
  [ "$_c2" -gt 0 ] && res_estrategia "instalado en $_c2 entorno(s)" || \
    res_estrategia "no está en ningún entorno"

  # 27) the coroner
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

  # 29) the space in / (the system partition)
  estrategia "el espacio en la raíz"
  _dr="$(df -k / 2>/dev/null | awk 'NR==2{print $4}')"
  [ -n "$_dr" ] && res_estrategia "$(( _dr / 1024 )) MB libres" || res_estrategia "no se pudo leer"

  # 30) D processes (blocked I/O) and zombies
  estrategia "los procesos en D (I/O bloqueado) y los zombies"
  _d2="$(ps -A -o STAT 2>/dev/null | grep -c 'D' 2>/dev/null)"
  _z2="$(ps -A -o STAT 2>/dev/null | grep -c 'Z' 2>/dev/null)"
  res_estrategia "${_d2:-0} en D, ${_z2:-0} zombies"
}

volcado_masivo() {
  # THE dump: everything used to diagnose and optimize.  To stdout
  # (what the boss asks for) and to a file (to be able to send it).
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

# Let the nodes KNOW: the status of the credentials goes to the channel, which is
# what is published to the repo (state/channel.json) and what is read by the fleet.
# It's never a secret: just ok/sha16.
if [ "$ES_MOVIL" = "1" ] && [ "$SOLO_AUDITAR" = "0" ]; then
  publicar_estado_credenciales
fi

# --- 9) SHIM: the stack in ALL environments --------------------------------
# MEASURED (2026-12-01): the stack lives in /data/adb/megadaemon (Magisk) and that
# directory is NOT in the PATH of the app environments (Antigravity,
# Termux, any other).  With the shim, "have Antigravity" and "have the
# mobile" are no longer different things.
if [ "$SOLO_AUDITAR" = "1" ]; then
  paso "9. SHIM"
  nota "omitido (--solo-auditar: no se instala nada)"
elif [ "$ES_MOVIL" != "1" ]; then
  paso "9. SHIM"
  nota "omitido (no es un móvil)"
else
  fase_shim
fi

# --- 10) SACK: all the ways to fix it + the dump ---------------
if [ "$SOLO_AUDITAR" = "1" ]; then
  paso "10. A SACO"
  nota "omitido (--solo-auditar)"
else
  fase_a_saco
fi

# --- 11) verdict ------------------------------------------------------------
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
# --- cleaning ---------------------------------------------------------------
# The live output file is not left behind (it may contain text from the
# installer; not secrets, but not necessary).
[ -n "${FICH_TMP:-}" ] && rm -f "$FICH_TMP" 2>/dev/null
exit "$PEOR_RC"
