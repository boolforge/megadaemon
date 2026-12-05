//! md-generar-movil -- assembles tools/megadaemon-movil.sh (the single script).
//!
//! WHY IT EXISTS
//! -------------
//! The single script of the phone (install + restore + verify) is NOT a copy
//! written by hand: it is ASSEMBLED with the pieces that are already proven
//! of the two scripts that came before it:
//!
//!   * tools/restaurar-movil.sh        -> the helpers (the detection of the
//! ```text
//!                                       roles, the stop, the start) and the
//!                                       phases 0/5 .. 4/5
//! ```
//!   * tools/verificar-movil-dentro.sh -> the helpers (the real CPU, the
//! ```text
//!                                       ports) and the 20 checks
//! ```
//!
//! If any of the two is edited, it has to be regenerated:
//!
//! ```text
//!     md-generar-movil
//! ```
//!
//! And the bank (the case g_09) checks that the file of the repository is
//! UP TO DATE: if it is not, the bank fails.  So the single script can never
//! get old.
//!
//! EXIT: 0 = the script was written; 1 = a piece of the sources is missing.

use std::path::{Path, PathBuf};

/// The header of the single script.
const CABECERA: &str = r##"#!/bin/sh
# ===========================================================================
# megadaemon-movil.sh — UN SÓLO SCRIPT PARA TODO EL MÓVIL
# ===========================================================================
# Qué hace, en este orden, y con UN veredicto al final:
#   0. ESPACIO   : cuánto hay y quién lo ocupa (poda lo NUESTRO si hace falta)
#   1. INSTALAR  : release + sha256 + binario + stack (el one-liner del repo)
#   2. PARAR     : todo el stack (primero los keepers: son los que relanzan)
#   3. LIMPIAR   : copias .bak* en service.d y URLs de túnel viejas
#   4. ARRANCAR  : UNO de cada rol (supervisor, keeper, watchdog, cloudflared,
#                  daemon) + un guardian que lo mantenga vivo
#   5. VERIFICAR : comprobaciones con PASA/FALLA/SINDATOS + veredicto
#
# CÓMO SE USA (desde Termux) — el COMANDO ÚNICO:
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
#
# O en dos pasos (si prefieres ver el fichero antes de ejecutarlo):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh
#   su -mm -c "sh $HOME/md.sh"
#
# Opciones:
#   --solo=verificar   sólo la fase 5 (SÓLO LECTURA: no para ni arranca nada)
#   --sin-instalar     no toca la release (fases 2-5)
#   --sin-guardian     no arranca el guardian
#   --timeout=N        segundos que espera el one-liner al túnel (45)
#   --token=XXX        pasa el token de GitHub al one-liner
#   --local=DIR       el paquete esta DENTRO (autocontenido): sin red
#
# CÓDIGO DE SALIDA: 0 = todo PASA · 1 = hay FALLAs · 2 = no se pudo instalar.
#
# POR QUÉ ESTE SCRIPT ES FIABLE (lo que el móvil destapó):
#   * el `df` se parsea por la LÍNEA (último campo = punto de montaje), nunca
#     por "la última línea": con el ruido del shell salía "0 MB libres" con
#     26 GB de verdad y el instalador se negaba a instalar;
#   * stderr NO se fusiona con stdout en nada que se parsea;
#   * la fase 1 descarga a un FICHERO, lo valida y mira su rc: la instalación
#     no puede fallar en silencio;
#   * un envoltorio (`setsid nohup sh …`, `sh -c …`) NO cuenta como el rol;
#   * el PID se lee del PRIMER campo del fichero de PID ("<pid> <starttime>");
#   * el % de CPU es REAL (utime+stime sobre el tiempo de vida), no el `top`
#     de un solo instante;
#   * la carga se ATRIBUYE: si el stack va tranquilo, la carga es de otro.
# ===========================================================================
set -u
# El shell de Android (mksh) escribe "fc: history functions not available" en
# stderr al salir de un script: es ruido, pero si se fusiona con stdout
# contamina lo que se parsea.  HISTFILE= lo calla.  (NUNCA `set +H`: en dash
# una opción inválida de `set` es un error FATAL que mata el script.)
HISTFILE=

PREFIX="${MD_PREFIX:-/data/adb/megadaemon}"
SVC="${MD_SVC:-/data/adb/service.d}"
STATE="${MD_STATE:-$PREFIX/state}"
LOG="${MD_LOG:-/sdcard/megadaemon.log}"
PROC="${MD_PROC:-/proc}"
CANON="$SVC/99-megadaemon.sh"
RAW=https://raw.githubusercontent.com/boolforge/megadaemon/main

TOKEN=""
LOCAL=""
# MEASURED (2026-11-30, movil): con 45 s el instalador se cansaba antes de que
# el tunel levantara (el movil tarda en arrancar el stack) => decia "el movil
# NO es alcanzable todavia" y relanzaba el stack de mas (la 7a vuelta del
# jefe tardo 12 minutos).  El propio instalador usa 120 s por defecto.
TIMEOUT=120
GUARDIAN=1
MODO=todo
SIN_INSTALAR=0
# Si la fase 1 no puede instalar, el resto sigue pero el resumen lo dice.
FALLO_INSTALAR=0

OK=0
FALLO=0
SINDATOS=0
TOTAL=0
DETALLE=""
# Los contadores de rol (los rellena `contar_roles`): MEASURED (2026-11-28) los
# envoltorios (`setsid nohup sh …`, `sh -c …`) NO son el rol: son el lanzador.
C_SUP=0; C_KEE=0; C_WAT=0; C_CFL=0; C_DAE=0
P_SUP=""; SUP_CANONICO=0

while [ $# -gt 0 ]; do
  case "$1" in
    --token=*) TOKEN="${1#--token=}" ;;
    # --local=<dir>: el paquete esta DENTRO (one-liner autocontenido): no se
    # descarga nada (ni el instalador ni el bundle).
    --local=*) LOCAL="${1#--local=}" ;;
    --sin-guardian) GUARDIAN=0 ;;
    --sin-instalar) SIN_INSTALAR=1 ;;
    --solo=verificar) MODO=verificar ;;
    --solo=restaurar) MODO=restaurar ;;
    --timeout=*) TIMEOUT="${1#--timeout=}" ;;
    -h|--help) sed -n '2,42p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "opción desconocida: $1" >&2; exit 2 ;;
  esac
  shift
done

# --- modo biblioteca (para el banco) ----------------------------------------
# Con MD_LIB_ONLY=1 este script sólo DEFINE sus funciones (no ejecuta las
# fases ni exige root): así se puede probar en un laboratorio falso.
MD_LIB_ONLY="${MD_LIB_ONLY:-0}"
if [ "$MD_LIB_ONLY" != "1" ] && [ "$(id -u)" != "0" ]; then
  echo "este script necesita ROOT: su -mm -c \"sh $0\"" >&2
  exit 1
fi

say() { echo "[$(date -u '+%H:%M:%S')] $*"; }
res() {
  # $1 = PASA|FALLA|SINDATOS ; $2 = texto
  TOTAL=$((TOTAL + 1))
  case "$1" in
    PASA)    OK=$((OK + 1));       printf '  [PASA]      %s\n' "$2" ;;
    FALLA)   FALLO=$((FALLO + 1));  printf '  [FALLA]     %s\n' "$2" ;;
    *)  SINDATOS=$((SINDATOS + 1)); printf '  [SIN DATOS] %s\n' "$2" ;;
  esac
}

"##;
/// The flow (before the checks).
const PIE_A: &str = r##"
# ===========================================================================
# EL FLUJO
# ===========================================================================
if [ "$MD_LIB_ONLY" = "1" ]; then
  return 0 2>/dev/null || exit 0
fi

echo "=== MEGADAEMON: dejando el móvil en orden (instalar + restaurar + verificar) ==="
echo "    $(date -u '+%Y-%m-%d %H:%M:%S') UTC · prefijo=$PREFIX · modo=$MODO"

case "$MODO" in
  verificar)
    say "=== sólo verificar (no se para ni se arranca nada) ==="
    ;;
  restaurar)
    say "=== restaurar (sin tocar la release) ==="
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
  *)
    fase_espacio
    if [ "$SIN_INSTALAR" = "1" ]; then
      say "=== 1/5 instalación OMITIDA (--sin-instalar) ==="
    else
      fase_instalar
    fi
    fase_parar
    fase_limpiar
    fase_arrancar
    ;;
esac

"##;
/// The start of the verification.
const PIE_B: &str = r##"
# --- 5/5 VERIFICAR ----------------------------------------------------------
say "=== 5/5 verificando ==="
contar_roles

"##;
/// The verdict at the end.
const VEREDICTO: &str = r##"
# --- veredicto --------------------------------------------------------------
echo ""
echo "=== VEREDICTO: $OK PASA / $FALLO FALLA / $SINDATOS SIN DATOS (de $TOTAL) ==="
if [ "$FALLO" = "0" ]; then
  echo "el móvil está BIEN"
  if [ "$FALLO_INSTALAR" = "1" ]; then
    echo "AVISO: pero la instalación NO se pudo hacer (mira el paso 1/5)"
  fi
  exit 2
fi
echo "el móvil NO está bien: mira los [FALLA] de arriba"
if [ "$FALLO_INSTALAR" = "1" ]; then
  echo "(además: la instalación NO se pudo hacer — mira el paso 1/5)"
fi
echo "(para arreglarlo SIN reiniciar, vuelve a ejecutar este mismo script)"
exit 1
"##;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tools = match dir_tools() {
        Some(t) => t,
        None => {
            eprintln!(
                "no se encuentra el directorio de las herramientas (restaurar-movil.sh y \
                 verificar-movil-dentro.sh)"
            );
            return 1;
        }
    };
    let salida = match args.first() {
        Some(s) => PathBuf::from(s),
        None => tools.join("megadaemon-movil.sh"),
    };

    let rest = match std::fs::read_to_string(tools.join("restaurar-movil.sh")) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("no se puede leer restaurar-movil.sh: {}", e);
            return 1;
        }
    };
    let veri = match std::fs::read_to_string(tools.join("verificar-movil-dentro.sh")) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("no se puede leer verificar-movil-dentro.sh: {}", e);
            return 1;
        }
    };

    let Some(rest_helpers) = cut(
        &rest,
        "# --- helpers: el argv de un proceso, ELEMENTO a elemento",
        Some("# --- descargar: el \u{60}curl\u{60} de Termux NO esta en el PATH de root"),
    ) else {
        return 1;
    };
    let Some(rest_dl) = cut(
        &rest,
        "# --- descargar: el \u{60}curl\u{60} de Termux NO esta en el PATH de root",
        Some("# --- 0/5 ESPACIO"),
    ) else {
        return 1;
    };
    let Some(rest_fases) = cut(&rest, "# --- 0/5 ESPACIO", Some("# --- 5/5 VERIFICAR")) else {
        return 1;
    };
    let Some(veri_helpers) = cut(&veri, "# El % de CPU REAL de un proceso", Some("\ncontar_roles\n"))
    else {
        return 1;
    };
    let Some(veri_checks_a) = cut(
        &veri,
        "# --- 1) service.d: sólo los canónicos",
        Some("# --- 19) EL DISCO"),
    ) else {
        return 1;
    };
    let Some(veri_checks_b) = cut(&veri, "# --- 19) EL DISCO", Some("# --- veredicto")) else {
        return 1;
    };

    let mut out = String::new();
    out.push_str(CABECERA);
    out.push_str("# ===========================================================================\n");
    out.push_str("# LOS HELPERS DEL RESTAURADOR (detección de roles, parada, arranque)\n");
    out.push_str("# ===========================================================================\n");
    out.push_str(&rest_helpers);
    out.push_str("\n");
    out.push_str(&rest_dl);
    out.push_str("\n");
    out.push_str("# ===========================================================================\n");
    out.push_str("# LAS FASES 0/5 A 4/5 (espacio, instalar, parar, limpiar, arrancar)\n");
    out.push_str("# ===========================================================================\n");
    out.push_str(&rest_fases);
    out.push_str("\n");
    out.push_str("# ===========================================================================\n");
    out.push_str("# LOS HELPERS DE LA VERIFICACIÓN (roles, CPU real, puertos)\n");
    out.push_str("# ===========================================================================\n");
    out.push_str(&veri_helpers);
    out.push_str("\n");
    out.push_str("# ===========================================================================\n");
    out.push_str("# LAS COMPROBACIONES\n");
    out.push_str("# ===========================================================================\n");
    out.push_str(PIE_A);
    out.push_str(PIE_B);
    out.push_str(&veri_checks_a);
    out.push_str("\n");
    out.push_str(&veri_checks_b);
    out.push_str("\n");
    out.push_str(VEREDICTO);

    if let Err(e) = std::fs::write(&salida, out.as_bytes()) {
        eprintln!("no se puede escribir {}: {}", salida.display(), e);
        return 1;
    }
    println!(
        "generado {} : {} bytes, {} líneas",
        salida.display(),
        out.chars().count(),
        out.matches('\n').count()
    );
    0
}

/// A piece of a source file: from the first marker to the second one.
///
/// The end of the piece is cut (the spaces of the end) and it always ends
/// with a newline.
fn cut(texto: &str, ini: &str, fin: Option<&str>) -> Option<String> {
    let i = texto.find(ini)?;
    let j = match fin {
        Some(f) => {
            let p = texto[i..].find(f)?;
            i + p
        }
        None => texto.len(),
    };
    Some(format!("{}\n", texto[i..j].trim_end()))
}

/// The directory of the tools (the one with the two sources).
fn dir_tools() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("MD_TOOLS_DIR") {
        let p = PathBuf::from(v);
        if es_dir_tools(&p) {
            return Some(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if es_dir_tools(&cwd) {
            return Some(cwd);
        }
        if let Some(d) = busca_tools(&cwd) {
            return Some(d);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut desde = exe;
        while desde.pop() {
            if es_dir_tools(&desde) {
                return Some(desde);
            }
            if let Some(d) = busca_tools(&desde) {
                return Some(d);
            }
            if !desde.pop() {
                break;
            }
        }
    }
    None
}

/// Whether a directory is the directory of the tools.
fn es_dir_tools(dir: &Path) -> bool {
    dir.join("restaurar-movil.sh").is_file() && dir.join("verificar-movil-dentro.sh").is_file()
}

/// Looks for the directory of the tools above a directory.
fn busca_tools(desde: &Path) -> Option<PathBuf> {
    let mut d = desde.to_path_buf();
    loop {
        let cand = d.join("tools");
        if es_dir_tools(&cand) {
            return Some(cand);
        }
        if !d.pop() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_corte_toma_el_texto_entre_las_marcas() {
        let texto = "antes\nMARCA\nlo que hay\nFIN\ndespues\n";
        let p = cut(texto, "MARCA", Some("FIN")).unwrap();
        assert_eq!(p, "MARCA\nlo que hay\n");
    }

    #[test]
    fn el_corte_ignora_los_espacios_del_final() {
        let texto = "MARCA\n   \n\nFIN";
        let p = cut(texto, "MARCA", Some("FIN")).unwrap();
        assert_eq!(p, "MARCA\n");
    }

    #[test]
    fn el_corte_falla_si_no_hay_la_marca() {
        assert!(cut("nada", "MARCA", None).is_none());
        assert!(cut("nada", "MARCA", Some("FIN")).is_none());
    }

    #[test]
    fn el_corte_sin_fin_toma_el_resto() {
        let p = cut("MARCA\nresto", "MARCA", None).unwrap();
        assert_eq!(p, "MARCA\nresto\n");
    }
}
