#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
generar-movil.py — ENSAMBLA tools/megadaemon-movil.sh (el script único).

POR QUÉ EXISTE: el script único del móvil (instalar + restaurar + verificar)
NO es una copia a mano: se ENSAMBLA con las piezas YA PROBADAS de los dos
scripts que lo preceden:

  * tools/restaurar-movil.sh        → los helpers (detección de roles, parada,
                                      arranque) y las fases 0/5 .. 4/5
  * tools/verificar-movil-dentro.sh → los helpers (CPU real, puertos) y las
                                      20 comprobaciones

Si se edita cualquiera de los dos, hay que regenerar:

    python3 tools/generar-movil.py

Y el banco (caso_g_09) comprueba que el fichero del repo está AL DIA: si no,
el banco falla.  Así el script único nunca puede quedar viejo.
"""
import os
import sys

RAIZ = os.path.dirname(os.path.abspath(__file__))
SALIDA = sys.argv[1] if len(sys.argv) > 1 else os.path.join(RAIZ, "megadaemon-movil.sh")

rest = open(os.path.join(RAIZ, 'restaurar-movil.sh')).read()
veri = open(os.path.join(RAIZ, 'verificar-movil-dentro.sh')).read()

def cut(texto, ini, fin=None):
    i = texto.index(ini)
    j = texto.index(fin, i) if fin else len(texto)
    return texto[i:j].rstrip() + "\n"

REST_HELPERS = cut(rest, "# --- helpers: el argv de un proceso, ELEMENTO a elemento",
                    "# --- descargar: el `curl` de Termux NO esta en el PATH de root")
REST_DL      = cut(rest, "# --- descargar: el `curl` de Termux NO esta en el PATH de root",
                    "# --- 0/5 ESPACIO")
REST_FASES   = cut(rest, "# --- 0/5 ESPACIO", "# --- 5/5 VERIFICAR")
VERI_HELPERS = cut(veri, "# El % de CPU REAL de un proceso", "\ncontar_roles\n")
VERI_CHECKS_A = cut(veri, "# --- 1) service.d: sólo los canónicos", "# --- 19) EL DISCO")
VERI_CHECKS_B = cut(veri, "# --- 19) EL DISCO", "# --- veredicto")

CABECERA = r'''#!/bin/sh
# ===========================================================================
# megadaemon-movil.sh — UN SÓLO SCRIPT PARA TODO EL MÓVIL
# ===========================================================================
# Qué hace, en este orden, y con UN veredicto al final:
#   0. ESPACIO   : cuánto hay y quién lo ocupa (poda lo NUESTRO si hace falta)
#   1. INSTALAR  : release + sha256 + binario + stack (el one-liner del repo)
#   2. PARAR     : todo el stack (primero los keepers: son los que relanzan)
#   3. LIMPIAR   : copias .bak* en service.d y URLs de túnel viejas
#   4. ARRANCAR  : UNO de cada rol (supervisor, keeper, watchdog, cloudflared,
#                  daemon) + un guardian que lo mantenga vivo
#   5. VERIFICAR : comprobaciones con PASA/FALLA/SINDATOS + veredicto
#
# CÓMO SE USA (desde Termux) — el COMANDO ÚNICO:
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
#
# O en dos pasos (si prefieres ver el fichero antes de ejecutarlo):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh
#   su -mm -c "sh $HOME/md.sh"
#
# Opciones:
#   --solo=verificar   sólo la fase 5 (SÓLO LECTURA: no para ni arranca nada)
#   --sin-instalar     no toca la release (fases 2-5)
#   --sin-guardian     no arranca el guardian
#   --timeout=N        segundos que espera el one-liner al túnel (45)
#   --token=XXX        pasa el token de GitHub al one-liner
#   --local=DIR       el paquete esta DENTRO (autocontenido): sin red
#
# CÓDIGO DE SALIDA: 0 = todo PASA · 1 = hay FALLAs · 2 = no se pudo instalar.
#
# POR QUÉ ESTE SCRIPT ES FIABLE (lo que el móvil destapó):
#   * el `df` se parsea por la LÍNEA (último campo = punto de montaje), nunca
#     por "la última línea": con el ruido del shell salía "0 MB libres" con
#     26 GB de verdad y el instalador se negaba a instalar;
#   * stderr NO se fusiona con stdout en nada que se parsea;
#   * la fase 1 descarga a un FICHERO, lo valida y mira su rc: la instalación
#     no puede fallar en silencio;
#   * un envoltorio (`setsid nohup sh …`, `sh -c …`) NO cuenta como el rol;
#   * el PID se lee del PRIMER campo del fichero de PID ("<pid> <starttime>");
#   * el % de CPU es REAL (utime+stime sobre el tiempo de vida), no el `top`
#     de un solo instante;
#   * la carga se ATRIBUYE: si el stack va tranquilo, la carga es de otro.
# ===========================================================================
set -u
# El shell de Android (mksh) escribe "fc: history functions not available" en
# stderr al salir de un script: es ruido, pero si se fusiona con stdout
# contamina lo que se parsea.  HISTFILE= lo calla.  (NUNCA `set +H`: en dash
# una opción inválida de `set` es un error FATAL que mata el script.)
HISTFILE=

PREFIX="${MD_PREFIX:-/data/adb/megadaemon}"
SVC="${MD_SVC:-/data/adb/service.d}"
STATE="${MD_STATE:-$PREFIX/state}"
LOG="${MD_LOG:-/sdcard/megadaemon.log}"
PROC="${MD_PROC:-/proc}"
CANON="$SVC/99-megadaemon.sh"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main

TOKEN=""
LOCAL=""
# MEASURED (2026-11-30, movil): con 45 s el instalador se cansaba antes de que
# el tunel levantara (el movil tarda en arrancar el stack) => decia "el movil
# NO es alcanzable todavia" y relanzaba el stack de mas (la 7a vuelta del
# jefe tardo 12 minutos).  El propio instalador usa 120 s por defecto.
TIMEOUT=120
GUARDIAN=1
MODO=todo
SIN_INSTALAR=0
# Si la fase 1 no puede instalar, el resto sigue pero el resumen lo dice.
FALLO_INSTALAR=0

OK=0
FALLO=0
SINDATOS=0
TOTAL=0
DETALLE=""
# Los contadores de rol (los rellena `contar_roles`): MEASURED (2026-11-28) los
# envoltorios (`setsid nohup sh …`, `sh -c …`) NO son el rol: son el lanzador.
C_SUP=0; C_KEE=0; C_WAT=0; C_CFL=0; C_DAE=0
P_SUP=""; SUP_CANONICO=0

while [ $# -gt 0 ]; do
  case "$1" in
    --token=*) TOKEN="${1#--token=}" ;;
    # --local=<dir>: el paquete esta DENTRO (one-liner autocontenido): no se
    # descarga nada (ni el instalador ni el bundle).
    --local=*) LOCAL="${1#--local=}" ;;
    --sin-guardian) GUARDIAN=0 ;;
    --sin-instalar) SIN_INSTALAR=1 ;;
    --solo=verificar) MODO=verificar ;;
    --solo=restaurar) MODO=restaurar ;;
    --timeout=*) TIMEOUT="${1#--timeout=}" ;;
    -h|--help) sed -n '2,42p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "opción desconocida: $1" >&2; exit 2 ;;
  esac
  shift
done

# --- modo biblioteca (para el banco) ----------------------------------------
# Con MD_LIB_ONLY=1 este script sólo DEFINE sus funciones (no ejecuta las
# fases ni exige root): así se puede probar en un laboratorio falso.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"
if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

say() { echo "[$(date -u '+%H:%M:%S')] $*"; }
res() {
  # $1 = PASA|FALLA|SINDATOS ; $2 = texto
  TOTAL=$((TOTAL + 1))
  case "$1" in
    PASA)    OK=$((OK + 1));       printf '  [PASA]      %s\n' "$2" ;;
    FALLA)   FALLO=$((FALLO + 1));  printf '  [FALLA]     %s\n' "$2" ;;
    *)  SINDATOS=$((SINDATOS + 1)); printf '  [SIN DATOS] %s\n' "$2" ;;
  esac
}

'''

PIE_A = r'''
# ===========================================================================
# EL FLUJO
# ===========================================================================
if [ "$MD_LIB_ONLY" = "1" ]; then
  return 0 2>/dev/null || exit 0
fi

echo "=== MEGADAEMON: dejando el móvil en orden (instalar + restaurar + verificar) ==="
echo "    $(date -u '+%Y-%m-%d %H:%M:%S') UTC · prefijo=$PREFIX · modo=$MODO"

case "$MODO" in
  verificar)
    say "=== sólo verificar (no se para ni se arranca nada) ==="
    ;;
  restaurar)
    say "=== restaurar (sin tocar la release) ==="
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
  *)
    fase_espacio
    if [ "$SIN_INSTALAR" = "1" ]; then
      say "=== 1/5 instalación OMITIDA (--sin-instalar) ==="
    else
      fase_instalar
    fi
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
esac

'''

# El recuento de roles se hace DESPUÉS de arrancar (el stack cambia) y ANTES
# de las comprobaciones (que leen los contadores).
PIE_B = r'''
# --- 5/5 VERIFICAR ----------------------------------------------------------
say "=== 5/5 verificando ==="
contar_roles

'''

VEREDICTO = r'''
# --- veredicto --------------------------------------------------------------
echo ""
echo "=== VEREDICTO: $OK PASA / $FALLO FALLA / $SINDATOS SIN DATOS (de $TOTAL) ==="
if [ "$FALLO" = "0" ]; then
  echo "el móvil está BIEN"
  if [ "$FALLO_INSTALAR" = "1" ]; then
    echo "AVISO: pero la instalación NO se pudo hacer (mira el paso 1/5)"
  fi
  exit 2
fi
echo "el móvil NO está bien: mira los [FALLA] de arriba"
if [ "$FALLO_INSTALAR" = "1" ]; then
  echo "(además: la instalación NO se pudo hacer — mira el paso 1/5)"
fi
echo "(para arreglarlo SIN reiniciar, vuelve a ejecutar este mismo script)"
exit 1
'''

out = (CABECERA
       + "# ===========================================================================\n"
       + "# LOS HELPERS DEL RESTAURADOR (detección de roles, parada, arranque)\n"
       + "# ===========================================================================\n"
       + REST_HELPERS + "\n"
       + REST_DL + "\n"
       + "# ===========================================================================\n"
       + "# LAS FASES 0/5 A 4/5 (espacio, instalar, parar, limpiar, arrancar)\n"
       + "# ===========================================================================\n"
       + REST_FASES + "\n"
       + "# ===========================================================================\n"
       + "# LOS HELPERS DE LA VERIFICACIÓN (roles, CPU real, puertos)\n"
       + "# ===========================================================================\n"
       + VERI_HELPERS + "\n"
       + "# ===========================================================================\n"
       + "# LAS COMPROBACIONES\n"
       + "# ===========================================================================\n"
       + PIE_A
       + PIE_B
       + VERI_CHECKS_A + "\n" + VERI_CHECKS_B + "\n"
       + VEREDICTO)

open(SALIDA, 'w').write(out)
print("generado", SALIDA, ":", len(out), "bytes,", out.count("\n"), "líneas")
