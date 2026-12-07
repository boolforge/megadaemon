#!/usr/bin/env bash
# =============================================================================
# test-oneliner.sh — MOBILE INSTALLER BANK (the one-liner)
#
# WHY THIS BANK EXISTS
# ------------------------
# El instalador real (`deploy/megadaemon-oneliner.sh`) NO se puede probar en
# the real mobile: each real execution takes minutes, consumes data and, when
# fails, leaves the phone halfway.  But the installer is THE GATEWAY
# from the user (a line pasted in Termux) ⇒ your mistake is a mistake
# public.  The 4 bugs seen in the SM-G998B (MEASURED 2026-11-27) only
# They appeared on the mobile.
#
# CÓMO ESTE BANCO ES DIFERENTE (v2, 2026-11-27)
# ---------------------------------------------
# La v1 (10 escenarios) era un guiso: un único laboratorio, el `curl` de
# mentira en el PATH, y `grep` sobre el fuente del instalador para "probar"
# things that can only be tested by running it.  That lets real bugs through.
#
# La v2:
#   * AISLA cada escenario: laboratorio NUEVO (prefijo, estado, service.d,
# fakes, logs) ⇒ one scenario cannot contaminate another.
# * RESTRICT the PATH to a "toolbox" ⇒ the bench is AIRTIGHT
# (never touches the real network) and plays the Android shell, which has no
#     curl, ni wget, ni sha256sum, ni ps, ni pgrep.
#   * SIMULA /proc: el banco controla cuántos "daemons", "supervisores",
# "watchdogs" and "cloudflared" there are ⇒ you can try the diagnosis,
# rollback and cleaning duplicates without waiting for anything to start.
# * SIMULATE the network: each release URL can be failed separately
#     (estable, manifiesto, API, .sha256) ⇒ se prueban las TRES capas de
# resolution of release and download backoff.
# * Isolate the failure: a scenario that cannot be done in this environment
# (no root, no compiler) is OMITTED with an explicit reason; NEVER know
# mark as "OK" so that the bank remains green.
#
# USO
# ---
# bash tools/test-oneliner.sh # entire bank
#   bash tools/test-oneliner.sh --fichero=tools/test-oneliner-casos-b.sh
#   bash tools/test-oneliner.sh --solo='caso_base_*'
#   bash tools/test-oneliner.sh --listar
#   MD_PAR=8 bash tools/test-oneliner.sh         # más paralelismo
#
# HOW TO WRITE A SCENARIO (see tools/test-oneliner-cases-*.sh)
# ---------------------------------------------------------------
#   caso_mi_escenario() {
#     NET=down          # knob: se fija ANTES de preparar_lab
# prepare_lab # (re)create the lab with the current knobs
#     correr_instalador --instalar --sin-telemetria
#     comprobar "aborta sin red" [ "$CODIGO" != "0" ]
# message_output "explains no network" "release could not be resolved"
#   }
#
# Los knobs disponibles están documentados en `preparar_lab`.
# =============================================================================
set -u

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
BASE="${MD_LAB_BASE:-/tmp/md-lab}"
PAR="${MD_PAR:-4}"

# --- opciones ---------------------------------------------------------------
FICHEROS=()
SOLO=""
LISTAR=0
for a in "$@"; do
  case "$a" in
    --fichero=*) FICHEROS+=("${a#*=}") ;;
    --solo=*)    SOLO="${a#*=}" ;;
    --par=*)     PAR="${a#*=}" ;;
    --listar)    LISTAR=1 ;;
    -h|--help)   sed -n '2,60p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) printf 'opción desconocida: %s\n' "$a" >&2; exit 2 ;;
  esac
done
case "$PAR" in ''|*[!0-9]*) PAR=4 ;; esac
[ "$PAR" -lt 1 ] && PAR=1
[ "$PAR" -gt 16 ] && PAR=16

# --- bank needs root for escalation scenarios -----------------
# MEASURED (2026-11-27): sin esto el job `sintaxis` del CI salía rojo entero
# (23 failures) because the installer died with "I need root".
if [ "$(id -u)" != "0" ] && command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
  exec sudo -n -E bash "$0" "$@"
fi

# ---Verboso helpers ---------------------------------------------------------
say()  { printf '\n== %s ==\n' "$*"; }
ok()   { printf '  OK    %s\n' "$*"; }
mal()  { printf '  FALLO %s\n' "$*"; printf '%s\n' "$*" >> "$L/fallos.txt"; }
omitir(){ printf '  OMIT  %s\n' "$*"; printf '%s\n' "$*" >> "$L/omites.txt"; }

# =============================================================================
# THE KNOBS (what each scenario can falsify about the real environment)
# =============================================================================
# NET        ok | down | 404 | sin-manifiesto | solo-api | sin-sha
# BUNDLE     ok | corrupto | vacio | sin-binario | sin-mddoctor | sin-stack |
#            no-ejecutable
# SHA        ok | distinto | ausente | vacio | con-ruta
# DL         curl | wget | ninguno        (qué downloader encuentra)
# SIN_SHA256SUM 1 = la caja de herramientas NO trae sha256sum
# PREFIX_0700 1 = the prefix is ​​root with 0700 (must be scaled)
# TUNEL      ok | caido | sin-url
# HEALTH     ok | ko
# ESPACIO_MB número = MB libres que ve `df` (0 = disco lleno)
# SIN_CURL 1 = there is no curl in the box (nor in the PATH)
# DAEMONS    número = cuántos daemons "viven"
# SUPERVISORS/WATCHDOGS/CLOUDFLARED/KEEPERS = cuántos viven de cada clase
# SIN_MDOCTOR 1 = the bundle DOES NOT include the forensic core
# R_BROKEN 1 = the CHAIN ​​execution mechanism is BROKEN (as in
#            movil): `r` falla siempre => el instalador tiene que instalar
# the same by DIRECT route.
# ROMPER_SH   1 = el `sh -c` esta ROTO (como en el movil el 2026-11-29).
# ROMPER_SH_FORMA 1 = el `sh -c` solo soporta la forma "orden && cat" (la de
#            la sonda VIEJA): la de una sola orden (la que usa `r`) falla.
# ROMPER_SU_FORMA 1 = la escalada (`su`) solo soporta esa misma forma.
knobs_reset() {
  NET=ok; BUNDLE=ok; SHA=ok; DL=curl; SIN_SHA256SUM=0; PREFIX_0700=0
  TUNEL=ok; HEALTH=ok; ESPACIO_MB=999999; SIN_CURL=0; SIN_MDOCTOR=0
  # R_ROTO / BREAKE_SH: break the CHAIN ​​execution mechanism (MEASURED
  # 2026-11-29/30 en el movil: ni `sh -c` ni `eval` funcionaban ahi, pero la
  # orden DIRECTA si => el instalador tiene que funcionar por la directa).
  #   R_ROTO=1     => `r` falla siempre (MD_R_ROTO=1 en el instalador)
  #   ROMPER_SH=1  => el `sh -c` del PATH esta roto (un `sh` de mentira)
  R_ROTO=0; ROMPER_SH=0; ROMPER_SH_FORMA=0; ROMPER_SU_FORMA=0
  # TERMUX=1 simula el movil (Termux): /data/data/com.termux y uname -o.
  TERMUX=0
  # RELOJ_VIRTUAL=1: el `sleep` es instantaneo y el `date +%s` avanza 6 s por
  # llamada => se puede MEDIR el presupuesto de espera del instalador sin
  # really wait (and compare --timeout=30 with the default).
  RELOJ_VIRTUAL=0
  # /proc SYNTHETIC: the start of the process (starttime) and the exe.  Without this
  # The check "the binary in service is the new one" depends on a
  # proceso REAL => no es igual entre runners (MEASURED 2026-11-27: en el CI
  # el `sleep` del runner es el binario MULTICALL de coreutils y el
  # scenario failed; locally it happened).  With this, DETERMINIST.
  MD_STARTTIME=100
  MD_EXE=""
  # By default the mobile is EMPTY (clean installation): nothing running.
  # Scenarios that require "a daemon/supervisor/watchdog is already alive"
  # lo piden con DAEMONS=1 / SUPERVISORS=1 / WATCHDOGS=1.
  DAEMONS=0; SUPERVISORS=0; WATCHDOGS=0; CLOUDFLARED=0; KEEPERS=0
  USUARIO_DISPONIBLE=0
}

# =============================================================================
# PREPARAR EL LABORATORIO
# =============================================================================
# All there is here is the "fake world" of mobile:
#   $L   raíz del laboratorio (nueva en cada escenario)
#   $PRE prefijo del daemon        $ST  directorio de estado
#   $SB  fakes (curl, wget, cloudflared, el daemon)   $TBR caja de herramientas
#   $SVC service.d de Magisk        $HOME home falso    $TMPDIR temporal falso
#   $LOG registro de invocaciones de los fakes        $OUT salida del instalador
preparar_lab() {
  local real_grep real_sha real_cat
  real_grep="$(command -v grep || true)"
  real_sha="$(command -v sha256sum || true)"
  real_cat="$(command -v cat || true)"

  rm -rf "$PRE" "$SB" "$TBR" "$SVC" "$L/termux" "$L/proc" "$L/tmp" "$L/bundle" 2>/dev/null
  mkdir -p "$PRE" "$ST" "$SB" "$TBR" "$SVC" "$L/termux" "$L/proc" "$L/tmp" "$HOME" "$TMPDIR"
  : > "$LOG"
  : > "${MD_KILLS:-$L/kills.log}"

  # --- el daemon de mentira -------------------------------------------------
  cat > "$SB/megadaemon-core" <<EOF
#!/bin/sh
# Fake from megadaemon-core - Implements the REAL CLI used by the installer.
# The environment is ONLY registered at daemon launch (cockpit): if
# recorded in every call, the assertion "the daemon was launched with its environment"
# I wouldn't test anything (the installer exports those variables for everything).
{
  echo "--- invocacion: \$*"
  if [ "\$1" = "cockpit" ]; then
    echo "    MEGADAEMON_STATE_DIR=\${MEGADAEMON_STATE_DIR:-<vacio>}"
    echo "    MEGADAEMON_PREFIX=\${MEGADAEMON_PREFIX:-<vacio>}"
    echo "    MEGADAEMON_BIN=\${MEGADAEMON_BIN:-<vacio>}"
  fi
  # MEASURED (2026-11-28, movil): el daemon vive en /data/adb (0700 de root)
  # => si el instalador lo llama SIN root sale "Permission denied" y no se
  # publish anything.  The bank writes down the uid of each invocation so that it can
  # check that the telemetry is published AS ROOT.
  echo "    uid=\$(id -u 2>/dev/null || echo '?')"
} >> "\${MD_LOG:-/dev/null}"
case "\$1" in
  telemetria)
    case "\$2" in
      sonda)
        case "\$3" in
          https://*)
            if [ "\${MD_HEALTH:-ok}" = "ok" ]; then
              echo '{"ok":true,"codigo":401}'; exit 0
            fi
            echo '{"ok":false,"codigo":0}'; exit 1 ;;
          *) echo '{"ok":false}'; exit 1 ;;
        esac ;;
      listo)
        if [ -f "\${MEGADAEMON_STATE_DIR:-/nonexistent}/tunnel.url" ]; then
          echo '{"listo":true}'; exit 0
        fi
        echo '{"listo":false}'; exit 1 ;;
      *) echo '{"ok":true}'; exit 0 ;;
    esac ;;
  channel)    echo '{"ok":true,"quick":"https://falso.trycloudflare.com"}'; exit 0 ;;
  diagnostico)
    # MEASURED (2026-11-28): el fake devolvia solo "ok":true => las
    # installer checks that read the actual JSON (monitors,
    # ports, stack) ALWAYS came out "without data" and the bank did not
    # exercised  Now return the REAL FORM (diagnosis.rs: collect()).
    # ⚠️ Sin backticks y sin $( ): este heredoc NO va entre comillas => aqui
    # A backtick would be a command substitution and the bank would execute it.
    _nsup=0
    if [ -f "\$LAB_PROC/99-megadaemon.sh.pids" ]; then
      while read -r _line; do
        [ -n "\$_line" ] && _nsup=\$((_nsup + 1))
      done < "\$LAB_PROC/99-megadaemon.sh.pids"
    fi
    # MEASURED (2026-11-30, movil): el diagnostico real pesa ~61 KB y el ARG_MAX
    # de ese movil es ~64 KB => pasarlo por argv a `printf` daba E2BIG.
    # With MD_DIAG_LARGE=1 the laboratory returns one of ~192 KB (above
    # of the maximum of an argument, 128 KB) to verify that the installer
    # handles WITHOUT passing it through argv.
    if [ -n "\${MD_DIAG_GRANDE:-}" ]; then
      _relleno=""
      i=0
      while [ \$i -lt 3000 ]; do
        _relleno="\${_relleno}0123456789012345678901234567890123456789012345678901234567890123"
        i=\$((i+1))
      done
      echo "{\"ok\":true,\"supervisores\":\$_nsup,\"puertos\":{\"8080\":true,\"9090\":true,\"2235\":false},\"stack\":{\"total\":4,\"correctos\":4,\"desfasados\":0},\"relleno\":\"\$_relleno\"}"
      exit 0
    fi
    echo "{\"ok\":true,\"supervisores\":\$_nsup,\"puertos\":{\"8080\":true,\"9090\":true,\"2235\":false},\"stack\":{\"total\":4,\"correctos\":4,\"desfasados\":0}}"
    exit 0 ;;
  update)     echo '{"ok":true,"estado":"actual"}'; exit 0 ;;
  probe)      exit 0 ;;
  hash)
    shift
    if [ -n "\${REAL_SHA:-}" ] && [ -x "\${REAL_SHA}" ]; then
      "\${REAL_SHA}" "\$1" 2>/dev/null
    fi
    exit 0 ;;
  cockpit)    echo "daemon simulado en \$2" >&2; exit 0 ;;
  doctor)     echo "diagnostico nativo simulado"; exit 0 ;;
  *)          exit 0 ;;
esac
EOF
  chmod 755 "$SB/megadaemon-core"
  REAL_SHA="$real_sha"; export REAL_SHA

  # --- el nucleo forense de mentira (mddoctor) ------------------------------
  cat > "$SB/mddoctor" <<'EOF'
#!/bin/sh
# Falso de mddoctor (el nucleo forense en C).
echo "--- mddoctor $*"
case "$1" in
  reconectar)
    # MEASURED (2026-11-28, movil): si MD_TUNEL_LOG apunta al log del tunel,
    # the forensic core "reconnects" the tunnel and its log brings the URL (that of the
    # API and the tunnel one).  This is how you can exercise the SECOND site of the
    # installer that extracts the URL from the log (self-repair).
    if [ -n "${MD_TUNEL_LOG:-}" ]; then
      printf '%s\n' "${MD_TUNEL_LOG_CONTENIDO:-}" >> "$MD_TUNEL_LOG"
    fi
    echo "reconectado"; exit 0 ;;
  todo)       echo "veredicto: todo bien"; exit 0 ;;
  *)          echo "entorno: ok"; exit 0 ;;
esac
EOF
  chmod 755 "$SB/mddoctor"

  # --- the fake cloudflared: publishes a URL in its log ------------------
  cat > "$SB/cloudflared" <<'EOF'
#!/bin/sh
# Fake from cloudflared: prints the quick tunnel URL in the log, like the real one.
# With MD_TUNEL=no-url it does not print anything (the tunnel does not start).
[ "${MD_TUNEL:-ok}" = "sin-url" ] && exit 0
echo "2024-01-01T00:00:00Z INF |  https://falso-subdominio-abc.trycloudflare.com  |"
exit 0
EOF
  chmod 755 "$SB/cloudflared"
  # The "Termux" cloudflared (the path that the installer uses on the mobile:
  # /data/data/com.termux/files/usr/bin/cloudflared).
  cp "$SB/cloudflared" "$L/termux/cloudflared"
  chmod 755 "$L/termux/cloudflared"

  # --- lying curl: serves the local bundle and knows how to fail by URL --------
  cat > "$SB/curl" <<EOF
#!/bin/sh
# Falso de curl.  Entiende: -o DEST, -w FORMATO, -I/-sI (HEAD) y las URLs
# of the MegaDaemon release.  The NET knob decides which URLs fail.
out=""; url=""; head=0; code=""; fail=0
while [ \$# -gt 0 ]; do
  case "\$1" in
    -o) out="\$2"; shift 2 ;;
    -w) code="\$2"; shift 2 ;;
    -I|-sI|--head) head=1; shift ;;
    -L|--retry|--retry-delay|--connect-timeout|--max-time|--max-filesize|-fsSL|-fsS|-s|-S|--spider) shift ;;
    -H|--header) shift 2 ;;
    http*) url="\$1"; shift ;;
    *) shift ;;
  esac
done
LAB="$L"; NET="\${MD_NET:-ok}"; BUNDLE="\${MD_BUNDLE:-ok}"; SHA="\${MD_SHA:-ok}"
# The requested URL is recorded: without this you cannot check "the installer
# "asked for the stable URL" (neither the manifest nor the API).
[ -n "\${MD_LOG:-}" ] && echo "--- curl: \$url" >> "\$MD_LOG"
emitir() { [ -n "\$code" ] && printf '%s' "\$1"; }
fallar() { emitir "\${2:-000}"; exit "\${1:-7}"; }

case "\$url" in
  *127.0.0.1*|*localhost*)
    if [ "\${MD_HEALTH:-ok}" = "ko" ]; then fallar 22 000; fi
    [ -n "\$out" ] && : > "\$out"
    emitir 200; exit 0 ;;
  *latest.json*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    if [ "\$NET" = "sin-manifiesto" ] || [ "\$NET" = "solo-api" ]; then fallar 22 404; fi
    if [ "\$head" = "1" ]; then emitir 200; exit 0; fi
    printf '{"version":"abc1234","short":"abc123"}\n'; exit 0 ;;
  *megadaemon-movil.tar.gz.sha256*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    if [ "\$NET" = "sin-sha" ] || [ "\$SHA" = "ausente" ]; then fallar 22 404; fi
    if [ "\$head" = "1" ]; then emitir 200; exit 0; fi
    cp "\$LAB/bundle/mdo.tar.gz.sha256" "\$out" 2>/dev/null || fallar 7 000
    exit 0 ;;
  *megadaemon-movil.tar.gz*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    # with just-api, the STABLE URL does not exist (404) but the asset that gives the
    # API yes: that is why one is distinguished from the other.
    case "\$url" in
      */releases/download/vabc1234/*) : ;;
      *) if [ "\$NET" = "404" ] || [ "\$NET" = "solo-api" ]; then fallar 22 404; fi ;;
    esac
    if [ "\$head" = "1" ]; then emitir 200; exit 0; fi
    # bundle-failure: the release EXISTS (the HEAD is fine) but the download of the
    # tarball falla => se prueban los reintentos de descarga.
    if [ "\$NET" = "falla-bundle" ]; then fallar 7 000; fi
    cp "\$LAB/bundle/mdo.tar.gz" "\$out" 2>/dev/null || fallar 7 000
    exit 0 ;;
  *channel-publish-arm64*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    if [ "\$head" = "1" ]; then emitir 200; exit 0; fi
    printf '#!/bin/sh\nexit 0\n' > "\$out"; exit 0 ;;
  *api.github.com*releases/latest*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    if [ "\$NET" = "solo-api" ] || [ "\$NET" = "sin-manifiesto" ]; then
      if [ "\$head" = "1" ]; then emitir 200; exit 0; fi
      printf '{"tag_name":"vabc1234","assets":[{"browser_download_url":"https://github.com/x/y/releases/download/vabc1234/megadaemon-movil.tar.gz"}]}\n'
      exit 0
    fi
    emitir 404; exit 0 ;;
  *releases/latest*)
    if [ "\$NET" = "down" ]; then fallar 7 000; fi
    if [ "\$NET" = "solo-api" ]; then emitir 404; exit 0; fi
    if [ "\$head" = "1" ]; then emitir 302; echo "location: https://github.com/x/y/releases/tag/vabc1234"; exit 0; fi
    echo "location: https://github.com/x/y/releases/tag/vabc1234"; exit 0 ;;
  *) emitir 404; exit 0 ;;
esac
exit 0
EOF
  chmod 755 "$SB/curl"

  # --- fake wget (for the "only wget" scenario) ------------------
  cat > "$SB/wget" <<EOF
#!/bin/sh
# Falso de wget: -q, -T N, -O DEST, --spider, -S, --timeout=N.
out=""; url=""; spider=0
while [ \$# -gt 0 ]; do
  case "\$1" in
    -O) out="\$2"; shift 2 ;;
    -T|--timeout=*) shift 2 ;;
    -q|--quiet) shift ;;
    -S|--server-response) shift ;;
    --spider) spider=1; shift ;;
    http*) url="\$1"; shift ;;
    *) shift ;;
  esac
done
LAB="$L"; NET="\${MD_NET:-ok}"
[ -n "\${MD_LOG:-}" ] && echo "--- wget: \$url" >> "\$MD_LOG"
case "\$url" in
  *127.0.0.1*|*localhost*)
    if [ "\${MD_HEALTH:-ok}" = "ko" ]; then exit 4; fi
    [ -n "\$out" ] && [ "\$out" != "-" ] && : > "\$out"
    exit 0 ;;
  *latest.json*)
    if [ "\$NET" = "down" ] || [ "\$NET" = "solo-api" ]; then exit 8; fi
    [ "\$spider" = "1" ] && { echo "  HTTP/1.1 200 OK"; exit 0; }
    printf '{"version":"abc1234"}\n'; exit 0 ;;
  *megadaemon-movil.tar.gz.sha256*)
    if [ "\$NET" = "down" ] || [ "\$NET" = "sin-sha" ]; then exit 8; fi
    cp "\$LAB/bundle/mdo.tar.gz.sha256" "\$out" 2>/dev/null || exit 8
    exit 0 ;;
  *megadaemon-movil.tar.gz*)
    if [ "\$NET" = "down" ] || [ "\$NET" = "404" ] || [ "\$NET" = "solo-api" ]; then exit 8; fi
    cp "\$LAB/bundle/mdo.tar.gz" "\$out" 2>/dev/null || exit 8
    exit 0 ;;
  *channel-publish-arm64*)
    if [ "\$NET" = "down" ]; then exit 8; fi
    printf '#!/bin/sh\nexit 0\n' > "\$out"; exit 0 ;;
  *releases/latest*)
    if [ "\$NET" = "down" ]; then exit 8; fi
    if [ "\$spider" = "1" ]; then
      echo "  HTTP/1.1 302 Found"
      echo "  location: https://github.com/x/y/releases/tag/vabc1234"
      exit 0
    fi
    echo "location: https://github.com/x/y/releases/tag/vabc1234"; exit 0 ;;
  *) exit 8 ;;
esac
exit 0
EOF
  chmod 755 "$SB/wget"

  # --- el bundle de mentira -------------------------------------------------
  mkdir -p "$L/bundle/stage/bin" "$L/bundle/stage/deploy"
  cp "$SB/megadaemon-core" "$L/bundle/stage/bin/megadaemon-core"
  [ "$SIN_MDOCTOR" = "1" ] || cp "$SB/mddoctor" "$L/bundle/stage/bin/mddoctor"
  if [ "$BUNDLE" != "sin-stack" ]; then
    for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh tunnel-watchdog.sh 91-adb-tcp.sh; do
      cat > "$L/bundle/stage/deploy/$f" <<EOF
#!/bin/sh
{ echo "--- script: $f"; echo "    LOG_DIR=\${LOG_DIR:-<vacio>}"; echo "    DAEMON_BIN=\${DAEMON_BIN:-<vacio>}"; echo "    PUBLISH=\${PUBLISH:-<vacio>}"; echo "    CF=\${CF:-<vacio>}"; echo "    CFT_TARGET=\${CFT_TARGET:-<vacio>}"; echo "    MEGADAEMON_STATE_DIR=\${MEGADAEMON_STATE_DIR:-<vacio>}"; echo "    MEGADAEMON_ENV=\${MEGADAEMON_ENV:-<vacio>}"; } >> "\${MD_LOG:-/dev/null}"
exit 0
EOF
    done
  fi
  if [ "$BUNDLE" = "no-ejecutable" ]; then
    chmod 644 "$L/bundle/stage/bin/megadaemon-core"
  fi
  if [ "$BUNDLE" = "sin-binario" ]; then
    rm -f "$L/bundle/stage/bin/megadaemon-core"
  fi
  case "$BUNDLE" in
    corrupto) printf 'esto no es un tar.gz' > "$L/bundle/mdo.tar.gz" ;;
    vacio)    : > "$L/bundle/mdo.tar.gz" ;;
    *)        ( cd "$L/bundle/stage" && tar -czf "$L/bundle/mdo.tar.gz" bin deploy 2>/dev/null ) ;;
  esac
  ( cd "$L/bundle" && sha256sum mdo.tar.gz > mdo.tar.gz.sha256 ) 2>/dev/null
  case "$SHA" in
    distinto) printf '0000000000000000000000000000000000000000000000000000000000000000  dist/mdo.tar.gz\n' > "$L/bundle/mdo.tar.gz.sha256" ;;
    ausente)  rm -f "$L/bundle/mdo.tar.gz.sha256" ;;
    vacio)    : > "$L/bundle/mdo.tar.gz.sha256" ;;
    con-ruta) ( cd "$L/bundle" && sha256sum mdo.tar.gz | sed 's|mdo.tar.gz|dist/mdo.tar.gz|' > mdo.tar.gz.sha256 ) ;;
  esac

  # --- the toolbox: PATH restricted (like the Android shell) --
  mkdir -p "$TBR"
  local t
  # ⚠️ MEASURED (2026-11-27): `df` y `kill` NO se enlazan aquí a propósito: los
  # fakes de abajo se escriben en $TBR y, si ahí hubiera un symlink al
  # binario del SISTEMA, el `cat >` lo pisaría (pasó: el `df` del sandbox
  # was replaced by the false one and the entire system lied).
  for t in sh dash bash uname date sed awk tr cut head tail wc mktemp mkdir rm cp mv \
           chmod ls cat sleep env touch basename dirname tar gzip find stat \
           readlink expr printf id whoami; do
    local p; p="$(command -v "$t" 2>/dev/null || true)"
    [ -n "$p" ] && [ -x "$p" ] && ln -sf "$p" "$TBR/$t" 2>/dev/null
  done
  [ "$SIN_SHA256SUM" = "1" ] || { [ -n "$real_sha" ] && ln -sf "$real_sha" "$TBR/sha256sum"; }
  [ "$DL" = "wget" ] || ln -sf "$SB/curl" "$TBR/curl"
  [ "$DL" = "curl" ] || ln -sf "$SB/wget" "$TBR/wget"
  [ "$SIN_CURL" = "1" ] && rm -f "$TBR/curl"
  if [ "$DL" = "ninguno" ]; then
    # Neither in the box nor in the fakes directory: the installer looks for the
    # downloader con `command -v` sobre el PATH, así que tiene que faltar
    # really (if not, the "no curl or wget" warning never appears).
    rm -f "$TBR/curl" "$TBR/wget" "$SB/curl" "$SB/wget"
  fi

  # --- fake grep: /proc searches return FICTITIOUS list --
  rm -f "$TBR/grep"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/grep" <<EOF
#!/bin/sh
# grep de mentira: si busca en /proc/*/cmdline devuelve los procesos
# FICTICITIES that set the scene; in any other case, the real grep.
REAL_GREP="$real_grep"
pat=""; proc=""
for a in "\$@"; do
  case "\$a" in
    /proc/*/cmdline) proc="\$a" ;;
    -*) ;;
    *) [ -z "\$pat" ] && pat="\$a" ;;
  esac
done
if [ -n "\$proc" ]; then
  key=\$(printf '%s' "\$pat" | tr -c 'A-Za-z0-9._-' '_')
  list="\$LAB_PROC/\$key.pids"
  [ -f "\$list" ] || exit 1
  while read -r p; do
    [ -n "\$p" ] && printf '/proc/%s/cmdline\n' "\$p"
  done < "\$list"
  exit 0
fi
exec "\$REAL_GREP" "\$@"
EOF
  chmod 755 "$TBR/grep"

  # --- pgrep/pkill/ps fake: scenario processes ----------------
  rm -f "$TBR/pgrep"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/pgrep" <<EOF
#!/bin/sh
# fake pgrep: prints the dummy PIDs of the requested pattern.
# The pattern is reduced to its FIRST WORD (like the real -f, which looks for
# una subcadena): "megadaemon-core cockpit" -> "megadaemon-core".
pat=""
while [ \$# -gt 0 ]; do
  case "\$1" in -*) shift ;; *) pat="\$1"; break ;; esac
done
key=\$(printf '%s' "\${pat%% *}" | tr -c 'A-Za-z0-9._-' '_')
list="\$LAB_PROC/\$key.pids"
[ -f "\$list" ] || exit 1
cat "\$list"
exit 0
EOF
  chmod 755 "$TBR/pgrep"
  rm -f "$TBR/pkill"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/pkill" <<EOF
#!/bin/sh
# fake pkill: kills the pattern's dummy PIDs (empties its list).
# If the pkill_failure marker exists, it does NOT kill anything (this is how a pkill is simulated
# which does not understand -f, like the one in toybox).
pat=""
while [ \$# -gt 0 ]; do
  case "\$1" in -*) shift ;; *) pat="\$1"; break ;; esac
done
[ -f "\$LAB_PROC/pkill_falla" ] && exit 1
key=\$(printf '%s' "\${pat%% *}" | tr -c 'A-Za-z0-9._-' '_')
list="\$LAB_PROC/\$key.pids"
[ -f "\$list" ] || exit 1
: > "\$list.kill"
mv "\$list.kill" "\$list"
exit 0
EOF
  chmod 755 "$TBR/pkill"
  rm -f "$TBR/kill"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/kill" <<EOF
#!/bin/sh
# fake kill: the PID "dies" (removed from process lists).
pids=""
for a in "\$@"; do
  case "\$a" in -*) ;; *) pids="\$pids \$a" ;; esac
done
for p in \$pids; do
  # MEASURED (2026-11-28): the ORDER of the deaths is what fixes the
  # instalador (el inverso al de arranque) => el banco lo registra.
  [ -n "\${MD_KILLS:-}" ] && echo "kill \$p" >> "\$MD_KILLS"
  for f in "\$LAB_PROC"/*.pids; do
    [ -f "\$f" ] || continue
    # MEASURED (2026-11-28): con "grep -v ... && mv", si el PID matado era la
    # ULTIMA linea, "grep -v" no imprime nada y sale con codigo 1 => el "&&"
    # cortocircuitaba y el fichero NO se movia => el PID "sobrevivia" y el
    # diagnosis had 2 daemons with 1 alive.  A real kill removes the
    # proceso SIEMPRE => aqui se mueve el fichero siempre.
    # ⚠️ Sin backticks: este heredoc NO va entre comillas => un backtick
    # It would be a command substitution (and the bank would execute it).
    grep -v "^\$p\$" "\$f" > "\$f.tmp" 2>/dev/null
    mv -f "\$f.tmp" "\$f" 2>/dev/null
  done
done
exit 0
EOF
  chmod 755 "$TBR/kill"
  rm -f "$TBR/ps"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/ps" <<EOF
#!/bin/sh
# lying ps: it only knows if there is a live cloudflared.
if [ -f "\$LAB_PROC/cloudflared.vivo" ]; then echo "cloudflared"; fi
exit 0
EOF
  chmod 755 "$TBR/ps"
  # setsid/nohup de mentira: ejecutan el comando y, además, ANOTAN el
  # process in the fake world (otherwise the installer would launch the daemon and its
  # own "pgrep" check would never find it).
  rm -f "$TBR/setsid"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/setsid" <<'EOF'
#!/bin/sh
cmd="$*"
case "$cmd" in
  *megadaemon-core*) printf '429999\n' >> "$LAB_PROC/megadaemon-core.pids" ;;
esac
case "$cmd" in
  *tunnel-watchdog*) printf '429998\n' >> "$LAB_PROC/tunnel-watchdog.sh.pids" ;;
esac
case "$cmd" in
  *cloudflared*) : > "$LAB_PROC/cloudflared.vivo" ;;
esac
[ $# -gt 0 ] && shift
exec "$@"
EOF
  chmod 755 "$TBR/setsid"
  rm -f "$TBR/nohup"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/nohup" <<'EOF'
#!/bin/sh
[ $# -gt 0 ] && shift
exec "$@"
EOF
  chmod 755 "$TBR/nohup"

  # --- df de mentira (el escenario "disco lleno") ----------------------------
  local KB
  KB=$(( ${ESPACIO_MB:-999999} * 1024 ))
  # `cat` de mentira: si lee /proc/<pid>/stat devuelve una linea SINTETICA
  # with the starttime that sets the stage (field 22 = position 20 after
  # the comm).  In any other case, the real cat.
  local real_cat; real_cat="$(command -v cat || true)"
  rm -f "$TBR/cat"
  cat > "$TBR/cat" <<EOF
#!/bin/sh
for a in "\$@"; do
  case "\$a" in
    /proc/*/stat)
      # El starttime es el campo 22 de /proc/<pid>/stat; tras quitar
      # "pid (comm) " es la posicion 20 => van 19 palabras delante.
      printf '9999 (megadaemon-core) S 1 1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 %s 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n' "\${MD_STARTTIME:-100}"
      exit 0 ;;
    /proc/[0-9]*/cmdline)
      # MEASURED (2026-11-28): The installer reads the cmdline of each PID to
      # know WHICH is the canonical one.  The argv is set by the scenario (helper
      # "fijar_argv"); si el PID no lo tiene, no se puede leer => vacio.
      _p=\${a#/proc/}
      _p=\${_p%/cmdline}
      if [ -f "\$LAB_PROC/\$_p.cmdline" ]; then
        "$real_cat" "\$LAB_PROC/\$_p.cmdline"
        exit 0
      fi
      exit 1 ;;
  esac
done
exec "$real_cat" "\$@"
EOF
  chmod 755 "$TBR/cat"

  # `readlink` de mentira: /proc/<pid>/exe devuelve el exe que fija el
  # scenario (by default, the daemon itself; you can put "(deleted)").
  local real_readlink; real_readlink="$(command -v readlink || true)"
  rm -f "$TBR/readlink"
  cat > "$TBR/readlink" <<EOF
#!/bin/sh
for a in "\$@"; do
  case "\$a" in
    /proc/*/exe) printf '%s\n' "\${MD_EXE:-$PRE/megadaemon-core}"; exit 0 ;;
  esac
done
exec "$real_readlink" "\$@"
EOF
  chmod 755 "$TBR/readlink"

  # `mv` de mentira: REGISTRA lo que renombra (para comprobar que el binario
  # it is installed with .new + mv and not overwriting the one that is running).
  local real_mv; real_mv="$(command -v mv || true)"
  rm -f "$TBR/mv"
  cat > "$TBR/mv" <<EOF
#!/bin/sh
{ echo "--- mv: \$*"; } >> "\${MD_LOG:-/dev/null}"
exec "$real_mv" "\$@"
EOF
  chmod 755 "$TBR/mv"

  # RELOJ_VIRTUAL: `sleep` instantaneo + `date +%s` que avanza 6 s por llamada.
  if [ "$RELOJ_VIRTUAL" = "1" ]; then
    local real_date; real_date="$(command -v date || true)"
    rm -f "$TBR/sleep" "$TBR/date"
    cat > "$TBR/sleep" <<'EOF'
#!/bin/sh
{ echo "sleep $*"; } >> "${MD_LOG:-/dev/null}"
exit 0
EOF
    chmod 755 "$TBR/sleep"
    cat > "$TBR/date" <<EOF
#!/bin/sh
# date de mentira: +%s devuelve un reloj virtual que avanza 6 s por llamada.
case "\$1" in
  +%s)
    v=\$(cat "\$LAB_RELOJ" 2>/dev/null || echo 1700000000)
    printf '%s\n' "\$v"
    printf '%s\n' "\$(( v + 6 ))" > "\$LAB_RELOJ"
    exit 0 ;;
esac
exec "$real_date" "\$@"
EOF
    chmod 755 "$TBR/date"
    printf '1700000000\n' > "$LAB_RELOJ"
  fi

  rm -f "$TBR/df"   # NUNCA escribir por encima de un symlink al binario real
  cat > "$TBR/df" <<EOF
#!/bin/sh
# fake df: the MB_SPACE knob decides the free MB.
printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n'
printf '/dev/fake $KB 1024 $KB 50%% /data/adb\n'
exit 0
EOF
  chmod 755 "$TBR/df"

  # --- the installer with the rewritten paths -------------------------------
  # The Termux routes that serve to DETECT the mobile
  # (/data/data/com.termux and .../files/usr) are only rewritten if the
  # scenario has asked to simulate the mobile (TERMUX=1): if not, the installer
  # I would see them on the host and EVERY scenario would look like a mobile.
  if [ "$TERMUX" = "1" ]; then
    mkdir -p "$L/termuxusr" "$L/termuxdir"
    sed "s#/data/adb/megadaemon#$PRE#g; s#/data/adb/service.d#$SVC#g; s#/data/data/com.termux/files/usr/bin#$L/termux#g; s#/data/data/com.termux/files/usr#$L/termuxusr#g; s#/data/data/com.termux#$L/termuxdir#g" \
      "$RAIZ/deploy/megadaemon-oneliner.sh" > "$L/oneliner.sh"
  else
    sed "s#/data/adb/megadaemon#$PRE#g; s#/data/adb/service.d#$SVC#g; s#/data/data/com.termux/files/usr/bin#$L/termux#g" \
      "$RAIZ/deploy/megadaemon-oneliner.sh" > "$L/oneliner.sh"
  fi
  chmod 755 "$L/oneliner.sh"
  # MEASURED (2026-11-29/30, movil): ni `sh -c` ni `eval` funcionaban en el
  # telephone (DIRECT order yes).  Here they are broken on purpose to
  # check that the installer does NOT depend on them.
  if [ "$ROMPER_SH" = "1" ] || [ "$ROMPER_SH_FORMA" = "1" ]; then
    if [ "$ROMPER_SH_FORMA" = "1" ]; then
      cat > "$SB/sh" <<EOF
#!/bin/sh
# sh de mentira: SOLO soporta la forma "orden && cat" (la que usaba la sonda
# OLD).  The ONE command form (the one used by r) NOT: with the old probe
# This sh passed the test and r broke.
case "\$1" in
  -c) case "\$2" in
        *"&& cat"*) exec /bin/sh -c "\$2" ;;
        *) echo "sh: no suporta la forma de una sola orden" >&2; exit 127 ;;
      esac ;;
esac
exec /bin/sh "\$@"
EOF
    else
      cat > "$SB/sh" <<EOF
#!/bin/sh
# fake sh: -c mode (order in a string) is BROKEN.
case "\$1" in
  -c) echo "sh: -c roto (laboratorio)" >&2; exit 127 ;;
esac
exec /bin/sh "\$@"
EOF
    fi
    chmod 755 "$SB/sh"
  fi
  # TERMUX=1: the installer must detect the MOBILE (to test its warnings:
  # "there is no curl or wget in Termux", "I need root to install on...").
  if [ "$TERMUX" = "1" ]; then
    local real_uname; real_uname="$(command -v uname || true)"
    rm -f "$TBR/uname"
    cat > "$TBR/uname" <<EOF
#!/bin/sh
# fake uname: -o responds "Android" (mobile detection).
case "\$1" in
  -o) echo "Android"; exit 0 ;;
esac
exec "$real_uname" "\$@"
EOF
    chmod 755 "$TBR/uname"
  fi

  # --- the fictitious processes of the scenario ---------------------------------
  fijar_pids megadaemon-core $(seq 424242 $((424242 + DAEMONS - 1)) 2>/dev/null)
  [ "$DAEMONS" -gt 0 ] || rm -f "$LAB_PROC/megadaemon-core.pids"
  fijar_pids 99-megadaemon.sh $(seq 424342 $((424342 + SUPERVISORS - 1)) 2>/dev/null)
  [ "$SUPERVISORS" -gt 0 ] || rm -f "$LAB_PROC/99-megadaemon.sh.pids"
  fijar_pids tunnel-watchdog.sh $(seq 424442 $((424442 + WATCHDOGS - 1)) 2>/dev/null)
  [ "$WATCHDOGS" -gt 0 ] || rm -f "$LAB_PROC/tunnel-watchdog.sh.pids"
  # MEASURED (2026-11-28, mobile): the keeper also multiplies (each keeper
  # relanza un supervisor => 4 keepers = 4 supervisores) => el banco lo
  # simula tambien.
  fijar_pids 97-megadaemon-keeper.sh $(seq 424642 $((424642 + KEEPERS - 1)) 2>/dev/null)
  [ "$KEEPERS" -gt 0 ] || rm -f "$LAB_PROC/97-megadaemon-keeper.sh.pids"
  # Y el cloudflared: hasta ahora solo habia el marcador (`ps`), no una lista
  # de PIDs => la limpieza de duplicados del cloudflared no se podia
  # examinar en el banco.
  fijar_pids cloudflared $(seq 424542 $((424542 + CLOUDFLARED - 1)) 2>/dev/null)
  [ "$CLOUDFLARED" -gt 0 ] || rm -f "$LAB_PROC/cloudflared.pids"
  [ "$CLOUDFLARED" -gt 0 ] && { touch "$LAB_PROC/cloudflared.vivo"; } || rm -f "$LAB_PROC/cloudflared.vivo"

  # --- the tunnel: the log with the URL (unless the scenario says no) -----
  rm -f "$ST/tunnel.url"
  if [ "$TUNEL" != "sin-url" ]; then
    mkdir -p "$ST"
    if [ "$TUNEL" = "ok" ]; then
      printf '2024-01-01T00:00:00Z INF |  https://falso-subdominio-abc.trycloudflare.com  |\n' > "$ST/tunnel.log"
    else
      printf '2024-01-01T00:00:00Z INF |  arrancando…\n' > "$ST/tunnel.log"
    fi
  fi

  # --- the root prefix with 0700 (the mobile bug) ----------------------
  if [ "$PREFIX_0700" = "1" ]; then
    chown -R root:root "$PRE" 2>/dev/null || true
    chmod 700 "$PRE" "$ST" 2>/dev/null || true
  fi

  # --- el `su` de mentira: escalada REAL (setuid) y BAJADA de privilegios ---
  # MEASURED (2026-11-27): la v1 del banco usaba un `su` que SIEMPRE hacía
  # setuid(0) => el instalador acababa corriendo como root y el escenario
  # "normal user with prefix 0700" didn't prove anything.  This one does TWO
  # cosas: `su -c CMD` sube a root (como el Magisk) y `su <user> -c CMD`
  # baja a ese usuario (como un `su` de verdad).
  USUARIO_DISPONIBLE=0
  if [ "$(id -u)" = "0" ] && command -v cc >/dev/null 2>&1; then
    cat > "$L/su.c" <<'EOF'
/* `su` de mentira con escalada real y bajada de privilegios. */
#include <unistd.h>
#include <stdio.h>
#include <pwd.h>
#include <string.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    int i = 1;
    uid_t target = 0;                 /* por defecto: root (escalada) */
    if (argc > 1 && argv[1][0] != '-') {
        struct passwd *pw = getpwnam(argv[1]);
        if (!pw) { fprintf(stderr, "su: usuario desconocido\n"); return 1; }
        target = pw->pw_uid; i = 2;
    }
    if (setgid(target) != 0) { fprintf(stderr, "su: sin privilegios\n"); return 1; }
    if (setuid(target) != 0) { fprintf(stderr, "su: sin privilegios\n"); return 1; }
    /* -s /bin/sh -c CMD  |  -c CMD */
    char *cmd = NULL;
    for (; i < argc; i++) {
        if (strcmp(argv[i], "-c") == 0 && i + 1 < argc) { cmd = argv[i + 1]; break; }
    }
    /* MEASURED (2026-11-30, movil): un mecanismo puede servir para una forma de
       orden y no para otra (la sonda nueva mide la forma EXACTA de `r`).
       Con MD_SU_SOLO_AND=1 este `su` solo admite la forma "orden && cat". */
    const char *solo = getenv("MD_SU_SOLO_AND");
    if (cmd && solo && strcmp(solo, "1") == 0 && !strstr(cmd, "&& cat")
        && strstr(cmd, "printf ok")) {
        fprintf(stderr, "su: no soporta la forma de una sola orden\n");
        return 127;
    }
    if (cmd) { execl("/bin/sh", "sh", "-c", cmd, (char *)NULL); return 127; }
    execvp(argv[i], argv + i);
    return 127;
}
EOF
    if cc -O2 -o "$L/su" "$L/su.c" 2>/dev/null; then
      chown root:root "$L/su" 2>/dev/null || true
      chmod 4755 "$L/su" 2>/dev/null || true
      ln -sf "$L/su" "$TBR/su" 2>/dev/null
      if id -u mdlab >/dev/null 2>&1; then
        USUARIO_DISPONIBLE=1
      elif command -v useradd >/dev/null 2>&1; then
        useradd -m mdlab >/dev/null 2>&1 && USUARIO_DISPONIBLE=1
      fi
    fi
  fi
}

# --- definir los procesos ficticios -----------------------------------------
fijar_pids() {
  local nombre="$1"; shift
  local p; : > "$LAB_PROC/$nombre.pids"
  for p in "$@"; do
    [ -n "$p" ] && printf '%s\n' "$p" >> "$LAB_PROC/$nombre.pids"
  done
}
sin_pids() { rm -f "$LAB_PROC/$1.pids"; }
# El argv de un proceso ficticio (NUL-separado, como /proc/<pid>/cmdline).
# The fake "cat" is used when the installer reads it.
fijar_argv() {
  local pid="$1"; shift
  : > "$LAB_PROC/$pid.cmdline"
  local a
  for a in "$@"; do printf '%s\000' "$a" >> "$LAB_PROC/$pid.cmdline"; done
}

# =============================================================================
# EJECUTAR EL INSTALADOR
# =============================================================================
# Run the installer with the restricted PATH (toolbox + fakes).
# Deja la salida en $OUT y el código en $CODIGO.
correr_instalador() {
  # The default wait budget is cut to 30 s: the installer
  # Wait until that time for the tunnel to appear and respond.  With
  # 120 s (the default value of the script) a "the tunnel is not
  # respond" would take 2 minutes and the entire bank would be unfeasible.
  local extra=""
  for a in "$@"; do
    case "$a" in --timeout=*) extra="" ;; esac
  done
  case " $* " in *" --timeout="*) ;; *) extra="--timeout=30" ;; esac
  MD_NET="$NET" MD_BUNDLE="$BUNDLE" MD_SHA="$SHA" MD_HEALTH="$HEALTH" MD_TUNEL="$TUNEL" \
  MD_R_ROTO="$R_ROTO" \
  PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    sh "$L/oneliner.sh" "$@" $extra > "$OUT" 2>&1
  CODIGO=$?
  return $CODIGO
}

# Same, but as a NORMAL user (for the 0700 root prefix).
# Usa el `su` de mentira con BAJADA de privilegios (setuid al uid de mdlab):
# the installer sees a /data/adb 0700 from root and has to escalate itself.
correr_instalador_como_usuario() {
  if [ "$USUARIO_DISPONIBLE" != "1" ] || [ ! -x "$TBR/su" ]; then
    CODIGO=127
    return 127
  fi
  chown -R root:root "$PRE" 2>/dev/null || true
  chmod 700 "$PRE" "$ST" 2>/dev/null || true
  chown -R mdlab "$HOME" "$TMPDIR" "$L" 2>/dev/null || true
  # El `su` de mentira TIENE que seguir siendo de root con el bit setuid:
  # un `chown -R` se lo quitaría y la escalada dejaría de funcionar.
  chown root:root "$L/su" 2>/dev/null || true
  chmod 4755 "$L/su" 2>/dev/null || true
  chmod 755 "$L" "$HOME" "$TMPDIR" 2>/dev/null || true
  "$TBR/su" mdlab -s /bin/sh -c "cd '$L' && HOME='$HOME' TMPDIR='$TMPDIR' MD_LOG='$LOG' PATH='$SB:$TBR' MD_NET='$NET' MD_BUNDLE='$BUNDLE' MD_SHA='$SHA' MD_HEALTH='$HEALTH' MD_SU_SOLO_AND='$ROMPER_SU_FORMA' sh '$L/oneliner.sh' $*" \
    > "$OUT" 2>&1
  CODIGO=$?
  return $CODIGO
}

# Run the installer as a NORMAL user and WITHOUT any escalation paths
# (ni `su` ni `sudo` en el PATH): es lo que ve un usuario de Termux al que
# Magisk has not granted you root.  The installer MUST die explaining how
# get root, instead of continuing and leaving the phone halfway.
correr_instalador_sin_escalada() {
  if [ "$USUARIO_DISPONIBLE" != "1" ] || [ ! -x "$TBR/su" ]; then
    CODIGO=127
    return 127
  fi
  # Una caja SIN `su`/`sudo`: no hay forma de escalar.
  rm -rf "$L/tools-noroot"; mkdir -p "$L/tools-noroot"
  local f
  for f in "$TBR"/*; do
    case "$(basename "$f")" in su|sudo) continue ;; esac
    ln -sf "$f" "$L/tools-noroot/$(basename "$f")" 2>/dev/null
  done
  chown -R root:root "$PRE" 2>/dev/null || true
  chmod 700 "$PRE" "$ST" 2>/dev/null || true
  chown -R mdlab "$HOME" "$TMPDIR" 2>/dev/null || true
  chown root:root "$L/su" 2>/dev/null || true
  chmod 4755 "$L/su" 2>/dev/null || true
  chmod 755 "$L" "$HOME" "$TMPDIR" "$L/tools-noroot" 2>/dev/null || true
  "$TBR/su" mdlab -s /bin/sh -c "cd '$L' && HOME='$HOME' TMPDIR='$TMPDIR' MD_LOG='$LOG' PATH='$SB:$L/tools-noroot' MD_NET='$NET' MD_BUNDLE='$BUNDLE' MD_SHA='$SHA' MD_HEALTH='$HEALTH' MD_TUNEL='$TUNEL' sh '$L/oneliner.sh' $*" \
    > "$OUT" 2>&1
  CODIGO=$?
  return $CODIGO
}

# =============================================================================
# ASSERTIONS
# =============================================================================
comprobar()      { local d="$1"; shift; if "$@" >/dev/null 2>&1; then ok "$d"; else mal "$d"; fi; }
verificar()      { local d="$1"; shift; if "$@" >/dev/null 2>&1; then mal "$d"; else ok "$d"; fi; }
contiene()       { local d="$1" f="$2" r="$3"; if grep -qE "$r" "$f" 2>/dev/null; then ok "$d"; else mal "$d (no se encontró /$r/ en $(basename "$f"))"; fi; }
no_contiene()    { local d="$1" f="$2" r="$3"; if grep -qE "$r" "$f" 2>/dev/null; then mal "$d (apareció /$r/ en $(basename "$f"))"; else ok "$d"; fi; }
log_mensaje()    { local d="$1" r="$2"; if grep -qE "$r" "$LOG" 2>/dev/null; then ok "$d"; else mal "$d (no se encontró /$r/ en el registro de los fakes)"; fi; }
no_log_mensaje() { local d="$1" r="$2"; if grep -qE "$r" "$LOG" 2>/dev/null; then mal "$d (apareció /$r/)"; else ok "$d"; fi; }
salida_mensaje() { local d="$1" r="$2"; if grep -qE "$r" "$OUT" 2>/dev/null; then ok "$d"; else mal "$d (no se encontró /$r/ en la salida)"; fi; }
no_salida_mensaje() { local d="$1" r="$2"; if grep -qE "$r" "$OUT" 2>/dev/null; then mal "$d (apareció /$r/ en la salida)"; else ok "$d"; fi; }
# alias tolerante (los dos nombres se usan en los escenarios)
salida_no_mensaje() { no_salida_mensaje "$@"; }
existe()         { [ -e "$1" ]; }
ejecutable()     { [ -x "$1" ]; }

# Wait for a file to contain a pattern (up to N seconds).
espera_linea() {
  local r="$1" f="$2" s="${3:-5}"
  local i=0
  while [ "$i" -lt $((s * 4)) ]; do
    grep -qE "$r" "$f" 2>/dev/null && return 0
    sleep 0.25
    i=$((i + 1))
  done
  return 1
}

# Save the output of the last installer with a name (for scenarios with
# several phases: each phase keeps its own).
guardar_salida() { cp "$OUT" "$L/$1.salida" 2>/dev/null; }

# Checks that a JSON is valid (python3).
json_valido() {
  local d="$1" f="$2"
  if python3 -c "import json,sys; json.load(open(sys.argv[1]))" "$f" 2>/dev/null; then ok "$d"; else mal "$d (JSON inválido: $f)"; fi
}

# --- write a fake in the toolbox ----------------------------
# MEASURED (2026-11-27): escribir con `cat > "$TBR/uname"` seguía el SYMLINK al
# binario real del sistema y lo pisaba (el `uname` del sistema pasó a decir
# "Android" and the installer stopped detecting PCs).  This helper deletes the
# symlink BEFORE writing: only one way to do it, for the entire bank.
falso_en_caja() {
  local nombre="$1"; shift
  rm -f "$TBR/$nombre"
  cat > "$TBR/$nombre"
  chmod 755 "$TBR/$nombre"
}

# =============================================================================
# LOS ESCENARIOS
# =============================================================================
FUENTES_ALL=("$RAIZ"/tools/test-oneliner-casos*.sh)
if [ "${#FICHEROS[@]}" -gt 0 ]; then
  FUENTES=("${FICHEROS[@]}")
else
  FUENTES=()
  for f in "${FUENTES_ALL[@]}"; do
    [ -f "$f" ] && FUENTES+=("$f")
  done
fi

CASOS=()
for f in "${FUENTES[@]}"; do
  # shellcheck disable=SC1090
  . "$f"
done
for n in $(declare -F | awk '{print $3}' | grep '^caso_'); do
  case "$n" in
    *[!a-zA-Z0-9_]*) continue ;;
  esac
  [ -n "$SOLO" ] && { case "$n" in $SOLO) ;; *) continue ;; esac; }
  CASOS+=("$n")
done

if [ "$LISTAR" = "1" ]; then
  printf '%s\n' "${CASOS[@]}"
  exit 0
fi

if [ "${#CASOS[@]}" -eq 0 ]; then
  printf 'no hay escenarios que ejecutar\n' >&2
  exit 1
fi

# --- ejecutarlos ------------------------------------------------------------
mkdir -p "$BASE"
say "banco del instalador: ${#CASOS[@]} escenarios, $PAR en paralelo"

ejecutar_uno() {
  local nombre="$1"
  local id="$nombre"
  local dir="$BASE/$id"
  rm -rf "$dir" 2>/dev/null
  mkdir -p "$dir"
  (
    L="$dir"
    PRE="$dir/md"
    ST="$dir/md/state"
    SB="$dir/bin"
    TBR="$dir/tools"
    SVC="$dir/svc"
    LOG="$dir/invocaciones.log"
    OUT="$dir/salida.log"
    LAB_PROC="$dir/proc"
    LAB_RELOJ="$dir/reloj"
    HOME="$dir/home"
    TMPDIR="$dir/tmp"
    MD_LOG="$dir/invocaciones.log"
    MD_KILLS="$dir/kills.log"
    MD_STARTTIME=100
    MD_EXE=""
    export L PRE ST SB TBR SVC LOG OUT LAB_PROC HOME TMPDIR MD_LOG LAB_RELOJ
    export MD_STARTTIME MD_EXE MD_KILLS
    mkdir -p "$HOME" "$TMPDIR" "$LAB_PROC"
    : > "$LOG"
    : > "$dir/fallos.txt"
    : > "$dir/omites.txt"
    cd "$dir" || exit 1
    knobs_reset
    preparar_lab
    "$nombre"
  ) > "$BASE/$id.salida" 2>&1
}

PIDS=""
LANZADOS=0
for c in "${CASOS[@]}"; do
  ejecutar_uno "$c" &
  PIDS="$PIDS $!"
  LANZADOS=$((LANZADOS + 1))
  while [ "$(jobs -rp | wc -l)" -ge "$PAR" ]; do
    wait -n 2>/dev/null || true
  done
done
for p in $PIDS; do wait "$p" 2>/dev/null || true; done

# --- recoger ----------------------------------------------------------------
FALLOS=0
OMIS=0
for c in "${CASOS[@]}"; do
  dir="$BASE/$c"
  printf '\n=== %s ===\n' "$c"
  if [ -f "$BASE/$c.salida" ]; then
    sed 's/^/  /' "$BASE/$c.salida" | grep -v '^  $' || true
  else
    printf '  (sin salida: el escenario no llegó a ejecutarse)\n'
    FALLOS=$((FALLOS + 1))
  fi
  if [ -f "$dir/fallos.txt" ]; then
    n=$(grep -c . "$dir/fallos.txt" 2>/dev/null || true)
    case "$n" in ''|*[!0-9]*) n=0 ;; esac
    FALLOS=$((FALLOS + n))
  fi
  if [ -f "$dir/omites.txt" ]; then
    m=$(grep -c . "$dir/omites.txt" 2>/dev/null || true)
    case "$m" in ''|*[!0-9]*) m=0 ;; esac
    OMIS=$((OMIS + m))
  fi
done

printf '\n===== BANCO DEL INSTALADOR: %s escenario(s), %s fallo(s), %s omitido(s) =====\n' \
  "${#CASOS[@]}" "$FALLOS" "$OMIS"
exit "$FALLOS"
