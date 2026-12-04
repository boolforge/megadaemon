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
  4. ficheros .rs sueltos en rust-core/src/ que no declara nadie (huerfanos).

Uso:  python3 _check_librs.py [--repo /workspace/md-root]
Salida: 0 si el arbol esta sano, 1 si el crate no compila.
"""

import os
import subprocess
import sys

RAIZ = "/workspace/md-root"
if "--repo" in sys.argv:
    RAIZ = sys.argv[sys.argv.index("--repo") + 1]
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


def main():
    if not os.path.isfile(LIB):
        print("NO ENCONTRADO:", LIB)
        return 1
    arbol = declarados(open(LIB, encoding="utf-8").read())

    try:
        head_txt = subprocess.run(
            ["git", "show", "HEAD:rust-core/src/lib.rs"],
            cwd=RAIZ, capture_output=True, text=True, timeout=60,
        ).stdout
    except Exception:
        head_txt = ""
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

    if faltan or perdidos:
        print("\nRESULTADO: el crate NO compila tal y como esta el arbol.")
        return 1
    print("\nRESULTADO: el arbol esta sano (0 modulos declarados sin fichero).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
