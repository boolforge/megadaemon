#!/usr/bin/env python3
"""Measures the card of the login of the native apps in a REAL browser.

WHAT IT MEASURES
-----------------
  1. Zero JavaScript errors (console + exceptions) while the card is painted.
  2. Zero duplicated ids in the DOM.
  3. The card PAINTS: one row per recipe of the daemon (ChatGPT, MiniMax,
     Manus...), with the package, the state on the phone and the actions.
  4. The account is shown as its FINGERPRINT only: the address of the owner
     never reaches the DOM.
  5. The button of the app issues POST /api/login with {app, email, dry_run}:
     dry_run=true for the preview and dry_run=false for the real sign in.
  6. The result of the call is painted (the state, the fingerprint, the steps).

TWO MODES
---------
  * --stub (the default): a stub daemon answers the routes of the UI with
    canned data.  It measures the CLIENT (the code that paints and the calls
    that it issues).  It does NOT measure the daemon.
  * --url URL: the REAL daemon (the job `ui-chromium` of the CI).  It
    measures the same things against the real binary.

WHY IT EXISTS
-------------
  The UI of the cockpit is a giant HTML file that travels INSIDE the binary:
  no `cargo test` compiles it.  A JavaScript error, a duplicated id or a
  button that does not call the API only show up in the browser, in front of
  the owner.  This script is the measurement of that card.

HOW IT IS USED
--------------
  # against the real daemon (the CI job `ui-chromium`):
  python3 tools/medir-ui-oauth.py --url http://127.0.0.1:3999 --out /tmp/ui-shots

  # against the stub (no daemon needed):
  python3 tools/medir-ui-oauth.py --stub --out /tmp/ui-shots
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import socket
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

try:
    from playwright.sync_api import sync_playwright
except ImportError:  # pragma: no cover
    print("MISSING playwright: pip install playwright && playwright install chromium")
    sys.exit(2)


# ── The canned data of the stub ────────────────────────────────────────────
def sha16(texto: str) -> str:
    """The fingerprint of the daemon: the first 16 hexadecimal characters."""
    return hashlib.sha256(texto.strip().lower().encode("utf-8")).hexdigest()[:16]


CUENTAS = [
    "owner@example.com",
    "second@example.com",
]


def mascara(email: str) -> str:
    """The masked label of the account (the daemon never sends it in clear)."""
    local, _, domain = email.partition("@")
    return (local[:1] + "***@" + domain) if local else ("***@" + domain)


RECETAS = [
    ("gemini", "Google Gemini", "com.google.android.apps.bard", True),
    ("chatgpt", "ChatGPT", "com.openai.chatgpt", True),
    ("claude", "Claude", "com.anthropic.claude", True),
    ("kimi", "Kimi", "com.moonshot.kimichat", True),
    ("grok", "Grok", "ai.x.grok", True),
    ("minimax", "MiniMax", "com.minimax.ai", True),
    ("manus", "Manus", "", False),
]

INSTALADAS = ["gemini", "chatgpt", "claude", "kimi", "grok", "minimax"]

REGLAS = [
    "a password or a 2FA code is NEVER typed: the automation stops and reports it",
    "nothing is sent to any service: the commands of the driver are a closed list",
    "the account is the one that is configured, never a guessed one",
    "every step is logged without secrets (the codes and the tokens are masked)",
]


def estado_canned() -> dict:
    """The answer of GET /api/login/estado (the shape of the real daemon)."""
    return {
        "ok": True,
        "apps": [
            {
                "app": app,
                "label": label,
                "package": pkg,
                "package_verified": verificado,
                "verified": False,
                "steps": [{"type": "launch", "description": "open the app"}] * 12,
                "note": "",
            }
            for (app, label, pkg, verificado) in RECETAS
        ],
        "installed": INSTALADAS,
        "accounts": [
            {
                "id": email,
                "kind": "email",
                "label": mascara(email),
                "fingerprint": sha16(email),
            }
            for email in CUENTAS
        ],
        "account": {
            "id": CUENTAS[0],
            "kind": "email",
            "label": mascara(CUENTAS[0]),
            "fingerprint": sha16(CUENTAS[0]),
        },
        "accounts_rejected": [],
        "rules": REGLAS,
    }


def login_canned(cuerpo: dict) -> dict:
    """The answer of POST /api/login (the shape of the real daemon)."""
    app = cuerpo.get("app", "")
    email = cuerpo.get("email", "")
    if not email:
        return {
            "ok": False,
            "error": "no_account",
            "detail": "write the email of the owner in <state_dir>/login-account or pass it in the call",
        }
    cuenta = {"service": app, "id": email, "kind": "email", "label": mascara(email), "fingerprint": sha16(email)}
    if cuerpo.get("dry_run"):
        return {
            "ok": True,
            "dry_run": True,
            "app": app,
            "package": next((p for (a, _l, p, _v) in RECETAS if a == app), ""),
            "verified": False,
            "account": cuenta,
            "steps": [
                {"description": "open the app", "commands": ["am start -n " + app]},
                {"description": "wait for the sign in button", "commands": ["uiautomator dump"]},
            ],
            "note": "",
        }
    return {
        "ok": True,
        "app": app,
        "state": "Ok",
        "steps": 2,
        "error": None,
        "account": cuenta,
        "log": [
            {"step": "1", "event": "launch", "detail": "the app is open"},
            {"step": "2", "event": "harvest", "detail": "the session is harvested"},
        ],
        "harvest": {"cookies": 0},
    }


# ── The stub daemon ────────────────────────────────────────────────────────
class Stub:
    """The stub daemon: it answers the routes of the UI with canned data."""

    def __init__(self, raiz: Path):
        self.raiz = raiz
        self.html = (raiz / "web" / "cockpit_v2.html").read_text(encoding="utf-8")
        self.css = (raiz / "web" / "webui_v2.css").read_text(encoding="utf-8")
        self.catalogo = json.loads((raiz / "i18n" / "en.json").read_text(encoding="utf-8"))
        self.posts: list[dict] = []

    def ruta(self, path: str, metodo: str = "GET", crudo: bytes = b""):
        p = path.split("?", 1)[0]
        if p in ("/v2", "/v2/", "/", "/index.html"):
            return 200, "text/html; charset=utf-8", self.html.encode("utf-8")
        if p.endswith("webui_v2.css"):
            return 200, "text/css; charset=utf-8", self.css.encode("utf-8")
        if p == "/api/v2/i18n":
            return 200, "application/json", json.dumps({"ok": True, "locale": "en", "catalog": self.catalogo}).encode("utf-8")
        if p == "/api/login/estado":
            return 200, "application/json", json.dumps(estado_canned()).encode("utf-8")
        if p == "/api/login":
            try:
                cuerpo = json.loads(crudo.decode("utf-8") or "{}")
            except Exception:
                cuerpo = {}
            self.posts.append({"path": p, "body": cuerpo})
            return 200, "application/json", json.dumps(login_canned(cuerpo)).encode("utf-8")
        if p == "/api/v2/eventos":
            return 200, "text/event-stream", b": stream\n\n"
        if p == "/api/v2/credenciales":
            return 200, "application/json", json.dumps({"drive": {"estado": "ok", "cuenta": "owner"}, "github": {"estado": "ok", "cuenta": "owner"}}).encode("utf-8")
        return 200, "application/json", b"{}"


def make_handler(stub: Stub):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_args):  # silence
            pass

        def _responder(self, metodo: str, crudo: bytes = b""):
            code, tipo, cuerpo = stub.ruta(self.path, metodo, crudo)
            self.send_response(code)
            self.send_header("Content-Type", tipo)
            self.send_header("Content-Length", str(len(cuerpo)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            if metodo != "HEAD":
                self.wfile.write(cuerpo)

        def do_GET(self):
            self._responder("GET")

        def do_POST(self):
            largo = int(self.headers.get("Content-Length", "0") or 0)
            crudo = self.rfile.read(largo) if largo else b""
            self._responder("POST", crudo)

        def do_HEAD(self):
            self._responder("HEAD")

    return Handler


def puerto_libre() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


# ── The measurement ────────────────────────────────────────────────────────
def medir(base: str, out: Path, timeout: int, stub: Stub | None, signin: bool = True) -> tuple[dict, list[str]]:
    errores: list[str] = []
    avisos: list[str] = []
    llamadas: list[dict] = []
    out.mkdir(parents=True, exist_ok=True)

    with sync_playwright() as pw:
        navegador = pw.chromium.launch(args=["--no-sandbox"])
        ctx = navegador.new_context(viewport={"width": 412, "height": 915}, device_scale_factor=2)
        pagina = ctx.new_page()

        pagina.on("console", lambda m: errores.append("console." + m.type + ": " + m.text) if m.type == "error" else None)
        pagina.on("pageerror", lambda e: errores.append("pageerror: " + str(e)))

        def al_pedir(req):
            if req.method == "POST" and "/api/login" in req.url:
                try:
                    llamadas.append({"url": req.url, "body": req.post_data})
                except Exception:
                    llamadas.append({"url": req.url, "body": None})

        pagina.on("request", al_pedir)

        url = base.rstrip("/") + "/v2"
        pagina.goto(url, wait_until="domcontentloaded", timeout=timeout * 1000)
        pagina.wait_for_timeout(1500)

        # ── the phone view (the card lives there) ──────────────────────────
        if pagina.locator("#tab-seccion-movil").count():
            pagina.click("#tab-seccion-movil")
        pagina.wait_for_timeout(2000)

        # ── 1) the card exists and paints the recipes ─────────────────────
        if not pagina.locator("#login-apps").count():
            errores.append("the card of the login of the native apps does not exist (#login-apps)")
            return ({"errores": errores, "avisos": avisos, "llamadas": llamadas}, errores)

        try:
            pagina.wait_for_function(
                "() => { const t = document.querySelector('#login-apps table');"
                " return t && t.querySelectorAll('tbody tr').length > 0; }",
                timeout=timeout * 1000,
            )
        except Exception:
            errores.append("the card of the login painted no recipe of the daemon")

        filas = pagina.eval_on_selector_all("#login-apps tbody tr", "els => els.length")
        if filas < 1:
            errores.append("the card of the login has no rows (" + str(filas) + ")")

        # ── 2) the apps of the root (ChatGPT, MiniMax, Manus) ─────────────
        for app in ("chatgpt", "minimax", "manus"):
            if not pagina.locator('[data-login-app="' + app + '"]').count():
                errores.append("the card of the login has no button for the app " + app)

        # ── 3) the account is shown as its fingerprint ONLY ────────────────
        opciones = pagina.eval_on_selector_all("#login-cuenta option", "els => els.map(e => e.textContent)")
        if not opciones:
            errores.append("the card of the login has no account in the selector")
        for opcion in opciones:
            if "@" in opcion and "*" not in opcion:
                errores.append("the account of the selector shows the address in clear: " + opcion)
        if stub is not None:
            html = pagina.eval_on_selector("body", "e => e.innerHTML")
            for email in CUENTAS:
                if email in html:
                    errores.append("the address of the account reached the DOM: " + email)

        # ── 4) the button issues POST /api/login {app, email, dry_run} ────
        def pulsar(app: str, dry: str):
            pagina.click('[data-login-app="' + app + '"][data-login-dry="' + dry + '"]')
            pagina.wait_for_timeout(1200)

        antes = len(llamadas)
        pulsar("chatgpt", "1")
        if len(llamadas) == antes:
            errores.append("the preview of ChatGPT did not issue POST /api/login")
        else:
            cuerpo = json.loads(llamadas[-1]["body"] or "{}")
            if cuerpo.get("app") != "chatgpt":
                errores.append("the preview of ChatGPT did not name the app: " + json.dumps(cuerpo))
            if cuerpo.get("dry_run") is not True:
                errores.append("the preview did not send dry_run=true: " + json.dumps(cuerpo))
            if not cuerpo.get("email"):
                errores.append("the preview did not send the account: " + json.dumps(cuerpo))

        if signin:
            antes = len(llamadas)
            pulsar("minimax", "0")
            if len(llamadas) == antes:
                errores.append("the sign in of MiniMax did not issue POST /api/login")
            else:
                cuerpo = json.loads(llamadas[-1]["body"] or "{}")
                if cuerpo.get("app") != "minimax":
                    errores.append("the sign in of MiniMax did not name the app: " + json.dumps(cuerpo))
                if cuerpo.get("dry_run") is not False:
                    errores.append("the sign in did not send dry_run=false: " + json.dumps(cuerpo))
        else:
            avisos.append("the real sign in was skipped (--signin 0): the daemon of the CI has no phone")

        # ── 5) the result is painted ──────────────────────────────────────
        pintado = pagina.eval_on_selector("#login-resultado", "e => (e.innerText || '').trim()")
        if not pintado:
            errores.append("the card of the login did not paint the result of the call")
        if stub is not None:
            if sha16(CUENTAS[0]) not in pintado:
                avisos.append("the fingerprint of the account is not in the result: " + pintado[:160])

        # ── 6) the duplicate ids ──────────────────────────────────────────
        ids = pagina.eval_on_selector_all("[id]", "els => els.map(e => e.id)")
        repetidos = sorted({i for i in ids if ids.count(i) > 1})
        if repetidos:
            errores.append("duplicated ids in the DOM: " + str(repetidos))

        pagina.screenshot(path=str(out / "10-login-nativo.png"), full_page=True)
        navegador.close()

    informe = {
        "ok": not errores,
        "modo": "stub" if stub is not None else "daemon real",
        "base": base,
        "errores": errores,
        "avisos": avisos,
        "llamadas": llamadas,
        "capturas": sorted(str(p) for p in out.glob("*.png")),
    }
    return (informe, errores)


def main() -> int:
    ap = argparse.ArgumentParser(description="Measures the login card of the native apps in Chromium")
    ap.add_argument("--url", default="", help="the real daemon (the CI job ui-chromium). Empty = the stub")
    ap.add_argument("--stub", action="store_true", help="the stub daemon (the default when there is no --url)")
    ap.add_argument("--raiz", default="", help="the root of the repository (the UI and the catalog)")
    ap.add_argument("--out", default="/tmp/ui-shots")
    ap.add_argument("--timeout", type=int, default=30)
    ap.add_argument("--informe", default="", help="the file with the measurement (default: stdout)")
    ap.add_argument("--signin", type=int, default=1, help="0 = do not press the real sign in (the daemon of the CI has no phone)")
    args = ap.parse_args()

    raiz = Path(args.raiz) if args.raiz else Path(__file__).resolve().parent.parent
    out = Path(args.out)
    servidor = None
    stub = None
    base = args.url.rstrip("/")

    if not base:
        stub = Stub(raiz)
        puerto = puerto_libre()
        servidor = ThreadingHTTPServer(("127.0.0.1", puerto), make_handler(stub))
        hilo = threading.Thread(target=servidor.serve_forever, daemon=True)
        hilo.start()
        base = "http://127.0.0.1:" + str(puerto)
        print("[ui] the stub daemon is up in " + base)

    try:
        informe, errores = medir(base, out, args.timeout, stub, signin=bool(args.signin))
    finally:
        if servidor is not None:
            servidor.shutdown()

    texto = json.dumps(informe, indent=2, ensure_ascii=False)
    if args.informe:
        Path(args.informe).write_text(texto + "\n", encoding="utf-8")
    print(texto)
    if errores:
        print("[ui] " + str(len(errores)) + " check(s) FAILED")
        return 1
    print("[ui] OK: the card of the login of the native apps paints and calls the API")
    return 0


if __name__ == "__main__":
    sys.exit(main())
