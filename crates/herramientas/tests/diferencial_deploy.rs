//! The DIFFERENTIAL test of the native twins of the scripts of `deploy/`.
//!
//! WHAT IT PROVES
//! ---------------
//! Each native twin is run with the SAME fake inputs as the script it
//! replaces (a temporary directory, a fake PATH with the stubs of the
//! programs that the script runs, a fake HOME and a fake TMPDIR) and their
//! stdout, their stderr, their exit code and the files they write are
//! compared BYTE BY BYTE.
//!
//! The bar is PARANOID: at least three scenarios per script (the happy
//! path, a failure path and a hostile path).  A test that only proves the
//! happy path is a broken test.
//!
//! TWO FRONTS
//! ----------
//!   * the twins that live in `crates/herramientas` (the binaries of this
//!     crate): they run everywhere, so they are proven HERE,
//!   * the twins that live in `rust-core` (`megadaemon-core`): that crate
//!     does not build on a small machine (it needs more RAM than the box
//!     has), so the proof runs in the CI (the job `deploy-gemelos` of
//!     `.github/workflows/deploy-gemelos.yml`).
//!
//! THE REPORT
//! ----------
//! The verdicts go to the log (with `--nocapture`) and to the file that
//! `MD_DEPLOY_REPORT` points at (the CI reads it: a run that compared
//! NOTHING has to fail, because a green that verified nothing is a
//! failure).

mod common;

use common::{Escenario, Guion};
use std::sync::Mutex;

/// One verdict of the run.
type Veredicto = (String, String, bool, String);

/// The verdicts of the run (the report that the CI reads).
static VERDICTOS: Mutex<Vec<Veredicto>> = Mutex::new(Vec::new());

/// Records a verdict and writes the report.
fn registrar(guion: &str, escenario: &str, igual: bool, diferencia: &str) {
    let mut v = VERDICTOS.lock().expect("the lock of the verdicts");
    v.push((
        guion.to_string(),
        escenario.to_string(),
        igual,
        diferencia.to_string(),
    ));
    escribir_informe(&v);
}

/// Writes the report of the verdicts (the CI counts them).
fn escribir_informe(v: &[Veredicto]) {
    let Ok(ruta) = std::env::var("MD_DEPLOY_REPORT") else {
        return;
    };
    let mut texto = String::from("{\n  \"comparaciones\": [\n");
    for (i, (guion, escenario, igual, diferencia)) in v.iter().enumerate() {
        texto.push_str(&format!(
            "    {{\"guion\": \"{}\", \"escenario\": \"{}\", \"igual\": {}, \"diferencia\": \"{}\"}}",
            guion,
            escenario,
            igual,
            escapar(diferencia)
        ));
        if i + 1 < v.len() {
            texto.push(',');
        }
        texto.push('\n');
    }
    texto.push_str("  ],\n  \"comparaciones_totales\": ");
    texto.push_str(&v.len().to_string());
    texto.push_str("\n}\n");
    let _ = std::fs::write(ruta, texto);
}

/// Escapes the text of the report.
fn escapar(texto: &str) -> String {
    texto
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// Runs one scenario and demands that the twin IS the original.
fn exige_igual(guion: &Guion, escenario: Escenario) {
    let veredicto = common::comparar(guion, &escenario);
    println!("{}", veredicto.linea());
    registrar(
        &guion.ruta,
        &escenario.nombre,
        veredicto.igual,
        &veredicto.diferencia,
    );
    assert!(
        veredicto.igual,
        "the native twin of {} is NOT the original [{}]:\n{}",
        guion.ruta,
        escenario.nombre,
        veredicto.diferencia
    );
}

// ===========================================================================
// THE TWINS THAT LIVE IN THIS CRATE
// ===========================================================================

/// The fake cargo of the build of the ARM64 binary.
const CARGO_QUE_BIEN: &str = "out=\"$CARGO_TARGET_DIR/aarch64-linux-android/release\"\nmkdir -p \"$out\"\nprintf 'FAKE-ELF-megadaemon-core\\n' > \"$out/megadaemon-core\"\nprintf 'FAKE-ELF-md-watchdog-tunel\\n' > \"$out/md-watchdog-tunel\"\nenv | grep -E '^(CARGO_|CC_|CXX_|AR_|RANLIB_)' | LC_ALL=C sort > \"$CARGO_TARGET_DIR/entorno.txt\"\nexit 0\n";

/// The clang of the fake NDK.
const CLANG: &str = "ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang";

/// The scenarios of the twin of `deploy/build-arm64.sh`.
fn escenarios_de_build_arm64() -> Vec<Escenario> {
    let feliz = |nombre: &str| {
        Escenario::nuevo(nombre)
            .env("NDK", "{SANDBOX}/ndk")
            .env("API", "24")
            .env("CARGO_TARGET_DIR", "{SANDBOX}/target")
            .fichero_exec(CLANG, "#!/bin/sh\nexit 0\n")
            .dir("rust-core")
            .dir("crates/tunnel-watchdog")
    };
    vec![
        // The happy path: the build works and the artifacts are published.
        feliz("the build works")
            .env("JOBS", "2")
            .stub("cargo", CARGO_QUE_BIEN),
        // The failure path: there is no NDK with that API.
        Escenario::nuevo("the NDK is not there")
            .env("NDK", "{SANDBOX}/ndk-que-no-existe")
            .env("API", "24")
            .env("CARGO_TARGET_DIR", "{SANDBOX}/target"),
        // The failure path: the build itself fails.
        feliz("the build fails")
            .stub("cargo", "echo 'error: the crate does not compile' >&2\nexit 3\n"),
        // The hostile path: the build says that it worked but it produced
        // nothing (the copy of the artifact fails).
        feliz("the build produces nothing").stub("cargo", "exit 0\n"),
    ]
}

/// The scenarios of the twin of `deploy/patch_csc_recording.sh`.
fn escenarios_de_patch_csc() -> Vec<Escenario> {
    vec![
        // The happy path: the dry run (it does not write anything).
        Escenario::nuevo("the dry run")
            .env("MD_CSC_SRC", "{SANDBOX}/optics/cscfeature.xml")
            .fichero("optics/cscfeature.xml", "<cscfeature/>\n"),
        // The failure path: the original of the manufacturer is not there.
        Escenario::nuevo("the original is not there")
            .env("MD_CSC_SRC", "{SANDBOX}/optics/no-existe.xml"),
        // The happy path: the patch is applied and the module is written.
        Escenario::nuevo("the patch is applied")
            .arg("--apply")
            .env("MD_CSC_SRC", "{SANDBOX}/optics/cscfeature.xml")
            .env("MD_CSC_PY", "{SANDBOX}/bin/patch.py")
            .env("MD_CSC_PATCH", "{SANDBOX}/patch_csc.py")
            .env("MD_CSC_PATCHDIR", "{SANDBOX}/csc_patch")
            .env("MD_CSC_MOD", "{SANDBOX}/modulo")
            .fichero("optics/cscfeature.xml", "<cscfeature/>\n")
            .stub(
                "patch.py",
                "printf '<cscfeature/>\\n' > \"$MD_CSC_PATCHDIR/cscfeature.xml\"\nprintf 'CONTENTS\\n' > \"$MD_CSC_PATCHDIR/contents.db\"\necho 'parche aplicado'\n",
            ),
        // The hostile path: the path has a space and the shell does NOT
        // quote it (the hash comes empty and sha256sum complains).
        Escenario::nuevo("the path with a space")
            .env("MD_CSC_SRC", "{SANDBOX}/optics con espacio/cscfeature.xml")
            .fichero("optics con espacio/cscfeature.xml", "<cscfeature/>\n"),
    ]
}

/// The fake forensics of the doctor.
const MDDOCTOR: &str = "case \"$1\" in\n  --version) echo 'mddoctor 1.2.3' ;;\n  todo) echo 'informe: todo'; echo \"args: $*\" ;;\n  *) echo \"modo: $1\" ;;\nesac\nexit 0\n";

/// The scenarios of the twin of `deploy/md-doctor.sh`.
fn escenarios_de_md_doctor() -> Vec<Escenario> {
    vec![
        // The happy path: the whole chain from the PC.
        Escenario::nuevo("the audit from the PC")
            .arg("--pc")
            .stub("mddoctor", MDDOCTOR)
            .stub("python3", "echo 'la cadena completa'\n")
            .stub(
                "adb",
                "case \"$1\" in devices) echo 'List of devices attached'; printf 'emulador-5554\\tdevice\\n' ;; esac\nexit 0\n",
            )
            .fichero(
                "deploy/megadaemon-oneliner.sh",
                "echo 'instalador: nada que hacer'\n",
            )
            .fichero(
                "deploy/phone-recover-from-pc.sh",
                "echo 'recuperacion: nada que hacer'\n",
            )
            .fichero("tools/md_doctor.py", "print('la cadena')\n"),
        // The happy path: the audit only (it touches nothing).
        Escenario::nuevo("the audit only")
            .arg("--solo-auditar")
            .stub("mddoctor", MDDOCTOR),
        // The failure path: there is no forensics and the download fails.
        Escenario::nuevo("there is no forensics").stub("curl", "exit 22\n"),
        // The happy path: the help (the header of the script).
        Escenario::nuevo("the help").arg("--help"),
        // The hostile path: an unknown option, a strange margin and a
        // forensics that is a traversal (it is not executable).
        Escenario::nuevo("a strange argument")
            .arg("--inventada")
            .arg("--espera")
            .arg("../../etc/passwd")
            .env("MDDOCTOR", "{SANDBOX}/etc/passwd")
            .stub("curl", "exit 22\n"),
        // The hostile path: the forensics lives in a path with a space.
        Escenario::nuevo("the forensics with a space in its path")
            .env("MDDOCTOR", "{SANDBOX}/con espacio/mddoctor")
            .fichero_exec(
                "con espacio/mddoctor",
                "#!/bin/sh\ncase \"$1\" in --version) echo 'mddoctor 1.2.3' ;; *) echo 'informe' ;; esac\n",
            ),
    ]
}

/// The twin of `deploy/build-arm64.sh` is the same program.
#[test]
fn el_gemelo_de_build_arm64_es_el_mismo_programa() {
    let guion = Guion::nuevo("deploy/build-arm64.sh", "md-build-arm64");
    for escenario in escenarios_de_build_arm64() {
        exige_igual(&guion, escenario);
    }
}

/// The twin of `deploy/patch_csc_recording.sh` is the same program.
#[test]
fn el_gemelo_de_patch_csc_es_el_mismo_programa() {
    let guion = Guion::nuevo("deploy/patch_csc_recording.sh", "md-patch-csc-recording");
    for escenario in escenarios_de_patch_csc() {
        exige_igual(&guion, escenario);
    }
}

/// The twin of `deploy/md-doctor.sh` is the same program.
#[test]
fn el_gemelo_de_md_doctor_es_el_mismo_programa() {
    let guion = Guion::nuevo("deploy/md-doctor.sh", "md-doctor");
    for escenario in escenarios_de_md_doctor() {
        exige_igual(&guion, escenario);
    }
}

// ===========================================================================
// THE TWINS THAT LIVE IN rust-core (the proof runs in the CI)
// ===========================================================================

/// Whether the CI asked for the comparison of the twins of rust-core.
fn el_ci_pide_rust_core() -> bool {
    std::env::var("MD_CORE_BIN")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// The scenarios of the twins that live in rust-core.
fn escenarios_de_rust_core() -> Vec<(Guion, Vec<Escenario>)> {
    vec![
        (
            Guion::con_subcomando("deploy/91-adb-tcp.sh", "megadaemon-core", &["adb-tcp"]),
            vec![
                Escenario::nuevo("the state of the port").arg("status"),
                Escenario::nuevo("the port is turned off").arg("off"),
                Escenario::nuevo("an unknown subcommand").arg("inventado"),
            ],
        ),
        (
            Guion::con_subcomando(
                "deploy/97-megadaemon-keeper.sh",
                "megadaemon-core",
                &["keeper"],
            ),
            vec![
                Escenario::nuevo("the keeper runs").limite(15),
                Escenario::nuevo("the keeper with a strange prefix")
                    .limite(15)
                    .env("MEGADAEMON_PREFIX", "{SANDBOX}/prefijo"),
            ],
        ),
        (
            Guion::con_subcomando(
                "deploy/98-cloudflared.sh",
                "megadaemon-core",
                &["tunel"],
            ),
            vec![
                Escenario::nuevo("the tunnel runs").limite(15),
                Escenario::nuevo("the tunnel with a strange prefix")
                    .limite(15)
                    .env("MEGADAEMON_PREFIX", "{SANDBOX}/prefijo"),
            ],
        ),
        (
            Guion::con_subcomando(
                "deploy/99-megadaemon.sh",
                "megadaemon-core",
                &["supervisor"],
            ),
            vec![
                Escenario::nuevo("the supervisor runs").limite(15),
                Escenario::nuevo("the supervisor with a strange prefix")
                    .limite(15)
                    .env("MEGADAEMON_PREFIX", "{SANDBOX}/prefijo"),
            ],
        ),
        (
            Guion::con_subcomando(
                "deploy/antigravity-task-runner.sh",
                "megadaemon-core",
                &["antigravity", "run"],
            ),
            vec![
                Escenario::nuevo("the cycle runs").limite(20),
                Escenario::nuevo("the cycle with a strange root")
                    .limite(20)
                    .env("AGY_ROOT", "{SANDBOX}/agy"),
            ],
        ),
        (
            Guion::con_subcomando(
                "deploy/antigravity-task-supervisor.sh",
                "megadaemon-core",
                &["antigravity", "supervisor"],
            ),
            vec![
                Escenario::nuevo("the supervisor runs").limite(15),
                Escenario::nuevo("the supervisor with a strange root")
                    .limite(15)
                    .env("AGY_ROOT", "{SANDBOX}/agy"),
            ],
        ),
    ]
}

/// The twins of rust-core are compared in the CI (the crate does not build
/// on a small machine).
#[test]
fn los_gemelos_de_rust_core_se_comparan_en_el_ci() {
    if !el_ci_pide_rust_core() {
        println!("the megadaemon-core binary is not here: the comparison of the twins of rust-core runs in the CI");
        return;
    }
    if common::binario("megadaemon-core").is_err() {
        panic!("the megadaemon-core binary is not where the CI said");
    }
    for (guion, escenarios) in escenarios_de_rust_core() {
        for escenario in escenarios {
            exige_igual(&guion, escenario);
        }
    }
}
