#!/usr/bin/env python3
"""Adversarial test of the REAL daemon: garbage must not kill it.

WHY THIS EXISTS
---------------
This file was "MegaDaemon v6.0 Apex": it probed endpoints of another
product (`/api/ping`, `/api/entropy_scan`, `/api/pattern_scan`,
`/api/locate_roms`, `/api/plugins`...) that THIS daemon has never had.
It was never run by anybody, so it rotted: against the current daemon it
reported 9 false failures and then crashed with a `TypeError`.

WHAT MATTERS HERE
-----------------
The daemon runs on the phone, in front of the user.  The property worth
testing is NOT "does the ROM scanner find patterns" but: **the daemon
survives garbage**.  A malformed body, a wrong type, a huge payload, a
path traversal or 50 parallel requests must produce a clean HTTP error
(never a Rust panic) and the daemon must keep answering afterwards.

HOW IT AUTHENTICATES
--------------------
Every route needs the session token (`X-Seere-Auth-Token`).  The token is
obtained the same way the Web UI gets it: exchange the API key of the
state dir (`<state>/megadaemon_api.key`) at `POST /api/session/exchange`.
The API key is never printed.

USAGE
-----
    python3 tests/adversarial_stress_test.py
    python3 tests/adversarial_stress_test.py --url http://127.0.0.1:3999 \
        --state-dir /tmp/mdstate

EXIT CODE: 0 when the daemon survives everything; 1 when it does not.
"""

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

BASE_URL = os.environ.get("MEGADAEMON_URL", "http://127.0.0.1:3000")
FALLO = 0
# Endpoints that only VALIDATE a body: garbage must be rejected, and none
# of them touches the phone, Drive or the credentials.
POST_FUZZ = [
    "/api/v2/nodes/message",
    "/api/v2/tasks/claim",
    "/api/v2/share/put",
    "/api/v2/prompt_external",
]
PANICO = ("panicked at", "stack backtrace", "RUST_BACKTRACE", "attempt to")


def log_test(nombre, ok, detalles=""):
    global FALLO
    if not ok:
        FALLO += 1
    print(f"{'PASS' if ok else 'FAIL'}  {nombre:<46} {detalles}")


def http(metodo, ruta, cuerpo=None, cabeceras=None):
    """Returns (status, text, latency_ms).  Never raises."""
    t0 = time.time()
    datos = cuerpo.encode("utf-8") if isinstance(cuerpo, str) else cuerpo
    cab = {"Content-Type": "application/json"}
    cab.update(cabeceras or {})
    peticion = urllib.request.Request(f"{BASE_URL}{ruta}", data=datos,
                                      headers=cab, method=metodo)
    try:
        with urllib.request.urlopen(peticion, timeout=15) as resp:
            txt = resp.read().decode("utf-8", "replace")
            return resp.status, txt, (time.time() - t0) * 1000
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", "replace"), (time.time() - t0) * 1000
    except Exception as e:  # connection refused, timeout, reset...
        return 0, str(e), (time.time() - t0) * 1000


def leer_api_key(state_dir: str) -> str:
    """The API key the daemon booted with (0600; it is never printed)."""
    for nombre in ("megadaemon_api.key", "megadaemon_api.keys"):
        p = Path(state_dir) / nombre
        if not p.exists():
            continue
        for linea in p.read_text(encoding="utf-8", errors="replace").splitlines():
            linea = linea.strip()
            if linea and not linea.startswith("#"):
                return linea
    return ""


def sin_panic(texto: str) -> bool:
    """Does the response leak a Rust panic?"""
    return not any(m in texto for m in PANICO)


def test_liveness() -> bool:
    """The daemon answers BEFORE the abuse."""
    st, txt, lat = http("GET", "/health")
    log_test("the daemon is up (/health)", st == 200, f"status={st} {lat:.0f}ms")
    return st == 200


def test_canje(state_dir: str) -> str:
    """Exchange the API key for a session token (the Web UI's own way)."""
    key = leer_api_key(state_dir)
    if not key:
        log_test("session token exchange", False, f"no API key in {state_dir}")
        return ""
    st, txt, _ = http("POST", "/api/session/exchange", json.dumps({"api_key": key}),
                      {"X-API-Key": key})
    try:
        token = json.loads(txt).get("token", "") if st == 200 else ""
    except ValueError:
        token = ""
    log_test("session token exchange", bool(token), f"status={st} token={len(token)} chars")
    return token


def test_fuzz_post(token: str) -> None:
    """Garbage bodies: clean error, never a panic."""
    cuerpos = [
        ("not json at all", "not-json{{{"),
        ("wrong types", json.dumps({"nodo": 12345, "cuerpo": [], "flags": "sí"})),
        ("empty body", ""),
        ("huge body (256 KiB)", "A" * 262144),
        ("deep nesting", "[" * 200 + "]" * 200),
        ("null bytes", '{"nodo": "a\\u0000b"}'),
        ("wrong content type", "plain text"),
    ]
    for ruta in POST_FUZZ:
        for nombre, cuerpo in cuerpos:
            st, txt, _ = http("POST", ruta, cuerpo, {"X-Seere-Auth-Token": token})
            ok = sin_panic(txt) and st != 0
            log_test(f"POST {ruta} ({nombre})", ok, f"status={st}")


def test_fuzz_get(token: str) -> None:
    """Weird URLs: clean error, never a panic."""
    rutas = [
        "/api/v2/dashboard/../../../../etc/passwd",
        "/api/v2/" + "a" * 2000,
        "/api/v2/caf%C3%A9/%E0%A4%A",
        "/api/v2/dashboard?x=%00%ff",
        "/api/v2/'\"><script>",
        "/api/v2/dashboard%2f..%2f..",
    ]
    for ruta in rutas:
        st, txt, _ = http("GET", ruta, None, {"X-Seere-Auth-Token": token})
        ok = sin_panic(txt) and st != 0
        detail = f"status={st}"
        if not ok:
            detail += f" detail={txt[:160]!r}"
        log_test(f"GET {ruta[:38]}", ok, detail)

    st, txt, _ = http("GET", "/api/v2/dashboard?x=" + "9" * 500,
                      None, {"X-Seere-Auth-Token": token})
    log_test("oversized unused dashboard query gets 414", st == 414,
             f"status={st} detail={txt[:160]!r}")


def test_concurrencia(token: str) -> None:
    """50 parallel requests: all answered, the daemon still alive."""
    peticiones = [("GET", "/api/v2/dashboard", None)] * 20
    peticiones += [("POST", "/api/v2/nodes/message", '{"nodo":"x","cuerpo":"y"}')] * 20
    peticiones += [("GET", "/health", None)] * 10
    cab = {"X-Seere-Auth-Token": token}
    with ThreadPoolExecutor(max_workers=16) as pool:
        futuros = [pool.submit(http, m, r, c, cab) for m, r, c in peticiones]
        resultados = [f.result() for f in futuros]
    contestadas = sum(1 for st, _, _ in resultados if st != 0)
    limpias = sum(1 for _, txt, _ in resultados if sin_panic(txt))
    fallidas = [f"{m} {r}: {txt[:80]}" for (m, r, _), (st, txt, _) in zip(peticiones, resultados) if st == 0]
    log_test("concurrency: 50 parallel requests answered",
             contestadas == len(peticiones),
             f"{contestadas}/{len(peticiones)} failures={fallidas[:3]!r}")
    log_test("concurrency: no panic in any answer", limpias == len(resultados),
             f"{limpias}/{len(resultados)}")


def test_supervivencia(token: str) -> None:
    """AFTER the abuse the daemon still answers the API."""
    st, txt, lat = http("GET", "/api/v2/dashboard", None, {"X-Seere-Auth-Token": token})
    log_test("the daemon survived the abuse (/api/v2/dashboard)", st == 200,
             f"status={st} {lat:.0f}ms detail={txt[:160]!r}")
    st2, txt2, _ = http("GET", "/health")
    log_test("the daemon survived the abuse (/health)", st2 == 200,
             f"status={st2} detail={txt2[:160]!r}")


def main() -> int:
    global BASE_URL
    ap = argparse.ArgumentParser(description="Adversarial test of the real daemon")
    ap.add_argument("--url", default=BASE_URL)
    ap.add_argument("--state-dir", default=os.environ.get("MEGADAEMON_STATE_DIR", "/tmp/mdstate"))
    args = ap.parse_args()
    BASE_URL = args.url.rstrip("/")

    print("=" * 78)
    print("ADVERSARIAL TEST OF THE REAL DAEMON (garbage must not kill it)")
    print("=" * 78)
    if not test_liveness():
        print(f"FAIL: the daemon is not answering at {BASE_URL}")
        return 1
    token = test_canje(args.state_dir)
    if not token:
        print("FAIL: no session token: the API could not be attacked")
        return 1
    test_fuzz_post(token)
    test_fuzz_get(token)
    test_concurrencia(token)
    test_supervivencia(token)
    print("=" * 78)
    print("RESULT: the daemon survived everything" if FALLO == 0
          else f"RESULT: {FALLO} check(s) FAILED")
    print("=" * 78)
    return 1 if FALLO else 0


if __name__ == "__main__":
    sys.exit(main())
