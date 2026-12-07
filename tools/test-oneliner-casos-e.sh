#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-e.sh — SCENARIOS E: the mobile RESTORER.
#
# WHAT THIS FILE COVERS
# ----------------------
# `tools/restaurar-movil.sh` es lo que el jefe ejecuta para dejar el móvil
# clean WITHOUT restarting it.  Detects roles (supervisor, keeper, watchdog,
# cloudflared, daemon) reading the argv of each process, element by element.
#
# MEASURED (2026-11-28, banco): esa detección estaba ROTA, y EN SILENCIO.
# `grep -q "$2\$"` produce el patrón `99-megadaemon\.sh$$` (DOS anclas de
# fin); GNU grep lo trata como un `$` LITERAL => no casa con NADA y no dice
# mistake.  The restorer was BLIND: he stopped 0 processes, he did not leave one of each
# and the final check reported "alive: 0" for all roles.
#
# Estos escenarios montan un `/proc` FALSO con el argv real de cada rol
# (incluida la copia `.bak-50k`, que tiene la ruta canónica como PREFIJO) y
# They verify that the detection is correct: the canonical is seen, the copy is not.
#
# NO network or root: the restorer loads in LIBRARY MODE
# (MD_LIB_ONLY=1 => only defines functions, does not execute the phases) against the
# `/proc` falso (MD_PROC).  Los PID son de mentira y NUNCA se matan (aquí no
# se llama a `matar_rol` ni a `dejar_un_supervisor`: eso mata de verdad).
# =============================================================================

# Mount a fake argv from /proc/<pid>/cmdline (NUL-separated, like the real one).
argv_falso() {
  local pid="$1"; shift
  local dir="$L/proc-falso/$pid"
  mkdir -p "$dir"
  : > "$dir/cmdline"
  local a
  for a in "$@"; do printf '%s\000' "$a" >> "$dir/cmdline"; done
}

# Load the restorer in library mode and leave its functions visible.
cargar_restaurador() {
  local _svc="$SVC" _st="$ST" _pre="$PRE" _log="$LOG" _out="$OUT"
  export MD_LIB_ONLY=1 MD_PROC="$L/proc-falso"
  set --
  # shellcheck disable=SC1091
  . "$RAIZ/tools/restaurar-movil.sh"
  # The restorer defines PREFIX/SVC/STATE: they are restored so as not to touch the
  # laboratorio del banco.
  SVC="$_svc"; ST="$_st"; PRE="$_pre"; LOG="$_log"; OUT="$_out"
}

# --- E1) each role is detected by its argv, and the .bak copy is NOT --------------
caso_e_01_el_restaurador_detecta_los_roles_por_el_argv() {
  # MEASURED (2026-11-28): with the broken pattern (two anchors) it was NOT found
  # NINGÚN rol, ni siquiera el supervisor canónico.
  argv_falso 100 sh /data/adb/service.d/99-megadaemon.sh
  argv_falso 101 sh /data/adb/service.d/99-megadaemon.sh.bak-50k
  argv_falso 102 /data/adb/megadaemon/megadaemon-core
  argv_falso 103 cloudflared tunnel --no-autoupdate
  argv_falso 104 sh /data/adb/service.d/97-megadaemon-keeper.sh
  argv_falso 105 sh /data/adb/service.d/tunnel-watchdog.sh
  argv_falso 106 sh /data/local/tmp/restaurar-movil.sh
  cargar_restaurador

  comprobar "el supervisor canónico se detecta" \
    [ "$(pids_del_rol '99-megadaemon\.sh$')" = "100" ]
  comprobar "la copia .bak-50k NO se confunde con el canónico" \
    [ "$(pids_del_rol '99-megadaemon\.sh$')" != "101" ]
  comprobar "el daemon se detecta" \
    [ "$(pids_del_rol 'megadaemon-core$')" = "102" ]
  comprobar "cloudflared se detecta" \
    [ "$(pids_del_rol 'cloudflared$')" = "103" ]
  comprobar "el keeper se detecta" \
    [ "$(pids_del_rol '97-megadaemon-keeper\.sh$')" = "104" ]
  comprobar "el watchdog se detecta" \
    [ "$(pids_del_rol 'tunnel-watchdog\.sh$')" = "105" ]
  # The 5 roles have to cover EXACTLY the 5 processes of the stack: neither
  # the restorer (106) nor the .bak copy (101) sneak into any role.
  local todos
  todos=$(for _r in '99-megadaemon\.sh$' '97-megadaemon-keeper\.sh$' \
                'tunnel-watchdog\.sh$' 'cloudflared$' 'megadaemon-core$'; do
            pids_del_rol "$_r"
          done | sort -u | tr '\n' ' ')
  comprobar "los 5 roles cubren exactamente 5 procesos (ni el restaurador ni la copia)" \
    [ "$todos" = "100 102 103 104 105 " ]
  comprobar "el argv se lee ELEMENTO a elemento (no como texto unido)" \
    [ "$(argv_de 101 | head -2 | tail -1)" = "/data/adb/service.d/99-megadaemon.sh.bak-50k" ]
}

# --- E2) the "pie" of mobile processes is counted COMPLETE --------------
caso_e_02_el_restaurador_cuenta_el_pastel_de_procesos() {
  # MEASURED (2026-11-28, móvil): 4 supervisores, 4 watchdogs, 5 cloudflared
  # and 6 daemons.  The restorer has to see ALL of them (then leaves one of them
  # each).  With the detection broken I saw 0 of everything.
  local i
  for i in 1 2 3; do
    argv_falso "2$i"0 sh /data/adb/service.d/99-megadaemon.sh.bak-50k
    argv_falso "3$i"0 sh /data/adb/service.d/tunnel-watchdog.sh
    argv_falso "4$i"0 cloudflared tunnel --no-autoupdate
    argv_falso "5$i"0 /data/adb/megadaemon/megadaemon-core
    argv_falso "6$i"0 sh /data/adb/service.d/97-megadaemon-keeper.sh
  done
  argv_falso 200 sh /data/adb/service.d/99-megadaemon.sh
  cargar_restaurador

  comprobar "el canónico se ve (1 de 4 supervisores)" \
    [ "$(pids_del_rol '99-megadaemon\.sh$' | wc -l | tr -d ' ')" = "1" ]
  comprobar "las 3 copias .bak también se ven (con el prefijo canónico)" \
    [ "$(pids_del_rol '99-megadaemon\.sh' | wc -l | tr -d ' ')" = "4" ]
  comprobar "los 3 watchdogs se ven" \
    [ "$(pids_del_rol 'tunnel-watchdog\.sh$' | wc -l | tr -d ' ')" = "3" ]
  comprobar "los 3 cloudflared se ven" \
    [ "$(pids_del_rol 'cloudflared$' | wc -l | tr -d ' ')" = "3" ]
  comprobar "los 3 daemons se ven" \
    [ "$(pids_del_rol 'megadaemon-core$' | wc -l | tr -d ' ')" = "3" ]
  comprobar "el keeper se ve" \
    [ "$(pids_del_rol '97-megadaemon-keeper\.sh$' | wc -l | tr -d ' ')" = "3" ]
}

# --- E3) the verifier DOES NOT count the WRAPPERS as the role --------------
# MEASURED (2026-11-28, movil): el restaurador decia "1 supervisor" y el
# verificador "3" => no era multiplicacion: `setsid nohup sh <canonico>` y
# `sh -c <canonico>` llevan el rol en su argv pero son el LANZADOR.
caso_e_03_el_verificador_no_cuenta_los_envoltorios() {
  local VP="$L/veri"
  local VS="$L/veri/svc"
  local VF="$L/veri/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  # The REAL supervisor (argv = the canonical path of the lab).
  mkdir -p "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  # Two WRAPPERS from the same supervisor: They are NOT the supervisor.
  mkdir -p "$VF/101"
  printf 'setsid\0nohup\0sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/101/cmdline"
  mkdir -p "$VF/102"
  printf 'sh\0-c\0sh %s\0' "$VS/99-megadaemon.sh" > "$VF/102/cmdline"
  # The .bak-50k copy: it is not the canonical either.
  mkdir -p "$VF/103"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh.bak-50k" > "$VF/103/cmdline"
  # The rest of the roles, one each.
  mkdir -p "$VF/104"
  printf 'sh\0%s\0' "$VS/97-megadaemon-keeper.sh" > "$VF/104/cmdline"
  mkdir -p "$VF/105"
  printf 'sh\0%s\0' "$VS/tunnel-watchdog.sh" > "$VF/105/cmdline"
  mkdir -p "$VF/106"
  printf 'cloudflared\0tunnel\0' > "$VF/106/cmdline"
  mkdir -p "$VF/107"
  printf '%s\0' "$VP/megadaemon-core" > "$VF/107/cmdline"
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    echo "sh" > "$VS/$f"
  done
  printf 'https://abc-def.trycloudflare.com' > "$VP/tunnel.url"
  : > "$L/veri.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/veri.log" \
    sh "$RAIZ/tools/verificar-movil-dentro.sh" > "$L/veri.salida" 2>&1

  if grep -q '\[FALLA\]     supervisor: ' "$L/veri.salida"; then
    mal "el verificador cuenta los envoltorios como supervisores"
  else
    ok "el verificador NO cuenta los envoltorios como supervisor"
  fi
  if grep -q '\[PASA\]      supervisor: 1 proceso' "$L/veri.salida"; then
    ok "el verificador ve 1 solo supervisor"
  else
    mal "el verificador no ve 1 solo supervisor"
  fi
  if grep -q 'el supervisor vivo es el canónico' "$L/veri.salida"; then
    ok "el verificador reconoce al supervisor canónico"
  else
    mal "el verificador NO reconoce al supervisor canónico"
  fi
}

# --- E4) the verifier LISTS the processes (for pasting and diagnosing) ------
caso_e_04_el_verificador_lista_los_procesos_del_stack() {
  local VP="$L/veri2"
  local VS="$L/veri2/svc"
  local VF="$L/veri2/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  mkdir -p "$VF/200"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/200/cmdline"
  mkdir -p "$VF/201"
  printf '%s\0' "$VP/megadaemon-core" > "$VF/201/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  : > "$L/veri2.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/veri2.log" \
    sh "$RAIZ/tools/verificar-movil-dentro.sh" > "$L/veri2.salida" 2>&1

  if grep -q "supervisor  pid=200" "$L/veri2.salida"; then
    ok "el verificador lista el supervisor con su PID"
  else
    mal "el verificador NO lista el supervisor con su PID"
  fi
  if grep -q "daemon      pid=201" "$L/veri2.salida"; then
    ok "el verificador lista el daemon con su PID"
  else
    mal "el verificador NO lista el daemon con su PID"
  fi
}

# --- E5) the PID file is "<pid> <starttime>": the PID is the 1st field ---
# MEASURED (2026-11-28, mobile): the verifier read ALL the digits of the
# fichero => pegaba "32365" + "853985" = "32365853985" y decia "pid MUERTO"
# (mentira: el supervisor vivo era el 32365).
caso_e_05_el_verificador_lee_el_pid_por_el_primer_campo() {
  local VP="$L/veri3"
  local VS="$L/veri3/svc"
  local VF="$L/veri3/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  mkdir -p "$VF/300"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/300/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  # El formato real (ver `pid_escribe` del supervisor): "<pid> <starttime>".
  printf '300 123456\n' > "$VP/supervisor.pid"
  : > "$L/veri3.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/veri3.log" \
    sh "$RAIZ/tools/verificar-movil-dentro.sh" > "$L/veri3.salida" 2>&1

  if grep -q "supervisor: pid=300 VIVO" "$L/veri3.salida"; then
    ok "el verificador lee el PID del primer campo del fichero"
  else
    mal "el verificador NO lee bien el PID del fichero de PID"
  fi
  if grep -qE "supervisor: pid=[0-9]{6,}" "$L/veri3.salida"; then
    mal "el verificador PEGA los dos numeros del fichero de PID"
  else
    ok "el verificador no pega los dos numeros del fichero de PID"
  fi
}

# --- E6) phase 1 CANNOT fail SILENTLY -------------------------------
# MEASURED (2026-11-28): el one-liner se pasaba por TUBERIA a `sh -s`.  Si la
# descarga fallaba, `sh -s` recibia la entrada VACIA y salia con rc=0 SIN
# HACER NADA => el movil se quedaba con el binario viejo y el restaurador
# phase 1 was counted as "installed".  Now: download to FILE, check
# which is not empty nor is it anything else, and you look at the rc of the one-liner.
caso_e_06_el_restaurador_no_instala_en_silencio() {
  local D="$L/inst"
  rm -rf "$D"; mkdir -p "$D"
  cargar_restaurador
  STATE="$D"
  BUSCADOR=curl

  # (a) la descarga falla (rc != 0) => hay que VERLO, no seguir como si nada.
  descargar() { return 22; }
  FALLO_INSTALAR=0
  fase_instalar > "$D/a.salida" 2>&1
  rc_a=$?
  if [ "$rc_a" != "0" ]; then
    ok "descarga rota: la fase 1 devuelve error (rc=$rc_a)"
  else
    mal "descarga rota: la fase 1 devuelve 0 (falla EN SILENCIO)"
  fi
  if grep -q "FALLO al descargar el one-liner" "$D/a.salida"; then
    ok "descarga rota: se avisa de que no se pudo descargar"
  else
    mal "descarga rota: NO se avisa de que no se pudo descargar"
  fi
  if [ "$FALLO_INSTALAR" = "1" ]; then
    ok "descarga rota: se marca FALLO_INSTALAR"
  else
    mal "descarga rota: NO se marca FALLO_INSTALAR"
  fi

  # (b) download OK but what downloads is NOT the one-liner => you have to see it.
  descargar() { head -c 2000 /dev/zero | tr '\0' 'X'; return 0; }
  FALLO_INSTALAR=0
  fase_instalar > "$D/b.salida" 2>&1
  rc_b=$?
  if [ "$rc_b" != "0" ]; then
    ok "no-one-liner: la fase 1 devuelve error (rc=$rc_b)"
  else
    mal "no-one-liner: la fase 1 devuelve 0 (falla EN SILENCIO)"
  fi
  if grep -q "no es el one-liner" "$D/b.salida"; then
    ok "no-one-liner: se avisa de que lo descargado no sirve"
  else
    mal "no-one-liner: NO se avisa de que lo descargado no sirve"
  fi

  # (c) descarga buena => el one-liner se EJECUTA y se ve su rc.
  descargar() {
    { printf '#!/bin/sh\n# megadaemon-oneliner.sh\n'
      head -c 1200 /dev/zero | tr '\0' '#'
      printf '\ncase "$1" in --instalar) echo "  (instalado)"; exit 0;; esac\nexit 0\n'
    }
    return 0
  }
  FALLO_INSTALAR=0
  fase_instalar > "$D/c.salida" 2>&1
  rc_c=$?
  if [ "$rc_c" = "0" ]; then
    ok "one-liner bueno: la fase 1 termina con rc=0"
  else
    mal "one-liner bueno: la fase 1 termina con rc=$rc_c (deberia ser 0)"
  fi
  if grep -q "instalacion OK" "$D/c.salida"; then
    ok "one-liner bueno: se dice que la instalacion fue OK"
  else
    mal "one-liner bueno: NO se dice que la instalacion fue OK"
  fi
  if grep -q "(instalado)" "$D/c.salida"; then
    ok "one-liner bueno: se ve la salida del one-liner"
  else
    mal "one-liner bueno: NO se ve la salida del one-liner"
  fi
  if [ "$FALLO_INSTALAR" = "0" ]; then
    ok "one-liner bueno: NO se marca FALLO_INSTALAR"
  else
    mal "one-liner bueno: se marca FALLO_INSTALAR (no deberia)"
  fi
}

# ===========================================================================
# SERIES G: EL SCRIPT ÚNICO (tools/megadaemon-movil.sh)
# ===========================================================================
# MEASURED (2026-11-29, mobile, 3rd pass): the boss executed the scripts
# `407f494` (los de ANTES de los arreglos) => la instalacion fallo con un
# "0 MB free" FALSE and the verifier pasted the PIDs.  With everything in one
# solo script (`--solo=verificar` no toca nada) estas comprobaciones son
# those that shield the path that is really used on the mobile.
#
# --- G1) the single script detects the roles by the argv (and not the wrappers)
caso_g_01_el_script_unico_detecta_los_roles() {
  local VP="$L/g1" VS="$L/g1/svc" VF="$L/g1/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  mkdir -p "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  mkdir -p "$VF/101"
  printf 'setsid\0nohup\0sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/101/cmdline"
  mkdir -p "$VF/102"
  printf 'sh\0-c\0sh %s\0' "$VS/99-megadaemon.sh" > "$VF/102/cmdline"
  mkdir -p "$VF/104"
  printf 'sh\0%s\0' "$VS/97-megadaemon-keeper.sh" > "$VF/104/cmdline"
  mkdir -p "$VF/105"
  printf 'sh\0%s\0' "$VS/tunnel-watchdog.sh" > "$VF/105/cmdline"
  mkdir -p "$VF/106"
  printf 'cloudflared\0tunnel\0' > "$VF/106/cmdline"
  mkdir -p "$VF/107"
  printf '%s\0' "$VP/megadaemon-core" > "$VF/107/cmdline"
  for f in 99-megadaemon.sh 97-megadaemon-keeper.sh 98-cloudflared.sh 91-adb-tcp.sh; do
    echo "sh" > "$VS/$f"
  done
  printf 'https://abc-def.trycloudflare.com' > "$VP/tunnel.url"
  : > "$L/g1.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g1.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g1.salida" 2>&1

  if grep -q '\[PASA\]      supervisor: 1 proceso' "$L/g1.salida"; then
    ok "el script unico ve 1 solo supervisor (los envoltorios no cuentan)"
  else
    mal "el script unico NO ve 1 solo supervisor"
  fi
  if grep -q '\[FALLA\]     supervisor: ' "$L/g1.salida"; then
    mal "el script unico cuenta los envoltorios como supervisores"
  else
    ok "el script unico NO cuenta los envoltorios como supervisor"
  fi
  if grep -q 'el supervisor vivo es el canónico' "$L/g1.salida"; then
    ok "el script unico reconoce al supervisor canonico"
  else
    mal "el script unico NO reconoce al supervisor canonico"
  fi
  if grep -q '=== VEREDICTO: ' "$L/g1.salida"; then
    ok "el script unico acaba con un veredicto"
  else
    mal "el script unico NO acaba con un veredicto"
  fi
}

# --- G2) the PID is read from the FIRST field of the PID file ------------------
caso_g_02_el_script_unico_lee_el_pid_por_el_primer_campo() {
  local VP="$L/g2" VS="$L/g2/svc" VF="$L/g2/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF" "$VF/300"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/300/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  printf '300 123456\n' > "$VP/supervisor.pid"
  : > "$L/g2.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g2.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g2.salida" 2>&1

  if grep -q "supervisor: pid=300 VIVO" "$L/g2.salida"; then
    ok "el script unico lee el PID del primer campo"
  else
    mal "el script unico NO lee bien el PID del fichero de PID"
  fi
  if grep -qE "supervisor: pid=[0-9]{6,}" "$L/g2.salida"; then
    mal "el script unico PEGA los dos numeros del fichero de PID"
  else
    ok "el script unico no pega los dos numeros del fichero de PID"
  fi
}

# --- G3) REGRESION: "0 MB libres" con 78 MB de verdad -----------------------
# MEASURED (2026-11-29, movil, 3a pasada): el `df` se leia con `tail -1` => el
# RUIDO del shell ("shell history functions 0 0 0") era la ultima linea => 0 KB
# => "quedan 0 MB libres" con 26 GB de verdad => el instalador se negaba a
# install.  Here you put that noise IN FRONT and check that the unique script
# lee la LINEA correcta.
caso_g_03_el_script_unico_no_dice_cero_mb() {
  local VP="$L/g3" VS="$L/g3/svc" VF="$L/g3/proc" BD="$L/g3/bin"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF" "$BD"
  cat > "$BD/df" <<EOF
#!/bin/sh
echo "Filesystem 1K-blocks Used Available Use% Mounted on"
# The noise IN FRONT and BEHIND: the df DATA line is the one with 6
# fields, field 5 with "%" and 6 a route => the noise cannot make
# ella.  OJO: heredoc SIN comillas => los $ hay que escaparlos.
echo "shell history functions 0 0 0"
echo "/dev/block/dm-5 100000 20000 80000 25% $VP"
echo "/data/adb/megadaemon/state/oneliner.sh[1984]: fc: history functions not available"
EOF
  chmod 755 "$BD/df"
  : > "$L/g3.log"

  PATH="$BD:$PATH" MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g3.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g3.salida" 2>&1

  if grep -q "78 MB libres" "$L/g3.salida"; then
    ok "el script unico lee la LINEA de df (78 MB, no 0)"
  else
    mal "el script unico NO lee la linea de df (dice otra cosa)"
  fi
  if grep -q "0 MB libres" "$L/g3.salida"; then
    mal "el script unico dice 0 MB libres (el ruido del shell lo rompe)"
  else
    ok "el script unico NO dice 0 MB libres"
  fi
}

# --- G4) --solo=verificar es de SOLO LECTURA ---------------------------------
caso_g_04_el_solo_verificar_no_toca_nada() {
  local VP="$L/g4" VS="$L/g4/svc" VF="$L/g4/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF" "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  : > "$L/g4.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g4.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g4.salida" 2>&1

  if grep -q "parado " "$L/g4.salida"; then
    mal "--solo=verificar PARO procesos"
  else
    ok "--solo=verificar no para ningun proceso"
  fi
  if grep -q "arrancado" "$L/g4.salida"; then
    mal "--solo=verificar ARRANCO algo"
  else
    ok "--solo=verificar no arranca nada"
  fi
  if grep -q "=== 5/5 verificando ===" "$L/g4.salida"; then
    ok "--solo=verificar hace la fase de verificacion"
  else
    mal "--solo=verificar NO hace la fase de verificacion"
  fi
}

# --- G5) the verdict: the numbers add up and the exit code is 1 --------
caso_g_05_el_script_unico_da_el_veredicto_y_el_codigo_de_salida() {
  local VP="$L/g5" VS="$L/g5/svc" VF="$L/g5/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  : > "$L/g5.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g5.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g5.salida" 2>&1
  rc=$?

  _v=$(grep -o 'VEREDICTO: [0-9]* PASA / [0-9]* FALLA / [0-9]* SIN DATOS (de [0-9]*)' \
       "$L/g5.salida" | head -1)
  if [ -n "$_v" ]; then
    ok "el script unico imprime el veredicto con los 4 numeros"
  else
    mal "el script unico NO imprime el veredicto con los 4 numeros"
  fi
  _p=$(printf '%s' "$_v" | sed -n 's/.*: \([0-9]*\) PASA.*/\1/p')
  _f=$(printf '%s' "$_v" | sed -n 's/.* \/ \([0-9]*\) FALLA.*/\1/p')
  _s=$(printf '%s' "$_v" | sed -n 's/.*FALLA \/ \([0-9]*\) SIN DATOS.*/\1/p')
  _t=$(printf '%s' "$_v" | sed -n 's/.*(de \([0-9]*\)).*/\1/p')
  if [ "$((_p + _f + _s))" = "$_t" ]; then
    ok "los numeros del veredicto cuadran ($_p + $_f + $_s = $_t)"
  else
    mal "los numeros del veredicto NO cuadran ($_p + $_f + $_s != $_t)"
  fi
  if [ "$_f" -gt 0 ] && [ "$rc" = "1" ]; then
    ok "hay FALLAs y el codigo de salida es 1"
  else
    mal "hay FALLAs ($_f) pero el codigo de salida es $rc (deberia ser 1)"
  fi
}

# --- G6) the load is ATTRIBUTED: high load with the stack calm is NOT FAILURE -
# MEASURED (2026-11-29, movil, 3a pasada): load1=23.38 y el verificador decia
# "el stack se multiplica" => era FALSO (el mayor consumidor era el
# explorador de Samsung al 133%; nuestro daemon iba al 13% real).
caso_g_06_la_carga_alta_no_es_falla_del_stack() {
  local VP="$L/g6" VS="$L/g6/svc" VF="$L/g6/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF" "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  # /proc lie: high load and a process that consumes LITTLE.
  echo "23.38 25.66 24.08 4/6482 5817" > "$VF/loadavg"
  echo "1000.00 2000.00" > "$VF/uptime"
  echo "MemAvailable: 3726000 kB" > "$VF/meminfo"
  # stat: pid (comm) state ppid pgrp sess tty tpgid flags minflt cminflt
  #       majflt cmajflt utime stime cutime cstime prio nice thr itreal
  #       starttime ...
  printf '100 (sh) S 1 1 1 0 0 0 0 0 0 10 0 0 0 0 0 1 0 100 0 0 0 0 0\n' \
    > "$VF/100/stat"
  : > "$L/g6.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g6.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g6.salida" 2>&1

  if grep -q "carga (load1) = 23.38: alta, pero NO es de nuestro stack" "$L/g6.salida"; then
    ok "carga alta con el stack tranquilo: NO es FALLA del stack"
  else
    mal "carga alta con el stack tranquilo: no se atribuye bien"
  fi
  if grep -q '\[FALLA\]     carga (load1)' "$L/g6.salida"; then
    mal "la carga se cuenta como FALLA aunque el stack este tranquilo"
  else
    ok "la carga NO se cuenta como FALLA con el stack tranquilo"
  fi
}

# --- G7) carga alta CON el stack cargando => FALLA (no se oculta) -----------
caso_g_07_la_carga_alta_con_el_stack_cargando_es_falla() {
  local VP="$L/g7" VS="$L/g7/svc" VF="$L/g7/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF" "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  echo "sh" > "$VS/99-megadaemon.sh"
  echo "23.38 25.66 24.08 4/6482 5817" > "$VF/loadavg"
  echo "100.00 200.00" > "$VF/uptime"
  echo "MemAvailable: 3726000 kB" > "$VF/meminfo"
  # utime=6000 (60 s de CPU) con 100 s de vida => 60% de un nucleo.
  # NOTE: after "pid (comm)" field 12 is utime and field 20 is starttime.
  printf '100 (sh) S 1 1 1 0 0 0 0 0 0 0 6000 0 0 0 0 0 1 0 0 0 0 0 0\n' \
    > "$VF/100/stat"
  : > "$L/g7.log"

  MD_PREFIX="$VP" MD_SVC="$VS" MD_PROC="$VF" MD_LOG="$L/g7.log" \
    sh "$RAIZ/tools/megadaemon-movil.sh" --solo=verificar > "$L/g7.salida" 2>&1

  if grep -q '\[FALLA\].*carga (load1) = 23.38 Y nuestro stack usa' "$L/g7.salida"; then
    ok "carga alta CON el stack cargando: FALLA (no se oculta)"
  else
    mal "carga alta CON el stack cargando: NO se marca como FALLA"
  fi
}

# --- G8) the single script CANNOT install silently ------------------------
# MEASURED (2026-11-29): con el one-liner pasado por TUBERIA a `sh -s`, si la
# descarga fallaba `sh -s` recibia la entrada VACIA y salia con rc=0 SIN
# HACER NADA => el movil se quedaba con el binario viejo sin avisar.  El
# single script downloads to a FILE, validates it and looks at its rc.
caso_g_08_el_script_unico_no_instala_en_silencio() {
  local D="$L/g8"
  rm -rf "$D"; mkdir -p "$D"
  export MD_LIB_ONLY=1 MD_PROC="$L/proc-falso"
  # shellcheck disable=SC1091
  . "$RAIZ/tools/megadaemon-movil.sh"
  STATE="$D"
  BUSCADOR=curl

  descargar() { return 22; }
  FALLO_INSTALAR=0
  fase_instalar > "$D/a.salida" 2>&1
  rc_a=$?
  if [ "$rc_a" != "0" ]; then
    ok "descarga rota: la fase 1 devuelve error (rc=$rc_a)"
  else
    mal "descarga rota: la fase 1 devuelve 0 (falla EN SILENCIO)"
  fi
  if grep -q "FALLO al descargar el one-liner" "$D/a.salida"; then
    ok "descarga rota: se avisa de que no se pudo descargar"
  else
    mal "descarga rota: NO se avisa de que no se pudo descargar"
  fi

  descargar() { head -c 2000 /dev/zero | tr '\0' 'X'; return 0; }
  FALLO_INSTALAR=0
  fase_instalar > "$D/b.salida" 2>&1
  rc_b=$?
  if [ "$rc_b" != "0" ] && grep -q "no es el one-liner" "$D/b.salida"; then
    ok "no-one-liner: error visible (rc=$rc_b)"
  else
    mal "no-one-liner: NO se ve el error (rc=$rc_b)"
  fi

  descargar() {
    { printf '#!/bin/sh\n# megadaemon-oneliner.sh\n'
      head -c 1200 /dev/zero | tr '\0' '#'
      printf '\ncase "$1" in --instalar) echo "  (instalado)"; exit 0;; esac\nexit 0\n'
    }
    return 0
  }
  FALLO_INSTALAR=0
  fase_instalar > "$D/c.salida" 2>&1
  rc_c=$?
  if [ "$rc_c" = "0" ] && grep -q "instalacion OK" "$D/c.salida"; then
    ok "one-liner bueno: se instala y se ve el rc (rc=$rc_c)"
  else
    mal "one-liner bueno: NO se instala bien (rc=$rc_c)"
  fi
  if [ "$FALLO_INSTALAR" = "0" ]; then
    ok "one-liner bueno: NO se marca FALLO_INSTALAR"
  else
    mal "one-liner bueno: se marca FALLO_INSTALAR (no deberia)"
  fi
}

# --- G9) the unique script is UP TO DATE with its sources -------------------------
# The unique script (tools/megadaemon-movil.sh) is ASSEMBLED with the pieces already
# probadas de los otros dos (herramientas/generar-movil.py).  Si alguien edita
# one of the two and does not regenerate, the single script becomes OLD: the bank
# detecta aqui.
caso_g_09_el_script_unico_esta_al_dia() {
  local T="$L/g9.sh"
  local GEN="$RAIZ/crates/herramientas/target/release/md-generar-movil"
  if [ ! -x "$GEN" ]; then
    printf '  OMITIDO el script unico esta al dia (no hay md-generar-movil)\n'
    return 0
  fi
  "$GEN" "$T" >/dev/null 2>&1
  if diff -q "$T" "$RAIZ/tools/megadaemon-movil.sh" >/dev/null 2>&1; then
    ok "el script unico esta al dia con sus fuentes"
  else
    mal "el script unico esta VIEJO: ejecuta crates/herramientas/target/release/md-generar-movil"
  fi
}
