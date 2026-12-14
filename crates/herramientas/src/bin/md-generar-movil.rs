// ! md-generar-movil -- assembles tools/megadaemon-movil.sh (the single script).
//!
// ! WHY IT EXISTS
//! -------------
// ! The single script of the phone (install + restore + verify) is NOT a copy
// ! written by hand: it is ASSEMBLED with the pieces that are already proven
// ! of the two scripts that came before it:
//!
//!   * tools/restaurar-movil.sh        -> the helpers (the detection of the
//! ```text
// !                                       roles, the stop, the start) and the
//!                                       phases 0/5 .. 4/5
//! ```
//!   * tools/verificar-movil-dentro.sh -> the helpers (the real CPU, the
//! ```text
// !                                       ports) and the 20 checks
//! ```
//!
// ! If any of the two is edited, it has to be regenerated:
//!
//! ```text
// !     md-generate-mobile
//! ```
//!
// ! And the bank (the case g_09) checks that the file of the repository is
// ! UP TO DATE: if it is not, the bank fails.  So the single script can never
// ! getold.
//!
// ! EXIT: 0 = the script was written; 1 = a piece of the sources is missing.

use std::path::{Path, PathBuf};

// / The header of the single script.
const CABECERA: &str = r##"#!/bin/sh
# ===========================================================================
# megadaemon-movil.sh — ONE SCRIPT FOR THE ENTIRE MOBILE
# ===========================================================================
# What it does, in this order, and with ONE verdict at the end:
# 0. SPACE: how much there is and who occupies it (prune OURS if necessary)
# 1. INSTALL: release + sha256 + binary + stack (the one-liner of the repo)
# 2. STOP: the entire stack (first the keepers: they are the ones who relaunch)
# 3. CLEAN : .bak* copies in service.d and old tunnel URLs
# 4. START: ONE of each role (supervisor, keeper, watchdog, cloudflared,
# daemon) + a guardian to keep it alive
# 5. VERIFY: checks with PASS/FAIL/SIGNMENTS + verdict
#
# HOW TO USE (from Termux) — the SINGLE COMMAND:
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
#
# Or in two steps (if you prefer to see the file before running it):
#   curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh
#   su -mm -c "sh $HOME/md.sh"
#
# Options:
# --only=check only phase 5 (READ ONLY: nothing stops or starts)
# --without-install does not touch the release (phases 2-5)
# --without-guardian the guardian does not start
# --timeout=N seconds that the one-liner waits for the tunnel (45)
# --token=XXX passes the GitHub token to the one-liner
# --local=DIR the packet is INSIDE (self-contained): no network
#
# EXIT CODE: 0 = everything PASS · 1 = there are FAULTS · 2 = could not be installed.
#
# WHY THIS SCRIPT IS RELIABLE (what the mobile phone uncovered):
#   * el `df` se parsea por la LÍNEA (último campo = punto de montaje), nunca
# for "the last line": with the shell noise it came out "0 MB free" with
# 26 GB really and the installer refused to install;
# * stderr is NOT merged with stdout in anything that is parsed;
# * phase 1 downloads to a FILE, validates it and looks at its rc: the installation
# cannot fail silently;
#   * un envoltorio (`setsid nohup sh …`, `sh -c …`) NO cuenta como el rol;
#   * el PID se lee del PRIMER campo del fichero de PID ("<pid> <starttime>");
#   * el % de CPU es REAL (utime+stime sobre el tiempo de vida), no el `top`
# of a single moment;
# * the load is ATTRIBUTED: if the stack is going smoothly, the load belongs to someone else.
# ===========================================================================
set -u
# The Android shell (mksh) writes "fc: history functions not available" in
# stderr when exiting a script: it's noise, but if merged with stdout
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
# MEASURED (2026-11-30, mobile): with 45 s the installer got tired before
# el tunel levantara (el movil tarda en arrancar el stack) => decia "el movil
# "is NOT achievable yet" and relaunched the extra stack (the 7th round of the
# boss took 12 minutes).  The installer itself uses 120 s by default.
TIMEOUT=120
GUARDIAN=1
MODO=todo
SIN_INSTALAR=0
# If phase 1 fails to install, the rest follows but the summary says so.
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
    # downloads nothing (neither the installer nor the bundle).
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

# --- library mode (for bank) ----------------------------------------
# With MD_LIB_ONLY=1 this script only DEFINES its functions (it does not execute the
# phases nor does it require root): this way it can be tested in a fake laboratory.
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
// / The flow (before the checks).
const PIE_A: &str = r##"
# ===========================================================================
# THE FLOW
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
// / The start of the verification.
const PIE_B: &str = r##"
# --- 5/5 VERIFY ----------------------------------------------------------
say "=== 5/5 verificando ==="
contar_roles

"##;
// / The verdict at the end.
const VEREDICTO: &str = r##"
# --- verdict --------------------------------------------------------------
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

    // The markers are the CUT POINTS of the sources: they are written with
    // the stable part only (the prefix of the section), because a translation
    // of the comments must not break the generator.  Every miss PRINTS why.
    let dl_marker = if rest.contains("# --- descargar:") {
        "# --- descargar:"
    } else {
        "# --- download:"
    };
    let Some(rest_helpers) = cut(&rest, "# --- helpers:", Some(dl_marker)) else {
        eprintln!("md-generar-movil: a cut point is not in restaurar-movil.sh");
        return 1;
    };
    let Some(rest_dl) = cut(&rest, dl_marker, Some("# --- 0/5")) else {
        eprintln!("md-generar-movil: a cut point is not in restaurar-movil.sh");
        return 1;
    };
    let Some(rest_fases) = cut(&rest, "# --- 0/5", Some("# --- 5/5")) else {
        eprintln!("md-generar-movil: a cut point is not in restaurar-movil.sh");
        return 1;
    };
    let cpu_marker = if veri.contains("# REAL CPU% of a process") {
        "# REAL CPU% of a process"
    } else {
        "# El % de CPU REAL de un proceso"
    };
    let Some(veri_helpers) = cut(&veri, cpu_marker, Some("\ncontar_roles\n")) else {
        eprintln!("md-generar-movil: the cut point of the CPU is not in verificar-movil-dentro.sh");
        return 1;
    };
    let Some(veri_checks_a) = cut(&veri, "# --- 1) service.d:", Some("# --- 19)")) else {
        eprintln!("md-generar-movil: a cut point is not in verificar-movil-dentro.sh");
        return 1;
    };
    let verdict_marker = if veri.contains("# --- verdict") {
        "# --- verdict"
    } else {
        "# --- veredicto"
    };
    let Some(veri_checks_b) = cut(&veri, "# --- 19)", Some(verdict_marker)) else {
        eprintln!("md-generar-movil: a cut point is not in verificar-movil-dentro.sh");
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

// / A piece of a source file: from the first marker to the second one.
///
// / The end of the piece is cut (the spaces of the end) and it always ends
// / with a newline.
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

// / The directory of the tools (the one with the two sources).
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

// / Whether a directory is the directory of the tools.
fn es_dir_tools(dir: &Path) -> bool {
    dir.join("restaurar-movil.sh").is_file() && dir.join("verificar-movil-dentro.sh").is_file()
}

// / Looks for the directory of the tools above a directory.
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
    fn cut_extracts_text_between_markers() {
        let text = "before\nMARK\npayload\nEND\nafter\n";
        let p = cut(text, "MARK", Some("END")).unwrap();
        assert_eq!(p, "MARK\npayload\n");
    }

    #[test]
    fn cut_trims_trailing_whitespace() {
        let text = "MARK\n   \n\nEND";
        let p = cut(text, "MARK", Some("END")).unwrap();
        assert_eq!(p, "MARK\n");
    }

    #[test]
    fn cut_returns_none_when_start_marker_missing() {
        assert!(cut("nothing", "MARK", None).is_none());
        assert!(cut("nothing", "MARK", Some("END")).is_none());
    }

    #[test]
    fn cut_without_end_marker_takes_remainder() {
        let p = cut("MARK\nrest", "MARK", None).unwrap();
        assert_eq!(p, "MARK\nrest\n");
    }

    #[test]
    fn cut_returns_none_when_end_marker_missing() {
        assert!(cut("MARK\nbody without end", "MARK", Some("END")).is_none());
    }

    #[test]
    fn is_tools_dir_rejects_nonexistent_path() {
        assert!(!es_dir_tools(Path::new("/nonexistent/megadaemon-tools-check")));
    }

    #[test]
    fn find_tools_returns_none_for_root_path() {
        assert!(busca_tools(Path::new("/")).is_none());
    }
}
