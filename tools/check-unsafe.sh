#!/usr/bin/env bash
# check-unsafe.sh — el gate de `unsafe` de MegaDaemon.
#
# MEDIDO (2026-11-30, unificación del root): este script y
# `tools/check-unsafe.py` eran DOS implementaciones del mismo gate, con
# formatos de lista DISTINTOS (4 campos vs 5) ⇒ el `.py` daba 20 errores
# FALSOS ("no está declarado") sobre ficheros que sí lo estaban, y el `.sh`
# contaba como bloques de `unsafe` los que aparecen en COMENTARIOS.
#
# Ahora hay UNA sola implementación: `tools/check-unsafe.py` (que excluye
# comentarios, mide además `transmute`, `unsafe fn` y las notas `// Safety:`,
# y mide el REPO versionado con `git ls-files`).  Este fichero es su
# wrapper, para que los scripts que lo llaman en shell sigan funcionando.
#
# Uso:  bash tools/check-unsafe.sh          (sale 1 si hay un error)
#       bash tools/check-unsafe.sh --actualizar   (reescribe la lista con la
#                                                medición de ahora)

set -eu

AQUI="$(cd "$(dirname "$0")" && pwd)"
exec python3 "$AQUI/check-unsafe.py" "$@"
