#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-b.sh — SCENARIOS B of the mobile installer bank.
#
# WHAT THIS FILE COVERS
# ----------------------
# The 36 scenarios of series B measure the START-UP and DIAGNOSIS of the
# one-liner (`deploy/megadaemon-oneliner.sh`) por EFECTO (no leyendo su
# texto): el stack de arranque en `service.d`, el entorno con el que se lanzan
# the daemon, the cloudflared and the watchdog, the tunnel life cycle (URL,
# `tunnel.url`, health-check), la idempotencia (2ª ejecución, `--force`) y el
# `--diagnostico` (daemons vivos, binario viejo, tamaño, sha16, espacio y
# logs).
#
# CÓMO SE ESCRIBE CADA ESCENARIO
# ------------------------------
#   * un `caso_b_NN_<nombre>` con su cabecera de 3 líneas (qué prueba, por qué
#     importa, MEASURED/NOT MEASURED);
# *no real network: the PATH of the installer is the toolbox and
#     los fakes (`curl`, `wget`, `cloudflared`, `megadaemon-core`, `pgrep`,
#     `pkill`, `ps`, `grep`) son de mentira;
#   * los PIDs se fijan con `fijar_pids`; el marcador `$LAB_PROC/pkill_falla`
#     simula un `pkill` sin `-f`;
#   * `espera_linea` para lo que el instalador lanza en segundo plano.
#
# POR QUÉ NO SE LLAMA A `preparar_lab` OTRA VEZ
# --------------------------------------------
# El runner ya llama a `preparar_lab` una vez por escenario (con los knobs por
# flaw).  Call it back on stage:
# * redo the entire laboratory (slow) and with 36 parallel scenarios
#     puede comerse la memoria del sandbox (ya ha pasado: un `cp` matado por
#     el OOM-killer dejaba el laboratorio a medias);
#   * `preparar_lab` escribe su df de mentira con `cat > "$TBR/df"`, y
#     `$TBR/df` es un ENLACE a `/usr/bin/df` ⇒ pisa el binario de verdad del
# SYSTEM (real bug from the bank, see below).
# Therefore, here the state of the laboratory is set up by hand, which is EXACTLY
# lo que haría `preparar_lab` con esos knobs:
#   * TUNEL=caido   → se borra `state/tunnel.url` y el log del túnel se deja
#                     sin URL (`printf '... arrancando...' > state/tunnel.log`);
#   * TUNEL=sin-url → se borran `state/tunnel.url` y `state/tunnel.log`;
#   * DAEMONS=1     → `fijar_pids megadaemon-core <pid>`;
#   * WATCHDOGS=1   → `fijar_pids tunnel-watchdog.sh <pid>`;
#   * CLOUDFLARED=1 → `touch $LAB_PROC/cloudflared.vivo`;
#   * ESPACIO_MB=N  → se escribe el `df` de mentira en `$TBR/df` (como fichero
#                     de verdad, no como enlace: así no se pisa `/usr/bin/df`).
#
# NOTE ON SCENARIOS B05/B06/B20/B31
# ------------------------------------------
# In order to MEASURE the decoupling, the stdin, the 401 and the "old binary" do
# We need to touch the laboratory toolbox (which is from the STAGE,
# no del banco): un `setsid` de verdad, un `curl` que responde 401 y un
# binario ELF de verdad como daemon.  Todo lo que se toca está en `$TBR`,
# `$SB` o `$L` (el laboratorio falso), nunca en el repo.
#
# HOW THE DAEMON PID IS TAKEN (B05)
# ---------------------------------
# The live fake daemon announces ITSELF in the log ("PID=$$"): that PID is
# the only reliable one.  `pgrep -f "megadaemon-core cockpit"` matches EVERY
# process with that command line: the daemons of the OTHER scenarios running
# in parallel and the short-lived ones the lab fake starts and drops right
# away, so it can hand back a PID that is already dead (the race that made
# B05 red in CI).
#
# ⚠️ TRAMPA DEL BANCO: el `setsid` de mentira busca "cloudflared" en la
# COMMAND LINE COMPLETE, and the daemon path is named after the
# laboratorio ($L/md/megadaemon-core).  Si un escenario se llamase
# "...cloudflared..." the bank would believe that there is a live cloudflared.  That's why
# ningún nombre de esta serie lleva "cloudflared" dentro.
# =============================================================================

# BUGS REALES DETECTADOS POR ESTOS ESCENARIOS (estado a 2026-11-27):
#   1) `daemon_vivo()` se quedaba con el NOMBRE del fichero ("cmdline") en
# instead of the PID: the diagnostic printed "process: PID cmdline()" and
#      `binario_al_dia` NUNCA podía detectar el binario viejo (miraba
# /proc/cmdline/stat) — ALREADY FIXED by root (commit c4fc6d9,
#      deploy/megadaemon-oneliner.sh:546).  El escenario B31 lo vigila: si
#      alguien vuelve a romperlo, B31 se pone en rojo.
# 2) The BANK (not the installer) stepped on the real binary of the system:
#      `cat > "$TBR/df"` seguía el enlace a /usr/bin/df y dejaba el `df` del
# sandbox with the fake one from the bank (it also broke the SPACE_MB knob) —
# tools/test-oneliner.sh:496.  ALREADY FIXED by root: "df" and "kill"
#      ya no se enlazan y el `cat >` borra antes el enlace
#      (tools/test-oneliner.sh:370-372 y :507).
# (To be fixed in the installer: NONE from this series.)

# =============================================================================
# AYUDANTES (NO son escenarios: el runner sólo ejecuta los `caso_*`)
# =============================================================================

# Redo the lab bundle with the daemon binary passed to it
# (y su `.sha256`), para poder meter un falso propio.
_b_rebuild_bundle() {
  local bin="$1"
  cp "$bin" "$L/bundle/stage/bin/megadaemon-core" || return 1
  chmod 755 "$L/bundle/stage/bin/megadaemon-core"
  rm -f "$L/bundle/mdo.tar.gz" "$L/bundle/mdo.tar.gz.sha256"
  ( cd "$L/bundle/stage" && tar -czf "$L/bundle/mdo.tar.gz" bin deploy ) || return 1
  ( cd "$L/bundle" && sha256sum mdo.tar.gz > mdo.tar.gz.sha256 ) || return 1
  return 0
}

# Escribe un falso PROPIO de `megadaemon-core`: anota su PID, su sesión y su
# stdin, and stays LIVE (so you can look at it after the installer
# finish).  Only the launch of the COCKPIT notes those things: the rest of
# Daemon invocations are short calls that do not open a session.
_b_write_live_fake_daemon() {
  cat > "$L/fake-megadaemon-core" <<'FAKE'
#!/bin/sh
# False OWN of the scenario: he stays alive and says who he is and where he comes from.
case "$1" in
  cockpit)
    {
      echo "--- invocacion: $*"
      echo "    PID=$$"
      echo "    SID=$(awk '{print $6}' /proc/self/stat 2>/dev/null)"
      echo "    STDIN=$(readlink /proc/self/fd/0 2>/dev/null)"
    } >> "${MD_LOG:-/dev/null}"
    sleep 120 ;;
  telemetria)
    case "$2" in
      sonda) echo '{"ok":true,"codigo":401}'; exit 0 ;;
      listo) echo '{"listo":true}'; exit 0 ;;
      *)     exit 0 ;;
    esac ;;
  hash)   shift; sha256sum "$1" 2>/dev/null; exit 0 ;;
  *)      exit 0 ;;
esac
FAKE
  chmod 755 "$L/fake-megadaemon-core"
}

# Run the installer with a specific stdin (for B06): it is the same as
# `correr_instalador`, pero el instalador lee de un fichero OURDINARIA.
_b_run_installer_with_stdin() {
  local fichero="$1"; shift
  MD_NET="$NET" MD_BUNDLE="$BUNDLE" MD_SHA="$SHA" MD_HEALTH="$HEALTH" MD_TUNEL="$TUNEL" \
  PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    sh "$L/oneliner.sh" "$@" --timeout=30 < "$fichero" > "$OUT" 2>&1
  CODIGO=$?
  return $CODIGO
}

# Envuelve el `curl` DE MENTIRA del laboratorio: las URLs del túnel devuelven
# 401 (the daemon answers but asks for a credential).  The rest behaves the same.
# ⚠️ El `curl` que usa el instalador es el de $SB (que va primero en el
# PATH), no el de $TBR: hay que parchear ÉSE.
_b_wrap_curl_401() {
  [ -f "$SB/curl" ] || return 1
  cp "$SB/curl" "$SB/curl.del.banco" || return 1
  cat > "$SB/curl" <<EOF
#!/bin/sh
# False scenario: 401 in the tunnel URLs.
for a in "\$@"; do
  case "\$a" in
    *trycloudflare.com*) printf '401'; exit 0 ;;
  esac
done
exec "$SB/curl.del.banco" "\$@"
EOF
  chmod 755 "$SB/curl"
  return 0
}

# Pon un `setsid` DE VERDAD en la caja (el del banco es un fake que sólo anota
# the PID): this way you can MEASURE whether the daemon remains in its own session.
_b_use_real_setsid() {
  local real; real="$(command -v setsid 2>/dev/null || true)"
  [ -n "$real" ] && [ -x "$real" ] || return 1
  cat > "$TBR/setsid" <<EOF
#!/bin/sh
# real setsid + the bank's PID marker (so that the installer
# vea al daemon recién lanzado).
cmd="\$*"
case "\$cmd" in
  *megadaemon-core*) printf '429999\n' >> "\$LAB_PROC/megadaemon-core.pids" ;;
esac
case "\$cmd" in
  *tunnel-watchdog*) printf '429998\n' >> "\$LAB_PROC/tunnel-watchdog.sh.pids" ;;
esac
case "\$cmd" in
  *cloudflared*) : > "\$LAB_PROC/cloudflared.vivo" ;;
esac
[ \$# -gt 0 ] && shift
exec "$real" "\$@"
EOF
  chmod 755 "$TBR/setsid"
  return 0
}

# `df` de mentira en la CAJA (como fichero de verdad: si se deja el enlace,
# el `cat >` pisaría el /usr/bin/df del sistema).
_b_fake_df_mb() {
  local mb="$1" kb
  kb=$(( mb * 1024 ))
  rm -f "$TBR/df"
  cat > "$TBR/df" <<EOF
#!/bin/sh
# df de mentira del escenario: $mb MB libres.
printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n'
printf '/dev/fake $kb 1024 $kb 50%% /data/adb\n'
exit 0
EOF
  chmod 755 "$TBR/df"
}

# The environment block that recorded the watchdog fake.
_b_watchdog_env() {
  grep -A 8 -- 'script: tunnel-watchdog\.sh' "$LOG" 2>/dev/null | head -9
}

# The real PID of a live process in the laboratory (the one in the bank is fake).
# Kept for the scenarios that need the PID of a lab process BY NAME.  It is
# NOT the daemon's PID: "pgrep -f" matches the daemons of the OTHER scenarios
# running in parallel and the short-lived lab fakes too, so B05/B06 take the
# daemon PID from the log instead (see _b_pid_from_log).
_b_pid_real() {
  pgrep -f "$1" 2>/dev/null | head -1
}

# The PID the daemon announced in the log ("PID=$$"): the ONLY reliable
# source.  "pgrep -f" also matches the processes of the OTHER scenarios
# running in parallel (and the short-lived ones that die right after being
# launched), so it can hand back a PID that is already dead: that is exactly
# what made B05 flaky in CI.
_b_pid_from_log() {
  sed -n 's/^[[:space:]]*PID=\([0-9][0-9]*\)[[:space:]]*$/\1/p' "$LOG" 2>/dev/null | tail -n 1
}

# Is the process still alive?  (/proc/<pid> exists.)
_b_process_alive() {
  local pid="$1"
  [ -n "$pid" ] && [ -d "/proc/$pid" ]
}

# Does the process lead its own session (SID == PID)?  It is ONE single
# command on purpose: an "&&" written in the argument list of "comprobar"
# would only run the first test, and the second one would escape to the
# caller as a bare command (its verdict would be lost, and the scenario
# would go red for the wrong reason).
_b_is_session_leader() {
  local pid="$1" sid
  _b_process_alive "$pid" || return 1
  # Field 6 of /proc/<pid>/stat is the session; the comm (field 2) may
  # contain spaces, so everything up to the LAST ')' is dropped first.
  sid=$(sed 's/^.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{ print $4 }')
  [ -n "$sid" ] && [ "$sid" = "$pid" ]
}

# =============================================================================
# B01-B04: THE BOOT STACK AND THE DAEMON ENVIRONMENT
# =============================================================================

# --- B01 ---------------------------------------------------------------------
# Qué prueba: los 4 scripts de arranque (99/97/98/91) quedan en `service.d`
#            y con permiso de ejecución.
# Why it matters: without them the mobile does not start ANYTHING when doing BOOT and the
# User has to paste the one-liner by hand every time.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_01_boot_stack_in_service_d() {
  correr_instalador --instalar --sin-telemetria
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    comprobar "$f está en service.d" [ -f "$SVC/$f" ]
    comprobar "$f es ejecutable" [ -x "$SVC/$f" ]
  done
}

# --- B02 ---------------------------------------------------------------------
# Qué prueba: `tunnel-watchdog.sh` NO queda en `service.d`.
# Por qué importa: Magisk ejecuta `service.d` SIN entorno (LOG_DIR, DAEMON_BIN,
# MEGADAEMON_STATE_DIR) ⇒ the watchdog would enter a cycle of
# relaunch of cloudflared and it would change the hostname every 60s.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_02_watchdog_not_in_service_d() {
  correr_instalador --instalar --sin-telemetria
  comprobar "service.d sólo tiene los 4 scripts de arranque" \
    [ "$(ls "$SVC" 2>/dev/null | wc -l)" = "4" ]
}


# --- B04 ---------------------------------------------------------------------
# What a test: the daemon is launched with MEGADAEMON_STATE_DIR, MEGADAEMON_PREFIX and
#            MEGADAEMON_BIN correctos.
# Why it matters: without those variables the daemon writes the state to the
# Antigravity app directory and the channel is empty.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_04_daemon_env_vars() {
  correr_instalador --instalar --sin-telemetria
  log_mensaje "el daemon se lanzó en modo cockpit" 'invocacion: cockpit'
  log_mensaje "MEGADAEMON_STATE_DIR apunta al estado del prefijo" \
    "MEGADAEMON_STATE_DIR=$ST"
  log_mensaje "MEGADAEMON_PREFIX apunta al prefijo" "MEGADAEMON_PREFIX=$PRE"
  log_mensaje "MEGADAEMON_BIN apunta al binario instalado" \
    "MEGADAEMON_BIN=$PRE/megadaemon-core"
}

# =============================================================================
# B05-B08: CÓMO SE LANZA CADA COSA (DESACOPLO, STDIN, LOGS)
# =============================================================================

# --- B05 ---------------------------------------------------------------------
# What proof: the daemon is launched DECOUPLED (setsid/nohup): it remains in its
# own session and is still alive when the installer terminates.
# Why it matters: If you hang out of your Termux session, closing Termux (or
# closing the adb session) the mobile is left without a daemon.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_05_daemon_detached_from_termux() {
  _b_write_live_fake_daemon
  _b_rebuild_bundle "$L/fake-megadaemon-core" || mal "no se pudo rehacer el bundle"
  REAL_SETSID=0
  _b_use_real_setsid && REAL_SETSID=1
  correr_instalador --instalar --sin-telemetria
  # (a) el lanzamiento pasó por el `setsid` de la caja (su marcador de PIDs)
  comprobar "el daemon se lanzó a través de setsid" \
    grep -q '^429999$' "$LAB_PROC/megadaemon-core.pids"
  # (b) the daemon announces ITSELF in the log (its own PID): the PID comes
  #     from there and NOT from `pgrep -f`, which matches EVERY process whose
  #     command line holds "megadaemon-core cockpit": the daemons of the
  #     OTHER scenarios running in parallel AND the short-lived ones that the
  #     lab fake starts and drops right away (they live for milliseconds, so
  #     `/proc/<pid>/stat` can already be gone when it is read: that was the
  #     race that made this scenario red in CI).
  PID=""
  if espera_linea 'PID=' "$LOG" 5; then
    PID=$(_b_pid_from_log)
  else
    mal "el daemon no llegó a anotar su PID"
  fi
  # the process is still alive AFTER the installer has finished
  comprobar "el daemon sigue vivo tras terminar el instalador" \
    _b_process_alive "$PID"
  # (c) if there was real setsid: the daemon is head of its own session
  #     (SID == PID) ⇒ no tiene terminal de control ⇒ sobrevive a Termux.
  #     The check is ONE single command: an `&&` in the argument list would
  #     only run the first test, and the second one would escape to the caller
  #     as a bare command (its verdict would be lost).
  if [ "$REAL_SETSID" = "1" ]; then
    comprobar "el daemon es jefe de su propia sesión (desacoplado)" \
      _b_is_session_leader "$PID"
  else
    omitir "no hay setsid(1) real: no se puede medir la sesión del daemon"
  fi
  # cleanup: kill THIS scenario's daemon (the PID it announced), never the
  # "head -1" of a `pgrep -f`: that would take down a sibling scenario's
  # daemon and make B05 flaky in a parallel run.
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  return 0
}

# --- B06 ---------------------------------------------------------------------
# Qué prueba: el daemon se lanza con `< /dev/null` (no hereda la stdin).
# Why it matters: If you inherit the stdin from the session, the adb session stays
# hanging waiting for the daemon to close the entry.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_06_daemon_stdin_is_dev_null() {
  _b_write_live_fake_daemon
  _b_rebuild_bundle "$L/fake-megadaemon-core" || mal "no se pudo rehacer el bundle"
  printf 'esta-linea-no-debe-leer-nadie\n' > "$L/stdin.instalador"
  _b_run_installer_with_stdin "$L/stdin.instalador" --instalar --sin-telemetria
  espera_linea 'STDIN=' "$LOG" 5 || mal "el daemon no llegó a anotar su stdin"
  log_mensaje "el daemon se lanzó con la stdin en /dev/null" 'STDIN=/dev/null'
  no_log_mensaje "el daemon NO heredó la stdin del instalador" \
    "STDIN=$L/stdin.instalador"
  # cleanup: kill THIS scenario's daemon (the PID it announced in the log),
  # never the "head -1" of a `pgrep -f`: that one also matches the daemons of
  # the OTHER scenarios running in parallel, so it could kill a sibling daemon
  # and make B05 flaky in a parallel run.
  PID=""
  if espera_linea 'PID=' "$LOG" 5; then
    PID=$(_b_pid_from_log)
  fi
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  return 0
}

# --- B07 ---------------------------------------------------------------------
# Qué prueba: la salida del daemon va a `daemon.log` en el ESTADO.
# Why it matters: that log is what root reads from Drive when the mobile
# does not respond; If it stays in the volatile prefix, it is lost
#            reiniciar.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_07_daemon_log_in_state() {
  correr_instalador --instalar --sin-telemetria
  espera_linea 'daemon simulado' "$ST/daemon.log" 5 \
    || mal "el daemon no escribió en daemon.log"
  comprobar "daemon.log está en el estado" [ -s "$ST/daemon.log" ]
  comprobar "daemon.log NO está en la raíz del prefijo" [ ! -f "$PRE/daemon.log" ]
}

# --- B08 ---------------------------------------------------------------------
# Qué prueba: el cloudflared escribe su log en `tunnel.log`, en el ESTADO
#            persistente (no en `/data/local/tmp`).
# Why it matters: the watchdog and the installer read that log; if it is in the
# volatile zone, when restarting the quick tunnel URL is lost.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_08_tunnel_log_in_state() {
  # The "down" tunnel: the log exists but WITHOUT URL (so the URL that appears
  # then only the cloudflared that launched the
  # instalador).
  TUNEL=caido
  rm -f "$ST/tunnel.url"
  printf '2024-01-01T00:00:00Z INF |  arrancando...\n' > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria
  espera_linea 'trycloudflare\.com' "$ST/tunnel.log" 5 \
    || mal "el cloudflared no escribió en el log del túnel"
  comprobar "tunnel.log está en el estado persistente" [ -f "$ST/tunnel.log" ]
  comprobar "tunnel.log NO está en la raíz del prefijo" [ ! -f "$PRE/tunnel.log" ]
  contiene "el log del túnel tiene la URL del quick tunnel" "$ST/tunnel.log" \
    'https://[a-z0-9.-]+\.trycloudflare\.com'
}

# =============================================================================
# B09-B14: THE TUNNEL AND THE WATCHDOG (DO NOT RELAUNCE WHAT IS ALREADY LIVE)
# =============================================================================

# --- B09 ---------------------------------------------------------------------
# What a test: if there is already a live cloudflared, the installer DOES NOT relaunch it.
# Why it matters: Blind relaunching generates a new hostname ⇒ the fleet
# she goes blind.  It is the most expensive bug in the script.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_09_live_tunnel_is_not_restarted() {
  CLOUDFLARED=1
  touch "$LAB_PROC/cloudflared.vivo"
  ANTES=$(wc -l < "$ST/tunnel.log" 2>/dev/null || echo 0)
  correr_instalador --instalar --sin-telemetria
  DESPUES=$(wc -l < "$ST/tunnel.log" 2>/dev/null || echo 0)
  salida_mensaje "dijo que hay un cloudflared vivo" 'hay un cloudflared vivo: no lo relanzo'
  comprobar "el cloudflared NO se relanzó (su log no creció)" \
    [ "$DESPUES" = "$ANTES" ]
}

# --- B10 ---------------------------------------------------------------------
# What a test: if there is NO cloudflared, the installer launches it.
# Why it matters: without cloudflared there is no tunnel ⇒ the mobile is unreachable
# from outside and the channel cannot be published.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_10_missing_tunnel_is_started() {
  TUNEL=caido
  rm -f "$ST/tunnel.url"
  printf '2024-01-01T00:00:00Z INF |  arrancando...\n' > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria
  comprobar "el instalador lanzó el cloudflared" [ -f "$LAB_PROC/cloudflared.vivo" ]
  contiene "el cloudflared publicó su URL en el log del túnel" "$ST/tunnel.log" \
    'https://[a-z0-9.-]+\.trycloudflare\.com'
}





# =============================================================================
# B15-B22: THE TUNNEL LIFE CYCLE
# =============================================================================

# --- B15 ---------------------------------------------------------------------
# Qué prueba: el instalador extrae la URL del quick tunnel del `tunnel.log`.
# Why it matters: that URL is the only data that makes the mobile reachable;
# Without it the channel is published empty.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_15_url_extracted_from_tunnel_log() {
  TUNEL=caido
  rm -f "$ST/tunnel.url"
  printf '2024-01-01T00:00:00Z INF |  arrancando...\n' > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria
  # The laboratory does NOT provide any URL: the only source is the log that
  # escribió el cloudflared.
  comprobar "se escribió tunnel.url" [ -s "$ST/tunnel.url" ]
  contiene "la URL salió del log del túnel" "$ST/tunnel.url" \
    'https://[a-z0-9.-]+\.trycloudflare\.com'
}

# --- B16 ---------------------------------------------------------------------
# Qué prueba: el instalador escribe `tunnel.url` en el ESTADO.
# Por qué importa: el daemon lee ese fichero (`channel.rs`): sin él,
#            `telemetria listo` nunca es true y el canal queda vacío.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_16_tunnel_url_written_in_state() {
  correr_instalador --instalar --sin-telemetria
  comprobar "hay tunnel.url en el estado" [ -s "$ST/tunnel.url" ]
  contiene "tunnel.url tiene la URL del túnel" "$ST/tunnel.url" \
    'https://[a-z0-9.-]+\.trycloudflare\.com'
}

# --- B17 ---------------------------------------------------------------------
# Qué prueba: el instalador escribe TAMBIÉN `tunnel.url` en el prefijo.
# Why it matters: that is the file that the watchdog reads (LOG_DIR/tunnel.url)
# and the boot supervisor: without it, the watchdog believes that the tunnel
# is dead and relaunches it every 60 seconds.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_17_tunnel_url_written_in_prefix() {
  correr_instalador --instalar --sin-telemetria
  comprobar "hay tunnel.url en el prefijo" [ -s "$PRE/tunnel.url" ]
  contiene "el tunnel.url del prefijo tiene la URL" "$PRE/tunnel.url" \
    'https://[a-z0-9.-]+\.trycloudflare\.com'
}

# --- B18 ---------------------------------------------------------------------
# Qué prueba: `tunnel.url` queda con permisos 644.
# Why it matters: It is read by the daemon, which may not be root; with 600 the
# cell phone remains without a channel even if everything else is fine.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_18_tunnel_url_mode_644() {
  TUNEL=caido
  rm -f "$ST/tunnel.url"
  printf '2024-01-01T00:00:00Z INF |  arrancando...\n' > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria
  comprobar "tunnel.url existe" [ -f "$ST/tunnel.url" ]
  comprobar "tunnel.url queda con permisos 644" \
    [ "$(stat -c '%a' "$ST/tunnel.url" 2>/dev/null)" = "644" ]
}

# --- B19 ---------------------------------------------------------------------
# What test: The health-check probes the tunnel URL with the daemon.
# Why it matters: Polling goes through the daemon (not curl, which doesn't exist in
# the mobile) and is what distinguishes 401 (alive) from 530 (dead).
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_19_health_check_probes_tunnel_with_daemon() {
  correr_instalador --instalar --sin-telemetria
  log_mensaje "el daemon sondó la URL del túnel" \
    'invocacion: telemetria sonda https://'
  salida_mensaje "anunció que el móvil es alcanzable" 'LISTO: el móvil es alcanzable'
}

# --- B20 ---------------------------------------------------------------------
# What proof: a 401/403 counts as a LIVE tunnel (the daemon answers, but
# asks for credential).
# Why it matters: It's the watchdog and installer's criteria: kill the
# tunnel for an expired credential changes the hostname and blinds
#            la flota.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_20_http_401_counts_as_alive() {
  correr_instalador --instalar --sin-telemetria
  # The daemon probe fails (HEALTH=ko) and the tunnel responds 401: the only one
  # path left is the HTTP code.
  _b_wrap_curl_401 || mal "no se pudo envolver el curl de mentira"
  HEALTH=ko
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "el túnel con 401 cuenta como VIVO" 'el túnel responde'
  salida_mensaje "el diagnóstico enseñó el código 401" 'código 401'
}

# --- B21 ---------------------------------------------------------------------
# What test: if there is no URL in the log, the installer WARNS ("the
#            URL del túnel") en vez de callarse.
# Why it matters: A silence leaves the user thinking everything was fine
# while the cell phone remains unreachable.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_21_missing_url_is_reported() {
  TUNEL=sin-url
  rm -f "$ST/tunnel.url" "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria --timeout=30
  salida_mensaje "avisó de que no encontró la URL del túnel" \
    'no se encontró la URL del túnel'
}

# --- B22 ---------------------------------------------------------------------
# Qué prueba: con `--timeout=30` el instalador termina antes de 60 s.
# Why it matters: The user pastes a line and stares at the screen;
# The installer cannot wait minutes for the tunnel.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_22_installer_finishes_within_timeout() {
  TUNEL=sin-url
  rm -f "$ST/tunnel.url" "$ST/tunnel.log"
  T0=$(date +%s)
  correr_instalador --instalar --sin-telemetria --timeout=30
  T1=$(date +%s)
  ELAPSED=$((T1 - T0))
  comprobar "el instalador terminó en menos de 60 s (tardó ${ELAPSED}s)" \
    [ "$ELAPSED" -lt 60 ]
  comprobar "el instalador no se quedó colgado" [ "$CODIGO" = "0" ]
}

# =============================================================================
# B23-B29: IDEMPOTENCIA Y `--force`
# =============================================================================

# --- B23 ---------------------------------------------------------------------
# What a test: the 2nd run detects that it is already healthy and says "I don't touch anything."
# Why it matters: It's the shortcut that avoids the most expensive bug (reinstall and
# change the hostname on each rerun).
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_23_second_run_detects_healthy() {
  correr_instalador --instalar --sin-telemetria
  correr_instalador --instalar --sin-telemetria
  comprobar "la 2ª ejecución sale con 0" [ "$CODIGO" = "0" ]
  salida_mensaje "detectó que ya estaba sano" 'no toco nada'
}

# --- B24 ---------------------------------------------------------------------
# What proof: the 2nd run does NOT change the tunnel URL.
# Why it matters: If the URL changes, the fleet that had the old URL is left
# blind even if the phone is perfect.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_24_second_run_keeps_url() {
  correr_instalador --instalar --sin-telemetria
  URL1=$(cat "$ST/tunnel.url" 2>/dev/null)
  correr_instalador --instalar --sin-telemetria
  URL2=$(cat "$ST/tunnel.url" 2>/dev/null)
  comprobar "la URL del túnel NO cambió" [ -n "$URL1" ] && [ "$URL1" = "$URL2" ]
}

# --- B25 ---------------------------------------------------------------------
# Qué prueba: la 2ª ejecución NO reinstala el binario (no deja un `.prev`).
# Why it matters: reinstalling the binary while it runs is just the thing to do
# leave the mobile with the daemon halfway.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_25_second_run_does_not_reinstall() {
  correr_instalador --instalar --sin-telemetria
  BIN1=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  correr_instalador --instalar --sin-telemetria
  BIN2=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  comprobar "el binario NO se reinstaló" [ "$BIN1" = "$BIN2" ]
  comprobar "no dejó un .prev (no reinstaló)" [ ! -f "$PRE/megadaemon-core.prev" ]
}

# --- B26 ---------------------------------------------------------------------
# Qué prueba: `--force` reinstala aunque el móvil esté sano.
# Why it matters: it is the hatch escape for when the user knows there is
#            que actualizar; si no reinstala, `--force` no sirve de nada.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_26_force_reinstalls_healthy_phone() {
  correr_instalador --instalar --sin-telemetria
  correr_instalador --instalar --sin-telemetria --force
  no_salida_mensaje "no usó el atajo de idempotencia" 'no toco nada'
  salida_mensaje "reinstaló el binario" 'binario instalado'
  comprobar "dejó el respaldo del binario anterior" \
    [ -f "$PRE/megadaemon-core.prev" ]
}

# --- B27 ---------------------------------------------------------------------
# Qué prueba: `--force` con el túnel CAÍDO repara el túnel (relanza el
#            cloudflared y vuelve a tener URL).
# Why it matters: a dead tunnel with lost URL leaves mobile
# unattainable; the installer has to fix it, not only
#            avisar.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_27_force_repairs_dead_tunnel() {
  correr_instalador --instalar --sin-telemetria
  # The tunnel goes down: cloudflared dies and the URL and its log are lost.
  rm -f "$ST/tunnel.url" "$LAB_PROC/cloudflared.vivo"
  printf '2024-01-01T00:00:00Z INF |  arrancando...\n' > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria --force
  no_salida_mensaje "no usó el atajo de idempotencia" 'no toco nada'
  comprobar "relanzó el cloudflared" [ -f "$LAB_PROC/cloudflared.vivo" ]
  comprobar "volvió a escribir la URL del túnel" [ -s "$ST/tunnel.url" ]
  salida_mensaje "el túnel vuelve a responder" 'el túnel responde'
}

# --- B28 ---------------------------------------------------------------------
# Qué prueba: sin `tunnel.url` NO hay atajo de idempotencia (reinstala).
# Why it matters: If the shortcut were applied with the missing URL, the installer
# It would leave the cell phone without a tunnel and without warning.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_28_no_url_no_idempotency_shortcut() {
  correr_instalador --instalar --sin-telemetria
  rm -f "$ST/tunnel.url"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "no usó el atajo de idempotencia" 'no toco nada'
  salida_mensaje "reinstaló el binario" 'binario instalado'
  comprobar "dejó el respaldo del binario anterior" \
    [ -f "$PRE/megadaemon-core.prev" ]
}

# --- B29 ---------------------------------------------------------------------
# What a test: without binary installed there is NO shortcut (actually install).
# Why it matters: the shortcut can only exist if there is binary; yes
# applied without it, the mobile would be left without a daemon.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_29_no_binary_no_idempotency_shortcut() {
  correr_instalador --instalar --sin-telemetria
  rm -f "$PRE/megadaemon-core"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "no usó el atajo de idempotencia" 'no toco nada'
  salida_mensaje "instaló el binario de verdad" 'binario instalado'
  comprobar "el binario volvió a estar instalado" ejecutable "$PRE/megadaemon-core"
}

# =============================================================================
# B30-B36: EL `--diagnostico`
# =============================================================================

# --- B30 ---------------------------------------------------------------------
# What test: The diagnostic counts live daemons (DAEMONS=1 ⇒
#            "daemons en el sistema: 1").
# Why it matters: It's the number that root looks at in Drive to see if the
# mobile has one, several or none.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_30_diagnostic_counts_daemons() {
  DAEMONS=1
  fijar_pids megadaemon-core 424242
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "contó el daemon vivo" 'daemons en el sistema: 1'
}

# --- B31 ---------------------------------------------------------------------
# What test: The diagnostic detects that the process is running an OLD binary
# (the binary on disk is newer than the process boot) and
# warns that it must be restarted.
# Why it matters: Without that prompt, root sees "everything is fine" with a daemon that
# It has been running the code previous to the one installed for days.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_31_diagnostic_detects_old_binary() {
  preparar_lab
  # MEASURED (2026-11-27): This cannot depend on a real process.  In it
  # runner del CI el `sleep` es el binario MULTICALL de coreutils (que muere
  # if argv[0] is not your program) and the result was not the same as
  # en local => el escenario era NO DETERMINISTA.  Ahora el /proc del
  # laboratory is SYNTHETIC (MD_STARTTIME = the startup; MD_EXE = the exe),
  # y se comprueban las DOS ramas:
  #   * el proceso arrancó ANTES de que el binario en disco cambiara =>
  # the daemon runs the OLD binary (it must be restarted);
  #   * el proceso arrancó DESPUES => el binario en servicio es el nuevo.
  DAEMONS=1
  preparar_lab
  # The daemon has to be INSTALLED (for its mtime to exist) and LIVE
  # (so that the diagnosis can look at it).
  correr_instalador --instalar --sin-telemetria
  MD_STARTTIME=100
  MD_EXE="$PRE/megadaemon-core"
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "detectó que el proceso corre el binario VIEJO" \
    'el proceso corre el binario VIEJO'
  # La otra rama: el proceso arrancó despues del binario => esta al dia.
  MD_STARTTIME=99999999999
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "con el proceso posterior, el binario en servicio es el nuevo" \
    'binario en servicio = binario en disco'
  return 0
}

# --- B32 ---------------------------------------------------------------------
# What test: The diagnostic says "NOT INSTALLED" if there is no binary.
# Why it matters: it is the answer that root needs to avoid losing the
# time looking for a problem that is not there.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_32_diagnostic_says_not_installed() {
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "dijo que el daemon no está instalado" 'NO INSTALADO'
}

# --- B33 ---------------------------------------------------------------------
# What test: The diagnostic shows the size of the binary in bytes.
# Why it matters: A 13 MB binary and a 4 KB binary are symptoms of a
# bundle broken; The size gives it away at a glance.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_33_diagnostic_shows_binary_size() {
  correr_instalador --instalar --sin-telemetria
  TAM=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "mostró el tamaño del binario en bytes" "\($TAM B, sha16"
}

# --- B34 ---------------------------------------------------------------------
# What test: The diagnostic shows the sha16 of the binary (identifier, not
#            secreto).
# Why it matters: it is what allows the root to know if the mobile has the
# version you think you have, without asking for the entire binary.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_34_diagnostic_shows_binary_sha16() {
  correr_instalador --instalar --sin-telemetria
  SHA16=$(sha256sum "$PRE/megadaemon-core" 2>/dev/null | cut -c1-16)
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "mostró el sha16 del binario" "sha16 $SHA16"
}

# --- B35 ---------------------------------------------------------------------
# What test: the diagnostic shows the free space in the prefix.
# Why it matters: without a site, the mobile installs and then does not start ANYTHING; he
# number in the diagnosis is what says if it needs to be released.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_35_diagnostic_shows_free_space() {
  ESPACIO_MB=1234
  _b_fake_df_mb 1234
  correr_instalador --instalar --sin-telemetria
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "mostró el espacio libre del prefijo" '1234 MB'
}

# --- B36 ---------------------------------------------------------------------
# What test: the diagnostic dumps the last lines of daemon.log,
#            tunnel.log y tunnel-watchdog.log.
# Why it matters: it is what root reads when the phone does not respond: without
# the logs, only speculation remains.
# MEASURED/NOT MEASURED: MEASURED 2026-11-27 (laboratorio falso del banco).
caso_b_36_diagnostic_dumps_last_log_lines() {
  correr_instalador --instalar --sin-telemetria
  printf 'linea vieja\nlinea media\nULTIMA daemon.log\n' >> "$ST/daemon.log"
  printf 'linea vieja\nULTIMA tunnel.log\n' >> "$ST/tunnel.log"
  printf 'linea vieja\nULTIMA tunnel-watchdog.log\n' >> "$ST/tunnel-watchdog.log"
  correr_instalador --diagnostico --sin-telemetria
  salida_mensaje "volcó las últimas líneas de daemon.log" 'ULTIMA daemon\.log'
  salida_mensaje "volcó las últimas líneas de tunnel.log" 'ULTIMA tunnel\.log'
  salida_mensaje "volcó las últimas líneas de tunnel-watchdog.log" \
    'ULTIMA tunnel-watchdog\.log'
}

# --- B37 ---------------------------------------------------------------------
# Qué prueba: el supervisor CANONICO se queda vivo y su COPIA (`.bak`) se
#            mata; ademas, el FICHERO de la copia se borra de `service.d`.
# Why it matters: Magisk runs EVERYTHING that is executable on
#            /data/adb/service.d => una copia del supervisor = un supervisor
# MORE at each start, which relaunched the legacy tunnel against the
# 8765 (without listener) and fought with the canonical (measured in the
#            movil: 70 s / 133 s alternados).  Matar el proceso NO basta: el
# file closes it again on the next boot.
#            Y "dejar el mas antiguo" es ERROR: la copia `.bak` se creo al
#            actualizar, asi que es MAS ANTIGUA que el canonico => se
#            quedaba el malo y se mataba el bueno.
# MEASURED/NOT MEASURED: MEASURED 2026-11-28 (laboratorio falso del banco).
caso_b_37_el_supervisor_canonico_se_queda() {
  SUPERVISORS=2; DAEMONS=1; HEALTH=ok; TUNEL=ok
  preparar_lab
  # The argv of the two supervisors: the canonical one and its .bak copy.
  fijar_pids 99-megadaemon.sh 424342 424343
  fijar_argv 424342 "sh" "$SVC/99-megadaemon.sh"
  fijar_argv 424343 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  # And copy it to the disk (Magisk would execute it in the boot).
  printf '#!/bin/sh\nexit 0\n' > "$SVC/99-megadaemon.sh.bak-50k"
  chmod 755 "$SVC/99-megadaemon.sh.bak-50k"
  correr_instalador --instalar --sin-telemetria
  guardar_salida b37
  # 1) the canonical is still alive.
  comprobar "el supervisor canonico sigue vivo" \
    grep -qx 424342 "$LAB_PROC/99-megadaemon.sh.pids"
  # 2) the copy does NOT (and the installer says so).
  verificar "el supervisor NO canonico esta muerto" \
    grep -qx 424343 "$LAB_PROC/99-megadaemon.sh.pids"
  salida_mensaje "el instalador avisa del supervisor NO canonico" \
    'supervisor NO canonico eliminado'
  # 3) the copy FILE is deleted from service.d (if not, it returns).
  verificar "la copia .bak se borro de service.d" \
    test -e "$SVC/99-megadaemon.sh.bak-50k"
  # 4) y los 4 canonicos siguen ahi.
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    comprobar "$f sigue en service.d" test -f "$SVC/$f"
  done
}

# --- B38 ---------------------------------------------------------------------
# Qué prueba: el instalador NO se niega a instalar porque el `df` diga 0 MB
# when the shell puts NOISE into its output.
# Why it matters: MEASURED (2026-11-29, mobile, 4th round) the Android shell
#            (mksh) escribe "fc: history functions not available" al salir de
# each subshell; that text goes into the OUTPUT of the substitutions
#            de comando, y como la medida cogia "la ultima linea" de `df`,
#            la ultima linea era el RUIDO => "0 MB libres" con 32 GB de
#            verdad => "ERROR: no hay sitio para instalar (hacen falta 50 MB)"
#            => el movil se quedaba con el binario VIEJO, sin instalar nada.
# MEASURED/NOT MEASURED: MEASURED 2026-11-29 (laboratorio falso del banco).
caso_b_38_el_instalador_no_dice_cero_mb_con_ruido() {
  local kb=$(( 32681 * 1024 ))
  rm -f "$TBR/df"
  cat > "$TBR/df" <<EOF
#!/bin/sh
# lying df WITH NOISE: Android shell writes this on exit every
# subshell y se cuela en la salida.
printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n'
printf '/dev/fake $kb 1024 $kb 50%% /data/adb\n'
printf 'shell history functions 0 0 0\n'
printf '/data/adb/megadaemon/state/oneliner.sh[1984]: fc: history functions not available\n'
exit 0
EOF
  chmod 755 "$TBR/df"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que no hay sitio (el df trae ruido)" \
    'no hay sitio para instalar'
  salida_mensaje "el instalador midio el espacio real (32681 MB)" \
    '32681 MB'
}

# --- B39 ---------------------------------------------------------------------
# What proof: if the space CANNOT be MEASURED, the installer does NOT refuse to
#            instalar (que sea el `tar` quien diga la verdad).
# Why it matters: MEASURED (2026-11-29, mobile, 4th round) the verification of
# space returned "0 MB" with 32 GB of truth and the installer
#            abortaba con "no hay sitio para instalar" => el movil se quedaba
# with the OLD binary.  With the unreliable measurement, the installation
#            debe INTENTARSE igual.
# MEASURED/NOT MEASURED: MEASURED 2026-11-29 (laboratorio falso del banco).
caso_b_39_si_no_se_puede_medir_el_espacio_se_instala_igual() {
  rm -f "$TBR/df"
  cat > "$TBR/df" <<EOF
#!/bin/sh
# Lie df that does NOT return anything: the measurement is impossible.
exit 0
EOF
  chmod 755 "$TBR/df"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que no hay sitio (no se pudo medir)" \
    'no hay sitio para instalar'
  if existe "$PRE/megadaemon-core"; then
    ok "el instalador instalo el binario (la medida no fiable no bloquea)"
  else
    mal "el instalador NO instalo el binario (la medida no fiable bloqueo)"
  fi
}

# --- B40 ---------------------------------------------------------------------
# Qué prueba: el instalador funciona AUNQUE `sh -c` esté roto.
# Why it matters: MEASURED (2026-11-29, mobile, 5th round) the orders that
#            pasaban por `sh -c` fallaban: `df` salia VACIO (=> "quedan 0 MB
#            libres"), el `cp` del respaldo no hacia nada y el `tar` no
#            extraia el bundle ("no se pudo extraer el bundle").  En cambio
# DIRECT script calls (curl, sha256sum, mktemp) YES
#            funcionaban => el eslabon roto era el hijo `sh -c`.  Con root,
#            `r()` ahora ejecuta en este shell (sin hijo).
# MEASURED/NOT MEASURED: MEASURED 2026-11-29 (laboratorio falso del banco).
caso_b_40_el_instalador_funciona_sin_sh_c() {
  local REALSH
  REALSH=$(command -v sh)
  rm -f "$TBR/sh"
  cat > "$TBR/sh" <<EOF
#!/bin/sh
# \`sh -c\` ROTO (como en el movil el 2026-11-29); todo lo demas funciona.
case "\$1" in
  -c*) echo "sh: -c no disponible (simulado)" >&2; exit 127 ;;
esac
exec $REALSH "\$@"
EOF
  chmod 755 "$TBR/sh"
  correr_instalador --instalar --sin-telemetria
  if existe "$PRE/megadaemon-core"; then
    ok "el instalador instalo el binario sin necesitar 'sh -c'"
  else
    mal "el instalador NO instalo el binario ('sh -c' roto lo bloqueo)"
  fi
  no_salida_mensaje "el instalador NO dice que no hay sitio" 'no hay sitio para instalar'
  no_salida_mensaje "el instalador NO dice que no se pudo extraer" \
    'no se pudo extraer el bundle'
}
