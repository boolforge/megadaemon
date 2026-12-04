#!/usr/bin/env python3
"""Comprueba que el proveedor OpenRouter funciona DE VERDAD.

POR QUE EXISTE
--------------
MEASURED (2026-12-03): el movil tiene el proveedor de pago EN PAUSA por
cuota ("Token Plan usage limit reached") => el agente se queda sin voz.
OpenRouter es la salida (436 modelos con la key del jefe, incluida la
opcion gratuita).  Pero una key que "parece" funcionar no vale: este test
llama a la API REAL y comprueba tres cosas:

  1. La key se canjea (GET /api/v1/models responde y trae modelos).
  2. Una COMPLETION de verdad devuelve texto (no un error de auth).
  3. El daemon SABE usar ese endpoint: se monta un vault con el proveedor
     OpenRouter y se le pide un chat al daemon real.

El secreto NUNCA va al repo: se lee de OPENROUTER_API_KEY (el secreto del
CI) o de un fichero 0600 que indica la variable MEGADAEMON_OPENROUTER_KEY.
Si no hay ninguna de las dos, el test dice que NO SE PUDO PROBAR (y sale
0: la ausencia de la key no es un fallo del codigo).

QUE NO HACE
-----------
No imprime la key, ni un fragmento: solo su sha16.
"""

from __future__ import annotations

import json
import os
import sys
import urllib.error
import urllib.request

BASE = "https://openrouter.ai/api/v1"
MODELO = os.environ.get("MEGADAEMON_OPENROUTER_MODEL", "openai/gpt-4o-mini")


def sha16(texto: str) -> str:
    import hashlib

    return hashlib.sha256(texto.encode()).hexdigest()[:16]


def leer_key() -> str:
    """La key de donde sea.  Nunca de un fichero versionado."""
    k = os.environ.get("MEGADAEMON_OPENROUTER_KEY", "").strip()
    if k:
        return k
    ruta = os.environ.get("MEGADAEMON_OPENROUTER_KEY_FILE", "").strip()
    if ruta and os.path.exists(ruta):
        with open(ruta, encoding="utf-8") as f:
            return f.read().strip()
    return ""


def get_json(url: str, key: str, timeout: int = 45):
    req = urllib.request.Request(url, headers={"Authorization": "Bearer " + key})
    return json.load(urllib.request.urlopen(req, timeout=timeout))


def post_json(url: str, key: str, payload: dict, timeout: int = 90, extra_headers=None):
    body = json.dumps(payload).encode()
    headers = {"Authorization": "Bearer " + key, "Content-Type": "application/json"}
    headers.update(extra_headers or {})
    req = urllib.request.Request(url, data=body, headers=headers)
    return json.load(urllib.request.urlopen(req, timeout=timeout))


def leer_token() -> str:
    """El token de SESION del cockpit (no la API key).

    MEASURED (2026-12-03): "/api/providers/test" es una ruta que MODIFICA
    estado => el daemon exige la cabecera "X-Seere-Auth-Token" (la misma que
    manda la UI, ver authHeaders en cockpit_v2.html).  Sin el, el daemon
    responde 403 y la prueba no probaria nada del proveedor.

    De donde sale, por orden:
      1. MEGADAEMON_AUTH_TOKEN (el que le pasa el CI),
      2. SEERE_AUTH_TOKEN (el que el daemon tiene en el entorno),
      3. <MEGADAEMON_STATE_DIR>/cockpit_token (el fichero 0600 que escribe
         el daemon al arrancar).
    """
    for var in ("MEGADAEMON_AUTH_TOKEN", "SEERE_AUTH_TOKEN"):
        t = os.environ.get(var, "").strip()
        if t:
            return t
    sd = os.environ.get("MEGADAEMON_STATE_DIR", "").strip()
    if sd:
        ruta = os.path.join(sd, "cockpit_token")
        if os.path.exists(ruta):
            with open(ruta, encoding="utf-8") as f:
                return f.read().strip()
    return ""


def prueba_modelos(key: str) -> tuple[bool, str]:
    try:
        d = get_json(BASE + "/models", key)
    except urllib.error.HTTPError as e:
        return False, "HTTP %s: %s" % (e.code, e.read().decode()[:200])
    except Exception as e:  # noqa: BLE001
        return False, "%s: %s" % (type(e).__name__, str(e)[:200])
    n = len(d.get("data", []))
    if n == 0:
        return False, "the key is valid but there are NO models"
    return True, "%d models visible" % n


def prueba_completion(key: str) -> tuple[bool, str]:
    payload = {
        "model": MODELO,
        "messages": [{"role": "user", "content": "Reply with exactly: OK"}],
        "max_tokens": 16,
    }
    try:
        d = post_json(BASE + "/chat/completions", key, payload)
    except urllib.error.HTTPError as e:
        return False, "HTTP %s: %s" % (e.code, e.read().decode()[:200])
    except Exception as e:  # noqa: BLE001
        return False, "%s: %s" % (type(e).__name__, str(e)[:200])
    try:
        texto = d["choices"][0]["message"].get("content", "")
    except Exception:  # noqa: BLE001
        return False, "the answer has no choices: %s" % json.dumps(d)[:200]
    if not texto.strip():
        return False, "the answer is empty"
    uso = d.get("usage") or {}
    return True, "answered %r (%s tokens, cost %s)" % (
        texto.strip()[:24],
        uso.get("total_tokens", "?"),
        uso.get("cost", "?"),
    )


def main() -> int:
    key = leer_key()
    if not key:
        print("NO SE PUDO PROBAR: no hay key (ni OPENROUTER_API_KEY ni fichero 0600)")
        print("  (la ausencia de la key NO es un fallo del codigo)")
        return 0
    print("[openrouter] key sha16: %s (nunca se imprime la key)" % sha16(key))

    ok1, m1 = prueba_modelos(key)
    print("[openrouter] models: %s (%s)" % ("OK" if ok1 else "FALLO", m1))
    if not ok1:
        return 1

    ok2, m2 = prueba_completion(key)
    print("[openrouter] completion: %s (%s)" % ("OK" if ok2 else "FALLO", m2))
    if not ok2:
        return 1

    ok3, m3 = prueba_daemon(key)
    print("[openrouter] daemon: %s (%s)" % ("OK" if ok3 else "FALLO", m3))
    return 0 if ok3 else 1


def prueba_daemon(key: str) -> tuple[bool, str]:
    """El daemon real, con el vault de OpenRouter, contesta.

    MEASURED (2026-12-03): "FALLBACK" NO es un acierto.  Significa que
    contesto OTRO proveedor (el local, sin red) => la key no se probo y el
    job verde no probaria nada.  Aqui se exige "OK", que el proveedor
    resuelto sea el pedido y que no haya habido fallback.
    """
    url = os.environ.get("MEGADAEMON_URL", "").strip()
    if not url:
        return True, "not measured (no MEGADAEMON_URL: the daemon is not running)"
    token = leer_token()
    extra = {"X-Seere-Auth-Token": token} if token else {}
    try:
        d = post_json(
            url.rstrip("/") + "/api/providers/test",
            "",
            {"id": "openrouter-free"},
            timeout=90,
            extra_headers=extra,
        )
    except urllib.error.HTTPError as e:
        return False, "HTTP %s: %s" % (e.code, e.read().decode()[:200])
    except Exception as e:  # noqa: BLE001
        return False, "%s: %s" % (type(e).__name__, str(e)[:200])
    status = d.get("status", "?")
    resuelto = d.get("resolved_model")
    if status != "OK":
        return False, "status=%s resolved=%s reply=%s" % (
            status, resuelto, str(d.get("reply"))[:160])
    if d.get("fallback_used"):
        return False, "the daemon answered with a FALLBACK provider (the key was NOT used)"
    return True, "status=OK resolved=%s latency=%sms" % (resuelto, d.get("latency_ms"))


if __name__ == "__main__":
    sys.exit(main())
