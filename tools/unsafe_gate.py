#!/usr/bin/env python3
"""unsafe_gate.py — ratchet del `unsafe` de TODOS los crates Rust del repo.

QUÉ ES
------
El `unsafe` de cada crate vive en su frontera (`sys.rs` + `sys/`). Este
script lo verifica **sin compilar** (es un chequeo estático: 4 segundos, como
el gate de tipos del root), y se puede soltar en el CI.

QUÉ COMPRUEBA
-------------
1. **RATCHET**: ningún fichero fuera de su frontera puede *crecer* su
   `unsafe`. El techo de cada fichero está en `tools/unsafe-ceiling.tsv`.
   Cuando un dueño migra su fichero, el techo baja: el número sólo puede
   bajar. Si alguien mete `unsafe` nuevo, el CI falla.
2. **EXCEPCIONES REGISTRADAS**: todo fichero con `unsafe` fuera de la frontera
   tiene que estar en el techo (con su dueño). No hay `unsafe` "de contrabando".
3. **AVISOS** (no rompen el build, pero se imprimen): `transmute`,
   `unsafe fn` o `unsafe impl` fuera de la frontera. Cada uno lleva una
   PISTA de a quién pertenece, para que el próximo que lo toque sepa qué
   hacer con él.

POR QUÉ UN RATCHET Y NO UN "OK/FAIL" ABSOLUTO
---------------------------------------------
`signing.rs` (30 bloques), `inject.rs`, `crates/injector-payload` y
`crates/hooks-payload` tienen `unsafe` **de otros dueños**. Pretender cero
absoluto bloquearía sus migraciones y, peor, bloquearía cualquier cambio
legítimo. El ratchet obliga a que cada migración baje el techo.

USO
    python3 tools/unsafe_gate.py            # chequeo (código 1 si el ratchet falla)
    python3 tools/unsafe_gate.py --print    # sólo el inventario
    python3 tools/unsafe_gate.py --update   # reescribe el techo con el estado actual
"""
from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CEILING = ROOT / "tools" / "unsafe-ceiling.tsv"

# Raíces de código Rust que se escanean.
ROOTS = ["rust-core/src", "crates"]

# Un fichero es FRONTERA si su ruta relativa termina en `sys.rs` o empieza
# por `sys/`: es donde vive el `unsafe` de ese crate.
FRONTIER_RE = re.compile(r"(^|/)sys\.rs$|(^|/)sys/")

# MEASURED (2026-11-30, 2a vuelta): esto NO limptaba los comentarios de linea.
# `re.compile(r"//.*$")` sin `re.M` sólo casa en la ULTIMA linea del fichero
# (`.` no cruza el salto de linea), asi que TODOS los comentarios de linea se
# contaban como codigo.  MEASURED en este repo: 12 de los 133 puntos de
# `unsafe` eran texto de comentario, y el ratchet salia ROJO en `main`
# (`rust-core/src/lib.rs` con 6 puntos, todos del comentario de la directiva).
# El arreglo ingenuo con `re.M` tampoco vale: borra el `//` de dentro de una
# cadena y con el se va el resto de la linea (falsos negativos).  Ahora el
# limpiado vive en `tools/lex_rust.py` (maquina de estados: comentarios
# anidados, cadenas crudas `r#"…"#`, lifetimes, escapes) y lo comparten este
# gate, `tools/measure_unsafe.py` y `tools/measure_prod_risk.py`.
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lex_rust import sin_comentarios as strip_comments  # noqa: E402


def measure(path: pathlib.Path) -> dict:
    code = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
    return {
        "bloques": len(re.findall(r"\bunsafe\s*\{", code)),
        "fn": len(re.findall(r"\bunsafe\s+fn\b", code)),
        "impl": len(re.findall(r"\bunsafe\s+impl\b", code)),
        "transmute": len(re.findall(r"\btransmute(?:_copy)?\s*(?:::<[^>]*>)?\s*\(", code)),
    }


def puntos(c: dict) -> int:
    """Puntos de `unsafe`: bloques + fn + impl."""
    return c["bloques"] + c["fn"] + c["impl"]


def scan() -> list:
    filas = []
    for root in ROOTS:
        base = ROOT / root
        if not base.exists():
            continue
        for f in sorted(base.rglob("*.rs")):
            c = measure(f)
            p = puntos(c)
            if p == 0 and c["transmute"] == 0:
                continue
            rel = str(f.relative_to(ROOT))
            filas.append((rel, c, p, bool(FRONTIER_RE.search(rel))))
    return filas


def load_ceiling() -> dict:
    out = {}
    if not CEILING.exists():
        return out
    for line in CEILING.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t")
        if len(parts) >= 2:
            try:
                out[parts[0]] = int(parts[1])
            except ValueError:
                pass
    return out


def main() -> int:
    args = sys.argv[1:]
    filas = scan()

    print("== inventario de `unsafe` (todos los crates) ==")
    print("%-44s %-8s %-8s %-6s %-10s %s" %
          ("fichero", "bloques", "fn/impl", "transm", "puntos", "frontera"))
    for rel, c, p, es_frontera in filas:
        print("%-44s %-8d %-8d %-6d %-10d %s" %
              (rel, c["bloques"], c["fn"] + c["impl"], c["transmute"], p,
               "SI" if es_frontera else "no"))
    fuera = [f for f in filas if not f[3]]
    print("TOTAL: %d ficheros con `unsafe` · %d fuera de la frontera · %d puntos fuera" %
          (len(filas), len(fuera), sum(f[2] for f in fuera)))

    if "--print" in args:
        return 0

    if "--update" in args:
        lines = [
            "# Techo de `unsafe` por fichero — RATCHET",
            "#",
            "# El gate (tools/unsafe_gate.py) falla si un fichero de esta lista CRECE",
            "# su numero de puntos de `unsafe`.  Las lineas con `>` son excepciones",
            "# REGISTRADAS (fichero con `unsafe` fuera de la frontera): se permite su",
            "# estado actual, pero no que crezca.",
            "#",
            "# MEASURED el 2026-11-30 (rama rama/sys-boundary-2026-11-30):",
            "#   rust-core/src: 121 ocurrencias / 81 bloques (antes de la frontera)",
            "#   ahora: todo el `unsafe` de rust-core vive en src/sys/ (44 bloques)",
            "#   y en las fronteras de los crates satelite (movil/sys.rs, crates/*/src/sys.rs)",
            "#",
            "#fichero\tpuntos\tdueño",
        ]
        for rel, c, p, es_frontera in fuera:
            lines.append("%s\t%d\t(migrar a la frontera: ver docs/AUDIT_UNSAFE_FRONTERA.md)" % (rel, p))
        CEILING.write_text("\n".join(lines) + "\n", encoding="utf-8")
        print("\nTecho reescrito: %s" % CEILING)
        return 0

    ceiling = load_ceiling()
    problemas = []
    avisos = []

    for rel, c, p, es_frontera in filas:
        if es_frontera:
            continue
        limite = ceiling.get(rel)
        if limite is None:
            problemas.append(
                "%s tiene %d puntos de `unsafe` y NO está en el techo "
                "(tools/unsafe-ceiling.tsv): regístralo o migralo a la frontera" % (rel, p))
        elif p > limite:
            problemas.append("%s CRECE: %d puntos > techo %d" % (rel, p, limite))
        if c["transmute"]:
            avisos.append("%s usa transmute (%d): sólo dentro de la frontera "
                          "(si es `signing.rs`, es la pista del dueño "
                          "\"Firma Rust\")" % (rel, c["transmute"]))
        if c["fn"]:
            avisos.append("%s declara %d `unsafe fn`: sólo dentro de la frontera" %
                          (rel, c["fn"]))
        if c["impl"]:
            avisos.append("%s declara %d `unsafe impl`: sólo dentro de la frontera" %
                          (rel, c["impl"]))

    # --- nota `// Safety:` de cada `unsafe fn` (la directiva) ---------------
    # MEASURED (2026-11-30, unificación del root): el gate comprueba tambien
    # que cada `unsafe fn` (que NO sea una declaración de FFI) lleve su
    # invariante escrita al lado.  Se aceptan las tres formas que se usan
    # en el repo (`// SAFETY:`, `/// # Safety` y `// Safety:`).
    #
    # MEASURED (2026-11-30, 2a vuelta): el `unsafe fn` se busca en el texto
    # YA LIMPIO (si no, cuenta el `unsafe fn` de un comentario y pide una
    # nota que no toca), pero la nota se busca en el texto ORIGINAL (la nota
    # es un comentario, claro).  El limpiado conserva los numeros de linea,
    # asi que las dos coordenadas son la misma.
    RE_UNSAFE_FN = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?unsafe\s+fn\b", re.MULTILINE)
    for rel, _c, _p, _f in filas:
        path = ROOT / rel
        try:
            texto = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        limpio = strip_comments(texto)
        lineas = texto.split("\n")
        for m in RE_UNSAFE_FN.finditer(limpio):
            # Una DECLARACION de FFI (acaba en `;`) no lleva nota: su
            # contrato va en el bloque `extern`.
            resto = limpio[m.end(): m.end() + 400].split("\n\n")[0]
            if ";" in "".join(resto.split("\n")[:6]):
                continue
            linea = limpio[: m.start()].count("\n") + 1
            ventana = "\n".join(lineas[max(0, linea - 13): linea + 40])
            if not re.search(r"safety", ventana, re.IGNORECASE):
                problemas.append(
                    "%s:%d es `unsafe fn` y no tiene su nota `// Safety:` "
                    "(la directiva: bloque `unsafe { }` explicito + invariante al lado)"
                    % (rel, linea))

    print()
    if avisos:
        print("AVISOS (no rompen el build, pero hay que saberlos):")
        for a in avisos:
            print("  - %s" % a)
        print()
    if problemas:
        print("FALLA el ratchet del `unsafe`:")
        for p in problemas:
            print("  - %s" % p)
        print()
        print("Cómo se arregla: (a) baja el `unsafe` a la frontera de su crate "
              "(`sys.rs` + `sys/`), o (b) si el fichero ya está migrado, baja "
              "su techo en tools/unsafe-ceiling.tsv.")
        return 1
    print("OK: el `unsafe` no crece, y todo el que queda fuera de la frontera "
          "está registrado con su techo.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
