#!/usr/bin/env bash
# check-unsafe.sh — MEDIDOR y GATE de la deuda de `unsafe` de MegaDaemon.
#
# QUÉ MIDE
# --------
# El objetivo (2026-11-30) es reducir el `unsafe` al MÍNIMO posible sin perder
# NADA de funcionalidad, con calidad, robustez y resiliencia MÁXIMAS.  Este
# script lo convierte en algo VERIFICABLE en el CI:
#
#   * LISTA BLANCA CERRADA: todo módulo Rust que tenga `unsafe` tiene que
#     estar declarado en `tools/unsafe-allowlist.txt`.  Si aparece un módulo
#     nuevo con `unsafe` sin declarar, el CI falla: no se puede "colar"
#     `unsafe` nuevo sin pasar por la frontera.
#   * RATCHET (igual que `tools/check-nativo.sh`): un módulo NO puede CRECER
#     en `unsafe`.  Cada fase que lo reduce baja su techo en la lista.
#   * LA FRONTERA: los módulos `frontera` (`src/sys.rs` y sus submódulos)
#     son los únicos donde vive el `unsafe`, y por encima de ellos la API es
#     100 % segura.
#   * PATRONES PROHIBIDOS (nunca): `from_bytes_with_nul_unchecked` (UB si el
#     literal no trae NUL), `transmute_copy` (copia de tamaño arbitrario sin
#     comprobación en compilación) y `assume_init` sobre `MaybeUninit` de un
#     `Vec` (deja elementos sin soltar).
#   * MEDIDOR EXTRA: cuenta `unwrap()` / `expect()` / `panic!()` en el crate
#     (la directiva pide cero `unwrap()` en producción).  No bloquea: es el
#     medidor para bajar ese techo en la fase siguiente.
#
# POR QUÉ EL MÉTRICO NO ES "Nº DE BLOQUES"
# ----------------------------------------
# Bloquear el `unsafe` por de dentro (el lint `unsafe_op_in_unsafe_fn`)
# AUMENTA el número de bloques: antes un `unsafe fn` de 40 líneas era UN
# bloque implícito; ahora son 40 bloques explícitos, cada uno con su
# invariante escrita al lado.  El bloque count sube y la calidad también.  Por
# eso el medidor real es:
#
#   * nº de `unsafe` FUERA de la frontera  (debe ser 0 y seguir en 0), y
#   * nº de bloques DENTRO de la frontera   (debe BAJAR).
#
# Uso:  bash tools/check-unsafe.sh          (sale 1 si hay un error)

set -u

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$RAIZ/rust-core/src"
LISTA="$RAIZ/tools/unsafe-allowlist.txt"

errores=0
avisas=0

if [ ! -d "$SRC" ]; then
  echo "ERROR: no existe $SRC"
  exit 1
fi
if [ ! -f "$LISTA" ]; then
  echo "ERROR: no existe $LISTA"
  exit 1
fi

# --- 0) helpers ------------------------------------------------------------
# Nº de bloques `unsafe { }` reales (no cuenta los "unsafe" de los comentarios
# ni los alias de tipo `unsafe extern "C" fn`).
contar_unsafe() {
  local f="$1"
  [ -f "$f" ] || { echo 0; return; }
  grep -o 'unsafe[[:space:]]*{' "$f" 2>/dev/null | wc -l | tr -d ' '
}

# --- 1) conteo por módulo --------------------------------------------------
# Las rutas de la lista son relativas a la RAÍZ del repo (igual que
# `tools/nativo-allowlist.txt`): `rust-core/src/...`.
declare -A CONTEO
total=0
fich_con_unsafe=0
fuera_frontera=0
modulos_logica=0

while IFS= read -r rel; do
  [ -n "$rel" ] || continue
  n=$(contar_unsafe "$SRC/$rel")
  CONTEO["rust-core/src/$rel"]="$n"
  total=$((total + n))
  [ "$n" -gt 0 ] && fich_con_unsafe=$((fich_con_unsafe + 1))
done < <(cd "$SRC" && find . -name '*.rs' | sed 's|^\./||' | sort)

# --- 2) la lista blanca: estados y ratchet --------------------------------
declarados=""
while IFS='|' read -r rel max estado motivo; do
  case "${rel:-}" in ''|\#*) continue ;; esac
  declarados="$declarados$rel
"
  if [ ! -f "$RAIZ/$rel" ]; then
    echo "AVISO: $rel esta en la lista pero no existe (se borro?): quitalo de la lista"
    avisas=$((avisas + 1))
    continue
  fi
  n=${CONTEO["$rel"]:-0}
  case "${estado:-}" in
    frontera)
      if [ "$n" -gt "$max" ]; then
        echo "ERROR: $rel (frontera) tiene $n bloques 'unsafe { }' y su techo es $max (no puede CRECER)"
        errores=$((errores + 1))
      elif [ "$n" -lt "$max" ]; then
        echo "AVISO: $rel (frontera) tiene $n bloques y su techo era $max: BAJA el techo en la lista"
        avisas=$((avisas + 1))
      fi
      ;;
    pendiente)
      # Tiene `unsafe` hoy, pero DEBE bajar a 0: no le deja crecer.
      if [ "$n" -gt "$max" ]; then
        echo "ERROR: $rel (pendiente) tiene $n bloques 'unsafe { }' y su techo es $max (no puede CRECER)"
        errores=$((errores + 1))
      elif [ "$n" -lt "$max" ]; then
        echo "AVISO: $rel (pendiente) tiene $n bloques y su techo era $max: BAJA el techo en la lista"
        avisas=$((avisas + 1))
      fi
      fuera_frontera=$((fuera_frontera + n))
      ;;
    logica)
      modulos_logica=$((modulos_logica + 1))
      if [ "$n" -ne 0 ]; then
        echo "ERROR: $rel es un modulo de LOGICA y tiene $n bloque(s) 'unsafe { }' (debe ser 0)"
        errores=$((errores + 1))
        fuera_frontera=$((fuera_frontera + n))
      fi
      if [ "$max" != "0" ]; then
        echo "AVISO: $rel es 'logica' pero su techo no es 0 (dice $max)"
        avisas=$((avisas + 1))
      fi
      ;;
    *)
      echo "ERROR: $rel tiene un estado invalido ('${estado:-}'): usa 'frontera', 'pendiente' o 'logica'"
      errores=$((errores + 1))
      ;;
  esac
done < "$LISTA"

# Módulos con `unsafe` que NO están declarados en la lista => no declarados.
for rel in "${!CONTEO[@]}"; do
  n=${CONTEO["$rel"]:-0}
  [ "$n" -gt 0 ] || continue
  if ! printf '%s' "$declarados" | grep -qx "$rel"; then
    echo "ERROR: $rel tiene $n bloque(s) 'unsafe { }' y NO esta declarado en la lista blanca"
    errores=$((errores + 1))
    fuera_frontera=$((fuera_frontera + n))
  fi
done

# --- 3) patrones prohibidos (nunca) ---------------------------------------
# Se ignoran las líneas de COMENTARIO (las que explican por qué NO se usa el
# patrón son la prueba de que estáabolido de verdad).
prohibidos='from_bytes_with_nul_unchecked|transmute_copy|assume_init'
encontrados=$(grep -rnE "$prohibidos" --include='*.rs' "$SRC" 2>/dev/null | awk -F: '
  { code=$0; sub(/^[^:]*:[0-9]+:/,"",code); if (code !~ /^[[:space:]]*(\/\/|\*|\/\*)/) print $0 }')
if [ -n "$encontrados" ]; then
  while IFS= read -r linea; do
    [ -n "$linea" ] || continue
    echo "ERROR: patron prohibido (UB silencioso o copia sin comprobar): $linea"
    errores=$((errores + 1))
  done <<< "$encontrados"
fi

# --- 4) medidor extra: unwrap / expect / panic -----------------------------
unwrap_n=$(grep -rn --include='*.rs' -- '\.unwrap()' "$SRC" 2>/dev/null | wc -l | tr -d ' ')
expect_n=$(grep -rn --include='*.rs' -- '\.expect(' "$SRC" 2>/dev/null | wc -l | tr -d ' ')
panic_n=$(grep -rn --include='*.rs' -- 'panic!(' "$SRC" 2>/dev/null | wc -l | tr -d ' ')

# --- 5) el medidor ---------------------------------------------------------
if [ "$total" -gt 0 ]; then
  pct=$(( (total - fuera_frontera) * 100 / total ))
else
  pct=100
fi
echo "unsafe: $total bloque(s) 'unsafe { }' en $fich_con_unsafe modulo(s) · fuera de la frontera: $fuera_frontera"
echo "  confined-to-frontera: ${pct}% · modulos de logica con unsafe: $fuera_frontera bloques"
echo "  panico: unwrap()=$unwrap_n expect()=$expect_n panic!()=$panic_n (techo a bajar, no bloquea)"

if [ "$errores" -gt 0 ]; then
  echo "GATE DE UNSAFE ROTO: ${errores} error(es)"
  exit 1
fi
echo "gate de unsafe OK${avisas:+ (${avisas} aviso(s))}"
exit 0
