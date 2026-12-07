#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-0.sh — BASE SCENARIOS of the mobile installer.
#
# Los 10 escenarios originales, PORTADOS al harness v2 y REFUERZADOS:
# Before, the TEXT of the script (grep) was looked at to "test" things that only
# they can be tested by running it; now RUN the installer on a
# laboratorio falso y se comprueba el EFECTO real.
#
# These 10 are the historical minimum (they are not removed: they are the regression of the
# bugs seen in the SM-G998B, MEASURED 2026-11-27).
# =============================================================================

# --- 1) instalación limpia --------------------------------------------------
caso_base_01_instalacion_limpia() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "el instalador termina con 0" [ "$CODIGO" = "0" ]
  comprobar "el binario queda instalado y ejecutable" ejecutable "$PRE/megadaemon-core"
  comprobar "el binario no está vacío" [ -s "$PRE/megadaemon-core" ]
  comprobar "se escribió tunnel.url" [ -s "$ST/tunnel.url" ]
  contiene "tunnel.url tiene la URL del túnel" "$ST/tunnel.url" 'https://[a-z0-9.-]+\.trycloudflare\.com'
  comprobar "se escribió el informe de instalación" [ -s "$ST/instalacion.json" ]
  json_valido "el informe de instalación es JSON válido" "$ST/instalacion.json"
  comprobar "el núcleo forense quedó instalado" ejecutable "$PRE/mddoctor"
  comprobar "el publicador del canal quedó instalado" ejecutable "$PRE/channel-publish"
}

# --- 2) the daemon was launched WITH its environment -----------------------------------
caso_base_02_entorno_del_daemon() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "el daemon se lanzó" 'invocacion: cockpit'
  log_mensaje "el daemon recibe MEGADAEMON_STATE_DIR" 'MEGADAEMON_STATE_DIR=.+'
  log_mensaje "el daemon recibe MEGADAEMON_PREFIX" 'MEGADAEMON_PREFIX=.+'
  log_mensaje "el daemon recibe MEGADAEMON_BIN" 'MEGADAEMON_BIN=.+'
  # And let them point AT THE PREFIX of this laboratory, not somewhere else.
  if grep -A 5 'invocacion: cockpit' "$LOG" 2>/dev/null | grep -q "MEGADAEMON_STATE_DIR=$ST"; then
    ok "el estado del daemon apunta al prefijo del laboratorio"
  else
    mal "el estado del daemon NO apunta al prefijo del laboratorio"
  fi
}


# --- 4) the boot stack is in service.d ------------------------------
caso_base_04_stack_en_service_d() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    if [ -f "$SVC/$f" ]; then
      ok "$f está en service.d (arranque en boot)"
    else
      mal "$f NO está en service.d: el móvil no arrancará nada"
    fi
  done
}

# --- 5) health-check used probe with URL -----------------------------
caso_base_05_health_check() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "se sondó el túnel" 'telemetria sonda https://'
  salida_mensaje "anunció que está listo" 'LISTO: el móvil es alcanzable'
  comprobar "el informe dice que el health-check pasó" \
    python3 -c "import json,sys; d=json.load(open(sys.argv[1])); sys.exit(0 if any(p['nombre']=='health_check' and p['ok'] for p in d.get('pasos',[])) else 1)" "$ST/instalacion.json"
}

# --- 6) idempotence: the 2nd run does NOT touch anything --------------------------
caso_base_06_idempotencia() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  URL1=$(cat "$ST/tunnel.url" 2>/dev/null)
  BIN1=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  correr_instalador --instalar --sin-telemetria
  URL2=$(cat "$ST/tunnel.url" 2>/dev/null)
  BIN2=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  comprobar "la 2ª ejecución sale con 0" [ "$CODIGO" = "0" ]
  salida_mensaje "detectó que ya estaba sano" 'no toco nada'
  comprobar "la URL del túnel NO cambió" [ "$URL1" = "$URL2" ]
  comprobar "el binario NO se reinstaló" [ "$BIN1" = "$BIN2" ]
  # And you must not have left a .prev (it would be a sign that you reinstalled).
  if [ -f "$PRE/megadaemon-core.prev" ]; then
    mal "la 2ª ejecución dejó un .prev: reinstaló el binario"
  else
    ok "la 2ª ejecución no dejó .prev (no reinstaló)"
  fi
}

# --- 7) a CORRUPT bundle aborts and does not break the mobile ------------------------
caso_base_07_bundle_corrupto() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  BINOK=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)
  BUNDLE=corrupto
  preparar_lab
  # The healthy binary is reinstalled by hand to simulate the already installed mobile.
  cp "$SB/megadaemon-core" "$PRE/megadaemon-core"; chmod 755 "$PRE/megadaemon-core"
  correr_instalador --instalar --sin-telemetria --force
  comprobar "aborta con código != 0" [ "$CODIGO" != "0" ]
  salida_mensaje "explica que no se pudo extraer" 'no se pudo extraer el bundle'
  comprobar "el binario vivo sigue ahí" ejecutable "$PRE/megadaemon-core"
  comprobar "el binario vivo NO se truncó" [ "$(wc -c < "$PRE/megadaemon-core" 2>/dev/null)" = "$BINOK" ]
}

# --- 8) a sha256 that does NOT match aborts --------------------------------------
caso_base_08_sha_distinto() {
  SHA=distinto
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "aborta con código != 0" [ "$CODIGO" != "0" ]
  salida_mensaje "lo dice claramente" 'NO cuadra'
  comprobar "NO instaló el binario" [ ! -f "$PRE/megadaemon-core" ]
}

# --- 9) el modo PC se detecta ----------------------------------------------
caso_base_09_modo_pc() {
  preparar_lab
  correr_instalador --pc
  comprobar "sin adb aborta" [ "$CODIGO" != "0" ]
  salida_mensaje "dice que falta adb" 'no hay adb en el PC'
}

# --- 10) ROOT prefix 0700 + installer as NORMAL user --------------
caso_base_10_prefijo_0700_root() {
  PREFIX_0700=1
  preparar_lab
  if [ "$USUARIO_DISPONIBLE" != "1" ]; then
    omitir "este entorno no permite escalada (ni root con cc, ni usuario de pruebas)"
    return
  fi
  correr_instalador_como_usuario --instalar --sin-telemetria
  salida_no_mensaje "no confunde 'no puedo mirar /data/adb' con 'el bundle no lo trae'" 'no trae el binario'
  comprobar "instala como usuario normal escalando a root" [ "$CODIGO" = "0" ]
  comprobar "el binario quedó en el prefijo de root" ejecutable "$PRE/megadaemon-core"
  comprobar "tunnel.url escrito en el estado de root" [ -s "$ST/tunnel.url" ]
  URLP1=$(cat "$ST/tunnel.url" 2>/dev/null | tr -d '\r\n ')
  correr_instalador_como_usuario --instalar --sin-telemetria
  URLP2=$(cat "$ST/tunnel.url" 2>/dev/null | tr -d '\r\n ')
  comprobar "la 2ª ejecución NO cambió la URL (idempotencia real)" [ "$URLP1" = "$URLP2" ]
  salida_mensaje "la 2ª ejecución usó el atajo de idempotencia" 'no toco nada'
}

# --- 11) THE 4 INSTALLER BUGS THAT YOU SAW ON THE MOBILE ------------------
# MEASURED 2026-11-27 (SM-G998B).  Here they are checked by EFFECT, not by text.
caso_base_11_los_4_bugs_del_movil() {
  # (a) "sh:1226:autorepair:not found": The function was called without parentheses.
  # The path that invokes it is provoked (fallen tunnel) and it is verified that
  # self-repair RUNS and is not searched as an external binary.
  TUNEL=caido; HEALTH=ko
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  guardar_salida fase_a
  no_salida_mensaje "autoreparar no se busca como comando externo" 'autoreparar: not found'
  contiene "la autoreparación se ejecutó" "$L/fase_a.salida" 'autorreparaci'

  # (b) "daemon DOES NOT RUN" with the SANO daemon: /proc/*/cmdline was read as
  # normal user.  With ONE living fictional daemon, the diagnosis CANNOT
  #     decir "NO CORRE".
  DAEMONS=1; HEALTH=ok; TUNEL=ok
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  guardar_salida fase_b
  no_salida_mensaje "el diagnóstico NO dice 'NO CORRE' con el daemon vivo" 'NO CORRE'
  contiene "el diagnóstico cuenta el daemon vivo" "$L/fase_b.salida" 'daemons en el sistema: 1'

  # (c) "Permission denied" en gdrive_credentials.json (0600 de root): el
  #     `wc -c <` se pedía como usuario normal.
  DAEMONS=1
  preparar_lab
  printf '{"installed":{"client_id":"x"}}' > "$ST/gdrive_credentials.json"
  chmod 600 "$ST/gdrive_credentials.json"
  correr_instalador --instalar --sin-telemetria
  guardar_salida fase_c
  contiene "el diagnóstico ve las credenciales" "$L/fase_c.salida" 'credenciales presentes'
  if grep -qE 'credenciales presentes \([0-9]+ B\)' "$L/fase_c.salida"; then
    ok "el tamaño de las credenciales se leyó (no vacío)"
  else
    mal "el tamaño de las credenciales salió vacío: se leyó sin root"
  fi

  # (e) "cannot open /proc/cmdline/cmdline": `grep -l` devuelve la RUTA del
  #     fichero que casa ("/proc/1234/cmdline"); con `sed 's#.*/##'` salía
  #     "cmdline" (no el PID) => el diagnóstico no podía NI leer el cmdline
  # Nor check that the binary in service is the new one.
  DAEMONS=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  guardar_salida fase_e
  no_salida_mensaje "no intenta leer /proc/cmdline/cmdline" '/proc/cmdline/cmdline'
  if grep -qE 'proceso: PID [0-9]+' "$L/fase_e.salida"; then
    ok "el diagnóstico muestra el PID real del daemon"
  else
    mal "el diagnóstico NO muestra un PID numérico"
  fi

  # (d) the tunnel without log or URL: cloudflared and the watchdog wrote to the
  #     prefijo VOLÁTIL y el instalador buscaba en el PERSISTENTE.
  contiene "cloudflared usa el prefijo persistente" "$RAIZ/deploy/98-cloudflared.sh" 'MEGADAEMON_PREFIX=/data/adb/megadaemon'
}

# =============================================================================
# PID-FILES BLOCK SCENARIOS (MEASURED 2026-11-28, Samsung+Magisk mobile)
#
# The mobile "pie" (live: supervisor=4 watchdog=4 cloudflared=5,
# daemons=6, load1=58) lo causaba el GUARDIÁN: decidía si el supervisor
# vivía LEYENDO /proc/<pid>/cmdline y, con SELinux, ese cmdline NO se puede
# leer => el proceso se descartaba en silencio => el guardián creía que el
# supervisor was DEAD and was relaunched BEHIND the one who was already alive.
#
# Here we test BY EFFECT (the guardian has PROC_DIR as a knob):
#   * cmdline ILEGIBLE            => NO se relanza (regla de oro)
#   * fichero de PID del supervisor=> el supervisor VIVO se respeta
#   * supervisor MUERTO            => se relanza (el guardián sigue valiendo)
#   * dos keepers a la vez         => sólo uno queda con el puesto
#   * dos supervisores a la vez   => sólo uno arranca
#   * las 3 copias del bloque      => son idénticas (que no divergan)
# =============================================================================

# --- a fake /proc with the ILLEGIBLE cmdline ---------------------------
# El cmdline es un DIRECTORIO: `tr` no lo puede leer => el mismo camino de
# código que cuando SELinux lo prohíbe (lectura fallida => "no se pudo leer",
# which is NOT the same as "does not exist").
proc_falso_ilegible() {
    rm -rf "$1"
    mkdir -p "$1/424242/cmdline"
}

# --- an EMPTY lie /proc (conclusive sweep: no one there) --------
proc_falso_vacio() {
    rm -rf "$1"
    mkdir -p "$1"
}

# --- the lying supervisor: he records that they throw him -----------
supervisor_falso() {
    cat > "$1" <<'EOF'
#!/bin/sh
# Lie supervisor: scores the throw and stays alive for a while (if not,
# the guardian would relaunch it in a loop and the test would not distinguish the cases).
echo "lanzado $$" >> "${MD_LANZAMIENTOS:-/dev/null}"
if [ -n "${MD_PREFIX:-}" ]; then
    echo "$$ 100" > "$MD_PREFIX/supervisor.pid"
fi
sleep 5
exit 0
EOF
    chmod 755 "$1"
}

# --- 1) cmdline ILEGIBLE => NO se relanza (la regla de oro) ---------------
caso_pf_01_cmdline_ilegible_no_relanza() {
    preparar_lab
    proc_falso_ilegible "$L/proc-real"
    supervisor_falso "$L/sup-falso.sh"
    : > "$L/lanzamientos.log"
    MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeper.out" 2>&1 &
    KP=$!
    sleep 4
    kill "$KP" 2>/dev/null
    wait "$KP" 2>/dev/null
    if [ -s "$L/lanzamientos.log" ]; then
        mal "el guardian relanzo el supervisor con el cmdline ILEGIBLE"
    else
        ok "el guardian NO relanzo el supervisor (cmdline ilegible => inconcluyente)"
    fi
    contiene "el guardian deja constancia del motivo" "$L/keeper.log" 'cmdline ilegible'
    no_contiene "el guardian no dice que lo relanzó" "$L/keeper.log" 'lo relanzo'
}

# --- 2) LIVE supervisor (by its PID file) is not relaunched ----------
# This is the MEASURED case on mobile: the supervisor was alive, but his
# cmdline could not be read, and the guardian relaunched it from behind.
caso_pf_02_pid_vivo_no_relanza() {
    preparar_lab
    proc_falso_ilegible "$L/proc-real"
    supervisor_falso "$L/sup-falso.sh"
    : > "$L/lanzamientos.log"
    sleep 300 &
    LIVE=$!
    # El fichero de PID del supervisor: "<pid> <starttime>".
    echo "$LIVE 100" > "$PRE/supervisor.pid"
    MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeper.out" 2>&1 &
    KP=$!
    sleep 4
    kill "$KP" 2>/dev/null
    wait "$KP" 2>/dev/null
    kill "$LIVE" 2>/dev/null
    if [ -s "$L/lanzamientos.log" ]; then
        mal "el guardian relanzo el supervisor que ya vivia (lo vio por su fichero de PID)"
    else
        ok "el guardian NO relanzo el supervisor vivo (fichero de PID, sin cmdline)"
    fi
}

# --- 3) the DEAD supervisor is relaunched (the guardian is still valid) ----
caso_pf_03_supervisor_muerto_si_relanza() {
    preparar_lab
    proc_falso_vacio "$L/proc-real"
    supervisor_falso "$L/sup-falso.sh"
    : > "$L/lanzamientos.log"
    # El PID del supervisor ya no existe => está muerto (prueba SIN cmdline).
    echo "999999 100" > "$PRE/supervisor.pid"
    MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeper.out" 2>&1 &
    KP=$!
    sleep 4
    kill "$KP" 2>/dev/null
    wait "$KP" 2>/dev/null
    if grep -q 'lanzado' "$L/lanzamientos.log" 2>/dev/null; then
        ok "el guardian relanzo el supervisor muerto"
    else
        mal "el guardian NO relanzo el supervisor muerto (el movil se quedaria sin daemon)"
    fi
}

# --- 4) dos keepers a la vez => sólo uno queda con el puesto --------------
caso_pf_04_dos_keepers_uno_solo() {
    preparar_lab
    proc_falso_vacio "$L/proc-real"
    supervisor_falso "$L/sup-falso.sh"
    : > "$L/lanzamientos.log"
    MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeperA.out" 2>&1 &
    KA=$!
    sleep 2
    MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeperB.out" 2>&1
    RC=$?
    kill "$KA" 2>/dev/null
    wait "$KA" 2>/dev/null
    comprobar "el segundo guardian sale con 0" [ "$RC" = "0" ]
    contiene "el segundo guardian dice que ya hay uno vivo" "$L/keeper.log" 'ya hay un keeper vivo'
}

# --- 5) all 3 copies of the PID-FILES block are identical -------------------
caso_pf_05_bloques_identicos() {
    preparar_lab
    for f in 97-megadaemon-keeper.sh 98-cloudflared.sh 99-megadaemon.sh; do
        if grep -qF '>>> BLOQUE PID-FILES' "$RAIZ/deploy/$f" \
           && grep -qF '<<< BLOQUE PID-FILES' "$RAIZ/deploy/$f"; then
            ok "$f tiene el bloque PID-FILES"
        else
            mal "$f NO tiene el bloque PID-FILES"
        fi
        awk '/^# >>> BLOQUE PID-FILES/{p=1} p{print} /^# <<< BLOQUE PID-FILES/{p=0}' \
            "$RAIZ/deploy/$f" > "$L/$f.bloque"
    done
    IGUAL=1
    for f in 98-cloudflared.sh 99-megadaemon.sh; do
        cmp -s "$L/97-megadaemon-keeper.sh.bloque" "$L/$f.bloque" || IGUAL=0
    done
    if [ "$IGUAL" = "1" ]; then
        ok "las 3 copias del bloque PID-FILES son idénticas"
    else
        mal "las copias del bloque PID-FILES han divergido (el fix dejó de ser el mismo)"
    fi
}

# --- 7) el barrido NO forkea un `tr` por PID (MEASURED 2026-11-30, movil) ----
# En el movil, el barrido leia el cmdline de LOS 849 procesos con un `tr` POR
# CADA UNO, y lo hacian 4 scripts del stack cada 60 s => el movil se ahogaba
# (load1=26, dos `tr` con 3 h de CPU cada uno) y el daemon no arrancaba.
# Ahora: UN `grep` da los candidatos y solo se lee el cmdline de esos.
# Este caso FALLA con el codigo viejo (300 `tr` por barrido).
caso_pf_07_barrido_sin_forks() {
    preparar_lab
    # fake /proc with 300 processes that are NOT on the stack.
    rm -rf "$L/proc-real"
    mkdir -p "$L/proc-real"
    _i=0
    while [ "$_i" -lt 300 ]; do
        mkdir -p "$L/proc-real/$_i"
        printf 'sleep\0001000\0' > "$L/proc-real/$_i/cmdline"
        _i=$((_i + 1))
    done
    # Un `tr` de mentira que CUENTA las veces que lo llaman.
    _REAL_TR=$(command -v tr)
    mkdir -p "$L/bin"
    {
        echo '#!/bin/sh'
        echo "echo x >> \"\${MD_TR_COUNT:-$L/tr.count}\""
        echo "exec \"$_REAL_TR\" \"\$@\""
    } > "$L/bin/tr"
    chmod 755 "$L/bin/tr"
    : > "$L/tr.count"
    MD_TR_COUNT="$L/tr.count" MD_LANZAMIENTOS="$L/lanzamientos.log" MD_PREFIX="$PRE" \
    MEGADAEMON_PREFIX="$PRE" MEGADAEMON_LOG="$L/keeper.log" \
    MEGADAEMON_SUPERVISOR="$L/sup-falso.sh" \
    KEEPER_START_WAIT=0 KEEPER_INTERVAL=1 KEEPER_RETRY_WAIT=1 \
    PROC_DIR="$L/proc-real" PATH="$L/bin:$SB:$TBR" \
    sh "$RAIZ/deploy/97-megadaemon-keeper.sh" > "$L/keeper.out" 2>&1 &
    KP=$!
    sleep 4
    kill "$KP" 2>/dev/null
    wait "$KP" 2>/dev/null
    _n=$(grep -c . "$L/tr.count" 2>/dev/null || true)
    [ -n "$_n" ] || _n=0
    if [ "$_n" -le 20 ]; then
        ok "el barrido forkea $_n tr con 300 procesos (antes: uno por PID)"
    else
        mal "el barrido forkea $_n tr con 300 procesos (deberia ser <20): vuelve a leer todos los cmdlines"
    fi
}

# --- 6) dos supervisores a la vez => sólo uno arranca ---------------------
caso_pf_06_dos_supervisores_uno_solo() {
    preparar_lab
    cp "$SB/megadaemon-core" "$PRE/megadaemon-core"
    chmod 755 "$PRE/megadaemon-core"
    : > "$LOG"
    # /proc de mentira vacío: el barrido es CONCLUYENTE y no encuentra a
    # no one (so the supervisor thinks the daemon is dead and starts it).
    proc_falso_vacio "$L/proc-real"
    MEGADAEMON_LOG="$L/sup.log" MEGADAEMON_PREFIX="$PRE" \
    MEGADAEMON_STATE_FILE="$L/sup.state" MEGADAEMON_URL_FILE="$L/sup.url" \
    PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    PROC_DIR="$L/proc-real" \
    sh "$RAIZ/deploy/99-megadaemon.sh" > "$L/supA.out" 2>&1 &
    SA=$!
    sleep 3
    MEGADAEMON_LOG="$L/sup.log" MEGADAEMON_PREFIX="$PRE" \
    MEGADAEMON_STATE_FILE="$L/sup.state" MEGADAEMON_URL_FILE="$L/sup.url" \
    PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    PROC_DIR="$L/proc-real" \
    sh "$RAIZ/deploy/99-megadaemon.sh" > "$L/supB.out" 2>&1 &
    SB=$!
    i=0
    while [ "$i" -lt 20 ]; do
        kill -0 "$SB" 2>/dev/null || break
        sleep 0.5
        i=$((i + 1))
    done
    if kill -0 "$SB" 2>/dev/null; then
        mal "el segundo supervisor NO sale: hay DOS supervisores (el pastel)"
        kill -9 "$SB" 2>/dev/null
    else
        ok "el segundo supervisor sale solo (el puesto ya estaba tomado)"
    fi
    wait "$SB" 2>/dev/null
    kill -9 "$SA" 2>/dev/null
    wait "$SA" 2>/dev/null
    contiene "el segundo supervisor dice que ya hay uno vivo" "$L/sup.log" 'ya hay un supervisor vivo'
    # And the daemon was launched only ONE time: the second supervisor did not touch it.
    N=$(grep -c 'invocacion: cockpit' "$LOG" 2>/dev/null || true)
    case "$N" in ''|*[!0-9]*) N=0 ;; esac
    if [ "$N" -le 1 ]; then
        ok "el daemon se lanzó una sola vez ($N)"
    else
        mal "el daemon se lanzó $N veces (hay dos supervisores)"
    fi
}
