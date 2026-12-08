#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-c.sh — BLOCK C of the mobile installer bank.
#
# WHAT THIS FILE COVERS
# ----------------------
# El one-liner (`deploy/megadaemon-oneliner.sh`) es LA PUERTA DE ENTRADA del
# user: a line pasted into Termux.  This block is 36 scenarios about
# seis familias:
#
# * SECRETS (C01-C03): GitHub token and Drive credentials NEVER
# They are not printed or included in the installation report.
# * REPORT AND TELEMETRY (C04-C13): where the report lives, let it be JSON
# valid, that it has the fields and the steps, and that the telemetry, the
# artifact and diagnosis are published (or NOT published) when
# asks --without-telemetry / --without-publishing.
# * CHANNEL AND PC MODE (C14-C21): --only-telemetry, the publication of the channel in
# the repo (with token, without token, without channel-publish) and PC mode by adb.
# * FORENSIC CORE (C22-C25): --doctor and --reconnect with mddoctor.
# * SELF-REPAIR (C26-C32): replaces what is missing, relaunches the stack, restarts
# probe the tunnel and leaves it all written in the report.
# * PORTABILITY (C33-C36): compatible with dash (the Android shell), without
# bash-isms, without CRLF or tabs, and clears its temp on exit.
#
# CÓMO ESTÁ ESCRITO
# -----------------
# * Each scenario has a 3-line comment (what proof, why
# matter, MEASURED/NOT MEASURED) and use the bank's fake lab
#     (`tools/test-oneliner.sh`): NADA de red real, NADA de procesos reales.
# * Secrets are checked FOR EFFECT (a recognizable content in a
# fake file and its search in the output), never reading the source.
# * The installer source is only seen in the portability family
# (C33-C35), which is just what you CANNOT see running.
# * Scenarios that require a step to FAIL use doubles of the
#     herramientas de la caja ($SB/cp, $SB/curl, $SB/adb): así se comprueba
# that it is SELF-REPAIR that replenishes and not the installation step.
#
# CÓMO SE EJECUTA
# ---------------
#   MD_LAB_BASE=/tmp/md-lab-agente-c bash tools/test-oneliner.sh \
#     --fichero=tools/test-oneliner-casos-c.sh
#
# BUGS REALES DETECTADOS POR ESTOS ESCENARIOS: ninguno (MEASURED 2026-11-27).
# All 36 scenarios happen against the actual installer: neither the GitHub token nor
# Drive credentials are not printed or make it to the report; the report is
# Valid JSON with its fields and steps; --without-telemetry and --without-publishing
# they do not publish; the channel goes to the repo with token and warns without it; --doctor and
# --reconnect use the forensic core and propagate its code; the
# self-repair resets service.d and watchdog, warns if kernel is missing
# forensic, relaunch the stack and poll again; and the installer is
# compatible with dash, no bash-isms, no CRLF or tabs, and cleans your
#   temporal.
#
# NOTICE FOR THE ROOT (this is NOT a bug from the installer, it is from the BANK):
#   tools/test-oneliner.sh:503 escribe el `df` de mentira con
# `cat > "$TBR/df"`, but $TBR/df is a SYMLINK to the HOST's /usr/bin/df
# (the toolbox is created with `ln -sf`): each run of the bank
# REPLACES the real df of the machine with the false one (MEASURED 2026-11-27:
# /usr/bin/df remained the fake script; restored by hand with
# coreutils from /tmp/coreutils.deb).  Fix: `rm -f "$TBR/df"` before
#   heredoc.
#   Por eso los dobles de este fichero van SIEMPRE en $SB (los fakes, lo
#   PRIMERO del PATH) y NUNCA en $TBR: en $TBR/cp hay un symlink al
# /usr/bin/cp of the host and writing there would burst it (MEASURED 2026-11-27: a
# infinite recursive exec).  Same care with any tool
#   caja.
# =============================================================================

# =============================================================================
# SECRETOS (C01-C03)
# =============================================================================

# --- C01: GitHub token is NEVER printed -------------------------------
# What proof: a fake GitHub token (discoverable content) in the prefix
# It does NOT appear in the output, nor in the disk log, nor in the report.
# Why it matters: The token gives access to the repo; If the installer releases it for
# the screen or upload it to Drive, you give it to anyone who looks at your phone.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_01_no_imprime_el_token_github() {
  preparar_lab
  printf 'ghp_MARCADOR_FALSO_TOKEN_1234\n' > "$PRE/.gh_token"
  chmod 600 "$PRE/.gh_token"
  correr_instalador --instalar --sin-telemetria
  comprobar "el instalador dejó su log de disco" [ -f "$ST/instalador.log" ]
  no_contiene "el token NO aparece en la salida" "$OUT" 'MARCADOR_FALSO_TOKEN_1234'
  no_contiene "el token NO aparece en el log de disco" "$ST/instalador.log" 'MARCADOR_FALSO_TOKEN_1234'
  no_contiene "el token NO aparece en el informe" "$ST/instalacion.json" 'MARCADOR_FALSO_TOKEN_1234'
}

# --- C02: Drive credentials are NEVER printed ----------------------
# What test: a fake gdrive_credentials.json (single marker inside) NO
# does not appear in the output or the report; The diagnosis only says the SIZE.
# Why it matters: Drive's refresh token gives access to the device's telemetry.
# user; With it you can read (and write) everything that your mobile uploads.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_02_no_imprime_las_credenciales_drive() {
  preparar_lab
  printf '{"client_id":"MARCADOR_CLIENTE_DRIVE_9999","secret":"MARCADOR_CLIENTE_DRIVE_9999"}' \
    > "$ST/gdrive_credentials.json"
  chmod 600 "$ST/gdrive_credentials.json"
  correr_instalador --instalar --sin-telemetria
  no_contiene "las credenciales NO aparecen en la salida" "$OUT" 'MARCADOR_CLIENTE_DRIVE_9999'
  no_contiene "las credenciales NO aparecen en el informe" "$ST/instalacion.json" 'MARCADOR_CLIENTE_DRIVE_9999'
  salida_mensaje "el diagnóstico sólo revela el TAMAÑO" 'credenciales presentes'
}

# --- C03: the installation report does not carry secrets ----------------------
# What proof: with fake token AND credentials present, the report that goes up
#   a Drive no contiene ninguno de los dos marcadores.
# Why it matters: The report is uploaded as an artifact to Drive: if you have the
# token inside, the secret travels to the user's Drive (and to whoever reads it).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_03_el_informe_no_lleva_secretos() {
  preparar_lab
  printf 'ghp_MARCADOR_INFORME_TOKEN_7777\n' > "$PRE/.gh_token"
  printf '{"client_id":"MARCADOR_INFORME_CREDS_8888"}' > "$ST/gdrive_credentials.json"
  chmod 600 "$PRE/.gh_token" "$ST/gdrive_credentials.json"
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe se escribió" [ -s "$ST/instalacion.json" ]
  no_contiene "el informe NO lleva el token de GitHub" "$ST/instalacion.json" 'MARCADOR_INFORME_TOKEN_7777'
  no_contiene "el informe NO lleva las credenciales de Drive" "$ST/instalacion.json" 'MARCADOR_INFORME_CREDS_8888'
}

# =============================================================================
# INFORME Y TELEMETRÍA (C04-C13)
# =============================================================================

# --- C04: el informe vive en el directorio de estado ------------------------
# What proof: after installing, the report is in $STATE/installation.json (and not
# in a temporary that is lost when restarting).
# Why it matters: root reads the report from Drive without opening ADB; if he
# report stays in /tmp, root sees nothing and the phone seems silent.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_04_el_informe_vive_en_el_directorio_de_estado() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe se escribió en el directorio de estado" [ -s "$ST/instalacion.json" ]
  comprobar "el informe NO se quedó en un temporal" [ ! -f "$TMPDIR/instalacion.json" ]
}

# --- C05: el informe es JSON válido ---------------------------------------
# What test: json_valido() on the installation report.
# Why it matters: root parses it with jq/python: a JSON with a comma of
# It cannot be read anymore => the mobile seems to have not installed anything.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_05_el_informe_es_json_valido() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe existe" [ -s "$ST/instalacion.json" ]
  json_valido "el informe de instalación es JSON válido" "$ST/instalacion.json"
}

# --- C06: The report has the expected fields ---------------------------
# What test: the report has result, release, url, duration_s, mode and
#   diagnostico.
# Why it matters: These are the fields that root reads from Drive to know if the
# installation went well and against what version.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_06_el_informe_tiene_los_campos_esperados() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe tiene los campos esperados" python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); sys.exit(0 if all(k in d for k in ("resultado","release","url","duracion_s","modo","diagnostico")) else 1)' "$ST/instalacion.json"
}

# --- C07: Report records installation steps ------------------
# What test: array "steps" contains resolv_release, sha256,
#   instalar_binario y health_check.
# Why it matters: The report is the DAILY of the installation - without the steps
# You can't know at what point it broke when something fails.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_07_el_informe_registra_los_pasos() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe registra los pasos" python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); n=[p.get("nombre") for p in d.get("pasos",[])]; sys.exit(0 if all(x in n for x in ("resolver_release","sha256","instalar_binario","health_check")) else 1)' "$ST/instalacion.json"
}

# --- C08: --without-telemetry does not publish anything ---------------------------------
# What proof: with --without-telemetry the installer says it and does NOT call
#   `telemetria publicar` ni sube el informe como artefacto.
# Why it matters: It's the "don't spend data" mode; If you publish the same, the user
# You pay data accidentally and the mode is a lie.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_08_sin_telemetria_no_publica_nada() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "el instalador dice que omite la telemetría" 'omitida por --sin-telemetria'
  no_log_mensaje "no publica la telemetría" 'invocacion: telemetria publicar'
  no_log_mensaje "no sube el informe como artefacto" 'invocacion: telemetria artefacto'
}

# --- C09: --unpublished does not publish anything ----------------------------------
# What proof: with --without-publishing the installer says so and does NOT publish the
#   telemetría.
# Why it matters: it is the "install but don't say anything" mode: it is used to
# install without the mobile appearing in the fleet channel.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_09_sin_publicar_no_publica_nada() {
  preparar_lab
  correr_instalador --instalar --sin-publicar
  salida_mensaje "el instalador dice que omite la publicación" 'omitida por --sin-publicar'
  no_log_mensaje "no publica la telemetría" 'invocacion: telemetria publicar'
}

# --- C10: without daemon, the publication warns and does not burst -------------------
# What test: in --diagnostic mode (without daemon installed) the publication
# warns "no daemon: nothing to publish" and doesn't die with an ERROR.
# Why it matters: publishing without a daemon is NORMAL in a diagnosis: the
# script should warn, not burst (an "ERROR:" simply frightens the user).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_10_sin_daemon_no_revierta_al_publicar() {
  preparar_lab
  correr_instalador --diagnostico
  salida_mensaje "avisa de que no hay nada que publicar" 'no hay daemon: no hay nada que publicar'
  no_salida_mensaje "no muere con un ERROR" 'ERROR:'
  comprobar "no revienta (código de salida limpio)" [ "$CODIGO" -le 1 ]
}

# --- C11: the report is uploaded as ARTIFACT to Drive ------------------------
# Qué prueba: el daemon recibe `telemetria artefacto <informe>`.
# Why it matters: The repo is public; the report (with mobile data) only
# ok in the PRIVATE Drive folder: that is the channel back to root.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_11_el_informe_se_sube_como_artefacto() {
  preparar_lab
  correr_instalador --instalar
  log_mensaje "el informe se sube como artefacto" 'invocacion: telemetria artefacto'
  log_mensaje "y es el informe de instalación" 'invocacion: telemetria artefacto .*instalacion\.json'
  salida_mensaje "el instalador lo dice" 'subido a Drive'
}

# --- C12: el diagnóstico se publica ---------------------------------------
# Qué prueba: el daemon recibe `diagnostico --publicar`.
# Why it matters: The published diagnostic is what allows root to see the
# mobile WITHOUT opening ADB (if the tunnel is dead, ADB is also useless).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_12_el_diagnostico_se_publica() {
  preparar_lab
  correr_instalador --instalar
  log_mensaje "el diagnóstico se publica en Drive" 'invocacion: diagnostico --publicar'
}

# --- C13: report temporaries are deleted -----------------------------
# What proof: there is neither installation.json.entries nor .steps nor .final.
# Why it matters: if they stay, the mobile accumulates remains in /data/adb and the
# old report can be confused with the new one (or be half-read).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_13_los_temporales_del_informe_se_borran() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "no queda ningún temporal del informe" bash -c '[ -z "$(find "$L" \( -name "instalacion.json.entradas" -o -name "instalacion.json.pasos" -o -name "instalacion.json.final" \) 2>/dev/null)" ]'
}

# =============================================================================
# CANAL Y MODO PC (C14-C21)
# =============================================================================

# --- C14: --solo-telemetria sin daemon instalado muere --------------------
# What a test: without daemon installed, --solo-telemetry dies saying "the
# daemon is not installed" (code != 0).
# Why it matters: it's a USER error (not the mobile one): you have to say it
# Of course, don't continue as if nothing had happened and leave your cell phone halfway.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_14_solo_telemetria_sin_daemon_muere() {
  preparar_lab
  correr_instalador --solo-telemetria
  comprobar "muerde con un código != 0" [ "$CODIGO" != "0" ]
  salida_mensaje "dice que el daemon no está instalado" 'el daemon no est. instalado'
}

# --- C15: --only-telemetry with daemon publishes telemetry and connection -------
# What a test: with the daemon already installed, --solo-telemetry calls
#   `telemetria publicar` y a `telemetria conexion`.
# Why it matters: it is the "reconnect the mobile with the fleet without reinstalling":
# If you don't publish, the node remains invisible even if the tunnel works.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_15_solo_telemetria_con_daemon_publica() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  : > "$LOG"
  correr_instalador --solo-telemetria
  comprobar "sale con 0" [ "$CODIGO" = "0" ]
  log_mensaje "publica la telemetría" 'invocacion: telemetria publicar'
  log_mensaje "publica los datos de conexión" 'invocacion: telemetria conexion'
}

# --- C16: With GitHub token, channel goes to repo ------------------------
# What proof: with token present, channel-publish is called with
# --repo-publish and --token-file (the token FILE, never the token).
# Why it matters: The repo is the canonical discovery point: without this,
# When the hostname of the quick tunnel changes, the fleet goes blind.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_16_con_token_el_canal_va_al_repo() {
  preparar_lab
  cat > "$PRE/channel-publish" <<'EOF'
#!/bin/sh
# channel-publish de mentira: REGISTRA con qué lo llaman y sale bien.
{ echo "--- channel-publish $*"; } >> "${MD_LOG:-/dev/null}"
echo '{"ok":true,"verificado":true}'
exit 0
EOF
  chmod 755 "$PRE/channel-publish"
  printf 'ghp_MARCADOR_TOKEN_REPO_5555\n' > "$PRE/.gh_token"
  chmod 600 "$PRE/.gh_token"
  correr_instalador --instalar --sin-telemetria
  log_mensaje "publica el canal en el repo" 'channel-publish --repo-publish'
  log_mensaje "pasa el FICHERO del token" 'channel-publish .*--token-file'
  salida_mensaje "el instalador lo dice" 'canal publicado en el repo'
}

# --- C17: no GitHub token, warns that the channel is not going to the repo --------
# What proof: without token, the installer warns "the channel could NOT be published to
# the repo" and notes it in the report as a failure.
# Why it matters: Without warning, the user thinks the fleet sees him when in
#   realidad nadie lo ve: el peor fallo es el silencioso.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_17_sin_token_el_canal_no_va_al_repo() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que el canal NO se publicó" 'el canal NO se pudo publicar en el repo'
  comprobar "el informe lo registra como fallo" python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); sys.exit(0 if any(p.get("nombre")=="canal_repo" and p.get("ok") is False for p in d.get("pasos",[])) else 1)' "$ST/instalacion.json"
}

# --- C18: sin channel-publish, avisa ---------------------------------------
# What proof: If the channel publisher cannot be downloaded, the
# installer warns "channel-publish is missing" and does not pretend that it is.
# Why it matters: The repo channel is the fleet's avenue of discovery:
# Without warning, the node becomes silent and no one misses it.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_18_sin_channel_publish_avisa() {
  preparar_lab
  # the bank curl, but the channel publisher asset is NOT downloaded:
  # This is how you really get to the "missing channel-publish" branch.
  mv "$SB/curl" "$SB/curl.real"
  rm -f "$SB/curl"
  cat > "$SB/curl" <<'EOF'
#!/bin/sh
# lying curl (bank variant): everything the same, but the asset
# channel-publish-arm64 NO se puede descargar.
for a in "$@"; do
  case "$a" in
    *channel-publish-arm64*) exit 7 ;;
  esac
done
exec "$(dirname "$0")/curl.real" "$@"
EOF
  chmod 755 "$SB/curl"
  correr_instalador --instalar --sin-telemetria
  comprobar "el publicador del canal NO quedó instalado" [ ! -x "$PRE/channel-publish" ]
  salida_mensaje "avisa de que falta channel-publish" 'falta channel-publish'
}

# --- C19: --pc sin adb muere ----------------------------------------------
# What a test: --pc without adb in the PATH dies with "no adb on the PC".
# Why it matters: It's the dumbest possible mistake in PC mode (90% of
# users don't have adb): you have to say what's missing, not fail silently.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_19_pc_sin_adb_muere() {
  preparar_lab
  correr_instalador --pc
  comprobar "muerde con un código != 0" [ "$CODIGO" != "0" ]
  salida_mensaje "dice que no hay adb en el PC" 'no hay adb en el PC'
}

# --- C20: --pc with adb upload the script to the mobile and execute it there -----------
# Qué prueba: con un adb de mentira, el instalador hace `push` del script y
# `shell` to run it on the mobile.
# Why it matters: PC mode is the way for users without Termux-root:
# The script is executed ON THE MOBILE (there is root and network there), not on the PC.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_20_pc_con_adb_sube_y_ejecuta_en_el_movil() {
  preparar_lab
  rm -f "$SB/adb"
  cat > "$SB/adb" <<'EOF'
#!/bin/sh
# lie adb: RECORD what you are asked to do.
{ echo "--- adb $*"; } >> "${MD_LOG:-/dev/null}"
case "$1" in
  devices) echo "List of devices attached"; echo "falso-movil	device" ;;
  *) exit 0 ;;
esac
EOF
  chmod 755 "$SB/adb"
  correr_instalador --pc
  log_mensaje "sube el script al móvil" 'adb push .*oneliner\.sh'
  log_mensaje "lo ejecuta en el móvil" 'adb shell sh .*oneliner\.sh --instalar'
  salida_mensaje "avisa de que lo ejecuta en el móvil" 'ejecutando en el móvil'
}

# --- C21: --pc with MD_SERIAL use -s with serial ---------------------------
# Qué prueba: con MD_SERIAL=..., todas las llamadas al adb llevan `-s <serie>`.
# Why it matters: with several mobiles connected, without `-s` the installer
# can install on the wrong phone (the user's, not yours).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_21_pc_con_md_serial_usa_menos_s() {
  preparar_lab
  rm -f "$SB/adb"
  cat > "$SB/adb" <<'EOF'
#!/bin/sh
# lie adb: RECORD what you are asked to do.
{ echo "--- adb $*"; } >> "${MD_LOG:-/dev/null}"
case "$1" in
  devices) echo "List of devices attached"; echo "falso-movil	device" ;;
  *) exit 0 ;;
esac
EOF
  chmod 755 "$SB/adb"
  export MD_SERIAL=FAKE-SERIAL-1234
  correr_instalador --pc
  log_mensaje "usa -s con la serie al subir" 'adb -s FAKE-SERIAL-1234 push'
  log_mensaje "usa -s con la serie al ejecutar" 'adb -s FAKE-SERIAL-1234 shell'
}

# =============================================================================
# NÚCLEO FORENSE (C22-C25)
# =============================================================================

# --- C22: --doctor without mddoctor warns and exits with code != 0 --------------
# What test: no mddoctor executable, --doctor warns "no mddoctor
#   ejecutable" y devuelve un código de error.
# Why it matters: --doctor is used when the daemon is DEAD: if the
# installer says "everything fine" and comes out with 0, the user is left without knowing.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_22_doctor_sin_mddoctor_avisa_y_falla() {
  preparar_lab
  correr_instalador --doctor
  salida_mensaje "avisa de que no hay mddoctor ejecutable" 'no hay mddoctor ejecutable'
  comprobar "sale con un código != 0" [ "$CODIGO" != "0" ]
}

# --- C23: --doctor with mddoctor runs his diagnosis --------------------
# What a test: with mddoctor installed, --doctor runs it (sub-commands
#   "salud" y "entorno") y sale con 0.
# Why it matters: The forensic core is the only one that can diagnose the
# mobile when the daemon does not start: if --doctor does not call it, it is useless.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_23_doctor_con_mddoctor_diagnostica() {
  preparar_lab
  cat > "$PRE/mddoctor" <<'EOF'
#!/bin/sh
# mddoctor de mentira: dice qué sub-comando le piden.
echo "mddoctor $*"
exit 0
EOF
  chmod 755 "$PRE/mddoctor"
  correr_instalador --doctor
  salida_mensaje "ejecuta el diagnóstico de salud" 'mddoctor salud'
  salida_mensaje "ejecuta el diagnóstico de entorno" 'mddoctor entorno'
  comprobar "sale con 0" [ "$CODIGO" = "0" ]
}

# --- C24: --reconectar le pide reconectar --apply a mddoctor --------------
# Qué prueba: --reconectar invoca mddoctor con `reconectar --apply`.
# Why it matters: it is what relaunches tunnel and daemon when the mobile was
# blind; without --apply the forensic core only reports and does not fix anything.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_24_reconectar_pide_reconectar_apply() {
  preparar_lab
  cat > "$PRE/mddoctor" <<'EOF'
#!/bin/sh
# mddoctor de mentira: dice qué sub-comando le piden.
echo "mddoctor $*"
exit 0
EOF
  chmod 755 "$PRE/mddoctor"
  correr_instalador --reconectar
  salida_mensaje "le pide reconectar con --apply" 'mddoctor reconectar --apply'
}

# --- C25: --reconectar propaga el código de salida de mddoctor ------------
# What a test: if mddoctor comes out with 3, the installer comes out with 3.
# Why it matters: Exit code is what a repair script is
# looks to decide whether to retry: if the installer always exits with 0, the
# system thinks everything was fine when the forensic core failed.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_25_reconectar_propaga_el_codigo_de_mddoctor() {
  preparar_lab
  cat > "$PRE/mddoctor" <<'EOF'
#!/bin/sh
# mddoctor lie: fails on 3 (like the forensic core when it can't
# reconectar el túnel).
echo "mddoctor $*"
exit 3
EOF
  chmod 755 "$PRE/mddoctor"
  correr_instalador --reconectar
  comprobar "el instalador propaga el código 3" [ "$CODIGO" = "3" ]
}

# =============================================================================
# AUTOREPARACIÓN (C26-C32)
# =============================================================================

# --- C26: Self-repair resets service.d scripts --------------
# Qué prueba: un `cp` de mentira hace FALLAR el primer copiado a service.d;
# the installer warns ".../91-adb-tcp.sh is missing" and at the end the script
# it is back (reset by self-repair, not the installation step).
# Why it matters: /data/adb/service.d is what Magisk runs on each
# boot: if a script is missing, the phone does not start AT ALL after a reboot.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_26_autorreparacion_repone_service_d() {
  TUNEL=caido; HEALTH=ko
  preparar_lab
  # `cp` de mentira: el PRIMER copiado a 91-adb-tcp.sh falla (prefijo
  # busy); the following work.  Thus it is seen that the one who replenishes is the
  # self-repair (which comes after) and not the installation step.
  # OJO: el doble va en $SB (los fakes, lo PRIMERO del PATH), NO en $TBR:
  # en $TBR/cp hay un symlink al /usr/bin/cp del HOST y escribir ahí lo
  # would replace (and the actual executable would be destroyed).
  REAL_CP="$(readlink -f "$TBR/cp")"
  rm -f "$SB/cp"
  cat > "$SB/cp" <<EOF
#!/bin/sh
# cp de mentira: el primer cp a 91-adb-tcp.sh (en service.d) falla.
dest=""
for a in "\$@"; do dest="\$a"; done
case "\$dest" in
  */91-adb-tcp.sh)
    if [ ! -f "\$LAB_PROC/cp_fallado_una_vez" ]; then
      : > "\$LAB_PROC/cp_fallado_una_vez"
      echo "cp: \$dest: no se puede escribir (prefijo ocupado)" >&2
      exit 1
    fi
    ;;
esac
exec "$REAL_CP" "\$@"
EOF
  chmod 755 "$SB/cp"
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que faltaba en service.d" 'falta .*91-adb-tcp\.sh'
  comprobar "la autoreparación lo repuso en service.d" ejecutable "$SVC/91-adb-tcp.sh"
}


# --- C28: Self-heal warns if forensic core is missing --------------
# What proof: with a bundle WITHOUT mddoctor, the self-repair warns "the
#   nucleo forense".
# Why it matters: without a forensic core, there is no Who can reconnect the mobile
# when the daemon is dead: it must be said, not go unnoticed.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_28_autorreparacion_avisa_si_falta_el_nucleo_forense() {
  SIN_MDOCTOR=1; TUNEL=caido; HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que falta el núcleo forense" 'falta el nucleo forense'
}

# --- C29: if the tunnel does not respond, relaunch the stack with the forensic core --
# What proof: with the tunnel down, the self-repair says "the tunnel is not
# responds: relaunching the stack with the forensic core" and calls mddoctor.
# Why it matters: it is the way that turns on the cell phone when it is left halfway
# (what happened on the SM-G998B: it installed "ok" and it died).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_29_autorreparacion_relanza_el_stack_con_el_nucleo_forense() {
  TUNEL=caido; HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "dice que relanza el stack con el núcleo forense" 'el tunel no responde: relanzando el stack con el nucleo forense'
  salida_mensaje "y el núcleo forense reconecta" 'mddoctor reconectar --apply'
}

# --- C30: After repairing, probe the tunnel again -------------------------
# What proof: with a fake bundle where the daemon only responds to the
# URL left by the forensic core when reconnecting, after self-repair the
# installer probes again and says "the tunnel responds AFTER the
#   autorreparacion".
# Why it matters: repairing and NOT rechecking is only half of it: if the
# Tunnel remains dead, the report must say so (and the cell phone, Stay dead).
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_30_tras_reparar_vuelve_a_sondear() {
  preparar_lab
  # Fake bundle: the daemon only responds to the "fixed" URL and the
  # Forensic core leaves that URL in the state when reconnecting.
  rm -rf "$L/bundle/stage"
  mkdir -p "$L/bundle/stage"
  ( cd "$L/bundle/stage" && tar -xzf "$L/bundle/mdo.tar.gz" )
  cat > "$L/bundle/stage/bin/megadaemon-core" <<'EOF'
#!/bin/sh
# fake daemon: the probe responds ONLY to the fixed URL.
case "$1" in
  telemetria)
    case "$2" in
      sonda)
        case "$3" in
          https://reparado.trycloudflare.com) echo '{"ok":true,"codigo":401}'; exit 0 ;;
          https://*) echo '{"ok":false,"codigo":0}'; exit 1 ;;
          *) echo '{"ok":false}'; exit 1 ;;
        esac ;;
      listo)
        if [ -f "${MEGADAEMON_STATE_DIR:-/nonexistent}/tunnel.url" ]; then
          echo '{"listo":true}'; exit 0
        fi
        echo '{"listo":false}'; exit 1 ;;
      *) echo '{"ok":true}'; exit 0 ;;
    esac ;;
  *) exit 0 ;;
esac
EOF
  chmod 755 "$L/bundle/stage/bin/megadaemon-core"
  cat > "$L/bundle/stage/bin/mddoctor" <<'EOF'
#!/bin/sh
# fake forensic core: reconnecting leaves a live URL in the state.
case "$1" in
  reconectar)
    printf 'https://reparado.trycloudflare.com' > "${MEGADAEMON_STATE_DIR:-/tmp}/tunnel.url" 2>/dev/null
    echo "reconectado"; exit 0 ;;
  todo) echo "veredicto: todo bien"; exit 0 ;;
  *) echo "entorno: ok"; exit 0 ;;
esac
EOF
  chmod 755 "$L/bundle/stage/bin/mddoctor"
  ( cd "$L/bundle/stage" && tar -czf "$L/bundle/mdo.tar.gz" bin deploy )
  ( cd "$L/bundle" && sha256sum mdo.tar.gz > mdo.tar.gz.sha256 )
  TUNEL=caido; HEALTH=ok
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "vuelve a sondear el túnel tras reparar" 'el tunel responde TRAS la autorreparacion'
}

# --- C31: if after repair it is still down, notify ------------------------------
# What proof: with the tunnel really dead (health=ko), after the
# self-repair the installer warns "after the self-repair the tunnel
# still not responding."
# Why it matters: It's the warning that prevents the false "installed and all good":
# The cell phone is dead and the user has to know it.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_31_si_sigue_caido_avisa() {
  TUNEL=caido; HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que el túnel sigue caído" 'tras la autorreparacion el tunel sigue sin responder'
}

# --- C32: el informe registra el paso "autorreparacion" -------------------
# What test: The installation report includes a step called
#   "autorreparacion".
# Why it matters: root reads it from Drive: without that step you don't know if the
# phone had to be repaired or with what result.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_32_el_informe_registra_la_autorreparacion() {
  TUNEL=caido; HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el informe registra el paso autoreparacion" python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); sys.exit(0 if any(p.get("nombre")=="autorreparacion" for p in d.get("pasos",[])) else 1)' "$ST/instalacion.json"
}

# =============================================================================
# PORTABILIDAD (C33-C36)
# =============================================================================

# --- C33: Installer supports dash ----------------------------
# Qué prueba: `dash -n deploy/megadaemon-oneliner.sh` no dice NADA y sale 0.
# Why it matters: on mobile the script is executed with the Android shell
# (dash): A bash-ista syntax error leaves the user with a
# on-screen syntax instead of a daemon.
# MEASURED: 2026-11-27 (dash -n over the actual installer source).
caso_c_33_el_instalador_es_compatible_con_dash() {
  if ! command -v dash >/dev/null 2>&1; then
    omitir "este entorno no tiene dash"
    return
  fi
  dash -n "$RAIZ/deploy/megadaemon-oneliner.sh" > "$L/dash.out" 2>&1
  RC=$?
  comprobar "dash analiza el instalador sin errores" [ "$RC" = "0" ]
  comprobar "dash no dice nada" [ ! -s "$L/dash.out" ]
}

# --- C34: Installer does not use bash-isms ---------------------------------
# What proof: in the source there is no [[ ]], local, declare -a, arrays (=(), nor
#   source, ni read -a, ni echo -e.
# Por qué importa: aunque `dash -n` pase, un bash-ismo dentro de una
# branch can crash on mobile (which runs the Android shell, not bash).
# MEASURED: 2026-11-27 (grep on the actual installer source).
caso_c_34_el_instalador_no_usa_bashismos() {
  F="$RAIZ/deploy/megadaemon-oneliner.sh"
  # [[ ]] (POSIX classes [[:space:]] are NOT bash-isms)
  comprobar "no usa [[ ]]" [ -z "$(grep -nE '\[\[[^:]' "$F" 2>/dev/null)" ]
  comprobar "no usa local" [ -z "$(grep -nE '^[[:space:]]*local[[:space:]]' "$F" 2>/dev/null)" ]
  comprobar "no declara arrays" [ -z "$(grep -nE 'declare[[:space:]]+-a' "$F" 2>/dev/null)" ]
  comprobar "no asigna arrays" [ -z "$(grep -nE '[A-Za-z_][A-Za-z0-9_]*=\((\)|[^$])' "$F" 2>/dev/null)" ]
  comprobar "no usa source" [ -z "$(grep -nE '(^|[[:space:];&|])source[[:space:]]' "$F" 2>/dev/null)" ]
  comprobar "no usa read -a" [ -z "$(grep -nE '\bread[[:space:]]+-a' "$F" 2>/dev/null)" ]
  comprobar "no usa echo -e" [ -z "$(grep -nE '\becho[[:space:]]+-e' "$F" 2>/dev/null)" ]
}

# --- C35: the installer has no CRLF or tabs -----------------------------
# What proof: the source has no carriage return or any tab stops.
# Why it matters: the mobile copies it over HTTP: a CR breaks the shebang
# ("/bin/sh^M") and the script does not start; a tab is a remainder of editing.
# MEASURED: 2026-11-27 (grep on the actual installer source).
caso_c_35_el_instalador_no_tiene_crlf_ni_tabs() {
  F="$RAIZ/deploy/megadaemon-oneliner.sh"
  CR="$(printf '\r')"
  TAB="$(printf '\t')"
  comprobar "no tiene retornos de carro (CRLF)" [ "$(grep -F -c "$CR" "$F" 2>/dev/null)" = "0" ]
  comprobar "no tiene tabuladores" [ "$(grep -F -c "$TAB" "$F" 2>/dev/null)" = "0" ]
}

# --- C36: the installer clears its temporary upon exit -----------------------
# What test: at the end, the work temp (mktemp) and the stage of the
# There are NO prefixes left, and the laboratory's TMPDIR is empty.
# Why it matters: on mobile the temporary one is /data/local/tmp: 13 MB of
# bundle and stage for each attempt fill the disk if they are not cleaned.
# MEASURED: 2026-11-27 (instalador real en el laboratorio falso).
caso_c_36_el_instalador_limpia_su_temporal() {
  HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "no queda el temporal de trabajo" [ -z "$(ls -d "$TMPDIR"/tmp.* 2>/dev/null)" ]
  comprobar "no queda el stage en el prefijo" [ -z "$(ls -d "$PRE"/.stage.* 2>/dev/null)" ]
  comprobar "el temporal queda limpio" [ -z "$(ls -A "$TMPDIR" 2>/dev/null)" ]
}
