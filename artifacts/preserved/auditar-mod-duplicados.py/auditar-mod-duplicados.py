#!/usr/bin/env python3
"""Audita las declaraciones `mod` DUPLICADAS al mismo nivel (la firma del E0428).

POR QUE EXISTE (medido el 2026-12-07): el commit ba66dc78 (main integrado) dice
en su mensaje que arregla "the tests of the supervisor were DUPLICATED (the build
did not compile)", pero su diff en rust-core/src/mobile/supervisor.rs son 654
lineas de COMENTARIO y CERO de codigo: el fichero sigue con DOS `mod tests` al
mismo nivel (`:2500` y `:2690`) => E0428 cuando se compila el target de tests.
Y el gate `md-gates higiene` NO lo ve, porque `crates/gates/src/higiene.rs` solo
escanea `rust-core/src` (y este duplicado esta ahi, pero el gate solo comprueba
declaraciones de modulos y su resolucion, no dos `mod tests` en el mismo
fichero).

Este script barre TODO el arbol: es el candidad natural a `md-gates mod-duplicados`.

USO:  python3 tools/auditar-mod-duplicados.py [RAIZ]
SALIDA: 0 si no hay duplicados, 1 si hay alguno (con fichero:linea).
"""
import os
import re
import sys
import collections

RAIZ = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MODRE = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*(;|\{)")

ficheros = []
for d, ds, fs in os.walk(RAIZ):
    ds[:] = [x for x in ds if x not in (".git", "target", "node_modules")]
    for f in fs:
        if f.endswith(".rs"):
            ficheros.append(os.path.join(d, f))

duplicados = []
for p in ficheros:
    try:
        lineas = open(p, encoding="utf-8", errors="replace").read().split("\n")
    except Exception:
        continue
    por_nivel = collections.defaultdict(list)
    for i, l in enumerate(lineas, 1):
        m = MODRE.match(l)
        if not m:
            continue
        por_nivel[(len(m.group(1)), m.group(2))].append(i)
    for (sangria, nombre), ls in por_nivel.items():
        if len(ls) > 1:
            duplicados.append((os.path.relpath(p, RAIZ), sangria, nombre, ls))

print("ficheros .rs analizados: %d" % len(ficheros))
if not duplicados:
    print("OK: ninguna declaracion `mod` duplicada al mismo nivel en todo el arbol")
for d in sorted(duplicados):
    print("  DUPLICADO  %-52s sangria=%d  mod %s  lineas %s" % d)
print("duplicados: %d" % len(duplicados))
sys.exit(1 if duplicados else 0)
