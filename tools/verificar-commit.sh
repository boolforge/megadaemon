#!/usr/bin/env bash
# Gate FAST and DIRECTED: checks ONLY the files of a commit.
#
# WHY IT EXISTS (MEASURED 2026-11-30)
# ---------------------------------
# `tools/check-sintaxis.sh` sweeps the WHOLE repo with `find` + one `rustfmt` per
# file.  With NFS saturated that is **minutes** of I/O and a load of
# dozens of formatters ⇒ kill the box (load 47-72 on 2 CPUs).  As
# integrator I need a gate that is fast and covers exactly what I need
# I am about to commit.
#
# WHAT IT CHECKS (and what it does NOT)
# --------------------------------------
# * `rustfmt --edition 2021 --check` on the given `.rs`: detect NO
# PARSEAN (which is what the syntax gate is really looking for) and, incidentally,
# that are formatted.
#  * `md-gates modulos` (Rust) if the commit touches `lib.rs` or any module
# of modules: EVERY declaration must resolve to a file (this is what
#    `rustfmt` NO ve: veredicto FALSO y E0583 en el crate).
#  * `tools/check-nativo.sh` if the commit touches product shell (the
#    nativization ratchet).
#
# Usage:
#   bash tools/verificar-commit.sh <path> [<path>...]
# bash tools/verify-commit.sh --staged (what's in the index)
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
      # A directory: its files are expanded (the gate looks at what is
      # commits, not the whole directory).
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
      # A module parent changes the geometry of the crate.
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
        # BLOCKING (same as global gate): if the file DOES NOT PARSE.
        if ! out="$(rustfmt --edition 2021 --emit stdout --quiet "$f" 2>&1 >/dev/null)"; then
          echo "::error file=$f::no parsea (sintaxis):"
          printf '%s\n' "$out" | head -8
          MAL=$((MAL + 1))
          continue
        fi
        # WARNING (NON-blocking): formatting is style, not syntax.  The
        # global doesn't block it either; Here it is notified so that it remains visible.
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
