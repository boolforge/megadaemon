#!/usr/bin/env python3
"""agy_tests/run.py — suite automatizada de pruebas del Language Server.

DOS MUNDOS, SEPARADOS POR DISEÑO
=================================
* **LOCAL** (por defecto): todo contra el servidor local `fake_cloudcode`.
  Cero tráfico a Google. Determinista y rápido. Es el 95% de la suite.
  Incluye el ensayo del forwarder (T13-T16): allowlist, cadencia, tope y
  registro se validan contra el servidor fake, sin salir a la red.

* **ONLINE** (opt-in explícito, `--online`): usa la cuenta real del usuario.
  Aquí NO se sondea ni se barre nada. Se abre **una sola sesión** del LS real
  y el tráfico lo produce el LS con su propio User-Agent, su OAuth y su TLS:
  no se falsifica ninguna identidad ni se reenvían peticiones ajenas. Entre el
  LS y Google hay un forwarder local (`online_forwarder.mjs`) que:
    - deja pasar SÓLO rutas `/v1internal:*` (todo lo demás se bloquea en local),
    - pone ritmo humano al envío (intervalo mínimo con jitter, serie),
    - impone un tope duro de peticiones por ejecución,
    - para en seco si Google responde 401/403/429/5xx.
  Lo que se mide y se reporta es el tráfico REAL, no un simulacro.

MEDIDA DE CADENCIA (para que la carga sea indistinguible de uso normal):
  * 1 petición cada vez, nunca en paralelo.
  * intervalo mínimo entre peticiones (--min-interval, por defecto 20 s)
    con jitter uniforme de ±30%.
  * tope duro de peticiones por ejecución (--max-requests, por defecto 30).
  * ante 429/5xx: se abandona la sesión en seco (no hay reintentos).
  * registro en JSONL de cada petición (método, path, código, latencia).

USO
    python3 tools/agy_tests/run.py                 # local
    python3 tools/agy_tests/run.py --online --min-interval 25 --max-requests 10
    python3 tools/agy_tests/run.py --json /tmp/resultado.json
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import random
import re
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = pathlib.Path("/workspace/antigravity")
HARNESS = ROOT / "tools" / "agy_harness"
OUTDIR = ROOT / "recon" / "testruns"
# The ADC lives on a PERSISTENT site and with 0600 permissions. The attachments of
# /workspace/attachments/ are ephemeral: if the ADC is only there, the first day
# sin adjuntos no se puede acuñar token.
TOKEN_ADC = os.environ.get(
    "AGY_ADC", "/workspace/md-secrets/agy-auth/application_default_credentials.json")

# Surface measured on 2026-11-26 driving the real LS against the server
# local. It is used as an expectation: if the LS calls something new, the suite will
# detecta y lo reporta en vez de fallar en silencio.
EXPECTED_RPCS = [
    "v1internal:loadCodeAssist",
    "v1internal:listExperiments",
    "v1internal:fetchAvailableModels",
    "v1internal:fetchUserInfo",
]
EXPECTED_UA = "antigravity/hub/2.4.1"


class Result:
    def __init__(self, name, ok, detail="", evidence="", skipped=False):
        self.name, self.ok, self.detail, self.evidence = name, ok, detail, evidence
        # `skipped` = the test CANNOT be run by the environment (e.g. not
        # there is a credential), not because of a defect in the code.  A "skip" is NOT a
        # fallo: se cuenta aparte para que un 7/16 por credencial revocada no
        # read as "the code is broken".
        self.skipped = skipped

    def as_dict(self):
        return {"test": self.name, "ok": self.ok, "detail": self.detail,
                "evidence": self.evidence, "skipped": self.skipped}


def free_port() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def read_capture(path):
    reqs, resps = [], []
    if not path.exists():
        return reqs, resps
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            r = json.loads(line)
        except Exception:
            continue
        if r.get("kind") == "request":
            reqs.append(r)
        elif r.get("kind") == "response":
            resps.append(r)
    return reqs, resps


def run_ls(port, token_file, timeout=55, extra=None, home=None):
    """Arranca el LS real contra el servidor local y devuelve (rc, log, capture)."""
    OUTDIR.mkdir(parents=True, exist_ok=True)
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    cap = OUTDIR / ("capture_%s.jsonl" % stamp)
    log = OUTDIR / ("ls_%s.log" % stamp)
    home_dir = pathlib.Path(home or (OUTDIR / "home"))
    if home_dir.exists():
        shutil.rmtree(home_dir, ignore_errors=True)
    home_dir.mkdir(parents=True, exist_ok=True)
    cmd = ["bash", str(HARNESS / "launch_ls.sh"), "--port", str(port),
           "--timeout", str(timeout), "--out", str(cap), "--log", str(log),
           "--home", str(home_dir)]
    if token_file:
        cmd += ["--token-file", token_file]
    if extra:
        cmd += ["--extra", extra]
    env = dict(os.environ)
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout + 60, env=env)
    return p.returncode, log.read_text(encoding="utf-8", errors="replace"), cap


def mint_token(dest: pathlib.Path):
    """Acuña un token real en un fichero (nunca imprime el token)."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    r = subprocess.run([sys.executable, str(ROOT / "tools" / "agy_auth.py"), "mint",
                        "--adc", TOKEN_ADC, "--install", "--token-path", str(dest)],
                       capture_output=True, text=True, timeout=90)
    return r.returncode == 0, (r.stdout or "")[:400]


# ----------------------------------------------------------------------
# pruebas locales
# ----------------------------------------------------------------------
def test_local(results, token_file):
    port = free_port()
    rc, log, cap = run_ls(port, token_file, timeout=55)
    reqs, resps = read_capture(cap)
    rpcs = [r.get("rpc") for r in reqs]
    # MEASURED: the LS does NOT issue a request if the token is not real (it says
    # "You are not logged into Antigravity").  Without a credential, the evidence that
    # They depend on traffic and cannot be executed: they are marked as SKIP with the
    # reason, not as a code failure.
    sin_credencial = token_file is None and not reqs
    MOTOR = ("sin credencial: el LS no emite peticiones (token no real o "
             "refresh_token revocado: invalid_grant)")

    results.append(Result(
        "T01 el LS arranca y se inicializa",
        "initialized server successfully" in log or "Starting language server process" in log,
        "rc=%s" % rc,
        "log=%s" % log))

    results.append(Result(
        "T02 handshake de autenticacion completo",
        all(r in rpcs for r in EXPECTED_RPCS),
        MOTOR if (sin_credencial and not rpcs) else "rpcs=%s" % rpcs,
        "capture=%s" % cap, skipped=sin_credencial and not rpcs))

    results.append(Result(
        "T03 cada peticion lleva Authorization Bearer",
        bool(reqs) and all(r.get("has_authorization") for r in reqs),
        MOTOR if (sin_credencial and not reqs)
        else "%d/%d con Authorization" % (sum(1 for r in reqs if r.get("has_authorization")), len(reqs)),
        "", skipped=sin_credencial and not reqs))

    results.append(Result(
        "T04 User-Agent real del cliente (no falsificado)",
        bool(reqs) and all((r.get("user_agent") or "").startswith(EXPECTED_UA) for r in reqs),
        MOTOR if (sin_credencial and not reqs)
        else "UA=%s" % (reqs[0].get("user_agent") if reqs else None),
        "", skipped=sin_credencial and not reqs))

    # Formas MEDIDAS el 2026-11-26 conduciendo el LS real:
    #   loadCodeAssist      {"metadata":{"ideType":"ANTIGRAVITY"}}
    #   listExperiments     {"project":"<id>","metadata":{"updateChannel":"stable"}}
    #   fetchUserInfo       {"project":"<id>"}
    #   fetchAvailableModels{"project":"<id>"}
    #   buildWithGooglePlugins  GET ?page_size=1000 (sin cuerpo)
    EXPECTED_BODY = {
        "v1internal:loadCodeAssist": lambda b: b.get("metadata", {}).get("ideType") == "ANTIGRAVITY",
        "v1internal:listExperiments": lambda b: b.get("metadata", {}).get("updateChannel") == "stable"
                                          and "project" in b,
        "v1internal:fetchUserInfo": lambda b: "project" in b,
        "v1internal:fetchAvailableModels": lambda b: "project" in b,
    }
    bad = []
    checked = 0
    for r in reqs:
        rpc = r.get("rpc")
        bj = r.get("body_json")
        rule = EXPECTED_BODY.get(rpc)
        if rule is None:
            continue
        checked += 1
        if not isinstance(bj, dict) or not rule(bj):
            bad.append("%s:%s" % (rpc, json.dumps(bj)[:60]))
    results.append(Result(
        "T05 el cuerpo JSON tiene la forma medida de cada RPC",
        bool(reqs) and not bad,
        MOTOR if (sin_credencial and not reqs)
        else "verificados=%d malformados=%s" % (checked, bad[:3]),
        "", skipped=sin_credencial and not reqs))

    # The project of the following calls is taken from the response of
    # servidor: cadena causal medible.
    proj = None
    for r in reqs:
        bj = r.get("body_json") or {}
        if isinstance(bj, dict) and bj.get("project"):
            proj = bj["project"]
            break
    results.append(Result(
        "T05b el project encadenado viene de la respuesta de loadCodeAssist",
        proj == "local-harness-project",
        MOTOR if (sin_credencial and not reqs) else "project=%s" % proj,
        "", skipped=sin_credencial and not reqs))

    results.append(Result(
        "T06 el servidor responde 200 a todos los RPC",
        bool(resps) and all(x.get("status") == 200 for x in resps),
        MOTOR if (sin_credencial and not resps)
        else "codigos=%s" % sorted({x.get("status") for x in resps}),
        "", skipped=sin_credencial and not resps))

    # estado en disco
    home = pathlib.Path(OUTDIR / "home")
    state = home / ".gemini" / "antigravity"
    pbtxt = state / "antigravity_state.pbtxt"
    db = state / "conversation_summaries.db"
    results.append(Result(
        "T07 el LS escribe antigravity_state.pbtxt",
        pbtxt.exists() and pbtxt.stat().st_size > 0,
        MOTOR if sin_credencial
        else "%s (%d B)" % (pbtxt, pbtxt.stat().st_size if pbtxt.exists() else -1),
        "", skipped=sin_credencial))
    results.append(Result(
        "T08 el LS escribe conversation_summaries.db",
        db.exists() and db.stat().st_size > 0,
        MOTOR if sin_credencial
        else "%s (%d B)" % (db, db.stat().st_size if db.exists() else -1),
        "", skipped=sin_credencial))

    # esquema SQLite medido
    cols = []
    if db.exists():
        try:
            import sqlite3
            c = sqlite3.connect("file:%s?mode=ro" % db, uri=True)
            cols = [d[1] for d in c.execute("PRAGMA table_info(conversation_summaries)")]
            c.close()
        except Exception as e:
            cols = ["error:%s" % e]
    resultados_schema = {
        "T09 el esquema SQLite es el medido (21 columnas, battle_id presente)":
            len(cols) == 21 and "battle_id" in cols and "winning_conversation_id" in cols,
    }
    for k, v in resultados_schema.items():
        results.append(Result(k, v,
                               MOTOR if sin_credencial else "columnas=%d" % len(cols),
                               ",".join(cols[:8]), skipped=sin_credencial))

    # tokenless LS should NOT call the API
    port2 = free_port()
    rc2, log2, cap2 = run_ls(port2, None, timeout=40)
    reqs2, _ = read_capture(cap2)
    results.append(Result(
        "T10 sin token el LS no emite peticiones a la API",
        len(reqs2) == 0 and "not logged into Antigravity" in log2,
        "peticiones=%d" % len(reqs2),
        ""))

    # el capture es reutilizable e integro
    ok_jsonl = True
    for line in cap.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.strip():
            try:
                json.loads(line)
            except Exception:
                ok_jsonl = False
    results.append(Result(
        "T11 el capture es JSONL integro y reutilizable",
        ok_jsonl and bool(reqs),
        MOTOR if (sin_credencial and not reqs) else "lineas=%d" % len(reqs),
        str(cap), skipped=sin_credencial and not reqs))
    return cap


def discover_surface(cap: pathlib.Path):
    """RPCs que el LS llama de verdad (no supuesto)."""
    reqs, _ = read_capture(cap)
    seen, out = set(), []
    for r in reqs:
        m = r.get("rpc")
        if m and m not in seen:
            seen.add(m)
            out.append(m)
    return out


# ----------------------------------------------------------------------
# LOCAL test of the forwarder (does not touch Google at all)
# ----------------------------------------------------------------------
def test_forwarder(results):
    """Valida allowlist, cadencia, tope y registro del forwarder contra el
    server fake local. Es el ensayo del mecanismo ANTES de tocar la red."""
    fake_port, fwd_port = free_port(), free_port()
    while fwd_port == fake_port:
        fwd_port = free_port()
    fwd_log = OUTDIR / "forwarder_selftest.jsonl"
    if fwd_log.exists():
        fwd_log.unlink()
    fake = subprocess.Popen(
        ["node", str(HARNESS / "fake_cloudcode.mjs"), "--port", str(fake_port),
         "--out", str(OUTDIR / "fake_selftest.jsonl"), "--quiet"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fwd = subprocess.Popen(
        ["node", str(HARNESS / "online_forwarder.mjs"), "--port", str(fwd_port),
         "--upstream-base", "http://127.0.0.1:%d" % fake_port,
         "--min-interval", "1", "--max-requests", "3",
         "--out", str(fwd_log), "--quiet"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    codes, outside = [], None
    try:
        time.sleep(1.5)
        for _ in range(5):
            try:
                rq = urllib.request.Request(
                    "http://127.0.0.1:%d/v1internal:loadCodeAssist" % fwd_port,
                    data=b'{"metadata":{"ideType":"ANTIGRAVITY"}}',
                    headers={"Content-Type": "application/json"}, method="POST")
                r = urllib.request.urlopen(rq, timeout=20)
                codes.append(r.status)
            except urllib.error.HTTPError as e:
                codes.append(e.code)
            except Exception as e:
                codes.append("err:%s" % e)
        try:
            r = urllib.request.urlopen("http://127.0.0.1:%d/otra/ruta" % fwd_port, timeout=10)
            outside = r.status
        except urllib.error.HTTPError as e:
            outside = e.code
        except Exception as e:
            outside = "err:%s" % e
    finally:
        for pr in (fwd, fake):
            pr.terminate()
            try:
                pr.wait(timeout=10)
            except Exception:
                pr.kill()

    recs = []
    for line in fwd_log.read_text(encoding="utf-8", errors="replace").splitlines() if fwd_log.exists() else []:
        line = line.strip()
        if line:
            try:
                recs.append(json.loads(line))
            except Exception:
                pass
    fwd_recs = [r for r in recs if r.get("kind") == "forward"]
    blk_recs = [r for r in recs if r.get("kind") == "blocked"]

    results.append(Result(
        "T13 el forwarder bloquea las rutas fuera de /v1internal:*",
        outside == 404,
        "http=%s (debe ser 404, nunca sale a la red)" % outside,
        ""))
    results.append(Result(
        "T14 el forwarder respeta el tope de peticiones",
        codes == [200, 200, 200, 429, 429] and len(fwd_recs) == 3,
        "codigos=%s real=%d" % (codes, len(fwd_recs)),
        ""))
    results.append(Result(
        "T15 el registro del forwarder es JSONL integro y trazable",
        bool(recs) and all(r.get("kind") in
                           ("forward", "blocked", "pace", "abort_trigger", "error", "shutdown")
                           for r in recs),
        "registros=%d (reenviadas=%d bloqueadas=%d)" % (len(recs), len(fwd_recs), len(blk_recs)),
        str(fwd_log)))
    results.append(Result(
        "T16 el forwarder nunca registra el valor del Authorization",
        all("authorization" not in str(r.get("auth_len", "")) and "auth_present" in r
            for r in fwd_recs) and all("Bearer" not in json.dumps(r) for r in recs),
        "sólo metadatos (auth_present/auth_len)",
        ""))
    return fwd_log


# ----------------------------------------------------------------------
# pruebas online (prudentes)
# ----------------------------------------------------------------------
def test_online(results, min_interval, max_requests):
    """UNA sesion real del LS, con cadencia, tope y parada automatica.

    El trafico lo produce el LS real (su User-Agent, su OAuth, su TLS): no se
    falsifica ninguna identidad. El forwarder solo hace tres cosas: dejar pasar
    unicamente rutas /v1internal:*, poner ritmo humano al envio y cortar en
    seco si Google responde 401/403/429/5xx."""
    print("\n[ONLINE] cuenta real del usuario. Cadencia: 1 peticion cada ~%ds, "
          "tope %d, serie, allowlist /v1internal:*, parada automatica.\n"
          % (min_interval, max_requests))
    token_file = OUTDIR / "online-token.json"
    ok, info = mint_token(token_file)
    if not ok:
        results.append(Result("O00 se puede acuñar un token real", False, info))
        return
    results.append(Result("O00 se puede acuñar un token real", True,
                           "acuinado (valores no impresos)"))

    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    fwd_log = OUTDIR / ("online_forward_%s.jsonl" % stamp)
    ls_log = OUTDIR / ("ls_online_%s.log" % stamp)
    port = free_port()
    budget = max(120, min_interval * (max_requests + 2) + 90)
    cmd = ["bash", str(HARNESS / "launch_ls_online.sh"), "--port", str(port),
           "--timeout", str(budget), "--token-file", str(token_file),
           "--min-interval", str(min_interval), "--max-requests", str(max_requests),
           "--out", str(ls_log), "--home", str(OUTDIR / "home-online"),
           "--forward-log", str(fwd_log)]
    try:
        subprocess.run(cmd, capture_output=True, text=True, timeout=budget + 120)
    except subprocess.TimeoutExpired:
        results.append(Result("O01 el LS arranca y sale contra el endpoint real", False,
                               "timeout de la sesion online"))

    recs = []
    if fwd_log.exists():
        for line in fwd_log.read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if line:
                try:
                    recs.append(json.loads(line))
                except Exception:
                    pass
    fwd_recs = [r for r in recs if r.get("kind") == "forward"]
    blk_recs = [r for r in recs if r.get("kind") == "blocked"]
    abort = [r for r in recs if r.get("kind") == "abort_trigger"]
    ls_text = ls_log.read_text(encoding="utf-8", errors="replace") if ls_log.exists() else ""
    statuses = [r.get("status") for r in fwd_recs]

    results.append(Result(
        "O01 el LS sale de verdad al endpoint real de Google",
        len(fwd_recs) > 0,
        "peticiones reales=%d (no simuladas)" % len(fwd_recs),
        "log=%s" % ls_log))
    results.append(Result(
        "O02 toda peticion real es un RPC /v1internal:*",
        all((r.get("path") or "").startswith("/v1internal:") for r in fwd_recs),
        "rutas=%s" % sorted({(r.get("path") or "").split("?")[0] for r in fwd_recs}),
        ""))
    results.append(Result(
        "O03 el tope de peticiones se respeta",
        len(fwd_recs) <= max_requests,
        "reenviadas=%d <= %d (bloqueadas en local=%d)" % (len(fwd_recs), max_requests, len(blk_recs)),
        ""))
    results.append(Result(
        "O04 el LS se autentica contra Google (Auth succeeded)",
        "Auth succeeded" in ls_text,
        "",
        ""))
    results.append(Result(
        "O05 ninguna peticion real va sin Authorization",
        bool(fwd_recs) and all(r.get("auth_present") for r in fwd_recs),
        "%d/%d con Authorization" % (sum(1 for r in fwd_recs if r.get("auth_present")),
                                      len(fwd_recs)),
        ""))
    results.append(Result(
        "O06 el User-Agent es el del cliente real (no falsificado)",
        bool(fwd_recs) and all((r.get("user_agent") or "").startswith(EXPECTED_UA)
                               for r in fwd_recs),
        "UA=%s" % (fwd_recs[0].get("user_agent") if fwd_recs else None),
        ""))
    results.append(Result(
        "O07 Google no respondio 401/403/429/5xx",
        not abort and not any(s in (401, 403, 429) or (s or 0) >= 500 for s in statuses),
        "codigos=%s%s" % (statuses, " (parada automatica)" if abort else ""),
        ""))
    results.append(Result(
        "O08 nada salio por una ruta fuera de la allowlist",
        all((r.get("path") or "").startswith("/v1internal:") for r in fwd_recs),
        "bloqueadas en local=%d" % len(blk_recs),
        ""))
    results.append(Result(
        "O09 el registro del trafico real queda en disco",
        fwd_log.exists() and len(fwd_recs) > 0,
        str(fwd_log),
        ""))


# ----------------------------------------------------------------------
def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--online", action="store_true",
                    help="ejecuta ademas las pruebas contra la API real (prudentes)")
    ap.add_argument("--min-interval", type=int, default=20)
    ap.add_argument("--max-requests", type=int, default=30)
    ap.add_argument("--json", default=str(OUTDIR / "resultado.json"))
    ap.add_argument("--keep", action="store_true", help="no borra el HOME de pruebas")
    a = ap.parse_args()

    OUTDIR.mkdir(parents=True, exist_ok=True)
    results = []
    token_file = OUTDIR / "token.json"
    ok, info = mint_token(token_file)
    if not ok:
        print("AVISO: no se pudo acuñar token (%s); las pruebas de auth van a fallar" % info)

    print("== pruebas LOCALES (servidor local, cero trafico a Google) ==")
    cap = test_local(results, str(token_file) if ok else None)
    surface = discover_surface(cap)
    print("\nsuperficie RPC descubierta (medida, no supuesta):")
    for m in surface:
        print("   ", m)

    print("\n== ensayo LOCAL del forwarder (allowlist, cadencia, tope) ==")
    test_forwarder(results)

    if a.online:
        test_online(results, a.min_interval, a.max_requests)

    if not a.keep:
        shutil.rmtree(OUTDIR / "home", ignore_errors=True)

    # PASS / SKIP / FAIL no se solapan:
    # PASS = the test was run and went well (even if the reason is
    #          entorno, si se pudo ejecutar, se cuenta como PASS);
    #   SKIP = no se pudo ejecutar por el entorno (no es un defecto);
    #   FAIL = se ejecuto y salio mal (esto SI es un defecto).
    passed = sum(1 for r in results if r.ok)
    skipped = sum(1 for r in results if r.skipped and not r.ok)
    print("\n== resultado: %d/%d (%d skip por entorno) ==" %
          (passed, len(results) - skipped, skipped))
    if skipped:
        motivos = {r.detail for r in results if r.skipped and not r.ok}
        print("AVISO: %d prueba(s) no se pudieron ejecutar por el ENTORNO "
              "(no es un defecto del codigo):" % skipped)
        for m in motivos:
            print("       %s" % m[:96])
    for r in results:
        marca = "OK  " if r.ok else ("SKIP" if r.skipped else "FALLA")
        print("  %s %-62s %s" % (marca, r.name[:62], r.detail[:60]))
    pathlib.Path(a.json).write_text(json.dumps(
        {"results": [r.as_dict() for r in results], "surface": surface,
         "online": a.online, "passed": passed, "skipped": skipped,
         "total": len(results)},
        ensure_ascii=False, indent=1), encoding="utf-8")
    print("informe: %s" % a.json)
    # A SKIP is not a bug: exit code 0 means "nothing broken."
    return 0 if all(r.ok or r.skipped for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
