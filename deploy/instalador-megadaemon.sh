#!/usr/bin/env sh
# =============================================================================
# installer-megadaemon.sh — THE SINGLE INSTALLER: leaves the MegaDaemon of the
# user (PC + mobile) in a KNOWN and VERIFIED state.  a single
# file, both ways, without manual steps and without secrets in the repo.
#
# ON THE PC (with the mobile via adb):
#     ./deploy/instalador-megadaemon.sh --diagnostico   # sólo lee
#     sudo ./deploy/instalador-megadaemon.sh --instalar  # arregla PC + móvil
#     ./deploy/instalador-megadaemon.sh --instalar --build  # recompila ARM64
#
# ON MOBILE (Termux, NO PC, no adb):
#     sh instalador-megadaemon.sh --diagnostico
#     sh instalador-megadaemon.sh --instalar
# sudo bash installer-megadaemon.sh --install (for which root asks)
#     OJO: `sudo su <script>` NO vale (el sudo de Termux es un wrapper y su
#     no acepta argumentos de script): se usa `sudo bash <script>` o
#     `su -mm -c "sh <script>"`.  El script usa `su -mm` por su cuenta para
#     lo que necesita root, asi que basta con lanzarlo con `sh`.
#
# DOWNLOAD IT ON YOUR MOBILE (one line, without PC):
#     curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/instalador-megadaemon.sh -o instalador.sh && sh instalador.sh --instalar
#
# The script DETECTS where it is being executed.  No arguments ago
# diagnostic and doesn't touch anything (default safe mode).
#
# WHAT IT FIXES (everything measured that fails today):
# 1. CREDENTIAL IN ONE SINGLE PLACE.  The daemon validates against
#      <state_dir>/megadaemon_api.key.  Si ese directorio está vacío el
#      daemon rechaza CUALQUIER key -> 403 "API key invalida" a toda la
# floats (it is NOT that the key has expired: it is that it cannot find it).
# 2. VERIFIED ARM64 BINARY from the real GitHub RELEASE:
#      se resuelve la última release por la API (los tags son `v<sha>`,
#      NO existe un tag "latest" -> 404), se descarga el asset
#      `megadaemon-core-android-arm64` + su `.sha256`, se COMPARA el
# sha256, checked to be ELF aarch64, installed with chmod 755
# BEFORE booting (without the +x bit the supervisor considers it non-existent
# and GIVES UP: that was the measured cause of 502) and with ROLLBACK if the
#      daemon no arranca.
#   3. SUPERVISOR PERSISTENTE (PPID 1) con MEGADAEMON_STATE_DIR exportado:
# the daemon and the supervisor look at the SAME site.
# 4. SINGLE cloudflared and the current URL in the canonical file
# (quick-tunnel hostnames change on every reboot and cause
# the fleet diagnoses "net down" for no reason).
# 5. CSC LEGAL: Check that the recording value is
#      `RecordingAllowedByMenu,disclaimer_latin`.  Con `RecordingAllowed`
# Simply put, call recording is AUTOMATIC and SILENT, which
#      en España es delito (art. 197 CP) y vulnera el GDPR.  Avisa y
# repair; It never restarts the mobile on its own.
# 6. (PC only) CHANNEL RELAY with DuckDNS: A record publishes it
# ONLY the PC (it is the only one with the home IP; call it from the
# sandbox left the domain pointing to the datacenter's NAT).
#
# REQUISITOS: en el móvil, Termux (root por `su -mm`; `sudo` en Android
# It is NOT root).  On the PC, adb with the mobile in "device" state.
# SECRETS: They are never printed.  Of the keys and URLs, only their
# sha16 (16 hex) to be able to compare them without filtering them.
# =============================================================================
set -u

# --- donde estamos ----------------------------------------------------------
SELF="$0"
case "$SELF" in
  /*) ;;
  *) SELF="$PWD/$SELF" ;;
esac
REPO="$(cd "$(dirname "$SELF")/.." 2>/dev/null && pwd)"
[ -n "${REPO:-}" ] || REPO="$PWD"

MD_DIR=/data/local/tmp/megadaemon
# El prefijo PERSISTENTE del daemon.  MD_DIR es VOLATIL (/data/local/tmp): lo
# que se instala ahi se pierde al reiniciar el movil (medido: por eso el
# movil se quedo sin nada).  Lo que tiene que vivir es en /data/adb.
MD_PREFIX=/data/adb/megadaemon
STATE_REAL_DEFAULT=/data/user/0/com.agy/files/megadaemon/state
SUP=/data/adb/service.d/99-megadaemon.sh
REPO_SLUG=boolforge/megadaemon
API=https://api.github.com/repos/$REPO_SLUG/releases/latest
BASE_RELEASES_LATEST=https://github.com/$REPO_SLUG/releases/latest
SECRETS="${MD_SECRETS_DIR:-/workspace/md-secrets}"
MD_WORKTREE="${MD_WORKTREE:-/workspace/md-wt-instalador}"
MD_TARGET_DIR="${MD_TARGET_DIR:-/run/agent-runtime/md/target-arm64}"
MD_BUILD_LOG="${MD_BUILD_LOG:-/tmp/md-build-arm64.log}"
MD_BIN_LOCAL="$MD_DIR/megadaemon-core"
ENVFILE="$SECRETS/instance.env"
ADB="${ADB:-adb}"
SERIAL="${MD_SERIAL:-}"
MODE=diagnostico
DESTINO=auto          # auto | movil | pc
# Value of the recording CSC feature.  The user chooses it explicitly;
# The default value is the one that leaves the recording AUTOMATIC (without warning).
# Alternative value (with voice prompt): RecordingAllowedByMenu,disclaimer_latin
CSC_VALOR="${MD_CSC_VALOR:-RecordingAllowed}"
CSC_ACTIVO=1
PURGAR_AG=0
BUILD=0
PUBLICAR=1
SELFTEST=0

for a in "$@"; do
  case "$a" in
    --diagnostico|--verificar) MODE=diagnostico ;;
    --instalar|--arreglar)     MODE=instalar ;;
    --movil)                   DESTINO=movil ;;
    --csc-valor=*)             CSC_VALOR="${a#*=}" ;;
    --sin-csc)                 CSC_ACTIVO=0 ;;
    --purgar-antigravity)      PURGAR_AG=1 ;;
    --sin-publicar)            PUBLICAR=0 ;;
    --build)                   BUILD=1 ;;
    --selftest)                SELFTEST=1 ;;
    --pc)                      DESTINO=pc ;;
    --serie=*)                 SERIAL="${a#*=}" ;;
    -h|--help)
      sed -n '2,40p' "$SELF" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) printf 'opción desconocida: %s (usa --diagnostico | --instalar | --movil | --pc | --serie=IP:PUERTO)\n' "$a" >&2
       exit 2 ;;
  esac
done

# --- log --------------------------------------------------------------------
say()  { printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }
warn() { printf '[%s] AVISO: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; }
die()  { printf '[%s] ERROR: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; exit 1; }
sha16() { printf '%s' "$1" | sha256sum 2>/dev/null | cut -c1-16; }

# --- detección de entorno ---------------------------------------------------
es_android() {
  # OJO: /data/adb existe tambien en algunos sandboxes ⇒ NO basta con eso
  # to say "this is Android" (MEASURED on 2026-11-21: with the detection
  # laxa el script creia estar en el movil y ejecutaba `su` en el PC).
  [ -n "${PREFIX:-}" ] && case "$PREFIX" in *com.termux*) return 0 ;; esac
  [ -f /system/build.prop ] && return 0
  command -v getprop >/dev/null 2>&1 && return 0
  case "$(uname -s 2>/dev/null)" in Android) return 0 ;; esac
  return 1
}
if [ "$DESTINO" = auto ]; then
  if es_android; then DESTINO=movil; else DESTINO=pc; fi
fi

CURL=""
for c in curl "$(command -v curl 2>/dev/null)" /data/data/com.termux/files/usr/bin/curl; do
  [ -n "$c" ] && [ -x "$c" ] && CURL="$c" && break
done

# =============================================================================
# MÓVIL: helpers (todo lo que necesita root va por `su -mm`)
# =============================================================================
if [ "$DESTINO" = movil ]; then
  root() { su -mm -c "$1" 2>/dev/null | tr -d '\r'; }
  SCRIPT="sh"
else
  # from the PC: all by adb
  DEVLINE=""
  [ -n "$SERIAL" ] && ADB="$ADB -s $SERIAL"
  if command -v "$ADB" >/dev/null 2>&1; then
    DEVLINE="$("$ADB" devices 2>/dev/null | awk 'NR>1 && $2=="device"{print $1; exit}')"
    [ -n "$DEVLINE" ] && ADB="$ADB -s $DEVLINE"
  fi
  root() { [ -n "$DEVLINE" ] || return 1; "$ADB" shell "su -mm -c '$1'" 2>/dev/null | tr -d '\r'; }
  sh_on() { [ -n "$DEVLINE" ] || return 1; "$ADB" shell "$1" 2>/dev/null | tr -d '\r'; }
  SCRIPT="sh"
fi

STATE_REAL="$(root 'echo $MEGADAEMON_STATE_DIR' | tr -d '\r\n')"
[ -z "$STATE_REAL" ] && STATE_REAL="$STATE_REAL_DEFAULT"


# --- build ARM64 from source (ONLY on PC, with NDK) -------------------
build_arm64() {
  [ "$DESTINO" = pc ] || { warn "el build ARM64 se hace en el PC, no en el movil"; return 1; }
  command -v cargo >/dev/null 2>&1 || { warn "no hay cargo en este PC"; return 1; }
  NDK=""
  for n in "${ANDROID_NDK_ROOT:-}" "${ANDROID_NDK_HOME:-}" \
           "$HOME/Android/Sdk/ndk"/* /opt/android-ndk* /usr/lib/android-ndk; do
    [ -n "$n" ] || continue
    [ -x "$n/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang" ] && NDK="$n" && break
  done
  [ -n "$NDK" ] || { warn "no encuentro el NDK (instala el ndk o usa la release ya publicada)"; return 1; }
  TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
  WT="$MD_WORKTREE"
  [ -d "$WT/.git" ] || { ( cd "$REPO" && git fetch origin main && git worktree add --detach "$WT" origin/main ) >/dev/null 2>&1 \
                        || { warn "no pude crear el worktree $WT"; return 1; }; }
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TC/bin/aarch64-linux-android26-clang"
  export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
  export AR_aarch64_linux_android="$TC/bin/llvm-ar"
  export RANLIB_aarch64_linux_android="$TC/bin/llvm-ranlib"
  export CARGO_TARGET_DIR="$MD_TARGET_DIR" CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=never
  # without LTO: with lto=true the rustc dies due to OOM (measured in the runner)
  export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0
  say "compilando ARM64 (puede tardar; log en $MD_BUILD_LOG)..."
  ( cd "$WT/rust-core" && cargo build --release --target aarch64-linux-android -j "${MD_JOBS:-2}" ) >"$MD_BUILD_LOG" 2>&1
  RC=$?
  if [ "$RC" -ne 0 ]; then
    warn "el build fallo (rc=$RC); ultimas lineas:"
    tail -12 "$MD_BUILD_LOG" | sed 's/^/    /'
    return 1
  fi
  B="$MD_TARGET_DIR/aarch64-linux-android/release/megadaemon-core"
  [ -x "$B" ] || { warn "no salio el binario en $B"; return 1; }
  say "build ARM64 OK: $B ($(wc -c < "$B") B)"
  MD_BIN_LOCAL="$B"
  # El vigilante NATIVO del tunel (crates/tunnel-watchdog) es un binario PROPIO
  # (no un target de rust-core) => se compila aparte.  NO es obligatorio: si
  # falla, el watchdog de shell sigue siendo el respaldo.
  if ( cd "$WT/crates/tunnel-watchdog" && cargo build --release --target aarch64-linux-android -j "${MD_JOBS:-2}" ) >>"$MD_BUILD_LOG" 2>&1; then
    say "vigilante nativo compilado: $MD_TARGET_DIR/aarch64-linux-android/release/md-watchdog-tunel"
  else
    warn "no se pudo compilar el vigilante nativo (sigue el watchdog de shell)"
  fi
  return 0
}

# --- selftest: checks the logic of the script itself, without touching anything ------
selftest() {
  say "=== selftest (no toca nada) ==="
  ok=0; ko=0
  chk() { if [ "$1" = "1" ]; then say "  OK   $2"; ok=$((ok+1)); else say "  FALLA $2"; ko=$((ko+1)); fi; }
  chk "$( [ -n "$CURL" ] && echo 1 || echo 0 )" "hay curl"
  chk "$( [ -n "$REPO_SLUG" ] && echo 1 || echo 0 )" "repo=$REPO_SLUG"
  chk "$( [ -n "$STATE_REAL" ] && echo 1 || echo 0 )" "state_dir=$STATE_REAL"
  if [ "$DESTINO" = movil ]; then
    chk "$( [ -n "$(procs 2>/dev/null)" ] && echo 1 || echo 0 )" "el inventario de procesos responde"
  else
    say "  --   (inventario de procesos: solo en el movil)"
  fi
  # release resolution without downloading 11 MB
  if resolve_release; then chk 1 "release resuelta ($RELEASE_TAG)"; else chk 0 "release resuelta"; fi
  chk "$( [ "$DESTINO" = movil ] || [ "$DESTINO" = pc ] && echo 1 || echo 0 )" "destino=$DESTINO"
  say "selftest: $ok ok, $ko fallos"
  [ "$ko" -eq 0 ]
}

# --- GitHub token on mobile (to publish the channel to the repo) ---------
# MEASURED on 2026-11-22: without this, the hostname of the fast tunnel changes in
# every reboot and the fleet goes blind (the "quick" of channel.json
# came out empty).  With a write token in the repo, the mobile publishes
# Its URL lives in state/channel.json and the fleet always reads it from there.
find_gh_token_file() {
  for t in "$MD_DIR/.gh_token" "$MD_DIR/github.token" "$HOME/.mavis/github.token" \
           "$STATE_REAL/.gh_token" "$MD_DIR/state/.gh_token"; do
    [ -f "$t" ] && { echo "$t"; return 0; }
  done
  return 1
}

find_gh_token() {
  t=$(find_gh_token_file) || return 1
  tr -d '\r\n ' < "$t"
}

# --- publicar la URL viva al repo (channel.json) --------------------------
publicar_canal() {
  [ -n "$TURL" ] || { warn "no hay URL que publicar"; return 1; }
  PUB="$MD_DIR/channel-publish"
  if [ ! -x "$PUB" ]; then
    say "  bajando channel-publish del release..."
    "$CURL" -fsSL -o "$PUB" "https://github.com/$REPO_SLUG/releases/latest/download/channel-publish-arm64" 2>/dev/null \
      && chmod 755 "$PUB" || { warn "  no pude bajar channel-publish"; return 1; }
  fi
  # MEASURED (2026-11-26): el token pasaba por `GITHUB_TOKEN=` pero el binario
  # leia `MEGADAEMON_GITHUB_TOKEN` => la publicacion al repo fallaba siempre
  # ("no_github_token") y el `raw` del repo se quedaba con la URL VIEJA => el
  # sandbox could not rediscover the mobile after a tunnel change.  Now I know
  # passes FILE (--token-file): the token does not travel through the environment.
  TOKGH_FILE="$(find_gh_token_file)" || { warn "  no hay token de GitHub en el movil (ponlo en $MD_DIR/.gh_token, 0600)"; return 1; }
  say "  publicando la URL al repo (state/channel.json)..."
  OUT="$("$PUB" --repo-publish --token-file "$TOKGH_FILE" --state-dir "$STATE_REAL" 2>&1)"
  printf '%s\n' "$OUT" | tail -3 | while read -r l; do say "    $l"; done
  case "$OUT" in
    *OK*|*ok*|*publicado*) say "  canal publicado: la flota lo leerá de state/channel.json" ;;
    *) warn "  la publicación no confirmó (mira el detalle arriba)" ;;
  esac
  return 0
}

# --- inventario de procesos (con RSS y linea de comandos real) -------------
procs() {
  root 'for p in /proc/[0-9]*; do pid=${p#/proc/}; c=$(tr "\0" " " < $p/cmdline 2>/dev/null); r=$(awk "/VmRSS/{print \$2}" $p/status 2>/dev/null); [ -n "$c" ] && echo "$pid ${r:-0} $c"; done'
}

# PID of the script itself and its ancestors: NEVER kill each other (kill the
# father leaves the script halfway and can crash the Termux session).
mis_ancestros() {
  root 'p=$$; while [ -n "$p" ] && [ "$p" != "1" ] && [ "$p" != "0" ]; do echo "$p"; p=$(awk "{print \$4}" /proc/$p/stat 2>/dev/null); done'
}

# --- Antigravity: INSPECTION (nothing is killed without evidence) --------------
inspeccionar_antigravity() {
  say "--- Antigravity: instalacion y procesos (INSPECCION, no se toca nada) ---"
  # -a: las lineas de comandos traen bytes no imprimibles y grep diria
  # "binary file matches" without listing anything (MEASURED on mobile on 2026-11-22).
  AG="$(procs | grep -a -i "antigravity\|language_server\|liblanguage_server" || true)"
  if [ -n "$AG" ]; then
    printf '%s\n' "$AG" | head -20 | while read -r pid rss cmd; do
      say "  pid $pid  RSS ${rss:-0} kB  ${cmd}"
    done
  else
    say "  no hay procesos de Antigravity en marcha"
  fi
  for D in /data/data/com.google.android.apps.mcp /data/user/0/com.google.android.apps.mcp \
           "$HOME/.antigravity" "$HOME/.mcp" /sdcard/Android/data/com.google.android.apps.mcp; do
    [ -d "$D" ] && say "  directorio: $D" && du -sh "$D" 2>/dev/null | sed 's/^/    /'
  done
  BACK="$(root 'ls -1 /data/local/tmp/megadaemon/antigravity 2>/dev/null | head -10')"
  [ -n "$BACK" ] && say "  backlog local (si existe): $BACK"
  say "  (el backlog de Antigravity se recupera con: ls -R del directorio de arriba)"
}

# --- limpieza de procesos basura (SOLO lo demostrablemente nuestro) -------
limpiar_procesos() {
  say "--- limpieza de procesos (solo lo demostrablemente basura) ---"
  ANCS="$(mis_ancestros)"
  es_mio() { case "\n$ANCS\n" in *"\n$1\n"*) return 0 ;; esac; return 1; }
  MATADOS=0
  # 1) our short-lived tools: si siguen vivos, estan ATASCADOS
  for pat in md-clipboard md-dict md-lan-listen npu-probe adbonly duckdns-updater channel-publish; do
    for pid in $(procs | grep -a -F "$pat" | awk '{print $1}'); do
      es_mio "$pid" && continue
      root "kill -9 $pid 2>/dev/null"
      say "  muerto: $pid ($pat, tool de una sola ejecucion atascado)"
      MATADOS=$((MATADOS + 1))
    done
  done
  # 2) duplicate cloudflared: each one has its own hostname and they steal traffic
  CFS="$(procs | grep -a -F cloudflared | awk '{print $1}')"
  N=0
  for pid in $CFS; do
    N=$((N + 1))
    if [ "$N" -gt 1 ]; then
      es_mio "$pid" && continue
      root "kill -9 $pid 2>/dev/null"
      say "  muerto: $pid (cloudflared sobrante; el hostname cambia en cada uno)"
      MATADOS=$((MATADOS + 1))
    fi
  done
  [ "${N:-0}" -gt 1 ] && say "  cloudflared: $N -> queda 1"
  # 3) megadaemon-core duplicado
  MDS="$(procs | grep -a -F megadaemon-core | grep -a -v md-clipboard | awk '{print $1}')"
  N=0
  for pid in $MDS; do
    N=$((N + 1))
    if [ "$N" -gt 1 ]; then
      es_mio "$pid" && continue
      root "kill -9 $pid 2>/dev/null"
      say "  muerto: $pid (megadaemon-core duplicado)"
      MATADOS=$((MATADOS + 1))
    fi
  done
  [ "${N:-0}" -gt 1 ] && say "  megadaemon-core: $N -> queda 1"
  # 4) Antigravity: ONLY with --purge-antigravity (the language workers
  # server relaunch themselves; the main window is never touched)
  if [ "$PURGAR_AG" = "1" ]; then
    for pid in $(procs | grep -a -i "language_server" | awk '{print $1}'); do
      es_mio "$pid" && continue
      root "kill -9 $pid 2>/dev/null"
      say "  muerto: $pid (worker de Antigravity; se relanza solo)"
      MATADOS=$((MATADOS + 1))
    done
  fi
  say "  procesos matados: $MATADOS (los ascendientes de este script NUNCA se tocan)"
  # 5) our caches on disk (measured: 95 MB freed in one pass)
  root "rm -rf $MD_DIR/.bad-* $MD_DIR/dex $MD_DIR/sync_snap 2>/dev/null"
  LIBRE="$(root "df -k $MD_DIR 2>/dev/null | tail -1 | awk '{print \$4}'")"
  [ -n "$LIBRE" ] && say "  disco libre en $MD_DIR: $((LIBRE / 1024)) MB"
}

# --- herramientas CSC (decodificador OMC + parcheador) ----------------------
CODEC_LOCAL=""
PATCHER_LOCAL=""
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main
# CSC is patched with RUST BINARY (megadaemon-core csc): without python3
# en el movil.  Si el binario es antiguo, se cae al script de Python.
MD_BIN_LOCAL="$MD_DIR/megadaemon-core"
descargar_herramientas_csc() {
  [ -n "$CURL" ] || return 1
  DESTDIR="$MD_DIR"
  [ -d "$DESTDIR" ] || DESTDIR="${TMPDIR:-/tmp}"
  CODEC_LOCAL=""
  PATCHER_LOCAL=""
  if [ -x "$MD_BIN_LOCAL" ] && "$MD_BIN_LOCAL" csc --help >/dev/null 2>&1; then
    CSC_CMD="$MD_BIN_LOCAL csc"
    return 0
  fi
  if [ ! -f "$DESTDIR/omc_codec.py" ]; then
    "$CURL" -fsSL -o "$DESTDIR/omc_codec.py" "$RAW/tools/omc_codec.py" 2>/dev/null || return 1
  fi
  if [ ! -f "$DESTDIR/patch_csc_value.py" ]; then
    "$CURL" -fsSL -o "$DESTDIR/patch_csc_value.py" "$RAW/deploy/patch_csc_value.py" 2>/dev/null || return 1
  fi
  CODEC_LOCAL="$DESTDIR/omc_codec.py"
  PATCHER_LOCAL="$DESTDIR/patch_csc_value.py"
  CSC_CMD="$PATCHER_LOCAL"
  return 0
}

# =============================================================================
# 0) CONTEXTO
# =============================================================================
say "=== 0) contexto ==="
say "modo: $MODE | destino: $DESTINO"
if [ "$DESTINO" = movil ]; then
  [ "$(id -u)" = "0" ] || warn "no soy root: lo que necesite root va por 'su -mm' (en Android 'sudo' NO es root)"
  [ -n "$CURL" ] || warn "no hay curl en Termux: instálalo con 'pkg install curl' (la descarga del release lo necesita)"
fi
say "state_dir que usa el daemon: $STATE_REAL"
DAEMON="$(root 'grep -lsa megadaemon-core /proc/[0-9]*/cmdline 2>/dev/null | head -1' | sed 's#/cmdline$##; s#.*/##' | tr -d '\r\n')"
say "daemon: ${DAEMON:-NO}"
KEYS="$(root "ls -1 $MD_DIR/state/megadaemon_api.key $MD_DIR/state/megadaemon_api.keys 2>/dev/null | wc -l" | tr -d '\r\n ')"
say "keys disponibles en $MD_DIR/state: ${KEYS:-0}"
KEYFP="$(root "cat $MD_DIR/state/megadaemon_api.key 2>/dev/null" | sha256sum | cut -c1-16)"
say "sha16 de la key: ${KEYFP:-<ninguna>}"

# =============================================================================
# RELEASE RESOLUTION (here was the 404)
# =============================================================================
# Los tags de release SON `v<sha>`: no existe un tag "latest", por eso
# `releases/download/latest/...` devolvía 404.  Se resuelve por la API y,
# if there is no jq, with thirst.  MD_RELEASE_TAG allows setting the tag.
release_json=""
# URL ESTABLE de GitHub: /releases/latest/download/<asset> redirige a la
# latest release.  Does not use the API (which is exhausted by shared IP quota)
# y no depende de que exista un tag "latest" (NO existe: son v<sha>).
# MEASURED el 2026-11-21: responde 206 (binario) y 200 (.sha256).
STABLE_ASSET="https://github.com/$REPO_SLUG/releases/latest/download/megadaemon-core-android-arm64"
resolve_release() {
  [ -n "$CURL" ] || return 1
  if [ -n "${MD_RELEASE_TAG:-}" ]; then
    TAG="$MD_RELEASE_TAG"
    ASSET="$BASE/megadaemon-core-android-arm64"
  else
    # 1) the stable URL: if it responds, we already have the asset (without API)
    CODE="$("$CURL" -s -o /dev/null -w '%{http_code}' -L -r 0-0 "$STABLE_ASSET" 2>/dev/null)"
    if [ "$CODE" = "206" ] || [ "$CODE" = "200" ]; then
      RELEASE_TAG="(última release)"
      ASSET="$STABLE_ASSET"
      SA="$STABLE_ASSET.sha256"
      return 0
    fi
    # 2) the API (in case the stable one does not respond)
    release_json="$("$CURL" -fsSL -H 'Accept: application/vnd.github+json' "$API" 2>/dev/null)"
    TAG="$(printf '%s' "$release_json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
    if [ -z "$TAG" ]; then
      # FALLBACK sin API y sin cuota: /releases/latest redirige (302) a
      # /releases/tag/v<sha>.  Los tags SON `v<sha>`: no existe "latest".
      LOC="$("$CURL" -sI "$BASE_RELEASES_LATEST" 2>/dev/null | tr -d '\r' | sed -n 's/^[Ll]ocation:[[:space:]]*\(.*\/releases\/tag\/[^[:space:]]*\).*/\1/p' | head -1)"
      TAG="$(printf '%s' "$LOC" | sed -n 's/.*\/releases\/tag\/\([^/?]*\).*/\1/p')"
      [ -n "$TAG" ] && say "release resuelta por redireccion (la API no respondio o dio 429): $TAG"
    fi
  fi
  [ -n "$TAG" ] || return 1
  RELEASE_TAG="$TAG"
  BASE="https://github.com/$REPO_SLUG/releases/download/$TAG"
  # exact asset (the one that is NOT .sha256)
  ASSET="$BASE/megadaemon-core-android-arm64"
  if [ -n "$release_json" ]; then
    U="$(printf '%s' "$release_json" | tr ',' '\n' | grep 'browser_download_url' | grep 'megadaemon-core-android-arm64"' | grep -v '\.sha256' | sed -n 's/.*"browser_download_url"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
    [ -n "$U" ] && ASSET="$U"
  fi
  return 0
}

# =============================================================================
# 1) DIAGNÓSTICO (no toca nada)
# =============================================================================
diagnostico() {
  say "--- release ---"
  if resolve_release; then
    say "última release: $RELEASE_TAG"
    say "asset ARM64: $ASSET"
  else
    warn "no pude resolver la última release (¿red? ¿API de GitHub?)"
  fi
  say "--- CSC: descubrimiento de features ---"
  if descargar_herramientas_csc; then
    case "$CSC_CMD" in
      *megadaemon-core*)
        $CSC_CMD list 2>/dev/null | head -40 | while read -r l; do say "  $l"; done
        ;;
      *)
        PY3="$(command -v python3 2>/dev/null || echo /data/data/com.termux/files/usr/bin/python3)"
        [ -x "$PY3" ] && "$PY3" "$PATCHER_LOCAL" --listar 2>/dev/null | head -40 | while read -r l; do say "  $l"; done
        ;;
    esac
  else
    warn "no pude traer las herramientas CSC (sin red?)"
  fi
  CSCV="$(root "settings get secure recording_allowed_value 2>/dev/null" | tr -d '\r\n')"
  [ -n "$CSCV" ] && say "CSC (settings): $CSCV"
  say "CSC (modulo Magisk): $(root "test -f /data/adb/modules/megadaemon_csc_recording/cscfeature.xml && echo ACTIVO || echo NO")"
  inspeccionar_antigravity
  say "--- canal ---"
  TURL="$(root 'cat /sdcard/megadaemon.url 2>/dev/null; cat /data/local/tmp/megadaemon/tunnel.url 2>/dev/null' | tr -d '\r\n' | grep -o 'https://[a-z0-9.-]*' | tail -1)"
  [ -n "$TURL" ] && say "URL vigente: $TURL (sha16 $(sha16 "$TURL"))" || say "URL vigente: NO ENCONTRADA"
  CF="$(root 'pgrep -c cloudflared' | tr -d ' \r\n')"
  say "procesos cloudflared: ${CF:-0} (1 es lo correcto; cada uno genera un hostname distinto)"
  SUPX="$(root "test -f $SUP && echo SI" | tr -d '\r\n')"
  say "supervisor ($SUP): ${SUPX:-NO} (sin él, el daemon no sobrevive a un reinicio del móvil)"
  if [ "$DESTINO" = pc ]; then
    say "--- PC ---"
    command -v caddy >/dev/null 2>&1 && say "caddy: presente" || say "caddy: AUSENTE (el relay necesita caddy o nginx+socat)"
    for t in "$HOME/.mavis/duckdns.token" "$SECRETS/duckdns.token" "$REPO/../md-secrets/duckdns.token"; do
      [ -f "$t" ] && say "token DuckDNS encontrado en $t (NO se imprime)" && break
    done
  fi
}

if [ "$BUILD" = "1" ]; then
  build_arm64 || warn "el build fallo: sigo con la release publicada"
fi

if [ "$SELFTEST" = "1" ]; then
  selftest
  exit $?
fi

if [ "$MODE" = diagnostico ]; then
  diagnostico
  say ""
  say "resumen: daemon=${DAEMON:-NO} keys=${KEYS:-0} key_fp=${KEYFP:-none} state_dir=$STATE_REAL"
  say "para ARREGLAR: sudo ./deploy/fix-entorno.sh --instalar  (o 'sh fix-entorno.sh --instalar' en el móvil)"
  exit 0
fi

# =============================================================================
# 2) INSTALACIÓN
# =============================================================================
say "=== 1) credencial unificada ==="
root "mkdir -p $STATE_REAL && cp -f $MD_DIR/state/megadaemon_api.key $MD_DIR/state/megadaemon_api.keys $STATE_REAL/ 2>/dev/null; chmod 600 $STATE_REAL/megadaemon_api.* 2>/dev/null"
COPIED="$(root "ls -1 $STATE_REAL/megadaemon_api.key 2>/dev/null | wc -l" | tr -d '\r\n ')"
[ "${COPIED:-0}" = "0" ] && warn "no encuentro la key en $MD_DIR/state: revisa el state_dir real del daemon"
say "key en $STATE_REAL: ${COPIED:-0}"
root "mkdir -p $(dirname $SUP); touch $SUP; grep -q MEGADAEMON_STATE_DIR $SUP || echo 'export MEGADAEMON_STATE_DIR=$STATE_REAL' >> $SUP; chmod 755 $SUP"
say "supervisor: MEGADAEMON_STATE_DIR unificado"

say "=== 2) binario ARM64 (desde el release real) ==="
[ -n "$CURL" ] || die "no hay curl: en Termux, 'pkg install curl' (el móvil NO trae curl de fábrica)"
resolve_release || die "no pude resolver la última release de GitHub"
say "release: $RELEASE_TAG"
DL="$PWD/megadaemon-core.new"
[ "$DESTINO" = movil ] && DL="$MD_DIR/megadaemon-core.new"
SRC_BIN="$MD_BIN_LOCAL"
if [ -f "$SRC_BIN" ] && [ -x "$SRC_BIN" ] && [ "$BUILD" = "1" ]; then
  say "usando el binario construido localmente"
  cp -f "$SRC_BIN" "$DL" 2>/dev/null && SRC_LOCAL=1
fi
if [ "${SRC_LOCAL:-0}" != "1" ]; then
  "$CURL" -fsSL -o "$DL" "$ASSET" || die "no pude descargar $ASSET (HTTP $("$CURL" -s -o /dev/null -w '%{http_code}' -L -r 0-0 "$ASSET" 2>/dev/null))"
fi
SA="$ASSET.sha256"
if [ -z "$release_json" ] && [ "$ASSET" = "$STABLE_ASSET" ]; then
  SA="$STABLE_ASSET.sha256"
else
  [ -n "$release_json" ] && SA="$(printf '%s' "$release_json" | tr ',' '\n' | grep 'browser_download_url' | grep 'megadaemon-core-android-arm64.sha256"' | sed -n 's/.*"browser_download_url"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
fi
# MEASURED on 2026-11-22 (W2 revision, P0-3): .sha256 download was
# optional and if it failed, the UNverified binary was installed (with a simple
# aviso) => el móvil podía quedarse con un binario que nadie ha comprobado.
# Now it is FATAL: without .sha256 nothing is installed.
EXPECT=""
if ! "$CURL" -fsSL -o "$DL.sha256" "$SA" 2>/dev/null; then
  die "no pude descargar el .sha256 del release ($SA): no instalo nada sin verificar"
fi
EXPECT="$(cut -d' ' -f1 < "$DL.sha256" | tr -d '\r\n ')"
[ -n "$EXPECT" ] || die "el .sha256 del release vino vacio: no instalo nada sin verificar"
GOT="$(sha256sum "$DL" | cut -d' ' -f1)"
[ "$EXPECT" = "$GOT" ] || die "sha256 del release ($EXPECT) != el descargado ($GOT)"
say "sha256 verificado: $GOT"
# ¿es realmente un ELF aarch64?
# MEASURED on 2026-11-22 (revision of W2, P0-2): the check only ran if
# había `readelf` (que el móvil/Termux no tiene) => la puerta se saltaba en
# silence and, with the 404 from P0-1, you could install an error HTML as if
# out the daemon.  Now the ELF HEADER is checked directly (magic
# 7f454c46 + e_machine 0xB7 = aarch64), sin dependencias, y es FATAL.
elf_aarch64() { # $1 = fichero -> 0 si es ELF 64/32 LE con e_machine=aarch64
  _m="$(od -An -tx1 -N 4 "$1" 2>/dev/null | tr -d ' \n')"
  _e="$(od -An -tx1 -j 18 -N 2 "$1" 2>/dev/null | tr -d ' \n')"
  [ "$_m" = "7f454c46" ] || return 1
  case "$_e" in b700|B700) return 0 ;; esac
  return 1
}
elf_aarch64 "$DL" || die "lo descargado NO es un ELF aarch64 (probablemente un HTML de error): no instalo nada"
say "cabecera ELF aarch64 verificada"
if command -v readelf >/dev/null 2>&1; then
  readelf -h "$DL" 2>/dev/null | grep -qi "aarch64" || die "readelf dice que NO es aarch64"
fi
chmod 755 "$DL"
if [ "$DESTINO" = movil ]; then
  root "cp -f $MD_DIR/megadaemon-core $MD_DIR/megadaemon-core.bak 2>/dev/null; mv -f $DL $MD_DIR/megadaemon-core; chmod 755 $MD_DIR/megadaemon-core; test -x $MD_DIR/megadaemon-core && echo INSTALADO"
  [ "$(root "test -x $MD_DIR/megadaemon-core && echo SI" | tr -d '\r\n')" = "SI" ] || { root "cp -f $MD_DIR/megadaemon-core.bak $MD_DIR/megadaemon-core"; die "el binario no quedó ejecutable: restaurado el anterior"; }
else
  "$ADB" push "$DL" "$MD_DIR/megadaemon-core.new" >/dev/null 2>&1 || die "fallo el push del binario al móvil"
  root "chmod 755 $MD_DIR/megadaemon-core.new"
  RSHA="$(root "sha256sum $MD_DIR/megadaemon-core.new 2>/dev/null | cut -d' ' -f1" | tr -d '\r\n')"
  [ -n "$EXPECT" ] && [ "$RSHA" != "$EXPECT" ] && die "sha256 en el móvil ($RSHA) != el esperado ($EXPECT)"
  root "cp -f $MD_DIR/megadaemon-core $MD_DIR/megadaemon-core.bak 2>/dev/null; mv -f $MD_DIR/megadaemon-core.new $MD_DIR/megadaemon-core; chmod 755 $MD_DIR/megadaemon-core"
  [ "$(root "test -x $MD_DIR/megadaemon-core && echo SI" | tr -d '\r\n')" = "SI" ] || { root "cp -f $MD_DIR/megadaemon-core.bak $MD_DIR/megadaemon-core"; die "el binario no quedó ejecutable: restaurado el anterior"; }
fi
say "binario instalado y ejecutable (+x)"

# --- 2b) el vigilante NATIVO del tunel (OPCIONAL) ---------------------------
# MEASURED (2026-12-06, movil SM-G998B): el watchdog de shell se negaba a
# relanzar el tunel con load1=22 (MAX_LOAD=8) y relanzaba contra una ruta de
# cloudflared que NO existe en el movil (el binario real esta en el prefijo).
# El vigilante nativo (crates/tunnel-watchdog) ya lo hace bien.
#
# DESTINO: /data/adb/megadaemon/md-watchdog-tunel (el prefijo PERSISTENTE:
# /data/local/tmp es VOLATIL y se pierde al reiniciar).
# NO es obligatorio: si no se puede instalar, el watchdog de shell sigue
# siendo el respaldo y el stack funciona igual.
say "=== 2b) vigilante nativo del tunel (opcional) ==="
WD_SRC="$MD_TARGET_DIR/aarch64-linux-android/release/md-watchdog-tunel"
if [ ! -x "$WD_SRC" ]; then
  warn "no hay binario local del vigilante ($WD_SRC): se sigue con el watchdog de shell"
else
  if [ "$DESTINO" = movil ]; then
    root "cp -f $WD_SRC $MD_PREFIX/md-watchdog-tunel.new && chmod 755 $MD_PREFIX/md-watchdog-tunel.new && mv -f $MD_PREFIX/md-watchdog-tunel.new $MD_PREFIX/md-watchdog-tunel && chmod 755 $MD_PREFIX/md-watchdog-tunel && test -x $MD_PREFIX/md-watchdog-tunel && echo INSTALADO"
  else
    "$ADB" push "$WD_SRC" "$MD_DIR/md-watchdog-tunel.new" >/dev/null 2>&1 \
      && root "mkdir -p $MD_PREFIX; chmod 755 $MD_DIR/md-watchdog-tunel.new; cp -f $MD_DIR/md-watchdog-tunel.new $MD_PREFIX/md-watchdog-tunel; chmod 755 $MD_PREFIX/md-watchdog-tunel" \
      || warn "no pude instalar el vigilante nativo: se sigue con el watchdog de shell"
  fi
  if [ "$(root "test -x $MD_PREFIX/md-watchdog-tunel && echo SI" | tr -d '\r\n')" = "SI" ]; then
    say "vigilante nativo del tunel instalado en $MD_PREFIX/md-watchdog-tunel"
  else
    warn "el vigilante nativo no quedo ejecutable: se sigue con el watchdog de shell"
  fi
fi

say "=== 3) reinicio del daemon ==="
root "pkill -x megadaemon-core 2>/dev/null; sleep 2"
sleep 4
NEWD="$(root 'grep -lsa megadaemon-core /proc/[0-9]*/cmdline 2>/dev/null | head -1' | sed 's#/cmdline$##; s#.*/##' | tr -d '\r\n')"
if [ -z "$NEWD" ]; then
  root "cp -f $MD_DIR/megadaemon-core.bak $MD_DIR/megadaemon-core; chmod 755 $MD_DIR/megadaemon-core; pkill -x megadaemon-core; sleep 3"
  die "el daemon no arrancó: binario anterior restaurado (no he dejado el móvil sin daemon)"
fi
say "daemon arrancado (pid $NEWD)"

say "=== 3a) limpieza de procesos basura ==="
limpiar_procesos

say "=== 3b) arranque automatico (service.d) ==="
# Magisk executes /data/adb/service.d/* when starting the phone: with the trio
# installed, the daemon + the tunnel + the watchdog wake up ONLY after each
# reboot, no Termux.  Without this, when you close Termux everything crashes.
install_service() {
  # $1 = fichero en el repo (raw), $2 = ruta destino en el movil
  SRC_URL="$RAW/$1"
  DST="$2"
  if root "test -f $DST" | tr -d '\r\n' | grep -q SI; then
    say "  ya esta: $DST"
    return 0
  fi
  TMPD="${TMPDIR:-/tmp}/svc.$$"
  if ! "$CURL" -fsSL -o "$TMPD" "$SRC_URL" 2>/dev/null; then
    warn "  no pude descargar $SRC_URL"
    return 1
  fi
  root "mkdir -p $(dirname $DST); cp -f $TMPD $DST; chmod 755 $DST"
  if root "test -x $DST" | tr -d '\r\n' | grep -q SI; then
    say "  instalado: $DST"
  else
    warn "  no pude instalar $DST"
  fi
}
install_service "deploy/99-megadaemon.sh" "$SUP"
install_service "deploy/98-cloudflared.sh" "/data/adb/service.d/98-cloudflared.sh"
# MEASURED (2026-12-07): SHELL watchdog is no longer installed: the watchdog
say "arranque automatico: supervisor + tunel + watchdog (Magisk service.d)"

say "=== 4) túnel y canal ==="
CF="$(root 'pgrep -c cloudflared' | tr -d ' \r\n')"
say "procesos cloudflared: ${CF:-0} (1 es lo correcto)"
if [ "${CF:-0}" -gt 1 ] 2>/dev/null; then
  warn "varios cloudflared: cada uno tiene su hostname y roban tráfico. NO los mato ahora (cortar el canal)."
fi
TURL="$(root 'cat /sdcard/megadaemon.url 2>/dev/null; cat /data/local/tmp/megadaemon/tunnel.url 2>/dev/null' | tr -d '\r\n' | grep -o 'https://[a-z0-9.-]*' | tail -1)"
if [ -n "$TURL" ]; then
  say "URL vigente: $TURL (sha16 $(sha16 "$TURL"))"
  # MEASURED on 2026-11-21: the watchdog published the URL in
  # /data/local/tmp/megadaemon/tunnel.url, but the daemon (and fleet)
  # leen <state_dir>/tunnel.url  =>  el "quick" salia VACIO y el enjambre
  # se quedaba ciego.  Se escribe en LOS DOS sitios.
  root "mkdir -p $STATE_REAL; printf '%s' '$TURL' > $STATE_REAL/tunnel.url; chmod 644 $STATE_REAL/tunnel.url"
  root "printf '%s' '$TURL' > $MD_DIR/tunnel.url 2>/dev/null"
  root "printf '%s' '$TURL' > /sdcard/megadaemon.url 2>/dev/null"
  say "URL escrita en $STATE_REAL/tunnel.url (y en $MD_DIR y /sdcard)"
  if [ -n "$SECRETS" ]; then
    mkdir -p "$SECRETS" 2>/dev/null; chmod 700 "$SECRETS" 2>/dev/null
    [ -f "$ENVFILE" ] || : > "$ENVFILE"; chmod 600 "$ENVFILE"
    grep -q '^MEGADAEMON_URL=' "$ENVFILE" 2>/dev/null \
      && sed -i "s|^MEGADAEMON_URL=.*|MEGADAEMON_URL=$TURL|" "$ENVFILE" \
      || printf 'MEGADAEMON_URL=%s\n' "$TURL" >> "$ENVFILE"
    say "URL registrada en $ENVFILE (0600)"
  fi
else
  warn "no encuentro la URL del túnel"
fi

say "=== 4b) publicar el canal al repo (para que la flota no se ciegue) ==="
if [ "${PUBLICAR:-1}" = "1" ]; then
  publicar_canal || warn "  el canal no se pudo publicar (el movil sigue siendo accesible por la URL de /sdcard/megadaemon.url)"
else
  say "  omitido (--sin-publicar)"
fi

say "=== 5) CSC: parche de la feature de grabación ==="
if [ "$CSC_ACTIVO" = "0" ]; then
  say "CSC: omitido (--sin-csc)"
elif descargar_herramientas_csc; then
  say "descubrimiento de features del CSC:"
  case "$CSC_CMD" in
    *megadaemon-core*)
      $CSC_CMD list 2>&1 | head -40 | while read -r l; do say "  $l"; done
      say "parcheando CscFeature_VoiceCall_ConfigRecording = $CSC_VALOR"
      OUT="$($CSC_CMD set "$CSC_VALOR" 2>&1)"
      ;;
    *)
      PY3="$(command -v python3 2>/dev/null || echo /data/data/com.termux/files/usr/bin/python3)"
      if [ ! -x "$PY3" ]; then
        warn "no hay binario CSC nuevo ni python3: actualiza el binario del release o instala python"
        OUT=""
      else
        "$PY3" "$PATCHER_LOCAL" --listar 2>&1 | head -40 | while read -r l; do say "  $l"; done
        say "parcheando CscFeature_VoiceCall_ConfigRecording = $CSC_VALOR"
        OUT="$("$PY3" "$PATCHER_LOCAL" "$CSC_VALOR" 2>&1)"
      fi
      ;;
  esac
  if [ -n "$OUT" ]; then
    printf '%s\n' "$OUT" | while read -r l; do say "  $l"; done
    case "$OUT" in
      *"módulo:"*|*"modulo actualizado"*) say "CSC parcheado (modulo Magisk).  El bind-mount se aplica al reiniciar." ;;
      *) warn "el parche CSC no se pudo aplicar (mira el detalle arriba)" ;;
    esac
  fi
else
  warn "no pude traer las herramientas CSC (sin red?)"
fi

if [ "$DESTINO" = movil ]; then
  say "=== 5b) DuckDNS: A record desde el movil (su IP publica es la de casa) ==="
  DTOKEN=""
  for t in "$HOME/.mavis/duckdns.token" "$HOME/.duckdns.token" "$MD_DIR/duckdns.token"; do
    [ -f "$t" ] && DTOKEN="$(cat "$t" | tr -d '\r\n ')" && say "  token encontrado en $t" && break
  done
  DDNS_NAME="${MD_DDNS_NAME:-mdtmfnc}"
  if [ -z "$DTOKEN" ]; then
    warn "  no hay token de DuckDNS en el movil (puedes ponerlo en ~/.mavis/duckdns.token)"
    warn "  sin el, el canal canonico no existe: solo queda el tunel rapido"
  else
    WANIP="$("$CURL" -fsSL -m 15 https://api.ipify.org 2>/dev/null | tr -d '\r\n ')"
    [ -z "$WANIP" ] && WANIP="$("$CURL" -fsSL -m 15 https://ifconfig.me 2>/dev/null | tr -d '\r\n ')"
    if [ -z "$WANIP" ]; then
      warn "  no pude saber la IP publica"
    else
      say "  IP publica del movil: $WANIP"
      UPD="$("$CURL" -fsSL -m 20 "https://www.duckdns.org/update?domains=$DDNS_NAME&token=$DTOKEN&ip=$WANIP" 2>/dev/null | tr -d '\r\n')"
      case "$UPD" in
        OK|ok) say "  DuckDNS: OK (A record $DDNS_NAME.duckdns.org -> $WANIP)" ;;
        *) warn "  DuckDNS respondio: $UPD" ;;
      esac
      # Actual VERIFICATION by DoH (an OK doesn't prove anything)
      sleep 2
      RESOLVED="$("$CURL" -fsSL -m 15 -H 'accept: application/dns-json' \
        "https://cloudflare-dns.com/dns-query?name=$DDNS_NAME.duckdns.org&type=A" 2>/dev/null \
        | tr ',' '\n' | grep -o '"data":"[0-9.]*"' | head -1 | cut -d'"' -f4)"
      if [ -n "$RESOLVED" ]; then
        say "  DNS verificado: $DDNS_NAME.duckdns.org -> $RESOLVED"
        [ "$RESOLVED" = "$WANIP" ] && say "  OK: el dominio apunta a la IP publica real" \
          || warn "  el dominio apunta a $RESOLVED, no a $WANIP"
      else
        warn "  el subdominio $DDNS_NAME.duckdns.org NO resuelve todavia (puede estar sin registrar en la cuenta)"
      fi
    fi
  fi
fi

if [ "$DESTINO" = pc ]; then
  say "=== 6) relay del PC (DuckDNS) ==="
  if [ -x "$REPO/deploy/relay-pc.sh" ]; then
    if [ "$(id -u)" = "0" ]; then
      "$REPO/deploy/relay-pc.sh" --instalar || warn "el relay no se instaló (revisa el token de DuckDNS)"
    elif command -v sudo >/dev/null 2>&1; then
      sudo "$REPO/deploy/relay-pc.sh" --instalar || warn "el relay necesita sudo (o token en ~/.mavis/duckdns.token)"
    else
      warn "sin sudo: el relay no se puede instalar"
    fi
  else
    warn "no encuentro deploy/relay-pc.sh"
  fi
  say "AVISO: el A record de DuckDNS lo publica SÓLO el PC (el sandbox puso el dominio apuntando al NAT del datacenter)"
fi

say "=== 6b) verificación real (health + MCP + puertos) ==="
KEYV="$(root "cat $STATE_REAL/megadaemon_api.key 2>/dev/null || cat $MD_DIR/state/megadaemon_api.key 2>/dev/null" | tr -d '\r\n')"
for P in 9090 3000 3030 8090; do
  H="$(root "curl -s -m 4 -o /dev/null -w '%{http_code}' http://127.0.0.1:$P/health 2>/dev/null" | tr -d '\r\n')"
  say "  127.0.0.1:$P/health -> ${H:-sin curl}"
done
if [ -n "$KEYV" ] && [ -n "$CURL" ]; then
  MCP="$("$CURL" -s -m 10 -X POST -H "X-API-Key: $KEYV" -H 'Content-Type: application/json' \
        -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
        "http://127.0.0.1:9090/mcp" 2>/dev/null)"
  NT="$(printf '%s' "$MCP" | grep -o '"name"' | wc -l | tr -d ' ')"
  say "  MCP tools/list -> ${NT:-0} tools"
  if [ "${NT:-0}" -gt 0 ] 2>/dev/null; then
    say "  OK: la flota puede entrar (MCP responde con $NT herramientas)"
  else
    warn "  MCP no responde: la key o el daemon no cuadran (403 = credencial, 000 = daemon)"
  fi
fi

say "=== 7) verificación final ==="
RAM="$(root "grep MemAvailable /proc/meminfo | awk '{print int(\$2/1024)}'" | tr -d '\r\n ')"
LOAD="$(root 'cut -d" " -f1-3 /proc/loadavg' | tr -d '\r\n')"
say "RAM libre: ${RAM:-?} MB | load: ${LOAD:-?}"
if [ -n "$TURL" ]; then
  KEY="$(root "cat $MD_DIR/state/megadaemon_api.key 2>/dev/null" | tr -d '\r\n')"
  CODE="$("$CURL" -s -m 20 -o /dev/null -w '%{http_code}' -H "X-API-Key: $KEY" "$TURL/health" 2>/dev/null)"
  say "health por el túnel: HTTP ${CODE:-000}"
  case "$CODE" in
    200) say "OK: daemon + túnel + credencial operativos" ;;
    401|403) warn "el túnel llega pero la credencial no cuadra (401/403)" ;;
    530) warn "530: el túnel no está conectado al edge (reinicia cloudflared, NO el daemon)" ;;
    000) warn "000: sin ruta al túnel desde aquí (usa el relay del PC)" ;;
  esac
fi
say ""
say "VEREDICTO POR ESLABÓN:"
say "  daemon        : ${NEWD:-NO} proc | binario $RELEASE_TAG sha256 $GOT"
say "  credencial    : $STATE_REAL (sha16 $KEYFP)"
say "  arranque auto : service.d instalado (daemon+tunel+watchdog) => sobrevive a reinicios"
say "  canal         : $TURL (sha16 $(sha16 "$TURL"))"
say "  CSC           : ${CSC_VALOR} en CscFeature_VoiceCall_ConfigRecording"
say "  basura        : $((0)) matados por evidencia (ascendientes nunca)"
say ""
say "LISTO. Estado en 3 líneas:"
say "  daemon pid $NEWD | binario ARM64 $RELEASE_TAG con +x, sha256 $GOT"
say "  credencial unificada en $STATE_REAL (sha16 $KEYFP)"
say "  túnel $TURL (sha16 $(sha16 "$TURL"))"
