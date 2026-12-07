#!/usr/bin/env sh
# =============================================================================
# megadaemon-oneliner.sh — THE ONE-LINER FOR INSTALLATION, RUNNING AND DIAGNOSIS
#
# DOWNLOAD AND RUN EVERYTHING (one line, on mobile, without PC):
#
#     sh -c 'curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh | sh'
#
# Or, more robust (retry the download and leave the file on disk):
#
#     sh -c 'curl -fsSL --retry 3 https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh -o /data/local/tmp/mdo.sh && sh /data/local/tmp/mdo.sh'
#
# Or from the PC (mobile via adb):
#
#     sh deploy/megadaemon-oneliner.sh --pc
#
# -----------------------------------------------------------------------------
# WHAT IT DOES (ALL automatic, without human intervention)
# -----------------------------------------------------------------------------
# 1. AUTO-DETECT the environment: mobile (Android/Termux/Magisk)? PC? root?
# architecture? Is there a network? DO NOT ask anything: decide alone.
#   2. RESUELVE el release real (los tags son `v<sha>`, NO existe "latest"):
#      URL estable -> manifiesto -> API. Tres capas de fallback.
#   3. DESCARGA el bundle meta (`megadaemon-movil.tar.gz`) y su `.sha256`, y
# CHECK **BY VALUE** (compares the hash, not the file path: the
#      fallo medido del 2026-11-26 era que el `.sha256` llevaba la ruta del
# job ⇒ it never fit and NO release was published).
# 4. INSTALL ATOMICLY: extract to a new directory, leave the binary
#      en `.new` y lo renombra (atómico), verifica que queda ejecutable y que
# the daemon STARTS; if something fails, ROLLBACK to the previous binary.
# 5. START the full stack: daemon + cloudflared + watchdog, with the
# correct environment (LOG_DIR, DAEMON_BIN, MEGADAEMON_STATE_DIR…), such as
#      Magisk `service.d` (PPID 1) => sobrevive a reinicios y a que Termux
# die.
# 6. WAIT FOR IT TO BE READY: REAL health-check on two levels
#      (`/health` en local + sonda del túnel público). Reintenta con backoff.
#   7. PUBLICA el canal en los 4 sitios: repo (API de Contents, NO el `raw`
# which caches on CDN), paste, **Google Drive** and the canonical relay.
# 8. TELEMETRY: upload the node status, connection data and
# **an installation report** (what was installed, with what sha256, how much
# it took, what failed).  Root reads Drive and knows what's going on WITHOUT opening ADB.
#   9. DIAGNÓSTICO de verdad: `--diagnostico` audita daemon, /health local,
# tunnel, watchdog, keeper, cloudflared, channel, credentials, space
# disk, binary in service vs. on disk and freshness of the process, and
# Publish the report to Drive.
# 10. IT IS IDEMPOTENT: if it is already installed and the tunnel responds, it is NOT touched
# nothing (killing the daemon or relaunching cloudflared would change the hostname and
# would blind the fleet).
#
# -----------------------------------------------------------------------------
# SECRETS
# -----------------------------------------------------------------------------
# * The GitHub token does NOT go in this file: it is searched in the routes
# mobile phone (0600) and, if it is not there, it is explained how to put it.
# * The Drive token NEVER leaves the 0600 credentials file: the
#     daemon lo refresca solo (`google_auth`). Este script no lo imprime.
# * The repo is PUBLIC: nothing is uploaded here with credentials or data from the
# device. Sensitive artifacts go to the PRIVATE Drive folder.
# =============================================================================
set -u

# --- identity --------------------------------------------------------------
SELF="$0"
case "$SELF" in /*) ;; *) SELF="$PWD/$SELF" ;; esac
REPO_SLUG="boolforge/megadaemon"
REPO_RAW="https://raw.githubusercontent.com/$REPO_SLUG/main"
REPO_API="https://api.github.com/repos/$REPO_SLUG"
RELEASES_LATEST="https://github.com/$REPO_SLUG/releases/latest"

# --- destination (is detected) --------------------------------------------------
PREFIX="/data/adb/megadaemon"          # persistente, lo usa Magisk
STATE="$PREFIX/state"
LOGDIR="$PREFIX/state"
BUNDLE_ASSET="megadaemon-movil.tar.gz"
PUBLISH_ASSET="channel-publish-arm64"
DAEMON="$PREFIX/megadaemon-core"
ENV_FILE="$PREFIX/megadaemon.env"
PORT=9090

# --- daemon environment (CRITICAL) ------------------------------------------
# ⚠️ Without this the daemon reads/writes the state in
# `/data/user/0/com.agy/files/megadaemon/state` (el de la app Antigravity,
# `rust-core/src/state_dir.rs:17`) y NO en el nuestro ⇒ el canal queda
# empty and the telemetry is uploaded to Drive without the tunnel URL.  The supervisor
# (`deploy/99-megadaemon.sh:48`) lo exporta; aquí también.
export MEGADAEMON_PREFIX="$PREFIX"
export MEGADAEMON_STATE_DIR="$STATE"
export MEGADAEMON_BIN="$DAEMON"

# --- options ---------------------------------------------------------------
MODO="instalar"          # instalar | diagnostico | solo-telemetria | pc
FORCE=0
SIN_TELEMETRIA=0
SIN_PUBLICAR=0
REINTENTOS=5
TIMEOUT_S=120
# El paquete LOCAL (one-liner autocontenido): con `--bundle-dir` no se
# No release is resolved nor is anything downloaded (the package is already inside).
# ⚠️ Se inicializan aqui: con `set -u`, referenciarlos sin inicializar
# THE installer KILLED (MEASURED 2026-11-30, bank).
BUNDLE_DIR=""
BUNDLE_LOCAL=""
# La COPIA de toda la salida a un fichero con nombre (pide el jefe):
#   sh -c 'curl ... | sh -s -- --log instalacion.md'
#   MD_LOG=instalacion.md sh -c 'curl ... | sh'
LOG_COPIA="${MD_LOG:-}"

# "--log nombre" (con espacio) se normaliza a "--log=nombre": el bucle de
# opciones de abajo no puede coger el argumento siguiente.
_n=0
while [ "$_n" -lt "$#" ]; do
  _a="$1"; shift
  if [ "$_a" = "--log" ] && [ "$_n" -lt "$#" ]; then
    _v="$1"; shift
    set -- "$@" "--log=$_v"
  else
    set -- "$@" "$_a"
  fi
  _n=$((_n + 1))
done

for a in "$@"; do
  case "$a" in
    --diagnostico|--verificar) MODO="diagnostico" ;;
    --doctor)                  MODO="doctor" ;;
    --reconectar)              MODO="reconectar" ;;
    --instalar|--arreglar)     MODO="instalar" ;;
    --pc)                      MODO="pc" ;;
    --solo-telemetria)         MODO="solo-telemetria" ;;
    --force)                   FORCE=1 ;;
    --sin-telemetria)          SIN_TELEMETRIA=1 ;;
    --sin-publicar)            SIN_PUBLICAR=1 ;;
    --reintentos=*)            REINTENTOS="${a#*=}" ;;
    --timeout=*)               TIMEOUT_S="${a#*=}" ;;
    --token=*)                 GH_TOKEN="${a#*=}" ;;
    --bundle-dir=*)            BUNDLE_DIR="${a#*=}" ;;
    --bundle=*)                BUNDLE_LOCAL="${a#*=}" ;;
    --log=*)                   LOG_COPIA="${a#*=}" ;;
    --log)                     LOG_COPIA="${MD_LOG_ESPERA:-}" ;;
    -h|--help) sed -n '2,70p' "$SELF" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) printf 'opción desconocida: %s\n' "$a" >&2; exit 2 ;;
  esac
# --- la COPIA de toda la salida a un fichero con nombre ---------------------
# MEDIDO (2026-12-07, el jefe): el one-liner solo escribia en pantalla y el
# log del instalador solo cogia lo que pasaba por say(): los AVISOS y la
# salida cruda de los comandos (los JSON) se perdian, y para tener la sesion
# completa habia que lanzar "script" a mano.
#
# Aqui se copia TODO (stdout y stderr) a un fichero con el nombre pedido,
# sin tocar el resto del script: un FIFO + tee.  Si algo falla (no hay
# mkfifo, no se puede escribir) el script SIGUE y lo dice: la salida por
# pantalla nunca se pierde.
#
# MEDIDO (la prueba del mecanismo): el trap cierra los descriptores ANTES
# de esperar al tee (si no, el tee espera un EOF que no llega porque el
# escritor sigue abierto y el script se queda colgado).
if [ -n "$LOG_COPIA" ]; then
  case "$LOG_COPIA" in
    /*) RUTA_LOG="$LOG_COPIA" ;;
    *)  RUTA_LOG="$PWD/$LOG_COPIA" ;;
  esac
  DIR_LOG="${RUTA_LOG%/*}"
  [ "$DIR_LOG" = "$RUTA_LOG" ] && DIR_LOG="."
  if mkdir -p "$DIR_LOG" 2>/dev/null && : >>"$RUTA_LOG" 2>/dev/null; then
    FIFO_LOG="${TMPDIR:-/tmp}/md-oneliner-log.$$"
    if command -v mkfifo >/dev/null 2>&1 && command -v tee >/dev/null 2>&1 \
       && mkfifo "$FIFO_LOG" 2>/dev/null; then
      tee -a "$RUTA_LOG" <"$FIFO_LOG" &
      TEE_PID=$!
      exec >"$FIFO_LOG" 2>&1
      trap 'exec 1>&- 2>&-; wait "$TEE_PID" 2>/dev/null; rm -f "$FIFO_LOG" 2>/dev/null' EXIT INT TERM
      printf '[%s] copia de toda la salida en: %s\n' "$(date -u +%H:%M:%S)" "$RUTA_LOG"
    else
      printf '[%s] AVISO: este shell no tiene mkfifo/tee: se sigue SIN copiar la salida\n' "$(date -u +%H:%M:%S)" >&2
    fi
  else
    printf '[%s] AVISO: no se puede escribir en %s: se sigue SIN copiar la salida\n' "$(date -u +%H:%M:%S)" "$RUTA_LOG" >&2
  fi
fi

done

# Validación de las opciones numéricas (un `--reintentos=abc` rompería el
# bucle `[ "$i" -le "abc" ]` con un error de shell).
case "$REINTENTOS" in ''|*[!0-9]*) REINTENTOS=5 ;; esac
case "$TIMEOUT_S" in ''|*[!0-9]*) TIMEOUT_S=120 ;; esac
[ "$REINTENTOS" -lt 1 ] && REINTENTOS=1
[ "$REINTENTOS" -gt 20 ] && REINTENTOS=20
[ "$TIMEOUT_S" -lt 30 ] && TIMEOUT_S=30

# --- log --------------------------------------------------------------------
# `say` escribe SIEMPRE en el log de disco: es lo que el root lee desde Drive
# when the cell phone does not respond.  A log only on the screen is of no use.
#
# MEASURED (2026-11-27) in Termux WITHOUT root: the log was in
# /data/adb/megadaemon/state/installer.log, which cannot be done without root
# create, and it said "Permission denied" on EVERY line of the installer (the
# message covered the entire installation).  Now looking for a place
# WRITABLE; If there is none, it remains silent: the screen is fine.
LOGFILE=""
WORKDIR=""
for _cand in "$STATE/instalador.log" \
            "$HOME/.megadaemon/instalador.log" \
            "/data/data/com.termux/files/home/.megadaemon/instalador.log" \
            "${TMPDIR:-/tmp}/megadaemon-instalador.log"; do
  _d="${_cand%/*}"
  [ "$_d" = "$_cand" ] && _d="."
  if mkdir -p "$_d" 2>/dev/null && : >>"$_cand" 2>/dev/null; then
    LOGFILE="$_cand"
    WORKDIR="$_d"
    break
  fi
done
[ -z "$WORKDIR" ] && WORKDIR="${TMPDIR:-/tmp}"
say() {
  printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"
  if [ -n "$LOGFILE" ]; then
    { printf '[%s] %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >>"$LOGFILE"; } 2>/dev/null
  fi
}
warn() { printf '[%s] AVISO: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; }
die()  { printf '[%s] ERROR: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; exit 1; }

# ===========================================================================
# DOCTOR / RECONNECT MODE: the forensic core (mddoctor, in C) as ROOT.
# It does not install anything: it diagnoses (and optionally reconnects) the mobile as it is
# how are you doing.  It is what is used when the daemon is DEAD, which is
# exactly when the bundle cannot be installed.
# ===========================================================================
DOC="$PREFIX/mddoctor"

modo_doctor() {
  say "=== doctor: diagnostico forense del movil (como root) ==="
  if ! r "test -x '$DOC'" >/dev/null 2>&1; then
    warn "no hay mddoctor ejecutable en $DOC"
    if [ "$SOBRA_ROOT" != "1" ] && [ -z "$AS_ROOT" ]; then
      warn "y ademas no hay root: el prefijo $PREFIX es de root"
      warn "concede root a Termux (Magisk) y reintenta"
    else
      warn "para instalarlo: ejecuta el one-liner SIN --doctor"
    fi
    warn "mientras tanto, el diagnostico nativo del daemon:"
    r "'$DAEMON' doctor" 2>/dev/null || true
    return 1
  fi
  say "nucleo forense: $(r "wc -c < '$DOC'" | head -1 | tr -d ' \r\n') B"
  if [ "$MODO" = "reconectar" ]; then
    say "--- reconexion (relanza tunel/daemon si hacen falta) ---"
    r "'$DOC' reconectar --apply --espera 30" 2>&1
    return $?
  fi
  say "--- estado (salud) ---"
  r "'$DOC' salud" 2>&1
  say "--- entorno y permisos reales ---"
  r "'$DOC' entorno" 2>&1
  return 0
}

# ===========================================================================
# 0) AUTODETECCIÓN
# ===========================================================================
ES_ANDROID=0
ES_TERMUX=0
# MEASURED (2026-11-27): el detector miraba `/data/adb`, que Termux NO puede
# leer sin root => decia "android: 0", se creia en un PC y NUNCA pedia
# root => no instalaba nada.  Ahora se detecta por lo que SI se puede ver
# without root: /system (readable by everyone), Termux's own path, getprop and
# uname -o.
if [ -d "/system/bin" ] || [ -f "/system/build.prop" ] || [ -x /system/bin/getprop ] \
   || [ -d "/data/data/com.termux" ] || [ "$(uname -o 2>/dev/null)" = "Android" ]; then
  ES_ANDROID=1
fi
[ -d "/data/data/com.termux/files/usr" ] && ES_TERMUX=1

SOBRA_ROOT=0
[ "$(id -u)" = "0" ] && SOBRA_ROOT=1

if [ "$ES_ANDROID" = "1" ] || [ "$ES_TERMUX" = "1" ]; then
  DESTINO="movil"
else
  DESTINO="pc"
fi
[ "$MODO" = "pc" ] && DESTINO="pc"

ARQ=""
case "$(uname -m)" in
  aarch64|arm64) ARQ="arm64" ;;
  x86_64|amd64)  ARQ="x86_64" ;;
  *) ARQ="" ;;
esac

# El binario de downloader: curl > wget > el propio daemon (que trae HTTP
# native in Rust). MEASURED: on mobile the Android shell does NOT have curl or
# wget (`toybox wget` -> "Unknown command", rc=127), pero Termux suele
# bring them. That's why there are three layers.
# MEASURED (2026-11-28, mobile): when the script runs AS ROOT (via
# `su -mm -c`, que es como lo lanza el restaurador) el PATH es el de root
# (/system/bin) y no hay curl ni wget, aunque Termux los tenga => el
# The installer was left WITHOUT a downloader and could not update the binary.
# The Termux bin is added to the PATH before searching.
# MEASURED (2026-11-30, mobile): root shell PATH may not have
# /system/bin, and then the TERMUX tools are used (which in
# /data/adb fail).  They get BOTH, with the Android ones first: the
# restorer SI measures the disk with /system/bin/df and does well.
for _d in /system/bin /data/data/com.termux/files/usr/bin; do
  if [ -d "$_d" ]; then
    case ":$PATH:" in *":$_d:"*) ;; *) PATH="$_d:$PATH" ;; esac
  fi
done
export PATH
CURL=""
for c in curl wget; do
  if command -v "$c" >/dev/null 2>&1; then CURL="$c"; break; fi
done

say "=== entorno detectado ==="
say "destino: $DESTINO | android: $ES_ANDROID | termux: $ES_TERMUX | root: $SOBRA_ROOT"
say "arquitectura: ${ARQ:-desconocida} | downloader: ${CURL:-NINGUNO (usaré el daemon)}"

if [ "$DESTINO" = "movil" ] && [ "$ES_TERMUX" = "1" ] && [ -z "$CURL" ]; then
  warn "no hay curl ni wget en Termux: instala uno con 'pkg install curl'"
  warn "o vuelve a ejecutar el one-liner desde un PC con adb (--pc)"
fi

# MEASURED (2026-11-28, mobile): Android shell (mksh) tries to save the
# history when exiting a script read from stdin and writes to stderr
# "fc: history functions not available."  It is HARMLESS noise (it can no longer
# contaminar nada: `r()` no fusiona stderr con stdout).
# OJO: NO se usa `set +H` para callarlo: en `dash` (POSIX sh) una opcion
# invalida de `set` es un error FATAL y mata el script en silencio (MEASURED:
# the installer stopped right after "environment detected").
HISTFILE=

# --- real root (on Android, 'su -mm'; on Termux 'sudo' is a wrapper) ---
AS_ROOT=""
if [ "$SOBRA_ROOT" = "1" ]; then
  AS_ROOT=""
elif [ "$ES_ANDROID" = "1" ] || command -v su >/dev/null 2>&1 \
     || command -v sudo >/dev/null 2>&1; then
  # If there is ALREADY root, it is USED: the user is not asked to grant it again.
  # They are tested in order and you are left with the first one that ACTUALLY gives uid 0:
  # sudo -n (without password: -n, to avoid hanging waiting for a
  # password that does not exist in a terminal)
  # su -c (modern Magisk)
  # su -mm -c (Magisk legacy, "mount master")
  # /system/bin/su ... (Magisk mounts it there, and it is not always in the PATH
  #                         de Termux)
  # Con `</dev/null` el `su` que pida contrasena falla en vez de COLGARSE.
  # Magisk asks for permission on the screen: it is normal, you have to accept it.
  for _c in "sudo -n" "su -c" "su -mm -c" "/system/bin/su -c" "/system/bin/su -mm -c"; do
    if $_c "id -u" </dev/null 2>/dev/null | grep -q '^0$'; then
      AS_ROOT="$_c"
      break
    fi
  done
  if [ -z "$AS_ROOT" ]; then
    warn "no se pudo obtener root: concede root a Termux en el panel de Magisk y reintenta"
  else
    say "root obtenido con: $AS_ROOT"
  fi
fi

# --- EXECUTION MECHANISM: TESTED on the device, not assumed ----
# MEASURED (2026-11-30, mobile): the DIRECT order works and the one that goes through
# `r` NO, y NO se sabe por que (el `sh -c` fallo el 2026-11-29 y el `eval`
# ruling on 2026-11-30).  Guessing would be guessing again, so PROOF
# the mechanisms on the phone itself and the first one that works correctly is used.
# TRUE.  Additionally, the LITERAL error of each failed attempt is printed: the log
# He tells the truth instead of staying silent.
MECANISMO=""
MECANISMO_ANTES=""
MECANISMOS_ALT=""
_EP=""

# Una copia EXACTA de `r` (mismo cuerpo, misma redireccion en la llamada):
# the probe has to measure the SAME way it is actually used.
_mini_r() {
  # $1 = mecanismo ; $2 = la orden (con su redireccion DENTRO)
  case "$1" in
    eval)    eval "$2" ;;
    sh)      sh -c "$2" ;;
    as_root) $AS_ROOT "$2" ;;
    *)       return 1 ;;
  esac
}

_probar_mecanismo() {
  # $1 = eval|sh|as_root -> escribe un fichero.
  #
  # ⚠️ MEASURED (2026-11-30, mobile): probe tests the EXACT SHAPE it uses
  # `r`: una FUNCION con la redireccion en la llamada y UNA orden con su
  # redireccion dentro (SIN `&& cat` detras).  La sonda de antes usaba la
  # forma con `&& cat` y decia "eval funciona" mientras que `r` NO
  # funcionaba => se elegia el mecanismo equivocado y el movil se quedaba
  # no data in the report (and with the tunnel unread).
  # The EFFECT is checked FROM OUTSIDE (the file and its contents), never
  # from within the mechanism itself.
  rm -f "$_EP" 2>/dev/null
  _err=$( { _mini_r "$1" "printf ok > '$_EP'"; } 2>&1 )
  if [ -s "$_EP" ] && [ "$(cat "$_EP" 2>/dev/null)" = "ok" ]; then
    return 0
  fi
  # El error LITERAL se queda en `_err` (para el log: el jefe no adivina, el
  # log says so).  Nothing is printed here: this function is used as
  # CONDITION and its output will go to the log, not to the screen.
  [ -n "$_err" ] || _err="no se pudo escribir $_EP"
  return 1
}

detectar_mecanismo() {
  _EP="$PREFIX/.mdprobe.$$"
  # ⚠️ MEASURED (2026-11-30, banco): con `: >>fichero` la redireccion FALLIDA
  # de un builtin ESPECIAL (`:`) es un error FATAL en POSIX => el shell MUERE
  # (and the installer remained silent without saying anything).  That's why the file is touched
  # in a SUBSHELL: if you can't, say it and continue.
  if ! ( : >>"$_EP" ) 2>/dev/null; then
    _EP="${WORKDIR:-/data/local/tmp}/.mdprobe.$$"
    ( : >>"$_EP" ) 2>/dev/null
  fi
  rm -f "$_EP" 2>/dev/null
  # Candidates: this shell (eval), a child (sh) and the actual escalation (su).
  # ⚠️ Si NO somos root, la escalada es la que vale: `r` se usa sobre rutas
  # de ROOT (/data/adb es 0700), asi que un `eval` que "funciona" en el
  # user directory is NOT useful.  MEASURED (2026-11-30, bank): without this the
  # telemetry was published with the user's uid and not the root's.
  if [ "$SOBRA_ROOT" = "1" ]; then
    _cands="eval sh"
  elif [ -n "$AS_ROOT" ]; then
    _cands="as_root eval sh"
  else
    _cands="eval sh"
  fi
  MECANISMOS_ALT=""
  for _m in $_cands; do
    if _probar_mecanismo "$_m"; then
      MECANISMO="$_m"
      MECANISMO_ANTES="$_m"
      # The rest remain as RESERVES: if this one explodes mid-installation,
      # `r` prueba el siguiente (cadena de estrategias).
      MECANISMOS_ALT=$(printf '%s' "$_cands" | tr ' ' '\n' | grep -v "^$_m$" | tr '\n' ' ')
      rm -f "$_EP" 2>/dev/null
      return 0
    fi
    say "  mecanismo '$_m': NO funciona -> $(printf '%s' "$_err" | tr '\n' '|' | cut -c1-160)"
  done
  rm -f "$_EP" 2>/dev/null
  # None of them work: the one from this shell is left (it's the one that worked
  # always) and it is notified, so that the log says what is happening.  The rest remain
  # como RESERVA: `r` los probara si este falla (cadena de estrategias).
  MECANISMO="eval"
  MECANISMO_ANTES="eval"
  MECANISMOS_ALT="$_cands"
  warn "  ningun mecanismo de ejecucion responde: se usa 'eval' (puede fallar)"
  return 1
}

# Run a command as root if necessary.
r() {
  # MEASURED (2026-11-30, movil): ni `eval` ni `sh -c` respondian ahi.  Este
  # interruptor existe para el BANCO: con MD_R_ROTO=1, `r` falla SIEMPRE
  # (like on mobile) and it is verified that the installer installs the same way
  # via DIRECT (which is what MEASURED worked on the phone).
  if [ "${MD_R_ROTO:-0}" = "1" ]; then
    return 1
  fi
  # MEASURED (2026-11-28, movil): esto era `... 2>&1` y ROMPIA todas las
  # measures.  The Android shell (mksh) writes "fc: history functions not
  # available" in stderr when exiting a script read from stdin; merged with
  # stdout, ese ruido quedaba como ULTIMA LINEA de la salida => todo
  # `tail -1` leia la linea equivocada => `df` devolvia "history" en vez de
  # los KB => "quedan 0 MB libres" con 26 GB libres de verdad (y el
  # installer refused to install).  Now stderr is NOT merged: the error
  # It is still seen on the screen, but it cannot contaminate what is parsed.
  # (Commands that need your stderr silence it inside, with
  #  `2>/dev/null`.)
  # MEASURED (2026-11-29, movil): las ordenes que pasaban por `sh -c`
  # FALLABAN en el movil: `df` devolvia VACIO ("quedan 0 MB libres"), el
  # `cp` del respaldo no hacia nada y el `tar` no extraia el bundle
  # ("the bundle could not be extracted").  On the other hand, DIRECT calls from
  # this same script (curl, sha256sum, mktemp, wc) DID work.
  # => El eslabon roto era el hijo `sh -c`.  Ahora, si YA somos root, la
  # orden se ejecuta AQUI MISMO (con `eval`), sin hijo de por medio; si
  # no, se sigue usando `su`.
  case "$MECANISMO" in
    sh)      sh -c "$1" ;;
    as_root) $AS_ROOT "$1" ;;
    su-mm)   su -mm -c "$1" ;;
    su)      su -c "$1" ;;
    *)       eval "$1" ;;
  esac
  _rc=$?
  # MEASURED (2026-11-30, mobile): a mechanism can EXPLODE in the middle
  # instalacion (el `eval` del movil).  Si da un error REAL (rc >= 2: el 1 es
  # el "falso" legitimo de un `test`), se prueba el siguiente mecanismo y se
  # Remember which one worked (the phone says so in the log).
  if [ "$_rc" -ge 2 ] 2>/dev/null; then
    for _m2 in $MECANISMOS_ALT; do
      case "$_m2" in
        sh)      sh -c "$1" ;;
        as_root) $AS_ROOT "$1" ;;
        su-mm)   su -mm -c "$1" ;;
        su)      su -c "$1" ;;
        *)       eval "$1" ;;
      esac
      _rc2=$?
      if [ "$_rc2" = "0" ] || [ "$_rc2" = "1" ]; then
        _rc=$_rc2
        MECANISMO="$_m2"
        warn "  [r] el mecanismo '$MECANISMO_ANTES' fallo (rc=$_rc); ahora uso '$_m2'"
        MECANISMO_ANTES="$_m2"
        break
      fi
    done
  fi
  # MEASURED (2026-11-30, mobile): there were errors WITHOUT ANY visible ERROR (not one
  # linea de `tar`), asi que no se podia saber que habia pasado.  Ahora cada
  # REAL failure (rc different from 0 and 1; 1 is the normal "false" of a
  # `test`) se avisa, y con MD_TRACE=1 se ve TODAS las llamadas.
  if [ "${MD_TRACE:-0}" = "1" ]; then
    printf '[r rc=%s] %s\n' "$_rc" "$1" >&2
  elif [ "$_rc" != "0" ] && [ "$_rc" != "1" ]; then
    warn "  [r] fallo (rc=$_rc): $1"
  fi
  return "$_rc"
}

# --- DIRECT ORDER, with truth arguments (without string and without child) --------
# MEASURED (2026-11-30, mobile): what DOES work on the phone is the order
# DIRECTA.  `rr` la ejecuta con sus argumentos reales (sin `eval`, sin
# `sh -c`, sin cadena que reinterpretar): si ya somos root, se ejecuta aqui
# mismo; si no, se escala con `r`.
# ⚠️ `rr` NO admite redirecciones (serian argumentos literales): para eso,
# `r` con su cadena, o el comando directo en el sitio.
rr() {
  if [ "$SOBRA_ROOT" = "1" ]; then
    "$@"
    return $?
  fi
  _q=""
  for _a in "$@"; do
    _q="$_q '$(printf '%s' "$_a" | sed "s/'/'\\\\''/g")'"
  done
  r "$_q"
  return $?
}

# La detaccion se hace UNA vez, antes de la primera orden con `r`:
detectar_mecanismo
say "  mecanismo de ejecucion: $MECANISMO"

# --- questions and executions about ROOT paths ---------------------------
# MEASURED (2026-11-27, mobile SM-G998B): /data/adb is 0700 (root only).  With the
# script corriendo como usuario normal, `[ -f "$PREFIX/..." ]` da FALSO
# SIEMPRE y ejecutar "$DAEMON" da "Permission denied".  Eso producía cuatro
# real bugs, all seen on mobile:
# * "the bundle does not include the binary" with the CORRECT bundle in front
# (the bundle did come with bin/megadaemon-core: 13.101.098 B, sha256 OK);
# * no idempotence: reinstalled and changed the tunnel URL each time
# execution (the most expensive bug in this script);
# * no backup: the rollback had nothing to come back from;
# * a diagnosis that always said "NOT INSTALLED".
# All asking, reading and executing on root paths is done AS ROOT.
# MEASURED (2026-11-30, movil): la prueba dio "directo=si · via r=NO" => `r`
# It does NOT work on mobile (even if the shell is root), while the
# DIRECT calls yes.  So, if we are already root, it asks DIRECTLY (what
# es lo que funciona) y `r` queda para lo que de verdad necesita `su`.
existe() {
  if [ "$SOBRA_ROOT" = "1" ]; then [ -e "$1" ]; else rr test -e "$1"; fi
}
ejecutable() {
  if [ "$SOBRA_ROOT" = "1" ]; then [ -x "$1" ]; else rr test -x "$1"; fi
}
# Ejecuta el daemon COMO ROOT (vive en $PREFIX, que es de root).
daemon()     { r "'$DAEMON' $*" 2>&1; }

# --- the TUNNEL URL: SINGLE CRITERIA for the entire script ----------------
# MEASURED (2026-11-28, movil SM-G998B, build 4a51e82): el regex
# `https://[a-z0-9-]+\.trycloudflare\.com` TAMBIEN casa
# `https://api.trycloudflare.com` (la URL de la API que el propio cloudflared
# escribe en su log) => `$PREFIX/tunnel.url` guardaba una URL que NO es el
# tunel => la sonda de salud decia "el tunel NO responde" y el veredicto del
# installer ended in "ko" EVEN THOUGH the tunnel was LIVE (the watchdog saw
# HTTP 403 en el host real).  Ademas, el `quick` que se publica en el canal
# salia con esa URL muerta => la flota veía una URL que no contestaba.
# CRITERIO UNICO (el mismo que `deploy/99-megadaemon.sh:tunnel_url_from_log`):
#   * solo hosts de quick tunnel: `https://<etiqueta>.trycloudflare.com`;
#   * EXCLUIDOS `api.` y `developers.` (no son tuneles).
# It is written ONE time (here) and is used by the two sites that need it.
url_tunel_del_log() {
  # MEASURED (2026-11-30, movil): DIRECTO si ya somos root (por `r` no salia
  # la URL => el informe decia que el tunel no estaba).
  if [ "$SOBRA_ROOT" = "1" ]; then
    grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' "$1" 2>/dev/null \
      | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1 | tr -d '\r\n '
  else
    r "grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' '$1' 2>/dev/null | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1" | tr -d '\r\n '
  fi
}

# --- process inventory BY /proc (toybox does not have reliable pgrep -f) ---
# MEASURED (2026-11-27, móvil SM-G998B): `pgrep -f` y `pkill -f` NO son de
# fiar en toybox (el shell de Android) => la limpieza de duplicados NO
# IT KILLED NOTHING and the mobile was left with 6 supervisors, 6 daemons, 6
# cloudflared y 5 watchdogs (load 58 => el túnel no podía arrancar y cada
# watchdog relanzaba cloudflared por su cuenta => hostname nuevo cada 60 s
# and the blind fleet).
# Here the PIDs are listed by reading /proc AS ROOT (the cmdline of a process
# de root sólo lo lee root) y luego se descarta el envoltorio `sh -c` (matar
# a wrapper does NOT kill the daemon: on the contrary, the good one is killed and the
# packaging).  Multiple substrings are supported ("cloudflared" + "tunnel").
# MEASURED (2026-11-27, bank): if the cmdline is NOT readable (zombie process
# o PID ficticio del laboratorio), el PID se acepta tal cual => el banco
# can simulate duplicates without touching real host processes.
proc_pids() {
  _pat=$1; shift
  # ⚠️ MEASURED (2026-11-28, banco): el `sed` va en este ORDEN a proposito.
  # `grep -l` devuelve la RUTA ("/proc/1234/cmdline").  Con `s#^.*/##`
  # (VORAZOUS) ate "/proc/1234/" and the result was "cmdline", not the PID
  # => `kill -9 cmdline` no mataba NADA y la limpieza de duplicados del movil
  # It was still a no-op.  First remove "/cmdline" and THEN the
  # directory (which is the PID).
  _cand=$(grep_proc "$_pat" | sed 's#/cmdline$##; s#.*/##')
  [ -z "$_cand" ] && return 0
  for _p in $_cand; do
    # MEASURED (2026-11-28, banco): `r` fusiona stderr con stdout => el
    # shell error ("cannot open /proc/999/cmdline") came as if
    # fuera el cmdline => el PID se DESCARTABA y la limpieza no mataba
    # nada.  Con `cat 2>/dev/null < ...` el 2>/dev/null se aplica ANTES de
    # la redireccion => el error del shell tambien se calla y el cmdline
    # unreadable comes out EMPTY (which is what distinguishes "unreadable").
    if [ "$SOBRA_ROOT" = "1" ]; then
      _pc=$(cat "/proc/$_p/cmdline" 2>/dev/null | tr '\0' ' ')
    else
      _pc=$(r "cat '/proc/$_p/cmdline' 2>/dev/null | tr '\0' ' '")
    fi
    if [ -n "$_pc" ]; then
      case "$_pc" in *"sh -c"*) continue ;; esac
      case "$_pc" in *"$_pat"*) ;; *) continue ;; esac
      _ok=1
      for _x in "$@"; do
        case "$_pc" in *"$_x"*) ;; *) _ok=0 ;; esac
      done
      [ "$_ok" = "1" ] || continue
    fi
    printf '%s\n' "$_p"
  done
  return 0
}
proc_vivo() { [ -n "$(proc_pids "$@")" ]; }

# Mata un PID forzando el binario EXTERNO de `kill`.
# MEASURED (2026-11-28, banco): `kill` es un BUILTIN de sh/dash => el builtin
# tapa al binario y el `kill` de mentira del banco (que es el que sabe qué
# PIDs "existen") NUNCA se ejecutaba.  `env kill` sí llega al binario: en el
# mobile the one from toybox, at the bank the fake one.  The built-in is in reserve.
matar_pid() {
  # MEASURED (2026-11-30, movil): DIRECTO cuando ya somos root (por `r` no
  # mataba NADA ahi => el movil se quedaba con el pastel de procesos).
  if [ "$SOBRA_ROOT" = "1" ]; then
    env kill -9 "$1" 2>/dev/null || kill -9 "$1" 2>/dev/null
    return $?
  fi
  r "env kill -9 $1 2>/dev/null || kill -9 $1 2>/dev/null" >/dev/null 2>&1
}

# Leave ONE of each role on the stack (the OLDEST: the order of /proc is
# numerical) and kills the leftovers.
# ⚠️ User processes are NEVER touched: only those from the MegaDaemon stack.
dejar_uno() {
  _pat=$1; _tag=$2; shift 2
  _pids=$(proc_pids "$_pat" "$@")
  [ -z "$_pids" ] && return 0
  _n=0
  for _p in $_pids; do
    _n=$((_n + 1))
    if [ "$_n" -gt 1 ]; then
      # `env kill` (y no el builtin) para que en el banco llegue al `kill`
      # lying; on the mobile it falls into the toybox kill.
      matar_pid "$_p"
      say "  $_tag duplicado (PID $_p): eliminado (se deja el más antiguo)"
    fi
  done
  [ "$_n" -gt 1 ] && return 1
  return 0
}

# Clear the MULTIPLIED stack before booting anything else.
# MEASURED (2026-11-27, mobile): was the cause of the "Android pie": 6
# supervisores + 6 cloudflared + 5 watchdogs => load 58, el túnel no
# It started and the URL changed every minute.
#
# MEASURED (2026-11-28, mobile SM-G998B, build 4a51e82): ORDER of death
# That's what was wrong.  The installer killed like this: non-canonical supervisors →
# duplicados por rol (`dejar_uno` deja el más ANTIGUO) → copias de service.d
# → ALL daemons → launch one.  But the keeper relaunches the supervisor and
# the supervisor relaunches the daemon: killing them in that order lets them
# RE-BUILD.  At the end of the cleanup, 4 supervisors were still alive,
# 4 watchdogs, 5 cloudflared y 6 daemons (load1=58).
# Mata los `tr` COLGADOS que dejaron las versiones viejas del stack.
# MEASURED (2026-11-30, mobile): those versions read the cmdline of LOS 849
# procesos con un `tr` POR CADA UNO => ~850 forks por barrido, y lo hacian
# 4 scripts cada 60 s.  La cola de `tr` se acumulo (MEASURED: 2 procesos con
# 3 hours of CPU each), the mobile was with load1=26 and the daemon did NOT start.
# La FIRMA es el argv: "tr" y a continuacion "\0" (un `tr` de verdad lleva
# "tr SET1 SET2" con sets normales; el nuestro lleva el escape "\0" suelto).
matar_tr_colgados() {
  _n=0
  if [ "$SOBRA_ROOT" = "1" ]; then
    _cands=$(grep -lsaF '\0' /proc/[0-9]*/cmdline 2>/dev/null)
  else
    _cands=$(r "grep -lsaF '\\0' /proc/[0-9]*/cmdline 2>/dev/null")
  fi
  for _f in $_cands; do
    _p=${_f%/cmdline}
    _pid=${_p##*/}
    if [ "$SOBRA_ROOT" = "1" ]; then
      # OJO: `_f` es el FICHERO (…/cmdline); `_p` es su directorio.
      _argv=$(head -c 4096 "$_f" 2>/dev/null | tr '\0' '\n')
    else
      _argv=$(r "head -c 4096 '$_f' 2>/dev/null | tr '\0' '\n'")
    fi
    _a1=$(printf '%s\n' "$_argv" | sed -n '1p')
    _a2=$(printf '%s\n' "$_argv" | sed -n '2p')
    [ "$_a1" = "tr" ] || continue
    [ "$_a2" = '\0' ] || continue
    if matar_pid "$_pid"; then
      say "  'tr' COLGADO (PID $_pid) terminado (el movil iba con load 26)"
      _n=$((_n + 1))
    fi
  done
  [ "$_n" -gt 0 ] && say "  ($_n proceso(s) 'tr' colgado(s) terminado(s))"
  return 0
}

# The correct order is the INVERSE of the boot order:
# cloudflared → watchdog → keeper → supervisor → daemon
# (the one who can resurrect the others is killed first) and the only one
# supervisor who remains is the CANONICAL
# (`/data/adb/service.d/99-megadaemon.sh`, comparando el argv ELEMENTO a
# element).
limpiar_stack_duplicado() {
  say "--- limpiando duplicados del stack (si los hay) ---"
  # 0) Los `tr` COLGADOS de las versiones viejas del stack.
  # MEASURED (2026-11-30, mobile): old versions read the LOS cmdline
  # 849 procesos con un `tr` POR CADA UNO; con 4 scripts del stack barriendo
  # cada 60 s la cola de `tr` se acumulo (MEASURED: 2 procesos `tr` con 3 h de
  # CPU cada uno) y el movil se ahogo (load1=26) => el daemon no arrancaba y
  # el verificador daba 5 FALLA.  La FIRMA es el argv: "tr" y luego "\0"
  # (un `tr` de verdad lleva "tr SET1 SET2" con sets normales).
  matar_tr_colgados
  # 1) cloudflared: the one who can resurrect the tunnel.
  dejar_uno "cloudflared" "cloudflared" "tunnel"
  # 2) watchdog: the one who resurrects the cloudflared.
  dejar_uno "tunnel-watchdog.sh" "watchdog"
  # 3) keeper: the one who resurrects the supervisor (with four keepers alive,
  # When the supervisor falls, the four fight to relaunch him and
  # four supervisors left).
  dejar_uno "97-megadaemon-keeper.sh" "keeper"
  # 4) supervisor: of all those who remain, ONLY the canonical one remains.
  matar_supervisores_no_canonicos
  # 5) daemon: the LAST one.  EVERYONE is killed (whoever is launched right after is
  # that of the new binary) and, since there is only one supervisor left, there is no
  # race to relaunch it.
  matar_daemons
  return 0
}

# Kill ALL daemons (not just duplicates) before relaunching the
# ours: so the new daemon is the only and most recent one.
matar_daemons() {
  for _p in $(proc_pids "megadaemon-core" "cockpit"); do
    matar_pid "$_p"
  done
  return 0
}

# Plants the GitHub token in the prefix (0600) if one has been passed.
# MEASURED (2026-11-27): the channel to the repo was NOT published because the token was not
# estaba en el móvil; el paso manual (printf > .gh_token) queda aquí
# encoded, without printing the token in any log.
# ⚠️ The COMMAND LINE token controls the environment token (this block
# runs AFTER options parsing: otherwise I would step on it).
GH_TOKEN="${MEGADAEMON_GH_TOKEN:-${GH_TOKEN:-}}"
plantar_token() {
  [ -n "$GH_TOKEN" ] || return 0
  case "$GH_TOKEN" in
    ghp_*|github_pat_*|gho_*) : ;;
    *) warn "el token no tiene forma de token de GitHub: se ignora"; return 1 ;;
  esac
  if [ "$SOBRA_ROOT" = "1" ]; then
    printf '%s' "$GH_TOKEN" > "$PREFIX/.gh_token" && chmod 600 "$PREFIX/.gh_token"
    _ok=$?
  else
    r "printf '%s' '$GH_TOKEN' > '$PREFIX/.gh_token' && chmod 600 '$PREFIX/.gh_token'" >/dev/null 2>&1
    _ok=$?
  fi
  if [ "$_ok" = "0" ]; then
    say "token de GitHub plantado en $PREFIX/.gh_token (0600)"
    informe_paso "token_github" true "plantado en $PREFIX/.gh_token"
  else
    warn "no se pudo plantar el token en $PREFIX/.gh_token"
    informe_paso "token_github" false "no se pudo escribir"
  fi
  return 0
}

# The COMMAND BUS (Drive): the only command channel that works WITHOUT
# tunnel.  MEASURED (2026-11-27): with the quick tunnel down, the cell phone continued
# recibiendo órdenes por el tablón de Drive => hay que dejarlo SIEMPRE
# encendido (`bus.ciclo_min`).
asegurar_bus() {
  # MEASURED (2026-11-30, mobile): the bus is activated DIRECTLY if we are already root
  # (por `r` no se tocaba el fichero => el canal al repo se quedaba mudo).
  if [ "$SOBRA_ROOT" = "1" ]; then
    [ -f "$ENV_FILE" ] || return 0
    if grep -q '^bus.ciclo_min=' "$ENV_FILE" 2>/dev/null; then
      sed -i 's/^bus.ciclo_min=.*/bus.ciclo_min=10/' "$ENV_FILE" 2>/dev/null
    else
      printf 'bus.ciclo_min=10\n' >> "$ENV_FILE" 2>/dev/null
    fi
    if grep -q '^bus.ciclo_min=' "$ENV_FILE" 2>/dev/null; then
      say "bus de ordenes (Drive) activo: bus.ciclo_min=10"
    fi
    return 0
  fi
  r "test -f '$ENV_FILE'" >/dev/null 2>&1 || return 0
  if r "grep -q '^bus.ciclo_min=' '$ENV_FILE'" >/dev/null 2>&1; then
    r "sed -i 's/^bus.ciclo_min=.*/bus.ciclo_min=10/' '$ENV_FILE'" >/dev/null 2>&1
  else
    r "printf 'bus.ciclo_min=10\n' >> '$ENV_FILE'" >/dev/null 2>&1
  fi
  r "grep -q '^bus.ciclo_min=' '$ENV_FILE'" >/dev/null 2>&1 \
    && say "bus de ordenes (Drive) activo: bus.ciclo_min=10"
  return 0
}

# --- .bak copies of service.d: the cause of duplicate supervisor ------
# MEASURED (2026-11-28, mobile): Magisk runs EVERYTHING that is EXECUTABLE on
# `/data/adb/service.d/`.  Una copia de seguridad del supervisor ahi
# (`99-megadaemon.sh.bak-50k`) = un supervisor MAS en cada arranque, que
# relaunched the legacy tunnel against 8765 (without listener) and fought with it
# canonical (measured: 70 s / 133 s alternating).  Killing the process is NOT enough:
# FICHERO vuelve a cerrarlo en el siguiente arranque => hay que BORRARLO.
#
# La regla es la MISMA que `stack::limpiar_servicios_sobrantes` (Rust): solo
# files whose name begins with a canonical name of the stack and that is NOT
# They are the canonical.  Files from OTHER apps are not touched, and directories
# neither.
SERVICE_D="/data/adb/service.d"
STACK_CANONICOS="99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh"

limpiar_copias_service_d() {
  _n=0
  # MEASURED (2026-11-30, mobile): the list and deletion go LIVE if we are already
  # root (por `r` no se borraba la copia => el pastel de supervisores volvia).
  if [ "$SOBRA_ROOT" = "1" ]; then
    _files=$(ls -1 "$SERVICE_D" 2>/dev/null | tr -d '\r')
  else
    _files=$(r "ls -1 '$SERVICE_D' 2>/dev/null" | tr -d '\r')
  fi
  for _f in $_files; do
    _es_canonico=0
    for _c in $STACK_CANONICOS; do
      [ "$_f" = "$_c" ] && _es_canonico=1
    done
    [ "$_es_canonico" = "1" ] && continue
    # Only OURS: the name begins with that of a canon.
    _nuestro=0
    for _c in $STACK_CANONICOS; do
      case "$_f" in
        "${_c%.sh}"*) _nuestro=1 ;;
      esac
    done
    [ "$_nuestro" = "1" ] || continue
    if [ "$SOBRA_ROOT" = "1" ]; then
      rm -f "$SERVICE_D/$_f" 2>/dev/null
      _ok=$?
    else
      r "rm -f '$SERVICE_D/$_f'" >/dev/null 2>&1
      _ok=$?
    fi
    if [ "$_ok" = "0" ]; then
      say "  service.d: copia sobrante eliminada ($_f)"
      _n=$((_n + 1))
    fi
  done
  [ "$_n" -gt 0 ] && informe_paso "service_d_limpio" true "$_n copia(s) eliminada(s)"
  return 0
}

# --- the CANONICAL supervisor stays; copies die --------------------
# MEASURED (2026-11-28): dejar "el mas antiguo" (lo que hace `dejar_uno`) es
# ERROR: la copia `.bak-50k` se creo al actualizar, asi que es MAS ANTIGUA
# que el canonico => se quedaba el malo y se mataba el bueno.  El que se
# What remains is the one that points to the CANONICAL ROUTE.
# MEASURED (2026-11-28, mobile): there may be SEVERAL canonicals (the keeper relaunched
# el supervisor mientras el viejo seguia vivo) => del grupo canonico se
# ONLY the first remains (the oldest: /proc is in numerical order) and the
# others die.  The requirement is ONE supervisor.
matar_supervisores_no_canonicos() {
  # ⚠️ The pattern is "99-megadaemon.sh" (with .sh): the bank's grep indexes
  # the PIDs by file name ("99-megadaemon.sh.pids") and with
  # "99-megadaemon" no encontraba NINGUNO => la funcion era un no-op y la
  # .bak copy remained supervisor.
  _pids=$(grep_proc "99-megadaemon.sh" | sed 's#/cmdline$##; s#.*/##')
  [ -z "$_pids" ] && return 0
  _n=0
  _nd=0
  _canonico_vivo=0
  for _p in $_pids; do
    # The argv, element by element (NULs are separators).
    # (mismo motivo que en `proc_pids`: el error del shell contaminaba el
    # argv => se creia haber leido el cmdline de un proceso que no existe)
    if [ "$SOBRA_ROOT" = "1" ]; then
      _argv=$(cat "/proc/$_p/cmdline" 2>/dev/null | tr '\0' '\n')
    else
      _argv=$(r "cat '/proc/$_p/cmdline' 2>/dev/null | tr '\0' '\n'")
    fi
    # If the cmdline is NOT readable (zombie, dummy bank PID):
    # You DO NOT kill anyone (killing blindly is worse than leaving a duplicate).
    [ -z "$_argv" ] && continue
    _pc=$(printf '%s' "$_argv" | tr '\n' ' ')
    case "$_pc" in
      *"sh -c"*) continue ;;   # el envoltorio, no el supervisor
    esac
    # Is the supervisor CANONICAL?  The ELEMENT arguments are compared to
    # element: copy has canonical path as PREFIX
    # (`.../99-megadaemon.sh.bak-50k`) => con un `case` sobre el texto
    # united, the copy PASSED as canonical and the bad guy remained.
    if printf '%s\n' "$_argv" | grep -qx "$SERVICE_D/99-megadaemon.sh"; then
      # It is canonical: the FIRST (the oldest) remains.  The others
      # Canons also die: only ONE supervisor can remain.
      if [ "$_canonico_vivo" = "1" ]; then
        matar_pid "$_p"
        say "  supervisor canonico duplicado (PID $_p): eliminado (se queda uno)"
        _nd=$((_nd + 1))
      else
        _canonico_vivo=1
      fi
      continue
    fi
    matar_pid "$_p"
    say "  supervisor NO canonico eliminado (PID $_p)"
    _n=$((_n + 1))
  done
  [ "$_n" -gt 0 ] && informe_paso "supervisores_no_canonicos" true "$_n eliminado(s)"
  [ "$_nd" -gt 0 ] && informe_paso "supervisores_duplicados" true "$_nd eliminado(s)"
  return 0
}

# --- FINAL VERIFICATION: what you can WATCH on your mobile ----------------
# MEASURED (2026-11-28): the installer said "finished" without checking anything
# what the boss has to verify by hand.  Here it is checked and NOTED in
# the JSON report: pasting the one-liner output is enough to know the status.
#
# The verifications (each one with its why):
# 1) service.d has ONLY the canonical supervisor (Magisk runs everything
#     ejecutable de ahi => una copia = un supervisor mas en cada arranque).
# 2) there is ONE living supervisor (not four).
# 3) 8765 (0x2235, the legacy tunnel) DOES NOT have a listener.
# 4) 8080 (the one used by the app) and 9090 (the one with the daemon) DO have it.
# 5) the legacy tunnel is OFF (its URL file is empty).
# 6) the web tunnel has published its URL (without this there is nothing to paste).
# 7) the base of the instance (board.sqlite) exists: the schema lives there
# measured (the ACP sessions and the plank).
# 8) the diagnosis does not report the outdated stack.
VERIFICACIONES_OK=0
VERIFICACIONES_TOTAL=0
verificar_movil() {
  say "--- verificacion final (lo que se puede mirar en el movil) ---"
  # Three counters, not two: a check WITHOUT DATA (the daemon does not
  # informa de esa clave) NO es un fallo => no puede poner el veredicto en
  # "ok_with_warnings".  MEASURED (2026-11-28, bank): the lying daemon
  # devolvia `{"ok":true}` => todo salia "sin datos".
  VERIFICACIONES_OK=0
  VERIFICACIONES_FALLO=0
  VERIFICACIONES_SIN_DATOS=0
  VERIFICACIONES_TOTAL=0
  # MEASURED (2026-11-30, mobile): the diagnostic JSON weighs ~61 KB and the
  # ARG_MAX de este movil es ~64 KB => pasarlo por argv a `printf` daba
  # "Argument list too long" (E2BIG) and the THREE checks here came out
  # empty ("no data").  Now the diagnosis goes to a FILE and the
  # FILE: the blob travels through the pipe, never through the argv.
  _dfile="$STATE/.diag-$$.json"
  if [ "$SOBRA_ROOT" = "1" ]; then
    "$DAEMON" diagnostico --json 2>/dev/null | head -1 > "$_dfile" 2>/dev/null || : > "$_dfile"
  else
    r "'$DAEMON' diagnostico --json 2>/dev/null" | head -1 > "$_dfile" 2>/dev/null || : > "$_dfile"
  fi
  _sup=$(grep -o '"supervisores":[0-9]*' "$_dfile" 2>/dev/null | head -1 | cut -d: -f2)
  _pt=$(grep -o '"puertos":{[^}]*}' "$_dfile" 2>/dev/null | head -1)
  _desfasados=$(grep -o '"desfasados":[0-9]*' "$_dfile" 2>/dev/null | head -1 | cut -d: -f2)
  rm -f "$_dfile" 2>/dev/null

  # 1) clean service.d (POSIX: no process replacement).
  _sobras=0
  if [ "$SOBRA_ROOT" = "1" ]; then
    _files=$(ls -1 "$SERVICE_D" 2>/dev/null | tr -d '\r')
  else
    _files=$(r "ls -1 '$SERVICE_D' 2>/dev/null" | tr -d '\r')
  fi
  for _f in $_files; do
    _es_canonico=0
    for _c in $STACK_CANONICOS; do
      [ "$_f" = "$_c" ] && _es_canonico=1
    done
    [ "$_es_canonico" = "1" ] && continue
    case "$_f" in
      *megadaemon*|*cloudflared*) _sobras=$((_sobras + 1)) ;;
    esac
  done
  if [ "$_sobras" = "0" ]; then
    say "  service.d: solo los canonicos"
    informe_paso "verif_service_d" true "solo los canonicos"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  service.d: $_sobras fichero(s) nuestro(s) de mas"
    informe_paso "verif_service_d" false "$_sobras fichero(s) de mas"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 2) a living supervisor (the canonical).
  if [ -z "${_sup:-}" ]; then
    say "  supervisores: sin datos (el daemon no lo informa)"
    informe_paso "verif_supervisores" null "sin datos"
    VERIFICACIONES_SIN_DATOS=$((VERIFICACIONES_SIN_DATOS + 1))
  elif [ "$_sup" = "1" ]; then
    say "  supervisores: 1 (el canonico)"
    informe_paso "verif_supervisores" true "1"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  supervisores: $_sup (deberia ser 1)"
    informe_paso "verif_supervisores" false "$_sup"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 3) the 8765 (the legacy tunnel) should NOT have a listener.
  if [ -z "${_pt:-}" ]; then
    say "  8765 (tunel legacy): sin datos (el daemon no informa de puertos)"
    informe_paso "verif_8765" null "sin datos"
    VERIFICACIONES_SIN_DATOS=$((VERIFICACIONES_SIN_DATOS + 1))
  elif printf '%s' "$_pt" | grep -q '"2235":true'; then
    warn "  el 8765 (tunel legacy) tiene listener: sobra"
    informe_paso "verif_8765" false "el 8765 tiene listener"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  else
    say "  8765 (tunel legacy): sin listener (correcto)"
    informe_paso "verif_8765" true "sin listener"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 4) the ports that matter (the app on the 8080, the daemon on the 9090).
  if [ -z "${_pt:-}" ]; then
    say "  puertos: sin datos"
    informe_paso "verif_puertos" null "sin datos"
    VERIFICACIONES_SIN_DATOS=$((VERIFICACIONES_SIN_DATOS + 1))
  else
    _p8080=0; _p9090=0
    printf '%s' "$_pt" | grep -q '"8080":true' && _p8080=1
    printf '%s' "$_pt" | grep -q '"9090":true' && _p9090=1
    if [ "$_p8080" = "1" ] && [ "$_p9090" = "1" ]; then
      say "  puertos: 8080 y 9090 con listener (la app y el daemon)"
      informe_paso "verif_puertos" true "8080 y 9090"
      VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
    else
      warn "  puertos: 8080=$_p8080 9090=$_p9090 (la app usa el 8080)"
      informe_paso "verif_puertos" false "8080=$_p8080 9090=$_p9090"
      VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
    fi
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 5) the legacy tunnel (8765) is OFF: its URL file is empty.
  # MEASURED (2026-11-27, mobile): supervisor VIEJO relaunched the tunnel
  #    `mcp-legacy` en bucle (12 reinicios/15 min medidos) => el pastel de
  # Ports and URL changing every minute.  The real invariant is not the
  # log (can retain a historical mention) but there is no URL.
  _legacy_url=$(r "cat '$PREFIX/mcp_tunnel.url' 2>/dev/null" | head -1 | tr -d '\r\n')
  if [ -z "$_legacy_url" ]; then
    say "  tunel legacy (8765): apagado (sin URL)"
    informe_paso "verif_legacy" true "sin URL"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  tunel legacy (8765): VIVO ($_legacy_url)"
    informe_paso "verif_legacy" false "$_legacy_url"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 6) the web tunnel (the good one) has published its URL: without this there is nothing
  # to paste in the chat.
  _web_url=$(r "cat '$PREFIX/tunnel.url' 2>/dev/null" | head -1 | tr -d '\r\n')
  if [ -n "$_web_url" ]; then
    say "  tunel web: URL viva"
    informe_paso "verif_url" true "$_web_url"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  tunel web: SIN URL (el supervisor no ha publicado tunnel.url)"
    informe_paso "verif_url" false "sin tunnel.url"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 7) the base of the instance (that's where the measured schema lives).
  if r "test -f '$STATE/board.sqlite'" >/dev/null 2>&1; then
    say "  base de la instancia: $STATE/board.sqlite"
    informe_paso "verif_base" true "$STATE/board.sqlite"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  no hay base en $STATE/board.sqlite"
    informe_paso "verif_base" false "falta board.sqlite"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 8) the stack is not outdated (the binary on disk = the deployed one).
  if [ -z "${_desfasados:-}" ]; then
    say "  stack: sin datos (el daemon no lo informa)"
    informe_paso "verif_stack" null "sin datos"
    VERIFICACIONES_SIN_DATOS=$((VERIFICACIONES_SIN_DATOS + 1))
  elif [ "$_desfasados" = "0" ]; then
    say "  el stack esta en linea con el binario"
    informe_paso "verif_stack" true "en linea"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  el stack tiene $_desfasados fichero(s) desfasado(s) (mira 'stack --json')"
    informe_paso "verif_stack" false "$_desfasados desfasados"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  say "  verificaciones: $VERIFICACIONES_OK/$VERIFICACIONES_TOTAL"
  [ "$VERIFICACIONES_SIN_DATOS" -gt 0 ] && \
    say "  ($VERIFICACIONES_SIN_DATOS sin datos: el daemon no las informa)"
  informe_add "verificaciones_ok" "$VERIFICACIONES_OK"
  informe_add "verificaciones_total" "$VERIFICACIONES_TOTAL"
  informe_add "verificaciones_fallo" "$VERIFICACIONES_FALLO"
  informe_add "verificaciones_sin_datos" "$VERIFICACIONES_SIN_DATOS"
  return 0
}

# Copy the bundle stack to service.d and the watchdog to the prefix.
# It is extracted to a function so that SELF-REPAIR can replace it.
instalar_stack() {
  st="$1"
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    for cand in "$st/deploy/$f" "$st/megadaemon-movil/$f" "$st/$f"; do
      if existe "$cand"; then
        # MEASURED (2026-11-30, mobile): the copy goes DIRECT if we are already root
        # (por `r` no se copiaba => el movil se quedaba sin stack).
        if [ "$SOBRA_ROOT" = "1" ]; then
          mkdir -p /data/adb/service.d && cp -f "$cand" "/data/adb/service.d/$f" && chmod 755 "/data/adb/service.d/$f"
        else
          r "mkdir -p /data/adb/service.d && cp -f '$cand' /data/adb/service.d/$f && chmod 755 /data/adb/service.d/$f" >/dev/null
        fi
        break
      fi
    done
  done
  # The watchdog, to the prefix (it is launched by 98-cloudflared.sh with its environment).
  for cand in "$st/deploy/tunnel-watchdog.sh" "$st/tunnel-watchdog.sh"; do
    if existe "$cand"; then
      if [ "$SOBRA_ROOT" = "1" ]; then
        cp -f "$cand" "$PREFIX/tunnel-watchdog.sh" && chmod 755 "$PREFIX/tunnel-watchdog.sh"
      else
        r "cp -f '$cand' '$PREFIX/tunnel-watchdog.sh' && chmod 755 '$PREFIX/tunnel-watchdog.sh'" >/dev/null
      fi
      break
    fi
  done
}

# --- AUTOREPARACION -------------------------------------------------------
# MEASURED (2026-11-27, mobile): the installation ended with 8/8 and the mobile
# DEAD (live: supervisor=0 watchdog=0 cloudflared=0, no mddoctor, no
# tunnel URL) and it only warned.  Here it is checked and FIXED BY ITSELF:
# What is missing is replaced and, if the tunnel does not respond, the stack is relaunched
# with the forensic core (which knows how to relaunch the tunnel and the daemon).
autorreparar() {
  say "--- autorreparacion (lo que falte, se repone) ---"
  faltan=0
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    ejecutable "/data/adb/service.d/$f" || { warn "falta /data/adb/service.d/$f"; faltan=1; }
  done
  ejecutable "$PREFIX/tunnel-watchdog.sh" || { warn "falta el watchdog en el prefijo"; faltan=1; }
  ejecutable "$DOC" || { warn "falta el nucleo forense ($DOC)"; faltan=1; }
  if [ "$faltan" = "1" ] && [ -n "$STAGE" ] && [ -d "$STAGE" ]; then
    say "reponiendo el stack desde el bundle"
    instalar_stack "$STAGE"
  fi
  # The tunnel: if it does not respond, it is relaunched with the forensic core and re-probed.
  if [ "$listo" != "1" ] && ejecutable "$DOC"; then
    say "el tunel no responde: relanzando el stack con el nucleo forense"
    r "'$DOC' reconectar --apply --espera 30" 2>&1 | tail -n 8 | sed 's/^/    /'
    U2=$(r "cat '$STATE/tunnel.url' 2>/dev/null" | head -1 | tr -d '\r\n ')
    if [ -z "$U2" ]; then
      U2=$(url_tunel_del_log "$LOGDIR/tunnel.log")
      [ -n "$U2" ] && r "printf '%s' '$U2' > '$STATE/tunnel.url' && chmod 644 '$STATE/tunnel.url'" >/dev/null
    fi
    if [ -n "$U2" ] && r "'$DAEMON' telemetria sonda '$U2'" >/dev/null 2>&1; then
      listo=1
      URL="$U2"
      say "el tunel responde TRAS la autorreparacion: $URL"
      informe_paso "autorreparacion" true "el tunel responde: $URL"
    else
      warn "tras la autorreparacion el tunel sigue sin responder"
      informe_paso "autorreparacion" false "el tunel sigue caido"
    fi
  fi
  return 0
}

# ===========================================================================
# 1) HTTP (three layers: curl, wget, the daemon)
# ===========================================================================
# descargar <url> <destino> [timeout_s]
descargar() {
  d_url="$1"; d_dest="$2"; d_to="${3:-600}"
  if [ -n "$CURL" ]; then
    if [ "$CURL" = "curl" ]; then
      curl_auth -fsSL --retry 3 --retry-delay 2 --connect-timeout 15 --max-time "$d_to" \
           -o "$d_dest" "$d_url" 2>/dev/null && return 0
    else
      wget -q -T "$d_to" -O "$d_dest" "$d_url" 2>/dev/null && return 0
    fi
  fi
  # Layer 3: the daemon itself (native HTTP in Rust). It is already installed ⇒
  # It doesn't need anything external.
  if ejecutable "$DAEMON"; then
    daemon probe "$d_url" >/dev/null 2>&1
    if command -v md-curl >/dev/null 2>&1; then
      md-curl -o "$d_dest" "$d_url" >/dev/null 2>&1 && return 0
    fi
  fi
  return 1
}

# texto <url> -> stdout
texto_url() {
  t_url="$1"
  if [ -n "$CURL" ]; then
    if [ "$CURL" = "curl" ]; then
      curl_auth -fsSL --connect-timeout 15 --max-time 60 "$t_url" 2>/dev/null
    else
      wget -q -T 20 -O - "$t_url" 2>/dev/null
    fi
    return $?
  fi
  return 1
}

# HTTP code of a URL (0 if there is no network). 200|401|403 = the daemon answers.
codigo_http() {
  c_url="$1"
  if [ "$CURL" = "curl" ]; then
    c_code=$(curl_auth -s -o /dev/null -w '%{http_code}' --connect-timeout 8 --max-time 15 "$c_url" 2>/dev/null)
    case "$c_code" in ''|*[!0-9]*) c_code=0 ;; esac
    printf '%s' "$c_code"
    return 0
  fi
  if [ "$CURL" = "wget" ]; then
    c_code=$(wget -q -S -O /dev/null --timeout=15 "$c_url" 2>&1 \
             | grep -m1 -o 'HTTP/[0-9.]* [0-9]*' | awk '{print $2}')
    case "$c_code" in ''|*[!0-9]*) c_code=0 ;; esac
    printf '%s' "$c_code"
    return 0
  fi
  # Without downloader: the daemon knows how to do it (native HTTP).
  if ejecutable "$DAEMON"; then
    printf '%s' "$(daemon probe "$c_url" | tr -d ' \r\n')"
    return 0
  fi
  printf '0'
}

# ===========================================================================
# 2) RELEASE RESOLUTION (three layers)
# ===========================================================================
TAG=""
ASSET_URL=""
RESUELTO=0

resolver_release() {
  # Layer 1: The stable URL (does not use the API, which is exhausted by IP quota).
  # ⚠️ The entire tarball is NOT downloaded to verify that it exists (several MB
  # Jazztel mobile data!): only the header with a HEAD is requested.
  ESTABLE="$RELEASES_LATEST/download/$BUNDLE_ASSET"
  if [ -n "$CURL" ]; then
    if [ "$CURL" = "curl" ]; then
      CODE=$(curl_auth -sI -L -o /dev/null -w '%{http_code}' --connect-timeout 15 --max-time 30 "$ESTABLE" 2>/dev/null)
    else
      CODE=$(wget -S --spider -T 20 "$ESTABLE" 2>&1 | sed -n 's/.*HTTP\/[0-9.]* \([0-9][0-9][0-9]\).*/\1/p' | tail -1)
    fi
    case "$CODE" in
      200|206|302|301)
        TAG=$(etiqueta_release)
        if [ -n "$TAG" ]; then
          ASSET_URL="$ESTABLE"
          RESUELTO=1
          return 0
        fi
        ;;
    esac
  fi
  # Capa 2: el manifiesto `latest.json` del release (asset real; la API de
  # Contents NO cachea, el `raw` sí).
  J=$(texto_url "$RELEASES_LATEST/download/latest.json" 2>/dev/null)
  if [ -n "$J" ]; then
    V=$(printf '%s' "$J" | sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
    if [ -n "$V" ]; then
      TAG="v$V"
      ASSET_URL="$RELEASES_LATEST/download/$BUNDLE_ASSET"
      RESUELTO=1
      return 0
    fi
  fi
  # Layer 3: the releases API (more expensive, exhausted by IP quota).
  J=$(texto_url "$REPO_API/releases/latest" 2>/dev/null)
  if [ -n "$J" ]; then
    TAG=$(printf '%s' "$J" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
    U=$(printf '%s' "$J" | tr ',' '\n' | grep 'browser_download_url' | grep "$BUNDLE_ASSET\"" | grep -v '\.sha256' | sed -n 's/.*"browser_download_url"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
    if [ -n "$TAG" ]; then
      ASSET_URL="${U:-$RELEASES_LATEST/download/$BUNDLE_ASSET}"
      RESUELTO=1
      return 0
    fi
  fi
  return 1
}

# Etiqueta (`v<sha>`) del último release, sacada de la redirección de
# /releases/latest.  Los tags SON `v<sha>`: NO existe un tag "latest".
etiqueta_release() {
  LOC=""
  if [ "$CURL" = "curl" ]; then
    LOC=$(curl_auth -sI "$RELEASES_LATEST" 2>/dev/null | tr -d '\r' | sed -n 's/^[Ll]ocation:[[:space:]]*\(.*\/releases\/tag\/[^[:space:]]*\).*/\1/p' | head -1)
  elif [ "$CURL" = "wget" ]; then
    LOC=$(wget -S --spider "$RELEASES_LATEST" 2>&1 | tr -d '\r' | sed -n 's/.*[Ll]ocation:[[:space:]]*\(.*\/releases\/tag\/[^[:space:]]*\).*/\1/p' | head -1)
  fi
  [ -n "$LOC" ] || return 1
  printf '%s' "$LOC" | sed -n 's/.*\/releases\/tag\/\([^/?]*\).*/\1/p'
}

# ===========================================================================
# 3) VERIFICATION BY VALUE (the bug measured on 2026-11-26)
# ===========================================================================
# verificar_sha <fichero> <fichero.sha256>
# El `.sha256` puede traer la RUTA del job que lo generó: se compara
# ONLY the hash (the first token), never the name.
# 0 = fits · 1 = does not fit · 2 = could not be calculated
verificar_sha() {
  f="$1"; s="$2"
  [ -f "$f" ] || return 2
  [ -f "$s" ] || return 2
  # El `.sha256` del CI lleva la RUTA del job (`dist/megadaemon-movil.tar.gz`)
  # ⇒ ONLY the hash (the first token) is compared, never the name.
  esperado=$(tr -d '\r\n' < "$s" | awk '{print $1}')
  [ -n "$esperado" ] || return 2
  real=""
  if command -v sha256sum >/dev/null 2>&1; then
    real=$(sha256sum "$f" | awk '{print $1}')
  else
    # Sin `sha256sum` (el shell de Android no lo trae): el daemon calcula el
    # hash with your native client.
    # ⚠️ MEASURED (2026-11-27) por el banco del instalador: `tr -d ' '` pegaba
    # el hash con el nombre del fichero ("<hash>  <ruta>" -> "<hash><ruta>")
    # y la comparación NUNCA cuadraba => en el móvil (sin `sha256sum`) el
    # installer always died with "sha256 DOES NOT fit".  Now it is removed
    # only the CR/LF and the FIRST field is taken.
    real=$(r "'$DAEMON' hash '$f' 2>/dev/null" | head -1 | tr -d '\r\n' | awk '{print $1}')
  fi
  [ -n "$real" ] || return 2
  [ "$esperado" = "$real" ] || return 1
  return 0
}

# sha16 of a file (for the report: identifier, not secret).
sha16_de() {
  # MEASURED (2026-11-27, mobile): sha256sum of normal user CANNOT read
  # un fichero de /data/adb (0700) => salia vacio.  Ahora, si falla, se
  # ask the daemon HOW TO ROOT.
  if command -v sha256sum >/dev/null 2>&1; then
    h=$(sha256sum "$1" 2>/dev/null | cut -c1-16)
    [ -n "$h" ] && { printf '%s' "$h"; return 0; }
  fi
  r "'$DAEMON' hash '$1' 2>/dev/null" | tr -d '\r\n' | awk '{print $1}' | cut -c1-16
}

# ===========================================================================
# 4) REAL DIAGNOSIS (tools/recuperar-en-movil.sh patterns)
# ===========================================================================
# --- grep in /proc: DIRECT if we are already root --------------------------------
# MEASURED (2026-11-30, movil): ni `eval` ni `sh -c` son de fiar ahi (la orden
# que pasa por `r` no encuentra los procesos => el movil creia que el stack
# was DEAD when he was healthy).  With the DIRECT order yes, and the glob is
# expands HERE (not within a string).
grep_proc() {
  if [ "$SOBRA_ROOT" = "1" ]; then
    grep -lsa "$1" /proc/[0-9]*/cmdline 2>/dev/null
  else
    r "grep -lsa '$1' /proc/[0-9]*/cmdline 2>/dev/null"
  fi
}

# Delete the stage directory (DIRECT if we are already root).
# MEASURED (2026-11-30, movil): por `r` no se borraba => el stage se quedaba
# occupying 40 MB on the mobile in each attempt.
limpiar_stage() {
  if [ "$SOBRA_ROOT" = "1" ]; then
    rm -rf "$STAGE" 2>/dev/null
  else
    r "rm -rf '$STAGE'" >/dev/null 2>&1
  fi
}

# Is there a megadaemon-core process?  Returns the PID.
daemon_vivo() {
  # MEASURED (2026-11-27, movil): como usuario normal, `/proc/<pid>/cmdline` de
  # un proceso de ROOT no se puede leer => el daemon NUNCA aparecia como
  # alive.  Searched in the ROOT area.
  #
  # ⚠️ MEASURED (2026-11-27) por el banco del instalador: `grep -l` devuelve la
  # RUTA del fichero que casa ("/proc/1234/cmdline").  Con `sed 's#.*/##'`
  # salia "cmdline" (no el PID) => el diagnostico decia
  #   "cannot open /proc/cmdline/cmdline"
  # and the check for "the binary in service is the new one" could NEVER
  # done (I looked at /proc/cmdline/stat).  Now remove "/cmdline" and THEN
  # the directory, which is the PID.
  grep_proc megadaemon-core | head -1 \
    | tr -d ' \r\n' | sed 's#/cmdline$##; s#.*/##'
}

# How many daemons are there (2 or more = fought: they kill the other).
daemons_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_DAEMONS"
}

# How many supervisors are there (the keeper repeats his own: there cannot be two).
supervisores_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_SUP"
}

# How many watchdogs are there (1 = good; 2+ = fighting in the tunnel).
watchdogs_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_WD"
}

# A SINGLE sweep of /proc for all four counters.
#
# MEASURED: with four separate scans (one per counter) the diagnosis
# It took ~16 s on mobile (mobile has hundreds of processes).  with one
# alone, ~4 s.
CONTAR_DAEMONS=0
CONTAR_SUP=0
CONTAR_WD=0
CONTAR_CF=0
contar_procesos() {
  # MEASURED (2026-11-27, movil SM-G998B): esto leia `/proc/*/cmdline` como
  # USUARIO NORMAL.  Los daemons corren como ROOT => su `cmdline` da
  # "Permission denied" => se contaban 0 => el diagnostico decia "NO
  # RUN" and "alive: supervisor=0 watchdog=0 cloudflared=0" WITH THE DAEMON
  # SANO (el `/health` respondia 200 y el watchdog logueaba "tunel vivo").
  # Ahora se cuenta COMO ROOT (los helpers `daemon_vivo` y los contadores
  # ya usaban `r`; aqui faltaba el counting).
  CONTAR_DAEMONS=$(grep_proc megadaemon-core | wc -l | head -1 | tr -d ' \r\n')
  CONTAR_SUP=$(grep_proc 99-megadaemon.sh | wc -l | head -1 | tr -d ' \r\n')
  CONTAR_WD=$(grep_proc tunnel-watchdog.sh | wc -l | head -1 | tr -d ' \r\n')
  # El envoltorio `sh -c "… cloudflared …"` NO es un cloudflared: no cuenta.
  CONTAR_CF=$(grep_proc cloudflared | grep -v 'sh -c' | wc -l | head -1 | tr -d ' \r\n')
  [ -n "$CONTAR_DAEMONS" ] || CONTAR_DAEMONS=0
  [ -n "$CONTAR_SUP" ] || CONTAR_SUP=0
  [ -n "$CONTAR_WD" ] || CONTAR_WD=0
  [ -n "$CONTAR_CF" ] || CONTAR_CF=0
}

# Does the local cockpit respond?  (/health goes without credential; 401/403 = alive).
#
# MEASURED (2026-11-25, móvil): el chequeo usaba `toybox wget`, que NO existe en
# este móvil ("toybox: Unknown command wget") ⇒ `health()` SIEMPRE fallaba y el
# script announced "the cockpit did not respond" with the SANO daemon.  Now use
# `descargar()`, que prueba curl y wget de verdad.
health_local() {
  # The probe file goes to a temporary: the state dir may not exist (or not
  # be writable) on a mobile where the script runs without root.
  descargar "http://127.0.0.1:$PORT/health" "${TMPDIR:-/tmp}/md-health.$$" 6 >/dev/null 2>&1
}

# Does the public tunnel respond?  Use the daemon probe (distinguish 401/403 =
# "daemon answers" from 530 = "dead tunnel").
tunel_responde() {
  t_u="$1"
  case "$t_u" in https://*) ;; *) return 1 ;; esac
  if ejecutable "$DAEMON"; then
    daemon telemetria sonda "$t_u" >/dev/null 2>&1 && return 0
  fi
  t_c=$(codigo_http "$t_u")
  case "$t_c" in 200|401|403) return 0 ;; esac
  return 1
}

# Epoch (segundos) en que arrancó el proceso `pid`.
#
# `starttime` de /proc/<pid>/stat (campo 22) son jiffies desde el boot; con
# `btime` de /proc/stat y HZ=100 sale el epoch.
arranque_epoch() {
  a_pid="$1"
  a_st=$(cat "/proc/$a_pid/stat" 2>/dev/null) || return 1
  # The process name is enclosed in parentheses and may have spaces:
  # part by the LAST ") ".
  a_rest=${a_st##*) }
  set -- $a_rest
  a_start=${20}
  a_btime=$(awk '/^btime /{print $2; exit}' /proc/stat 2>/dev/null)
  [ -n "$a_start" ] && [ -n "$a_btime" ] || return 1
  echo $(( a_btime + a_start / 100 ))
}

# Does the daemon run the binary that is on disk?
#
# MEASURED (2026-11-25, móvil): `readlink /proc/<pid>/exe` NO marca "(deleted)"
# when the binary is REPLACED overwriting the file in place (same
# inode): the process continues executing the OLD code in memory while the
# symlink points to the new binary.  The reliable criterion is the DATE: if the
# binary on disk is newer than the process startup, run the old one.
binario_al_dia() {
  b_pid="$1"
  b_exe=$(readlink "/proc/$b_pid/exe" 2>/dev/null)
  case "$b_exe" in
    *"(deleted)") return 1 ;;   # corre el binario viejo
    "$DAEMON") ;;
    "") return 0 ;;             # no se puede saber: no se toca
    *) return 0 ;;
  esac
  b_mtime=$(stat -c %Y "$DAEMON" 2>/dev/null)
  b_arr=$(arranque_epoch "$b_pid")
  [ -n "$b_mtime" ] && [ -n "$b_arr" ] || return 0
  if [ "$b_mtime" -gt "$b_arr" ]; then
    return 1
  fi
  return 0
}

# Espacio libre en el prefijo (MB).  Si no se puede saber => 0.
espacio_libre_mb() {
  # MEASURED (2026-11-27): `df` sobre /data/adb como usuario normal NO puede
  # leerla => decia siempre "0 MB libres" y hacia creer que el movil estaba
  # without disk.  Now you are wondering HOW TO ROOT.
  # MEASURED (2026-11-28, movil): ademas el ruido del shell (ver `r`) se
  # colaba como ultima linea => "0 MB" con 26 GB libres.
  # MEASURED (2026-11-29, mobile, 4th round): the noise continued to creep in.  He
  # Android shell (mksh) writes "fc: history functions not available" to
  # EXIT each subshell, and that text goes into the EXIT of the
  # substituciones de comando => "la ultima linea" era el RUIDO => 0 MB con
  # 32 GB libres de verdad => "no hay sitio para instalar" => el movil se
  # I was left with the old binary.  Now the FIRST line of DATA is taken from
  # df (4+ campos y $4 numerico) y NUNCA la ultima; y si no se puede leer,
  # It is TOLD what df returned (so you don't have to guess).
  # MEASURED (2026-11-30, movil): `df` via `sh -c` (y tambien via `eval`)
  # It returned EMPTY on the phone and didn't say WHY.  Now:
  #   * seCaptura el stderr tambien (asi se ve el error real de `df`);
  #   * se prueban varias formas (con la ruta, sin ella, y `df -k .`).
  # MEASURED (2026-11-30, movil): via `r` el df salia VACIO; DIRECTO (el
  # exact pattern of the restorer, which on the mobile measures 28,612 MB) works.
  # That's why you ask DIRECT first.
  _raw=$(df -k "$PREFIX" 2>&1)
  _out=$_raw
  e_kb=$(printf '%s\n' "$_out" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
  if [ -z "$e_kb" ]; then
    _raw=$(r "df -k '$PREFIX'" 2>&1)
    e_kb=$(printf '%s\n' "$_raw" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
    [ -n "$e_kb" ] && _out=$_raw
  fi
  if [ -z "$e_kb" ]; then
    # Without the path (sometimes the mount point is not the one requested).
    _raw2=$(df -k 2>&1)
    e_kb=$(printf '%s\n' "$_raw2" | awk 'NF >= 6 && $5 ~ /%$/ && $4 ~ /^[0-9]+$/ {print $4; exit}')
    [ -n "$e_kb" ] && _out=$_raw2
  fi
  case "$e_kb" in
    ''|*[!0-9]*)
      # MEASURED (2026-11-29, mobile): here it returned 0 MB and the installer
      # It refused to install with a real 32 GB.  Now it is distinguished "IT WAS NOT COULD"
      # MEASURE" (empty) from "0 MB true" (0): what cannot be measured NO
      # bloquea la instalacion (que sea el `tar` quien diga la verdad).
      warn "  (no se pudo MEDIR el espacio de $PREFIX)"
      warn "     df dio: $(printf '%s' "$_out" | tr '\n' '|' | cut -c1-200)"
      warn "     df (sin ruta) dio: $(printf '%s' "$_raw2" | tr '\n' '|' | cut -c1-200)"
      echo ""; return ;;
  esac
  echo $(( e_kb / 1024 ))
}

# Free up OUR and REGENERABLE space (never touches the user's).
# MEASURED (2026-11-28, movil): 0 MB libres => el bundle no extrae => nada se
# install.  The caches that the daemon regenerates are pruned (the decompiled DEX and
# conversation snapshots) and the backup of the binary (.prev, which the
# instalador recrea).
_libera_espacio() {
  for d in "$PREFIX/dex" "$PREFIX/sync_snap"; do
    [ -d "$d" ] || continue
    # MEASURED (2026-11-29): "la ultima linea" era el RUIDO del shell => "? KB".
    # Ahora: la PRIMERA linea con $1 numerico (la de datos de du).
    _k=$(r "du -sk '$d' 2>/dev/null" | awk 'NF >= 2 && $1 ~ /^[0-9]+$/ && $2 ~ /^\// {print $1; exit}')
    r "rm -rf '$d'/* 2>/dev/null" >/dev/null
    say "  podado $d (${_k:-?} KB: se regeneran solos)"
  done
  if [ -f "$PREFIX/megadaemon-core.prev" ]; then
    _k=$(r "du -sk '$PREFIX/megadaemon-core.prev' 2>/dev/null" | awk 'NF >= 2 && $1 ~ /^[0-9]+$/ {print $1; exit}')
    r "rm -f '$PREFIX/megadaemon-core.prev' 2>/dev/null" >/dev/null
    say "  borrado el respaldo .prev (${_k:-?} KB: lo recrea la instalacion)"
  fi
  return 0
}

# Is there GitHub token (0600) in the usual paths?  It is NEVER printed.
token_github_ruta() {
  for t in "$PREFIX/.gh_token" "$PREFIX/github.token" \
           "$STATE/.gh_token" "$STATE/github.token" \
           "$HOME/.mavis/github.token"; do
    if existe "$t"; then printf '%s' "$t"; return 0; fi
  done
  return 1
}

# The AUTH of the downloads (the vault of the token).
#
# MEASURED (2026-12-04, the private-repository lane): with a PUBLIC
# repository the assets are downloaded with no credential at all; with a
# PRIVATE one the public URL answers 404 and every download needs the
# `Authorization` header.
#
# RULES (not negotiable):
#   * the token NEVER goes to the argv: it would be visible in `ps`;
# * the token NEVER goes to a log;
#   * the token lives in a 0600 file that curl reads with `-K` and wget with
#     `WGETRC` (the environment carries the PATH of the file, not the token).
CURL_AUTH=""
WGET_AUTH=""

# Writes the files of the auth from the token of the vault.
preparar_auth() {
  TOK_RUTA=$(token_github_ruta 2>/dev/null) || return 0
  [ -n "$TOK_RUTA" ] || return 0
  [ -f "$TOK_RUTA" ] || return 0
  _tdir="$WORKDIR"
  [ -d "$_tdir" ] && [ -w "$_tdir" ] || _tdir="${TMPDIR:-/tmp}"
  _tok=$(cat "$TOK_RUTA" 2>/dev/null)
  [ -n "$_tok" ] || return 0
  CURL_AUTH="$_tdir/.md-curlrc.$$"
  WGET_AUTH="$_tdir/.md-wgetrc.$$"
  # `location-trusted`: the download of a release REDIRECTS to
  # api.github.com and curl DROPS the `Authorization` header on a redirect
  # to another host (since 7.58) => without this the private repository
  # answers 404 even with a good token.
  {
    echo "location-trusted"
    echo "header = "Authorization: Bearer $_tok""
  } > "$CURL_AUTH" 2>/dev/null || return 0
  chmod 600 "$CURL_AUTH" 2>/dev/null
  {
    echo "header = Authorization: Bearer $_tok"
  } > "$WGET_AUTH" 2>/dev/null || return 0
  chmod 600 "$WGET_AUTH" 2>/dev/null
  export WGETRC="$WGET_AUTH"
  say "hay token de GitHub en la boveda: las descargas van autenticadas"
  return 0
}

# curl WITH the auth of the vault (the token never goes to the argv).
curl_auth() {
  if [ -n "$CURL_AUTH" ]; then
    curl -K "$CURL_AUTH" --location-trusted "$@"
  else
    curl "$@"
  fi
}

# ===========================================================================
# 5) REPORT + TELEMETRY (root reads it from Drive, without ADB)
# ===========================================================================
INFORME=""
INFORME_TMP=""
INFORME_PASOS_TMP=""

informe_reset() {
  INFORME="$STATE/instalacion.json"
  # Los temporales van al WORKDIR (escribible SIN root): antes iban a $STATE
  # and without root it failed with "Permission denied" (MEASURED 2026-11-27).
  INFORME_TMP="$WORKDIR/instalacion.json.entradas"
  INFORME_PASOS_TMP="$WORKDIR/instalacion.json.pasos"
  : > "$INFORME_TMP" 2>/dev/null
  : > "$INFORME_PASOS_TMP" 2>/dev/null
}

# Escape text for JSON (quotes and backslashes).
json_esc() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr '\n' ' '
}

informe_add() {
  # $1 = clave, $2 = valor JSON ya literal
  printf '  "%s": %s,\n' "$1" "$2" >> "$INFORME_TMP" 2>/dev/null
}

informe_add_txt() {
  informe_add "$1" "\"$(json_esc "$2")\""
}

informe_paso() {
  # $1 = nombre, $2 = ok (true/false), $3 = detalle
  printf '    {"nombre": "%s", "ok": %s, "detalle": "%s"},\n' \
    "$(json_esc "$1")" "$2" "$(json_esc "$3")" >> "$INFORME_PASOS_TMP" 2>/dev/null
}

informe_cierra() {
  {
    printf '{\n'
    # The top level fields: if there are none (installation that has
    # dead before closing the report) the comma is NOT put, or the JSON exits
    # INVÁLIDO ("{,").  MEASURED (2026-11-27) por el banco del instalador.
    if [ -s "$INFORME_TMP" ]; then
      sed '$ s/,$//' "$INFORME_TMP" 2>/dev/null
      printf ',\n'
    fi
    printf '  "pasos": [\n'
    if [ -s "$INFORME_PASOS_TMP" ]; then
      sed '$ s/,$//' "$INFORME_PASOS_TMP" 2>/dev/null
    fi
    printf '\n  ]\n}\n'
  } > "$WORKDIR/instalacion.json.final" 2>/dev/null
  # El informe final vive en $STATE (lo lee el root desde Drive): se escribe
  # LIKE ROOT, which is what the prefix requires.
  if [ -s "$WORKDIR/instalacion.json.final" ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      mkdir -p "$STATE" 2>/dev/null && cat "$WORKDIR/instalacion.json.final" > "$INFORME" 2>/dev/null
    else
      r "mkdir -p '$STATE' && cat '$WORKDIR/instalacion.json.final' > '$INFORME'" >/dev/null 2>&1
    fi
  fi
  rm -f "$INFORME_TMP" "$INFORME_PASOS_TMP" "$WORKDIR/instalacion.json.final" 2>/dev/null
  [ -s "$INFORME" ] && return 0
  return 1
}

# Publish everything publishable: telemetry, connection, report and diagnostics.
publicar_telemetria() {
  if [ "$SIN_TELEMETRIA" = "1" ]; then
    say "  telemetría omitida por --sin-telemetria"
    return 0
  fi
  if [ "$SIN_PUBLICAR" = "1" ]; then
    say "  publicación omitida por --sin-publicar"
    return 0
  fi
  # MEASURED (2026-11-27, movil): `[ ! -x "$DAEMON" ]` como usuario NORMAL da
  # FALSO siempre (/data/adb es 0700 de root) => decia "no hay daemon" con el
  # LIVE daemon and the telemetry was NEVER published.  Wondering HOW TO ROOT.
  if ! ejecutable "$DAEMON"; then
    warn "  no hay daemon: no hay nada que publicar"
    return 1
  fi
  say "  publicando telemetría, conexión, informe y diagnóstico en Drive…"
  # MEASURED (2026-11-28, SM-G998B mobile): these three calls were WITHOUT root
  # => `/data/adb` es 0700 de root => en el movil salia
  # "sh: 1167: /data/adb/megadaemon/megadaemon-core: Permission denied"
  # and the telemetry was NOT published from the script (the fleet did not receive
  # nada).  El daemon vive en el prefijo de root => se ejecuta COMO ROOT
  # (mismo patron que el resto del fichero: `r`).
  if [ "$SOBRA_ROOT" = "1" ]; then
    "$DAEMON" telemetria publicar 2>&1 | head -6 | sed 's/^/    /'
    "$DAEMON" telemetria conexion 2>&1 | head -6 | sed 's/^/    /'
  else
    r "'$DAEMON' telemetria publicar" 2>&1 | head -6 | sed 's/^/    /'
    r "'$DAEMON' telemetria conexion" 2>&1 | head -6 | sed 's/^/    /'
  fi
  if [ -s "$INFORME" ]; then
    # The report is uploaded as ARTIFACT to the PRIVATE Drive folder: the
    # repo is public, device data does not go here.
    # MEASURED (2026-11-30, mobile): Drive token was REVOKED
    # ("invalid_grant") and the message said "installation report uploaded to
    # Drive" => MENTIA.  Ahora se mira el resultado de verdad (rc + "ok").
    if [ "$SOBRA_ROOT" = "1" ]; then
      _sal=$("$DAEMON" telemetria artefacto "$INFORME" 2>&1)
    else
      _sal=$(r "'$DAEMON' telemetria artefacto '$INFORME'" 2>&1)
    fi
    _rc=$?
    printf '%s\n' "$_sal" | head -4 | sed 's/^/    /'
    case "$_sal" in
      *'"ok":true'*) say "    informe de instalación subido a Drive ($INFORME)" ;;
      *) warn "    el informe NO se pudo subir a Drive (rc=$_rc): mira el error de arriba" ;;
    esac
  fi
  if [ "$SOBRA_ROOT" = "1" ]; then
    "$DAEMON" diagnostico --publicar 2>&1 | head -4 | sed 's/^/    /'
  else
    r "'$DAEMON' diagnostico --publicar" 2>&1 | head -4 | sed 's/^/    /'
  fi
  return 0
}

# ===========================================================================
# 6) STATUS (full diagnosis)
# ===========================================================================
DIAG_JSON=""

diagnostico() {
  say "--- daemon ---"
  DIAG_DAEMON=""
  if DIAG_PID=$(daemon_vivo); then
    DIAG_DAEMON="vivo"
    # MEASURED (2026-11-27, movil): leer /proc/<pid>/cmdline como usuario NORMAL
    # falla ("cannot open ...") porque el proceso es de ROOT => el PID salia
    # without command line.  It reads LIKE ROOT.
    say "  proceso: PID $DIAG_PID ($(r "cat '/proc/$DIAG_PID/cmdline' 2>/dev/null | tr '\0' ' ' | cut -c1-90"))"
    if binario_al_dia "$DIAG_PID"; then
      DIAG_AL_DIA=true
      say "  binario en servicio = binario en disco ✓"
    else
      DIAG_AL_DIA=false
      warn "  el proceso corre el binario VIEJO (el disco es más nuevo): hay que reiniciarlo"
    fi
  else
    DIAG_DAEMON="muerto"
    DIAG_AL_DIA=false
    warn "  NO CORRE"
  fi
  contar_procesos
  DIAG_N_DAEMONS=$CONTAR_DAEMONS
  say "  daemons en el sistema: $DIAG_N_DAEMONS"
  [ "$DIAG_N_DAEMONS" -gt 1 ] && warn "  hay más de un daemon: se matan entre ellos"

  say "--- salud local (/health) ---"
  if health_local; then
    DIAG_HEALTH=true
    say "  el cockpit responde en 127.0.0.1:$PORT ✓"
  else
    DIAG_HEALTH=false
    warn "  el cockpit NO responde en 127.0.0.1:$PORT"
  fi

  say "--- binario ---"
  DIAG_BIN_SZ=0
  DIAG_BIN_SHA=""
  if ejecutable "$DAEMON"; then
    DIAG_BIN_SZ=$(r "wc -c < '$DAEMON'" | tr -d ' \r\n ')
    DIAG_BIN_SHA=$(sha16_de "$DAEMON")
    say "  $DAEMON ($DIAG_BIN_SZ B, sha16 ${DIAG_BIN_SHA:-?})"
  else
    warn "  NO INSTALADO"
  fi
  if existe "$DAEMON.prev"; then
    say "  hay respaldo (.prev, sha16 $(sha16_de "$DAEMON.prev"))"
  fi

  say "--- stack ---"
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    p="/data/adb/service.d/$f"
    if existe "$p"; then say "  $f: OK ($(r "wc -c < '$p'" | tr -d ' \r\n ') B)"; else warn "  $f: FALTA"; fi
  done
  if existe "$PREFIX/tunnel-watchdog.sh"; then
    say "  tunnel-watchdog.sh: OK en el prefijo"
  else
    warn "  tunnel-watchdog.sh: FALTA en el prefijo"
  fi
  DIAG_SUP=$CONTAR_SUP
  DIAG_WD=$CONTAR_WD
  DIAG_CF=$CONTAR_CF
  say "  vivos: supervisor=$DIAG_SUP watchdog=$DIAG_WD cloudflared=$DIAG_CF"
  [ "$DIAG_CF" -gt 1 ] && warn "  hay más de un cloudflared: el hostname gana a sorts"

  say "--- canal ---"
  DIAG_URL=""
  DIAG_QUICK=""
  if existe "$STATE/tunnel.url"; then
    DIAG_URL=$(r "cat '$STATE/tunnel.url' 2>/dev/null" | tr -d '\r\n ')
    say "  tunnel.url: $DIAG_URL"
  else
    warn "  no hay $STATE/tunnel.url"
  fi
  if existe "$STATE/channel.json"; then
    DIAG_QUICK=$(r "cat '$STATE/channel.json' 2>/dev/null" | sed -n 's/.*"quick"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
    say "  channel.json: quick=${DIAG_QUICK:-vacío}"
  else
    warn "  no hay $STATE/channel.json"
  fi
  DIAG_TUNEL=false
  if [ -n "$DIAG_URL" ] && tunel_responde "$DIAG_URL"; then
    DIAG_TUNEL=true
    say "  el túnel responde ✓ (código $(codigo_http "$DIAG_URL"))"
  else
    warn "  el túnel NO responde (si está muerto: el watchdog lo relanza)"
  fi

  say "--- credenciales (0600; nunca se imprimen) ---"
  DIAG_DRIVE=false
  if existe "$STATE/gdrive_credentials.json"; then
    DIAG_DRIVE=true
    # MEASURED (2026-11-27, movil): el `wc -c < fichero` se ejecutaba como
    # USUARIO NORMAL y el fichero de credenciales es de ROOT con 0600 =>
    # "Permission denied" (and the size came out empty).  The size is ordered in
    # el ambito de ROOT (`r`), que si puede leerlo.
    # MEASURED (2026-11-30, movil): esto pedia el tamano por `r` y en el movil
    # `r` NO funciona (medido: "via r=NO") => salia "? B" (vacio) aunque la
    # credential was there.  If we are already root, it asks DIRECT.
    if [ "$SOBRA_ROOT" = "1" ]; then
      BYTES=$(wc -c < "$STATE/gdrive_credentials.json" 2>/dev/null | tr -d ' \r\n')
    else
      BYTES=$(r "wc -c < '$STATE/gdrive_credentials.json' 2>/dev/null" | tr -d ' \r\n')
    fi
    say "  Drive: credenciales presentes (${BYTES:-?} B)"
  else
    warn "  Drive: NO HAY credenciales (no podrá subir telemetría)"
  fi
  DIAG_GH=false
  if token_github_ruta >/dev/null 2>&1; then
    DIAG_GH=true
    say "  GitHub: hay token (el canal podrá ir al repo)"
  else
    warn "  GitHub: sin token (el canal NO irá al repo: la flota puede quedarse ciega)"
  fi

  say "--- disco ---"
  DIAG_ESPACIO=$(espacio_libre_mb)
  say "  libres en $PREFIX: ${DIAG_ESPACIO:-?} MB"

  say "--- logs (últimas líneas) ---"
  for l in "$LOGDIR/daemon.log" "$LOGDIR/tunnel.log" "$LOGDIR/tunnel-watchdog.log"; do
    if existe "$l"; then
      say "  $l:"
      r "tail -n 4 '$l' 2>/dev/null" | sed 's/^/    /'
    fi
  done

  say "--- canal del daemon ---"
  if ejecutable "$DAEMON"; then
    daemon telemetria conexion | head -18 | sed 's/^/  /'
  fi

  # Data for the JSON report.
  DIAG_JSON="\"daemon\": \"$DIAG_DAEMON\", \"daemons\": $DIAG_N_DAEMONS, \"health_local\": $DIAG_HEALTH, \"binario_al_dia\": $DIAG_AL_DIA, \"tunel_responde\": $DIAG_TUNEL, \"quick\": \"$(json_esc "$DIAG_QUICK")\", \"supervisores\": $DIAG_SUP, \"watchdogs\": $DIAG_WD, \"cloudflared\": $DIAG_CF, \"drive_creds\": $DIAG_DRIVE, \"gh_token\": $DIAG_GH, \"espacio_mb\": ${DIAG_ESPACIO:-0}, \"binario_bytes\": $DIAG_BIN_SZ, \"binario_sha16\": \"$DIAG_BIN_SHA\""
}

# ===========================================================================
# 7) INSTALACIÓN
# ===========================================================================
instalar() {
  T0=$(date +%s 2>/dev/null || echo 0)
  informe_reset
  INFORME_RESULTADO="ko"
  INFORME_ERRORES=""

  # --- root: without this you CANNOT install anything --------------------------------
  # MEASURED (2026-11-27): the installer was silent when it did not have root
  # (it failed when writing to /data/adb and continued as if nothing had happened).  Here it is said
  # BEFORE touching anything, which is the only thing the user can fix.
  if [ "$SOBRA_ROOT" != "1" ] && [ -z "$AS_ROOT" ]; then
    if [ "$ES_ANDROID" = "1" ]; then
      die "necesito root para instalar en $PREFIX: concede root a Termux (Magisk) y reintenta"
    fi
    die "no hay root: en un PC, ejecuta esto con sudo"
  fi

  # --- prefix write test (MEASURED 2026-11-30) ---------------
  # En el movil el `df` sobre /data/adb salia VACIO y el `tar` no extraia:
  # everything that TOUCHED /data/adb failed while everything else (curl,
  # sha256sum, mktemp, wc) worked.  Here it is checked DIRECTLY if
  # este shell puede escribir en el prefijo (y si puede con `r`), para no
  # having to guess why.
  _pw="$PREFIX/.prueba.$$"
  if echo ok > "$_pw" 2>/dev/null; then _pw_dir="si"; else _pw_dir="NO"; fi
  rm -f "$_pw" 2>/dev/null
  _pw_r="?"
  if r "echo ok > '$_pw'" >/dev/null 2>&1; then _pw_r="si"; else _pw_r="NO"; fi
  rm -f "$_pw" 2>/dev/null
  say "  (prueba) escribir en $PREFIX: directo=$_pw_dir · via r=$_pw_r · uid=$(id -u)"
  say "  (prueba) mecanismo=$MECANISMO · PATH=$PATH"
  say "  (prueba) df=$(command -v df 2>/dev/null) · tar=$(command -v tar 2>/dev/null) · cp=$(command -v cp 2>/dev/null) · gzip=$(command -v gzip 2>/dev/null)"

  # --- the AUTH of the downloads (the vault of the token) --------------------
  # MEASURED (2026-12-04, the private-repository lane): the token is planted
  # BEFORE anything is downloaded (a token given with `--token=` arrived too
  # late for the bundle) and the downloads carry the `Authorization` header:
  # a private repository does NOT serve the assets without it.
  plantar_token
  preparar_auth

  # --- the bundle: from the NETWORK or from INSIDE (self-contained one-liner) ------------
  # MEASURED (2026-11-30): the self-contained one-liner carries the package INSIDE
  # (compressed payload, NVIDIA driver style): this is how the mobile installs
  # with ONE download and without depending on whether the CDN of the releases is
  # vivo.  Con `--bundle-dir` no se resuelve ningun release ni se descarga
  # nothing: everything is local.
  if [ -n "$BUNDLE_DIR" ]; then
    TAG="local"
    say "=== 1/8 usando el paquete LOCAL (sin red) ==="
    say "paquete: $BUNDLE_DIR"
    informe_paso "resolver_release" true "paquete local (sin red)"
  else
    say "=== 1/8 resolviendo el release ==="
    if ! resolver_release; then
      informe_add_txt "resultado" "no se pudo resolver el release"
      informe_cierra
      die "no se pudo resolver el release (sin tag). ¿Hay red? ¿El repo es público?"
    fi
    say "release: ${TAG:-(última)}"
    informe_paso "resolver_release" true "${TAG:-(última)}"
  fi

  # --- idempotence shortcut (WITH VERSION) ----------------------------------
  # If it is already installed AND the tunnel responds AND the installed version is the
  # SAME as the one that is going to be installed, NOTHING is touched: kill the daemon and
  # relaunching cloudflared would change the hostname and blind the fleet at every
  # re-execution (the most expensive bug in this script).
  # MEASURED (2026-11-30, mobile): old shortcut (binary + tunnel) PREVENTED
  # actualización: el móvil tenía el binario VIEJO y el túnel vivo => el
  # The installer said "I don't touch anything" and stayed on the previous version.
  # Ahora se compara la versión instalada ($PREFIX/.release) con la que se
  # going to install: if they are not the same, it is updated (without touching the tunnel).
  if [ "$FORCE" != "1" ] && ejecutable "$DAEMON"; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      URL0=$(cat "$STATE/tunnel.url" 2>/dev/null | head -1 | tr -d '\r\n ')
      _tag_instalado=$(cat "$PREFIX/.release" 2>/dev/null | head -1 | tr -d '\r\n ')
    else
      URL0=$(r "cat '$STATE/tunnel.url' 2>/dev/null" | head -1 | tr -d '\r\n ')
      _tag_instalado=$(r "cat '$PREFIX/.release' 2>/dev/null" | head -1 | tr -d '\r\n ')
    fi
    if [ -n "$URL0" ] && tunel_responde "$URL0"; then
      if [ -z "$TAG" ] || [ "$_tag_instalado" = "$TAG" ]; then
        say "ya está instalado y el túnel responde ($URL0): no toco nada."
        say "usa --force si de verdad quieres reinstalar."
        say ""
        say "estado:"
        diagnostico
        informe_add_txt "resultado" "sin cambios (ya instalado y sano)"
        informe_cierra
        publicar_telemetria
        return 0
      fi
      say "hay una versión anterior instalada (${_tag_instalado:-sin registro}) y el túnel responde: la actualizo sin tocar el túnel."
    fi
  fi

  # --- space: without space the mobile installs and then NOTHING starts --------
  # MEASURED (2026-11-27): The space warning was a false reading (df as
  # normal user over /data/adb).  Now it is measured AS ROOT and is notified
  # BEFORE downloading 13 MB.
  ESPACIO=$(espacio_libre_mb)
  if [ -z "$ESPACIO" ]; then
    # MEASURED (2026-11-29, mobile): the measurement was FALSE ("0 MB" with 32 GB of
    # true) and this check PREVENTED installing.  If you can't MEASURE, don't
    # se bloquea: que sea el `tar` (que dice la verdad) el que avise.
    warn "no se pudo MEDIR el espacio en $PREFIX: se intenta instalar igualmente"
    warn "  (si el disco estuviera lleno, lo dira la extraccion del bundle)"
    informe_paso "espacio" true "no medido"
  elif [ "$ESPACIO" -lt 50 ]; then
    # MEASURED (2026-11-28, movil): con 0 MB libres el `tar` del bundle NO
    # extrajo nada => la instalacion se quedo a medias y el movil se quedo con
    # the old binary (without warning why).  Before downloading the 13 MB, you prune it
    # OUR that is regenerable and remeasurable.
    warn "quedan $ESPACIO MB libres en $PREFIX: el bundle son 13 MB (y ~40 al extraerlo)"
    _libera_espacio
    ESPACIO=$(espacio_libre_mb)
    if [ -z "$ESPACIO" ]; then
      warn "no se pudo MEDIR el espacio tras podar: se intenta instalar igualmente"
      informe_paso "espacio" true "no medido"
    elif [ "$ESPACIO" -lt 50 ]; then
      warn "siguen quedando $ESPACIO MB libres: lo que ocupa el disco es de OTRO"
      warn "  (la app, Magisk, el daemon).  Los mayores de $PREFIX:"
      r "du -sk '$PREFIX'/* 2>/dev/null | sort -rn | head -5" | sed 's/^/    /'
      informe_paso "espacio" false "$ESPACIO MB libres"
      die "no hay sitio para instalar (hacen falta 50 MB): libera espacio y reintenta"
    else
      say "espacio: $ESPACIO MB libres en $PREFIX (tras podar)"
      informe_paso "espacio" true "$ESPACIO MB libres"
    fi
  else
    say "espacio: $ESPACIO MB libres en $PREFIX"
    informe_paso "espacio" true "$ESPACIO MB libres"
  fi

  # ⚠️ `/data/local/tmp` NO es escribible por el uid de Termux ⇒ el temporal
  # va a $TMPDIR (Termux lo define) o a /tmp.
  WORK=$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/mdo.$$")
  mkdir -p "$WORK" 2>/dev/null || die "no se pudo crear el temporal en $WORK"
  TAR="$WORK/$BUNDLE_ASSET"
  SHA="$TAR.sha256"
  # Limpieza al salir, pase lo que pase (incluido un `die`).
  trap 'rm -rf "$WORK" "$PREFIX/.stage.$$" 2>/dev/null' EXIT INT TERM

  # Space: the decompressed bundle + the new binary + the .prev.
  LIBRES=$(espacio_libre_mb)
  if [ -n "$LIBRES" ] && [ "$LIBRES" -gt 0 ] && [ "$LIBRES" -lt 64 ]; then
    warn "quedan ${LIBRES} MB en $PREFIX: puede que la extracción falle"
  fi

  if [ -n "$BUNDLE_DIR" ]; then
    # The package is ALREADY inside (self-contained one-liner): it is not downloaded
    # nothing and nothing is extracted (the stage is the package itself).
    say "=== 2/8 usando el paquete local (sin descarga) ==="
    STAGE="$BUNDLE_DIR"
    [ -d "$STAGE" ] || die "el paquete local no existe: $STAGE"
    if [ ! -f "$STAGE/bin/megadaemon-core" ] && [ ! -f "$STAGE/megadaemon-core" ]; then
      die "el paquete local no trae el binario (esperado: bin/megadaemon-core)"
    fi
    say "paquete local: $STAGE"
    informe_paso "descargar" true "paquete local"
    informe_paso "sha256" true "verificado por el propio autocontenido"
  else
  say "=== 2/8 descargando el bundle ==="
  i=1; ok=0
  while [ "$i" -le "$REINTENTOS" ]; do
    if descargar "$ASSET_URL" "$TAR" 900 && [ -s "$TAR" ]; then ok=1; break; fi
    # Quadratic backoff with stop (non-linear: if the network is down, insist
    # every 3 seconds doesn't help and wastes data).
    d=$((i * i)); [ "$d" -gt 30 ] && d=30
    warn "  descarga fallida (intento $i/$REINTENTOS); reintento en ${d}s"
    sleep "$d"
    i=$((i + 1))
  done
  [ "$ok" = "1" ] || {
    informe_paso "descargar" false "bundle"
    informe_cierra
    die "no se pudo descargar el bundle tras $REINTENTOS intentos"
  }
  TAR_BYTES=$(wc -c < "$TAR" | tr -d ' ')
  say "bundle: ${TAR_BYTES} B"

  # El `.sha256`: si existe, la verificación es OBLIGATORIA.  Si el hash
  # It does NOT fit, the bundle is manipulated ⇒ it is aborted (not installed).
  # ⚠️ MEASURED (2026-11-27) por el banco del instalador: un `.sha256` VACÍO
  # no es lo mismo que "no disponible".  Antes, el `&& [ -s "$SHA" ]` lo
  # treataba como ausente (=> "sigo sin verificar nada"), con lo que un
  # fichero corrupto o manipulado pasaba el control.  Ahora: si el `.sha256`
  # se descarga pero viene VACÍO, no se puede verificar NADA => no se instala.
  if descargar "$ASSET_URL.sha256" "$SHA" 120; then
    if [ ! -s "$SHA" ]; then
      informe_paso "sha256" false "vacío"
      informe_cierra
      die "el .sha256 del bundle está VACÍO => no puedo verificar nada => no instalo nada"
    fi
    verificar_sha "$TAR" "$SHA"
    rc=$?
    if [ "$rc" = "0" ]; then
      say "sha256: VERIFICADO por valor"
      informe_paso "sha256" true "verificado por valor"
    elif [ "$rc" = "2" ]; then
      # ⚠️ MEASURED (2026-11-27) by the installer's bank: in one
      # instalación EN LIMPIO no hay `sha256sum` (el shell de Android no lo
      # trae) y el daemon aún NO está instalado => el hash no se puede
      # calculate here.  Before the installer DIED ("could not calculate the
      # sha256") and IT DIDN'T INSTALL ANYTHING: the phone was left without a daemon.
      # Now the verification is deferred: it is done with the daemon just
      # removed, BEFORE installing (see below, after removing).
      say "sha256: no se puede calcular AÚN (ni sha256sum ni el daemon instalado)"
      say "  lo verifico con el daemon del propio bundle antes de instalarlo"
      SHA_PENDIENTE=1
      SHA_ESPERADO=$(tr -d '\r\n' < "$SHA" | awk '{print $1}')
      informe_paso "sha256" true "pendiente de verificar (sin sha256sum)"
    else
      informe_paso "sha256" false "NO cuadra"
      informe_cierra
      die "el sha256 del bundle NO cuadra => el fichero está manipulado o corrupto. NO instalo nada"
    fi
  else
    warn "sha256: no disponible en el release (sigo: la verificación real es que el daemon arranque)"
    informe_paso "sha256" true "no disponible en el release"
  fi
  fi

  # The channel publisher (you need it to publish to the REPO, which is the
  # punto canónico de descubrimiento: el `raw` de GitHub cachea en CDN).
  PUBLISH_BIN="$PREFIX/channel-publish"
  if [ ! -x "$PUBLISH_BIN" ]; then
    # With the LOCAL package, the publisher comes INSIDE (if not, there is no network).
    if [ -n "$BUNDLE_DIR" ] && [ -f "$BUNDLE_DIR/bin/channel-publish" ]; then
      cp -f "$BUNDLE_DIR/bin/channel-publish" "$PUBLISH_BIN" 2>/dev/null && chmod 755 "$PUBLISH_BIN" 2>/dev/null \
        && say "channel-publish instalado (del paquete local)" \
        || warn "no se pudo instalar channel-publish (el canal no irá al repo)"
    elif descargar "$RELEASES_LATEST/download/$PUBLISH_ASSET" "$WORK/$PUBLISH_ASSET" 300; then
      r "cp -f '$WORK/$PUBLISH_ASSET' '$PUBLISH_BIN' && chmod 755 '$PUBLISH_BIN'" >/dev/null 2>&1 \
        && say "channel-publish instalado" \
        || warn "no se pudo instalar channel-publish (el canal no irá al repo)"
    else
      warn "no se pudo descargar channel-publish (el canal no irá al repo)"
    fi
  fi

  say "=== 3/8 instalando (atómico, con rollback) ==="
  BACKUP=""
  if existe "$DAEMON"; then
    BACKUP="$PREFIX/megadaemon-core.prev"
    # MEASURED (2026-11-30, movil): este `cp` (via `sh -c`) no hacia nada y no
    # It said error.  Now both ways are tried and, if neither works,
    # it is SAID (not fatal: the backrest is a convenience, not a requirement).
    if cp -f "$DAEMON" "$BACKUP" 2>/dev/null; then
      say "respaldo del binario actual: $BACKUP"
    elif r "cp -f '$DAEMON' '$BACKUP'" >/dev/null 2>&1; then
      say "respaldo del binario actual: $BACKUP"
    else
      warn "  no se pudo hacer el respaldo del binario actual (sigue adelante)"
    fi
  fi

  # With the LOCAL package (self-contained one-liner) the stage IS the package:
  # nothing is downloaded or extracted.
  if [ -z "$BUNDLE_DIR" ]; then
  STAGE="$PREFIX/.stage.$$"
  # MEASURED (2026-11-30, movil): `tar -xzf` fallaba SIN NINGUN ERROR (ni una
  # tar line), so you couldn't figure out why.  Now they are tested
  # several ways and the REAL error of each one is TOLD.
  _err=""
  _ok=0
  for _est in "directo" "via r" "android" "busybox" "gzip|tar"; do
    rm -rf "$STAGE" 2>/dev/null
    mkdir -p "$STAGE" 2>/dev/null
    case "$_est" in
      "directo") _o=$(tar -xzf "$TAR" -C "$STAGE" 2>&1) ;;
      "via r")   _o=$(r "tar -xzf '$TAR' -C '$STAGE'" 2>&1) ;;
      "android") _o=$(/system/bin/tar -xzf "$TAR" -C "$STAGE" 2>&1) ;;
      "busybox") _o=$(busybox tar -xzf "$TAR" -C "$STAGE" 2>&1) ;;
      *)         _o=$(gzip -dc "$TAR" 2>/dev/null | tar -x -C "$STAGE" 2>&1) ;;
    esac
    if [ $? -eq 0 ] && [ -n "$(ls -A "$STAGE" 2>/dev/null)" ]; then
      _ok=1
      say "  bundle extraido ($_est)"
      break
    fi
    _err="$_err
    $_est: $(printf '%s' "$_o" | tr '\n' '|' | cut -c1-200)"
  done
  # If the bundle is not extracted, nothing is touched and it is aborted: the worst result
  # possible is "mobile without daemon + says you installed it".
  if [ "$_ok" != "1" ]; then
    limpiar_stage
    informe_paso "extraer" false "tar"
    informe_cierra
    warn "  TODOS los intentos de extraccion fallaron:"
    printf '%s\n' "$_err" | sed 's/^/    /'
    die "no se pudo extraer el bundle (tar) => no instalo nada"
  fi
  else
    say "  paquete local: ya viene extraido (no se extrae nada)"
  fi

  # DEFERRED Verification: If the hash could not be calculated before (there is no
  # `sha256sum` y el daemon aún no estaba instalado), se calcula AHORA con
  # the newly extracted daemon, and compares it with the expected hash.  But
  # stable, nothing is installed.
  if [ "${SHA_PENDIENTE:-0}" = "1" ] && [ -n "${SHA_ESPERADO:-}" ]; then
    NUEVO_HASH=""
    for cand in "$STAGE/bin/megadaemon-core" "$STAGE/megadaemon-core" "$STAGE/megadaemon-movil/megadaemon-core"; do
      if ejecutable "$cand"; then
        NUEVO_HASH=$(r "'$cand' hash '$TAR' 2>/dev/null" | tr -d '\r\n' | awk '{print $1}')
        [ -n "$NUEVO_HASH" ] && break
      fi
    done
    if [ -z "$NUEVO_HASH" ]; then
    limpiar_stage
      informe_paso "sha256" false "no se pudo calcular"
      informe_cierra
      die "no se pudo calcular el sha256 del bundle (ni sha256sum ni el daemon) => no instalo nada"
    fi
    if [ "$NUEVO_HASH" = "$SHA_ESPERADO" ]; then
      say "sha256: VERIFICADO por valor (con el daemon del bundle)"
      informe_paso "sha256" true "verificado por valor (con el daemon del bundle)"
    else
    limpiar_stage
      informe_paso "sha256" false "NO cuadra"
      informe_cierra
      die "el sha256 del bundle NO cuadra => el fichero está manipulado o corrupto. NO instalo nada"
    fi
  fi

  # Install the binary (from the stage or from the bundle itself).
  NUEVO=""
  for cand in "$STAGE/bin/megadaemon-core" "$STAGE/megadaemon-core" "$STAGE/megadaemon-movil/megadaemon-core"; do
    # MEASURED (2026-11-30, movil): la busqueda va DIRECTA (no por `r`): en el
    # movil `r` no funcionaba y el bundle SI traia el binario (13.643.622 B,
    # sha256 OK) => el instalador decia "el bundle no trae el binario" y no
    # installed NOTHING.  The binary has to be AND be executable: if the
    # bundle brings it without execution permission, the bundle is broken and
    # aborts (it is not "fixed" secretly).
    if [ -f "$cand" ] && [ -x "$cand" ]; then NUEVO="$cand"; break; fi
  done
  if [ -z "$NUEVO" ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      NUEVO=$(find "$STAGE" -name megadaemon-core -type f 2>/dev/null | head -1 | tr -d '\r\n')
    else
      NUEVO=$(r "find '$STAGE' -name 'megadaemon-core' -type f 2>/dev/null" | head -1 | tr -d '\r\n')
    fi
  fi
  # The check goes AS ROOT: /data/adb is 0700 and the normal user does not
  # can't even look inside.  MEASURED (2026-11-27, mobile): the bundle DID come with
  # bin/megadaemon-core (13.101.098 B, sha256 verified) and the installer
  # decia que no => no instalaba nada.
  # MEASURED (2026-11-30, mobile): the bundle DOES include bin/megadaemon-core (MEASURED
  # in the release: 13,643,622 B, sha256 OK) but the check
  # "ejecutable" (via `r`) daba FALSO y el instalador decia "el bundle no
  # brings the binary". Now it is checked DIRECT.
  if [ -z "$NUEVO" ] || [ ! -f "$NUEVO" ] || [ ! -x "$NUEVO" ]; then
    limpiar_stage
    informe_paso "instalar_binario" false "no viene en el bundle"
    informe_cierra
    die "el bundle no trae el binario (esperado: bin/megadaemon-core)"
  fi
  # .new + mv (atomic in the SAME filesystem) + executable.
  # It is never copied ON TOP of the running binary: if the mobile goes to sleep at
  # halfway, the binary is truncated and the mobile is left without a daemon.
  # DIRECTO si ya somos root (MEASURED: via `r` no funciona en el movil).
  if ! { mkdir -p "$PREFIX" && cp -f "$NUEVO" "$DAEMON.new" && chmod 755 "$DAEMON.new" && mv -f "$DAEMON.new" "$DAEMON"; }; then
    r "mkdir -p '$PREFIX' && cp -f '$NUEVO' '$DAEMON.new' && chmod 755 '$DAEMON.new' && mv -f '$DAEMON.new' '$DAEMON'" >/dev/null
  fi
  # La comprobacion va DIRECTA: por `r` daba FALSO en el movil => el
  # The installer undid what he had just done (ROLLBACK) and left.
  if [ "$SOBRA_ROOT" = "1" ]; then
    [ -x "$DAEMON" ]
    _dx=$?
  else
    r "test -x '$DAEMON'" >/dev/null 2>&1
    _dx=$?
  fi
  if [ "$_dx" != "0" ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      [ -n "$BACKUP" ] && cp -f "$BACKUP" "$DAEMON" && chmod 755 "$DAEMON"
    else
      [ -n "$BACKUP" ] && r "cp -f '$BACKUP' '$DAEMON' && chmod 755 '$DAEMON'" >/dev/null 2>&1
    fi
    informe_paso "instalar_binario" false "no ejecutable"
    informe_cierra
    die "el binario nuevo no quedó ejecutable: binario anterior restaurado"
  fi
  if [ "$SOBRA_ROOT" = "1" ]; then
    _bsz=$(wc -c < "$DAEMON" 2>/dev/null | tr -d ' \r\n ')
  else
    _bsz=$(r "wc -c < '$DAEMON'" | tr -d ' \r\n ')
  fi
  say "binario instalado: ${_bsz:-?} B (sha16 $(sha16_de "$DAEMON"))"
  informe_paso "instalar_binario" true "sha16 $(sha16_de "$DAEMON")"
  # The installed VERSION is left written in the prefix: the shortcut
  # idempotency compares it with that of the release to know if it is necessary
  # update (MEASURED 2026-11-30: without this the mobile stayed in the
  # previous version forever, because the tunnel was responsive).
  if [ "$SOBRA_ROOT" = "1" ]; then
    printf '%s\n' "${TAG:-(última)}" > "$PREFIX/.release" 2>/dev/null || true
  else
    r "printf '%s\n' '${TAG:-(última)}' > '$PREFIX/.release'" >/dev/null 2>&1 || true
  fi

  # Install the stack (Magisk service.d) from the bundle.
  # ⚠️ `tunnel-watchdog.sh` NO va a service.d: Magisk lo ejecutaría en cada
  # boot WITHOUT environment (LOG_DIR, DAEMON_BIN, MEGADAEMON_STATE_DIR) ⇒
  # would enter a cloudflared relaunch cycle (change hostname
  # every 60 s and blinds the fleet).  Your site is the PREFIX
  # (`rust-core/src/stack.rs`: `Destino::Prefijo("tunnel-watchdog.sh")`).
  instalar_stack "$STAGE"
  say "stack instalado"

  # The FORENSIC CORE (mddoctor, in C): installed as root from the bundle
  # and it is verified that it starts.  MEASURED 2026-11-27: the bundle took the
  # binary compiled on the HOST (x86-64) and the mobile downloaded something that did not
  # can execute; Now the IC inserts the ARM64 and the architecture is verified.
  for cand in "$STAGE/bin/mddoctor" "$STAGE/megadaemon-movil/bin/mddoctor" "$STAGE/mddoctor"; do
    if existe "$cand"; then
      if [ "$SOBRA_ROOT" = "1" ]; then
        cp -f "$cand" "$DOC.new" && chmod 755 "$DOC.new" && mv -f "$DOC.new" "$DOC"
      else
        r "cp -f '$cand' '$DOC.new' && chmod 755 '$DOC.new' && mv -f '$DOC.new' '$DOC'" >/dev/null
      fi
      break
    fi
  done
  if [ "$SOBRA_ROOT" = "1" ]; then
    [ -x "$DOC" ]
    _dxd=$?
    _dsz=$(wc -c < "$DOC" 2>/dev/null | tr -d ' \r\n ')
  else
    r "test -x '$DOC'" >/dev/null 2>&1
    _dxd=$?
    _dsz=$(r "wc -c < '$DOC'" | tr -d ' \r\n ')
  fi
  if [ "$_dxd" = "0" ]; then
    say "nucleo forense instalado: ${_dsz:-?} B"
    # RUNNING as root right now - the installer shows that the
    # enlace "online -> root" funciona, no lo promete.
    say "--- comprobacion del nucleo forense (root) ---"
    if [ "$SOBRA_ROOT" = "1" ]; then
      "$DOC" entorno 2>&1 | head -6
    else
      r "'$DOC' entorno" 2>&1 | head -6
    fi
  else
    warn "el bundle no traia mddoctor utilizable (arquitectura o empaquetado)"
  fi

  say "=== 4/8 arrancando el stack ==="
  if [ "$SOBRA_ROOT" = "1" ]; then
    mkdir -p "$STATE" "$LOGDIR" 2>/dev/null
  else
    r "mkdir -p '$STATE' '$LOGDIR'" >/dev/null
  fi
  # BEFORE booting: if the stack is MULTIPLIED (Android pie)
  # leave one of each.  MEASURED (2026-11-27, mobile): 6 supervisors + 6
  # cloudflared + 5 watchdogs => load 58 y el túnel sin poder arrancar.
  # MEASURED (2026-11-28): PRIMERO se BORRAN las COPIAS de `service.d` (p.ej.
  # el `.bak-50k`): son la causa real del pastel (Magisk ejecuta todo lo
  # executable from there) and killing them is not enough: the file closes them again
  # at startup.
  limpiar_copias_service_d
  # AND THEN the death of the stack, in the REVERSE order of the starting order
  # (cloudflared → watchdog → keeper → supervisor → daemon): kill them on
  # another order resurrect them (the keeper to the supervisor, the supervisor to the
  # daemon).  MEASURED (2026-11-28, mobile): with the old order, at the end of
  # the cleaning were still alive 4 supervisors, 4 watchdogs, 5 cloudflared and
  # 6 daemons (load1=58).
  limpiar_stack_duplicado
  # The GitHub token (channel to repo), planted without printing it.
  plantar_token
  # MEASURED (2026-12-04, the private-repository lane): the auth is
  # prepared again: the token that has just been planted is the one of the
  # vault now.
  preparar_auth
  # The Drive command bus: the only control that works without a tunnel.
  asegurar_bus
  # The daemon, WITH ITS ENVIRONMENT (without this it writes the state to the site
  # equivocado) y CON `< /dev/null` (si hereda el stdin, la sesión adb se
  # remains hanging).
  # MEASURED (2026-11-27): `pkill -f` no es de fiar en toybox => los daemons
  # old people were left alive and cell phones killed 6. Now they kill themselves
  # leyendo /proc (mismo criterio que `proc_pids`); los mata
  # `limpiar_stack_duplicado` (el último del orden inverso al de arranque).
  sleep 1
  # MEASURED (2026-11-30, mobile): the boot goes DIRECT if we are already root (for
  # `r` no arrancaba NADA ahi).  `env` pone las variables de entorno sin
  # cadena, y `setsid nohup … &` deja el proceso desligado de la sesion.
  if [ "$SOBRA_ROOT" = "1" ]; then
    env MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" MEGADAEMON_BIN="$DAEMON" \
      setsid nohup "$DAEMON" cockpit "$PORT" >> "$LOGDIR/daemon.log" 2>&1 < /dev/null &
  else
    r "MEGADAEMON_PREFIX='$PREFIX' MEGADAEMON_STATE_DIR='$STATE' MEGADAEMON_BIN='$DAEMON' setsid nohup '$DAEMON' cockpit $PORT >> '$LOGDIR/daemon.log' 2>&1 < /dev/null &" >/dev/null
  fi

  # The tunnel: if there is already a cloudflared (the supervisor may be alive), it is
  # RESPECT.  Relaunching blindly generates a new hostname ⇒ the fleet is
  # goes blind, which is exactly what this script is meant to prevent.
  CF_BIN="$PREFIX/cloudflared"
  [ -x "$CF_BIN" ] || CF_BIN="/data/data/com.termux/files/usr/bin/cloudflared"
  if [ "$SOBRA_ROOT" = "1" ]; then
    ps -A -o NAME 2>/dev/null | grep -q '^cloudflared$'
    _cfv=$?
  else
    r "ps -A -o NAME 2>/dev/null | grep -q '^cloudflared$'" >/dev/null 2>&1
    _cfv=$?
  fi
  if [ "$_cfv" != "0" ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      setsid nohup "$CF_BIN" tunnel --no-autoupdate --url "http://127.0.0.1:$PORT" \
        >> "$LOGDIR/tunnel.log" 2>&1 < /dev/null &
    else
      r "setsid nohup '$CF_BIN' tunnel --no-autoupdate --url http://127.0.0.1:$PORT >> '$LOGDIR/tunnel.log' 2>&1 < /dev/null &" >/dev/null
    fi
  else
    say "hay un cloudflared vivo: no lo relanzo (el hostname se conserva)"
  fi

  # The watchdog, with ITS environment (tunnel-watchdog.sh:25,39,40,43,52,53).
  # ⚠️ MEASURED (2026-11-27) by the installer's bank: relaunch the watchdog
  # blindly leaves TWO watchdogs alive (this one + the one that starts 98-cloudflared.sh
  # in the boot) and they fight through the tunnel: each one relaunches cloudflared and the
  # hostname cambia cada 60 s => la flota se queda ciega.  Igual que con
  # cloudflared, if there is already one alive, it is NOT relaunched.
  contar_procesos
  if [ "${CONTAR_WD:-0}" -gt 0 ]; then
    say "hay $CONTAR_WD watchdogs vivos: no relanzo (se pelean por el túnel)"
  else
    if [ "$SOBRA_ROOT" = "1" ]; then
      env LOG_DIR="$PREFIX" DAEMON_BIN="$DAEMON" PUBLISH="$PREFIX/channel-publish" \
        MEGADAEMON_STATE_DIR="$STATE" MEGADAEMON_ENV="$PREFIX/megadaemon.env" \
        CF="$CF_BIN" CFT_TARGET="http://127.0.0.1:$PORT" \
        setsid nohup sh "$PREFIX/tunnel-watchdog.sh" \
        >> "$LOGDIR/tunnel-watchdog.log" 2>&1 < /dev/null &
    else
      r "LOG_DIR='$PREFIX' DAEMON_BIN='$DAEMON' PUBLISH='$PREFIX/channel-publish' MEGADAEMON_STATE_DIR='$STATE' MEGADAEMON_ENV='$PREFIX/megadaemon.env' CF='$CF_BIN' CFT_TARGET='http://127.0.0.1:$PORT' setsid nohup sh '$PREFIX/tunnel-watchdog.sh' >> '$LOGDIR/tunnel-watchdog.log' 2>&1 < /dev/null &" >/dev/null
    fi
  fi
  say "servicios lanzados"

  # The daemon has to START: if not, the previous one is restored.
  # MEASURED (2026-11-30, movil): `pgrep` no existe en toybox => la espera
  # it always ended in "did not start" (with the daemon healthy).  Now it is counted by
  # /proc (the same criteria as the rest of the script).
  i=0
  while [ "$i" -lt 25 ]; do
    [ "$(daemons_vivos)" -gt 0 ] && break
    sleep 1
    i=$((i + 1))
  done
  if [ "$i" -ge 25 ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      [ -n "$BACKUP" ] && cp -f "$BACKUP" "$DAEMON" && chmod 755 "$DAEMON"
      for _p in $(proc_pids "megadaemon-core" "cockpit"); do matar_pid "$_p"; done
      setsid nohup "$DAEMON" cockpit "$PORT" >> "$LOGDIR/daemon.log" 2>&1 < /dev/null &
    else
      [ -n "$BACKUP" ] && r "cp -f '$BACKUP' '$DAEMON' && chmod 755 '$DAEMON'" >/dev/null 2>&1
      r "pkill -f 'megadaemon-core cockpit' 2>/dev/null" >/dev/null
      r "setsid nohup '$DAEMON' cockpit $PORT >> '$LOGDIR/daemon.log' 2>&1 < /dev/null &" >/dev/null
    fi
    informe_paso "arrancar_daemon" false "no arrancó"
    informe_cierra
    die "el daemon no arrancó con el binario nuevo: binario anterior restaurado"
  fi
  # One daemon and only one: if the supervisor had left another, the
  # leftovers (they kill each other and the watchdog does the same).
  # ⚠️ Sin `xargs -r`: toybox NO lo tiene ("Unknown option") ⇒ bucle a mano.
  N_DAEMONS=$(daemons_vivos)
  if [ "$N_DAEMONS" -gt 1 ]; then
    warn "había $N_DAEMONS daemons: se deja uno"
    n=0
    # MEASURED (2026-11-27, movil): `pgrep -f` NO EXISTE en toybox (el shell de
    # Android) => la limpieza de daemons duplicados NO MATABA NADA y el movil
    # se quedaba con 6 daemons, 6 cloudflared y 5 watchdogs (load 58 => el
    # tunnel could not start).  PIDs are now listed by reading /proc
    # COMO ROOT, y se deja UN solo daemon de verdad (los envoltorios `sh -c`
    # they do not count: if they do count, the good daemon is killed and the wrapper remains).
    for p in $(grep_proc "megadaemon-core cockpit" | sed 's#/cmdline$##; s#.*/##'); do
      # Si la linea de comandos es un envoltorio `sh -c ...`, NO es el daemon:
      # killing it does not kill the daemon (and vice versa: killing the daemon's child DOES
      # breaks it).  MEASURED (2026-11-27, mobile).
      if [ "$SOBRA_ROOT" = "1" ]; then
        CMDLINE=$(cat "/proc/$p/cmdline" 2>/dev/null | tr '\0' ' ')
      else
        CMDLINE=$(r "cat '/proc/$p/cmdline' 2>/dev/null | tr '\0' ' '")
      fi
      case "$CMDLINE" in
        *"sh -c"*) continue ;;
      esac
      n=$((n + 1))
      if [ "$n" -gt 1 ]; then
        matar_pid "$p"
      fi
    done
  fi

  say "=== 5/8 esperando a que esté LISTO (health-check real) ==="
  # La URL viva: del log de cloudflared -> <state_dir>/tunnel.url (lo lee el
  # daemon: `channel.rs`).  Sin esto, `telemetria listo` NUNCA es true.
  URL=""
  i=1
  # REAL time budget (--timeout): 2/3 for the URL to appear.
  AHORA=$(date +%s 2>/dev/null || echo 0)
  DEADLINE_URL=$(( AHORA + TIMEOUT_S * 2 / 3 ))
  while [ "$i" -le 24 ]; do
    URL=$(r "cat '$STATE/tunnel.url' 2>/dev/null" | tr -d '\r\n ')
    [ -n "$URL" ] && break
    URL=$(url_tunel_del_log "$LOGDIR/tunnel.log")
    if [ -n "$URL" ]; then
      r "printf '%s' '$URL' > '$STATE/tunnel.url' && chmod 644 '$STATE/tunnel.url'" >/dev/null
      r "printf '%s' '$URL' > '$PREFIX/tunnel.url'" >/dev/null 2>&1
      break
    fi
    [ "$(date +%s 2>/dev/null || echo 0)" -ge "$DEADLINE_URL" ] && break
    sleep 5
    i=$((i + 1))
  done
  [ -n "$URL" ] || warn "no se encontró la URL del túnel (mira $LOGDIR/tunnel.log)"

  listo=0
  i=1
  # The rest of the budget (1/3) for the tunnel probe.
  DEADLINE_SONDA=$(( AHORA + TIMEOUT_S ))
  while [ "$i" -le 12 ]; do
    # The REAL health-check at two levels: 401/403 = the daemon answers =
    # túnel VIVO; 0/502/503/504/530 = muerto (`channel.rs::es_canal_muerto`).
    if [ -n "$URL" ] && r "'$DAEMON' telemetria sonda '$URL'" >/dev/null 2>&1; then
      listo=1
      say "el túnel responde (intento $i): $URL"
      break
    fi
    [ "$(date +%s 2>/dev/null || echo 0)" -ge "$DEADLINE_SONDA" ] && break
    sleep 5
    i=$((i + 1))
  done
  if [ "$listo" = "1" ]; then
    say "LISTO: el móvil es alcanzable en $URL"
    informe_paso "health_check" true "$URL"
  else
    warn "el móvil NO es alcanzable todavía (daemon vivo ≠ túnel vivo)"
    say "  log: $LOGDIR/daemon.log"
    informe_paso "health_check" false "el túnel no responde"
  fi

  say "=== 6/8 publicando el canal (repo + relé + paste + Drive) ==="
  if ejecutable "$DAEMON"; then
    r "'$DAEMON' channel publish" 2>/dev/null | head -12 | sed 's/^/  /'
  fi
  # The REPO (Contents API: DOES NOT cache on CDN) is the canonical point of
  # discovery: without this, when the quick tunnel hostname changes the
  # flota se queda ciega.  Lo publica `channel-publish --repo-publish`.
  if ejecutable "$PREFIX/channel-publish"; then
    publico=0
    # MEASURED (2026-11-27, mobile): the loop searched for the token in 4 routes and
    # `token_github_ruta` en 5 => con el token en $HOME/.mavis/github.token el
    # The diagnosis said "there is a token" but the channel did NOT go to the repo.  Now I know
    # It uses the SAME function as the diagnosis.
    T_TOKEN=$(token_github_ruta)
    if [ -n "$T_TOKEN" ]; then
      r "'$PREFIX/channel-publish' --repo-publish --state-dir '$STATE' --token-file '$T_TOKEN'" >/dev/null 2>&1 && publico=1
    fi
    if [ "$publico" = "1" ]; then
      say "  canal publicado en el repo (state/channel.json)"
      informe_paso "canal_repo" true "state/channel.json"
    else
      warn "  el canal NO se pudo publicar en el repo (¿token de GitHub?)"
      informe_paso "canal_repo" false "sin token o fallo"
    fi
  else
    warn "  falta channel-publish: el canal no se publica en el repo"
  fi

  say "=== 7/8 telemetría a Google Drive ==="
  publicar_telemetria

  say "=== 8/8 comprobación final ==="
  # If the cell phone is not reachable, it is FIXED before giving up.
  # ⚠️ MEASURED (2026-11-27) by the installer's bank: the call was
  # written "autorepair" (a single r) and the function is called
  # "autorreparar" (dos r) => en el móvil salía
  # "sh:1226: autorepair: not found"
  # and the cell phone was DEAD without anyone fixing it.  The shortcut of
  # idempotence (which does work) camouflages it: the 2nd boot says "I don't touch
  # nothing" and does not repair anything.
  [ "$listo" = "1" ] || autorreparar
  # MEASURED (2026-11-28): before verification the stack is reconciled:
  # `stack --reconciliar` borra las copias de service.d y reinicia el
  # supervisor if the canonical has changed (idempotent).
  if ejecutable "$DAEMON"; then
    r "'$DAEMON' stack --reconciliar --json 2>/dev/null" | head -6 | sed 's/^/  /'
  fi
  matar_supervisores_no_canonicos
  limpiar_copias_service_d
  verificar_movil
  diagnostico
  # The COMMANDER: the forensic core (the diagnosis and the recovery) PLUS
  # the report for the other agent.  It travels in the bundle, so not one
  # line grows here (the nativization ratchet has zero slack).
  r "test -x '$PREFIX/md-diagconn4agent' && '$PREFIX/md-diagconn4agent' todo --aplicar || '$DOC' todo" 2>&1 | tail -n 14
  r "rm -rf '$STAGE' '$WORK'" >/dev/null 2>&1
  T1=$(date +%s 2>/dev/null || echo 0)
  say ""
  if [ "$listo" = "1" ]; then
    say "instalación terminada: el móvil es alcanzable en $URL"
    say "y su telemetría se lee desde Drive sin depender del túnel."
    INFORME_RESULTADO="ok"
    # MEASURED (2026-11-28): the tunnel may be alive and the mobile BE BAD
    # (4 supervisors, 8765 with listener...).  The verdict says so.
    if [ "${VERIFICACIONES_TOTAL:-0}" -gt 0 ] 2>/dev/null && [ "${VERIFICACIONES_OK:-0}" != "${VERIFICACIONES_TOTAL:-0}" ]; then
      warn "ATENCION: el tunel responde pero $(( ${VERIFICACIONES_TOTAL:-0} - ${VERIFICACIONES_OK:-0} )) verificacion(es) fallan (mira 'pasos' del informe)"
      INFORME_RESULTADO="ok_con_avisos"
    fi
  else
    warn "instalación terminada, pero el túnel no responde aún."
    warn "revisar $LOGDIR/daemon.log y $LOGDIR/tunnel.log"
    INFORME_RESULTADO="ko"
  fi
  informe_add_txt "resultado" "$INFORME_RESULTADO"
  informe_add_txt "release" "${TAG:-(última)}"
  informe_add_txt "url" "${URL:-}"
  informe_add "bundle_bytes" "${TAR_BYTES:-0}"
  informe_add "duracion_s" "$(( T1 - T0 ))"
  informe_add "modo" "\"instalar\""
  informe_add "diagnostico" "{ $DIAG_JSON }"
  informe_cierra
  publicar_telemetria
  return 0
}

# ===========================================================================
# PC MODE (mobile via adb)
# ===========================================================================
instalar_pc() {
  say "=== modo PC: instalo en el móvil por adb ==="
  if ! command -v adb >/dev/null 2>&1; then
    die "no hay adb en el PC"
  fi
  SERIE=""
  if [ -n "${MD_SERIAL:-}" ]; then
    SERIE="-s $MD_SERIAL"
  fi
  adb devices | sed 's/^/  /'
  adb $SERIE shell "id" 2>/dev/null | sed 's/^/  /' || die "adb no contesta"
  # The script is uploaded to the mobile and executed there (it has root and network there).
  LOCAL="/data/local/tmp/megadaemon-oneliner.sh"
  adb $SERIE push "$SELF" "$LOCAL" >/dev/null 2>&1 || die "no se pudo subir el script"
  adb $SERIE shell "chmod 755 $LOCAL" >/dev/null 2>&1
  say "ejecutando en el móvil…"
  adb $SERIE shell "sh $LOCAL --instalar" 2>&1 | sed 's/^/  /'
  say "hecho. El móvil ya sube su telemetría a Drive solo."
}

# ===========================================================================
# MAIN
# ===========================================================================
case "$MODO" in
  diagnostico)
    informe_reset
    diagnostico
    informe_add_txt "resultado" "diagnostico"
    informe_add "diagnostico" "{ $DIAG_JSON }"
    informe_cierra
    publicar_telemetria
    ;;
  doctor|reconectar)
    modo_doctor
    ;;
  instalar)         instalar ;;
  pc)               instalar_pc ;;
  solo-telemetria)
    ejecutable "$DAEMON" || die "el daemon no está instalado"
    daemon telemetria publicar
    daemon telemetria conexion
    ;;
  *) die "modo desconocido: $MODO" ;;
esac
