#!/usr/bin/env bash
# =============================================================================
# test-oneliner-casos-e.sh — ESCENARIOS E: el RESTAURADOR del móvil.
#
# QUÉ CUBRE ESTE FICHERO
# ----------------------
# `tools/restaurar-movil.sh` es lo que el jefe ejecuta para dejar el móvil
# limpio SIN reiniciarlo.  Detecta los roles (supervisor, keeper, watchdog,
# cloudflared, daemon) leyendo el argv de cada proceso, elemento a elemento.
#
# MEDIDO (2026-11-28, banco): esa detección estaba ROTA, y EN SILENCIO.
# `grep -q "$2\$"` produce el patrón `99-megadaemon\.sh$$` (DOS anclas de
# fin); GNU grep lo trata como un `$` LITERAL => no casa con NADA y no dice
# error.  El restaurador era CIEGO: paraba 0 procesos, no dejaba uno de cada
# y la verificación final reportaba "vivos: 0" para todos los roles.
#
# Estos escenarios montan un `/proc` FALSO con el argv real de cada rol
# (incluida la copia `.bak-50k`, que tiene la ruta canónica como PREFIJO) y
# comprueban que la detección es la correcta: el canónico se ve, la copia no.
#
# NADA de red ni de root: el restaurador se carga en MODO BIBLIOTECA
# (MD_LIB_ONLY=1 => sólo define funciones, no ejecuta las fases) contra el
# `/proc` falso (MD_PROC).  Los PID son de mentira y NUNCA se matan (aquí no
# se llama a `matar_rol` ni a `dejar_un_supervisor`: eso mata de verdad).
# =============================================================================

# Monta un argv falso de /proc/<pid>/cmdline (NUL-separado, como el real).
argv_falso() {
  local pid="$1"; shift
  local dir="$L/proc-falso/$pid"
  mkdir -p "$dir"
  : > "$dir/cmdline"
  local a
  for a in "$@"; do printf '%s\000' "$a" >> "$dir/cmdline"; done
}

# Carga el restaurador en modo biblioteca y deja sus funciones visibles.
cargar_restaurador() {
  local _svc="$SVC" _st="$ST" _pre="$PRE" _log="$LOG" _out="$OUT"
  export MD_LIB_ONLY=1 MD_PROC="$L/proc-falso"
  set --
  # shellcheck disable=SC1091
  . "$RAIZ/tools/restaurar-movil.sh"
  # El restaurador define PREFIX/SVC/STATE: se restauran para no tocar el
  # laboratorio del banco.
  SVC="$_svc"; ST="$_st"; PRE="$_pre"; LOG="$_log"; OUT="$_out"
}

# --- E1) cada rol se detecta por su argv, y la copia .bak NO --------------
caso_e_01_el_restaurador_detecta_los_roles_por_el_argv() {
  # MEDIDO (2026-11-28): con el patrón roto (dos anclas) NO se encontraba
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
  # Los 5 roles tienen que cubrir EXACTAMENTE los 5 procesos del stack: ni
  # el restaurador (106) ni la copia .bak (101) se cuelan en ningún rol.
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

# --- E2) el "pastel" de procesos del móvil se cuenta COMPLETO --------------
caso_e_02_el_restaurador_cuenta_el_pastel_de_procesos() {
  # MEDIDO (2026-11-28, móvil): 4 supervisores, 4 watchdogs, 5 cloudflared
  # y 6 daemons.  El restaurador tiene que verlos TODOS (luego deja uno de
  # cada).  Con la detección rota veía 0 de todo.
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

# --- E3) el verificador NO cuenta los ENVOLTORIOS como el rol --------------
# MEDIDO (2026-11-28, movil): el restaurador decia "1 supervisor" y el
# verificador "3" => no era multiplicacion: `setsid nohup sh <canonico>` y
# `sh -c <canonico>` llevan el rol en su argv pero son el LANZADOR.
caso_e_03_el_verificador_no_cuenta_los_envoltorios() {
  local VP="$L/veri"
  local VS="$L/veri/svc"
  local VF="$L/veri/proc"
  rm -rf "$VP"; mkdir -p "$VP/state" "$VS" "$VF"
  # El supervisor REAL (argv = la ruta canonica del lab).
  mkdir -p "$VF/100"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/100/cmdline"
  # Dos ENVOLTORIOS del mismo supervisor: NO son el supervisor.
  mkdir -p "$VF/101"
  printf 'setsid\0nohup\0sh\0%s\0' "$VS/99-megadaemon.sh" > "$VF/101/cmdline"
  mkdir -p "$VF/102"
  printf 'sh\0-c\0sh %s\0' "$VS/99-megadaemon.sh" > "$VF/102/cmdline"
  # La copia .bak-50k: tampoco es el canonico.
  mkdir -p "$VF/103"
  printf 'sh\0%s\0' "$VS/99-megadaemon.sh.bak-50k" > "$VF/103/cmdline"
  # El resto de roles, uno cada uno.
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

# --- E4) el verificador LISTA los procesos (para pegar y diagnosticar) ------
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

# --- E5) el fichero de PID es "<pid> <starttime>": el PID es el 1er campo ---
# MEDIDO (2026-11-28, movil): el verificador leia TODOS los digitos del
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

# --- E6) la fase 1 NO puede fallar EN SILENCIO -------------------------------
# MEDIDO (2026-11-28): el one-liner se pasaba por TUBERIA a `sh -s`.  Si la
# descarga fallaba, `sh -s` recibia la entrada VACIA y salia con rc=0 SIN
# HACER NADA => el movil se quedaba con el binario viejo y el restaurador
# contaba la fase 1 como "instalada".  Ahora: descarga a FICHERO, se comprueba
# que no esta vacio ni es otra cosa, y se mira el rc del one-liner.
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

  # (b) descarga OK pero lo que baja NO es el one-liner => hay que verlo.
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
