#!/usr/bin/env python3
"""drive_vault.py - TODAS las credenciales del nodo, en un vault CIFRADO, en Drive.

POR QUE (medido 2026-12-06):
  - Las credenciales de Drive del sandbox estan REVOCADAS (invalid_grant) y las del
    movil funcionan: la fuente de verdad de Drive es el movil.
  - El movil tiene credenciales dispersas (state_dir, prefijo, /workspace/md-secrets).
  - Drive es un lio: hay carpetas de MegaDaemon en la RAIZ y el organizador no puede
    ni autenticarse. Este tool mete TODO en MegaDaemon/Credenciales/.

QUE HACE:
  export   escanea credenciales -> las sella (cifra) -> las sube a Drive bajo
           MegaDaemon/Credenciales/ (vault-<ts>.mdv) + manifest.json (sin contenido).
  import   baja el ultimo vault, lo abre y restaura los ficheros con modo 0600.
  list     inventario de las credenciales detectadas (sha16, ruta, mtime, modo).
  selftest vector de test RFC 8439 (AEAD ChaCha20-Poly1305) + roundtrip.

FORMATO (MDV1) - documentado para que el lado Rust lo pueda leer:
  b"MDV1" | u16 BE longitud_cabecera | cabecera_json | ciphertext | tag(16)
  cabecera_json = {"magic","version","kdf":"scrypt","n","r","p","salt_b64",
                   "nonce_b64","created_ts","files":[{"path","sha16","size",
                   "mtime","mode"}]}
  El AAD del AEAD es la cabecera_json EXACTA: tocar la cabecera rompe el tag.
  KDF: scrypt(passphrase, salt) -> 32 bytes (clave ChaCha20).
  Clave Poly1305 = 32 primeros bytes del bloque ChaCha20 con contador 0 (RFC 8439).

REGLAS DURAS:
  - Ningun secreto se imprime: solo sha16.
  - El vault NUNCA se sube sin cifrar.
  - Nada de esto se commitea al repo (el push protection bloquea el push entero).

USO:
  python3 tools/drive_vault.py list
  python3 tools/drive_vault.py export --passphrase-file /ruta/secreto --dry-run
  python3 tools/drive_vault.py export --passphrase-file /ruta/secreto --apply
  python3 tools/drive_vault.py import --passphrase-file /ruta/secreto --dest /tmp/restore
  python3 tools/drive_vault.py selftest
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import os
import re
import secrets
import struct
import sys
import time

MAGIC = b"MDV1"
KDF_N = 1 << 14
KDF_R = 8
KDF_P = 1
SALT_LEN = 16
NONCE_LEN = 12
TAG_LEN = 16
CARPETA_RAIZ = "MegaDaemon"
CARPETA_VAULT = "Credenciales"

# Los secretos se DETECTAN, no se hardcodean: nombre + (0600 o 0400).
PATRON_CRED = re.compile(
    r"(credential|secret|token|api[._-]?key|\.key$|^key$|cookie|session|passphrase|private[._-]?key|priv\.key)",
    re.IGNORECASE)

RAICES_POR_DEFECTO = [
    "/data/adb/megadaemon/state",
    "/data/adb/megadaemon",
    "/workspace/md-secrets",
    "/workspace/.secrets",
]


# ---------------------------------------------------------------- ChaCha20
def _rotl(v: int, c: int) -> int:
    return ((v << c) & 0xFFFFFFFF) | (v >> (32 - c))


def _bloque_chacha(clave: bytes, contador: int, nonce: bytes) -> bytes:
    consts = (0x61707865, 0x3320646E, 0x79622D32, 0x6B206574)
    k = struct.unpack("<8I", clave)
    n = struct.unpack("<3I", nonce)
    estado = list(consts) + list(k) + [contador & 0xFFFFFFFF] + list(n)
    x = list(estado)
    for _ in range(10):
        for a, b, c, d in ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15)):
            x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = _rotl(x[d] ^ x[a], 16)
            x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = _rotl(x[b] ^ x[c], 12)
            x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = _rotl(x[d] ^ x[a], 8)
            x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = _rotl(x[b] ^ x[c], 7)
        for a, b, c, d in ((0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14)):
            x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = _rotl(x[d] ^ x[a], 16)
            x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = _rotl(x[b] ^ x[c], 12)
            x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = _rotl(x[d] ^ x[a], 8)
            x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = _rotl(x[b] ^ x[c], 7)
    return struct.pack("<16I", *[(x[i] + estado[i]) & 0xFFFFFFFF for i in range(16)])


def chacha20_xor(clave: bytes, contador: int, nonce: bytes, datos: bytes) -> bytes:
    salida = bytearray()
    for i in range(0, len(datos), 64):
        ks = _bloque_chacha(clave, contador + i // 64, nonce)
        trozo = datos[i:i + 64]
        salida += bytes(a ^ b for a, b in zip(trozo, ks))
    return bytes(salida)


# ---------------------------------------------------------------- Poly1305
def poly1305(mensaje: bytes, clave: bytes) -> bytes:
    p = (1 << 130) - 5
    r = int.from_bytes(clave[0:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    s = int.from_bytes(clave[16:32], "little")
    acc = 0
    for i in range(0, len(mensaje), 16):
        bloque = mensaje[i:i + 16]
        n = int.from_bytes(bloque + b"\x01", "little")
        acc = ((acc + n) * r) % p
    acc = (acc + s) & ((1 << 128) - 1)
    return acc.to_bytes(16, "little")


def _pad16(datos: bytes) -> bytes:
    return b"\x00" * ((16 - len(datos) % 16) % 16)


def aead_seal(clave: bytes, nonce: bytes, aad: bytes, texto: bytes) -> tuple[bytes, bytes]:
    """RFC 8439: ChaCha20-Poly1305 AEAD. Devuelve (cifrado, tag)."""
    clave_poly = _bloque_chacha(clave, 0, nonce)[:32]
    cifrado = chacha20_xor(clave, 1, nonce, texto)
    mac = aad + _pad16(aad) + cifrado + _pad16(cifrado)
    mac += struct.pack("<Q", len(aad)) + struct.pack("<Q", len(cifrado))
    return cifrado, poly1305(mac, clave_poly)


def aead_open(clave: bytes, nonce: bytes, aad: bytes, cifrado: bytes, tag: bytes) -> bytes | None:
    clave_poly = _bloque_chacha(clave, 0, nonce)[:32]
    mac = aad + _pad16(aad) + cifrado + _pad16(cifrado)
    mac += struct.pack("<Q", len(aad)) + struct.pack("<Q", len(cifrado))
    if not hmac.compare_digest(poly1305(mac, clave_poly), tag):
        return None
    return chacha20_xor(clave, 1, nonce, cifrado)


# ------------------------------------------------------------------ vault
def derivar_clave(passphrase: str, salt: bytes) -> bytes:
    return hashlib.scrypt(passphrase.encode("utf-8"), salt=salt, n=KDF_N, r=KDF_R, p=KDF_P, dklen=32)


def sellar(ficheros: list[dict], passphrase: str) -> bytes:
    """ficheros: [{"path","data","mtime","mode"}] -> contenedor MDV1 cifrado."""
    salt = secrets.token_bytes(SALT_LEN)
    nonce = secrets.token_bytes(NONCE_LEN)
    clave = derivar_clave(passphrase, salt)
    manifiesto = []
    plano = b""
    for f in sorted(ficheros, key=lambda x: x["path"]):
        datos = f["data"]
        manifiesto.append({
            "path": f["path"],
            "sha16": hashlib.sha256(datos).hexdigest()[:16],
            "size": len(datos),
            "mtime": int(f.get("mtime", 0)),
            "mode": f.get("mode", 0o600),
        })
        plano += f["path"].encode("utf-8") + b"\x00" + struct.pack("<Q", len(datos)) + datos
    cabecera = {
        "magic": "MDV1", "version": 1, "kdf": "scrypt",
        "n": KDF_N, "r": KDF_R, "p": KDF_P,
        "salt_b64": base64.b64encode(salt).decode(),
        "nonce_b64": base64.b64encode(nonce).decode(),
        "created_ts": int(time.time()),
        "files": manifiesto,
    }
    cab = json.dumps(cabecera, sort_keys=True, separators=(",", ":")).encode("utf-8")
    cifrado, tag = aead_seal(clave, nonce, cab, plano)
    return MAGIC + struct.pack(">H", len(cab)) + cab + cifrado + tag


def abrir_vault(blob: bytes, passphrase: str) -> tuple[dict, list[dict]]:
    if blob[:4] != MAGIC:
        raise ValueError("no es un vault MDV1")
    n = struct.unpack(">H", blob[4:6])[0]
    cab = blob[6:6 + n]
    resto = blob[6 + n:]
    cabecera = json.loads(cab.decode("utf-8"))
    cifrado, tag = resto[:-TAG_LEN], resto[-TAG_LEN:]
    salt = base64.b64decode(cabecera["salt_b64"])
    nonce = base64.b64decode(cabecera["nonce_b64"])
    clave = derivar_clave(passphrase, salt)
    plano = aead_open(clave, nonce, cab, cifrado, tag)
    if plano is None:
        raise ValueError("el vault no se abre: passphrase incorrecta o fichero corrupto")
    ficheros, i = [], 0
    while i < len(plano):
        fin = plano.index(b"\x00", i)
        ruta = plano[i:fin].decode("utf-8")
        i = fin + 1
        largo = struct.unpack("<Q", plano[i:i + 8])[0]
        i += 8
        datos = plano[i:i + largo]
        i += largo
        meta = next((m for m in cabecera["files"] if m["path"] == ruta), {})
        ficheros.append({"path": ruta, "data": datos, "mtime": meta.get("mtime", 0),
                         "mode": meta.get("mode", 0o600)})
    return cabecera, ficheros


# ------------------------------------------------------------ inventario
def escanear(raices: list[str]) -> list[dict]:
    """Detecta ficheros de credencial (nombre + modo restringido). No imprime nada."""
    vistos = {}
    for raiz in raices:
        if not os.path.isdir(raiz):
            continue
        for base, _dirs, files in os.walk(raiz):
            for nombre in files:
                ruta = os.path.join(base, nombre)
                if not PATRON_CRED.search(nombre):
                    continue
                try:
                    st = os.stat(ruta)
                except OSError:
                    continue
                if not (st.st_mode & 0o077 == 0 or st.st_mode & 0o400):
                    continue
                if st.st_size > 4 * 1024 * 1024:
                    continue
                vistos[ruta] = st
    salida = []
    for ruta, st in sorted(vistos.items()):
        salida.append({
            "path": ruta,
            "sha16": hashlib.sha256(open(ruta, "rb").read()).hexdigest()[:16],
            "size": st.st_size,
            "mtime": int(st.st_mtime),
            "mode": st.st_mode & 0o777,
        })
    return salida


def leer_passphrase(args) -> str:
    if args.passphrase_file:
        with open(args.passphrase_file, "rb") as fh:
            return fh.read().decode("utf-8").strip()
    if os.environ.get("MEGADAEMON_VAULT_PASSPHRASE"):
        return os.environ["MEGADAEMON_VAULT_PASSPHRASE"].strip()
    raise SystemExit("falta la passphrase: --passphrase-file o MEGADAEMON_VAULT_PASSPHRASE")


def cliente_drive(args):
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from drive_api import Drive  # noqa: E402
    return Drive(creds=args.creds) if args.creds else Drive()


def carpeta_vault(drive, raiz: str = CARPETA_RAIZ) -> str:
    id_raiz = drive.crear_carpeta(raiz, "")
    return drive.crear_carpeta(CARPETA_VAULT, id_raiz)


def cmd_list(args) -> int:
    found = escanear(args.raices)
    print(json.dumps({"ok": True, "credenciales": found, "n": len(found)}, indent=2))
    return 0


def cmd_export(args) -> int:
    found = escanear(args.raices)
    if not found:
        print(json.dumps({"ok": False, "motivo": "no hay credenciales en las raices indicadas"}))
        return 1
    ficheros = []
    for f in found:
        with open(f["path"], "rb") as fh:
            ficheros.append({"path": f["path"], "data": fh.read(),
                             "mtime": f["mtime"], "mode": f["mode"]})
    passphrase = leer_passphrase(args)
    blob = sellar(ficheros, passphrase)
    nombre = "vault-%d.mdv" % int(time.time())
    manifiesto = {
        "vault": nombre,
        "vault_sha16": hashlib.sha256(blob).hexdigest()[:16],
        "vault_bytes": len(blob),
        "created_ts": int(time.time()),
        "n_ficheros": len(ficheros),
        "ficheros": [{k: f[k] for k in ("path", "sha16", "size", "mtime", "mode")} for f in found],
    }
    if args.dry_run:
        print(json.dumps({"ok": True, "dry_run": True, "vault": nombre,
                          "vault_sha16": manifiesto["vault_sha16"],
                          "n_ficheros": len(ficheros)}, indent=2))
        return 0
    drive = cliente_drive(args)
    carpeta = carpeta_vault(drive)
    tmp = os.path.join("/tmp", nombre)
    with open(tmp, "wb") as fh:
        fh.write(blob)
    drive.subir(tmp, carpeta, nombre)
    os.unlink(tmp)
    mtmp = "/tmp/manifest.json"
    with open(mtmp, "w", encoding="utf-8") as fh:
        json.dump(manifiesto, fh, indent=2)
    drive.subir(mtmp, carpeta, "manifest.json")
    os.unlink(mtmp)
    print(json.dumps({"ok": True, "vault": nombre, "vault_sha16": manifiesto["vault_sha16"],
                      "n_ficheros": len(ficheros), "carpeta": carpeta}, indent=2))
    return 0


def cmd_import(args) -> int:
    drive = cliente_drive(args)
    carpeta = carpeta_vault(drive)
    ficheros = drive.listar(carpeta)
    vaults = sorted([f for f in ficheros if f["name"].endswith(".mdv")],
                    key=lambda f: f["name"], reverse=True)
    if not vaults:
        print(json.dumps({"ok": False, "motivo": "no hay ningun vault en Drive"}))
        return 1
    destino = args.dest
    os.makedirs(destino, exist_ok=True)
    tmp = os.path.join("/tmp", "vault-descargado.mdv")
    drive.descargar(vaults[0]["id"], tmp)
    with open(tmp, "rb") as fh:
        blob = fh.read()
    os.unlink(tmp)
    cabecera, ficheros = abrir_vault(blob, leer_passphrase(args))
    puestos = []
    for f in ficheros:
        destino_final = os.path.join(destino, os.path.basename(f["path"]))
        with open(destino_final, "wb") as fh:
            fh.write(f["data"])
        os.chmod(destino_final, 0o600)
        puestos.append({"path": destino_final,
                        "sha16": hashlib.sha256(f["data"]).hexdigest()[:16],
                        "size": len(f["data"])})
    print(json.dumps({"ok": True, "vault": vaults[0]["name"], "n": len(puestos),
                      "ficheros": puestos}, indent=2))
    return 0


def cmd_selftest(args) -> int:
    # Vector RFC 8439 (A.5): clave 32 bytes, nonce 12, aad y texto del RFC.
    clave = bytes(range(0x80, 0xA0))
    nonce = bytes([0x07, 0, 0, 0, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47])
    aad = bytes([0x50, 0x51, 0x52, 0x53, 0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7])
    texto = (b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip "
             b"for the future, sunscreen would be it.")
    esperado_tag = bytes.fromhex("1ae10b594f09e26a7e902ecbd0600691")
    cifrado, tag = aead_seal(clave, nonce, aad, texto)
    ok_tag = tag == esperado_tag
    ok_abrir = aead_open(clave, nonce, aad, cifrado, tag) == texto
    ok_malo = aead_open(clave, nonce, aad, cifrado, bytes(16)) is None
    # Roundtrip del contenedor
    ficheros = [{"path": "/tmp/x.key", "data": b"secreto", "mtime": 1, "mode": 0o600}]
    blob = sellar(ficheros, "clave-de-prueba")
    cab, ab = abrir_vault(blob, "clave-de-prueba")
    ok_vault = ab[0]["data"] == b"secreto" and cab["files"][0]["sha16"] == hashlib.sha256(b"secreto").hexdigest()[:16]
    mala = False
    try:
        abrir_vault(blob, "otra-clave")
    except ValueError:
        mala = True
    print(json.dumps({"ok": bool(ok_tag and ok_abrir and ok_malo and ok_vault and mala),
                      "vector_rfc8439": ok_tag, "abre": ok_abrir, "rechaza_tag_malo": ok_malo,
                      "roundtrip_vault": ok_vault, "rechaza_passphrase_mala": mala}, indent=2))
    return 0 if (ok_tag and ok_abrir and ok_malo and ok_vault and mala) else 1


def main() -> int:
    ap = argparse.ArgumentParser(description="Vault de credenciales -> Drive")
    ap.add_argument("--creds", default=None, help="fichero de credenciales de Drive")
    ap.add_argument("--passphrase-file", default=None)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("list"); p.add_argument("--raices", nargs="*", default=RAICES_POR_DEFECTO)
    p.set_defaults(fn=cmd_list)
    p = sub.add_parser("export")
    p.add_argument("--raices", nargs="*", default=RAICES_POR_DEFECTO)
    p.add_argument("--dry-run", action="store_true")
    p.set_defaults(fn=cmd_export)
    p = sub.add_parser("import")
    p.add_argument("--dest", default="/tmp/megadaemon-vault")
    p.set_defaults(fn=cmd_import)
    p = sub.add_parser("selftest"); p.set_defaults(fn=cmd_selftest)
    args = ap.parse_args()
    return args.fn(args)


if __name__ == "__main__":
    sys.exit(main())
