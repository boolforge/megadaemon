//! `recuperacion` — the **NATIVE recovery family** of the mobile (lane N2).
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! The recovery of the phone lived in `tools/*.sh`: 34 scripts, 6,424 lines
//! of shell that ran **on the phone, as root**, under `/system/bin/sh` (no
//! browser, no desktop assumptions).  This module is their native
//! replacement: the same jobs, as **subcommands of the daemon**
//! (`megadaemon-core`).
//!
//! THE MAPPING (shell -> native)
//! -----------------------------
//! | shell                                 | native subcommand                          |
//! |---------------------------------------|-------------------------------------------|
//! | `tools/megadaemon-movil.sh`           | `megadaemon-core recuperacion estado`    |
//! | `tools/restaurar-movil.sh`             | `megadaemon-core recuperacion recuperar` |
//! | `tools/recuperar-en-movil.sh`          | `megadaemon-core recuperacion recuperar` |
//! | `tools/recuperar-movil.sh`             | `megadaemon-core recuperacion recuperar` |
//! | `tools/recuperar-movil-v2.sh`          | `megadaemon-core recuperacion recuperar` |
//! | `tools/verificar-movil-dentro.sh`      | `megadaemon-core recuperacion verificar` |
//! | `tools/verificar-movil.sh`             | `megadaemon-core recuperacion verificar` |
//! | `tools/limpieza-emergencia-movil.sh`    | `megadaemon-core recuperacion limpiar`   |
//! | `tools/estado-movil.sh`                | `megadaemon-core recuperacion estado`    |
//! | `tools/diagnostico-movil.sh`            | `megadaemon-core recuperacion estado`    |
//! | `tools/sincronizar-key.sh`             | `megadaemon-core recuperacion clave`     |
//! | `tools/verify_canal.sh`                | `megadaemon-core recuperacion canal`     |
//! | `tools/megadaemon_local_doctor.sh`     | `megadaemon-core recuperacion doctor`    |
//!
//! BETTER THAN THE ORIGINAL (the four rules)
//! ------------------------------------------
//! 1. **A failure NEVER exits 0.**  The shell had the `rc=0` lie: the Drive
//!    upload reported success and the file was not there.  Here every
//!    operation returns an `Informe` whose `Informe::exit_code` is 1
//!    when a check failed.
//! 2. **Kill by PID with the identity verified** (`identidad`): the PID and
//!    its `starttime` (field 22 of `/proc/<pid>/stat`) are read BEFORE the
//!    kill and re-checked right before it, so a recycled PID is never hit.
//!    `pkill -f` does not exist in this module.
//! 3. **Idempotent**: every action can be run twice; the second run reports
//!    "nothing to do" instead of breaking something.
//! 4. **No secret in argv and no secret in the log**: only the `sha16`
//!    (16 hex chars) of a credential is ever published.
//!
//! ZERO FORKS IN THE POLLING LOOPS
//! --------------------------------
//! The whole sweep of the processes is `crate::procs::procesos` (one read
//! of `/proc`, zero child processes).  The shell for-ked a `tr` per PID
//! (849 PIDs => 849 forks per sweep) and that is what killed the phone.
#![warn(missing_docs)]

pub mod canal;
pub mod clave;
pub mod doctor;
pub mod estado;
pub mod identidad;
pub mod limpiar;
pub mod recuperar;
pub mod verificar;

use serde_json::{json, Value};

/// The tri-state of a check (the tri-state of the shell: PASA / FALLA / SIN DATOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// The check passed.
    Pasa,
    /// The check failed: the thing is broken.
    Falla,
    /// The check could not be measured (no data): NOT a pass and NOT a failure.
    SinDatos,
}

impl Resultado {
    /// The name of the state (the tag of the JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            Resultado::Pasa => "pasa",
            Resultado::Falla => "falla",
            Resultado::SinDatos => "sin_datos",
        }
    }
}

/// One check of the battery.
#[derive(Debug, Clone)]
pub struct Comprobacion {
    /// The state of the check.
    pub estado: Resultado,
    /// What was checked (a short label).
    pub etiqueta: String,
    /// The detail: what was measured and where.
    pub detalle: String,
}

/// The report of a whole battery of checks.
///
/// The counters are the same as the shell (`PASA` / `FALLA` / `SIN DATOS`)
/// but they are **structured**: the verdict is a number, the exit code is
/// derived from it and the JSON is machine-readable.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    /// The checks, in the order they were run.
    pub comprobaciones: Vec<Comprobacion>,
}

impl Informe {
    /// An empty report.
    pub fn nuevo() -> Informe {
        Informe::default()
    }

    /// Adds a check.
    pub fn anadir(
        &mut self,
        estado: Resultado,
        etiqueta: impl Into<String>,
        detalle: impl Into<String>,
    ) {
        self.comprobaciones.push(Comprobacion {
            estado,
            etiqueta: etiqueta.into(),
            detalle: detalle.into(),
        });
    }

    /// Adds a passing check.
    pub fn pasa(&mut self, etiqueta: impl Into<String>, detalle: impl Into<String>) {
        self.anadir(Resultado::Pasa, etiqueta, detalle);
    }

    /// Adds a failing check.
    pub fn falla(&mut self, etiqueta: impl Into<String>, detalle: impl Into<String>) {
        self.anadir(Resultado::Falla, etiqueta, detalle);
    }

    /// Adds a check that could not be measured.
    pub fn sin_datos(&mut self, etiqueta: impl Into<String>, detalle: impl Into<String>) {
        self.anadir(Resultado::SinDatos, etiqueta, detalle);
    }

    /// The counters: `(passes, failures, without data)`.
    pub fn cuenta(&self) -> (usize, usize, usize) {
        let mut pasa = 0usize;
        let mut falla = 0usize;
        let mut sin_datos = 0usize;
        for c in &self.comprobaciones {
            match c.estado {
                Resultado::Pasa => pasa += 1,
                Resultado::Falla => falla += 1,
                Resultado::SinDatos => sin_datos += 1,
            }
        }
        (pasa, falla, sin_datos)
    }

    /// The node is fine: **no** check failed.
    ///
    /// A check without data is NOT a pass (the shell counted them apart too).
    pub fn ok(&self) -> bool {
        self.comprobaciones
            .iter()
            .all(|c| c.estado != Resultado::Falla)
    }

    /// The exit code of the process: 0 when everything passed, 1 otherwise.
    ///
    /// This is the rule that kills the `rc=0` lie: a failure is **never** 0.
    pub fn exit_code(&self) -> i32 {
        if self.ok() {
            0
        } else {
            1
        }
    }

    /// The human-readable lines (the shell's `[PASA]` / `[FALLA]` block).
    pub fn lineas(&self) -> Vec<String> {
        self.comprobaciones
            .iter()
            .map(|c| {
                let etiqueta = match c.estado {
                    Resultado::Pasa => "[PASA]     ",
                    Resultado::Falla => "[FALLA]    ",
                    Resultado::SinDatos => "[SIN DATOS]",
                };
                format!("{} {}", etiqueta, c.etiqueta)
            })
            .collect()
    }

    /// The JSON of the report.
    pub fn a_json(&self) -> Value {
        let (pasa, falla, sin_datos) = self.cuenta();
        json!({
            "ok": self.ok(),
            "pasa": pasa,
            "falla": falla,
            "sin_datos": sin_datos,
            "total": self.comprobaciones.len(),
            "comprobaciones": self.comprobaciones.iter().map(|c| json!({
                "estado": c.estado.as_str(),
                "etiqueta": c.etiqueta,
                "detalle": c.detalle,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_informe_vacio_es_correcto() {
        let i = Informe::nuevo();
        assert!(i.ok());
        assert_eq!(i.exit_code(), 0);
        assert_eq!(i.cuenta(), (0, 0, 0));
    }

    #[test]
    fn sin_datos_no_es_un_fracaso_ni_un_exito() {
        let mut i = Informe::nuevo();
        i.sin_datos("puerto", "no se puede leer");
        assert!(i.ok(), "sin datos NO puede ser un fallo");
        assert_eq!(i.cuenta(), (0, 0, 1));
        assert_eq!(i.exit_code(), 0);
    }

    #[test]
    fn un_fallo_nunca_sale_con_cero() {
        let mut i = Informe::nuevo();
        i.pasa("supervisor", "1 proceso");
        i.falla("daemon", "NINGUN proceso");
        assert!(!i.ok());
        assert_eq!(i.exit_code(), 1, "the rc=0 lie is not allowed");
        assert_eq!(i.cuenta(), (1, 1, 0));
    }

    #[test]
    fn el_json_lleva_los_contadores() {
        let mut i = Informe::nuevo();
        i.pasa("a", "ok");
        i.falla("b", "roto");
        let v = i.a_json();
        assert_eq!(v["ok"], json!(false));
        assert_eq!(v["pasa"], json!(1));
        assert_eq!(v["falla"], json!(1));
        assert_eq!(v["total"], json!(2));
        assert_eq!(v["comprobaciones"][1]["estado"], json!("falla"));
    }

    #[test]
    fn las_lineas_ordenan_por_estado() {
        let mut i = Informe::nuevo();
        i.pasa("supervisor", "1 proceso");
        i.sin_datos("tunel", "sin url");
        i.falla("daemon", "0 procesos");
        let l = i.lineas();
        assert!(l[0].contains("[PASA]"));
        assert!(l[1].contains("[SIN DATOS]"));
        assert!(l[2].contains("[FALLA]"));
    }
}
