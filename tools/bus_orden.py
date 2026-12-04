#!/usr/bin/env python3
"""Publica órdenes en el TABLÓN de Drive (bus de control de MegaDaemon).

El bus (`bus_ejecutor` en el core Rust) es el único canal de control que
funciona SIN TÚNEL: el móvil tira del tablón cada `bus.ciclo_min` minutos,
ejecuta las cartas de tipo `orden` que van para él y publica la respuesta
como otra carta (`tipo == "respuesta"`) en la misma carpeta de Drive.

Cadena:
    este script -> Drive (carpeta PRIVADA /tablon-resiliencia)
                -> el móvil sincroniza, fusiona y ejecuta
                -> el móvil sube la respuesta a Drive
                -> este script la lee

MEASURED 2026-11-27: es la ÚNICA vía de mando viva cuando el quick tunnel de
Cloudflare está caído (el móvil sigue subiendo presencia y telemetría a Drive,
pero `trycloudflare.com` no resuelve => no hay MCP ni HTTP).

Uso:
    tools/bus_orden.py --tool root_exec --command 'id' --esperar 700
    tools/bus_orden.py --tool system_overview --esperar 700
    tools/bus_orden.py --leer            # sólo lee las respuestas

Notas:
  * La carta va SIN firma: el core sólo verifica la firma si la carta trae
    una (`bus_ejecutor.rs`: `if opts.verificar_firmas && !carta.firma.is_empty()`).
    El emisor se identifica con `nodo`, que DEBE ser distinto del nodo
    destino (el nodo no se da órdenes a sí mismo por el bus).
  * El `id` de la carta es `sha256(canonico)` donde el canónico es el JSON
    con las claves ordenadas y `id` vacío (ver `resonance::Carta::canonico`).
  * `--destino` "*" vale para todos los nodos: se usa con scripts que
    comprueban que están en el móvil (`/data/adb/megadaemon`) antes de
    hacer nada, para no tocar el PC.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time
import urllib.parse
import urllib.request

CREDS = os.environ.get(
    "MEGADAEMON_GDRIVE_CREDENTIALS",
    "/workspace/md-secrets/gdrive_credentials.json",
)
# Carpeta PRIVADA de Drive donde vive el tablón (`resonance.rs`).
CARPETA_BACKUP = "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0"
SUBCARPETA = "tablon-resiliencia"
# Nombre del emisor. NO puede coincidir con el nodo del móvil ("samsung"),
# porque el móvil se salta los ficheros `cartas-<su nodo>-*`.
EMISOR = os.environ.get("MEGADAEMON_EMISOR", "agente-c")
TOKEN_URL = "https://oauth2.googleapis.com/token"
API = "https://www.googleapis.com/drive/v3"
UPLOAD = "https://www.googleapis.com/upload/drive/v3/files"


def token() -> str:
    """Access token a partir del refresh token (no se imprime)."""
    c = json.load(open(CREDS, encoding="utf-8"))
    body = urllib.parse.urlencode(
        {
            "client_id": c["client_id"],
            "client_secret": c["client_secret"],
            "refresh_token": c["refresh_token"],
            "grant_type": "refresh_token",
        }
    ).encode()
    r = urllib.request.Request(TOKEN_URL, data=body, method="POST")
    with urllib.request.urlopen(r, timeout=60) as resp:
        return json.load(resp)["access_token"]


def api(tok: str, url: str, data: bytes | None = None, ctype: str | None = None, method: str = "GET"):
    """Llamada a la API de Drive con el token."""
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("Authorization", f"Bearer {tok}")
    if ctype:
        req.add_header("Content-Type", ctype)
    with urllib.request.urlopen(req, timeout=120) as resp:
        return resp.read()


def subcarpeta(tok: str) -> str:
    """Devuelve el id de la subcarpeta del tablón (la crea si no existe)."""
    q = (
        f"'{CARPETA_BACKUP}' in parents and name = '{SUBCARPETA}' "
        "and mimeType = 'application/vnd.google-apps.folder' and trashed = false"
    )
    url = f"{API}/files?q={urllib.parse.quote(q)}&fields=files(id,name)&supportsAllDrives=true&includeItemsFromAllDrives=true"
    try:
        v = json.loads(api(tok, url))
        fs = v.get("files") or []
        if fs:
            return fs[0]["id"]
    except Exception:
        pass
    # Crear la carpeta.
    meta = json.dumps(
        {
            "name": SUBCARPETA,
            "mimeType": "application/vnd.google-apps.folder",
            "parents": [CARPETA_BACKUP],
        }
    ).encode()
    boundary = "----mdbus" + hashlib.sha256(os.urandom(8)).hexdigest()
    cuerpo = (
        f"--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n".encode()
        + meta
        + f"\r\n--{boundary}\r\nContent-Type: text/plain\r\n\r\n".encode()
        + b""
        + f"\r\n--{boundary}--\r\n".encode()
    )
    url = f"{UPLOAD}?uploadType=multipart&fields=id,name&supportsAllDrives=true"
    v = json.loads(api(tok, url, cuerpo, f"multipart/related; boundary={boundary}", "POST"))
    return v["id"]


def canonico(carta: dict) -> bytes:
    """El cuerpo canónico que se firma (mismo criterio que el core)."""
    return json.dumps(carta, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def nueva_carta(nodo: str, tipo: str, cuerpo: dict) -> dict:
    """Carta con `id` = sha256 del canónico (como `resonance::Carta`)."""
    carta = {
        "id": "",
        "epoca": int(time.time()),
        "seq": 1,
        "ts": int(time.time()),
        "nodo": nodo,
        "tipo": tipo,
        "cuerpo": cuerpo,
        "firma": "",
    }
    carta["id"] = hashlib.sha256(canonico(carta)).hexdigest()
    return carta


def subir(tok: str, carpeta: str, nombre: str, contenido: bytes) -> str:
    """Sube un fichero (multipart) y devuelve su id."""
    meta = json.dumps({"name": nombre, "parents": [carpeta]}).encode()
    boundary = "----mdbus" + hashlib.sha256(os.urandom(8)).hexdigest()
    cuerpo = (
        f"--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n".encode()
        + meta
        + f"\r\n--{boundary}\r\nContent-Type: text/plain\r\n\r\n".encode()
        + contenido
        + f"\r\n--{boundary}--\r\n".encode()
    )
    url = f"{UPLOAD}?uploadType=multipart&fields=id,name&supportsAllDrives=true"
    v = json.loads(api(tok, url, cuerpo, f"multipart/related; boundary={boundary}", "POST"))
    return v["id"]


def cartas_remotas(tok: str, carpeta: str, maximo: int = 12):
    """Lee las cartas más RECIENTES de Drive (de todos los nodos).

    MEASURED 2026-11-27: la carpeta del tablón tiene 200+ ficheros (el móvil
    sube un journal nuevo cada ciclo) ⇒ descargarlos todos tardaba minutos.
    Se leen sólo los `maximo` más recientes por `modifiedTime`.
    """
    q = f"'{carpeta}' in parents and name contains 'cartas-' and trashed = false"
    url = (
        f"{API}/files?q={urllib.parse.quote(q)}"
        "&fields=files(id,name,modifiedTime)&pageSize=200&supportsAllDrives=true&includeItemsFromAllDrives=true"
    )
    v = json.loads(api(tok, url))
    ficheros = sorted(
        v.get("files") or [], key=lambda f: f.get("modifiedTime", ""), reverse=True
    )[:maximo]
    out = []
    for f in ficheros:
        try:
            crudo = api(tok, f"{API}/files/{f['id']}?alt=media&supportsAllDrives=true")
        except Exception:
            continue
        for linea in crudo.decode("utf-8", "replace").splitlines():
            linea = linea.strip()
            if not linea:
                continue
            try:
                out.append(json.loads(linea))
            except Exception:
                continue
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description="publica órdenes en el bus de Drive")
    ap.add_argument("--tool", default="root_exec")
    ap.add_argument("--command", default="")
    ap.add_argument("--args", default="{}", help="args extra de la tool (JSON)")
    ap.add_argument("--destino", default="*", help="nodo destino (* = todos)")
    ap.add_argument("--idem", default="", help="clave de idempotencia")
    ap.add_argument("--esperar", type=int, default=0, help="segundos esperando la respuesta")
    ap.add_argument("--leer", action="store_true", help="sólo lista las respuestas")
    ap.add_argument("--scan", type=int, default=12, help="cuántos ficheros recientes escanear")
    ap.add_argument("--timeout_ms", type=int, default=0)
    ap.add_argument("--max_chars", type=int, default=0)
    ap.add_argument("--confirm", action="store_true", help="autoriza ordenes destructivas")
    a = ap.parse_args()

    tok = token()
    carpeta = subcarpeta(tok)

    if a.leer:
        for c in cartas_remotas(tok, carpeta, a.scan):
            if c.get("tipo") == "respuesta":
                print(json.dumps(c, ensure_ascii=False))
        return 0

    args = json.loads(a.args)
    if a.tool == "root_exec":
        if not a.command:
            print("falta --command", file=sys.stderr)
            return 2
        args["command"] = a.command
        if a.timeout_ms:
            args["timeout_ms"] = a.timeout_ms
        if a.max_chars:
            args["max_chars"] = a.max_chars
        if a.confirm:
            args["confirm_destructive"] = True

    idem = a.idem or f"{a.tool}-{int(time.time())}"
    cuerpo = {
        "destino": a.destino,
        "idem_key": idem,
        "tool": a.tool,
        "args": args,
    }
    if a.confirm:
        cuerpo["confirm"] = True
    carta = nueva_carta(EMISOR, "orden", cuerpo)
    nombre = f"cartas-{EMISOR}-{int(time.time())}.jsonl"
    fid = subir(tok, carpeta, nombre, (json.dumps(carta, ensure_ascii=False) + "\n").encode())
    print(f"orden publicada: id={carta['id'][:16]} idem={idem} fichero={nombre} drive_id={fid}")

    if a.esperar <= 0:
        return 0
    fin = time.time() + a.esperar
    visto = 0
    while time.time() < fin:
        time.sleep(30)
        try:
            cartas = cartas_remotas(tok, carpeta, a.scan)
        except Exception as e:  # el Drive puede fallar un rato: se reintenta
            print(f"(drive: {e})", file=sys.stderr)
            continue
        for c in cartas:
            if c.get("tipo") != "respuesta":
                continue
            if c.get("cuerpo", {}).get("idem_key") != idem:
                continue
            print("=== RESPUESTA DEL MOVIL ===")
            print(json.dumps(c["cuerpo"], ensure_ascii=False, indent=2))
            return 0
        visto += 1
        print(f"… esperando ({visto} intentos)", file=sys.stderr)
    print("sin respuesta dentro del plazo", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
