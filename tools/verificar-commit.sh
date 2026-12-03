#!/usr/bin/env bash
# Gate RÁPIDO y DIRIGIDO: comprueba SÓLO los ficheros de un commit.
#
# POR QUÉ EXISTE (MEASURED 2026-11-30)
# ---------------------------------
# `tools/check-sintaxis.sh` barre TODO el repo con `find` + un `rustfmt` por
# fichero.  Con el NFS saturado eso son **minutos** de I/O y una carga de
# decenas de formateadores ⇒ mata la caja (load 47-72 en 2 CPUs).  Como
# integrador necesito un gate que Sea rápido y que cubra exactamente lo que
# voy a commitear.
#
# QUÉ COMPRUEBA (y qué NO)
# -------------------------
#  * `rustfmt --edition 2021 --check` sobre los `.rs` dados: detecta que NO
#    PARSEAN (que es lo que el gate de sintaxis busca de verdad) y, de paso,
#    que están formateados.
#  * `md-gates modulos` (Rust) si el commit toca `lib.rs` o cualquier padre
#    de módulos: TODA declaración debe resolver a un fichero (es lo que
#    `rustfmt` NO ve: veredicto FALSO y E0583 en el crate).
#  * `tools/check-nativo.sh` si el commit toca shell de producto (el ratchet
#    de nativización).
#
# Uso:
#   bash tools/verificar-commit.sh <ruta> [<ruta>...]
#   bash tools/verificar-commit.sh --staged     (lo que hay en el índice)
set -uo pipefail
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ" || exit 1

RUSTFMT=0
MODULOS=0
NATIVO=0
ARCHIVOS=()

if [ "${1:-}" = "--staged" ]; then
  while IFS= read -r f; do
    [ -n "$f" ] && ARCHIVOS+=("$f")
  done < <(git diff --cached --name-only --diff-filter=ACMR)
else
  for f in "$@"; do
    if [ -d "$f" ]; then
      # Un directorio: se expanden sus ficheros (el gate mira lo que se
      # commitea, no el directorio entero).
      while IFS= read -r g; do
        ARCHIVOS+=("$g")
      done < <(find "$f" -type f -not -path '*/target/*' | sort)
    else
      ARCHIVOS+=("$f")
    fi
  done
fi

[ "${#ARCHIVOS[@]}" -eq 0 ] && { echo "verificar-commit: no hay ficheros"; exit 0; }

for f in "${ARCHIVOS[@]}"; do
  case "$f" in
    *.rs)
      RUSTFMT=1
      # Un padre de módulos cambia la geometría del crate.
      case "$f" in
        rust-core/src/lib.rs|rust-core/src/main.rs) MODULOS=1 ;;
      esac
      ;;
    *.sh)
      case "$f" in
        deploy/*|tools/*) NATIVO=1 ;;
      esac
      ;;
  esac
done

MAL=0

if [ "$RUSTFMT" -eq 1 ]; then
  echo "── rustfmt sobre $(echo "${ARCHIVOS[@]}" | tr ' ' '\n' | grep -c '\.rs$') fichero(s) ──"
  for f in "${ARCHIVOS[@]}"; do
    case "$f" in
      *.rs)
        # BLOQUEANTE (igual que el gate global): si el fichero NO PARSEA.
        if ! out="$(rustfmt --edition 2021 --emit stdout --quiet "$f" 2>&1 >/dev/null)"; then
          echo "::error file=$f::no parsea (sintaxis):"
          printf '%s\n' "$out" | head -8
          MAL=$((MAL + 1))
          continue
        fi
        # AVISO (NO bloqueante): el formato es estilo, no sintaxis.  El gate
        # global tampoco lo bloquea; aqui se avisa para que quede visible.
        if ! rustfmt --edition 2021 --check "$f" >/dev/null 2>&1; then
          echo "AVISO: $f no esta formateado (no bloquea)"
        fi
        ;;
    esac
  done
fi

if [ "$MODULOS" -eq 1 ]; then
  echo "── geometría de módulos ──"
  [ -x crates/gates/target/release/md-gates ] || cargo build --release --offline --manifest-path crates/gates/Cargo.toml
  if ! out="$(crates/gates/target/release/md-gates modulos rust-core/src 2>&1)"; then
    printf '%s\n' "$out"
    MAL=$((MAL + 1))
  else
    printf '%s\n' "$out" | tail -1
  fi
fi

if [ "$NATIVO" -eq 1 ]; then
  echo "── ratchet de nativización ──"
  if ! out="$(bash tools/check-nativo.sh 2>&1)"; then
    printf '%s\n' "$out"
    MAL=$((MAL + 1))
  else
    printf '%s\n' "$out" | tail -2
  fi
fi

if [ "$MAL" -gt 0 ]; then
  echo "GATE DIRIGIDO ROTO en $MAL comprobación(es)"
  exit 1
fi
echo "gate dirigido OK (${#ARCHIVOS[@]} fichero(s))"
