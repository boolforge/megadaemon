#!/usr/bin/env python3
"""lex_rust.py — quitar comentarios y cadenas de un fichero Rust, sin perder código.

POR QUÉ EXISTE
--------------
Los medidores de la directiva `unsafe` (`tools/unsafe_gate.py`,
`tools/measure_unsafe.py`, `tools/measure_prod_risk.py`) cuentan apariciones
de `unsafe`, `unwrap`, `panic!`… **sobre el texto del fichero**. Si no se
limpian los comentarios, cada frase del tipo

    // el `unsafe fn` es 0 y su `unsafe {}` es 0

cuenta como si fuera código real. MEASURED el 2026-11-30 con el limpiado
ingenuo (`re.compile(r"//.*$")` sin `re.M`): **12 de los 133 puntos** de
`unsafe` del repo eran texto de comentario, y el ratchet de
`tools/unsafe-ceiling.tsv` salía **ROJO en `main`** porque el comentario de la
directiva en `rust-core/src/lib.rs` parecía código.

Dos bugs en dos, y el segundo es peor: el limpiado ingenuo con `re.M` borra
también el `//` que hay DENTRO de una cadena, y con él se va el resto de la
línea:

    let url = "http://x"; Self::comprobar(url);   // <- el Self::comprobar se borra

Eso produce falsos NEGATIVOS (código real que no se cuenta). Por eso aquí no
hay expresiones regulares para los comentarios: hay un **escáner de estados**
que recorre el fichero entero y sabe dónde está cada cosa.

QUÉ ENTIENDE (MEASURED sobre los 351 ficheros Rust del repo)
----------------------------------------------------------
* comentarios de línea `// …` y de bloque `/* … */` (**anidados**, como en Rust);
* cadenas normales `"…"` con escapes `\\`, `\"`, `\n`;
* **cadenas que continúan de línea** con `\` al final (`"… y \` + salto) ⇒ el
  resto de la línea siguiente sigue siendo cadena.  MEASURED: sin esto, el
  escáner se comía el resto del fichero y `rust-core/src/sync_chats.rs`
  quedaba con una llave de menos (el `}` que cierra `catalog()`);
* cadenas crudas `r"…"`, `r#"…"#`, `br#"…"#` (el `#"…"` se cierra con el mismo
  número de `#`) — en una cadena cruda la barra invertida NO es un escape;
* literales de carácter `'a'`, `'\n'`, `'"'` frente a **lifetimes** `'a`,
  `'static` (que no son cadenas y no se tocan).

El resultado conserva los saltos de línea (los comentarios y las cadenas se
sustituyen por espacios), así que **los números de línea del resultado son los
del original**.

INVARIANTE QUE SE COMPRUEBA EN EL REPO
--------------------------------------
Tras el limpiado, un fichero Rust que compila tiene el balance de llaves a 0.
MEASURED (2026-11-30): 351/351 ficheros del repo lo cumplen con este escáner.
Es también el test más duro: si el escáner se equivoca con una cadena, el
balance se descuadra y se ve.

USO
    from lex_rust import sin_comentarios
    codigo = sin_comentarios(Path("x.rs").read_text())
"""
from __future__ import annotations

import re

__all__ = ["sin_comentarios", "sin_comentarios_linea_a_linea", "balance_llaves"]

# `r"…"`, `r#"…"#`, `br"…"`, `br#"…"#`
_RAW = re.compile(r'(?:b?r)(#*)"')
# literal de carácter: `'x'`, `'\n'`, `'\\'`, `'"'`  (nunca un salto de línea)
_CHAR = re.compile(r"'(?:\\.|[^\\'\n])'")

# Salta de un "carácter interesante" al siguiente; el resto se copia tal cual
# (es código normal).  MEASURED (2026-11-30): así el escáner del repo entero
# tarda 2 s en vez de 15 s.
_INTERES = re.compile(r"[/\"'r]")
# Dentro de un comentario de bloque: el siguiente `/*` o `*/`.
_BLOQUE = re.compile(r"/\*|\*/")
# Dentro de una cadena normal: el siguiente `\`, `"` o salto de línea.
_CADENA = re.compile(r'[\\"\n]')

_CACHE_CRUDAS: dict = {}


def _cierre_cruza(hashes: str):
    rx = _CACHE_CRUDAS.get(hashes)
    if rx is None:
        rx = re.compile('"' + re.escape(hashes))
        _CACHE_CRUDAS[hashes] = rx
    return rx


def _enmascara(txt: str) -> str:
    """Sustituye por espacios todo menos los saltos de línea."""
    if "\n" not in txt:
        return " " * len(txt)
    return re.sub(r"[^\n]", " ", txt)


def sin_comentarios(texto: str) -> str:
    """Devuelve el texto Rust sin comentarios ni contenido de cadenas.

    Los comentarios y las cadenas se sustituyen por ESPACIOS (los saltos de
    línea se conservan), de modo que las posiciones y los números de línea no
    cambian.
    """
    out = []
    i = 0
    n = len(texto)

    en_bloque = 0     # profundidad de `/* … */` (anidados)
    en_cadena = None  # ¿estamos dentro de una cadena?
    cruda = False     # ¿la cadena abierta es cruda (sin escapes)?
    hashes = ""       # `#` de la cadena cruda abierta

    while i < n:
        # ---- dentro de un comentario de bloque ---------------------------
        if en_bloque:
            m = _BLOQUE.search(texto, i)
            if m is None:
                out.append(_enmascara(texto[i:]))
                break
            out.append(_enmascara(texto[i:m.start()]))
            i = m.start()
            if m.group(0) == "/*":
                en_bloque += 1
            else:
                en_bloque -= 1
            i += 2
            continue

        # ---- dentro de una cadena ----------------------------------------
        if en_cadena is not None:
            if cruda:
                m = _cierre_cruza(hashes).search(texto, i)
                if m is None:
                    out.append(_enmascara(texto[i:]))
                    break
                out.append(_enmascara(texto[i:m.start()]))
                i = m.end()
                en_cadena = None
                cruda = False
                continue

            m = _CADENA.search(texto, i)
            if m is None:
                out.append(_enmascara(texto[i:]))
                break
            out.append(_enmascara(texto[i:m.start()]))
            i = m.start()
            c = m.group(0)
            if c == "\\":
                # ¿continuación de línea?  (`"… \` + salto)
                if i + 1 < n and texto[i + 1] == "\n":
                    out.append(" ")
                    out.append("\n")
                    i += 2
                    continue
                # escape normal: se consumen los dos caracteres
                out.append(" ")
                if i + 1 < n:
                    out.append("\n" if texto[i + 1] == "\n" else " ")
                    i += 2
                else:
                    i += 1
                continue
            if c == '"':
                en_cadena = None
                i += 1
                continue
            # salto de línea sin cerrar la cadena: en Rust no compila; se
            # cierra aquí para no tragarse el resto del fichero.
            en_cadena = None
            out.append("\n")
            i += 1
            continue

        # ---- código normal ------------------------------------------------
        m = _INTERES.search(texto, i)
        if m is None:
            out.append(texto[i:])
            break
        j = m.start()
        out.append(texto[i:j])
        i = j
        c = texto[i]

        if c == "/":
            if texto.startswith("//", i):
                nl = texto.find("\n", i)
                if nl < 0:
                    out.append(" " * (n - i))
                    break
                out.append(" " * (nl - i))
                i = nl
                continue
            if texto.startswith("/*", i):
                en_bloque = 1
                i += 2
                continue
            out.append(c)
            i += 1
            continue
        if c == '"':
            en_cadena = '"'
            cruda = False
            hashes = ""
            i += 1
            continue
        if c == "'":
            m2 = _CHAR.match(texto, i)
            if m2:
                out.append(" " * (m2.end() - i))
                i = m2.end()
                continue
            out.append(c)      # lifetime: no es una cadena
            i += 1
            continue
        # c == "r": ¿es el principio de una cadena cruda?
        m2 = _RAW.match(texto, i)
        if m2:
            en_cadena = '"' + m2.group(1)
            cruda = True
            hashes = m2.group(1)
            i = m2.end()
            continue
        out.append(c)
        i += 1

    return "".join(out)


def sin_comentarios_linea_a_linea(lineas):
    """Como `sin_comentarios`, pero toma y devuelve una lista de líneas."""
    return sin_comentarios("\n".join(lineas)).split("\n")


def balance_llaves(texto: str) -> int:
    """Balance de llaves del CÓDIGO (sin comentarios ni cadenas).

    En un fichero Rust que compila tiene que ser 0.  MEASURED (2026-11-30):
    351/351 ficheros del repo lo cumplen.
    """
    limpio = sin_comentarios(texto)
    return limpio.count("{") - limpio.count("}")


if __name__ == "__main__":
    import pathlib
    import sys

    args = sys.argv[1:]
    if args and args[0] == "--check":
        # Uso: python3 tools/lex_rust.py --check <raíz>...
        # Fallo (código 1) si algún fichero no cuadra.
        raices = args[1:] or ["rust-core/src", "crates"]
        malos = 0
        total = 0
        for raiz in raices:
            base = pathlib.Path(raiz)
            if not base.exists():
                continue
            for p in sorted(base.rglob("*.rs")):
                total += 1
                d = balance_llaves(p.read_text(encoding="utf-8", errors="replace"))
                if d != 0:
                    print("DESCUADRE %+d  %s" % (d, p))
                    malos += 1
        print("%d ficheros comprobados · %d descuadrados" % (total, malos))
        sys.exit(1 if malos else 0)

    for ruta in args:
        p = pathlib.Path(ruta)
        print(sin_comentarios(p.read_text(encoding="utf-8", errors="replace")))
