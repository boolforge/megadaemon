#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""gemelas-byte.py — localiza funciones byte a byte idénticas ("byte marching").

El enlazador de Go deduplica el código (la opción `-w`): dos funciones con el
mismo cuerpo comparten el mismo código en el binario.  Eso explica por qué hay
funciones sin pseudocódigo: su gemela (idéntica byte a byte) sí lo tiene.

Este script:
  1. calcula el hash del cuerpo de cada función del pclntab (acotado);
  2. agrupa las que tienen el MISMO hash;
  3. para cada función sin pseudocódigo, busca una gemela que sí lo tenga y
     escribe el par (sin pseudocodigo -> con pseudocodigo).

Salida: un TSV `gemela.tsv` con addr_sin, simbolo_sin, addr_con, simbolo_con,
hash.  Con eso, el pseudocódigo de la gemela es el de la función (el cuerpo es
el mismo; lo único que cambia es el símbolo y la dirección).

uso:
  tools/regenerar-go/gemelas-byte.py --tsv go.funcs.tsv --bin binario \
      --indice docs/medidas/indice-unificado.tsv --salida gemelas.tsv
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from collections import defaultdict
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

#: cuerpo leido por funcion para el hash (acotado: 4 KiB basta para
#: distinguir cuerpos y evita leer megabytes de funciones enormes)
MAX_BYTES = 4096


def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="Busca funciones byte a byte identicas")
    ap.add_argument("--tsv", type=Path, default=Path("/workspace/agy-re/tools-out/go.funcs.tsv"))
    ap.add_argument("--bin", type=Path, default=Path("/workspace/agy-re/liblanguage_server.so"))
    ap.add_argument("--indice", type=Path, required=True, help="indice unificado (TSV)")
    ap.add_argument("--salida", type=Path, required=True)
    ap.add_argument("--json", type=Path, default=None)
    args = ap.parse_args(argv)

    # funciones del pclntab (addr, simbolo)
    funcs: List[Tuple[int, str]] = []
    with open(args.tsv, encoding="utf-8", errors="replace") as f:
        for linea in f:
            p = linea.rstrip("\n").split("\t")
            if len(p) < 2:
                continue
            try:
                a = int(p[0], 16)
            except ValueError:
                continue
            funcs.append((a, p[1].strip()))
    funcs.sort()
    addrs = [a for a, _s in funcs]
    tam = {}
    for i, (a, _s) in enumerate(funcs):
        nxt = addrs[i + 1] if i + 1 < len(addrs) else a
        tam[a] = nxt - a

    # que funciones tienen pseudocodigo (motor != "-")
    con_pseudo: Dict[str, str] = {}
    with open(args.indice, encoding="utf-8", errors="replace") as f:
        next(f, None)
        for linea in f:
            p = linea.rstrip("\n").split("\t")
            if len(p) >= 6 and p[5] not in ("-", ""):
                con_pseudo[p[1]] = p[5]

    print("[gemelas] funciones: %d · con pseudocodigo: %d" % (len(funcs), len(con_pseudo)), flush=True)

    # hash del cuerpo
    grupos: Dict[bytes, List[int]] = defaultdict(list)
    f = open(args.bin, "rb")
    leidos = 0
    for a, _s in funcs:
        n = min(MAX_BYTES, max(16, tam.get(a, 16)))
        f.seek(a)
        d = f.read(n)
        if len(d) < 16:
            continue
        grupos[hashlib.sha1(d).digest()].append(a)
        leidos += 1
    f.close()
    print("[gemelas] cuerpos hasheados: %d · grupos: %d" % (leidos, len(grupos)), flush=True)

    # para cada funcion SIN pseudocodigo, buscar gemela CON pseudocodigo
    pares = []
    por_addr = dict(funcs)
    for _h, grupo in grupos.items():
        if len(grupo) < 2:
            continue
        con = [a for a in grupo if por_addr[a] in con_pseudo]
        sin = [a for a in grupo if por_addr[a] not in con_pseudo]
        if not con or not sin:
            continue
        for a in sin:
            # se elige la gemela con pseudocodigo
            for b in con:
                pares.append((a, por_addr[a], b, por_addr[b], con_pseudo[por_addr[b]]))
                break

    args.salida.parent.mkdir(parents=True, exist_ok=True)
    with open(args.salida, "w", encoding="utf-8") as fh:
        fh.write("addr_sin\tsimbolo_sin\taddr_con\tsimbolo_con\tmotor\n")
        for a, sa, b, sb, motor in pares:
            fh.write("0x%x\t%s\t0x%x\t%s\t%s\n" % (a, sa, b, sb, motor))
    resumen = {
        "funciones": len(funcs),
        "con_pseudocodigo": len(con_pseudo),
        "grupos_de_codigo_identico": len(grupos),
        "funciones_con_gemela_con_pseudocodigo": len(pares),
    }
    print(json.dumps(resumen, indent=2, ensure_ascii=False))
    if args.json:
        args.json.write_text(json.dumps(resumen, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("[gemelas] -> %s" % args.salida)
    return 0


if __name__ == "__main__":
    sys.exit(main())
