#!/usr/bin/env bash
# Delivery of a block of work from an AGENT to root (uncompiled).
#
# FLEET PROTOCOL (2026-11-22, see docs/PROTOCOLO_FLOCKA.md):
# 1. The agent works on HIS branch (never main) and HIS worktree.
# 2. Commit in SMALL blocks (each file/function = one commit).
# 3. DOES NOT compile, DOES NOT test, DOES NOT push to main: root does it
# (the sandbox is 3 GB and parallel builds die from OOM).
# 4. Publish the SHA and the affected files in docs/COORDINATION.md.
#
# USO: tools/agente-entrega.sh "<mensaje>" [fichero...]
set -uo pipefail
MSG="${1:-}"
shift || true
RAIZ="$(git rev-parse --show-toplevel 2>/dev/null || echo .)"
cd "$RAIZ" || exit 1
RAMO="$(git rev-parse --abbrev-ref HEAD)"
SHA="$(git rev-parse --short HEAD)"
{
  echo ""
  echo "### Entrega de \`$RAMO\` — $(date -u +%FT%TZ)"
  echo "$MSG"
  [ "$#" -gt 0 ] && echo "- ficheros: $*"
  echo "- rama: \`$RAMO\` · SHA: \`$SHA\`"
  echo "- **NO compilado aqui**: lo compila y testea el root (sandbox de 3 GB)."
} >> docs/COORDINATION.md
echo "entrega registrada en docs/COORDINATION.md"
echo "rama: $RAMO"
echo "sha:  $SHA"
echo "ficheros: $*"
