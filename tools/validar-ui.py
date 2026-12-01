#!/usr/bin/env python3
"""Valida la UI v2 del cockpit en Chromium headless.

POR QUÉ EXISTE
--------------
La UI del cockpit es un fichero HTML gigante (`web/cockpit_v2.html`, ~4.900
líneas) que se sirve **embebido en el binario** y también desde disco.  Un
error de JS en ese fichero no lo ve ningún `cargo test`: el HTML no se
compila.  Antes de este script, un `id` duplicado o un `data-goto` que apuntaba
a una vista inexistente sólo se descubrían **en el móvil**, en la UI, delante
del usuario.

MEDIDO (2026-12-01): la barra de navegación tenía 19 pestañas y una estaba
DUPLICADA (`tab-antigravity` dos veces, con el mismo `id`) ⇒ HTML inválido y
dos pestañas que iban a la misma vista.  Este script lo detecta (ids
duplicados) y además comprueba que **toda** vista sigue siendo alcanzable.

QUÉ COMPRUEBA
-------------
  1. Cero errores de JavaScript (console + excepciones de página).
  2. Cero `id` duplicados en el DOM.
  3. Todo `data-goto` apunta a una vista que EXISTE (`#view-<id>`).
  4. La barra tiene 5 pestañas y son 5 vistas DISTINTAS.
  5. El cajón "Más" abre y lista el resto de vistas (no se pierde ninguna).
  6. La vista de Operaciones se pinta con los datos del daemon (Drive,
     GitHub, canal y salud) — es la que resuelve el "renovar el token desde la
     web" sin scripts.
  7. Capturas de pantalla (móvil y escritorio) para revisión visual.

CÓMO SE USA
-----------
```bash
# 1) el daemon de pruebas (estado aislado, puerto 3999)
MEGADAEMON_STATE_DIR=/tmp/mdstate \
  ./target/release/megadaemon-core cockpit 3999 &

# 2) la UI que se valida es la de DISCO (si no, la embebida en el binario)
mkdir -p /tmp/mdstate/web
cp web/cockpit_v2.html web/webui_v2.css /tmp/mdstate/web/

# 3) la validación
python3 tools/validar-ui.py --state-dir /tmp/mdstate --out /tmp/ui-shots
```

Salida: 0 si todo está bien, 1 si hay errores (o si la UI no se pudo cargar).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
from pathlib import Path

try:
    from playwright.sync_api import sync_playwright
except ImportError:  # pragma: no cover
    print("FALTA playwright: pip install playwright && playwright install chromium")
    sys.exit(2)


VISTAS_PRINCIPALES = ["resumen", "nodos", "agente", "operaciones"]


def leer_api_key(state_dir: str) -> str:
    """La API key con la que el daemon se inicializa (0600, nunca se imprime)."""
    for nombre in ("megadaemon_api.key", "megadaemon_api.keys"):
        p = Path(state_dir) / nombre
        if not p.exists():
            continue
        texto = p.read_text(encoding="utf-8", errors="replace").strip()
        if not texto:
            continue
        # La primera línea no vacía es la key (las demás son de otros agentes).
        for linea in texto.splitlines():
            linea = linea.strip()
            if linea and not linea.startswith("#"):
                return linea
    return ""


def main() -> int:
    ap = argparse.ArgumentParser(description="Valida la UI v2 del cockpit en Chromium headless")
    ap.add_argument("--url", default="http://127.0.0.1:3999")
    ap.add_argument("--state-dir", default=os.environ.get("MEGADAEMON_STATE_DIR", "/tmp/mdstate"))
    ap.add_argument("--out", default="/tmp/ui-shots")
    ap.add_argument("--api-key", default="")
    ap.add_argument("--timeout", type=int, default=30)
    args = ap.parse_args()

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    errores: list[str] = []
    avisos: list[str] = []
    key = args.api_key or leer_api_key(args.state_dir)

    with sync_playwright() as pw:
        navegador = pw.chromium.launch(args=["--no-sandbox"])
        ctx = navegador.new_context(viewport={"width": 412, "height": 915}, device_scale_factor=2)
        pagina = ctx.new_page()

        pagina.on("console", lambda m: errores.append(f"console.{m.type}: {m.text}")
                  if m.type == "error" else None)
        pagina.on("pageerror", lambda e: errores.append(f"pageerror: {e}"))

        url = args.url.rstrip("/") + "/v2"
        print(f"[ui] abriendo {url}")
        pagina.goto(url, wait_until="domcontentloaded", timeout=args.timeout * 1000)

        # ── 1) Autenticación: el daemon pide la API key (401) ───────────────
        pagina.wait_for_timeout(1200)
        if pagina.locator("#modal.is-open").count():
            if not key:
                errores.append("el daemon pide la API key y no hay ninguna en el estado")
            else:
                pagina.fill("#api-key-input", key)
                pagina.click("#modal-ok")
                pagina.wait_for_timeout(2500)

        # ── 2) La app debe pintar la cabecera (estado real del daemon) ──────
        try:
            pagina.wait_for_function(
                "() => { const c = document.querySelector('#chip-auth');"
                " return c && c.textContent && c.textContent.indexOf('sesión') >= 0; }",
                timeout=args.timeout * 1000,
            )
        except Exception:
            avisos.append("el chip de sesión no llegó a 'sesión: ok' (¿el daemon no está?)")

        # ── 3) ids duplicados (HTML inválido) ────────────────────────────────
        ids = pagina.eval_on_selector_all(
            "[id]", "els => els.map(e => e.id)"
        )
        repetidos = sorted({i for i in ids if ids.count(i) > 1})
        if repetidos:
            errores.append(f"ids duplicados en el DOM: {repetidos}")

        # ── 4) todo data-goto apunta a una vista que existe ──────────────────
        destinos = pagina.eval_on_selector_all(
            "[data-goto]", "els => els.map(e => e.getAttribute('data-goto'))"
        )
        faltan = sorted({d for d in destinos if d and not pagina.query_selector(f"#view-{d}")})
        if faltan:
            errores.append(f"data-goto a vistas inexistentes: {faltan}")

        # ── 5) la barra: 5 pestañas, 5 vistas distintas ───────────────────────
        barra = pagina.eval_on_selector_all(
            ".tabbar__btn", "els => els.map(e => e.getAttribute('data-view'))"
        )
        if len(barra) != len(VISTAS_PRINCIPALES) + 1:
            errores.append(f"la barra tiene {len(barra)} pestañas (se esperaban {len(VISTAS_PRINCIPALES) + 1})")
        if len(set(barra)) != len(barra):
            errores.append(f"la barra repite vista: {barra}")

        # ── 6) el cajón "Más" lista el resto de vistas ───────────────────────
        pagina.click("#tab-mas")
        pagina.wait_for_timeout(400)
        if not pagina.locator("#sheet-mas.is-open").count():
            errores.append("el cajón 'Más' no abre")
        else:
            items = pagina.eval_on_selector_all(".sheet__item", "els => els.map(e => e.getAttribute('data-goto'))")
            vistas_en_cajon = {i for i in items if i}
            # Toda vista del HTML debe ser alcanzable: barra ∪ cajón.
            todas = pagina.eval_on_selector_all(
                "section.view", "els => els.map(e => e.id.replace(/^view-/, ''))"
            )
            sin_pulgar = sorted(set(todas) - set(VISTAS_PRINCIPALES) - vistas_en_cajon)
            if sin_pulgar:
                errores.append(f"vistas inalcanzables (no están ni en la barra ni en el cajón): {sin_pulgar}")
            pagina.screenshot(path=str(out / "02-cajon-mas.png"))
        pagina.click("#sheet-mas-close")
        pagina.wait_for_timeout(300)

        # ── 7) la vista de Operaciones se pinta con datos reales ─────────────
        pagina.click("#tab-operaciones")
        try:
            pagina.wait_for_function(
                "() => { const d = document.querySelector('#ops-drive');"
                " return d && d.textContent.trim().length > 0; }",
                timeout=args.timeout * 1000,
            )
        except Exception:
            errores.append("la vista de Operaciones no pintó el estado de Drive")

        drive_txt = pagina.eval_on_selector("#ops-drive", "e => e.textContent") or ""
        gh_txt = pagina.eval_on_selector("#ops-github", "e => e.textContent") or ""
        canal_txt = pagina.eval_on_selector("#ops-canal", "e => e.textContent") or ""
        if "Credencial" not in drive_txt:
            errores.append(f"la vista de Operaciones no pintó la credencial de Drive: {drive_txt[:120]!r}")
        if "Token en" not in gh_txt:
            errores.append(f"la vista de Operaciones no pintó el token de GitHub: {gh_txt[:120]!r}")
        if "Túnel" not in canal_txt:
            errores.append(f"la vista de Operaciones no pintó el canal: {canal_txt[:120]!r}")
        # La salud del móvil va APARTE (el diagnóstico es lento): llega después.
        try:
            pagina.wait_for_function(
                "() => { const s = document.querySelector('#ops-salud');"
                " return s && s.textContent.indexOf('Midiendo') < 0 && s.textContent.trim().length > 0; }",
                timeout=90000,
            )
        except Exception:
            avisos.append("la salud del móvil (diagnóstico) no llegó a pintarse en 90 s")
        pagina.screenshot(path=str(out / "03-operaciones-movil.png"), full_page=True)

        # ── 8) escritorio ────────────────────────────────────────────────────
        pagina2 = ctx.new_page()
        pagina2.set_viewport_size({"width": 1280, "height": 900})
        pagina2.on("pageerror", lambda e: errores.append(f"pageerror(escritorio): {e}"))
        pagina2.goto(url, wait_until="domcontentloaded", timeout=args.timeout * 1000)
        pagina2.wait_for_timeout(1500)
        if pagina2.locator("#modal.is-open").count() and key:
            pagina2.fill("#api-key-input", key)
            pagina2.click("#modal-ok")
            pagina2.wait_for_timeout(2000)
        pagina2.click("#tab-operaciones")
        pagina2.wait_for_timeout(2500)
        pagina2.screenshot(path=str(out / "04-operaciones-escritorio.png"), full_page=True)

        # ── resumen ──────────────────────────────────────────────────────────
        pagina.click("#tab-resumen")
        pagina.wait_for_timeout(1200)
        pagina.screenshot(path=str(out / "01-resumen-movil.png"), full_page=True)

        navegador.close()

    informe = {
        "ok": not errores,
        "errores": errores,
        "avisos": avisos,
        "capturas": sorted(str(p) for p in out.glob("*.png")),
    }
    (out / "informe.json").write_text(json.dumps(informe, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(informe, indent=2, ensure_ascii=False))
    if errores:
        print(f"[ui] FALLAN {len(errores)} comprobaciones")
        return 1
    print("[ui] OK: 0 errores de JavaScript y la vista de Operaciones se pinta")
    return 0


if __name__ == "__main__":
    sys.exit(main())
