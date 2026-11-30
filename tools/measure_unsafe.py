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
  panic       macro panic!
  transmute   transmute
  rawptr     出现 de *mut / *const en codigo
  fd_set      estructura fd_set artesanal
  select      select( artesanal
  inet_pton   inet_pton
  cstr        CStr::from_bytes_with_nul
  total       lineas del fichero

MEDIDO (2026-11-30):
  `unsafe` 121 ocurrencias / 81 bloques / 10 ficheros -> la frontera
  lo baja a 44 bloques en `src/sys/` + las fronteras de los crates satelite.
  `unwrap` en PRODUCCION: 297 (los otros 1815 son de tests) en
  `rust-core/src` — medido con `tools/measure_prod_risk.py`.

NO necesita cargo: es un chequeo estatico sobre el texto.

AVISO (2026-11-30): este fichero estaba CORROTO en `main` (la cabecera de
abajo estaba fuera del docstring => `SyntaxError` al arrancar).  Arreglado.
Ahora ademas cuenta sobre CODIGO (sin comentarios), igual que el gate
(`tools/unsafe_gate.py`), porque si no las menciones a `unsafe` dentro de
comentarios inflaban el inventario.

USO
    python3 tools/measure_unsafe.py [<ruta>]
"""
import pathlib
import re
import sys

# La MISMA limpieza de comentarios que usa el gate: una sola definicion.
# MEDIDO (2026-11-30): la copia local del gate usaba `//.*$` SIN `re.M`, asi
# que no quitaba NINGUN comentario de linea => las menciones a `unsafe` en
# comentarios contaban como codigo (decia `signing.rs` con 29 bloques
# cuando ya no tiene NINGUNO).  Importar el gate evita que las dos
# implementaciones se separen otra vez.
try:
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
    from unsafe_gate import strip_comments  # noqa: E402
except Exception:  # pragma: no cover - si el gate no esta, se usa la copia local
    _LITERALES = [
        re.compile(r'r#*"(?:[^"\\]|\\.)*"#*', re.S),
        re.compile(r"'(?:[^'\\]|\\.)'", re.S),
    ]
    _COMENTARIOS = [
        re.compile(r"/\*.*?\*/", re.S),
        re.compile(r"//[^\n]*"),
    ]

    def strip_comments(text: str) -> str:
        for rx in _LITERALES:
            text = rx.sub('""', text)
        for rx in _COMENTARIOS:
            text = rx.sub("", text)
        return text


PATTERNS = [
    ("unsafe_kw", r"\bunsafe\b"),
    ("unsafe_blk", r"\bunsafe\s*\{"),
    ("unsafe_fn", r"\bunsafe\s+fn\b"),
    ("unsafe_impl", r"\bunsafe\s+impl\b"),
    ("unwrap", r"\.unwrap\(\)"),
    ("expect", re.compile(r"\.expect\(").pattern),
    ("panic", r"panic!\s*[\(\{]"),
    ("transmute", r"\btransmute\b"),
    ("rawptr", r"\*mut\s|\*const\s"),
    ("fd_set", r"\bfd_set\b"),
    ("select", r"\bselect\s*\("),
    ("inet_pton", r"\binet_pton\b"),
    ("cstr", r"from_bytes_with_nul"),
]

HEADER = ["file"] + [p[0] for p in PATTERNS] + ["total"]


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
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1
                        else "/workspace/megadaemon/rust-core/src")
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
        print("  %-34s unsafe_kw=%-4d bloques=%-4d unwrap=%-4d expect=%-4d "
              "transmute=%-3d rawptr=%-4d fd_set=%-3d select=%-3d inet_pton=%-3d"
              % (r[0], r[1], r[2], r[5], r[6], r[8], r[9], r[10], r[11], r[12]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
