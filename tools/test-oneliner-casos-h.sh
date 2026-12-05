#!/usr/bin/env bash
# ===========================================================================
# BANCO DEL INSTALADOR — SERIE H: el mecanismo de ejecución y el autocontenido
# ===========================================================================
# Qué prueba esta serie: que el instalador NO depende de que el shell pueda
# ejecutar una ORDEN EN UNA CADENA (`eval` / `sh -c`), y que el paquete
# autocontenido (el que lleva todo dentro) instala SIN RED.
#
# Por qué importa: MEASURED (2026-11-29 y 2026-11-30, móvil) que en el
# teléfono NINGUNO de los dos mecanismos respondía:
#   * 2026-11-29: las órdenes que pasaban por `sh -c` fallaban (`df` vacío,
#     `cp` que no copiaba, `tar` que no extraía);
#   * 2026-11-30: las que pasaban por `eval` fallaban igual (la búsqueda del
#     binario en el bundle devolvía vacío => "el bundle no trae el binario",
#     con el bundle CORRECTO delante: 13.643.622 B y sha256 OK);
#   * pero la orden DIRECTA sí funcionaba (escribir, `tar -xzf`, `cp`).
# => El instalador tiene que poder instalar por la vía DIRECTA y MEDIR qué
#    mecanismo funciona, en vez de suponerlo.
#
# FIDELIDAD: cada caso de esta serie falla con el código de antes del arreglo
# (el que iba todo por `r`).  Eso es lo que los hace útiles.
#
# MEASURED/NOT MEASURED: MEASURED en el laboratorio falso del banco (2026-11-30).
# ===========================================================================

# --- H01 ---------------------------------------------------------------------
# Qué prueba: con el mecanismo por CADENA roto (como en el móvil, donde ni
#            `eval` ni `sh -c` respondían), el instalador INSTALA igual
#            (porque la búsqueda del binario y la copia van DIRECTAS).
# Por qué importa: es EXACTAMENTE el fallo de la 6ª vuelta del jefe
#            ("el bundle no trae el binario" con el bundle delante).
# Con el código viejo este caso falla: el binario NO se instala.
caso_h_01_eval_roto_el_binario_se_instala_igual() {
  R_ROTO=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que el bundle no trae el binario" \
    'no trae el binario'
  comprobar "el binario quedo instalado en el prefijo" existe "$PRE/megadaemon-core"
  comprobar "el binario instalado es ejecutable" ejecutable "$PRE/megadaemon-core"
}

# --- H02 ---------------------------------------------------------------------
# Qué prueba: con los DOS mecanismos rotos (el por cadena y el `sh -c`),
#            el instalador INSTALA igual.
# Por qué importa: los dos mecanismos caidos a la vez NO pueden dejar el
#            móvil sin daemon: la vía directa es la que decide.
caso_h_02_los_dos_mecanismos_roto_aun_instala() {
  R_ROTO=1
  ROMPER_SH=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que no se pudo extraer el bundle" \
    'no se pudo extraer el bundle'
  no_salida_mensaje "el instalador NO dice que el bundle no trae el binario" \
    'no trae el binario'
  comprobar "el binario quedo instalado en el prefijo" existe "$PRE/megadaemon-core"
}

# --- H03 ---------------------------------------------------------------------
# Qué prueba: el instalador MIDE que mecanismo de ejecucion usa y lo DICE
#            (no se traga el error): el log tiene que decirlo.
# Por qué importa: el jefe pide dejar de adivinar: el log tiene que decir
#            el error literal de cada intento y que mecanismo acaba usando.
caso_h_03_el_instalador_dice_que_mecanismo_usa() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "el instalador dice que mecanismo usa" \
    'mecanismo de ejecucion: '
}

# --- H04 ---------------------------------------------------------------------
# Qué prueba: con el `eval` roto, el instalador NO se ARRASTRA: instala el
#            binario nuevo y no lo deshace (antes, la comprobacion
#            "test -x" via `r` daba FALSO => ROLLBACK => el móvil se
#            quedaba con el binario VIEJO).
# Por qué importa: el rollback era el motivo por el que, aun instalando, el
#            móvil no cambiaba de version.
caso_h_04_no_hay_rollback_del_binario_nuevo() {
  R_ROTO=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO deshizo lo que instalo" \
    'binario anterior restaurado'
  no_salida_mensaje "el instalador NO dice que no quedo ejecutable" \
    'no quedó ejecutable'
  comprobar "el binario nuevo esta en su sitio" existe "$PRE/megadaemon-core"
}

# --- H05 ---------------------------------------------------------------------
# Qué prueba: si la versión instalada NO es la del release, el instalador
#            ACTUALIZA aunque el túnel responda (y sin tocar el túnel).
# Por qué importa: MEASURED (2026-11-30, móvil) el atajo de idempotencia viejo
#            (binario + túnel vivo) IMPEDÍA la actualización: el móvil se
#            quedaba en la versión anterior para siempre.  Es justo lo que
#            le pasó al jefe en la 6ª vuelta (binario viejo, túnel vivo).
# Con el código viejo este caso falla: el instalador dice "no toco nada".
caso_h_05_version_antigua_se_actualiza_aunque_el_tunel_responda() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  URL1=$(cat "$ST/tunnel.url" 2>/dev/null)
  # El móvil del jefe: el binario instalado es de una release VIEJA (la
  # instalación anterior no dejó el registro de versión).
  printf 'vrelease-vieja\n' > "$PRE/.release"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO se saltó la actualización" 'no toco nada'
  salida_mensaje "el instalador actualizó el binario" 'binario instalado'
  URL2=$(cat "$ST/tunnel.url" 2>/dev/null)
  comprobar "la URL del túnel NO cambió (no se relanzó cloudflared)" \
    [ -n "$URL1" ] && [ "$URL1" = "$URL2" ]
  comprobar "la versión instalada es ahora la del release" \
    [ "$(cat "$PRE/.release" 2>/dev/null | head -1)" = "vabc1234" ]
}

# --- H06 ---------------------------------------------------------------------
# Qué prueba: el one-liner AUTOCONTENIDO (el paquete va DENTRO, como el
#            instalador .run de los drivers de NVIDIA) instala SIN RED.
# Por qué importa: la instalación normal son TRES pasos de red (el script,
#            el bundle y su sha256).  Con cualquiera de los tres caído, el
#            móvil se queda sin daemon.  Con el autocontenido: UNA descarga
#            y CERO red después.
# MEASURED/NOT MEASURED: MEASURED 2026-11-30 (laboratorio falso del banco).
caso_h_06_el_autocontenido_instala_sin_red() {
  local D="$L/h6"
  rm -rf "$D"; mkdir -p "$D"
  preparar_lab
  # Las rutas del móvil -> las del laboratorio (el payload lleva dentro los
  # scripts, y en el laboratorio los paths son otros).
  printf 's#/data/adb/megadaemon#%s#g\ns#/data/adb/service.d#%s#g\ns#/data/data/com.termux/files/usr/bin#%s#g\n' \
    "$PRE" "$SVC" "$L/termux" > "$D/sed.txt"
  if ! "$RAIZ/crates/herramientas/target/release/md-movil-autocontenido" \
        "$L/bundle/mdo.tar.gz" "$D/auto.sh" "$D/sed.txt" > "$D/build.log" 2>&1; then
    mal "el autocontenido no se pudo construir"
    sed 's/^/    /' "$D/build.log" | head -5
    return 0
  fi
  ok "el autocontenido se construyo"
  # El paquete va DENTRO: el fichero pesa mas que la cabecera (o sea: hay
  # payload pegado detras).
  _cab=$(wc -c < "$D/auto.sh" | tr -d ' ')
  _pb=$(grep -a '^#PAYLOAD_BYTES=' "$D/auto.sh" | cut -d= -f2 | tr -d ' \r')
  case "$_pb" in ''|*[!0-9]*) _pb=0 ;; esac
  if [ "$_pb" -gt 1000 ] && [ "$_cab" -gt "$_pb" ]; then
    ok "el paquete va DENTRO ($_pb B de $_cab B)"
  else
    mal "el paquete NO va dentro (cabecera=$_cab payload=$_pb)"
  fi
  # Y AHORA lo importante: se ejecuta SIN RED (MD_NET=down) y tiene que
  # instalar el binario desde el paquete local.
  rm -f "$PRE/megadaemon-core"
  MD_NET=down MD_PROC="$L/proc-falso" MD_TMP="$D/tmp" \
    PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    sh "$D/auto.sh" > "$D/salida.log" 2>&1
  _rc=$?
  # El veredicto final del laboratorio NO es el de un movil de verdad (aqui no
  # hay daemon escuchando ni tunel real): lo que se comprueba es que la
  # INSTALACION (la fase 1/5) salio bien.
  if grep -q "binario instalado" "$D/salida.log"; then
    ok "la fase 1/5 instalo el binario"
  else
    mal "la fase 1/5 NO instalo el binario"
  fi
  if grep -q "la instalacion HA FALLADO" "$D/salida.log"; then
    mal "la fase 1/5 fallo (mira el log)"
  else
    ok "la fase 1/5 no fallo"
  fi
  if [ -x "$PRE/megadaemon-core" ]; then
    ok "el binario se instalo DESDE EL PAQUETE LOCAL (sin red)"
  else
    mal "el binario NO se instalo (el paquete local no llego)"
  fi
  if grep -q "paquete local" "$D/salida.log"; then
    ok "el instalador dice que uso el paquete local"
  else
    mal "el instalador NO dice que uso el paquete local"
  fi
  if grep -q "no se pudo resolver el release" "$D/salida.log"; then
    mal "el instalador intento resolver el release (deberia usar el paquete local)"
  else
    ok "el instalador NO intento resolver el release"
  fi
}

# --- H07 ---------------------------------------------------------------------
# Qué prueba: la sonda del mecanismo mide la FORMA EXACTA que usa `r` (una
#            orden con su redireccion, dentro de una funcion con la salida
#            redirigida).  Si midiera otra forma, elegiria un mecanismo que
#            luego no sirve y el movil se quedaria sin datos (tunel, informe).
# Por qué importa: MEASURED (2026-11-30, movil) la sonda de antes decia
#            "eval funciona" (por la forma con `&& cat`) mientras que `r`
#            (forma de una sola orden) NO funcionaba: el mecanismo elegido era el
#            equivocado.  Aqui se simula justo ese `sh`.
# Con el codigo viejo este caso falla: el instalador se queda sin instalar.
caso_h_07_la_sonda_mide_la_forma_que_usa_r() {
  PREFIX_0700=1
  ROMPER_SU_FORMA=1
  preparar_lab
  if [ "$USUARIO_DISPONIBLE" != "1" ]; then
    omitir "este entorno no permite escalada (ni root con cc, ni usuario de pruebas)"
    return
  fi
  correr_instalador_como_usuario --instalar --sin-telemetria
  # La escalada (`su`) de mentira solo admite la forma "orden && cat" (la de
  # la sonda VIEJA).  La sonda nueva, que mide la forma EXACTA de `r`, tiene
  # que decir que NO sirve (con el error literal) en vez de darlo por bueno.
  salida_mensaje "la sonda dice que la escalada NO sirve (la sonda mide la forma exacta)" \
    'no soporta la forma de una sola orden'
  no_salida_mensaje "la sonda NO dice que la escalada funciona" \
    'mecanismo de ejecucion: as_root'
}

# --- H08 ---------------------------------------------------------------------
# Qué prueba: el instalador MATA los `tr` COLGADOS que dejaron las versiones
#            viejas del stack.
# Por qué importa: MEASURED (2026-11-30, movil): esas versiones leian el
# cmdline de LOS 849 procesos con un `tr` POR CADA UNO, y lo hacian 4 scripts
# cada 60 s => la cola de `tr` se acumulo (2 procesos con 3 h de CPU cada
# uno) => load1=26 y el daemon NO arrancaba (el verificador daba 5 FALLA).
# Con el stack viejo, reinstalar NO lo arreglaba: los `tr` seguian ahi.
# Con este codigo, el instalador los mata (firma del argv: tr, "\0", " ").
caso_h_08_mata_los_tr_colgados() {
  preparar_lab
  # Un `tr` con la firma del stack viejo (argv: tr, "\0", " ").
  tr '\0' ' ' < /dev/zero > /dev/null 2>&1 &
  sleep 0.5
  # El PID real del `tr` (el shell puede haber creado un subshell antes).
  _real=""
  for _p in /proc/[0-9]*; do
    case "$(readlink "$_p/exe" 2>/dev/null)" in */tr) _real=${_p##*/}; break ;; esac
  done
  if [ -z "$_real" ]; then
    omitir "el sandbox no deja crear un tr de prueba"
    return 0
  fi
  # El `grep` del laboratorio es de mentira: intercepta cualquier busqueda en
  # /proc/*/cmdline y devuelve la lista FICTA que fija el escenario (la clave
  # es el patron con los caracteres no alfanumericos cambiados por "_": el
  # patron "\0" => "_0").  Se apunta el PID REAL del `tr`.
  mkdir -p "$LAB_PROC"
  printf '%s\n' "$_real" > "$LAB_PROC/_0.pids"
  correr_instalador --instalar --sin-telemetria
  sleep 0.4
  if grep -q "kill $_real" "$MD_KILLS" 2>/dev/null; then
    ok "el instalador mato el tr COLGADO (el movil deja de ir con load 26)"
  else
    mal "el instalador NO mato el tr COLGADO (el movil se queda con load 26)"
  fi
  if grep -q "COLGADO" "$OUT" 2>/dev/null; then
    ok "el instalador dice en el log que mato un tr COLGADO"
  else
    mal "el instalador no dice que mato un tr COLGADO"
  fi
  kill -9 "$_real" 2>/dev/null
}

# --- H09 ---------------------------------------------------------------------
# Qué prueba: el diagnóstico del daemon NUNCA se pasa por argv a una orden
#            externa: va SIEMPRE por un fichero.
# Por qué importa: MEASURED (2026-11-30, móvil) que el `printf '%s' "$_djson"`
#            devolvía "Argument list too long" (E2BIG: el ARG_MAX de ese móvil
#            es ~64 KB y el diagnóstico pesa ~61 KB) => las TRES comprobaciones
#            del diagnóstico salían "sin datos" y el veredicto mentía.
#            ⚠️ En el laboratorio el `printf` es el BUILTIN de bash (los
#            builtins no hacen execve => no hay E2BIG aquí), así que el fallo
#            dinámico no se puede reproducir en el banco: por eso el caso
#            comprueba la ESTRUCTURA (el blob va por fichero) y, además, que
#            el instalador siga extrayendo bien los datos con un diagnóstico
#            gigante (de ~192 KB).
# Con el código viejo este caso falla: el blob pasaba por argv.
caso_h_09_el_diagnostico_no_pasa_por_argv() {
  preparar_lab
  if grep -qF "printf '%s' \"\$_djson\"" "$RAIZ/deploy/megadaemon-oneliner.sh"; then
    mal "el diagnostico se pasa por argv (E2BIG en el movil)"
  else
    ok "el diagnostico NO se pasa por argv"
  fi
  if grep -qF '_dfile=' "$RAIZ/deploy/megadaemon-oneliner.sh"; then
    ok "el diagnostico se lee de un fichero"
  else
    mal "el diagnostico NO se lee de un fichero"
  fi
  # Y con un diagnostico gigante (~192 KB) los datos se siguen extrayendo.
  MD_DIAG_GRANDE=1
  export MD_DIAG_GRANDE
  correr_instalador --instalar --sin-telemetria
  unset MD_DIAG_GRANDE
  if grep -q "supervisores: sin datos" "$OUT" 2>/dev/null; then
    mal "con un diagnostico gigante no se extrajeron los datos"
  else
    ok "con un diagnostico gigante se extrajeron los datos"
  fi
  if grep -q "Argument list too long" "$OUT" 2>/dev/null; then
    mal "el instalador complains de E2BIG (argv)"
  else
    ok "el instalador no complains de E2BIG"
  fi
}
