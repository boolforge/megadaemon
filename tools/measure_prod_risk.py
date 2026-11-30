#!/usr/bin/env python3
"""Medidor de `unwrap`/`expect`/`panic` separando PRODUCCION de TESTS.

QUE MIDE
--------
Para cada fichero Rust cuenta, POR SEPARADO:
  * `.unwrap()`, `.expect(`, `panic!`, `unreachable!`, `todo!` y
    `unimplemented!` en PRODUCCION,
  * y los mismos en bloques `#[cfg(test)]`.

Detecta los bloques de test por el atributo `#[cfg(test)]` y hasta el final
del bloque `mod` que abre (contando llaves).

MEDIDO (2026-11-30, rama rama/sys-boundary-2026-11-30):
  `unwrap` en PRODUCCION: 126 (los otros 1983 son de tests) en
  `rust-core/src`; en todo el repo (con `crates/`): 146 y 2671.

NO necesita cargo: es un chequeo estatico sobre el texto.

USO
    python3 tools/measure_prod_risk.py <ruta>
"""
import pathlib
import re
import sys

# MEDIDO (2026-11-30, 2a vuelta): este medidor contaba tambien lo que hay
# DENTRO de comentarios y de cadenas (un `// no uses unwrap()` contaba como
# un `unwrap()`).  MEDIDO: 3 falsos de 2.955 en `rust-core/src` (poco, pero
# el numero que se cita en el bus tiene que ser el numero real).  Ahora usa
# `tools/lex_rust.py`, el mismo limpiado que el gate y que
# `tools/measure_unsafe.py`: una sola definicion de "que es codigo".
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lex_rust import sin_comentarios_linea_a_linea  # noqa: E402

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


# MEDIDO (2026-11-30, 2a vuelta): hay DOS formas de marcar un test, y el
# detector sólo veía una:
#   * `#[cfg(test)] mod tests { … }`  (el `mod` entero es test)
#   * `#[test] fn … { … }`             (un test suelto, SIN `#[cfg(test)]`)
# MEDIDO: en `rust-core/src/agyshim.rs` hay UN `#[cfg(test)]` (el primero) y
# después varios `#[test]` sueltos ⇒ el detector antiguo contaba los
# `unwrap()` de esos tests como si fueran de PRODUCCIÓN.
# `#[tokio::test]` es el mismo caso.
RE_TEST = re.compile(
    r"#\s*\[\s*(?:cfg\s*\(\s*test\s*\)|(?:[A-Za-z_][A-Za-z0-9_]*\s*::\s*)*test)\s*\]")


def es_fichero_de_test(rel: str) -> bool:
    """Un fichero es de TEST ENTERO si vive en un directorio `tests/` o se llama `tests.rs`.

    MEDIDO (2026-11-30): el detector por atributo (`#[cfg(test)]`, `#[test]`,
    `#[tokio::test]`) NO cubre los tests de INTEGRACION: en
    `rust-core/tests/backup_apps_smoke.rs` hay `#[test]` en unas funciones y
    código auxiliar en otras, y esas líneas con `unwrap()` seguían contando
    como PRODUCCIÓN (11 en ese fichero, 6 en `cert_vault_smoke.rs`, 2 en
    `backup_formats_smoke.rs`, 1 en `backup_full_smoke.rs`).

    Las dos reglas son complementarias: una por atributo (los tests sueltos
    dentro de `src/`) y otra por ruta (los ficheros de `tests/`).
    """
    partes = pathlib.PurePath(rel).parts
    return "tests" in partes or rel.endswith("tests.rs")


def test_regions(lines):
    """Devuelve el conjunto de índices de línea que son CÓDIGO DE TEST.

    Cubre `#[cfg(test)] mod … { }`, `#[cfg(test)] fn … { }` y los tests
    sueltos `#[test] fn … { }` / `#[tokio::test] async fn … { }`.
    """
    inside = set()
    for i, ln in enumerate(lines):
        stripped = ln.strip()
        if RE_TEST.search(stripped):
            # cuenta llaves desde esta línea para saber dónde acaba el bloque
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
    # MEDIDO (2026-11-30): la ruta por defecto era `/workspace/megadaemon/...`,
    # que no existe en este repo => sin argumento, el medidor no media nada.
    raiz = pathlib.Path(__file__).resolve().parent.parent
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1
                        else raiz / "rust-core" / "src")
    grand = {k: [0, 0] for k, _ in RISK}   # [prod, test]
    filas = []
    print("%-34s %s" % ("file", "  ".join("%-12s" % k for k, _ in RISK)))
    for f in sorted(root.rglob("*.rs")):
        text = f.read_text(encoding="utf-8", errors="replace")
        lines = text.splitlines()
        # El codigo "de verdad": sin comentarios y sin el contenido de las
        # cadenas.  Conserva el numero de lineas, asi que las regiones de
        # test se calculan igual.
        codigo = sin_comentarios_linea_a_linea(lines)
        inside = test_regions(codigo)
        counts = {k: [0, 0] for k, _ in RISK}
        rel = str(f.relative_to(root))
        es_test = es_fichero_de_test(rel)
        for i, ln in enumerate(codigo):
            bucket = 1 if (es_test or i in inside) else 0
            for k, rx in RISK:
                counts[k][bucket] += len(rx.findall(ln))
        parts = []
        for k, _ in RISK:
            parts.append("%-12s" % ("%d/%d" % (counts[k][0], counts[k][1])))
        print("%-34s %s" % (rel, " ".join(parts)))
        for k, _ in RISK:
            grand[k][0] += counts[k][0]
            grand[k][1] += counts[k][1]
        if counts["unwrap"][0]:
            filas.append((counts["unwrap"][0], rel))
    print("\nTOTAL prod/test:")
    for k, _ in RISK:
        print("  %-14s prod=%-6d test=%-6d" % (k, grand[k][0], grand[k][1]))
    # el orden de ataque: los ficheros con mas `unwrap` en produccion primero
    print("\n--- TOP de `unwrap` en PRODUCCION (orden de ataque) ---")
    for n, rel in sorted(filas, reverse=True)[:25]:
        print("  %-34s %d" % (rel, n))
    return 0


if __name__ == "__main__":
    sys.exit(main())
