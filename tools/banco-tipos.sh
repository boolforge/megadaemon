#!/usr/bin/env bash
# Verifica los TIPOS de los modulos de la frontera SIN compilar el crate.
#
# MEDIDO (2026-11-30): `tools/verificar-commit.sh` mira formato y geometria
# de modulos, pero no los tipos.  Este banco compila SOLO
# `rust-core/src/sys/{proc,ficheros}.rs` contra un replica del API de
# `rust-core/src/sys.rs`, con `rustc --emit=metadata` (sin cargo, sin
# enlazar, sin los 3 GB del crate): 4 segundos.
#
# NECESITA un rlib de `libc` ya compilado (lo produce cualquier `cargo` del
# repo).  Si no lo encuentra, NO falla: avisa y sale 0 (el CI es el validador
# de verdad; esto es el filete rapido).
set -uo pipefail
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ" || exit 1

# El rlib puede venir de una variable de entorno o de cualquier compilacion
# previa del repo (los agentes compilan en worktrees hermanos).
RLIB="${MD_LIBC_RLIB:-}"
if [ -z "$RLIB" ]; then
  for d in rust-core/target target ../f1check/target ../*/target /workspace/*/target /workspace/.*-target; do
    [ -d "$d" ] || continue
    r=$(find "$d" -name 'liblibc-*.rlib' 2>/dev/null | head -1)
    if [ -n "$r" ]; then RLIB="$r"; break; fi
  done
fi

if [ -z "$RLIB" ]; then
  echo "banco-tipos: no hay rlib de libc; se omite (el CI valida de verdad)"
  exit 0
fi

OUT=$(rustc --edition 2021 --crate-type lib --emit=metadata \
  --extern libc="$RLIB" tools/banco-tipos/banco.rs -o /dev/null 2>&1)
if [ -n "$OUT" ]; then
  echo "banco-tipos: ERRORES DE TIPO"
  echo "$OUT"
  exit 1
fi
echo "banco-tipos: OK (sys/proc.rs + sys/ficheros.rs, 0 errores de tipo)"
