#!/usr/bin/env bash
# ===========================================================================
# BANCO DEL INSTALADOR — SERIE H: el mecanismo de ejecución
# ===========================================================================
# Qué prueba esta serie: que el instalador NO depende de que el shell pueda
# ejecutar una ORDEN EN UNA CADENA (`eval` / `sh -c`).
#
# Por qué importa: MEDIDO (2026-11-29 y 2026-11-30, móvil) que en el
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
# MEDIDO/NO MEDIDO: MEDIDO en el laboratorio falso del banco (2026-11-30).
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
# Por qué importa: MEDIDO (2026-11-30, móvil) el atajo de idempotencia viejo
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
