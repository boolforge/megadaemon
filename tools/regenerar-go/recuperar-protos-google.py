#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""recuperar-protos-google.py — recupera los `.proto` que el extractor
estándar descarta por usar el FORMATO INTERNO de Google.

MEASURED (2026-11-27): de los 704 candidatos a descriptor, 585 parsean y 557
son `.proto` únicos; los 119 restantes fallan con "no-es-file-descriptor-proto".
El motivo es que **no son `FileDescriptorProto` estándar**: el sistema de
build de Google los guarda con el nombre CON PREFIJO y el paquete en un SEGUNDO
campo 1 (que protobuf ignora por ser singular):

    0a 23 "proto_file:google/api/service.proto"     <- campo 1 (nombre)
    0a 0e "com.google.api"                          <- campo 1 OTRA VEZ (paquete)
    42 ...                                           <- campo 4 (mensajes)
    62 ...                                           <- campo 12 (syntax)

El parser estricto corta ahí (un campo singular no puede repetirse) y el
resultado es un descriptor con SÓLO el nombre.

Este script hace la CIRUGÍA DE BYTES: reconstruye un
`FileDescriptorProto` estándar a partir de esas piezas:

    campo 1 = <ruta del .proto>   (sin el prefijo "proto_file:")
    campo 2 = <paquete>            (si el segundo campo 1 lo traia)
    resto    = los bytes originales desde el campo 4 en adelante

y lo vuelca en un `FileDescriptorSet` para que `proto_a_texto.py` lo
convierta en `.proto` con el resto de herramientas.

uso:
  tools/regenerar-go/recuperar-protos-google.py \\
      --binario liblanguage_server.so --descartados descartados.tsv \\
      --out descriptor_set_google.pb [--json informe.json]
"""
from __future__ import annotations

import argparse
import json
import os
import struct
import sys
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

try:
    from google.protobuf import descriptor_pb2
except ImportError:  # pragma: no cover
    sys.stderr.write("ERROR: hace falta protobuf (usa /workspace/venv-frida/bin/python)\n")
    raise


def leer_varint(buf: bytes, i: int) -> Tuple[Optional[int], int]:
    res = 0
    shift = 0
    while True:
        if i >= len(buf):
            return None, i
        c = buf[i]
        i += 1
        res |= (c & 0x7F) << shift
        if not (c & 0x80):
            return res, i
        shift += 7
        if shift > 63:
            return None, i


#: FileDescriptorProto: numero de campo -> (wire-type, repetido?)
ESPECIFICACION = {
    1: (2, False),   # name   (en formato Google: repetido)
    2: (2, False),   # package
    3: (2, True),    # dependency
    4: (2, True),    # message_type
    5: (2, True),    # enum_type
    6: (2, True),    # service
    7: (2, True),    # extension
    8: (2, False),   # options
    9: (2, False),   # source_code_info
    10: (0, True),   # public_dependency
    11: (0, True),   # weak_dependency
    12: (2, False),  # syntax
    14: (0, False),  # edition
    15: (2, True),   # option_dependency
}


def _fin_descriptor(buf: bytes, i: int) -> int:
    """Offset INMEDIATAMENTE posterior al descriptor (recorrido estricto).

    El descriptor se recorre campo a campo; en cuanto un numero de campo no
    encaja con el esquema, o el orden deja de ser ascendente, o un campo
    singular se repite, el descriptor ha terminado.
    """
    ultimo = 0
    vistos = set()
    while True:
        clave, j = leer_varint(buf, i)
        if clave is None:
            return i
        num, wt = clave >> 3, clave & 7
        esp = ESPECIFICACION.get(num)
        if esp is None or wt != esp[0]:
            return i
        if num < ultimo:
            return i
        if not esp[1] and num in vistos:
            return i
        vistos.add(num)
        ultimo = num
        if wt == 0:
            _v, i = leer_varint(buf, j)
            if _v is None:
                return j
        elif wt == 1:
            i = j + 8
        elif wt == 2:
            ln, k = leer_varint(buf, j)
            if ln is None:
                return j
            i = k + ln
        elif wt == 5:
            i = j + 4
        else:
            return j
        if i > len(buf):
            return len(buf)


def partir_campo1(buf: bytes, off: int) -> Tuple[List[bytes], int, bytes]:
    """Del descriptor: lista de valores del campo 1, el resto y su offset.

    Devuelve (valores_campo1, resto_de_bytes, offset_del_resto).
    """
    valores: List[bytes] = []
    i = off
    while True:
        clave, j = leer_varint(buf, i)
        if clave is None:
            break
        num, wt = clave >> 3, clave & 7
        if num != 1 or wt != 2:
            break
        ln, k = leer_varint(buf, j)
        if ln is None:
            break
        valores.append(buf[k:k + ln])
        i = k + ln
    fin = _fin_descriptor(buf, i)
    return valores, buf[i:fin], i


def _campos(buf: bytes, off: int) -> List[Tuple[int, int, bytes]]:
    """Campos del descriptor: (num, wire, valor).  Admite 1 y 3 repetidos."""
    campos: List[Tuple[int, int, bytes]] = []
    i = off
    ultimo = 0
    while True:
        clave, j = leer_varint(buf, i)
        if clave is None:
            break
        num, wt = clave >> 3, clave & 7
        esp = ESPECIFICACION.get(num)
        if esp is None or wt != esp[0]:
            break
        # The Google format does NOT maintain ascending order (the path goes in
        # el campo 3 y el paquete en el 2), asi que aqui NO se corta por eso.
        if wt == 0:
            v, k = leer_varint(buf, j)
            if v is None:
                break
            campos.append((num, wt, v.to_bytes((v.bit_length() + 7) // 8 or 1, "little")))
            i = k
        elif wt == 2:
            ln, k = leer_varint(buf, j)
            if ln is None:
                break
            campos.append((num, wt, buf[k:k + ln]))
            i = k + ln
        elif wt == 1:
            campos.append((num, wt, buf[j:j + 8]))
            i = j + 8
        elif wt == 5:
            campos.append((num, wt, buf[j:j + 4]))
            i = j + 4
        else:
            break
        ultimo = num
    return campos


def reconstruir(datos: bytes, off: int, esperado: Optional[str] = None) -> Optional[bytes]:
    """Bytes de un FileDescriptorProto estándar a partir del formato Google.

    Se han MEASURED dos variantes en este binario:

    * la ruta va en el campo 1 (repetido) como "proto_file:<ruta>", y el
      paquete en un SEGUNDO campo 1;
    * la ruta va en el campo 3 (repetido) como "<ruta>.proto" y el paquete
      en el campo 2 (que es el estandar).

    En ambos casos el resto de campos (4=mensajes, 5=enums, 6=servicios,
    12=syntax...) es un FileDescriptorProto normal y se copia tal cual.
    """
    campos = _campos(datos, off)
    if not campos:
        return None
    ruta = None
    paquete = None
    dependencias: List[bytes] = []
    for num, wt, v in campos:
        if wt != 2:
            continue
        t = v.decode("utf-8", "replace")
        if t.startswith("proto_file:"):
            cand = t[len("proto_file:"):]
        elif t.endswith(".proto") and (esperado is None or t.endswith(esperado + ".proto")
                                       or os.path.basename(t)[:-6] == esperado):
            cand = t
        else:
            continue
        if ruta is None and (esperado is None or cand.endswith(esperado + ".proto")
                             or os.path.basename(cand)[:-6] == esperado):
            ruta = cand
            continue
        if num == 3 and ruta is not None and t not in ("",):
            dependencias.append(v)
            continue
        if paquete is None and "." in t and "/" not in t and not t.endswith(".proto"):
            paquete = t
        elif paquete is None and t.startswith("package:"):
            paquete = t[len("package:"):]
    if not ruta or not ruta.endswith(".proto"):
        return None
    out = bytearray()
    rb = ruta.encode("utf-8")
    out.append(0x0A)
    out += _varint(len(rb))
    out += rb
    if paquete:
        pb = paquete.encode("utf-8")
        out.append(0x12)
        out += _varint(len(pb))
        out += pb
    for d in dependencias:
        out.append(0x1A)
        out += _varint(len(d))
        out += d
    for num, wt, v in campos:
        if num in (1, 2, 3):
            continue
        clave = (num << 3) | wt
        out += _varint(clave)
        if wt == 0:
            out += v
        elif wt == 2:
            out += _varint(len(v))
            out += v
        else:
            out += v
    return bytes(out)


def _varint(v: int) -> bytes:
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="Recupera los .proto en formato interno de Google")
    ap.add_argument("--binario", type=Path, required=True)
    ap.add_argument("--descartados", type=Path, required=True, help="descartados.tsv del extractor")
    ap.add_argument("--out", type=Path, required=True, help="descriptor_set.pb de salida")
    ap.add_argument("--nombres", type=Path, default=None,
                    help="fichero con los nombres de los .proto a recuperar (uno por linea)")
    ap.add_argument("--json", type=Path, default=None)
    args = ap.parse_args(argv)

    with open(args.binario, "rb") as f:
        datos = f.read()

    fs = descriptor_pb2.FileDescriptorSet()
    n = 0
    fallidos = 0
    with open(args.descartados, encoding="utf-8", errors="replace") as fh:
        next(fh, None)
        for linea in fh:
            p = linea.rstrip("\n").split("\t")
            if len(p) < 2:
                continue
            try:
                off = int(p[0], 16)
            except ValueError:
                continue
            nuevo = reconstruir(datos, off)
            if nuevo is None:
                fallidos += 1
                continue
            fd = descriptor_pb2.FileDescriptorProto()
            try:
                fd.ParseFromString(nuevo)
            except Exception:
                fallidos += 1
                continue
            if not (fd.message_type or fd.enum_type or fd.service or fd.package or fd.syntax):
                fallidos += 1
                continue
            fs.file.append(fd)
            n += 1

    if args.nombres:
        # "by name" mode: for each missing .proto, its text is searched in
        # the binary and the descriptor is reconstructed from there.  It is necessary
        # because extractor listener (0x0A + length + name) NOT
        # See the descriptors in Google format (they go in field 3).
        with open(args.nombres, encoding="utf-8") as fh:
            pedidos = [l.strip() for l in fh if l.strip()]
        for base in pedidos:
            patron = (base + ".proto").encode("utf-8")
            pos = 0
            while True:
                i = datos.find(patron, pos)
                if i < 0:
                    break
                pos = i + 1
                # the value starts after the length (varint) and the tag
                ln = i - 1
                while ln >= 0 and (datos[ln] & 0x80):
                    ln -= 1
                if ln < 0:
                    continue
                tag = ln - 1
                if tag < 0:
                    continue
                nuevo = reconstruir(datos, tag, esperado=base)
                if nuevo is None:
                    continue
                fd = descriptor_pb2.FileDescriptorProto()
                try:
                    fd.ParseFromString(nuevo)
                except Exception:
                    continue
                if not (fd.message_type or fd.enum_type or fd.service or fd.package or fd.syntax):
                    continue
                # hay varios descriptores con el MISMO basename (p.ej. las
                # dependencias "annotations.proto" de otros paquetes): se
                # queda con el mas RICO (el que mas mensajes/enums/servicios
                # aporta), que es el de verdad.
                rico = len(fd.message_type) + len(fd.enum_type) + len(fd.service)
                idx = None
                for k, prev in enumerate(fs.file):
                    if os.path.basename(prev.name)[:-6] == base:
                        idx = k
                        break
                if idx is None:
                    fs.file.append(fd)
                    n += 1
                else:
                    prev = fs.file[idx]
                    previo = len(prev.message_type) + len(prev.enum_type) + len(prev.service)
                    if rico > previo:
                        fs.file[idx] = fd
                        n += 1
                break

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(fs.SerializeToString())
    resumen = {
        "recuperados": n,
        "fallidos": fallidos,
        "descriptor_set": str(args.out),
        "bytes": args.out.stat().st_size,
        "mensajes": sum(len(f.message_type) for f in fs.file),
        "enums": sum(len(f.enum_type) for f in fs.file),
        "servicios": sum(len(f.service) for f in fs.file),
    }
    print(json.dumps(resumen, indent=2, ensure_ascii=False))
    if args.json:
        args.json.write_text(json.dumps(resumen, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
