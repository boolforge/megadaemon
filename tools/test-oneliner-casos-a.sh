#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-a.sh — SCENARIOS A from the mobile installer's bench.
#
# QUÉ CUBRE (36 escenarios)
# -------------------------
# A1-A4 environment detection: target, android, termux, root,
# architecture and lack of curl/wget.
# A5-A11 interface: --help, unknown option and trimming
#            --reintentos y --timeout (valores imposibles, 0, 999, 1).
# A12-A17 root: asking for root, escalation by `su -c` and questions
#            sobre rutas de root (existe/ejecutable/r).
# A18-A21 the THREE layers of release resolution (stable URL, manifest
# latest.json and releases API) and death without a network.
# A22-A29 download with retries and verification BY VALUE of the
# .sha256 (including CI path and case without sha256sum).
# A30-A36 the atomic installation (.new + mv), the rollback and the cleanup.
#
# CÓMO ESTÁN ESCRITOS
# --------------------
# Each scenario RUN the installer in the fake harness lab
#   (`tools/test-oneliner.sh`) y comprueba el EFECTO: la salida, el código de
# output and prefix status.  It is NOT "tested" with grep on the text
# of the installer (that lets real bugs through).
#
# There is NO second layer of helpers here: EVERYTHING relies on the knobs and
# harness functions (TERMUX, DL, SHA, BUNDLE, NET, SIN_SHA256SUM,
# VIRTUAL_CLOCK, run_installer, run_installer_as_user,
# run_installer_without_escalation…).  One box, one API: if each
# file brings its own, we end up with three "truths" from the same bank.
#   Lo que el laboratorio NO puede dar se OMITE con `omitir "motivo"`.
#
#   MEASURED: 2026-11-27, banco v2 (harness aislado, /proc y red falsos).
# =============================================================================

# --- A1) el instalador anuncia el entorno detectado --------------------------
# What a test: what does destiny say, android, termux, root and architecture.
# Why it matters: It is the first thing the user reads; if it says "pc" in a
# mobile, the rest of the script behaves as if there were no mobile.
caso_a_01_anuncia_el_entorno() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "anuncia el destino" 'destino: (movil|pc)'
  salida_mensaje "anuncia si detecta Android" 'android: [01]'
  salida_mensaje "anuncia si detecta Termux" 'termux: [01]'
  salida_mensaje "anuncia si tiene root" 'root: [01]'
  salida_mensaje "anuncia la arquitectura" 'arquitectura: '
}

# --- A2) with simulated Termux the mobile is detected ----------------------------
# What proof: that with /data/data/com.termux and `uname -o`=Android the
# installer detects the mobile (and not a PC).
# Why it matters: Detection decides the root message and prefix.
caso_a_02_detecta_el_movil_con_termux() {
  TERMUX=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "detecta el móvil" 'destino: movil'
  salida_mensaje "detecta Android" 'android: 1'
  salida_mensaje "detecta Termux" 'termux: 1'
}

# --- A3) arquitectura desconocida: avisa ------------------------------------
# What proof: that if `uname -m` doesn't return a known architecture, it says so
#   en vez de seguir como si fuera arm64.
# Why it matters: on a 32-bit ARM the binary doesn't boot; the notice is
# the difference between "it doesn't work" and "I know what happens."
caso_a_03_arquitectura_desconocida() {
  preparar_lab
  # un `uname` de mentira que devuelve una arquitectura rara.
  # (false_in_box deletes the symlink before: write above the symlink
  # would step on the /usr/bin/uname of the system - MEASURED 2026-11-27.)
  falso_en_caja uname <<'EOF'
#!/bin/sh
case "$1" in
  -o) echo "Android"; exit 0 ;;
  -m) echo "mips"; exit 0 ;;
esac
exec /usr/bin/uname "$@"
EOF
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que no sabe la arquitectura" 'arquitectura: desconocid'
}

# --- A4) without curl or wget it warns (and tells how to fix it) --------------------
# What proof: that on a mobile phone without a downloader it warns and tells how to install it.
# Why it matters: without curl or wget the script can't download anything; Yeah
# does not say it, the user sees a failure later and does not understand the cause.
caso_a_04_avisa_sin_curl_ni_wget() {
  TERMUX=1
  DL=ninguno
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que no hay downloader" 'downloader: NINGUNO'
  salida_mensaje "dice cómo instalar curl" 'pkg install curl'
}

# --- A5) --help exits with 0 and prints the usage ---------------------------------
# What proof: that `--help` teaches the usage and exits with code 0.
# Why it matters: It is the first thing a doubting user hits; if it returns
# error, it seems that the one-liner is broken.
caso_a_05_help_sale_con_cero() {
  preparar_lab
  correr_instalador --help
  comprobar "sale con 0" [ "$CODIGO" = "0" ]
  salida_mensaje "imprime el uso" 'curl -fsSL'
}

# --- A6) an unknown option comes out with 2 ----------------------------------
# What proof: that an invalid option is rejected with code 2 (use) and is not
#   instala nada.
# Why it matters: a typo on the command line should not install a
# bundle on a mobile.
caso_a_06_opcion_desconocida() {
  preparar_lab
  correr_instalador --instalar --inventada
  comprobar "sale con 2" [ "$CODIGO" = "2" ]
  salida_mensaje "dice que la opción no existe" 'opción desconocida'
  comprobar "no instaló nada" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A7) --reintentos=abc se recorta a 5 -----------------------------------
# What proof: that a non-numeric value does not break the download loop.
# Por qué importa: `[ "$i" -le "abc" ]` es un error de shell: el instalador
# it would die with an incomprehensible message instead of installing.
caso_a_07_reintentos_no_numerico() {
  NET=falla-bundle
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=abc
  salida_mensaje "usa 5 reintentos" 'intento 1/5'
  no_salida_mensaje "no usa un número de reintentos absurdo" 'intento 1/abc'
  salida_mensaje "acaba avisando que no pudo descargar" 'no se pudo descargar el bundle'
}

# --- A8) --reintentos=0 se recorta a 1 --------------------------------------
# What it tests: that 0 retries is trimmed to 1 (with 0 the loop would not try
#   ni una vez).
# Why it matters: with 0 the installer would declare that there is no bundle without
#   haberlo intentado nunca.
caso_a_08_reintentos_cero() {
  NET=falla-bundle
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=0
  salida_mensaje "usa 1 intento" 'intento 1/1'
  no_salida_mensaje "no hay un intento 0" 'intento 0/'
}

# --- A9) --reintentos=999 se recorta a 20 ----------------------------------
# What proof: that an absurd number is reduced to 20 (the installer's limit).
# Why it matters: 999 backoff attempts are hours of mobile data.
caso_a_09_reintentos_demasiados() {
  NET=falla-bundle
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=999
  salida_mensaje "usa 20 reintentos" 'intento 1/20'
  no_salida_mensaje "no supera el tope de 20" 'intento 21/'
}

# --- A10) --timeout=abc se recorta al de por defecto ------------------------
# What proof: that a non-numerical timeout does not break and remains in the
#   defecto (120 s).
# Por qué importa: `$(( AHORA + TIMEOUT_S * 2 / 3 ))` con un valor no
# numeric is a shell error on mobile.
caso_a_10_timeout_no_numerico() {
  TUNEL=sin-url; HEALTH=ko
  RELOJ_VIRTUAL=1
  preparar_lab
  : > "$LOG"
  correr_instalador --instalar --sin-telemetria --force --timeout=abc
  C1=$(grep -c '^sleep ' "$LOG" 2>/dev/null || echo 0)
  : > "$LOG"
  correr_instalador --instalar --sin-telemetria --force --timeout=30
  C2=$(grep -c '^sleep ' "$LOG" 2>/dev/null || echo 0)
  comprobar "no hay error de shell" [ "$CODIGO" = "0" ] || [ "$CODIGO" = "1" ]
  no_salida_mensaje "no hay error de shell" 'arithmetic|syntax error|parameter not set'
  if [ "${C1:-0}" -gt "${C2:-0}" ]; then
    ok "el presupuesto por defecto (120 s) espera MÁS que --timeout=30 ($C1 > $C2)"
  else
    mal "el presupuesto por defecto no se midió distinto de --timeout=30 ($C1 vs $C2)"
  fi
}

# --- A11) --timeout=1 se recorta a 30 (mínimo) ------------------------------
# What proof: that a timeout of 1 s is cut to the minimum of 30 s.
# Why it matters: with 1 s the installer would declare the mobile unreachable
# always, without giving time for the tunnel to appear.
caso_a_11_timeout_minimo() {
  TUNEL=sin-url; HEALTH=ko
  RELOJ_VIRTUAL=1
  preparar_lab
  : > "$LOG"
  correr_instalador --instalar --sin-telemetria --force --timeout=1
  C1=$(grep -c '^sleep ' "$LOG" 2>/dev/null || echo 0)
  : > "$LOG"
  correr_instalador --instalar --sin-telemetria --force --timeout=30
  C2=$(grep -c '^sleep ' "$LOG" 2>/dev/null || echo 0)
  comprobar "--timeout=1 se comporta como --timeout=30" [ "${C1:-0}" = "${C2:-0}" ]
}

# --- A12) without root on the mobile it dies saying it needs root -------------
# What proof: that on a mobile without root the installer stops and explains it.
# Why it matters: without root you cannot write to /data/adb; if it continued,
# I would leave the phone halfway pretending that it installed.
caso_a_12_sin_root_en_movil() {
  TERMUX=1
  preparar_lab
  if [ "${USUARIO_DISPONIBLE:-0}" != "1" ]; then
    omitir "este entorno no permite ejecutar como usuario normal"
    return
  fi
  correr_instalador_sin_escalada --instalar --sin-telemetria
  comprobar "muerre con código 1" [ "$CODIGO" = "1" ]
  salida_mensaje "pide root para Termux" 'necesito root'
  no_salida_mensaje "no dice que sea un PC" 'en un PC, ejecuta esto con sudo'
}

# --- A13) without root on a PC dies with the PC message ---------------------
# What proof: that on a PC without root it says how to solve it: "with sudo".
# Why it matters: It's the message the desktop user sees; if i said
# "I need root for Termux" on a PC, the advice would be useless.
caso_a_13_sin_root_en_pc() {
  preparar_lab
  if [ "${USUARIO_DISPONIBLE:-0}" != "1" ]; then
    omitir "este entorno no permite ejecutar como usuario normal"
    return
  fi
  correr_instalador_sin_escalada --instalar --sin-telemetria
  comprobar "muerre con código 1" [ "$CODIGO" = "1" ]
  salida_mensaje "dice cómo ascender en un PC" 'no hay root: en un PC, ejecuta esto con sudo'
  no_salida_mensaje "no pide root de Termux" 'necesito root'
}

# --- A14) with root it DOES NOT ask for it again -------------------------------------
# What proof: that when there is already root the installer does not ask for it again.
# Why it matters: asking for root when you already have it makes the user think
# that something is wrong (and in Magisk it opens the permissions dialog again).
caso_a_14_con_root_no_pide_root() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "no pide root" 'necesito root'
  no_salida_mensaje "no dice que no hay root" 'no hay root'
  salida_mensaje "sigue.root: 1" 'root: 1'
}

# --- A15) la escalada detecta `su -c` --------------------------------------
# What proof: that as a normal user with `su` available, the installer
# climb and say by what route.
# Why it matters: in modern Magisk the path is `su -c`; without detecting it
# mobile is left uninstalled.
caso_a_15_escalada_por_su() {
  preparar_lab
  if [ "${USUARIO_DISPONIBLE:-0}" != "1" ]; then
    omitir "este entorno no permite ejecutar como usuario normal"
    return
  fi
  correr_instalador_como_usuario --instalar --sin-telemetria
  salida_mensaje "dice por qué vía tiene root" 'root obtenido con: su'
}

# --- A16) questions about the root prefix are asked with root ----------
# What proof: that a root 0600 file inside the prefix is ​​seen (its
# size is read), that is, the questions are at the root level.
# Why it matters: the bug measured on mobile: the `wc -c <` as a user
# Normally it gave "Permission denied" and the size came out empty.
caso_a_16_preguntas_en_ambito_de_root() {
  preparar_lab
  printf '{"installed":{"client_id":"x"}}' > "$ST/gdrive_credentials.json"
  chmod 600 "$ST/gdrive_credentials.json"
  correr_instalador --instalar --sin-telemetria
  if grep -qE 'credenciales presentes \([0-9]+ B\)' "$OUT"; then
    ok "lee el tamaño de un fichero 0600"
  else
    mal "no lee el tamaño de un fichero 0600 (lo leyó sin root)"
  fi
}

# --- A17) with root prefix 0700 install by scaling --------------------
# What proof: that with the 0700 root prefix and the installer as a user
#   normal, la escalada permite instalar.
# Why it matters: It is the real mobile case (/data/adb is 0700).
caso_a_17_escala_con_prefijo_0700() {
  PREFIX_0700=1
  preparar_lab
  if [ "${USUARIO_DISPONIBLE:-0}" != "1" ]; then
    omitir "este entorno no permite ejecutar como usuario normal"
    return
  fi
  correr_instalador_como_usuario --instalar --sin-telemetria
  comprobar "instala" [ "$CODIGO" = "0" ]
  comprobar "el binario quedó en el prefijo" ejecutable "$PRE/megadaemon-core"
}

# --- A18) resolves the release by the stable URL ----------------------------
# What proof: that it first asks for the stable URL (which does not consume quota
#   de la API de GitHub).
# Why it matters: The releases API is exhausted by IP quota: if the
# installer starts there, the fleet cannot be installed.
caso_a_18_resuelve_por_la_url_estable() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "preguntó por la URL estable" 'curl: .*releases/latest/download/megadaemon-movil\.tar\.gz'
  salida_mensaje "anuncia el tag resuelto" 'release: v'
}

# --- A19) si la URL estable falla, cae al manifiesto latest.json -------------
# What proof: that the second layer (the `latest.json` asset) is used when the
#   URL estable no está.
# Why it matters: The release may not have the asset yet.
caso_a_19_cae_al_manifiesto() {
  NET=404
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "preguntó por el manifiesto" 'curl: .*latest\.json'
  salida_mensaje "anuncia el tag resuelto" 'release: v'
}

# --- A20) if stable and manifest fail, drop to API -----------------
# What proof: that the third layer (the releases API) is used last
# resource, and the asset provided by the API is downloaded.
# Why it matters: Without this layer, a newly released release (without cache
#   CDN) no se puede instalar.
caso_a_20_cae_a_la_api() {
  NET=solo-api
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "preguntó a la API" 'curl: .*api\.github\.com/.*/releases/latest'
  log_mensaje "usa la URL del asset que da la API" 'curl: .*releases/download/vabc1234/megadaemon-movil\.tar\.gz'
  comprobar "instala" [ "$CODIGO" = "0" ]
}

# --- A21) without network dies with a clear message -------------------------------
# What proof: that without a network the installer dies explaining that he could not
#   resolver el release.
# Why it matters: without a network the mobile cannot install anything; the message says
# If it is a network or repo problem.
caso_a_21_sin_red_muerre() {
  NET=down
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "murre con código 1" [ "$CODIGO" = "1" ]
  salida_mensaje "explica que no pudo resolver el release" 'no se pudo resolver el release'
  comprobar "no instaló nada" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A22) the download retries and warns -------------------------------------
# What proof: that a download failure is retried with a warning (and backoff).
# Why it matters: A half download is normal for mobile data.
caso_a_22_la_descarga_reintenta() {
  NET=falla-bundle
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=3
  salida_mensaje "avisa del fallo de descarga" 'descarga fallida \(intento 1/3\)'
  salida_mensaje "avisa del segundo intento" 'descarga fallida \(intento 2/3\)'
  salida_mensaje "avisa del tercer intento" 'descarga fallida \(intento 3/3\)'
}

# --- A23) --reintentos=2 acota los intentos --------------------------------
# What proof: that the number of retries passed is the one used.
# Why it matters: Backoff is quadratic: 20 retries are hours.
caso_a_23_reintentos_acotados() {
  NET=falla-bundle
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=2
  salida_mensaje "hizo 2 intentos" 'intento 2/2'
  no_salida_mensaje "no hizo un tercer intento" 'intento 3/'
}

# --- A24) the .sha256 is checked BY VALUE ----------------------------------
# What proof: that the bundle is verified by comparing the HASH, not the path it
# bring the CI file.
# Why it matters: the `.sha256` of the CI carries the job path ⇒ compare the
#   ruta nunca cuadraba y no se publicaba ninguna release.
caso_a_24_sha256_verificado_por_valor() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "dice que está verificado" 'sha256: VERIFICADO por valor'
}

# --- A25) a .sha256 with the CI path also works ---------------------
# What proof: that the `.sha256` with the path `dist/megadaemon-movil.tar.gz`
# (the one that generates the CI) verifies the same.
# Why it matters: This is EXACTLY the format our CI publishes.
caso_a_25_sha256_con_ruta_del_ci() {
  SHA=con-ruta
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "verifica igual con la ruta del CI" 'sha256: VERIFICADO por valor'
}

# --- A26) a sha256 that does NOT match aborts -----------------------------------
# What proof: that a manipulated bundle is NOT installed.
# Why it matters: integrity control is the only way to
# installation that the user has.
caso_a_26_sha256_distinto_aborta() {
  SHA=distinto
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "aborta" [ "$CODIGO" = "1" ]
  salida_mensaje "lo dice claramente" 'NO cuadra'
  comprobar "NO instaló el binario" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A27) if the .sha256 is not in the release, warn and continue ---------------
# What proof: that a release without `.sha256` does not block the installation (with
#   aviso).
# Why it matters: the CI can publish the bundle before its hash; better
# install with notice that leaving the mobile without daemon.
caso_a_27_sha256_ausente_ava_y_sigue() {
  SHA=ausente
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "avisa de que no hay hash" 'sha256: no disponible'
  comprobar "instala igualmente" [ "$CODIGO" = "0" ]
}

# --- A28) an EMPTY .sha256 aborts (nothing can be verified) -------------
# What proof: that a downloaded but empty `.sha256` causes an abort, instead of
# be treated as "not available" (and over-verified).
# Why it matters: MEASURED (2026-11-27) by this bank: the `&& [ -s "$SHA" ]`
# converted an empty hash to "still unverified", which is just what
#   quiere un atacante.
caso_a_28_sha256_vacio_aborta() {
  SHA=vacio
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "aborta" [ "$CODIGO" = "1" ]
  salida_mensaje "dice que no puede verificar" 'VACÍO|no se pudo calcular el sha256'
  comprobar "NO instaló el binario" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A29) without sha256sum the hash is calculated by the daemon ------------------------
# What proof: that without `sha256sum` in the PATH (the Android shell does not
# fetch) the hash is calculated by the daemon and the verification still works.
# Why it matters: Without this path, on the real mobile the verification is
#   saltaría siempre.
caso_a_29_sin_sha256sum_lo_calcula_el_daemon() {
  SIN_SHA256SUM=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "verifica igual, con el hash del daemon" 'sha256: VERIFICADO por valor'
  log_mensaje "el daemon calculó el hash" 'invocacion: hash'
}

# --- A30) a corrupt bundle aborts and does not break the mobile ---------------------
# What proof: that an unreadable bundle aborts and leaves the previous binary
#   intacto.
# Why it matters: The worst possible outcome is "mobile without daemon + says that
#   lo instaló".
caso_a_30_bundle_corrupto_aborta() {
  preparar_lab
  runner_binario_sano
  BUNDLE=corrupto
  preparar_lab
  runner_binario_sano
  correr_instalador --instalar --sin-telemetria --force
  comprobar "aborta" [ "$CODIGO" = "1" ]
  salida_mensaje "explica que no se pudo extraer" 'no se pudo extraer el bundle'
  comprobar "el binario vivo sigue ahí" ejecutable "$PRE/megadaemon-core"
}

# --- A31) un bundle vacío aborta -------------------------------------------
# What proof: that a 0-byte bundle does not install (the installer retries
# downloads it and, if it can't, it dies).
# Why it matters: installing a 0-byte binary leaves the phone without a daemon
# and with "he says he installed it."
caso_a_31_bundle_vacio_aborta() {
  BUNDLE=vacio
  RELOJ_VIRTUAL=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria --reintentos=2
  comprobar "aborta" [ "$CODIGO" = "1" ]
  salida_mensaje "dice que no pudo descargar" 'no se pudo descargar el bundle'
  comprobar "NO instaló el binario" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A32) a bundle without the binary aborts ----------------------------------
# What proof: that if the bundle does not include the daemon, the installer says so and not
#   finge que instaló.
# Why it matters: it is the bug measured on the mobile ("the bundle does not come with the
# binary" with the binary in front, for looking at /data/adb without root).
caso_a_32_bundle_sin_binario_aborta() {
  BUNDLE=sin-binario
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "aborta" [ "$CODIGO" = "1" ]
  salida_mensaje "lo dice claramente" 'no trae el binario'
  comprobar "NO instaló el binario" [ ! -f "$PRE/megadaemon-core" ]
}

# --- A33) un binario no ejecutable aborta ----------------------------------
# What proof: that if the bundle binary is not executable, it is not installed.
# Why it matters: the mobile is left without a daemon and the installer says that
#   terminó bien.
caso_a_33_binario_no_ejecutable_aborta() {
  BUNDLE=no-ejecutable
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "aborta" [ "$CODIGO" = "1" ]
  comprobar "NO dejó un binario roto" [ ! -x "$PRE/megadaemon-core" ]
}

# --- A34) the installation is ATOMIC (.new + mv) -----------------------------
# What proof: that the binary is copied to `.new` and renamed over it (never
# the one currently running is overwritten).
# Why it matters: if the phone falls asleep mid-copy, the binary
# It is truncated and the mobile is left without a daemon.
caso_a_34_instalacion_atomica() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  log_mensaje "copia el binario a .new" 'mv: .*megadaemon-core\.new'
  log_mensaje "renombra el .new sobre el destino" 'mv: .*megadaemon-core\.new .*megadaemon-core'
  comprobar "el resultado final es ejecutable" ejecutable "$PRE/megadaemon-core"
}

# --- A35) leave the backup of the previous binary -----------------------------
# What proof: that with a binary already installed a `.prev` is saved (hence
#   sale el rollback).
# Why it matters: Without backup, rollback has nothing to come back from.
caso_a_35_deja_el_respaldo() {
  preparar_lab
  runner_binario_sano
  SIZE=$(wc -c < "$PRE/megadaemon-core" 2>/dev/null || echo 0)
  correr_instalador --instalar --sin-telemetria --force
  comprobar "dejó el .prev" [ -f "$PRE/megadaemon-core.prev" ]
  comprobar "el .prev es el binario anterior" [ "$(wc -c < "$PRE/megadaemon-core.prev" 2>/dev/null || echo 0)" = "$SIZE" ]
}

# --- A36) al terminar no quedan restos --------------------------------------
# What proof: that there are no `.new` or `.stage.*` directories left in the prefix.
# Why it matters: Remains take up space and confuse diagnosis.
caso_a_36_no_quedan_restos() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  comprobar "no queda el .new" [ ! -f "$PRE/megadaemon-core.new" ]
  if ls -d "$PRE"/.stage.* >/dev/null 2>&1; then
    mal "quedan directorios .stage.* en el prefijo"
  else
    ok "no quedan directorios .stage.* en el prefijo"
  fi
}

# --- internal helper: leave a "healthy" binary installed ---------------------
# (the one that the fake bundle would install) to simulate a mobile phone already
#  instalado.  NO es un escenario: el runner sólo ejecuta `caso_*`.
runner_binario_sano() {
  mkdir -p "$PRE"
  cp "$SB/megadaemon-core" "$PRE/megadaemon-core" 2>/dev/null
  chmod 755 "$PRE/megadaemon-core" 2>/dev/null
}
