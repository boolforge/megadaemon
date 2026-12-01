#!/usr/bin/env python3
"""Integra una rama del fleet en la rama de integracion, fichero a fichero.

POR QUE ESTA HECHA ASI
---------------------
El fleet deja ramas con contenido que a veces YA esta en el arbol (los
frentes se copiaron con `git checkout <rama> -- <rutas>`, no con un merge) y
a veces no.  Un `git merge` a ciegas de esas ramas da conflictos add/add o
"already applied" y obliga a resolverlos a mano, uno a uno.

Este script hace el TRABAJO PESADO y deja la DECISION solo donde hay una
decision real:

  IDENTICO   el blob de la rama es el mismo que el de HEAD  => ya esta
             integrado, no se toca nada.
  AUSENTE    el fichero no esta en HEAD                      => se trae de
             la rama (el frente es su dueno).
  DIFIERE    los dos existen y son distintos                 => NO se toca
             solo: se avisa y el root decide.

uso:
    python3 tools/integrar-rama.py <rama>            # plan (no toca nada)
    python3 tools/integrar-rama.py <rama> --aplicar  # aplica lo AUSENTE
    python3 tools/integrar-rama.py --todas            # plan de todas
"""
import argparse
import os
import subprocess
import sys

BASE = "origin/main"


def git(*args, check=False):
    r = subprocess.run(["git"] + list(args), capture_output=True, text=True)
    if check and r.returncode != 0:
        raise SystemExit("git %s -> %s" % (" ".join(args), r.stderr.strip()[:400]))
    return r.stdout.strip()


def blob(rama, ruta):
    r = subprocess.run(["git", "rev-parse", "%s:%s" % (rama, ruta)],
                       capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else None


def en_main(ruta):
    """Blob del fichero en la BASE (`origin/main`), NO en el HEAD actual.

    MEASURED (2026-11-30): antes comparaba contra `HEAD:<ruta>`, o sea el
    worktree desde el que se ejecuta el script.  Ejecutado desde cualquier
    worktree que NO sea `main` (el caso normal: cada agente tiene el suyo),
    todo fichero de la rama daba "IDENTICO (ya integrado)" => el root
    integraba NADA y el trabajo se perdia EN SILENCIO.  Ahora la referencia
    es siempre `origin/main`, que es contra quien se decide integrar.
    """
    r = subprocess.run(["git", "rev-parse", "%s:%s" % (BASE, ruta)],
                       capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else None


def carga():
    """La carga y la memoria (para no saturar la caja)."""
    try:
        la = float(open("/proc/loadavg").read().split()[0])
    except Exception:
        la = 0.0
    try:
        mem = {}
        for l in open("/proc/meminfo"):
            k, _, v = l.partition(":")
            mem[k] = int(v.split()[0])
        libre = mem.get("MemAvailable", 0) // 1024
    except Exception:
        libre = 0
    return la, libre


def plan(rama):
    ficheros = [f for f in git("diff", "--name-only", "%s...%s" % (BASE, rama)).splitlines() if f]
    identico, ausente, difiere, borrado = [], [], [], []
    for f in ficheros:
        b = blob(rama, f)
        h = en_main(f)
        if b is None:
            continue
        if h is None:
            ausente.append(f)
        elif h == b:
            identico.append(f)
        else:
            difiere.append(f)
    return ficheros, identico, ausente, difiere


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("rama", nargs="?")
    ap.add_argument("--aplicar", action="store_true")
    ap.add_argument("--todas", action="store_true")
    args = ap.parse_args()

    if args.todas:
        out = git("for-each-ref", "--format=%(refname:short)", "refs/heads")
        for r in out.splitlines():
            if not r or r == "HEAD":
                continue
            _, ident, aus, dif = plan(r)
            if not ident and not aus and not dif:
                continue
            print("%-42s identicos=%-4d ausentes=%-4d distintos=%-4d" %
                  (r, len(ident), len(aus), len(dif)))
        return 0

    if not args.rama:
        print("falta la rama")
        return 2
    rama = args.rama
    la, libre = carga()
    print("rama: %s   (carga %.2f · memoria disponible %d MB)" % (rama, la, libre))
    if la > 8:
        print("AVISO: carga alta (%.2f): se sigue, pero sin lanzar nada mas "
              "en paralelo." % la)

    ficheros, identico, ausente, difiere = plan(rama)
    commits = git("log", "--oneline", "--no-merges", "%s..%s" % (BASE, rama)).splitlines()
    print("commits unicos: %d · ficheros: %d" % (len(commits), len(ficheros)))
    for c in commits:
        print("   ", c)
    print("IDENTICOS (ya integrados): %d" % len(identico))
    print("AUSENTES (se traen de la rama): %d" % len(ausente))
    for f in ausente:
        print("   + %s" % f)
    print("DISTINTOS (decision del root): %d" % len(difiere))
    for f in difiere:
        print("   ? %s" % f)

    if args.aplicar and ausente:
        # `git checkout <rama> -- <rutas>` actualiza el indice Y el arbol.
        git("checkout", rama, "--", *ausente)
        print("APLICADO: %d fichero(s) de %s" % (len(ausente), rama))
        la2, libre2 = carga()
        print("tras aplicar: carga %.2f · memoria disponible %d MB" % (la2, libre2))
    elif args.aplicar:
        print("nada que aplicar")
    return 0


if __name__ == "__main__":
    sys.exit(main())
