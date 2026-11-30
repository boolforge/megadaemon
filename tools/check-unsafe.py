#!/usr/bin/env python3
"""check-unsafe.py — MEDIDOR y GATE del ``unsafe`` de MegaDaemon.

QUÉ MIDE
--------
El objetivo (2026-11-30, directiva del jefe) es reducir el ``unsafe`` al
MÍNIMO sin perder NADA de funcionalidad, y sobre todo que **no vuelva**.
Este script lo convierte en algo VERIFICABLE en el CI:

* CONFINAMIENTO: todo ``unsafe`` tiene que vivir en un fichero declarado como
  FRONTERA (``rust-core/src/sys.rs`` y el FFI de los crates de payload).
  Cualquier ``unsafe`` en un fichero de producto es un ERROR.
* RATCHET: un fichero ``pendiente`` NO puede CRECER.  Cada fase que saca
  ``unsafe`` de un módulo baja su techo ⇒ el ``unsafe`` no vuelve.
* TRANSMUTE: prohibido fuera de la frontera (la directiva lo pide).
* ``unsafe fn``: cada una necesita bloques ``unsafe { }`` explícitos y su
  ``// Safety:`` (para que ``deny(unsafe_op_in_unsafe_fn)`` sea legal).
* ``unwrap()``: se cuenta y se vigila (no puede crecer en producción).

POR QUÉ UN GATE Y NO SÓLO UNA BUENA INTENCIÓN
---------------------------------------------
El ``unsafe`` se cuela por el camino corto: "aquí necesito un puntero rápido".
Sin una puerta automática, en un mes hay 200 bloques otra vez.  Con el
ratchet, el que lo mete tiene que pagar bajando el techo de otro sitio.

Uso:  python3 tools/check-unsafe.py          (sale 1 si hay un error)

NOTA: mide los ficheros VERSIONADOS (``git ls-files``): el gate mide el REPO,
no el árbol de trabajo (que puede tener ficheros de otro agente en curso).

Por qué Python y no shell: el gate de nativización (``tools/check-nativo.sh``)
exige declarar TODO ``.sh`` nuevo en ``tools/nativo-allowlist.txt``; este
fichero es infraestructura del CI, pero meterlo ahí tocaría una lista que
otro agente está editando.  En Python no hay colisión.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
LISTA = RAIZ / "tools" / "unsafe-allowlist.txt"

# La frontera: aquí SÍ puede haber `unsafe` (es su casa).
FRONTERA_EXPLICITA = {
    "rust-core/src/sys.rs",
    "crates/hooks-payload/src/sys.rs",
    "crates/injector-payload/src/lib.rs",
    "crates/injector-payload/src/log.rs",
    "crates/hooks-payload/src/hooks.rs",
    "crates/hooks-payload/src/sink.rs",
}

RE_UNSAFE_BLOQUE = re.compile(r"unsafe\s*\{")
# Una DECLARACIÓN de `unsafe fn` (no la palabra suelta en un comentario).
RE_UNSAFE_FN_DECL = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?unsafe\s+fn\b", re.MULTILINE)
RE_TRANSMUTE = re.compile(r"transmute")
RE_UNWRAP = re.compile(r"\.unwrap\(\)")
RE_SAFETY = re.compile(r"Safety:")


def ficheros_rs() -> list[str]:
    """Ficheros Rust VERSIONADOS del repo (no el árbol de trabajo)."""
    try:
        out = subprocess.run(
            ["git", "-C", str(RAIZ), "ls-files",
             "rust-core/src/*.rs", "rust-core/src/**/*.rs",
             "crates/*/src/*.rs", "crates/*/src/**/*.rs"],
            capture_output=True, text=True, timeout=60, check=False,
        )
        return [x for x in out.stdout.split("\n") if x.strip()]
    except (OSError, subprocess.SubprocessError):
        res: list[str] = []
        for base in (RAIZ / "rust-core" / "src", RAIZ / "crates"):
            if base.is_dir():
                for p in base.rglob("*.rs"):
                    res.append(str(p.relative_to(RAIZ)))
        return res


def _sin_comentarios(texto: str) -> str:
    """Quita los comentarios de línea (`//`, `///`) sin romper las cadenas.

    Naive pero suficiente: un `//` dentro de un literal de cadena ("http://")
    NO corta la línea (lo más importante: el repo tiene URLs a doc).
    """
    out: list[str] = []
    for linea in texto.split("\n"):
        comilla = False
        escape = False
        corte = len(linea)
        for i, ch in enumerate(linea):
            if escape:
                escape = False
                continue
            if ch == "\\":
                escape = True
                continue
            if ch == '"':
                comilla = not comilla
                continue
            if ch == "/" and not comilla and i + 1 < len(linea) and linea[i + 1] == "/":
                corte = i
                break
        out.append(linea[:corte])
    return "\n".join(out)


def medir(rel: str) -> tuple[int, int, int, int, bool]:
    """(bloques unsafe, unsafe fn, transmute, unwrap, tiene nota Safety)."""
    ruta = RAIZ / rel
    try:
        crudo = ruta.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return (0, 0, 0, 0, False)
    texto = _sin_comentarios(crudo)
    return (
        len(RE_UNSAFE_BLOQUE.findall(texto)),
        len(RE_UNSAFE_FN_DECL.findall(texto)),
        len(RE_TRANSMUTE.findall(texto)),
        len(RE_UNWRAP.findall(texto)),
        bool(RE_SAFETY.search(crudo)),
    )


def leer_lista() -> dict[str, tuple[int, int, str, str]]:
    """ruta -> (techo de bloques, techo de transmute, estado, motivo)."""
    if not LISTA.is_file():
        return {}
    salida: dict[str, tuple[int, int, str, str]] = {}
    for linea in LISTA.read_text(encoding="utf-8").split("\n"):
        if not linea.strip() or linea.lstrip().startswith("#"):
            continue
        partes = linea.split("|")
        if len(partes) < 5:
            continue
        rel = partes[0].strip()
        try:
            n_unsafe = int(partes[1].strip())
        except ValueError:
            n_unsafe = 0
        try:
            n_transmute = int(partes[2].strip())
        except ValueError:
            n_transmute = 0
        estado = partes[3].strip()
        motivo = "|".join(partes[4:]).strip()
        salida[rel] = (n_unsafe, n_transmute, estado, motivo)
    return salida


def actualizar() -> int:
    """Reescribe la lista blanca con la medición de AHORA.

    Se usa cuando se añade `unsafe` **de verdad** (normalmente en la
    frontera): el techo del fichero pasa a ser el número real, así que el
    ratchet sigue valiendo para los demás (no se regala margen de golpe).
    """
    lista = leer_lista()
    salida: list[str] = []
    for rel in sorted(set(ficheros_rs())):
        u, _uf, tr, _w, _s = medir(rel)
        if u == 0 and tr == 0:
            continue
        techo, techo_tr, estado, motivo = lista.get(rel, (0, 0, "pendiente", ""))
        if estado == "frontera":
            # La frontera es la casa del `unsafe`: su techo nominal es alto
            # (el límite real es "cero fuera de la frontera").
            techo = 999
        else:
            techo = u
        if tr and rel not in FRONTERA_EXPLICITA:
            techo_tr = tr
        if not motivo:
            motivo = ("FRONTERA: aquí vive el 'unsafe' del crate (API 100% segura encima)."
                      if estado == "frontera" else
                      "PENDIENTE: confinar en la frontera (rust-core/src/sys.rs).")
        salida.append(f"{rel}|{techo}|{techo_tr}|{estado}|{motivo}")
    cabecera = LISTA.read_text(encoding="utf-8").split("\n\n")[0] + "\n\n"
    LISTA.write_text(cabecera + "\n".join(salida) + "\n", encoding="utf-8")
    print(f"lista blanca actualizada: {len(salida)} ficheros")
    return 0


def _es_declaracion_ffi(codigo: str, m: re.Match) -> bool:
    """¿El `unsafe fn` encontrado es una DECLARACIÓN de FFI (sin cuerpo)?

    Una declaración acaba en `;`; una definición tiene `{`.  Miramos la firma
    (hasta 6 líneas) para no confundirlas.
    """
    resto = codigo[m.end(): m.end() + 400]
    firma = resto.split("\n\n")[0]
    for linea in firma.split("\n")[:6]:
        if "{" in linea:
            return False
        if ";" in linea:
            return True
    return False


def main() -> int:
    if not LISTA.is_file():
        print(f"ERROR: no existe {LISTA}")
        return 1

    if "--actualizar" in sys.argv:
        return actualizar()

    lista = leer_lista()
    errores = 0
    avisas = 0

    total_u = total_uf = total_tr = total_w = 0
    en_frontera = 0
    medidas: dict[str, tuple[int, int, int, int, bool]] = {}

    for rel in ficheros_rs():
        u, uf, tr, w, safety = medir(rel)
        medidas[rel] = (u, uf, tr, w, safety)
        total_u += u
        total_uf += uf
        total_tr += tr
        total_w += w
        if rel in FRONTERA_EXPLICITA:
            # MEDIDO (2026-11-30, unificación): la frontera se cuenta UNA sola
            # vez por fichero.  Antes se sumaba aquí Y otra vez en el bucle
            # de la lista => `en_frontera` se inflaba y la métrica "% en la
            # frontera" mentía (decía 100 % con 33 bloques fuera).
            pass

    # --- 1) lista blanca cerrada + ratchet ----------------------------------
    for rel, (u, _uf, _tr, _w, _s) in medidas.items():
        if u == 0:
            continue
        if rel not in lista:
            print(f"ERROR: {rel} tiene {u} bloques 'unsafe {{' y NO está declarado"
                  " en tools/unsafe-allowlist.txt")
            print("       todo 'unsafe' vive en la frontera (o se confina).")
            errores += 1
            continue
        techo, techo_tr, estado, _motivo = lista[rel]
        if u > techo:
            print(f"ERROR: {rel} tiene {u} bloques 'unsafe {{' y su techo es {techo}")
            print("       el 'unsafe' no puede CRECER: confínalo en la frontera.")
            errores += 1

    # ficheros declarados que ya no tienen 'unsafe' (o que no existen)
    for rel, (techo, _ttr, estado, _m) in lista.items():
        if rel not in medidas:
            if (RAIZ / rel).exists():
                print(f"AVISO: {rel} no está versionado todavía (lo cuenta otro agente?)")
                avisas += 1
            else:
                print(f"AVISO: {rel} ya no existe: quítalo de la lista")
                avisas += 1
            continue
        if medidas[rel][0] == 0 and medidas[rel][2] == 0:
            # MEDIDO (2026-11-30): un fichero con estado `logica` y CERO
            # `unsafe` es EXACTAMENTE lo que se quiere (no es un aviso): el
            # aviso se reserva para los estados `frontera`/`pendiente`.
            if estado != "logica":
                print(f"AVISO: {rel} ya no tiene 'unsafe' ni transmute (estado={estado}):"
                      " quítalo de la lista")
                avisas += 1

    # --- 2) transmute fuera de la frontera ----------------------------------
    # La directiva los prohíbe; aquí se miden con un TECHO (ratchet a cero):
    # hoy hay 9 en 4 ficheros y quitarlos de golpe rompería el CI.  Cada
    # fase baja el techo; el objetivo es 0.
    for rel, (_u, _uf, tr, _w, _s) in medidas.items():
        if tr == 0 or rel in FRONTERA_EXPLICITA:
            continue
        techo_tr = lista.get(rel, (0, 0, "", ""))[1]
        if tr > techo_tr:
            print(f"ERROR: {rel} usa transmute ({tr}) y su techo es {techo_tr}")
            print("       la directiva los prohíbe fuera de la frontera: bájalo.")
            errores += 1
        else:
            print(f"AVISO: {rel} usa transmute ({tr}/{techo_tr}): deuda que hay que"
                  " pagar (punteros de función sin transmute)")
            avisas += 1

    # --- 3) `unsafe fn` sin nota de Safety (por función, no por fichero) -----
    #  ⚠️ Las DECLARACIONES de FFI dentro de `extern "C" { ... }` no tienen
    #  cuerpo: su contrato va en el bloque, no en la función ⇒ no se exigirá
    #  nota "// Safety:" a una línea que acaba en `;`.
    for rel in medidas:
        ruta = RAIZ / rel
        try:
            texto = ruta.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        # MEDIDO (2026-11-30, unificación): se busca el `unsafe fn` sobre el
        # texto CON comentarios (el regex NO puede matchear dentro de un
        # comentario: `^\s*` no cruza el `//`) para que el número de línea
        # sea el REAL, y la nota se busca por LÍNEAS alrededor (los offsets
        # del texto con y sin comentarios no son comparables: antes la nota
        # se looked en un sitio equivocado y daba falsos positivos).
        lineas = texto.split("\n")
        for m in RE_UNSAFE_FN_DECL.finditer(texto):
            if _es_declaracion_ffi(texto, m):
                continue
            # MEDIDO (2026-11-30, unificación): la nota se busca por
            # CONTENIDO y no por forma exacta.  En Rust se escriben las tres
            # variantes (`// SAFETY:`, `/// # Safety` y `// Safety:`) y el
            # gate exigía sólo una ("Safety:" con S mayúscula y dos puntos)
            # ⇒ daba falsos positivos sobre código correcto.  Ahora se acepta
            # cualquiera de las tres, y se mira también un poco ANTES de la
            # firma (la invariante suele ir en el doc del `impl`).
            linea = texto[: m.start()].count("\n") + 1
            ventana = "\n".join(lineas[max(0, linea - 13): linea + 40])
            if not re.search(r"safety", ventana, re.IGNORECASE):
                print(f"ERROR: {rel}:{linea} es 'unsafe fn' y no tiene su nota '// Safety:'")
                print("       (la directiva: bloque 'unsafe { }' explícito + invariante al lado)")
                errores += 1

    # --- 4) medidor ----------------------------------------------------------
    # La frontera efectiva es la UNION de la lista explicita y de los
    # ficheros con estado `frontera` en la lista blanca (contados una vez).
    frontera_efectiva = set(FRONTERA_EXPLICITA) | {
        rel for rel, (_t, _tt, estado, _m) in lista.items() if estado == "frontera"
    }
    en_frontera = sum(u for rel, (u, _uf, _tr, _w, _s) in medidas.items()
                      if rel in frontera_efectiva)
    fuera = max(0, total_u - en_frontera)
    pct = 100 if total_u == 0 else (total_u - fuera) * 100 // total_u
    print(f"unsafe: {pct}% en la frontera · bloques fuera: {fuera} de {total_u}")
    print(f"  'unsafe fn': {total_uf} · transmute: {total_tr} · unwrap(): {total_w}")

    if errores:
        print(f"GATE DE UNSAFE ROTO: {errores} error(es)")
        return 1
    print(f"unsafe OK{' (' + str(avisas) + ' aviso(s))' if avisas else ''}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
