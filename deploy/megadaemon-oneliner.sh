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
# 1. AUTO-DETECT the environment: phone (Android/Termux/Magisk)? PC? root?
#    architecture? network? DO NOT prompt: decide automatically.
# 2. RESOLVE the real release (tags are `v<sha>`, there is NO "latest" tag):
#    stable URL -> manifest -> API. Three fallback layers.
# 3. DOWNLOAD the meta bundle (`megadaemon-movil.tar.gz`) and its `.sha256`,
#    and VERIFY **BY VALUE** (compares the hash, not the file path: the
#    measured bug of 2026-11-26 was that `.sha256` carried the CI job path
#    => it never matched and NO release was published).
# 4. INSTALL ATOMICALLY: extract to a new directory, stage the binary as
#    `.new`, rename atomically, verify it is executable and that the daemon
#    STARTS; if anything fails, ROLLBACK to the previous binary.
# 5. START the full stack: daemon + cloudflared + watchdog, with the right
#    environment (LOG_DIR, DAEMON_BIN, MEGADAEMON_STATE_DIR...), via Magisk
#    `service.d` (PPID 1) => survives reboots and Termux dying.
# 6. WAIT UNTIL READY: REAL two-level health check (local `/health` +
#    public tunnel probe). Retries with backoff.
# 7. PUBLISH the channel to all 4 places: repo (Contents API, NOT `raw`
#    which caches on CDN), paste, **Google Drive**, and canonical relay.
# 8. TELEMETRY: upload node status, connection data, and an **install
#    report** (what was installed, sha256, duration, failures). Root reads
#    Drive and knows what happened WITHOUT opening ADB.
# 9. REAL DIAGNOSTICS: `--diagnostico` audits daemon, local /health,
#    tunnel, watchdog, keeper, cloudflared, channel, credentials, disk space,
#    running vs. on-disk binary, and process freshness; publishes report to Drive.
# 10. IDEMPOTENT: if already installed and tunnel responds, touches nothing
#    (killing the daemon or relaunching cloudflared would change the hostname
#    and blind the fleet).
#
# -----------------------------------------------------------------------------
# SECRETS
# -----------------------------------------------------------------------------
# * GitHub token does NOT go in this file: searched in phone paths (0600)
#   and if missing, explains how to place it.
# * Drive token NEVER leaves the 0600 credentials file: the daemon refreshes
#   it automatically (`google_auth`). This script never prints it.
# * The repo is PUBLIC: nothing with credentials or device data is uploaded
#   here. Sensitive artifacts go to the PRIVATE Drive folder.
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
PREFIX="/data/adb/megadaemon"          # persistent, used by Magisk
STATE="$PREFIX/state"
LOGDIR="$PREFIX/state"
BUNDLE_ASSET="megadaemon-movil.tar.gz"
PUBLISH_ASSET="channel-publish-arm64"
DAEMON="$PREFIX/megadaemon-core"
ENV_FILE="$PREFIX/megadaemon.env"
PORT=9090

# --- daemon environment (CRITICAL) ------------------------------------------
# Without this, the daemon reads/writes state in
# `/data/user/0/com.agy/files/megadaemon/state` (Antigravity app dir,
# `rust-core/src/state_dir.rs:17`) instead of ours => channel stays empty
# and telemetry uploads to Drive without the tunnel URL. The supervisor
# (`deploy/99-megadaemon.sh:48`) exports it; we do too.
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
# LOCAL package (self-contained one-liner): with `--bundle-dir`, no release
# is resolved and nothing is downloaded (package is already inside).
# Initialized here: under `set -u`, referencing them unset KILLED the
# installer (MEASURED 2026-11-30, bench).
BUNDLE_DIR=""
BUNDLE_LOCAL=""
# Optional full-output tee copy to a named file (requested via --log or MD_LOG_FILE):
#   sh -c 'curl ... | sh -s -- --log instalacion.md'
#   MD_LOG_FILE=instalacion.md sh -c 'curl ... | sh'
# Note: MD_LOG is reserved by tools/test-oneliner.sh for its fake invocation log.
LOG_COPIA="${MD_LOG_FILE:-}"

# Normalize "--log name" into "--log=name" for single-pass argument parsing.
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
done

# Full stdout/stderr copy to file via FIFO + tee (graceful fallback if unavailable).
if [ -n "$LOG_COPIA" ]; then
  case "$LOG_COPIA" in
    /*) RUTA_LOG="$LOG_COPIA" ;;
    *)  RUTA_LOG="$PWD/$LOG_COPIA" ;;
  esac
  DIR_LOG="${RUTA_LOG%/*}"
  [ "$DIR_LOG" = "$RUTA_LOG" ] && DIR_LOG="."
  if mkdir -p "$DIR_LOG" 2>/dev/null && ( : >>"$RUTA_LOG" ) 2>/dev/null; then
    FIFO_LOG="${TMPDIR:-/tmp}/md-oneliner-log.$$"
    if command -v mkfifo >/dev/null 2>&1 && command -v tee >/dev/null 2>&1 \
       && mkfifo "$FIFO_LOG" 2>/dev/null; then
      tee -a "$RUTA_LOG" <"$FIFO_LOG" &
      TEE_PID=$!
      exec >"$FIFO_LOG" 2>&1
      trap '_rc=$?; exec 1>&- 2>&-; wait "$TEE_PID" 2>/dev/null; rm -f "$FIFO_LOG" 2>/dev/null; exit "$_rc"' EXIT INT TERM
      printf '[%s] copia de toda la salida en: %s\n' "$(date -u +%H:%M:%S)" "$RUTA_LOG"
    else
      printf '[%s] AVISO: este shell no tiene mkfifo/tee: se sigue SIN copiar la salida\n' "$(date -u +%H:%M:%S)" >&2
    fi
  else
    printf '[%s] AVISO: no se puede escribir en %s: se sigue SIN copiar la salida\n' "$(date -u +%H:%M:%S)" "$RUTA_LOG" >&2
  fi
fi

# Validate numeric options (`--reintentos=abc` would break `[ "$i" -le "abc" ]`
# with a shell error).
case "$REINTENTOS" in ''|*[!0-9]*) REINTENTOS=5 ;; esac
case "$TIMEOUT_S" in ''|*[!0-9]*) TIMEOUT_S=120 ;; esac
[ "$REINTENTOS" -lt 1 ] && REINTENTOS=1
[ "$REINTENTOS" -gt 20 ] && REINTENTOS=20
[ "$TIMEOUT_S" -lt 30 ] && TIMEOUT_S=30

# --- log --------------------------------------------------------------------
# `say` ALWAYS writes to the disk log: root reads it from Drive when the phone
# does not respond. Screen-only logs are useless.
#
# MEASURED (2026-11-27) in unrooted Termux: the log pointed to
# /data/adb/megadaemon/state/instalador.log, uncreatable without root,
# spamming "Permission denied" on EVERY line. Now finds a WRITABLE location;
# if none exists, stays silent (stdout still works).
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
# DOCTOR / RECONNECT MODE: forensic core (mddoctor, in C) as ROOT.
# Installs nothing: diagnoses (and optionally reconnects) the phone as-is.
# Used when the daemon is DEAD, which is when the bundle cannot be installed.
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
# 0) AUTO-DETECTION
# ===========================================================================
ES_ANDROID=0
ES_TERMUX=0
# MEASURED (2026-11-27): detector checked `/data/adb`, which Termux CANNOT
# read without root => reported "android: 0", assumed PC, NEVER asked for
# root => installed nothing. Now detects via paths readable without root:
# /system, Termux path, getprop, and uname -o.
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

# Downloader binary: curl > wget > daemon itself (native HTTP in Rust).
# MEASURED: Android shell lacks curl and wget (`toybox wget` -> "Unknown
# command", rc=127), though Termux usually provides them. Three layers.
# MEASURED (2026-11-28, phone): when run AS ROOT (via `su -mm -c`, as
# launched by the restorer), PATH is root's (/system/bin) with no curl/wget
# even if Termux has them => installer had NO downloader and could not update.
# Add Termux bin to PATH before searching.
# MEASURED (2026-11-30, phone): root shell PATH may lack /system/bin,
# falling back to Termux tools (which fail on /data/adb). Add BOTH with
# Android's first: /system/bin/df measures disk cleanly.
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

# MEASURED (2026-11-28, phone): Android shell (mksh) tries to save history
# on exit from stdin scripts and writes "fc: history functions not available."
# to stderr. HARMLESS noise (cannot contaminate stdout: `r()` no longer merges
# stderr). Do NOT use `set +H`: in `dash` (POSIX sh) an invalid `set` option
# is FATAL and silently kills the script (MEASURED: stopped right after detect).
HISTFILE=

# --- real root (on Android, 'su -mm'; on Termux 'sudo' is a wrapper) ---
AS_ROOT=""
if [ "$SOBRA_ROOT" = "1" ]; then
  AS_ROOT=""
elif [ "$ES_ANDROID" = "1" ] || command -v su >/dev/null 2>&1 \
     || command -v sudo >/dev/null 2>&1; then
  # If root is ALREADY available, use it without prompting again.
  # Test in order and pick the first that ACTUALLY yields uid 0:
  #   sudo -n (non-interactive, avoids hanging for a password)
  #   su -c (modern Magisk)
  #   su -mm -c (legacy Magisk, "mount master")
  #   /system/bin/su ... (Magisk mounts it there, not always in Termux PATH)
  # With `</dev/null`, password-prompting `su` fails instead of HANGING.
  # Magisk prompts on screen: normal, accept it.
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
# MEASURED (2026-11-30, phone): DIRECT commands work while `r` did NOT
# (`sh -c` failed 2026-11-29 and `eval` failed 2026-11-30). Instead of
# guessing, TEST mechanisms on the device and pick the first that ACTUALLY
# works. Also log the LITERAL error of each failed attempt.
MECANISMO=""
MECANISMO_ANTES=""
MECANISMOS_ALT=""
_EP=""

# EXACT copy of `r` (same body, same redirection at call site):
# the probe must measure the SAME way it is actually used.
_mini_r() {
  # $1 = mechanism ; $2 = command (with redirection INSIDE)
  case "$1" in
    eval)    eval "$2" ;;
    sh)      sh -c "$2" ;;
    as_root) $AS_ROOT "$2" ;;
    *)       return 1 ;;
  esac
}

_probar_mecanismo() {
  # $1 = eval|sh|as_root -> writes a file.
  #
  # MEASURED (2026-11-30, phone): probe tests the EXACT SHAPE used by `r`:
  # a FUNCTION with redirection at the call site and ONE command with its
  # redirection inside (NO trailing `&& cat`). The old probe used `&& cat`
  # and claimed "eval works" while `r` did NOT => picked the wrong mechanism
  # and the phone had empty reports and an unread tunnel.
  # Check the EFFECT FROM OUTSIDE (the file and its contents), never from
  # within the mechanism itself.
  rm -f "$_EP" 2>/dev/null
  _err=$( { _mini_r "$1" "printf ok > '$_EP'"; } 2>&1 )
  if [ -s "$_EP" ] && [ "$(cat "$_EP" 2>/dev/null)" = "ok" ]; then
    return 0
  fi
  # Keep the LITERAL error in `_err` (for the log: no guessing).
  # Print nothing here: this function is used as a CONDITION and its output
  # belongs in the log, not on screen.
  [ -n "$_err" ] || _err="no se pudo escribir $_EP"
  return 1
}

detectar_mecanismo() {
  _EP="$PREFIX/.mdprobe.$$"
  # MEASURED (2026-11-30, bench): with `: >>file`, a FAILED redirection on
  # a SPECIAL builtin (`:`) is FATAL in POSIX => the shell DIES silently.
  # Touch the file in a SUBSHELL instead: if it fails, handle it and continue.
  if ! ( : >>"$_EP" ) 2>/dev/null; then
    _EP="${WORKDIR:-/data/local/tmp}/.mdprobe.$$"
    ( : >>"$_EP" ) 2>/dev/null
  fi
  rm -f "$_EP" 2>/dev/null
  # Candidates: this shell (eval), a child (sh), and real escalation (su).
  # If we are NOT root, escalation is required: `r` targets ROOT paths
  # (/data/adb is 0700), so an `eval` that "works" in a user dir is useless.
  # MEASURED (2026-11-30, bench): without this, telemetry ran as user uid.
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
      # Keep the rest as FALLBACKS: if this one fails mid-install,
      # `r` tries the next one (strategy chain).
      MECANISMOS_ALT=$(printf '%s' "$_cands" | tr ' ' '\n' | grep -v "^$_m$" | tr '\n' ' ')
      rm -f "$_EP" 2>/dev/null
      return 0
    fi
    say "  mecanismo '$_m': NO funciona -> $(printf '%s' "$_err" | tr '\n' '|' | cut -c1-160)"
  done
  rm -f "$_EP" 2>/dev/null
  # None responded: default to this shell (`eval`) and warn in the log.
  # Keep the rest as FALLBACKS for `r` to try if this fails.
  MECANISMO="eval"
  MECANISMO_ANTES="eval"
  MECANISMOS_ALT="$_cands"
  warn "  ningun mecanismo de ejecucion responde: se usa 'eval' (puede fallar)"
  return 1
}

# Run a command as root if necessary.
r() {
  # MEASURED (2026-11-30, phone): neither `eval` nor `sh -c` worked there.
  # Test-bench switch: with MD_R_ROTO=1, `r` ALWAYS fails (simulating the
  # phone) to verify the installer still succeeds via DIRECT commands.
  if [ "${MD_R_ROTO:-0}" = "1" ]; then
    return 1
  fi
  # MEASURED (2026-11-28, phone): this used `... 2>&1` and BROKE all probes.
  # Android shell (mksh) prints "fc: history functions not available" to stderr
  # on exit from stdin scripts; merged into stdout, that noise became the LAST
  # LINE => every `tail -1` read the wrong line => `df` returned "history"
  # instead of KB => "0 MB free" with 26 GB actually free (blocking install).
  # Now stderr is NOT merged: errors remain visible without contaminating
  # parsed output. (Commands that need stderr quiet silence it with `2>/dev/null`.)
  # MEASURED (2026-11-29, phone): commands via `sh -c` FAILED on the phone
  # (`df` empty, backup `cp` no-op, `tar` extracted nothing), whereas DIRECT
  # calls (curl, sha256sum, mktemp, wc) worked. Now if already root, run
  # inline (`eval`) with no child shell; otherwise use `su`.
  case "$MECANISMO" in
    sh)      sh -c "$1" ;;
    as_root) $AS_ROOT "$1" ;;
    su-mm)   su -mm -c "$1" ;;
    su)      su -c "$1" ;;
    *)       eval "$1" ;;
  esac
  _rc=$?
  # MEASURED (2026-11-30, phone): a mechanism can FAIL mid-install (`eval`).
  # On a REAL error (rc >= 2; rc=1 is legitimate "false" from `test`), try
  # the next fallback mechanism and remember whichever succeeded.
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
  # MEASURED (2026-11-30, phone): failures happened with NO visible error.
  # Now warn on every REAL failure (rc not 0 or 1; 1 is normal `test` false),
  # and with MD_TRACE=1 print ALL calls.
  if [ "${MD_TRACE:-0}" = "1" ]; then
    printf '[r rc=%s] %s\n' "$_rc" "$1" >&2
  elif [ "$_rc" != "0" ] && [ "$_rc" != "1" ]; then
    warn "  [r] fallo (rc=$_rc): $1"
  fi
  return "$_rc"
}

# --- DIRECT ORDER, with truth arguments (without string and without child) --------
# MEASURED (2026-11-30, phone): DIRECT commands work reliably on the device.
# `rr` runs with real arguments (no `eval`, no `sh -c`, no string re-parsing):
# if already root, runs directly; otherwise escalates via `r`.
# Note: `rr` does NOT support redirections (they become literal args): use
# `r` or a direct command for redirections.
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

# Run detection ONCE before the first `r` call:
detectar_mecanismo
say "  mecanismo de ejecucion: $MECANISMO"

# --- questions and executions about ROOT paths ---------------------------
# MEASURED (2026-11-27, phone SM-G998B): /data/adb is 0700 (root only). As a
# normal user, `[ -f "$PREFIX/..." ]` is ALWAYS FALSE and running "$DAEMON"
# gives "Permission denied", causing four real bugs:
#   * "bundle missing binary" on a valid bundle (13,101,098 B, sha256 OK);
#   * broken idempotency: reinstalled and rotated tunnel URL on every run;
#   * no backup: rollback had nothing to restore;
#   * diagnostics always reported "NOT INSTALLED".
# All checks, reads, and executions on root paths run AS ROOT.
# MEASURED (2026-11-30, phone): test gave "directo=si · via r=NO" => `r`
# failed even when already root, while DIRECT calls worked. So when already
# root, check DIRECTLY; keep `r` for commands that truly need `su`.
existe() {
  if [ "$SOBRA_ROOT" = "1" ]; then [ -e "$1" ]; else rr test -e "$1"; fi
}
ejecutable() {
  if [ "$SOBRA_ROOT" = "1" ]; then [ -x "$1" ]; else rr test -x "$1"; fi
}
# Run the daemon AS ROOT (lives in $PREFIX, owned by root).
daemon()     { r "'$DAEMON' $*" 2>&1; }

# --- the TUNNEL URL: SINGLE CRITERIA for the entire script ----------------
# MEASURED (2026-11-28, phone SM-G998B, build 4a51e82): regex
# `https://[a-z0-9-]+\.trycloudflare\.com` ALSO matched
# `https://api.trycloudflare.com` (cloudflared's own API URL in its log)
# => `$PREFIX/tunnel.url` stored a non-tunnel URL => health probe reported
# "tunnel NOT responding" and verdict ended "ko" EVEN THOUGH the tunnel was
# ALIVE. Also `quick` published to the channel carried that dead URL.
# SINGLE RULE (matching `deploy/99-megadaemon.sh:tunnel_url_from_log`):
#   * quick tunnel hosts only: `https://<label>.trycloudflare.com`;
#   * EXCLUDE `api.` and `developers.` (not tunnels).
# Defined ONCE here and shared by both callers.
url_tunel_del_log() {
  # MEASURED (2026-11-30, phone): DIRECT if already root (`r` returned empty
  # => report claimed the tunnel was missing).
  if [ "$SOBRA_ROOT" = "1" ]; then
    grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' "$1" 2>/dev/null \
      | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1 | tr -d '\r\n '
  else
    r "grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com' '$1' 2>/dev/null | grep -v '^https://api\.' | grep -v '^https://developers\.' | tail -1" | tr -d '\r\n '
  fi
}

# --- process inventory BY /proc (toybox does not have reliable pgrep -f) ---
# MEASURED (2026-11-27, phone SM-G998B): `pgrep -f` and `pkill -f` are NOT
# reliable in toybox (Android shell) => duplicate cleanup KILLED NOTHING and
# the phone ended up with 6 supervisors, 6 daemons, 6 cloudflared, and 5
# watchdogs (load 58 => tunnel could not start and each watchdog relaunched
# cloudflared independently => new hostname every 60s, blinding the fleet).
# List PIDs by reading /proc AS ROOT (root process cmdline is root-only) and
# skip `sh -c` wrappers. Supports multiple substrings ("cloudflared" + "tunnel").
# MEASURED (2026-11-27, bench): if cmdline is unreadable (zombie or fake test
# PID), accept the PID as-is so tests can simulate duplicates safely.
proc_pids() {
  _pat=$1; shift
  # MEASURED (2026-11-28, bench): `sed` ORDER is intentional.
  # `grep -l` returns "/proc/1234/cmdline". Greedy `s#^.*/##` ate
  # "/proc/1234/" and yielded "cmdline" instead of the PID => `kill -9 cmdline`
  # was a no-op. Strip "/cmdline" FIRST, THEN the leading directory.
  _cand=$(grep_proc "$_pat" | sed 's#/cmdline$##; s#.*/##')
  [ -z "$_cand" ] && return 0
  for _p in $_cand; do
    # MEASURED (2026-11-28, bench): previously `r` merged stderr into stdout
    # => shell error ("cannot open /proc/999/cmdline") looked like a cmdline
    # => PID was SKIPPED and cleanup killed nothing. Silencing stderr leaves
    # unreadable cmdlines EMPTY (distinguishing them cleanly).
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

# Kill a PID via the EXTERNAL `kill` binary.
# MEASURED (2026-11-28, bench): `kill` is a sh/dash BUILTIN that shadowed
# the test bench's fake `kill` binary. `env kill` reaches the external binary
# (toybox on phone, mock in bench), with builtin as fallback.
matar_pid() {
  # MEASURED (2026-11-30, phone): DIRECT when already root (`r` killed
  # nothing there => duplicate processes piled up).
  if [ "$SOBRA_ROOT" = "1" ]; then
    env kill -9 "$1" 2>/dev/null || kill -9 "$1" 2>/dev/null
    return $?
  fi
  r "env kill -9 $1 2>/dev/null || kill -9 $1 2>/dev/null" >/dev/null 2>&1
}

# Keep ONE process per stack role (OLDEST: /proc order is numeric) and kill
# extras. User processes are NEVER touched: only the MegaDaemon stack.
dejar_uno() {
  _pat=$1; _tag=$2; shift 2
  _pids=$(proc_pids "$_pat" "$@")
  [ -z "$_pids" ] && return 0
  _n=0
  for _p in $_pids; do
    _n=$((_n + 1))
    if [ "$_n" -gt 1 ]; then
      # `env kill` (not builtin) so test bench hits mock `kill`, phone hits toybox.
      matar_pid "$_p"
      say "  $_tag duplicado (PID $_p): eliminado (se deja el más antiguo)"
    fi
  done
  [ "$_n" -gt 1 ] && return 1
  return 0
}

# Clean up a MULTIPLIED stack before starting anything else.
# MEASURED (2026-11-27, phone): caused the "Android pileup": 6 supervisors +
# 6 cloudflared + 5 watchdogs => load 58, tunnel could not start, URL churned.
#
# MEASURED (2026-11-28, phone SM-G998B, build 4a51e82): kill ORDER was wrong.
# Killing non-canonical supervisors -> role duplicates -> service.d copies ->
# daemons let the keeper resurrect supervisors and supervisors resurrect
# daemons, leaving 4 supervisors, 4 watchdogs, 5 cloudflared, 6 daemons alive.
# Kill HUNG `tr` processes left by older stack versions.
# MEASURED (2026-11-30, phone): old versions scanned ALL 849 cmdlines with
# one `tr` EACH (~850 forks/scan across 4 scripts every 60s). `tr` piled up
# (MEASURED: 2 `tr` processes with 3h CPU each), load1=26, daemon couldn't start.
# SIGNATURE is argv: "tr" followed by literal "\0" (normal `tr` uses standard sets).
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
      # Note: `_f` is the FILE (.../cmdline); `_p` is its directory.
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

# Correct kill order is the REVERSE of boot order:
# cloudflared -> watchdog -> keeper -> supervisor -> daemon
# (kill resurrectors first), leaving ONLY the CANONICAL supervisor
# (`/data/adb/service.d/99-megadaemon.sh`, matched ELEMENT by element).
limpiar_stack_duplicado() {
  say "--- limpiando duplicados del stack (si los hay) ---"
  # 0) HUNG `tr` processes from older stack versions.
  # MEASURED (2026-11-30, phone): old versions scanned 849 cmdlines with one
  # `tr` EACH every 60s across 4 scripts; `tr` piled up (2 procs with 3h CPU
  # each), choking the phone (load1=26) so the daemon failed to start.
  # SIGNATURE is argv: "tr" then "\0".
  matar_tr_colgados
  # 1) cloudflared: the one that can resurrect the tunnel.
  dejar_uno "cloudflared" "cloudflared" "tunnel"
  # 3) keeper: resurrects the supervisor (with 4 keepers alive, all 4 race
  # to relaunch the supervisor when it dies, leaving 4 supervisors).
  dejar_uno "97-megadaemon-keeper.sh" "keeper"
  # 4) supervisor: keep ONLY the canonical one.
  matar_supervisores_no_canonicos
  # 5) daemon: LAST. Kill ALL (new binary launches next) and with only one
  # supervisor left, there is no race to relaunch it.
  matar_daemons
  return 0
}

# Kill ALL daemons (not just duplicates) before launching ours,
# so the new daemon is the sole, newest instance.
matar_daemons() {
  for _p in $(proc_pids "megadaemon-core" "cockpit"); do
    matar_pid "$_p"
  done
  return 0
}

# Plant the GitHub token in prefix (0600) if provided.
# MEASURED (2026-11-27): channel did not publish to repo because token was
# missing on phone; automates `printf > .gh_token` without ever logging it.
# CLI token overrides env token (runs AFTER option parsing).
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

# COMMAND BUS (Drive): the only command channel that works WITHOUT a tunnel.
# MEASURED (2026-11-27): with quick tunnel down, the phone still received
# commands via the Drive board => keep it ALWAYS enabled (`bus.ciclo_min`).
asegurar_bus() {
  # MEASURED (2026-11-30, phone): enable bus DIRECTLY if already root
  # (`r` left the file untouched => repo channel stayed silent).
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
# MEASURED (2026-11-28, phone): Magisk runs EVERY EXECUTABLE file in
# `/data/adb/service.d/`. A supervisor backup there (`99-megadaemon.sh.bak-50k`)
# runs as an EXTRA supervisor on every boot, relaunching the legacy 8765 tunnel
# and fighting the canonical one. Killing the process is NOT enough: the FILE
# respawns it on next boot => DELETE the file.
#
# Same rule as `stack::limpiar_servicios_sobrantes` (Rust): only files whose
# name starts with a canonical stack name without being the canonical one.
# Other apps' files and directories are untouched.
SERVICE_D="/data/adb/service.d"
STACK_CANONICOS="99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh"

limpiar_copias_service_d() {
  _n=0
  # MEASURED (2026-11-30, phone): list and delete DIRECTLY if already root
  # (`r` did not delete copies => duplicate supervisors came back).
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
    # Only OURS: filename starts with a canonical stack name.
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
# MEASURED (2026-11-28): keeping "the oldest" (`dejar_uno`) is WRONG:
# `.bak-50k` was created during upgrade, so it is OLDER than canonical =>
# kept the bad one and killed the good one. Keep the CANONICAL PATH.
# MEASURED (2026-11-28, phone): multiple canonicals may exist (keeper
# relaunched while old was alive) => keep ONLY the first (oldest: numeric
# /proc order) and kill the rest. Invariant: ONE supervisor.
matar_supervisores_no_canonicos() {
  # Pattern must be "99-megadaemon.sh" (with .sh): test bench grep indexes
  # PIDs by filename ("99-megadaemon.sh.pids"); "99-megadaemon" matched NONE.
  _pids=$(grep_proc "99-megadaemon.sh" | sed 's#/cmdline$##; s#.*/##')
  [ -z "$_pids" ] && return 0
  _n=0
  _nd=0
  _canonico_vivo=0
  for _p in $_pids; do
    # argv element by element (NUL-separated). Same reason as `proc_pids`:
    # shell error on stderr previously polluted argv for dead processes.
    if [ "$SOBRA_ROOT" = "1" ]; then
      _argv=$(cat "/proc/$_p/cmdline" 2>/dev/null | tr '\0' '\n')
    else
      _argv=$(r "cat '/proc/$_p/cmdline' 2>/dev/null | tr '\0' '\n'")
    fi
    # If cmdline is unreadable (zombie, mock bench PID): do NOT kill blindly.
    [ -z "$_argv" ] && continue
    _pc=$(printf '%s' "$_argv" | tr '\n' ' ')
    case "$_pc" in
      *"sh -c"*) continue ;;   # wrapper shell, not the supervisor
    esac
    # Is it the CANONICAL supervisor? Compare argv ELEMENT by element:
    # backup has canonical path as PREFIX (`.../99-megadaemon.sh.bak-50k`),
    # so substring matching falsely matched the backup.
    if printf '%s\n' "$_argv" | grep -qx "$SERVICE_D/99-megadaemon.sh"; then
      # Canonical: keep the FIRST (oldest), kill extra canonicals.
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
# MEASURED (2026-11-28): installer finished without checking what the owner
# had to verify manually. Check here and record in JSON report.
#
# Checks:
# 1) service.d has ONLY the canonical supervisor (Magisk runs every executable).
# 2) ONE live supervisor (not four).
# 3) 8765 (0x2235, legacy tunnel) has NO listener.
# 4) 8080 (app) and 9090 (daemon) DO have listeners.
# 5) legacy tunnel is OFF (empty URL file).
# 6) web tunnel published its URL.
# 7) instance database (board.sqlite) exists.
# 8) diagnostics report 0 stale stack files.
VERIFICACIONES_OK=0
VERIFICACIONES_TOTAL=0
verificar_movil() {
  say "--- verificacion final (lo que se puede mirar en el movil) ---"
  # Three counters, not two: NO DATA (daemon omits key) is NOT a failure
  # and must not force "ok_con_avisos". MEASURED (2026-11-28, bench): mock
  # daemon returned `{"ok":true}` => everything was "no data".
  VERIFICACIONES_OK=0
  VERIFICACIONES_FALLO=0
  VERIFICACIONES_SIN_DATOS=0
  VERIFICACIONES_TOTAL=0
  # MEASURED (2026-11-30, phone): diagnostic JSON is ~61 KB and phone ARG_MAX
  # is ~64 KB => passing it via argv to `printf` hit E2BIG ("Argument list too
  # long") and broke all 3 checks. Write to FILE and grep from FILE instead.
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

  # 1) clean service.d (POSIX: no process substitution).
  _sobras=0; _sobra_n=""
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
      *megadaemon*|*cloudflared*) _sobras=$((_sobras + 1)); _sobra_n="$_sobra_n $_f" ;;
    esac
  done
  if [ "$_sobras" = "0" ]; then
    say "  service.d: solo los canonicos"
    informe_paso "verif_service_d" true "solo los canonicos"
    VERIFICACIONES_OK=$((VERIFICACIONES_OK + 1))
  else
    warn "  service.d: $_sobras fichero(s) nuestro(s) de mas:$_sobra_n"
    informe_paso "verif_service_d" false "$_sobras fichero(s) de mas"
    VERIFICACIONES_FALLO=$((VERIFICACIONES_FALLO + 1))
  fi
  VERIFICACIONES_TOTAL=$((VERIFICACIONES_TOTAL + 1))

  # 2) one live supervisor (canonical).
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

  # 3) port 8765 (legacy tunnel) must NOT have a listener.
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

  # 4) ports that matter (app on 8080, daemon on 9090).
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

  # 5) legacy tunnel (8765) is OFF: its URL file is empty.
  # MEASURED (2026-11-27, phone): OLD supervisor looped `mcp-legacy`
  # (12 restarts/15 min) churning ports/URLs. Invariant: empty URL file.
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

  # 6) web tunnel published its URL.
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

  # 7) instance database (board.sqlite).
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

  # 8) stack is up to date (on-disk binary matches deployed stack).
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

# Copy bundle stack to service.d and watchdog to prefix.
# Extracted into a function so SELF-REPAIR can reuse it.
instalar_stack() {
  st="$1"
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    for cand in "$st/deploy/$f" "$st/megadaemon-movil/$f" "$st/$f"; do
      if existe "$cand"; then
        # MEASURED (2026-11-30, phone): copy DIRECTLY if already root
        # (`r` did not copy => phone ended up without stack).
        if [ "$SOBRA_ROOT" = "1" ]; then
          mkdir -p /data/adb/service.d && cp -f "$cand" "/data/adb/service.d/$f" && chmod 755 "/data/adb/service.d/$f"
        else
          r "mkdir -p /data/adb/service.d && cp -f '$cand' /data/adb/service.d/$f && chmod 755 /data/adb/service.d/$f" >/dev/null
        fi
        break
      fi
    done
  done
}

# --- AUTOREPARACION -------------------------------------------------------
# MEASURED (2026-11-27, phone): install finished 8/8 while phone was DEAD
# (supervisor=0 watchdog=0 cloudflared=0, no mddoctor, no tunnel URL) and
# only warned. Check and SELF-REPAIR here: restore missing pieces and, if
# tunnel does not respond, relaunch via forensic core.
autorreparar() {
  say "--- autorreparacion (lo que falte, se repone) ---"
  faltan=0
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    ejecutable "/data/adb/service.d/$f" || { warn "falta /data/adb/service.d/$f"; faltan=1; }
  done
  ejecutable "$DOC" || { warn "falta el nucleo forense ($DOC)"; faltan=1; }
  if [ "$faltan" = "1" ] && [ -n "$STAGE" ] && [ -d "$STAGE" ]; then
    say "reponiendo el stack desde el bundle"
    instalar_stack "$STAGE"
  fi
  # Tunnel: if unresponsive, relaunch via forensic core and re-probe.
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
# descargar <url> <dest> [timeout_s]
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
  # Layer 3: daemon itself (native Rust HTTP). Already installed => no external deps.
  if ejecutable "$DAEMON"; then
    daemon probe "$d_url" >/dev/null 2>&1
    if command -v md-curl >/dev/null 2>&1; then
      md-curl -o "$d_dest" "$d_url" >/dev/null 2>&1 && return 0
    fi
  fi
  return 1
}

# texto_url <url> -> stdout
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

# HTTP status code for a URL (0 if no network). 200|401|403 = daemon responds.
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
  # Without downloader: daemon handles it (native HTTP).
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
  # Layer 1: stable URL (avoids GitHub API IP rate limit).
  # Only send HEAD to check existence (avoids wasting mobile data).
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
  # Layer 2: release `latest.json` manifest (real asset; Contents API does not
  # cache, whereas `raw` does).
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
  # Layer 3: releases API (more expensive, subject to IP rate limit).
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

# Tag (`v<sha>`) of the latest release, from /releases/latest redirect.
# Tags are `v<sha>`: there is NO "latest" tag.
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
# 3) VERIFICATION BY VALUE (bug measured on 2026-11-26)
# ===========================================================================
# verificar_sha <file> <file.sha256>
# `.sha256` may include the CI job PATH: compare ONLY the hash (first token).
# 0 = match · 1 = mismatch · 2 = could not compute
verificar_sha() {
  f="$1"; s="$2"
  [ -f "$f" ] || return 2
  [ -f "$s" ] || return 2
  # CI `.sha256` includes the job path (`dist/megadaemon-movil.tar.gz`)
  # => compare ONLY the hash (first token), never the filename.
  esperado=$(tr -d '\r\n' < "$s" | awk '{print $1}')
  [ -n "$esperado" ] || return 2
  real=""
  if command -v sha256sum >/dev/null 2>&1; then
    real=$(sha256sum "$f" | awk '{print $1}')
  else
    # Without `sha256sum` (Android shell lacks it): daemon computes hash natively.
    # MEASURED (2026-11-27, bench): `tr -d ' '` glued hash and path together
    # ("<hash>  <path>" -> "<hash><path>") so comparison NEVER matched.
    # Now strip CR/LF only and take the FIRST field.
    real=$(r "'$DAEMON' hash '$f' 2>/dev/null" | head -1 | tr -d '\r\n' | awk '{print $1}')
  fi
  [ -n "$real" ] || return 2
  [ "$esperado" = "$real" ] || return 1
  return 0
}

# sha16 of a file (for the report: identifier, not secret).
sha16_de() {
  # MEASURED (2026-11-27, phone): unprivileged sha256sum CANNOT read files
  # in /data/adb (0700) => returned empty. Fall back to daemon AS ROOT.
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
# MEASURED (2026-11-30, phone): neither `eval` nor `sh -c` worked reliably
# (`r` missed live processes => thought stack was DEAD). DIRECT works and
# expands the glob here (not inside a string).
grep_proc() {
  if [ "$SOBRA_ROOT" = "1" ]; then
    grep -lsa "$1" /proc/[0-9]*/cmdline 2>/dev/null
  else
    r "grep -lsa '$1' /proc/[0-9]*/cmdline 2>/dev/null"
  fi
}

# Delete stage directory (DIRECT if already root).
# MEASURED (2026-11-30, phone): `r` failed to delete it => leaked 40 MB/run.
limpiar_stage() {
  if [ "$SOBRA_ROOT" = "1" ]; then
    rm -rf "$STAGE" 2>/dev/null
  else
    r "rm -rf '$STAGE'" >/dev/null 2>&1
  fi
}

# Is a megadaemon-core process running? Prints its PID.
daemon_vivo() {
  # MEASURED (2026-11-27, phone): unprivileged `/proc/<pid>/cmdline` read
  # fails for ROOT processes => daemon never appeared alive. Read AS ROOT.
  # MEASURED (2026-11-27, bench): `grep -l` returns "/proc/1234/cmdline".
  # `sed 's#.*/##'` yielded "cmdline" instead of PID => broke /proc/<pid>/stat.
  # Strip "/cmdline" FIRST, THEN leading path.
  grep_proc megadaemon-core | head -1 \
    | tr -d ' \r\n' | sed 's#/cmdline$##; s#.*/##'
}

# How many daemons are running (2+ = fighting each other).
daemons_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_DAEMONS"
}

# How many supervisors are running (there must not be two).
supervisores_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_SUP"
}

# How many watchdogs are running (1 = good; 2+ = fighting over tunnel).
watchdogs_vivos() {
  contar_procesos
  printf '%s' "$CONTAR_WD"
}

# SINGLE /proc scan for all four counters (4 separate scans took ~16s vs ~4s).
CONTAR_DAEMONS=0
CONTAR_SUP=0
CONTAR_WD=0
CONTAR_CF=0
contar_procesos() {
  # MEASURED (2026-11-27, phone SM-G998B): reading `/proc/*/cmdline` as a
  # normal user gave "Permission denied" for ROOT daemons => counted 0 even
  # when healthy. Now counts AS ROOT via `grep_proc`.
  CONTAR_DAEMONS=$(grep_proc megadaemon-core | wc -l | head -1 | tr -d ' \r\n')
  CONTAR_SUP=$(grep_proc 99-megadaemon.sh | wc -l | head -1 | tr -d ' \r\n')
  CONTAR_WD=$(grep_proc md-watchdog-tunel | wc -l | head -1 | tr -d ' \r\n')
  # Wrapper `sh -c "... cloudflared ..."` is NOT cloudflared: exclude it.
  CONTAR_CF=$(grep_proc cloudflared | grep -v 'sh -c' | wc -l | head -1 | tr -d ' \r\n')
  [ -n "$CONTAR_DAEMONS" ] || CONTAR_DAEMONS=0
  [ -n "$CONTAR_SUP" ] || CONTAR_SUP=0
  [ -n "$CONTAR_WD" ] || CONTAR_WD=0
  [ -n "$CONTAR_CF" ] || CONTAR_CF=0
}

# Does local cockpit respond? (/health needs no credential; 401/403 = alive).
# MEASURED (2026-11-25, phone): `toybox wget` does NOT exist ("Unknown command")
# => always failed on healthy daemon. Now uses `descargar()` (real curl/wget).
health_local() {
  # Probe file goes in temp: state dir may not exist or be writable without root.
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

## Epoch (seconds) when process `pid` started.
# `starttime` in /proc/<pid>/stat (field 22) is jiffies since boot;
# combined with `btime` from /proc/stat and HZ=100 yields epoch.
arranque_epoch() {
  a_pid="$1"
  a_st=$(cat "/proc/$a_pid/stat" 2>/dev/null) || return 1
  # Process name is in parentheses and may contain spaces: split on LAST ") ".
  a_rest=${a_st##*) }
  set -- $a_rest
  a_start=${20}
  a_btime=$(awk '/^btime /{print $2; exit}' /proc/stat 2>/dev/null)
  [ -n "$a_start" ] && [ -n "$a_btime" ] || return 1
  echo $(( a_btime + a_start / 100 ))
}

# Is the daemon running the binary currently on disk?
# MEASURED (2026-11-25, phone): `readlink /proc/<pid>/exe` does NOT show
# "(deleted)" when overwritten in place (same inode): process keeps running
# OLD code while symlink points to the new file. Reliable check is mtime:
# if on-disk binary is newer than process start time, it runs the old one.
binario_al_dia() {
  b_pid="$1"
  b_exe=$(readlink "/proc/$b_pid/exe" 2>/dev/null)
  case "$b_exe" in
    *"(deleted)") return 1 ;;   # running old binary
    "$DAEMON") ;;
    "") return 0 ;;             # cannot determine: leave untouched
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

# Free space in prefix (MB). Empty if unmeasurable.
espacio_libre_mb() {
  # MEASURED (2026-11-27): unprivileged `df` on /data/adb fails => always
  # reported "0 MB free". Now queries as root when needed.
  # MEASURED (2026-11-29, phone): mksh stderr noise ("fc: history functions
  # not available") polluted the last line => read FIRST valid data row
  # (6+ fields, % in $5, numeric $4) instead of tail -1.
  # MEASURED (2026-11-30, phone): `r` returned empty `df`; DIRECT call works.
  # Try DIRECT first, then `r`, then `df -k` without path.
  _raw=$(df -k "$PREFIX" 2>&1)
  _out=$_raw
  e_kb=$(printf '%s\n' "$_out" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
  if [ -z "$e_kb" ]; then
    _raw=$(r "df -k '$PREFIX'" 2>&1)
    e_kb=$(printf '%s\n' "$_raw" | awk 'NF >= 6 && $5 ~ /%$/ && $6 ~ /^\// && $4 ~ /^[0-9]+$/ {print $4; exit}')
    [ -n "$e_kb" ] && _out=$_raw
  fi
  if [ -z "$e_kb" ]; then
    # Without path (mount point may differ from requested path).
    _raw2=$(df -k 2>&1)
    e_kb=$(printf '%s\n' "$_raw2" | awk 'NF >= 6 && $5 ~ /%$/ && $4 ~ /^[0-9]+$/ {print $4; exit}')
    [ -n "$e_kb" ] && _out=$_raw2
  fi
  case "$e_kb" in
    ''|*[!0-9]*)
      # MEASURED (2026-11-29, phone): distinguish "UNMEASURABLE" (empty) from
      # true "0 MB" (0) so failed measurement does NOT block install (let `tar` decide).
      warn "  (no se pudo MEDIR el espacio de $PREFIX)"
      warn "     df dio: $(printf '%s' "$_out" | tr '\n' '|' | cut -c1-200)"
      warn "     df (sin ruta) dio: $(printf '%s' "$_raw2" | tr '\n' '|' | cut -c1-200)"
      echo ""; return ;;
  esac
  echo $(( e_kb / 1024 ))
}

# Free OUR REGENERABLE space only (never touches user files).
# MEASURED (2026-11-28, phone): 0 MB free blocked bundle extraction.
# Prunes regenerable daemon caches (decompiled DEX, conversation snapshots)
# and `.prev` backup (recreated by installer).
_libera_espacio() {
  for d in "$PREFIX/dex" "$PREFIX/sync_snap"; do
    [ -d "$d" ] || continue
    # MEASURED (2026-11-29): last line was shell noise => match FIRST numeric row.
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

# Is there a GitHub token (0600) in standard paths? NEVER printed.
token_github_ruta() {
  for t in "$PREFIX/.gh_token" "$PREFIX/github.token" \
           "$STATE/.gh_token" "$STATE/github.token" \
           "$HOME/.mavis/github.token"; do
    if existe "$t"; then printf '%s' "$t"; return 0; fi
  done
  return 1
}

# Download AUTH (token vault).
# MEASURED (2026-12-04, private-repo lane): public repos serve assets without
# auth; private repos return 404 without an `Authorization` header.
# RULES (non-negotiable):
#   * token NEVER goes in argv (visible in `ps`) or in any log;
#   * token lives in a 0600 file read by curl (`-K`) and wget (`WGETRC`).
CURL_AUTH=""
WGET_AUTH=""

# Write auth config files from the token in the vault.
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
  # `location-trusted`: release downloads REDIRECT to another host and curl
  # drops `Authorization` on cross-host redirects (since 7.58) => 404 on
  # private repos without this.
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

# curl WITH vault auth (token never appears in argv).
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
  # Temp files go in WORKDIR (writable WITHOUT root): previously in $STATE,
  # failing with "Permission denied" without root (MEASURED 2026-11-27).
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
  # $1 = key, $2 = literal JSON value
  printf '  "%s": %s,\n' "$1" "$2" >> "$INFORME_TMP" 2>/dev/null
}

informe_add_txt() {
  informe_add "$1" "\"$(json_esc "$2")\""
}

informe_paso() {
  # $1 = name, $2 = ok (true/false), $3 = detail
  printf '    {"nombre": "%s", "ok": %s, "detalle": "%s"},\n' \
    "$(json_esc "$1")" "$2" "$(json_esc "$3")" >> "$INFORME_PASOS_TMP" 2>/dev/null
}

informe_cierra() {
  {
    printf '{\n'
    # Top-level fields: omit trailing comma if empty (otherwise invalid JSON
    # "{,"). MEASURED (2026-11-27, installer test bench).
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
  # Final report lives in $STATE (read by root from Drive): write AS ROOT.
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

# Publish everything publishable: telemetry, connection, report, diagnostics.
publicar_telemetria() {
  if [ "$SIN_TELEMETRIA" = "1" ]; then
    say "  telemetría omitida por --sin-telemetria"
    return 0
  fi
  if [ "$SIN_PUBLICAR" = "1" ]; then
    say "  publicación omitida por --sin-publicar"
    return 0
  fi
  # MEASURED (2026-11-27, phone): unprivileged `[ ! -x "$DAEMON" ]` is ALWAYS
  # false (/data/adb is 0700 root) => never published telemetry. Check AS ROOT.
  if ! ejecutable "$DAEMON"; then
    warn "  no hay daemon: no hay nada que publicar"
    return 1
  fi
  say "  publicando telemetría, conexión, informe y diagnóstico en Drive…"
  # MEASURED (2026-11-28, SM-G998B): running daemon without root failed with
  # Permission denied on /data/adb (0700). Run AS ROOT.
  if [ "$SOBRA_ROOT" = "1" ]; then
    "$DAEMON" telemetria publicar 2>&1 | head -6 | sed 's/^/    /'
    "$DAEMON" telemetria conexion 2>&1 | head -6 | sed 's/^/    /'
  else
    r "'$DAEMON' telemetria publicar" 2>&1 | head -6 | sed 's/^/    /'
    r "'$DAEMON' telemetria conexion" 2>&1 | head -6 | sed 's/^/    /'
  fi
  if [ -s "$INFORME" ]; then
    # Upload report as ARTIFACT to PRIVATE Drive folder (repo is public).
    # MEASURED (2026-11-30, phone): Drive token was REVOKED ("invalid_grant")
    # yet the old message claimed upload succeeded. Check real result (rc + "ok").
    if [ "$SOBRA_ROOT" = "1" ]; then
      _sal=$("$DAEMON" telemetria artefacto "$INFORME" 2>&1)
    else
      _sal=$(r "'$DAEMON' telemetria artefacto '$INFORME'" 2>&1)
    fi
    _rc=$?
    printf '%s\n' "$_sal" | tail -12 | sed 's/^/    /'
    case "$_sal" in
      *'"ok":true'*|*'"file_id"'*) say "    subido a Drive ($(printf '%s' "$_sal" | grep -o '"nombre":"[^"]*"' | head -1))" ;;
      *) warn "    el informe NO se pudo subir a Drive (rc=$_rc): $(printf '%s' "$_sal" | tail -1)" ;;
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
# 6) STATUS (full diagnostics)
# ===========================================================================
DIAG_JSON=""

diagnostico() {
  say "--- daemon ---"
  DIAG_DAEMON=""
  if DIAG_PID=$(daemon_vivo); then
    DIAG_DAEMON="vivo"
    # MEASURED (2026-11-27, phone): reading /proc/<pid>/cmdline unprivileged
    # fails for ROOT processes. Read AS ROOT.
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
    # MEASURED (2026-11-27, phone): unprivileged `wc -c` fails on 0600 ROOT
    # credentials. MEASURED (2026-11-30, phone): `r` also failed when already
    # root => ask DIRECTLY if already root, otherwise via `r`.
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
# 7) INSTALLATION
# ===========================================================================
instalar() {
  T0=$(date +%s 2>/dev/null || echo 0)
  informe_reset
  INFORME_RESULTADO="ko"
  INFORME_ERRORES=""

  # --- root: without this you CANNOT install anything --------------------------------
  # MEASURED (2026-11-27): installer silently failed without root and kept
  # going. Check upfront before touching anything.
  if [ "$SOBRA_ROOT" != "1" ] && [ -z "$AS_ROOT" ]; then
    if [ "$ES_ANDROID" = "1" ]; then
      die "necesito root para instalar en $PREFIX: concede root a Termux (Magisk) y reintenta"
    fi
    die "no hay root: en un PC, ejecuta esto con sudo"
  fi

  # --- prefix write test (MEASURED 2026-11-30) ---------------
  # On the phone, `df` and `tar` on /data/adb failed while curl/sha256sum
  # worked. Probe direct vs `r` writes to $PREFIX up front.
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
  # MEASURED (2026-12-04, private-repo lane): plant token BEFORE downloading
  # (CLI `--token=` used to arrive too late) and attach `Authorization` header.
  plantar_token
  preparar_auth

  # --- the bundle: from the NETWORK or from INSIDE (self-contained one-liner) ------------
  # MEASURED (2026-11-30): self-contained one-liner embeds the payload
  # (NVIDIA-installer style) for single-download installs without CDN reliance.
  # With `--bundle-dir`, skip release resolution and downloads completely.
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
  # If already installed, tunnel responds, AND installed version matches target,
  # touch NOTHING (relaunching cloudflared changes the hostname and blinds the fleet).
  # MEASURED (2026-11-30, phone): old shortcut (binary + tunnel) BLOCKED upgrades.
  # Now compare `$PREFIX/.release` with `$TAG`: upgrade if different (keep tunnel).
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
  # MEASURED (2026-11-27): space warning was a false reading (unprivileged df).
  # Now measured AS ROOT before downloading 13 MB.
  ESPACIO=$(espacio_libre_mb)
  if [ -z "$ESPACIO" ]; then
    # MEASURED (2026-11-29, phone): if unmeasurable, do NOT block install
    # (let `tar` report any real out-of-space error).
    warn "no se pudo MEDIR el espacio en $PREFIX: se intenta instalar igualmente"
    warn "  (si el disco estuviera lleno, lo dira la extraccion del bundle)"
    informe_paso "espacio" true "no medido"
  elif [ "$ESPACIO" -lt 50 ]; then
    # MEASURED (2026-11-28, phone): at 0 MB free `tar` extracted nothing.
    # Prune our regenerable caches and re-measure before downloading 13 MB.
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

  # `/data/local/tmp` is NOT writable by Termux uid => use $TMPDIR or /tmp.
  WORK=$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/mdo.$$")
  mkdir -p "$WORK" 2>/dev/null || die "no se pudo crear el temporal en $WORK"
  TAR="$WORK/$BUNDLE_ASSET"
  SHA="$TAR.sha256"
  # Cleanup on exit no matter what (including `die`).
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

  # `.sha256`: if present, verification is MANDATORY. If the hash does NOT
  # match, the bundle is tampered => abort without installing.
  # MEASURED (2026-11-27, bench): an EMPTY `.sha256` is NOT "unavailable" —
  # previously `&& [ -s "$SHA" ]` skipped verification on an empty file. Now an
  # empty `.sha256` aborts installation.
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
      # MEASURED (2026-11-27, bench): on a CLEAN install there is no `sha256sum`
      # (Android shell lacks it) and no daemon yet => defer verification until
      # the new daemon is extracted, BEFORE installing it (see below).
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

  # Channel publisher (needed to publish to REPO, the canonical discovery point:
  # GitHub `raw` caches on CDN).
  PUBLISH_BIN="$PREFIX/channel-publish"
  if [ ! -x "$PUBLISH_BIN" ]; then
    # With the LOCAL package, the publisher comes INSIDE (no network).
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
    # MEASURED (2026-11-30, phone): `cp` via `sh -c` silently did nothing.
    # Try direct first, then `r`; warn if both fail (backup is best-effort).
    if cp -f "$DAEMON" "$BACKUP" 2>/dev/null; then
      say "respaldo del binario actual: $BACKUP"
    elif r "cp -f '$DAEMON' '$BACKUP'" >/dev/null 2>&1; then
      say "respaldo del binario actual: $BACKUP"
    else
      warn "  no se pudo hacer el respaldo del binario actual (sigue adelante)"
    fi
  fi

  # With LOCAL package (self-contained one-liner), stage IS the package:
  # nothing is downloaded or extracted.
  if [ -z "$BUNDLE_DIR" ]; then
  STAGE="$PREFIX/.stage.$$"
  # MEASURED (2026-11-30, phone): `tar -xzf` failed silently. Try several
  # extraction strategies and log each literal error.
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
  # If extraction fails, touch nothing and abort.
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

  # DEFERRED verification: if hash could not be computed earlier (no
  # `sha256sum` and no installed daemon), compute it NOW using the newly
  # extracted daemon and compare against expected hash before installing.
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

  # Install the binary (from stage or local bundle).
  NUEVO=""
  for cand in "$STAGE/bin/megadaemon-core" "$STAGE/megadaemon-core" "$STAGE/megadaemon-movil/megadaemon-core"; do
    # MEASURED (2026-11-30, phone): check DIRECTLY (not via `r`, which failed
    # on a valid bundle). Must exist AND be executable; abort if not.
    if [ -f "$cand" ] && [ -x "$cand" ]; then NUEVO="$cand"; break; fi
  done
  if [ -z "$NUEVO" ]; then
    if [ "$SOBRA_ROOT" = "1" ]; then
      NUEVO=$(find "$STAGE" -name megadaemon-core -type f 2>/dev/null | head -1 | tr -d '\r\n')
    else
      NUEVO=$(r "find '$STAGE' -name 'megadaemon-core' -type f 2>/dev/null" | head -1 | tr -d '\r\n')
    fi
  fi
  # MEASURED (2026-11-27 & 2026-11-30, phone): check DIRECTLY as root (`r`
  # returned false even when bin/megadaemon-core was valid).
  if [ -z "$NUEVO" ] || [ ! -f "$NUEVO" ] || [ ! -x "$NUEVO" ]; then
    limpiar_stage
    informe_paso "instalar_binario" false "no viene en el bundle"
    informe_cierra
    die "el bundle no trae el binario (esperado: bin/megadaemon-core)"
  fi
  # .new + mv (atomic on SAME filesystem) + chmod 755. Never overwrite the
  # running binary in place. DIRECT if already root (`r` failed on phone).
  if ! { mkdir -p "$PREFIX" && cp -f "$NUEVO" "$DAEMON.new" && chmod 755 "$DAEMON.new" && mv -f "$DAEMON.new" "$DAEMON"; }; then
    r "mkdir -p '$PREFIX' && cp -f '$NUEVO' '$DAEMON.new' && chmod 755 '$DAEMON.new' && mv -f '$DAEMON.new' '$DAEMON'" >/dev/null
  fi
  # Check DIRECTLY if already root (`r` returned false and triggered false rollback).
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
  # Record installed VERSION in prefix so idempotency check knows when to upgrade
  # (MEASURED 2026-11-30: without this, phone stayed on old version forever).
  if [ "$SOBRA_ROOT" = "1" ]; then
    printf '%s\n' "${TAG:-(última)}" > "$PREFIX/.release" 2>/dev/null || true
  else
    r "printf '%s\n' '${TAG:-(última)}' > '$PREFIX/.release'" >/dev/null 2>&1 || true
  fi

  # Install stack (Magisk service.d) from bundle.
  # `tunnel-watchdog.sh` does NOT go in service.d: Magisk would run it on boot
  # WITHOUT env (LOG_DIR, DAEMON_BIN, MEGADAEMON_STATE_DIR) => relaunch loop.
  # Its home is PREFIX (`rust-core/src/stack.rs`: `Destino::Prefijo`).
  instalar_stack "$STAGE"
  say "stack instalado"

  # FORENSIC CORE (mddoctor, in C): install as root from bundle and verify.
  # MEASURED 2026-11-27: CI now ships ARM64 binary (previously x86_64 host).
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
    # Run as root now to prove the "online -> root" link works.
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
  # BEFORE booting: deduplicate stack if multiplied (MEASURED 2026-11-27:
  # 6 supervisors + 6 cloudflared + 5 watchdogs => load 58).
  # MEASURED (2026-11-28): FIRST delete stale `service.d` copies (e.g. `.bak-50k`)
  # because Magisk executes every file there on boot.
  limpiar_copias_service_d
  # THEN kill stack in REVERSE boot order (cloudflared -> watchdog -> keeper ->
  # supervisor -> daemon) so resurrectors cannot respawn others.
  limpiar_stack_duplicado
  # GitHub token (channel to repo), planted without printing it.
  plantar_token
  # MEASURED (2026-12-04, private-repo lane): refresh auth after planting token.
  preparar_auth
  # Drive command bus: the only control channel that works without a tunnel.
  asegurar_bus
  # Launch daemon WITH ITS ENV and `< /dev/null` (prevents adb session hang).
  # MEASURED (2026-11-27): `pkill -f` is broken in toybox; old daemons were
  # already killed via `/proc` in `limpiar_stack_duplicado`.
  sleep 1
  # MEASURED (2026-11-30, phone): launch DIRECTLY if already root (`r` failed).
  # `env` sets env vars without string eval; `setsid nohup ... &` detaches.
  if [ "$SOBRA_ROOT" = "1" ]; then
    env MEGADAEMON_PREFIX="$PREFIX" MEGADAEMON_STATE_DIR="$STATE" MEGADAEMON_BIN="$DAEMON" \
      setsid nohup "$DAEMON" cockpit "$PORT" >> "$LOGDIR/daemon.log" 2>&1 < /dev/null &
  else
    r "MEGADAEMON_PREFIX='$PREFIX' MEGADAEMON_STATE_DIR='$STATE' MEGADAEMON_BIN='$DAEMON' setsid nohup '$DAEMON' cockpit $PORT >> '$LOGDIR/daemon.log' 2>&1 < /dev/null &" >/dev/null
  fi

  # Tunnel: if cloudflared is already running, KEEP it (blind relaunch changes
  # hostname and blinds the fleet).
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

  # Watchdog with ITS env (tunnel-watchdog.sh).
  # MEASURED (2026-11-27, bench): blind relaunch leaves TWO watchdogs fighting
  # over the tunnel (changing hostname every 60s). Skip if one is already alive.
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

  # Daemon must START: otherwise rollback to previous binary.
  # MEASURED (2026-11-30, phone): `pgrep` is missing in toybox => count via /proc.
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
  # Exactly one daemon: kill any extras (no `xargs -r` in toybox => manual loop).
  N_DAEMONS=$(daemons_vivos)
  if [ "$N_DAEMONS" -gt 1 ]; then
    warn "había $N_DAEMONS daemons: se deja uno"
    n=0
    # MEASURED (2026-11-27, phone): `pgrep -f` does not exist in toybox =>
    # list PIDs from /proc AS ROOT, skipping `sh -c` wrappers.
    for p in $(grep_proc "megadaemon-core cockpit" | sed 's#/cmdline$##; s#.*/##'); do
      # Skip `sh -c ...` wrapper (killing wrapper does not kill daemon).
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
  # Live URL: from cloudflared log -> <state_dir>/tunnel.url (read by daemon).
  # Without this, `telemetria listo` is NEVER true.
  URL=""
  i=1
  # Real time budget (--timeout): 2/3 for URL discovery.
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
  # Remaining budget (1/3) for tunnel probe.
  DEADLINE_SONDA=$(( AHORA + TIMEOUT_S ))
  while [ "$i" -le 12 ]; do
    # Two-level health check: 401/403 = daemon answers = ALIVE;
    # 0/502/503/504/530 = dead (`channel.rs::es_canal_muerto`).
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
  # REPO (Contents API: no CDN cache) is the canonical discovery point:
  # published by `channel-publish --repo-publish`.
  if ejecutable "$PREFIX/channel-publish"; then
    publico=0
    # MEASURED (2026-11-27, phone): reuse `token_github_ruta` so all 5 token
    # paths match diagnostics.
    T_TOKEN=$(token_github_ruta)
    if [ -n "$T_TOKEN" ]; then
      _cp=$(r "'$PREFIX/channel-publish' --repo-publish --state-dir '$STATE' --token-file '$T_TOKEN'" 2>&1); case "$_cp" in *verificado*|*ok*true*|*publicado*) publico=1 ;; esac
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
  # If phone is not reachable yet, attempt self-repair before giving up.
  # MEASURED (2026-11-27, bench): fixed typo "autoreparar" -> "autorreparar".
  [ "$listo" = "1" ] || autorreparar
  # MEASURED (2026-11-28): reconcile stack before verification (`stack --reconciliar`
  # deletes stale service.d copies and restarts supervisor if canonical changed).
  if ejecutable "$DAEMON"; then
    r "'$DAEMON' stack --reconciliar --json 2>/dev/null" | head -6 | sed 's/^/  /'
  fi
  matar_supervisores_no_canonicos; [ -n "$(grep_proc '99-megadaemon.sh' | sed 's#/cmdline$##; s#.*/##' | head -1)" ] || r "rm -f '$PREFIX/.lock-supervisor' '$PREFIX/supervisor.pid'; setsid nohup sh '$SERVICE_D/99-megadaemon.sh' >/dev/null 2>&1 &"
  limpiar_copias_service_d
  verificar_movil
  diagnostico
  # Forensic core + agent report (ships in bundle; zero line-count growth).
  r "chmod 755 '$PREFIX/md-diagconn4agent' 2>/dev/null; test -x '$PREFIX/md-diagconn4agent' && '$PREFIX/md-diagconn4agent' todo --aplicar || '$DOC' todo" 2>&1 | tail -n 14
  r "rm -rf '$STAGE' '$WORK'" >/dev/null 2>&1
  T1=$(date +%s 2>/dev/null || echo 0)
  say ""
  if [ "$listo" = "1" ]; then
    say "instalación terminada: el móvil es alcanzable en $URL"
    say "y su telemetría se lee desde Drive sin depender del túnel."
    INFORME_RESULTADO="ok"
    # MEASURED (2026-11-28): tunnel may respond while checks still fail.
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
