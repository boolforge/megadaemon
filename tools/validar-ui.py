#!/usr/bin/env python3
"""Valida la UI v2 del cockpit en Chromium headless.

POR QUÉ EXISTE
--------------
La UI del cockpit es un fichero HTML gigante (`web/cockpit_v2.html`) que se
sirve **embebido en el binario** y también desde disco.  Un error de JS en
ese fichero no lo ve ningún `cargo test`: el HTML no se compila.  Antes de
este script, un `id` duplicado o un `data-goto` que apuntaba a una vista
inexistente sólo se descubrían **en el móvil**, en la UI, delante del
usuario.

MEASURED (2026-12-01): la barra de navegación tenía 19 pestañas y una estaba
DUPLICADA (`tab-antigravity` dos veces, con el mismo `id`) ⇒ HTML inválido y
dos pestañas que iban a la misma vista.  Este script lo detecta (ids
duplicados) y además comprueba que **toda** vista sigue siendo alcanzable.

QUÉ COMPRUEBA
-------------
  1. Cero errores de JavaScript (console + excepciones de página).
  2. Cero `id` duplicados en el DOM.
  3. Todo `data-goto` apunta a una vista que EXISTE (`#view-<id>`).
  4. La barra tiene 5 SECCIONES y son 5 secciones DISTINTAS.
  5. La sub-navegación lista TODAS las vistas del documento (no se pierde
     ninguna al reorganizar la navegación).
  6. La vista Móvil (credenciales de Drive y GitHub, rescate y
     mantenimiento) se pinta con los datos del daemon y tiene el selector de
     `redirect_uri` — es la que resuelve el "renovar el token desde la web"
     sin scripts.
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
import sys
from pathlib import Path

try:
    from playwright.sync_api import sync_playwright
except ImportError:  # pragma: no cover
    print("FALTA playwright: pip install playwright && playwright install chromium")
    sys.exit(2)


SECCIONES = ["estado", "enjambre", "agente", "movil", "tools"]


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

        # ── 2) The app must paint the header (MEDIDO 2026-12-01: UI text is English now)
        try:
            pagina.wait_for_function(
                "() => { const c = document.querySelector('#chip-auth');"
                " return c && c.textContent && c.textContent.indexOf('session') >= 0; }",
                timeout=args.timeout * 1000,
            )
        except Exception:
            avisos.append("the session chip did not reach 'session: ok' (is the daemon up?)")

        # ── 3) ids duplicados (HTML inválido) ────────────────────────────────
        ids = pagina.eval_on_selector_all("[id]", "els => els.map(e => e.id)")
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

        # ── 5) la barra: 5 secciones, 5 secciones DISTINTAS ───────────────────
        barra = pagina.eval_on_selector_all(
            ".tabbar__btn", "els => els.map(e => e.getAttribute('data-section'))"
        )
        if len(barra) != len(SECCIONES):
            errores.append(f"la barra tiene {len(barra)} secciones (se esperaban {len(SECCIONES)})")
        if len(set(barra)) != len(barra):
            errores.append(f"la barra repite sección: {barra}")

        # ── 6) la sub-navegación lista TODAS las vistas ──────────────────────
        subnav = pagina.eval_on_selector_all(
            ".subnav__btn", "els => els.map(e => e.getAttribute('data-view'))"
        )
        if len(set(subnav)) != len(subnav):
            errores.append(f"la sub-navegación repite vista: {subnav}")
        todas = pagina.eval_on_selector_all(
            "section.view", "els => els.map(e => e.id.replace(/^view-/, ''))"
        )
        sin_pulgar = sorted(set(todas) - set(subnav))
        if sin_pulgar:
            errores.append(f"vistas inalcanzables (no están en la sub-navegación): {sin_pulgar}")
        pagina.screenshot(path=str(out / "02-subnav.png"))

        # ── 7) la vista Móvil se pinta con datos reales ──────────────────────
        pagina.click("#tab-seccion-movil")
        pagina.wait_for_timeout(2500)
        try:
            pagina.wait_for_function(
                "() => { const d = document.querySelector('#movil-drive-estado');"
                " return d && d.textContent.trim().length > 0; }",
                timeout=args.timeout * 1000,
            )
        except Exception:
            errores.append("la vista Móvil no pintó el estado de Drive")

        drive_txt = pagina.eval_on_selector("#movil-drive-estado", "e => e.textContent") or ""
        gh_txt = pagina.eval_on_selector("#movil-github-estado", "e => e.textContent") or ""
        if not drive_txt.strip():
            errores.append(f"la vista Móvil no pintó la credencial de Drive: {drive_txt[:120]!r}")
        if not gh_txt.strip():
            errores.append(f"la vista Móvil no pintó el token de GitHub: {gh_txt[:120]!r}")
        # El selector de `redirect_uri` (MEASURED 2026-12-01: Google exige que
        # coincida EXACTAMENTE ⇒ tiene que haber más de uno).
        opciones = pagina.eval_on_selector_all(
            "#drive-redirect option", "els => els.map(e => e.value)"
        )
        if len(opciones) < 2:
            errores.append(f"el selector de redirect_uri no ofrece candidatos: {opciones}")
        if not pagina.locator("#btn-drive-autorizar").count():
            errores.append("no está el botón de obtener la URL de autorización")
        pagina.screenshot(path=str(out / "03-movil-movil.png"), full_page=True)

        # ── 8) LAS VISTAS NUEVAS: API, Config y Logs ─────────────────────────
        # MEASURED (2026-12-02): el explorador de la API, el editor gráfico de
        # la configuración y la descarga del log son la respuesta a las quejas
        # del jefe ("88 rutas v1 huérfanas y ¿por qué dos APIs?", "el editor
        # sólo expone 5 claves y no hay export", "THE LOG VIEWER SUCKS").
        # Aquí se comprueba que PINTA y que FUNCIONA (no sólo que el botón
        # existe): con el navegador delante, no con la vista cerrada.
        # MEASURED (2026-12-02): the sub-navigation only shows the views
        # of the ACTIVE section (that is the design: the bar is not a list
        # of twenty destinations).  The API view lives in the "Status"
        # section, so the test has to come back to it like a user does.
        pagina.click("#tab-seccion-estado")
        pagina.wait_for_timeout(1500)
        pagina.click("#tab-api")
        pagina.wait_for_timeout(2000)
        filas = pagina.eval_on_selector_all("#api-tabla tbody tr", "els => els.length")
        if filas < 2:
            errores.append(f"la vista API no pintó las rutas ({filas} filas)")
        explicacion = pagina.eval_on_selector("#api-explicacion", "e => e.textContent.trim()")
        if not explicacion:
            errores.append("la vista API no explica por qué hay dos APIs")
        pagina.fill("#api-buscar", "/api/v2/config")
        pagina.wait_for_timeout(600)
        filtradas = pagina.eval_on_selector_all("#api-tabla tbody tr", "els => els.length")
        if filtradas == 0 or filtradas >= filas:
            errores.append(f"el filtro de la API no filtra ({filtradas} de {filas} filas)")
        pagina.fill("#api-buscar", "")
        pagina.wait_for_timeout(400)
        # Llamar a una ruta GET tiene que devolver algo (y sin errores de JS).
        pagina.eval_on_selector_all(
            "#api-tabla tbody tr",
            "els => { const bs = els.map(e => e.querySelector('button[data-api-call]'))"
            ".filter(x => x && x.getAttribute('data-api-metodo') === 'GET');"
            " if (bs.length) bs[0].click(); }",
        )
        pagina.wait_for_timeout(1500)
        salida = pagina.eval_on_selector("#api-salida", "e => e.textContent.trim()")
        if not salida or salida.startswith("ERROR"):
            errores.append(f"llamar a una ruta desde la vista API no devolvió nada: {salida[:120]!r}")
        pagina.screenshot(path=str(out / "05-api.png"), full_page=True)

        pagina.click("#tab-config")
        pagina.wait_for_timeout(2000)
        controles = pagina.eval_on_selector_all(
            "#config-form input, #config-form textarea", "els => els.length"
        )
        if controles < 5:
            errores.append(f"el editor de la configuración no pintó controles ({controles})")
        for ident in ("#config-export", "#config-import", "#config-save"):
            if not pagina.locator(ident).count():
                errores.append(f"falta el botón {ident} en la configuración")
        pagina.screenshot(path=str(out / "06-config.png"), full_page=True)

        pagina.click("#tab-logs")
        pagina.wait_for_timeout(1500)
        if not pagina.locator("#logs-descargar").count():
            errores.append("el visor de logs no tiene el botón de descarga")
        pagina.screenshot(path=str(out / "07-logs.png"), full_page=True)

        # -- 8b) La vista Agent: la cola de trabajos y el digest --------------
        # MEASURED (2026-12-03): el agente lee y conserva las conversaciones
        # y acepta trabajos por API.  Aqui se comprueba que la UI los pinta
        # contra el DAEMON REAL (no contra un mock).
        pagina.click("#tab-seccion-agente")
        pagina.wait_for_timeout(1200)
        pagina.click("#tab-agente")
        # MEASURED (2026-12-03): una lectura puntual miente: el panel se
        # pinta cuando la llamada vuelve.  Se ESPERA a que aparezca.
        try:
            pagina.wait_for_function(
                "() => { const d = document.querySelector('#agente-trabajos');"
                " return d && (d.innerText || '').indexOf('pending') >= 0; }",
                timeout=args.timeout * 1000,
            )
        except Exception:
            panel = pagina.eval_on_selector("#agente-trabajos", "e => (e.innerText || '').trim()")
            errores.append(f"el panel de trabajos no pinto la cola: {panel[:120]!r}")
        if not pagina.locator("#agente-digest").count():
            errores.append("falta el boton de digest en la vista Agent")
        pagina.screenshot(path=str(out / "08-agente-trabajos.png"), full_page=True)

        # ── 9) escritorio ────────────────────────────────────────────────────
        pagina2 = ctx.new_page()
        pagina2.set_viewport_size({"width": 1280, "height": 900})
        pagina2.on("pageerror", lambda e: errores.append(f"pageerror(escritorio): {e}"))
        pagina2.goto(url, wait_until="domcontentloaded", timeout=args.timeout * 1000)
        pagina2.wait_for_timeout(1500)
        if pagina2.locator("#modal.is-open").count() and key:
            pagina2.fill("#api-key-input", key)
            pagina2.click("#modal-ok")
            pagina2.wait_for_timeout(2000)
        pagina2.click("#tab-seccion-movil")
        pagina2.wait_for_timeout(2500)
        pagina2.screenshot(path=str(out / "04-movil-escritorio.png"), full_page=True)

        # ── resumen ──────────────────────────────────────────────────────────
        pagina.click("#tab-seccion-estado")
        pagina.wait_for_timeout(1500)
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
    print("[ui] OK: 0 errores de JavaScript y la vista Móvil se pinta")
    return 0


if __name__ == "__main__":
    sys.exit(main())
