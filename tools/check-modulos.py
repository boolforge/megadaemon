#!/usr/bin/env python3
"""Verifica que TODA declaración de módulo del crate resuelva a un fichero.

REGLA DE RUSTC (medida el 2026-11-30 con un crate espejo, `rustc` E0583):
  * Un fichero `dir/stem.rs` que NO es `mod.rs` es el módulo `p::stem`; sus
    hijos viven en `dir/stem/`  (NO en `dir/`).
  * Un fichero `dir/stem/mod.rs` es el módulo `p::stem`; sus hijos viven en
    `dir/stem/`.
  * Un `#[path = "x.rs"]` se resuelve respecto al DIRECTORIO del fichero que
    lo contiene (salvo que esté dentro de un bloque `mod N { }` inline, que
    añade el nombre del bloque).
  * Un bloque `mod N { ... }` inline: sus hijos viven en `<dir_hijos>/N/`.

Por qué existe: `rustfmt` sobre un fichero suelto trata ese fichero como
raíz y da un VEREDICTO FALSO (MEASURED: `pc/base.rs` declaraba `pub mod build;`
y el fichero real está en `pc/build.rs`, no en `pc/base/build.rs`; rustfmt
solo lo vio al arreglar `pc.rs`).

Uso:  python3 tools/check-modulos.py [raiz]
Salida: una línea por declaración NO resoluble; rc=1 si hay alguna.
"""
import os
import re
import sys

RAIZ = sys.argv[1] if len(sys.argv) > 1 else "rust-core/src"

# `mod NAME;`  (con `pub`, `pub(crate)`, `#[cfg(...)]` o sin nada delante)
MOD_DECL = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
# `mod NAME {`  (bloque inline)
MOD_INLINE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{")
PATH_ATTR = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')
CFG_ATTR = re.compile(r"#\[cfg[^\]]*\]")


def fuera_de_comentario(linea: str) -> str:
    """Quita el comentario de la línea (suficiente para este análisis)."""
    i = linea.find("//")
    return linea[:i] if i >= 0 else linea


def hijos_dir_de_fichero(ruta: str) -> str:
    """El directorio donde viven los hijos del módulo que define este fichero.

    MEASURED (2026-11-30, crate espejo con `rustc`): un fichero "mod-rs"
    (`mod.rs` y las raíces del crate: `lib.rs`, `main.rs`) deja a sus hijos
    en SU MISMO directorio; cualquier otro fichero (`X.rs`) los deja en
    `X/` (subdirectorio hermano del nombre del módulo).
    """
    d = os.path.dirname(ruta)
    base = os.path.basename(ruta)
    if base == "mod.rs" or base in ("lib.rs", "main.rs"):
        return d
    if base.endswith("_lib.rs"):
        return d
    return os.path.join(d, base[:-3])


def comprobar(ruta: str):
    """Devuelve la lista de declaraciones no resolubles de un fichero."""
    with open(ruta, encoding="utf-8", errors="replace") as f:
        lineas = f.readlines()

    dir_fichero = os.path.dirname(ruta)
    # Pila de directorios: el del fichero + los de los bloques inline.
    pila = [hijos_dir_de_fichero(ruta)]
    bloque_abierto = None  # (nombre, profundidad_de_llaves_al_abrir)
    profundidad = 0
    pendientes_path = []  # atributos `#[path]` que aplican al siguiente `mod`
    problemas = []

    for n, linea in enumerate(lineas, 1):
        limpio = fuera_de_comentario(linea)

        m_path = PATH_ATTR.search(limpio)
        if m_path:
            # El `#[path]` se guarda para el `mod` que venga después.
            pendientes_path.append(m_path.group(1))
            continue

        if bloque_abierto is not None:
            # Dentro de un bloque inline: cuenta llaves.
            profundidad += limpio.count("{") - limpio.count("}")
            if bloque_abierto is not None and profundidad <= bloque_abierto[1]:
                pila.pop()
                bloque_abierto = None

        m = MOD_INLINE.match(limpio)
        if m:
            nombre = m.group(1)
            pendientes_path = []
            bloque_abierto = (nombre, profundidad + limpio.count("{"))
            pila.append(os.path.join(pila[-1], nombre))
            continue

        m = MOD_DECL.match(limpio)
        if m:
            nombre = m.group(1)
            if pendientes_path:
                attr = pendientes_path.pop()
                cand = os.path.normpath(os.path.join(dir_fichero, attr))
                if not cand.endswith(".rs"):
                    cand += ".rs"
            else:
                cand = os.path.join(pila[-1], nombre + ".rs")
                if not os.path.exists(cand):
                    cand = os.path.join(pila[-1], nombre, "mod.rs")
            if not os.path.exists(cand):
                problemas.append((ruta, n, nombre, cand))
            pendientes_path = []
            continue

        pendientes_path = []

    return problemas


def main() -> int:
    todos = []
    for dirp, _, files in os.walk(RAIZ):
        for f in sorted(files):
            if f.endswith(".rs"):
                todos.append(os.path.join(dirp, f))
    total = 0
    for ruta in sorted(todos):
        for p in comprobar(ruta):
            print("MODULO NO RESOLUBLE %s:%d  mod %s  -> %s" % (p[0], p[1], p[2], p[3]))
            total += 1
    print("ficheros analizados: %d · declaraciones no resolubles: %d" % (len(todos), total))
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
