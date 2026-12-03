#!/usr/bin/env python3
"""check-textos-ui.py - the texts the boss READS must be in English.

WHY THIS EXISTS
---------------
MEASURED 2026-12-01: the boss decided that the texts shown in the Web UI
(the `motivo`/`error`/`detail` strings the API returns, plus the HTML
labels) are English.  Until that was carried out, both were Spanish and
NO gate watched them: the language degraded and nobody noticed.

WHAT IT CHECKS
--------------
1. HTML (BLOCKS): in the three cockpit files, the visible text (text
   nodes, outside `<script>`, `<style>` and comments) may not contain
   Spanish prose.
2. Rust (BLOCKS): in `rust-core/src`, the values of the keys the UI
   renders (`motivo`, `hint`, `detail`, `reason`, `nota`, `description`,
   `policy`, `exchange`, `texto`, `mensaje`, `error`, `label`, `etiqueta`)
   may not be Spanish prose either.  It blocks since 2026-12-03 (the
   migration finished: 264 -> 0).  `--informa` still only reports the
   count, so the job summary can show the progress.

A gate that always passes is a broken gate: `--self-test` proves the
detector still finds Spanish and still leaves English alone.

WHAT DELIBERATELY DOES NOT COUNT
--------------------------------
* Machine values: `aplicado`, `fallo`, `falso`, `in situ`, tool names,
  action names, paths, snake_case codes, JSON keys, file names, commands.
* Source comments (a separate batch: code goes to English file by file).
* Test data.

USAGE
-----
  python3 tools/check-textos-ui.py            # blocks if the HTML or Rust has Spanish
  python3 tools/check-textos-ui.py --informa  # only the Rust count (never blocks)
  python3 tools/check-textos-ui.py --self-test # the detector must have teeth
  python3 tools/check-textos-ui.py --fichero web/cockpit_v2.html

EXIT CODE
---------
0 when clean; 1 when the HTML contains Spanish prose.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
HTML = [
    "web/cockpit_v2.html",
    "web/cockpit_antigravity.html",
    "web/cockpit_template.html",
]

# Words that give Spanish prose away.  NOTE: "no" and "error" are NOT here:
# they are English words ("no data", "unknown error") and would be false
# positives.
#
# MEASURED 2026-12-01: the list is split in two.  The WEAK ones are ALSO
# machine values of this codebase (the node "movil", the actions "todo",
# "guardar", "comprobar", "buscar", "vista", "cuando"): an English text that
# mentions them ("In accion=salud or todo:") is NOT Spanish prose.  One weak
# word is not enough to condemn a text; two are.
PALABRAS = re.compile(
    r"\b(el|la|los|las|un|una|unos|unas|del|que|para|con|por|sin|sobre|"
    r"está|están|más|como|pero|sólo|esto|esta|este|ya|todos|todas|hay|"
    r"ser|puede|pueden|debe|deben|usa|usar|guarda|verifica|credencial|"
    r"fichero|archivo|móvil|botón|pantalla|cargar|volver|salir|cerrar|"
    r"abrir|añadir|añade|rescate|sigue|vuelve|queda|deja|falta|revisa|"
    r"pide|tienes|tenemos|nada|otro|otra|mismo|misma)\b",
    re.IGNORECASE,
)
# The weak ones, counted separately (see above).
DEBILES = re.compile(
    r"\b(todo|toda|movil|guardar|comprobar|buscar|vista|cuando)\b", re.IGNORECASE
)
ACENTOS = re.compile(r"[áéíóúñÁÉÍÓÚÑ¡¿]")

# Machine values and keys: NOT prose.
MAQUINA = {
    "aplicado", "aplicado_ahora", "omitido", "fallo", "aplazado", "falso",
    "in situ", "ninguno", "ok", "activo", "inactivo", "sin_verificar",
    "vivo", "parado", "montado", "ilegible", "aplicar", "plan", "restore",
    "pieza", "modo", "knobs", "config", "verificar", "importar", "renovar",
    "rescate", "confirmar", "reconciliar", "publicar", "estado", "motivo",
    "error", "detalle", "hint", "reason", "nota", "description", "policy",
    "exchange", "texto", "mensaje", "accion", "cuerpo", "destino", "tool",
    "args", "id", "tipo", "nodo", "carta", "cartas", "orden", "respuesta",
    "falso", "in situ", "ninguno", "accion_desconocida",
}
CODIGO = re.compile(r"^[a-z0-9_./:@%+=?&#-]+$")

SCRIPT = re.compile(r"(?is)<(script|style)\b[^>]*>.*?</\1\s*>")
COMENTARIO = re.compile(r"(?s)<!--.*?-->")
NODO = re.compile(r"(?s)>([^<]+)<")
CLAVE_RUST = re.compile(
    r'"(motivo|hint|detail|reason|nota|description|policy|exchange|texto'
    r'|mensaje|error|label|etiqueta)"\s*:\s*"((?:[^"\\]|\\.)*)"'
)


def prosa(texto: str) -> bool:
    """Does this text look like Spanish prose?"""
    t = texto.strip()
    if len(t) < 3 or t in MAQUINA:
        return False
    if CODIGO.match(t):
        return False
    if ACENTOS.search(t):
        return True
    if PALABRAS.search(t):
        return True
    # One weak word (a machine value that is also a Spanish word) is not
    # enough: two are.  But if the text carries a LIST of machine values
    # ("estado | movil | guardar"), the weak words are values, not prose.
    if "|" in t:
        return False
    return len(DEBILES.findall(t)) >= 2


def texto_visible(html: str) -> list[str]:
    """The text nodes the boss reads (outside script, style and comments)."""
    limpio = COMENTARIO.sub(" ", html)
    limpio = SCRIPT.sub(" ", limpio)
    return [t.strip() for t in NODO.findall(limpio) if t.strip()]


def self_test() -> int:
    """The detector must have teeth: a gate that never fails is useless."""
    casos = [
        ("el brillo por defecto NO se aplica solo", True),
        ("Guardar las credenciales", True),
        ("NO VERIFICADO en este firmware", True),
        ("the default brightness is not applied on its own", False),
        ("Save the credentials", False),
        ("NOT VERIFIED on this firmware", False),
    ]
    fallos = []
    for texto, debe in casos:
        got = prosa(texto)
        if got != debe:
            fallos.append((texto, debe, got))
    if fallos:
        print("EL GATE DE IDIOMA NO DETECTA (o DETECTA DE MAS):")
        for texto, debe, got in fallos:
            print(f"  - {texto!r}: esperado {debe}, obtenido {got}")
        return 1
    print("[ui] self-test OK: the detector finds Spanish and leaves English alone")
    return 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description="UI texts must be English")
    ap.add_argument("--informa", action="store_true", help="only the Rust count")
    ap.add_argument("--fichero", action="append", default=[], help="HTML to check")
    ap.add_argument("--self-test", action="store_true", help="the detector must have teeth")
    args = ap.parse_args(argv[1:])

    if args.self_test:
        return self_test()

    htmls = args.fichero or HTML
    errores: list[str] = []
    for nombre in htmls:
        p = RAIZ / nombre
        if not p.exists():
            errores.append(f"{nombre}: no existe")
            continue
        for t in texto_visible(p.read_text(encoding="utf-8", errors="replace")):
            if prosa(t):
                errores.append(f"{nombre}: {t[:120]!r}")

    if not args.informa:
        if errores:
            print("LA UI TIENE PROSA EN ESPANOL:")
            for e in errores:
                print(f"  - {e}")
            return 1
        print(f"[ui] OK: the {len(htmls)} cockpit files have no Spanish prose")

    total = 0
    ficheros = 0
    detalle: list[tuple[str, str, str]] = []
    for p in sorted((RAIZ / "rust-core" / "src").rglob("*.rs")):
        try:
            txt = p.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        malos = [(k, v) for k, v in CLAVE_RUST.findall(txt) if prosa(v)]
        if malos:
            ficheros += 1
            total += len(malos)
            rel = p.relative_to(RAIZ).as_posix()
            for k, v in malos:
                detalle.append((rel, k, v))
            print(f"  {len(malos):4d}  {rel}")
    print(f"[ui] Rust: {total} visible texts still in Spanish, in {ficheros} files")
    if total and not args.informa:
        print("LA UI TIENE TEXTOS VISIBLES EN ESPANOL:")
        for rel, k, v in detalle:
            print(f"  - {rel} [{k}] {v[:120]!r}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
