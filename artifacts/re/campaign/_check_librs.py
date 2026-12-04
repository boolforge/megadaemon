#!/usr/bin/env python3
"""Comprueba que rust-core/src/lib.rs del ARBOL de trabajo esta sano.

Por que existe: el fallo mas repetido de la flota es que un "pub mod" este en
HEAD pero NO en el arbol de trabajo (o al reves). El efecto es silencioso: el
fichero existe pero no se compila, y el crate se rompe con "file not found for
module" sin que nadie lo haya tocado.

Se ejecuta en 1 segundo y avisa de:
  1. modulos declarados sin fichero (el crate NO compila);
  2. modulos declarados en HEAD que se han perdido del arbol;
  3. lineas nuevas del arbol que todavia no estan en HEAD (normal: trabajo en
     curso de otro agente, se avisa pero no es error);
  4. ficheros .rs sueltos en rust-core/src/ que no declara nadie (huerfanos);
  5. el INDICE COMPARTIDO: rutas stageadas. La trampa mas peligrosa de la
     flota es que el indice tenga stageada una version VIEJA de un fichero
     cuyo arreglo ya esta en el arbol: un "git commit" SIN rutas se lleva esa
     version vieja y REVIERTE el arreglo del otro agente en silencio, sin
     error ni aviso. Con --mios se comparan las rutas stageadas con las
     propias del que va a commitear.

Uso:  python3 _check_librs.py [--repo /workspace/md-root] [--mios RUTA ...]
Salida: 0 si el arbol esta sano, 1 si el crate no compila o si hay una version
vieja stageada lista para revertir el trabajo de otro.
"""

import os
import subprocess
import sys

RAIZ = "/workspace/md-root"
if "--repo" in sys.argv:
    RAIZ = sys.argv[sys.argv.index("--repo") + 1]
MIOS = []
if "--mios" in sys.argv:
    i = sys.argv.index("--mios") + 1
    while i < len(sys.argv) and not sys.argv[i].startswith("--"):
        MIOS.append(sys.argv[i])
        i += 1
SRC = os.path.join(RAIZ, "rust-core", "src")
LIB = os.path.join(SRC, "lib.rs")


def declarados(texto):
    salida = []
    for linea in texto.split("\n"):
        if linea.startswith("pub mod "):
            nombre = linea.split()[2].rstrip(";")
            salida.append(nombre)
    return salida


def tiene_fichero(nombre):
    if os.path.isfile(os.path.join(SRC, nombre + ".rs")):
        return True
    return os.path.isdir(os.path.join(SRC, nombre)) and os.path.isfile(
        os.path.join(SRC, nombre, "mod.rs")
    )


def git(args):
    try:
        return subprocess.run(
            ["git"] + args, cwd=RAIZ, capture_output=True, text=True, timeout=60
        ).stdout.strip()
    except Exception:
        return ""


def rev(especificacion):
    salida = git(["rev-parse", especificacion])
    return salida if salida and "fatal" not in salida else ""


def audita_indice():
    """Rutas stageadas y si su version es VIEJA respecto al arbol.

    Devuelve (peligro, nuevas, todas).
    """
    rutas = [r for r in git(["diff", "--cached", "--name-only", "HEAD"]).split("\n") if r]
    peligro = []
    nuevas = []
    for ruta in rutas:
        stageado = rev(":" + ruta)
        if not stageado:
            continue
        head = rev("HEAD:" + ruta)
        en_arbol = ""
        completa = os.path.join(RAIZ, ruta)
        if os.path.isfile(completa):
            en_arbol = git(["hash-object", completa])
        if stageado == head:
            # El indice coincide con HEAD: no hay nada stageado de verdad.
            continue
        # El indice DIFIERE de HEAD: un commit sin rutas va a escribir esto.
        if en_arbol and en_arbol != stageado:
            # El indice tiene una TERCERA version, que no es ni la de HEAD ni
            # la del arbol: casi siempre es la VIEJA. Un commit sin rutas la
            # escribiria y REVERTIRIA el arreglo que hay en HEAD.
            peligro.append(ruta)
        else:
            # El indice tiene contenido mas nuevo que HEAD (trabajo pendiente
            # de otro): un commit sin rutas se lo llevaria. No es un veto, pero
            # conviene verlo antes de commitear.
            nuevas.append(ruta)
    return peligro, nuevas, rutas


def main():
    if not os.path.isfile(LIB):
        print("NO ENCONTRADO:", LIB)
        return 1
    arbol = declarados(open(LIB, encoding="utf-8").read())

    head_txt = git(["show", "HEAD:rust-core/src/lib.rs"])
    head = declarados(head_txt)

    faltan = [m for m in arbol if not tiene_fichero(m)]
    perdidos = [m for m in head if m not in arbol]
    nuevos = [m for m in arbol if m not in head]

    declarados_en_arbol = set(arbol)
    huerfanos = []
    for nombre in os.listdir(SRC):
        # main.rs es el binario, no un modulo: no lo declares lib.rs.
        if not nombre.endswith(".rs") or nombre in ("lib.rs", "main.rs"):
            continue
        if nombre[:-3] not in declarados_en_arbol:
            huerfanos.append(nombre)

    print("modulos declarados en el ARBOL:", len(arbol))
    print("modulos declarados en HEAD:    ", len(head))
    if faltan:
        print("\n[ROTO] declarados SIN fichero (el crate NO compila):")
        for m in faltan:
            print("   -", m)
    if perdidos:
        print("\n[AVISO] en HEAD pero NO en el ARBOL (su module no se compila):")
        for m in perdidos:
            print("   -", m)
    if nuevos:
        print("\n[INFO] en el ARBOL pero todavia no en HEAD:", ", ".join(nuevos))
    if huerfanos:
        print("\n[INFO] ficheros .rs que nadie declara:", ", ".join(sorted(huerfanos)))

    peligro, nuevas_idx, rutas_idx = audita_indice()
    print("\nrutas stageadas en el indice compartido:", len(rutas_idx))
    if peligro:
        print(
            "\n[PELIGRO] stageadas con la version VIEJA: un commit SIN rutas "
            "revierte el arreglo de ese agente en silencio:"
        )
        for r in peligro:
            print("   -", r)
        print("   neutraliza con: git restore --staged --source=HEAD -- <ruta>")
    if nuevas_idx:
        print("\n[AVISO] stageadas con contenido NUEVO (trabajo de otro pendiente):")
        for r in nuevas_idx:
            print("   -", r)
    if MIOS:
        ajenas = [r for r in rutas_idx if r not in MIOS]
        if ajenas:
            print("\n[AVISO] stageadas que NO son tuyas (no las lleves con un commit sin rutas):")
            for r in ajenas:
                print("   -", r)

    if faltan or perdidos or peligro:
        if faltan or perdidos:
            print("\nRESULTADO: el crate NO compila tal y como esta el arbol.")
        else:
            print("\nRESULTADO: el arbol esta sano, pero el indice tiene una version VIEJA.")
        return 1
    print("\nRESULTADO: el arbol esta sano (0 modulos declarados sin fichero).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
