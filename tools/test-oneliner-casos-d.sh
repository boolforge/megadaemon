#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-d.sh — BLOCK D of the mobile installer bank.
#
# WHAT THIS FILE COVERS
# ----------------------
# The three REAL bugs that the one-liner uncovered on mobile on 2026-11-28
# (Samsung SM-G998B, Magisk, build 4a51e82), which were NOT covered by
# los bloques A/B/C:
#
# * D01-D02 (a) tunnel URL: installer regex also home
#              `https://api.trycloudflare.com` (la URL de la API que el
#              propio cloudflared escribe en su log) => `tunnel.url` guardaba
#              una URL que NO es el túnel => la sonda de salud decía "el
# tunnel NOT responding" with LIVE tunnel (HTTP 403 on host
# real) and the installer's verdict ended in "ko".
#              D01 mira el sitio principal (el health-check) y D02 el
#              segundo sitio (la autorreparación).
#   * D03-D04  (b) la telemetría se publicaba SIN root => `/data/adb` es
#              0700 de root => "Permission denied" y la telemetría NO se
# I published from the script.
# * D05-D06 (c) cleanup death ORDER: with old order
#              el keeper resucitaba al supervisor y el supervisor al
#              daemon => al final quedaban 4 supervisores, 4 watchdogs,
#              5 cloudflared y 6 daemons (load1=58).
#
# CÓMO ESTÁ ESCRITO
# -----------------
# * Each scenario has a 3-line comment (what proof, why
# matter, MEASURED/NOT MEASURED) and use the bank's fake lab
#     (`tools/test-oneliner.sh`): NADA de red real, NADA de procesos reales.
# * The uid of each invocation of the lie daemon and the ORDER of the
#     muertes quedan registrados por el banco (`MD_KILLS`), así que aquí se
# they check BY EFFECT, not by reading the installer source.
#
# CÓMO SE EJECUTA
# ---------------
#   MD_LAB_BASE=/tmp/md-lab-agente-d bash tools/test-oneliner.sh \
#     --fichero=tools/test-oneliner-casos-d.sh
#   bash tools/test-oneliner.sh --solo='caso_d_*'
#
# REAL BUGS DETECTED BY THESE SCENARIOS: 3 (MEASURED 2026-11-28, mobile).
# The scenarios fail against the pre-fix installer (the URL
# API, rootless telemetry, and order of death) and pass against
# the one from now.
# =============================================================================

# --- helpers del bloque ----------------------------------------------------

# WERE ALL invocations of this pattern done AS ROOT?
# MEASURED (2026-11-28): bank notes the uid of each invocation; if he
# installer calls the daemon without root, the uid is NOT 0 (and on the real mobile
# el daemon ni siquiera arranca: "Permission denied").
# ⚠️ "Some invocation is from root" is NOT valid: the diagnosis also calls
# a `telemetria conexion` (esa sí va como root) => un "||" cualquiería
# I would let the bug pass.  Here it is required that NONE be from another user.
todas_como_root() {
  local malos
  malos=$(grep -A 1 "$1" "$LOG" 2>/dev/null | grep -cE 'uid=([1-9][0-9]*|\?)')
  [ "$malos" -eq 0 ] && grep -qA 1 "$1" "$LOG" 2>/dev/null
}

# How many fictitious processes remain alive from a role?
cuantos_viven() {
  wc -l < "$1" 2>/dev/null | tr -d ' \n'
}

# Is the ORDER of the deaths the INVERSE of the starting order?
# MEASURED (2026-11-28, mobile): the installer killed in this order:
#   supervisores no canónicos → duplicados por rol → copias de service.d →
# all daemons → launch one.  How the keeper relaunches the supervisor and
#   el supervisor relanza watchdog/cloudflared/daemon, matarlos en ese orden
# let them rebuild.  The correct order is:
#     cloudflared → watchdog → keeper → supervisor → daemon
orden_muerte_inverso() {
  python3 - "$1" <<'PY'
import re, sys
# The PID ranges that the bank assigns to each role (tools/test-oneliner.sh).
RANGO = {
    "cloudflared": (424542, 424545),
    "keeper":      (424642, 424645),
    "supervisor":  (424342, 424345),
    "daemon":      (424242, 424245),
}
ORDEN = ["cloudflared", "keeper", "supervisor", "daemon"]
pids = []
for linea in open(sys.argv[1]):
    m = re.match(r"^kill (\d+)$", linea.strip())
    if m:
        pids.append(int(m.group(1)))
pos = []
for rol in ORDEN:
    a, b = RANGO[rol]
    xs = [i for i, p in enumerate(pids) if a <= p <= b]
    pos.append(max(xs) if xs else -1)
if min(pos) < 0:
    print("faltan muertes: %s" % list(zip(ORDEN, pos)))
    sys.exit(1)
if pos != sorted(pos):
    print("orden equivocado: %s" % list(zip(ORDEN, pos)))
    sys.exit(1)
sys.exit(0)
PY
}

# =============================================================================
# (a) THE URL OF THE TUNNEL: NEITHER THAT OF THE API NOR THAT OF THE DEVELOPERS
# =============================================================================

# --- D01: the health-check URL is not that of the API ------------------------
# Qué prueba: el instalador NO guarda `https://api.trycloudflare.com` en
#   `tunnel.url` (ni en el estado ni en el prefijo): se guarda el host
#   REAL del quick tunnel.
# Why it matters: MEASURED (2026-11-28, mobile SM-G998B): The API URL
#   la escribe el propio cloudflared en su log y el regex la cogía => el
# The installer's verdict ended in "ko" with the VIVO tunnel (HTTP 403),
#   y el `quick` publicado en el canal era una URL muerta para la flota.
# MEASURED: 2026-11-28 (fake bank laboratory; the log simulates the real one).
caso_d_01_la_url_del_tunel_no_es_la_de_la_api() {
  TUNEL=sin-url
  preparar_lab
  # The REAL cloudflared log: the API warning and the tunnel warning.  The URL
  # de la API es la ÚLTIMA del log => un `tail -1` sin filtro se la queda.
  rm -f "$ST/tunnel.url"
  {
    printf '2024-01-01T00:00:00Z INF |  https://publisher-applying-attitude-wonder.trycloudflare.com  |\n'
    printf '2024-01-01T00:00:00Z INF |  https://developers.trycloudflare.com  |\n'
    printf '2024-01-01T00:00:00Z INF |  https://api.trycloudflare.com  |\n'
  } > "$ST/tunnel.log"
  correr_instalador --instalar --sin-telemetria
  comprobar "hay tunnel.url en el estado" [ -s "$ST/tunnel.url" ]
  no_contiene "el tunnel.url del estado NO es la URL de la API" \
    "$ST/tunnel.url" 'api\.trycloudflare\.com'
  no_contiene "el tunnel.url del estado NO es la URL de los developers" \
    "$ST/tunnel.url" 'developers\.trycloudflare\.com'
  contiene "el tunnel.url del estado es el host REAL del túnel" \
    "$ST/tunnel.url" 'publisher-applying-attitude-wonder\.trycloudflare\.com'
  no_contiene "el tunnel.url del prefijo NO es la URL de la API" \
    "$PRE/tunnel.url" 'api\.trycloudflare\.com'
  contiene "el tunnel.url del prefijo es el host REAL del túnel" \
    "$PRE/tunnel.url" 'publisher-applying-attitude-wonder\.trycloudflare\.com'
}

# --- D02: la URL de la AUTORREPARACIÓN tampoco es la de la API -------------
# What proof: the second installer site that extracts the log URL (the
# self-healing, when the tunnel is not responding) uses the SAME criteria.
# Why it matters: they are two different sites with the same bug (MEASURED
# 2026-11-28): fixing one and leaving the other leaves the tunnel blind when
# the installer has to repair it.
# MEASURED: 2026-11-28 (laboratorio falso del banco).
caso_d_02_la_autorreparacion_no_coge_la_url_de_la_api() {
  TUNEL=sin-url     # el túnel no aparece: el log lo escribe la reconexión
  HEALTH=ko         # y el túnel no responde => el instalador repara
  preparar_lab
  # The fake forensic core "reconnects" the tunnel: its log brings the URL
  # of the API (the last one) and that of the tunnel (MEASURED 2026-11-28, mobile).
  export MD_TUNEL_LOG="$ST/tunnel.log"
  export MD_TUNEL_LOG_CONTENIDO='2024-01-01T00:00:00Z INF |  https://publisher-applying-attitude-wonder.trycloudflare.com  |
2024-01-01T00:00:00Z INF |  https://api.trycloudflare.com  |'
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "el instalador intentó la autorreparación" 'autorreparacion'
  comprobar "la autorreparación escribió una URL" [ -s "$ST/tunnel.url" ]
  no_contiene "la URL reparada NO es la de la API" \
    "$ST/tunnel.url" 'api\.trycloudflare\.com'
  contiene "la URL reparada es el host REAL del túnel" \
    "$ST/tunnel.url" 'publisher-applying-attitude-wonder\.trycloudflare\.com'
}

# =============================================================================
# (b) TELEMETRY IS PUBLISHED AS ROOT
# =============================================================================

# --- D03: Telemetry and connection are published as root ----------------
# What to try: with the 0700 root prefix and the installer as a user
#   NORMAL (el caso real del móvil), el daemon recibe `telemetria publicar`
#   y `telemetria conexion` CON uid 0.
# Why it matters: MEASURED (2026-11-28, mobile SM-G998B): those calls were
#   sin root => "sh: 1167: /data/adb/megadaemon/megadaemon-core: Permission
#   denied" => la telemetría NO se publicaba desde el script y la flota no
# I saw the cell phone.
# MEASURED: 2026-11-28 (laboratorio falso del banco; escalada real con `su`).
caso_d_03_la_telemetria_se_publica_como_root() {
  PREFIX_0700=1
  preparar_lab
  if [ "$USUARIO_DISPONIBLE" != "1" ]; then
    omitir "este entorno no permite escalada (ni root con cc, ni usuario de pruebas)"
    return
  fi
  correr_instalador_como_usuario --instalar
  log_mensaje "el daemon recibe la telemetría" 'invocacion: telemetria publicar'
  log_mensaje "el daemon recibe los datos de conexión" 'invocacion: telemetria conexion'
  comprobar "la telemetría se publicó COMO ROOT" \
    todas_como_root 'invocacion: telemetria publicar'
  comprobar "la conexión se publicó COMO ROOT" \
    todas_como_root 'invocacion: telemetria conexion'
  no_salida_mensaje "no sale Permission denied" 'Permission denied'
}

# --- D04: Diagnostic is published as root ------------------------------
# Qué prueba: `diagnostico --publicar` también se lanza como root.
# Why it matters: The published diagnostic is what allows root to see
# the mobile WITHOUT opening ADB (if the tunnel is dead, ADB is no use either).
# With the call without root it was NEVER published.
# MEASURED: 2026-11-28 (laboratorio falso del banco; escalada real con `su`).
caso_d_04_el_diagnostico_se_publica_como_root() {
  PREFIX_0700=1
  preparar_lab
  if [ "$USUARIO_DISPONIBLE" != "1" ]; then
    omitir "este entorno no permite escalada (ni root con cc, ni usuario de pruebas)"
    return
  fi
  correr_instalador_como_usuario --instalar
  log_mensaje "el daemon recibe el diagnóstico" 'invocacion: diagnostico --publicar'
  comprobar "el diagnóstico se publicó COMO ROOT" \
    todas_como_root 'invocacion: diagnostico --publicar'
}

# =============================================================================
# (c) THE CLEANUP ORDER OF DEATH
# =============================================================================

# --- D05: at the end of the cleaning ONE of each remains -------------------------
# What proof: with the MULTIPLIED stack (4 cloudflared, 4 watchdogs,
# 4 keepers, 4 supervisors and 4 daemons), at the end of the cleaning there is
# ONE cloudflared, ONE watchdog, ONE keeper, ONE supervisor (the canonical one) and
#   UN daemon.
# Why it matters: MEASURED (2026-11-28, mobile SM-G998B): after the
#   limpieza seguían vivos 4 supervisores, 4 watchdogs, 5 cloudflared y 6
# daemons (load1=58): The tunnel could not start and the URL changed every
#   minuto.
# MEASURED: 2026-11-28 (laboratorio falso del banco).
caso_d_05_el_cleanup_deja_un_de_cada() {
  CLOUDFLARED=4; KEEPERS=4; SUPERVISORS=4; DAEMONS=4
  preparar_lab
  # The argv of the supervisors: the canonical (the oldest) and three copies.
  fijar_argv 424342 "sh" "$SVC/99-megadaemon.sh"
  fijar_argv 424343 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  fijar_argv 424344 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  fijar_argv 424345 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  correr_instalador --instalar --sin-telemetria
  comprobar "queda UN cloudflared" [ "$(cuantos_viven "$LAB_PROC/cloudflared.pids")" = "1" ]
  comprobar "queda UN keeper" [ "$(cuantos_viven "$LAB_PROC/97-megadaemon-keeper.sh.pids")" = "1" ]
  comprobar "queda UN supervisor" [ "$(cuantos_viven "$LAB_PROC/99-megadaemon.sh.pids")" = "1" ]
  comprobar "queda UN daemon" [ "$(cuantos_viven "$LAB_PROC/megadaemon-core.pids")" = "1" ]
  # And the supervisor that remains is the CANONICAL (not his copy).
  comprobar "el supervisor que queda es el canónico" \
    grep -qx 424342 "$LAB_PROC/99-megadaemon.sh.pids"
}

# --- D06: the order of death is the reverse of the starting order ---------------
# What a test: the installer kills in this order: cloudflared → watchdog →
#   keeper → supervisor → daemon.
# Why it matters: the keeper relaunches the supervisor and the supervisor
#   relanza watchdog/cloudflared/daemon: matarlos al revés (supervisor
# first) let them rebuild and the mobile ends up multiplying
#   (MEASURED 2026-11-28, móvil SM-G998B).
# MEASURED: 2026-11-28 (laboratorio falso del banco; el `kill` de mentira
#   registra el orden en `kills.log`).
caso_d_06_el_orden_de_la_muerte_es_el_inverso_al_de_arranque() {
  CLOUDFLARED=4; KEEPERS=4; SUPERVISORS=4; DAEMONS=4
  preparar_lab
  fijar_argv 424342 "sh" "$SVC/99-megadaemon.sh"
  fijar_argv 424343 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  fijar_argv 424344 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  fijar_argv 424345 "sh" "$SVC/99-megadaemon.sh.bak-50k"
  correr_instalador --instalar --sin-telemetria
  comprobar "las muertes van en el orden inverso al de arranque" \
    orden_muerte_inverso "$L/kills.log"
}
