#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""indice-unificado.py — un solo indice de las 161.682 funciones, con el motor
que produjo el pseudocodigo de cada una.

Cada motor escribe en su propia shard (``todo/<shard>/``) y con su propio
formato, de modo que hasta ahora habia que mirar 6+ indices para saber que se
tenia de cada funcion.  Este script los cruza y escribe:

  * ``indice-unificado.tsv``: addr · simbolo · fichero_go · linea · motor ·
    shard · bytes · ruta_del_c
  * ``indice-unificado.json``: el resumen por motor y por categoria

Es la pieza de navegacion: con este TSV se puede ir de cualquier funcion del
binario a su pseudocodigo, se sepa el motor que lo produjo.

uso:
  tools/regenerar-go/indice-unificado.py --corpus todo --tsv go.funcs.tsv \
      --salida docs/medidas/indice-unificado.tsv
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from collections import Counter
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

#: shard -> motor que lo produjo (medido, no supuesto)
MOTOR_DE_SHARD = {
    "s0": "ghidra-jvm",
    "s1": "ghidra-jvm",
    "s2": "ghidra-jvm",
    "rz0": "r2ghidra",
    "rzA": "r2ghidra",
    "rzB": "r2ghidra",
    "rzC": "r2ghidra",
    "rzD": "r2dec",
}


def leer_pclntab(ruta: Path) -> List[Tuple[int, str, str, str]]:
    filas: List[Tuple[int, str, str, str]] = []
    with open(ruta, encoding="utf-8", errors="replace") as f:
        for linea in f:
            p = linea.rstrip("\n").split("\t")
            if len(p) < 3:
                continue
            try:
                addr = int(p[0], 16)
            except ValueError:
                continue
            resto = p[2]
            fichero, _, ln = resto.rpartition(":")
            if "|" in resto:
                fichero = resto.split("|", 1)[1].strip()
                fichero, _, ln = fichero.rpartition(":")
            filas.append((addr, p[1].strip(), fichero.strip(), ln.strip()))
    return filas


def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="Indice unificado de todas las funciones")
    ap.add_argument("--corpus", type=Path, required=True, help="raiz del corpus (todo/)")
    ap.add_argument("--tsv", type=Path, default=Path("/workspace/agy-re/tools-out/go.funcs.tsv"))
    ap.add_argument("--salida", type=Path, required=True)
    ap.add_argument("--json", type=Path, default=None)
    args = ap.parse_args(argv)

    filas = leer_pclntab(args.tsv)
    print("[indice] funciones en el pclntab: %d" % len(filas), flush=True)

    # 1) el indice se construye desde los FICHEROS REALES, no desde los
    #    _index.tsv de cada shard: hay .c que existen pero no tienen fila en
    #    el indice (p.ej. los que se copiaron a mano), y al revés.  El nombre
    #    del .c es el simbolo saneado, y el simbolo -> direccion sale del
    #    pclntab.
    def sanea(s: str) -> str:
        return "".join(c if (c.isalnum() or c in "._-") else "_" for c in s)

    addr_de_simbolo: Dict[str, int] = {}
    for addr, sym, _f, _l in filas:
        addr_de_simbolo.setdefault(sym, addr)
    saneado_a_simbolo = {}
    for sym in addr_de_simbolo:
        saneado_a_simbolo.setdefault(sanea(sym), sym)

    por_direccion: Dict[int, Tuple[str, str, str]] = {}
    shards = sorted(d for d in os.listdir(args.corpus) if os.path.isdir(args.corpus / d))
    for shard in shards:
        base = args.corpus / shard
        motor = MOTOR_DE_SHARD.get(shard, "desconocido")
        n_fich = 0
        n_ok = 0
        # (a) el _index.tsv del shard: una fila por FUNCION (nombre + addr).
        idx = base / "_index.tsv"
        if idx.is_file():
            with open(idx, encoding="utf-8", errors="replace") as f:
                next(f, None)
                for linea in f:
                    q = linea.rstrip("\n").split("\t")
                    if len(q) < 5:
                        continue
                    try:
                        a = int(q[0], 16)
                    except ValueError:
                        continue
                    if len(q) > 5 and q[5].strip() not in ("1", "true", "True"):
                        continue
                    sym = q[1].strip()
                    if not sym:
                        continue
                    if motor == "ghidra-jvm":
                        a -= 0x100000      # Ghidra: vaddr + image base
                    if a in por_direccion:
                        continue
                    por_direccion[a] = (motor, shard, sym)
                    n_ok += 1
        # (b) los ficheros .c: en los shards de r2 el nombre del fichero ES
        #     el simbolo (un .c por funcion); en los de Ghidra el nombre es el
        #     del FICHERO Go (un .c con muchas funciones) y no aporta nada
        #     aqui, pero se cuentan para el resumen.
        for dp, _dn, fns in os.walk(base):
            for fn in fns:
                if not fn.endswith(".c"):
                    continue
                n_fich += 1
                if motor.startswith("r2"):
                    try:
                        if os.path.getsize(os.path.join(dp, fn)) <= 40:
                            continue
                    except OSError:
                        continue
                    sym = saneado_a_simbolo.get(fn[:-2])
                    if sym is None:
                        continue
                    a = addr_de_simbolo.get(sym)
                    if a is None or a in por_direccion:
                        continue
                    por_direccion[a] = (motor, shard, sym)
                    n_ok += 1
        print("[indice] shard %s: %d ficheros, %d funciones con cuerpo" % (shard, n_fich, n_ok),
              flush=True)

    print("[indice] funciones con pseudocodigo: %d de %d" % (len(por_direccion), len(filas)), flush=True)

    args.salida.parent.mkdir(parents=True, exist_ok=True)
    motores: Counter = Counter()
    cats: Counter = Counter()
    con_pseudo = 0
    with open(args.salida, "w", encoding="utf-8") as f:
        f.write("addr\tsimbolo\tfichero_go\tlinea\tmotor\tshard\n")
        for addr, sym, fichero, linea in filas:
            hit = por_direccion.get(addr)
            if hit is None:
                motores["ninguno"] += 1
                f.write("0x%x\t%s\t%s\t%s\t-\t-\n" % (addr, sym, fichero, linea))
                continue
            con_pseudo += 1
            motor, shard, _n = hit
            motores[motor] += 1
            cat = ("blaze-out" if fichero.startswith("blaze-out/")
                   else "autogenerado" if fichero == "<autogenerated>"
                   else "jetski" if fichero.startswith("third_party/jetski/")
                   else "runtime" if fichero.startswith("third_party/go/gc/")
                   else "golang-x" if fichero.startswith("third_party/golang/")
                   else "third_party" if fichero.startswith("third_party/")
                   else "resto")
            cats[(cat, motor)] += 1
            f.write("0x%x\t%s\t%s\t%s\t%s\t%s\n" % (addr, sym, fichero, linea, motor, shard))

    resumen = {
        "funciones": len(filas),
        "con_pseudocodigo": con_pseudo,
        "pct": round(100.0 * con_pseudo / max(1, len(filas)), 2),
        "por_motor": dict(motores.most_common()),
        "por_categoria_y_motor": {"%s/%s" % k: v for k, v in sorted(cats.items())},
    }
    print(json.dumps(resumen, indent=2, ensure_ascii=False))
    if args.json:
        args.json.write_text(json.dumps(resumen, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("[indice] -> %s" % args.salida)
    return 0


if __name__ == "__main__":
    sys.exit(main())
