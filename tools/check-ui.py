#!/usr/bin/env python3
"""Comprobaciones ESTÁTICAS de la UI v2 del cockpit (sin navegador, sin red).

POR QUÉ
-------
La UI (`web/cockpit_v2.html`) va embebida en el binario y también se sirve
desde disco.  Ningún `cargo test` la compila: un `id` duplicado o un
`data-goto` roto sólo se ven en el móvil, delante del usuario.

MEDIDO (2026-12-01): la barra de navegación tenía 19 pestañas y una estaba
DUPLICADA (`tab-antigravity` dos veces, con el MISMO `id`) ⇒ HTML inválido y
dos pestañas que iban a la misma vista.  Este script lo coge.

QUÉ COMPRUEBA
-------------
  1. No hay `id` duplicados en el HTML.
  2. Todo `data-goto="X"` tiene una vista `#view-X` en el documento.
  3. Toda vista (`section.view`) es alcanzable: está en la barra o en el
     cajón "Más" ⇒ no se pierde ninguna vista al reorganizar la navegación.
  4. La barra no repite vista y no repite `id`.
  5. Los botones con `id` que el JS engancha (`$("#btn-...")`) EXISTEN en el
     HTML (un `addEventListener` sobre un id inexistente revienta la vista).

Salida: 0 si todo está bien, 1 si hay algún problema (lista en la salida).
"""

from __future__ import annotations

import re
import sys
from collections import Counter
from html.parser import HTMLParser
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
UI = RAIZ / "web" / "cockpit_v2.html"


class Sondeador(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.ids: list[str] = []
        self.data_goto: list[str] = []
        self.vistas: list[str] = []
        self.barra: list[str] = []
        self.clases_tab: list[str] = []
        self.en_barra = False
        self.ids_tab: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        d = {k: (v or "") for k, v in attrs}
        if "id" in d:
            self.ids.append(d["id"])
        if "data-goto" in d:
            self.data_goto.append(d["data-goto"])
        if tag == "section" and "view" in d.get("class", "").split():
            self.vistas.append(d.get("id", ""))
        if tag == "nav" and d.get("id") == "tabbar":
            self.en_barra = True
        if tag == "button" and "tabbar__btn" in d.get("class", "").split():
            self.barra.append(d.get("data-view", ""))
            self.ids_tab.append(d.get("id", ""))
        if tag == "button" and "sheet__item" in d.get("class", "").split():
            self.clases_tab.append(d.get("data-goto", ""))


def anidamiento(html: str) -> list[str]:
    """Devuelve la lista de fallos de anidamiento (HTML mal cerrado)."""
    vacios = {"meta", "link", "br", "hr", "img", "input", "path", "circle", "rect", "use", "area", "source"}
    pila: list[tuple[str, int]] = []
    fallos: list[str] = []
    pos = 0

    def empieza(tag: str, pos_ini: int) -> None:
        nonlocal pos
        if tag not in vacios:
            pila.append((tag, pos_ini))

    def termina(tag: str, pos_fin: int) -> None:
        nonlocal pos
        if tag in vacios:
            return
        if not pila:
            fallos.append(f"línea {pos_fin}: cierre </{tag}> sin apertura")
            return
        if pila[-1][0] == tag:
            pila.pop()
            return
        if tag in [t for t, _ in pila]:
            while pila and pila[-1][0] != tag:
                t, linea = pila.pop()
                fallos.append(f"línea {linea}: <{t}> se cierra implícitamente antes de </{tag}> (línea {pos_fin})")
            pila.pop()
        else:
            fallos.append(f"línea {pos_fin}: cierre huérfano </{tag}>")

    # Se recorre el HTML a mano (regex) para tener el nº de línea.
    # 1) Se vacían <script> y <style> (su contenido puede tener "<dl>" o
    #    "</g>" dentro de una cadena de JS).  Se conservan los saltos de
    #    línea para que los números de línea sigan siendo los de verdad.
    limpio = re.sub(
        r"(?is)<script\b.*?</script>", lambda m: re.sub(r"[^\n]", " ", m.group(0)), html
    )
    limpio = re.sub(
        r"(?is)<style\b.*?</style>", lambda m: re.sub(r"[^\n]", " ", m.group(0)), limpio
    )
    patron = re.compile(r"<(/?)([a-zA-Z][a-zA-Z0-9]*)([^>]*?)(/?)>", re.S)
    for m in patron.finditer(limpio):
        cierre, tag, _attrs, auto = m.group(1), m.group(2).lower(), m.group(3), m.group(4)
        linea = limpio.count("\n", 0, m.start()) + 1
        if cierre:
            termina(tag, linea)
        elif not auto:
            empieza(tag, linea)
    return fallos


def main() -> int:
    if not UI.exists():
        print(f"no existe {UI}")
        return 1
    html = UI.read_text(encoding="utf-8")
    s = Sondeador()
    s.feed(html)

    fallos: list[str] = []

    # 1) ids duplicados
    rep = [i for i, n in Counter(s.ids).items() if n > 1]
    if rep:
        fallos.append(f"ids duplicados: {sorted(rep)}")

    # 2) data-goto → vista existente
    vistas = {v.replace("view-", "") for v in s.vistas if v}
    for d in sorted(set(s.data_goto)):
        if d and d not in vistas:
            fallos.append(f"data-goto=\"{d}\" no tiene vista #view-{d}")

    # 3) toda vista es alcanzable
    alcanzables = set(s.barra) | {c for c in s.clases_tab if c}
    huerfanas = sorted(vistas - alcanzables)
    if huerfanas:
        fallos.append(f"vistas inalcanzables (ni en la barra ni en el cajón): {huerfanas}")

    # 4) la barra no repite
    if len(set(s.barra)) != len(s.barra):
        fallos.append(f"la barra repite vista: {s.barra}")
    if len(set(s.ids_tab)) != len(s.ids_tab):
        fallos.append(f"la barra repite id: {s.ids_tab}")

    # 5) los botones que engancha el JS existen
    #    OJO: hay ids que se crean EN RUNTIME (el modal de Drive inserta su
    #    propio HTML), así que se busca el id en TODO el fichero, no sólo en
    #    los atributos del HTML estático.
    js = re.findall(r'\$\("#([a-zA-Z0-9_-]+)"\)', html)
    declarados = set(s.ids) | set(re.findall(r'id="([a-zA-Z0-9_-]+)"', html))
    faltan = sorted({b for b in js if b not in declarados})
    if faltan:
        fallos.append(f"el JS engancha botones que no existen en el HTML: {faltan}")

    # 6) el HTML está bien ANIDADO
    #    MEDIDO (2026-12-01): la vista de Nodos cerraba su <section> antes de
    #    tiempo (un `</div>` de menos y un `</section>` de más) ⇒ el navegador
    #    corregía el HTML solo y la tarjeta "Pares registrados" se pintaba
    #    FUERA de la vista.  Aquí se coge antes de que llegue al móvil.
    anidado = anidamiento(html)
    if anidado:
        fallos.append(f"HTML mal anidado: {anidado}")

    print(f"[ui] ids: {len(s.ids)} · vistas: {len(vistas)} · barra: {len(s.barra)} · data-goto: {len(set(s.data_goto))}")
    if fallos:
        for f in fallos:
            print(f"[ui] FALLA: {f}")
        return 1
    print("[ui] OK: sin ids duplicados, sin data-goto rotos y sin vistas huérfanas")
    return 0


if __name__ == "__main__":
    sys.exit(main())
