"""Medidor de `unwrap`/`expect`/`panic` separando PRODUCCION de TESTS.

MEDIDO el 2026-11-30 sobre `rust-core/src`:
  `unsafe` 121 ocurrencias / 81 bloques / 10 ficheros -> la frontera
  lo baja a 44 bloques en `src/sys/` + las fronteras de los crates satelite.
  `unwrap` en PRODUCCION: 213 (los otros 776 son de tests).

NO necesita cargo: es un chequeo estatico sobre el texto.

USO
    python3 tools/measure_prod_risk.py <ruta>
"""
#!/usr/bin/env python3
measure_prod_risk.py — separa producción de tests y lista los riesgos.

Para cada fichero Rust:
  -.unwrap() / .expect( / panic! / unreachable! / todo! / unimplemented!
contados por separado en PRODUCCIÓN y en bloques `#[cfg(test)]`.

Detecta los bloques de test por el atributo `#[cfg(test)]` y hasta el final
del bloque `mod` que abre (contando llaves).
"""
import pathlib
import re
import sys

RISK = [
    ("unwrap", re.compile(r"\.unwrap\(\)")),
    ("expect", re.compile(r"\.expect\(")),
    ("panic", re.compile(r"\bpanic!\s*[\(\{]")),
    ("unreachable", re.compile(r"\bunreachable!\s*[\(\{]")),
    ("todo", re.compile(r"\btodo!\s*[\(\{]")),
    ("unimplemented", re.compile(r"\bunimplemented!\s*[\(\{]")),
    ("expect_err", re.compile(r"\.expect_err\(")),
    ("unsafe", re.compile(r"\bunsafe\b")),
]


def test_regions(lines):
    """Devuelve el conjunto de índices de línea que están bajo `#[cfg(test)]`."""
    inside = set()
    stack = []
    for i, ln in enumerate(lines):
        stripped = ln.strip()
        if re.search(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", stripped):
            # cuenta llaves desde esta línea para saber dónde acaba el mod
            depth = 0
            started = False
            for j in range(i, len(lines)):
                depth += lines[j].count("{") - lines[j].count("}")
                if "{" in lines[j]:
                    started = True
                if started and depth <= 0:
                    for k in range(i, j + 1):
                        inside.add(k)
                    break
            else:
                inside.add(i)
    return inside


def main() -> int:
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1
                        else "/workspace/megadaemon/rust-core/src")
    grand = {k: [0, 0] for k, _ in RISK}   # [prod, test]
    print("%-34s %s" % ("file", "  ".join("%-12s" % k for k, _ in RISK)))
    for f in sorted(root.rglob("*.rs")):
        text = f.read_text(encoding="utf-8", errors="replace")
        lines = text.splitlines()
        inside = test_regions(lines)
        counts = {k: [0, 0] for k, _ in RISK}
        for i, ln in enumerate(lines):
            bucket = 1 if i in inside else 0
            for k, rx in RISK:
                counts[k][bucket] += len(rx.findall(ln))
        rel = str(f.relative_to(root))
        parts = []
        for k, _ in RISK:
            parts.append("%-12s" % ("%d/%d" % (counts[k][0], counts[k][1])))
        print("%-34s %s" % (rel, " ".join(parts)))
        for k, _ in RISK:
            grand[k][0] += counts[k][0]
            grand[k][1] += counts[k][1]
    print("\nTOTAL prod/test:")
    for k, _ in RISK:
        print("  %-14s prod=%-6d test=%-6d" % (k, grand[k][0], grand[k][1]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
