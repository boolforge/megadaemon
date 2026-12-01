#!/usr/bin/env bash
# MEDIDOR DE `unsafe` DEL CORE RUST.
#
# Qué mide
# --------
#   * bloques `unsafe {` por módulo (el nº que hay que bajar),
#   * `unsafe fn` / `unsafe impl` (los que necesitan `# Safety`),
#   * `transmute` (prohibido por el plan: se ELIMINA, no se mueve),
#   * `select`/`fd_set` a mano (el plan los quiere ver `poll`),
#   * `unwrap()`/`expect()`/`panic!` en CÓDIGO DE PRODUCCIÓN,
#   * y si el `unsafe` se ha CONFINADO en el módulo frontera `src/sys.rs`.
#
# Para qué
# --------
# El objetivo es "nativización al 100 % con la máxima calidad".  Eso no se
# demuestra con una frase: se demuestra con un NÚMERO antes y un NÚMERO
# después.  Este script es el que da los números y el que hace que la
# mejora NO se deshaga con el siguiente commit.
#
# Uso:
#   tools/medir-unsafe.sh                 # mide e imprime el informe
#   tools/medir-unsafe.sh --json          # salida JSON (para el CI)
#   tools/medir-unsafe.sh --base <fichero># compara con una base y sale 1
#                                        #   si ha PEORADO (ratchet)
#   tools/medir-unsafe.sh --write-base <fichero>
#
# MEASURED 2026-11-30 (SM-G998B / NAS): base de partida = 131 bloques
# `unsafe {` en 22 ficheros, 8 `transmute`, 7 `unsafe fn`/`unsafe impl`.
set -u

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
CORE="$RAIZ/rust-core/src"
FRONTERA="sys.rs"

json=0
base=""
write_base=""
while [ $# -gt 0 ]; do
  case "$1" in
    --json) json=1 ;;
    --base) base="${2:-}"; shift ;;
    --write-base) write_base="${2:-}"; shift ;;
    --help|-h) sed -n '2,26p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) printf 'opción desconocida: %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done

[ -d "$CORE" ] || { printf 'no encuentro %s\n' "$CORE" >&2; exit 2; }

# --- El código de PRODUCCIÓN es el que no está dentro de `#[cfg(test)]`.
# Para eso se quita del análisis todo lo que va desde un `#[cfg(test)]`
# hasta el final del módulo: en este repo los tests de unidad están al
# final del fichero y no hay `mod tests` anidados que reabran el módulo.
prod_files() {
  find "$CORE" -name '*.rs' -type f | sort
}

conta() { # <patrón de grep> -> nº de coincidencias
  local pat="$1"
  shift
  grep -rn --include='*.rs' -E "$pat" "$@" 2>/dev/null | wc -l
}

# `unwrap`/`expect`/`panic!` en producción: se cuentan por fichero quitando
# el bloque de tests.  Un `unwrap()` en un test es correcto; en producción
# es un panic no manejado.
unwrap_prod=0
ficheros_unwrap=""
while IFS= read -r f; do
  [ -n "$f" ] || continue
  n=$(awk '/^#\[cfg\(test\)\]/{salir=1} !salir' "$f" 2>/dev/null \
      | grep -cE '\.unwrap\(\)|\.expect\(|panic!\(' 2>/dev/null || true)
  n="${n:-0}"
  if [ "$n" -gt 0 ]; then
    unwrap_prod=$((unwrap_prod + n))
    ficheros_unwrap="$ficheros_unwrap$f:$n
"
  fi
done <<EOF
$(prod_files)
EOF

TOTAL_UNSAFE=$(conta 'unsafe \{' "$CORE")
TOTAL_TRANSMUTE=$(conta 'mem::transmute|transmute_copy|transmute::<|transmute\(' "$CORE")
TOTAL_UNSAFE_FN=$(conta '(^|[^a-zA-Z_])unsafe fn |(^|[^a-zA-Z_])unsafe impl ' "$CORE")
TOTAL_SELECT=$(conta 'libc::select|fd_set|FD_SET|FD_ZERO' "$CORE")
TOTAL_POLL=$(conta 'libc::poll|pollfd' "$CORE")
TOTAL_INET=$(conta 'inet_pton' "$CORE")
TOTAL_TRANSMUTE_FUERA=$(conta 'mem::transmute|transmute_copy|transmute::<|transmute\(' "$CORE" --exclude="$FRONTERA")
TOTAL_UNSAFE_FUERA=$(conta 'unsafe \{' "$CORE" --exclude="$FRONTERA")

# --- ¿El `unsafe` está confinado? (plan: TODO en src/sys.rs) ---
CONFINADO="no"
modulos_con_unsafe=$(grep -rl --include='*.rs' -E 'unsafe \{' "$CORE" 2>/dev/null | wc -l)
fuera_de_frontera=$(grep -rl --include='*.rs' -E 'unsafe \{' "$CORE" 2>/dev/null \
  | grep -v "/$FRONTERA$" | sed "s#^$CORE/##" | tr '\n' ' ')
if [ "$modulos_con_unsafe" -le 1 ] && [ "$TOTAL_UNSAFE_FUERA" -eq 0 ]; then
  CONFINADO="si"
fi

# --- El informe por módulo ---
detalle=""
while IFS= read -r f; do
  [ -n "$f" ] || continue
  n=$(grep -cE 'unsafe \{' "$f" 2>/dev/null || true)
  t=$(grep -cE 'mem::transmute|transmute_copy|transmute::<|transmute\(' "$f" 2>/dev/null || true)
  u=$(grep -cE '\.unwrap\(\)|\.expect\(|panic!\(' "$f" 2>/dev/null || true)
  [ "$n" -eq 0 ] && [ "$t" -eq 0 ] && [ "$u" -eq 0 ] && continue
  rel="${f#$CORE/}"
  detalle="$detalle$rel\t$n\t$t\t$u
"
done <<EOF
$(prod_files)
EOF

if [ "$json" = "1" ]; then
  printf '{"bloques_unsafe":%s,"modulos_con_unsafe":%s,"transmute":%s,"transmute_fuera_frontera":%s,"unsafe_fn_impl":%s,"select_manual":%s,"poll":%s,"inet_pton":%s,"unwrap_prod":%s,"confinado_en_frontera":"%s","modulos_fuera_de_frontera":"%s"}\n' \
    "$TOTAL_UNSAFE" "$modulos_con_unsafe" "$TOTAL_TRANSMUTE" "$TOTAL_TRANSMUTE_FUERA" \
    "$TOTAL_UNSAFE_FN" "$TOTAL_SELECT" "$TOTAL_POLL" "$TOTAL_INET" "$unwrap_prod" \
    "$CONFINADO" "$fuera_de_frontera"
  exit 0
fi

printf '=== MEDICIÓN DE `unsafe` (rust-core) ===\n'
printf 'bloques `unsafe {`............ %s\n' "$TOTAL_UNSAFE"
printf 'módulos con `unsafe`........... %s\n' "$modulos_con_unsafe"
printf '`transmute` (total)............ %s  (fuera de la frontera: %s)\n' "$TOTAL_TRANSMUTE" "$TOTAL_TRANSMUTE_FUERA"
printf '`unsafe fn`/`unsafe impl`...... %s\n' "$TOTAL_UNSAFE_FN"
printf '`select`/`fd_set` a mano....... %s   (`poll`: %s)\n' "$TOTAL_SELECT" "$TOTAL_POLL"
printf '`inet_pton` de la biblioteca.... %s\n' "$TOTAL_INET"
printf '`unwrap`/`expect`/`panic!` prod %s\n' "$unwrap_prod"
printf 'CONFINADO en la frontera....... %s\n' "$CONFINADO"
[ -n "$fuera_de_frontera" ] && printf '  fuera de sys.rs: %s\n' "$fuera_de_frontera"
printf '\n--- por módulo (fichero | unsafe | transmute | unwrap) ---\n'
printf '%b' "$detalle" | awk -F'\t' '{printf "%-42s %4s %4s %5s\n", $1, $2, $3, $4}' | sort -k2 -nr | head -30

if [ -n "$write_base" ]; then
  {
    printf 'bloques_unsafe=%s\n' "$TOTAL_UNSAFE"
    printf 'modulos_con_unsafe=%s\n' "$modulos_con_unsafe"
    printf 'transmute=%s\n' "$TOTAL_TRANSMUTE"
    printf 'unsafe_fn_impl=%s\n' "$TOTAL_UNSAFE_FN"
    printf 'select_manual=%s\n' "$TOTAL_SELECT"
    printf 'unwrap_prod=%s\n' "$unwrap_prod"
  } > "$write_base"
  printf '\nbase escrita en %s\n' "$write_base"
fi

# --- Ratchet: comparar con la base y FALLAR si ha empeorado ---
if [ -n "$base" ] && [ -f "$base" ]; then
  peor=0
  while IFS='=' read -r k v; do
    [ -n "$k" ] || continue
    case "$k" in
      bloques_unsafe) act="$TOTAL_UNSAFE" ;;
      modulos_con_unsafe) act="$modulos_con_unsafe" ;;
      transmute) act="$TOTAL_TRANSMUTE" ;;
      unsafe_fn_impl) act="$TOTAL_UNSAFE_FN" ;;
      select_manual) act="$TOTAL_SELECT" ;;
      unwrap_prod) act="$unwrap_prod" ;;
      *) continue ;;
    esac
    if [ "${v:-0}" -gt 0 ] && [ "$act" -gt "$v" ]; then
      printf 'EMPEORA: %s pasó de %s a %s\n' "$k" "$v" "$act" >&2
      peor=1
    fi
  done < "$base"
  if [ "$peor" = "1" ]; then
    printf '\nLa medición ha empeorado: la base %s manda.\n' "$base" >&2
    exit 1
  fi
  printf '\nLa medición NO ha empeorado (ratchet OK contra %s).\n' "$base"
fi
exit 0
