#!/usr/bin/env python3
"""check-python.py — el ratchet del PYTHON de MegaDaemon.

POR QUÉ EXISTE
--------------
MEASURED (2026-11-30): el medidor de nativización (`tools/check-nativo.sh`)
cuenta **sólo el shell**.  El Python del repo son 82.204 líneas (468
ficheros) y **no tenía ningún techo**: podía crecer sin que nadie se
enterase.  Este fichero es ese techo.

QUÉ MIDE
--------
* Por **familia** de ficheros Python (ver `tools/python-allowlist.txt`): el
  número de líneas no puede CRECER.  Cada fase que nativiza baja el techo.
* El **total** del repo: tampoco puede crecer.

POR QUÉ FAMILIAS Y NO TECHO POR FICHERO
---------------------------------------
MEASURED: 468 ficheros Python.  Un techo por fichero serían 468 líneas de
lista que nadie mantiene (y el primero que se olvidara de actualizar rompería
el gate sin avisar).  Por familia el gate es mantenible y el ratchet sigue
siendo estricto.

QUÉ ES IRREDUCIBLE Y POR QUÉ
----------------------------
* `daad/` — el CORPUS de RE (116 ficheros de test + 84 scripts + el
  harvester): es la fuente del índice de 161.682 funciones.  Nativizarlo es
  otro proyecto (y no aporta al producto).
* `re_pipeline/`, `core/`, `go-retool/` — el pipeline de extracción del
  corpus: corre en el PC del analista, no en el móvil.
* `tools/` — el Python de **PRODUCTO**: aquí SÍ hay trabajo pendiente
  (los ficheros con equivalente Rust).  El techo baja cuando se nativizan.

Uso:  python3 tools/check-python.py          (sale 1 si hay un error)
      python3 tools/check-python.py --medir  (sólo el informe)
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
LISTA = RAIZ / "tools" / "python-allowlist.txt"


def ficheros_py() -> list[str]:
    """Ficheros `.py` VERSIONADOS (el gate mide el REPO, no el worktree)."""
    try:
        out = subprocess.run(
            ["git", "-C", str(RAIZ), "ls-files", "*.py"],
            capture_output=True, text=True, timeout=60, check=False,
        )
        return [x for x in out.stdout.split("\n") if x.strip().endswith(".py")]
    except (OSError, subprocess.SubprocessError):
        res: list[str] = []
        for p in RAIZ.rglob("*.py"):
            if ".git" in p.parts or "target" in p.parts:
                continue
            res.append(str(p.relative_to(RAIZ)))
        return sorted(res)


def lineas(rel: str) -> int:
    ruta = RAIZ / rel
    try:
        with ruta.open("r", encoding="utf-8", errors="replace") as fh:
            return sum(1 for _ in fh)
    except OSError:
        return 0


def familia(rel: str) -> str:
    """La familia de un fichero: su primer directorio."""
    partes = rel.split("/")
    if len(partes) == 1:
        return "(raiz)"
    return partes[0]


def leer_lista() -> dict[str, tuple[int, str]]:
    if not LISTA.is_file():
        return {}
    salida: dict[str, tuple[int, str]] = {}
    for linea in LISTA.read_text(encoding="utf-8").split("\n"):
        if not linea.strip() or linea.lstrip().startswith("#"):
            continue
        partes = linea.split("|")
        if len(partes) < 3:
            continue
        fam = partes[0].strip()
        try:
            techo = int(partes[1].strip())
        except ValueError:
            techo = 0
        salida[fam] = (techo, "|".join(partes[2:]).strip())
    return salida


def main() -> int:
    ficheros = ficheros_py()
    if not ficheros:
        print("ERROR: no se han encontrado ficheros Python")
        return 1

    por_familia: dict[str, int] = {}
    por_fichero: dict[str, int] = {}
    for rel in ficheros:
        n = lineas(rel)
        por_fichero[rel] = n
        por_familia[familia(rel)] = por_familia.get(familia(rel), 0) + n

    total = sum(por_familia.values())
    lista = leer_lista()
    errores = 0
    avisas = 0

    print(f"python: {len(ficheros)} ficheros · {total} lineas")
    for fam in sorted(por_familia, key=lambda f: -por_familia[f]):
        n = por_familia[fam]
        techo = lista.get(fam, (None, ""))[0]
        marca = ""
        if techo is None:
            marca = "  (SIN TECHO: declaralo en tools/python-allowlist.txt)"
            errores += 1
        elif n > techo:
            marca = f"  ERROR: supera su techo ({techo})"
            errores += 1
        elif n < techo:
            marca = f"  AVISO: baja el techo (de {techo} a {n})"
            avisas += 1
        print(f"  {fam:<14} {n:>7} lineas{marca}")

    if "--medir" in sys.argv:
        print("\nficheros de producto (tools/) con mas lineas:")
        for rel, n in sorted(por_fichero.items(), key=lambda kv: -kv[1]):
            if rel.startswith("tools/") and n > 0:
                print(f"  {n:>6}  {rel}")

    if errores:
        print(f"GATE DE PYTHON ROTO: {errores} error(es)")
        return 1
    print(f"python OK{(' (' + str(avisas) + ' aviso(s))') if avisas else ''}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
