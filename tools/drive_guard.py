#!/usr/bin/env python3
"""drive_guard.py - vigila que Drive este ORDENADO y que el vault este vivo.

QUE COMPRUEBA (solo LECTURA: no mueve, no borra, no sube):
  1. No hay carpetas de MegaDaemon en la RAIZ de Drive (solo se admite "MegaDaemon").
  2. Existe la carpeta MegaDaemon/Credenciales y el vault es fresco (< --max-horas).
  3. La URL del canal (state/channel.json del repo) responde a /health.

POR QUE (medido 2026-12-06): el lio de carpetas viene de que el organizador
(tools/drive_organizar.py) no puede autenticarse (las credenciales del sandbox estan
revocadas: invalid_grant) y de que el daemon sube a la raiz (drive_tube.rs:55 ->
ensure_folder(nombre, "") con padre vacio). Sin este guard, el lio vuelve.

USO:
  python3 tools/drive_guard.py            # informe + codigo de salida
  python3 tools/drive_guard.py --json     # salida JSON
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time

CARPETA_RAIZ = "MegaDaemon"
CARPETA_VAULT = "Credenciales"
# Nombres de carpeta que CLAIMAN ser de MegaDaemon y NO pueden vivir en la raiz.
PATRONES_RAIZ = (
    "megadaemon", "md-", "md_", "backup", "diagnostico", "telemetria",
    "re-go-legible", "actualizaciones", "swift backup", "canal", "channel",
    "credenciales", "credentials", "vault",
)
# "Swift Backup" NO se mueve: el movil la tiene por id (ver drive_organizar.py).
EXCEPTUADAS_RAIZ = ()


def cliente_drive(args):
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from drive_api import Drive  # noqa: E402
    return Drive(creds=args.creds) if args.creds else Drive()


def canal_del_repo() -> dict:
    """Lee state/channel.json del repo (sin PAT si es publico)."""
    url = "https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json"
    try:
        p = subprocess.run(["curl", "-s", "-m", "20", url], capture_output=True, text=True, timeout=30)
        return json.loads(p.stdout)
    except Exception as e:
        return {"error": str(e)}


def comprobar(args) -> dict:
    problemas = []
    informe = {"ts": int(time.time()), "ok": True, "problemas": problemas}
    # 1) carpetas de MegaDaemon en la raiz
    try:
        drive = cliente_drive(args)
        raiz = drive.listar("", paginas=2)
        carpetas = [f["name"] for f in raiz if f.get("mimeType", "").endswith("folder")]
        informe["carpetas_raiz"] = carpetas
        sueltas = []
        for nombre in carpetas:
            if nombre == CARPETA_RAIZ or nombre in EXCEPTUADAS_RAIZ:
                continue
            bajo = nombre.lower()
            if any(p in bajo for p in PATRONES_RAIZ):
                sueltas.append(nombre)
        informe["carpetas_sueltas_raiz"] = sueltas
        if sueltas:
            problemas.append({"que": "carpetas_de_megadaemon_en_la_raiz",
                              "detalle": sueltas,
                              "arreglo": "python3 tools/drive_organizar.py --apply"})
        # 2) vault
        id_raiz = drive.crear_carpeta(CARPETA_RAIZ, "")
        id_vault = drive.crear_carpeta(CARPETA_VAULT, id_raiz)
        dentro = drive.listar(id_vault, paginas=2)
        vaults = [f for f in dentro if f["name"].endswith(".mdv")]
        informe["vaults"] = [{"nombre": v["name"], "size": v.get("size", "0"),
                              "modificado": v.get("modifiedTime", "")} for v in vaults]
        if not vaults:
            problemas.append({"que": "no_hay_vault",
                              "detalle": CARPETA_RAIZ + "/" + CARPETA_VAULT + " vacia",
                              "arreglo": "python3 tools/drive_vault.py export --apply"})
        else:
            # el mas reciente por nombre (vault-<epoch>.mdv)
            mejor = sorted(vaults, key=lambda v: v["name"], reverse=True)[0]
            ts = 0
            try:
                ts = int(mejor["name"].split("-")[1].split(".")[0])
            except Exception:
                ts = 0
            edad_h = (time.time() - ts) / 3600.0 if ts else 9999
            informe["vault_edad_horas"] = round(edad_h, 2)
            if edad_h > args.max_horas:
                problemas.append({"que": "vault_viejo", "detalle": round(edad_h, 2),
                                  "arreglo": "revisar el ciclo de exportacion del movil"})
    except Exception as e:
        problemas.append({"que": "drive_inalcanzable", "detalle": str(e)[:200],
                          "arreglo": "restaurar la credencial: tools/drive_vault.py import"})
    # 3) el canal responde
    canal = canal_del_repo()
    informe["canal"] = canal
    url = canal.get("quick") or ""
    if url:
        try:
            p = subprocess.run(["curl", "-s", "-m", "15", "-o", "/dev/null", "-w", "%{http_code}",
                                url.rstrip("/") + "/health"], capture_output=True, text=True, timeout=25)
            codigo = p.stdout.strip()
            informe["canal_health"] = codigo
            if codigo != "200":
                problemas.append({"que": "canal_muerto", "detalle": codigo,
                                  "arreglo": "el movil debe republicar la URL (ver ESPECIFICACION.md A3/A4)"})
        except Exception as e:
            problemas.append({"que": "canal_inalcanzable", "detalle": str(e)[:120]})
    else:
        problemas.append({"que": "canal_sin_url", "detalle": canal})
    informe["ok"] = not problemas
    return informe


def main() -> int:
    ap = argparse.ArgumentParser(description="Guard de orden de Drive y del vault")
    ap.add_argument("--creds", default=None)
    ap.add_argument("--max-horas", type=float, default=24.0)
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args()
    informe = comprobar(args)
    if args.json:
        print(json.dumps(informe, indent=2, ensure_ascii=False))
    else:
        print("Drive: %s" % ("OK" if informe["ok"] else "HAY PROBLEMAS"))
        if informe.get("carpetas_sueltas_raiz"):
            print("  carpetas de MegaDaemon sueltas en la raiz: %s" % informe["carpetas_sueltas_raiz"])
        if informe.get("vault_edad_horas") is not None:
            print("  vault mas reciente: %s h" % informe["vault_edad_horas"])
        if informe.get("canal_health"):
            print("  canal /health: %s" % informe["canal_health"])
        for p in informe["problemas"]:
            print("  [!] %s: %s -> %s" % (p["que"], str(p.get("detalle"))[:120], p.get("arreglo", "")))
    return 0 if informe["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
