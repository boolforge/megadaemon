#!/usr/bin/env python3
"""test_lex_rust.py — test del limpiado de comentarios/cadenas y de los medidores.

POR QUÉ EXISTE
--------------
`tools/lex_rust.py` es la pieza de la que dependen los tres medidores de la
directiva `unsafe` (`unsafe_gate.py`, `measure_unsafe.py`,
`measure_prod_risk.py`).  Si el limpiado se equivoca, los medidores mienten:
cuentan como código el `unsafe` de un comentario (falsos positivos, el bug
que tenía el gate) o se comen código de verdad (falsos negativos: un
`unwrap()` de producción que no se cuenta).

Este fichero es su test.  Es `python3` PURO: no necesita `cargo`, ni el
crate, ni RAM (protocolo §0: compila el root).

USO
    python3 tools/test_lex_rust.py            # test + invariante del repo
    python3 tools/test_lex_rust.py --rapido   # sólo los casos unitarios
"""
from __future__ import annotations

import importlib.util
import pathlib
import sys

AQUI = pathlib.Path(__file__).resolve().parent
RAIZ = AQUI.parent
sys.path.insert(0, str(AQUI))

import lex_rust  # noqa: E402


def _cargar(nombre: str, ruta: pathlib.Path):
    spec = importlib.util.spec_from_file_location(nombre, ruta)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# --------------------------------------------------------------------------
# 1) El limpiado: qué es código y qué no
# --------------------------------------------------------------------------
CASOS = [
    # (código Rust, ¿debe quedar `unsafe`?, por qué)
    ('let u = "http://x"; Self::check(u);', False,
     "el `//` de una cadena no puede comerse el codigo que va detras"),
    ('let u = "http://x"; unsafe { f(); }', True,
     "cadena con `//` y despues `unsafe` de verdad"),
    ('// unsafe {}\nfn f() {}', False, "comentario de linea"),
    ('/* unsafe { } /* nested */ unsafe {} */ fn f(){}', False,
     "comentario de bloque ANIDADO"),
    ('let s = r#"a // unsafe {} b"#; fn f(){}', False,
     "cadena cruda con hashes"),
    ('let s = r"a // b"; unsafe {}', True,
     "cadena cruda simple y `unsafe` de verdad"),
    ("let c = '\\''; unsafe {}", True, "literal de caracter con escape"),
    ("fn f<'a>(x: &'a str){ unsafe {} }", True, "lifetime (no es un caracter)"),
    ("fn f() -> &'static str { unsafe {} }", True, "lifetime 'static"),
    ('let s = "a\\" // b"; unsafe {}', True, "escape dentro de la cadena"),
    ('unsafe fn f(){}', True, "unsafe fn de verdad"),
    ('let s = "unsafe";', False, "la palabra dentro de una cadena"),
    ('/// doc unsafe {}\nfn g(){}', False, "doc comment"),
    ('let s = "l1 \\\n  l2"; unsafe {}', True,
     "cadena que CONTINUA de linea (barra invertida al final)"),
    ('let s = "l1 \\\n  l2"; let c = 1;', False,
     "tras la continuacion, el codigo sigue siendo codigo"),
    ('let s = r#"a"#; let b = 2;', False, "cadena cruda corta"),
    ('let x = 1; let r = for_each(v); unsafe {}', True,
     "una `r` de un identificador no abre una cadena cruda"),
    ('fn f() { let s = "}"; unsafe {} }', True, "llave dentro de una cadena"),
    ('fn f() { let s = "{"; }', False, "llave dentro de una cadena (2)"),
    ('fn f() { let s = "a"; } // el `unsafe` de aqui es comentario',
     False, "el `unsafe` de la ultima linea"),
]


def test_lexer() -> int:
    fallos = 0
    for src, debe, nota in CASOS:
        out = lex_rust.sin_comentarios(src)
        if ("unsafe" in out) != debe:
            fallos += 1
            print("FALLO  %s\n       entrada: %r\n       salida : %r"
                  % (nota, src, out))
    print("lexer: %d casos, %d fallos" % (len(CASOS), fallos))
    return fallos


# --------------------------------------------------------------------------
# 2) El invariante del repo: un fichero Rust que compila tiene el balance
#    de llaves a 0 DESPUÉS del limpiado.  Si el escáner se equivoca con una
#    cadena, el balance se descuadra y se ve.
# --------------------------------------------------------------------------
def test_invariante() -> int:
    fallos = 0
    total = 0
    for raiz in ("rust-core/src", "crates"):
        base = RAIZ / raiz
        if not base.exists():
            continue
        for p in sorted(base.rglob("*.rs")):
            total += 1
            d = lex_rust.balance_llaves(p.read_text(encoding="utf-8",
                                                     errors="replace"))
            if d != 0:
                fallos += 1
                print("DESCUADRE %+d  %s" % (d, p))
    print("invariante: %d ficheros, %d descuadrados" % (total, fallos))
    return fallos


# --------------------------------------------------------------------------
# 3) El detector de test del medidor: `#[cfg(test)] mod`, `#[test] fn` y
#    `#[tokio::test]` son los tres marcadores de test que usa el repo.
# --------------------------------------------------------------------------
def test_regiones_test() -> int:
    mod = _cargar("measure_prod_risk", AQUI / "measure_prod_risk.py")
    fallos = 0

    fuente = (
        "fn produccion() { let x = v().unwrap(); }\n"      # prod
        "#[cfg(test)]\n"                                    # test (mod)
        "mod tests {\n"
        "    #[test]\n"
        "    fn a() { let x = v().unwrap(); }\n"
        "}\n"
        "#[test]\n"                                        # test suelto
        "fn b() { let x = v().unwrap(); }\n"
        "#[tokio::test]\n"                                 # test suelto async
        "async fn c() { let x = v().unwrap(); }\n"
    )
    lineas = lex_rust.sin_comentarios_linea_a_linea(fuente.splitlines())
    dentro = mod.test_regions(lineas)
    prod = [i for i, l in enumerate(lineas)
            if ".unwrap()" in l and i not in dentro]
    esperado = [0]        # sólo el `unwrap()` de `produccion()`
    if prod != esperado:
        fallos += 1
        print("FALLO  regiones de test: prod=%s esperado=%s" % (prod, esperado))
    print("regiones de test: %d fallos" % fallos)
    return fallos


def main() -> int:
    fallos = test_lexer()
    fallos += test_regiones_test()
    if "--rapido" not in sys.argv:
        fallos += test_invariante()
    if fallos:
        print("\n%d FALLOS" % fallos)
        return 1
    print("\nOK: el limpiado y los medidores son de fiar.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
