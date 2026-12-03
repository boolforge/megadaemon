#!/usr/bin/env bash
# banco-tipos.sh — gate de TIPOS de la frontera (wrapper).
#
# El gate de TIPOS vive en `tools/banco-tipos.py` (este fichero es sólo el
# wrapper, como `check-unsafe.sh` -> `unsafe_gate.py`: una sola
# implementacion, y el shell no crece).
#
# MEASURED (2026-11-30): asi se cazaron 3 errores que `main` tenia
# (`libc::ptrace` con `c_int` donde glibc quiere `c_uint`, `libc::WALL` que no
# existe en libc 0.2.191, y un `clasificar`/`clasificar` mio) y se verifico
# la migracion de `inject.rs` a la frontera (sus 4 bloques `unsafe` a cero).
#
# Uso:  bash tools/banco-tipos.sh
set -eu
AQUI="$(cd "$(dirname "$0")" && pwd)"
exec python3 "$AQUI/banco-tipos.py" "$@"
