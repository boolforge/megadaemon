#!/usr/bin/env bash
# check-unsafe.sh — el gate de `unsafe` de MegaDaemon (wrapper).
#
# MEASURED (2026-11-30, unificación del root): el repo tenía TRES
# implementaciones del mismo gate (`check-unsafe.sh`, `check-unsafe.py` y
# `unsafe_gate.py`) con formatos de lista DISTINTOS ⇒ se contradecían
# (20 errores falsos por un lado, `unsafe` en comentarios contado por otro).
#
# Ahora hay UNA: `tools/unsafe_gate.py` (+ `tools/unsafe-ceiling.tsv`, su
# ratchet).  Este fichero es su wrapper, porque es el nombre que consume el
# CI (`bash tools/check-unsafe.sh`).
#
# Uso:  bash tools/check-unsafe.sh            (sale 1 si el ratchet falla)
#       bash tools/check-unsafe.sh --print    (sólo el inventario)
#       bash tools/check-unsafe.sh --update   (reescribe el techo medido)

set -eu

AQUI="$(cd "$(dirname "$0")" && pwd)"
exec python3 "$AQUI/unsafe_gate.py" "$@"
