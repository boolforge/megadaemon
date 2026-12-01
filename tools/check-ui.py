#!/usr/bin/env python3
"""Comprobaciones ESTÁTICAS de la UI v2 del cockpit (sin navegador, sin red).

POR QUÉ
-------
La UI (`web/cockpit_v2.html`) va embebida en el binario y también se sirve
desde disco.  Ningún `cargo test` la compila: un `id` duplicado o un
`data-goto` roto sólo se ven en el móvil, delante del usuario.

MEASURED (2026-12-01): la barra de navegación tenía 19 pestañas y una estaba
DUPLICADA (`tab-antigravity` dos veces, con el MISMO `id`) ⇒ HTML inválido y
dos pestañas que iban a la misma vista.  Este script lo coge.

QUÉ COMPRUEBA
-------------
  1. No hay `id` duplicados en el HTML.
  2. Todo `data-goto="X"` tiene una vista `#view-X` en el documento.
  3. Toda vista (`section.view`) es alcanzable: está en la sub-navegación
     (`#subnav`, `data-view`) ⇒ al reorganizar la navegación no se pierde
     ninguna vista.
  4. La sub-navegación no repite vista ni `id`, y la barra de secciones
     (`#tabbar`, `data-section`) tampoco.
  5. Los botones con `id` que el JS engancha (`$("#btn-...")`) EXISTEN en el
     HTML (un `addEventListener` sobre un id inexistente revienta la vista).
  6. El HTML está bien ANIDADO (las vistas se maquetan dentro de la
    .section correcta).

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
        self.subnav: list[str] = []
        self.ids_subnav: list[str] = []
        self.secciones: list[str] = []
        self.ids_seccion: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        d = {k: (v or "") for k, v in attrs}
        clases = d.get("class", "").split()
        if "id" in d:
            self.ids.append(d["id"])
        if "data-goto" in d:
            self.data_goto.append(d["data-goto"])
        if tag == "section" and "view" in clases:
            self.vistas.append(d.get("id", ""))
        if tag == "button" and "subnav__btn" in clases:
            self.subnav.append(d.get("data-view", ""))
            self.ids_subnav.append(d.get("id", ""))
        if tag == "button" and "tabbar__btn" in clases:
            self.secciones.append(d.get("data-section", ""))
            self.ids_seccion.append(d.get("id", ""))


def anidamiento(html: str) -> list[str]:
    """Devuelve la lista de fallos de anidamiento (HTML mal cerrado)."""
    vacios = {
        "meta", "link", "br", "hr", "img", "input", "path", "circle", "rect",
        "use", "area", "source",
    }
    pila: list[tuple[str, int]] = []
    fallos: list[str] = []

    def empieza(tag: str, pos_ini: int) -> None:
        if tag not in vacios:
            pila.append((tag, pos_ini))

    def termina(tag: str, pos_fin: int) -> None:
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
                fallos.append(
                    f"línea {linea}: <{t}> se cierra implícitamente antes de </{tag}> (línea {pos_fin})"
                )
            pila.pop()
        else:
            fallos.append(f"línea {pos_fin}: cierre huérfano </{tag}>")

    # Se recorre el HTML a mano (regex) para tener el nº de línea.
    # 1) Se vacían <script>, <style> y los COMENTARIOS (su contenido puede
    #    tener "<dl>" dentro de una cadena de JS; y un comentario que menciona
    #    una etiqueta la contaba como abierta: MEASURED 2026-12-01, un "<dl>"
    #    escrito en un comentario rompió el CI).  Los saltos de línea se
    #    conservan para que los números de línea sigan siendo los de verdad.
    vacia = lambda m: re.sub(r"[^\n]", " ", m.group(0))
    limpio = re.sub(r"(?is)<script\b.*?</script>", vacia, html)
    limpio = re.sub(r"(?is)<style\b.*?</style>", vacia, limpio)
    limpio = re.sub(r"(?is)<!--.*?-->", vacia, limpio)
    patron = re.compile(r"<(/?)([a-zA-Z][a-zA-Z0-9]*)([^>]*?)(/?)>", re.S)
    for m in patron.finditer(limpio):
        cierre, tag, auto = m.group(1), m.group(2).lower(), m.group(4)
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
            fallos.append(f'data-goto="{d}" no tiene vista #view-{d}')

    # 3) toda vista es alcanzable desde la sub-navegación
    huerfanas = sorted(vistas - set(s.subnav))
    if huerfanas:
        fallos.append(f"vistas inalcanzables (no están en la sub-navegación): {huerfanas}")

    # 4) la sub-navegación y la barra de secciones no repiten
    if len(set(s.subnav)) != len(s.subnav):
        fallos.append(f"la sub-navegación repite vista: {s.subnav}")
    if len(set(s.ids_subnav)) != len(s.ids_subnav):
        fallos.append(f"la sub-navegación repite id: {s.ids_subnav}")
    if len(set(s.secciones)) != len(s.secciones):
        fallos.append(f"la barra de secciones repite sección: {s.secciones}")
    if len(set(s.ids_seccion)) != len(s.ids_seccion):
        fallos.append(f"la barra de secciones repite id: {s.ids_seccion}")

    # 5) los botones que engancha el JS existen
    #    OJO: hay ids que se crean EN RUNTIME (el modal inserta su propio
    #    HTML), así que se busca el id en TODO el fichero, no sólo en los
    #    atributos del HTML estático.
    js = re.findall(r'\$\("#([a-zA-Z0-9_-]+)"\)', html)
    declarados = set(s.ids) | set(re.findall(r'id="([a-zA-Z0-9_-]+)"', html))
    faltan = sorted({b for b in js if b not in declarados})
    if faltan:
        fallos.append(f"el JS engancha botones que no existen en el HTML: {faltan}")

    # 6) el HTML está bien ANIDADO
    #    MEASURED (2026-12-01): la vista de Nodos cerraba su <section> antes de
    #    tiempo (un `</div>` de menos y un `</section>` de más) ⇒ el navegador
    #    corregía el HTML solo y la tarjeta "Pares registrados" se pintaba
    #    FUERA de la vista.  Aquí se coge antes de que llegue al móvil.
    anidado = anidamiento(html)
    if anidado:
        fallos.append(f"HTML mal anidado: {anidado}")

    print(
        f"[ui] ids: {len(s.ids)} · vistas: {len(vistas)} · subnav: {len(s.subnav)}"
        f" · secciones: {len(s.secciones)} · data-goto: {len(set(s.data_goto))}"
    )
    if fallos:
        for f in fallos:
            print(f"[ui] FALLA: {f}")
        return 1
    print("[ui] OK: sin ids duplicados, sin data-goto rotos y sin vistas huérfanas")
    return 0


if __name__ == "__main__":
    sys.exit(main())
