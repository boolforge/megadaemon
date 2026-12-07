#!/usr/bin/env bash
# integrate-front.sh — integrates the work of ONE nativization front.
#
# The root (the main agent) is the ONLY integrator: the agents deliver
# a branch and this script does the MECHANICAL part, which is always the same:
#
#   1. cherry-pick del commit del frente;
#   2. regenerar `rust-core/src/mobile/mod.rs` y `rust-core/src/pc/mod.rs`
# with the modules there are (SINGLE SOURCE: no one declares them by hand);
#   3. declarar `pub mod movil;` / `pub mod pc;` en `rust-core/src/lib.rs`
#      (gate `declared_modules.rs`: un módulo sin declarar rompe el CI);
# 4. FORCE the gates: syntax + YAML + the nativization gate.
#
# What it does NOT do (and it is from the root, by hand): semantic rewiring
# (`stack.rs`, `supervisor.rs`, `bundle.rs`, el CLI) y el borrado de los
# scripts de shell ya sustituidos.
#
# Uso:
#   bash tools/integrar-frente.sh <rama-o-sha> "<mensaje del commit>"
#
# Con `--sin-commit` deja los cambios en el árbol (para revisarlos).

set -u

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ" || exit 1

REF="${1:-}"
MSG="${2:-}"
SIN_COMMIT=0
BORRAR=()
for a in "${@:3}"; do
  case "$a" in
    --sin-commit) SIN_COMMIT=1 ;;
    --borrar-shell) continue ;;
    --) continue ;;
    *) BORRAR+=("$a") ;;
  esac
done

if [ -z "$REF" ] || [ -z "$MSG" ]; then
  echo "uso: bash tools/integrar-frente.sh <rama-o-sha> \"<mensaje>\" [--sin-commit]"
  exit 2
fi

fallar() {
  echo "FALLO: $*"
  exit 1
}

echo "== 1) cherry-pick de $REF =="
git cherry-pick "$REF" || fallar "el cherry-pick de $REF no aplico limpio (resuelvelo a mano)"

echo "== 2) mod.rs regenerados =="
for d in movil pc; do
  dir="rust-core/src/$d"
  if [ ! -d "$dir" ]; then
    continue
  fi
  {
    echo "//! Modulos del frente \`$d\` (GENERADO por tools/integrar-frente.sh)."
    echo "//!"
    echo "//! No editar a mano: se regenera al integrar un frente."
    echo
    for f in "$dir"/*.rs; do
      [ -e "$f" ] || continue
      b="$(basename "$f" .rs)"
      [ "$b" = "mod" ] && continue
      echo "pub mod $b;"
    done
  } > "$dir/mod.rs"
  echo "  $dir/mod.rs"
done

echo "== 3) lib.rs =="
for m in movil pc; do
  if [ -d "rust-core/src/$m" ] && ! grep -qE "^\s*pub mod $m;" rust-core/src/lib.rs; then
    # se inserta en orden alfabetico, al lado de otro modulo similar
    if grep -qE "^\s*pub mod protocol_acp;" rust-core/src/lib.rs; then
      sed -i "s|^\(\s*\)pub mod protocol_acp;|\1pub mod protocol_acp;\n\1pub mod $m;|" rust-core/src/lib.rs
    else
      sed -i "s|^\(\s*\)pub mod skills;|\1pub mod $m;\n\1pub mod skills;|" rust-core/src/lib.rs
    fi
    echo "  pub mod $m; declarado"
  fi
done

echo "== 4) shell ya nativizado: se retira del allowlist =="
# Each nativized script is DELETED from the repo and leaves the whitelist: thus the
# meter goes up in the same step and the shell cannot return (the ratchet).
for s in "${BORRAR[@]:-}"; do
  [ -n "$s" ] || continue
  if [ -f "$s" ]; then
    git rm -q "$s" && echo "  borrado: $s"
  fi
  python3 - "$s" <<'PY'
import sys
s = sys.argv[1]
p = "tools/nativo-allowlist.txt"
lineas = open(p, encoding="utf-8").read().splitlines(True)
salida = [l for l in lineas if not l.startswith(s + "|")]
open(p, "w", encoding="utf-8").write("".join(salida))
PY
done
if [ "${#BORRAR[@]}" -gt 0 ]; then
  bash tools/check-nativo.sh
fi

echo "== 5) gates =="
bash tools/check-sintaxis.sh > /tmp/gates-sintaxis.log 2>&1 || {
  cat /tmp/gates-sintaxis.log
  fallar "check-sintaxis.sh"
}
tail -2 /tmp/gates-sintaxis.log
python3 tools/yaml_lint.py .github/workflows/*.yml > /tmp/gates-yaml.log 2>&1 || {
  cat /tmp/gates-yaml.log
  fallar "yaml_lint.py"
}
tail -1 /tmp/gates-yaml.log
bash tools/check-nativo.sh || fallar "el gate de nativizacion"

if [ "$SIN_COMMIT" = "1" ]; then
  echo "== cambios en el arbol (sin commit) =="
  git status --short
  exit 0
fi

git add rust-core/src/lib.rs rust-core/src/movil rust-core/src/pc tools/nativo-allowlist.txt 2>/dev/null
git commit -q -F - <<EOF
$MSG

Co-Authored-By: Mavis <mavis@agy.internal>
EOF
echo "== commit hecho =="
git log --oneline -1
git status --short
