#!/bin/sh
# ===========================================================================
# tools/mirror.sh -- the CONSTANT MIRRORS of the repository.
# ===========================================================================
#
# WHAT IT DOES
# ------------
#   1. pushes `main` and EVERY TAG to each mirror (GitLab, Codeberg, Gitea);
#   2. says which mirror is BEHIND (and by how much) and which one DIVERGED.
#
# WHY (the private-repository lane, 2026-12-04)
# -------------------------------------------
#   * the repository is going PRIVATE: the public URL of the releases stops
#     working for anybody without a token;
#   * a mirror that is CONSTANT is the way to keep a public copy of the
#     code without giving up the private development repository;
#   * a mirror that is BEHIND is worse than no mirror: it is a trap for the
#     reader who downloads an old binary believing it is the new one.  So the
#     check is part of the same script and it FAILS when a mirror is behind.
#
# THE TOKEN (not negotiable)
# -------------------------
#   * it NEVER goes to the argv (it would be visible in `ps`);
#   * it NEVER goes to a log;
#   * it is read from a 0600 file by an askpass script (0600) that git
#     calls: the URL of the remote has NO credential in it.
#
# THE ENVIRONMENTS (the secrets of the CI):
#
#   MD_MIRROR_<NAME>_URL      the URL of the remote (no credential in it)
#   MD_MIRROR_<NAME>_TOKEN    the token (the file with it: MD_MIRROR_TOKEN_FILE)
#   MD_MIRROR_NAMES           the names, separated by spaces (default: all)
#
# A remote without a token is skipped: a PUBLIC mirror does not need one.
#
# THE USE:
#
#   tools/mirror.sh --push     # push main + the tags, then check
#   tools/mirror.sh --check    # only check (what is behind)
#   tools/mirror.sh --push gitlab
#
# EXIT: 0 = every mirror is up to date; 1 = a mirror is behind or diverged.
# ===========================================================================
set -u

ACCION="check"
FILTROS=""
while [ $# -gt 0 ]; do
  case "$1" in
    --push) ACCION="push" ;;
    --check) ACCION="check" ;;
    -h|--help) sed -n '2,58p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) FILTROS="$FILTROS $1" ;;
  esac
  shift
done

# The repository (the origin of the mirror is THIS repository).
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ" || exit 2

# The names of the mirrors: the ones the owner declares.
NOMBRES="${MD_MIRROR_NAMES:-gitlab codeberg gitea}"

# The token of a mirror: it lives in a FILE (0600) written by the workflow.
# It is never in the argv and never in a log.
# The file of each mirror: MD_MIRROR_<NAME>_TOKEN_FILE.

# The file of the token of a mirror (empty if it has none).
token_file_de() {
  # The name of the mirror in UPPERCASE: the variable of the environment
  # is MD_MIRROR_<NAME>_TOKEN_FILE.
  _n=$(printf '%s' "$1" | tr '[:lower:]' '[:upper:]')
  eval "_f=\${MD_MIRROR_${_n}_TOKEN_FILE:-\${MD_MIRROR_TOKEN_FILE:-}}"
  printf '%s' "$_f"
}

# The askpass (0600): git calls it when the remote asks for a credential.
# The token is READ from the file: it never travels in the argv.
WORKDIR="${MD_MIRROR_WORKDIR:-${TMPDIR:-/tmp}}"
ASKS="$WORKDIR/.md-mirror-askpass.$$"
cleanup() { rm -f "$ASKS" 2>/dev/null; }
trap cleanup EXIT INT TERM

# The user of the mirrors: the one of the repository.
USUARIO="${MD_MIRROR_USER:-oauth2}"

preparar_askpass() {
  [ -n "$1" ] || return 1
  [ -f "$1" ] || return 1
  mkdir -p "$WORKDIR" 2>/dev/null
  {
    echo '#!/bin/sh'
    echo 'case "$1" in'
    echo '  *Username*) printf '%s\\n' "$MD_MIRROR_USER" ;;'
    echo '  *) cat "$MD_MIRROR_TOKEN_FILE" 2>/dev/null ;;'
    echo 'esac'
  } > "$ASKS" 2>/dev/null || return 1
  chmod 700 "$ASKS" 2>/dev/null
  return 0
}

# The short SHA (7 characters): what a human reads.
_corto() { printf '%s' "$1" | cut -c1-7; }

# The URL of a mirror (without any credential in it).
url_de() {
  # The name of the mirror in UPPERCASE: the variable of the environment
  # is MD_MIRROR_<NAME>_URL.
  _n=$(printf '%s' "$1" | tr '[:lower:]' '[:upper:]')
  eval "_u=\${MD_MIRROR_${_n}_URL:-}"
  printf '%s' "$_u"
}

# The SHA of a ref in a remote (empty if the remote does not have it).
sha_de() {
  _url="$1"; _ref="$2"
  [ -n "$_url" ] || return 1
  GIT_TERMINAL_PROMPT=0 git ls-remote "$_url" "$_ref" 2>/dev/null | awk '{print $1; exit}'
}

# The mirrors reviewed (the ones with a URL) and the ones with a problem.
CHEQUEOS=0
FALLOS=0

for NOMBRE in $NOMBRES; do
  # The filter (the names the owner asked for).  WITHOUT a filter every
  # mirror is checked: an empty filter must not skip everything.
  if [ -n "$FILTROS" ]; then
    case " $FILTROS " in
      *" $NOMBRE "*) : ;;
      *) continue ;;
    esac
  fi
  URL=$(url_de "$NOMBRE")
  if [ -z "$URL" ]; then
    echo "[$NOMBRE] sin URL: se salta (el dueño no lo ha declarado)"
    continue
  fi
  CHEQUEOS=$((CHEQUEOS+1))
  LOCAL=$(git rev-parse HEAD 2>/dev/null)
  if [ -z "$LOCAL" ]; then
    echo "[$NOMBRE] no se puede comprobar: este repositorio no tiene commits"
    FALLOS=$((FALLOS+1))
    continue
  fi
  REMOTO=$(sha_de "$URL" refs/heads/main)
  if [ -z "$REMOTO" ]; then
    echo "[$NOMBRE] el mirror NO tiene la rama main (todavía no se ha empujado)"
    FALLOS=$((FALLOS+1))
    continue
  fi
  if [ "$REMOTO" = "$LOCAL" ]; then
    echo "[$NOMBRE] al día ($(_corto "$LOCAL"))"
    continue
  fi
  # Behind or diverged?
  if git merge-base --is-ancestor "$REMOTO" "$LOCAL" 2>/dev/null; then
    ATRAS=$(git rev-list --count "$REMOTO..$LOCAL" 2>/dev/null || echo "?")
    echo "[$NOMBRE] ATRASADO: $ATRAS commit(s) (tiene $(_corto "$REMOTO"), hay $(_corto "$LOCAL"))"
    FALLOS=$((FALLOS+1))
  else
    echo "[$NOMBRE] DIVERGIDO: el mirror tiene $(_corto "$REMOTO") y este repositorio $(_corto "$LOCAL") (NO es un antepasado): hay que resolverlo a mano"
    FALLOS=$((FALLOS+1))
  fi
done

# --- el push -------------------------------------------------------------
if [ "$ACCION" = "push" ]; then
  # The askpass is prepared once: the token of each mirror is exported
  # before its own push (the file it reads changes with the mirror).
  if [ -n "$(token_file_de gitlab)$(token_file_de codeberg)$(token_file_de gitea)" ]; then
    preparar_askpass "$(token_file_de gitlab)" || true
    export GIT_ASKPASS="$ASKS" MD_MIRROR_USER="$USUARIO"
    export GIT_TERMINAL_PROMPT=0
  fi
  for NOMBRE in $NOMBRES; do
    # The filter (the names the owner asked for).  WITHOUT a filter every
  # mirror is checked: an empty filter must not skip everything.
  if [ -n "$FILTROS" ]; then
    case " $FILTROS " in
      *" $NOMBRE "*) : ;;
      *) continue ;;
    esac
  fi
    URL=$(url_de "$NOMBRE")
    [ -n "$URL" ] || continue
    TF=$(token_file_de "$NOMBRE")
    if [ -n "$TF" ] && [ -f "$TF" ]; then
      export MD_MIRROR_TOKEN_FILE="$TF"
    fi
    echo "[$NOMBRE] empujando main y las etiquetas..."
    # NUNCA `--force`: la regla dura del repositorio es no reescribir main.
    # Si el mirror diverge, el push falla y el chequeo lo dice.
    if git push "$URL" "refs/heads/main:refs/heads/main" 2>&1 | sed 's/^/  /'; then
      :
    else
      echo "[$NOMBRE] el push de main FALLÓ (¿divergido?): el espejo queda ATRASADO"
    fi
    TAGN=$(git tag | wc -l | tr -d ' ')
    if [ "$TAGN" -gt 0 ]; then
      echo "[$NOMBRE] empujando $TAGN etiqueta(s)..."
      git push "$URL" "refs/tags/*:refs/tags/*" 2>&1 | sed 's/^/  /' || \
        echo "[$NOMBRE] el push de las etiquetas FALLÓ"
    fi
  done
fi

if [ "$FALLOS" -gt 0 ]; then
  echo "RESULTADO: $FALLOS espejo(s) con problema (de $CHEQUEOS revisados)"
  exit 1
fi
echo "RESULTADO: todos los espejos están al día"
exit 0
