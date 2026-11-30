#!/usr/bin/env python3
"""Medidor de `unsafe` por modulo (antes/despues).

QUE MIDE
--------
Salida: TSV con una fila por fichero de codigo (no por crate) y columnas:
  unsafe_kw   ocurrencias de la palabra `unsafe` (bloques, fn, impl, trait)
  unsafe_blk  bloques `unsafe { ... }`
  unsafe_fn   funciones `unsafe fn`
  unsafe_impl `unsafe impl`
  unwrap      llamadas .unwrap()
  expect      llamadas .expect(

MEDIDO (2026-11-30, rama rama/sys-boundary-2026-11-30):
  `unsafe` 121 ocurrencias / 81 bloques / 10 ficheros -> la frontera
  lo baja a 44 bloques en `src/sys/` + las fronteras de los crates satelite.
  `unwrap` en PRODUCCION: 126 (los otros 1983 son de tests) en
  `rust-core/src`; en todo el repo (con `crates/`): 146 y 2671.

NO necesita cargo: es un chequeo estatico sobre el texto.

USO
    python3 tools/measure_unsafe.py <ruta>
"""
import pathlib
import re
import sys

PATTERNS = [
    ("unsafe_kw", r"\bunsafe\b"),
    ("unsafe_blk", r"\bunsafe\s*\{"),
    ("unsafe_fn", r"\bunsafe\s+fn\b"),
    ("unsafe_impl", r"\bunsafe\s+impl\b"),
    ("unwrap", r"\.unwrap\(\)"),
    ("expect", r"\.expect\("),
    ("panic", r"panic!\s*[\(\{]"),
    ("transmute", r"\btransmute\b"),
    ("rawptr", r"\*mut\s|\*const\s"),
    ("fd_set", r"\bfd_set\b"),
    ("select", r"\bselect\s*\("),
    ("inet_pton", r"\binet_pton\b"),
    ("cstr", r"from_bytes_with_nul"),
]

HEADER = ["file"] + [p[0] for p in PATTERNS] + ["total"]


# MEDIDO (2026-11-30, integracion): este medidor contaba los `unsafe` de
# los COMENTARIOS (la palabra "unsafe" esta en casi todas las notas de
# seguridad) => sus cifras no cuadraban con el gate (que si las excluye):
# decia `signing.rs` con 29 bloques cuando ya no tiene NINGUNO.  Ahora
# reutiliza el MISMO limpiado que `tools/unsafe_gate.py`: una sola
# implementacion de "que es codigo" para el repo.
#
# MEDIDO (2026-11-30, 2a vuelta): ese "compartido" era una COPIA con el mismo
# bug: `re.compile(r"//.*$")` sin `re.M` NO limpia los comentarios de linea
# (solo el de la ultima linea del fichero).  MEDIDO: 12 de los 133 puntos de
# `unsafe` del repo eran TEXTO de comentario.  Y el arreglo ingenuo con `re.M`
# es peor: borra el `//` de DENTRO de una cadena y con el se va el resto de la
# linea (falsos negativos).  Por eso los dos medidores usan ahora
# `tools/lex_rust.py`, que escanea el fichero con una maquina de estados
# (comentarios anidados, cadenas crudas `r#"…"#`, lifetimes, escapes).
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lex_rust import sin_comentarios as strip_comments  # noqa: E402


def measure(root: pathlib.Path) -> list:
    rows = []
    for f in sorted(root.rglob("*.rs")):
        try:
            crudo = f.read_text(encoding="utf-8", errors="replace")
        except Exception:
            continue
        text = strip_comments(crudo)
        rel = str(f.relative_to(root))
        row = [rel]
        for _, rx in PATTERNS:
            row.append(len(re.findall(rx, text)))
        row.append(crudo.count("\n") + 1)
        rows.append(row)
    return rows


def main() -> int:
    # MEDIDO (2026-11-30): la ruta por defecto era `/workspace/megadaemon/...`,
    # que no existe en este repo => sin argumento, el medidor no media nada.
    raiz = pathlib.Path(__file__).resolve().parent.parent
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1
                        else raiz / "rust-core" / "src")
    rows = measure(root)
    print("\t".join(HEADER))
    tot = [0] * (len(HEADER) - 1)
    for r in rows:
        print("\t".join(str(x) for x in r))
        for i, v in enumerate(r[1:]):
            tot[i] += v
    print("\t".join(["TOTAL"] + [str(x) for x in tot]))
    # sólo los ficheros con algo de unsafe, ordenados
    print("\n--- ficheros con unsafe, por número de bloques ---")
    hot = [r for r in rows if r[1] > 0]
    hot.sort(key=lambda r: -r[2])
    for r in hot:
        # MEDIDO (2026-11-30): la etiqueta decía `unwrap` pero el valor era
        # el de `expect` (columna 6) ⇒ un numero mal etiquetado.  Ahora se
        # imprimen las dos columnas con su nombre.
        print("  %-34s unsafe_kw=%-4d bloques=%-4d unwrap=%-4d expect=%-4d "
              "transmute=%-3d rawptr=%-4d fd_set=%-3d select=%-3d inet_pton=%-3d"
              % (r[0], r[1], r[2], r[5], r[6], r[8], r[9], r[10], r[11], r[12]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
