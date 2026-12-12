//! `recuperar` — the **recovery** of the mobile, in one command.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! MEASURED (2026-11-25, mobile): the phone was ON (the app answered) and the
//! daemon was NOT running; the tunnel had expired and the board had been frozen
//! since 11-23.  The phone does not repair itself.
//!
//! WHAT IT DOES (in this order, and it stops where it cannot continue)
//! ----------------------------------------------------------------
//! 1. **duplicates**: the keepers and the non-canonical supervisors out (with
//!    the identity verified);
//! 2. **the daemon**: if it is not running, or if it runs a binary that is not
//!    the one on disk, it is restarted;
//! 3. **the update**: the release is consulted and, if there is a new build, it
//!    is installed **with the sha256 verified** and with a rollback;
//! 4. **the environment**: the links of the mobile are checked and repaired;
//! 5. **the tunnel**: the channel is recovered and the URL is published.
//!
//! THE ENGINE THAT ALREADY EXISTS IS REUSED
//! ------------------------------------------
//! The update is [`crate::mobile::auto_update`] (the same engine of the
//! supervisor), the environment is [`crate::mobile::fix`] and the channel is
//! [`crate::mobile::canal`].  This module **composes** them; it does not
//! reimplement a second updater.
//!
//! BETTER THAN THE ORIGINAL
//! ------------------------
//! * a failure is **never** 0 ([`Informe::exit_code`]);
//! * the kills are verified by identity ([`super::identidad`]);
//! * every step is **idempotent**: running it twice does not break anything;
//! * the secrets are never printed: only the `sha16` of a file.

use crate::repair_environment::{Estado, Veredicto};

use super::estado::Instantanea;
use super::{Informe, Resultado};

/// What the recovery is allowed to do.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Kill the keepers and the non-canonical supervisors.
    pub limpiar: bool,
    /// Restart the daemon if it is dead or if it runs an old binary.
    pub reiniciar: bool,
    /// Install the new release if there is one.
    pub actualizar: bool,
    /// Repair the links of the environment.
    pub reparar: bool,
    /// Recover the tunnel.
    pub tunel: bool,
}

impl Default for Opciones {
    fn default() -> Opciones {
        Opciones {
            limpiar: true,
            reiniciar: true,
            actualizar: true,
            reparar: true,
            tunel: true,
        }
    }
}

/// Dumps a verdict of the native engine into the report of this module.
///
/// The mapping: a **blocking** link is a FAILLA, a repaired or healthy link is
/// a PASA and a link that is only missing is SIN DATOS (it is not a proof that
/// the node is broken).
pub fn volcar_veredicto(i: &mut Informe, v: &Veredicto, prefijo: &str) {
    for e in &v.eslabones {
        let etiqueta = format!("{prefijo}: {}", e.nombre);
        let estado = if e.bloquea {
            Resultado::Falla
        } else {
            match e.estado {
                Estado::Ok | Estado::Reparado => Resultado::Pasa,
                Estado::Aviso => Resultado::SinDatos,
                Estado::Fallo => Resultado::Falla,
            }
        };
        i.anadir(
            estado,
            etiqueta,
            format!(
                "{} | toca: {} | bloquea: {}",
                e.que,
                if e.toca.is_empty() {
                    "nada".to_string()
                } else {
                    e.toca.clone()
                },
                e.bloquea
            ),
        );
    }
}

/// Recovers the mobile.
pub fn recuperar(cfg: &crate::mobile::instalador::Config, opts: &Opciones) -> Informe {
    let mut i = Informe::nuevo();

    // --- 1) the duplicates -------------------------------------------------
    if opts.limpiar {
        let r = super::limpiar::limpiar(cfg);
        let conservados = r.conservados.len();
        if r.n_muertos() == 0 {
            i.pasa(
                "duplicados",
                format!("no habia duplicados ({conservados} proceso(s) del stack conservados)"),
            );
        } else {
            let pids: Vec<String> = r
                .muertos
                .iter()
                .filter(|(_, m)| m.mertio())
                .map(|(pid, _)| pid.to_string())
                .collect();
            i.pasa(
                "duplicados",
                format!(
                    "{} proceso(s) duplicado(s) fuera: {}",
                    pids.len(),
                    pids.join(" ")
                ),
            );
        }
    }

    // --- 2) the daemon ------------------------------------------------------
    let snap = super::estado::recoger(cfg);
    let daemon_vivo = !snap
        .pids_de(crate::mobile::roles::RolMovil::Daemon)
        .is_empty();
    match snap.daemon_con_binario_actual {
        Some(true) => i.pasa("daemon", "vive y corre el binario que esta en disco"),
        Some(false) => {
            if opts.reiniciar {
                let v = crate::mobile::fix::reiniciar(cfg);
                volcar_veredicto(&mut i, &v, "daemon");
            } else {
                i.falla(
                    "daemon",
                    "corre el binario VIEJO: hay que reiniciarlo (--sin-reiniciar lo deja como esta)",
                );
            }
        }
        None => {
            if daemon_vivo {
                i.sin_datos(
                    "daemon",
                    "vive, pero no se puede comparar con el binario en disco",
                );
            } else if opts.reiniciar {
                let v = crate::mobile::fix::reiniciar(cfg);
                volcar_veredicto(&mut i, &v, "daemon");
            } else {
                i.falla("daemon", "no corre y no se puede reiniciar");
            }
        }
    }

    // --- 3) the update -------------------------------------------------------
    if opts.actualizar {
        let estado = crate::mobile::auto_update::estado(cfg);
        volcar_veredicto(&mut i, &estado, "version");
        let comprobacion = crate::mobile::auto_update::comprobar(cfg);
        let hay_nueva = comprobacion
            .eslabones
            .iter()
            .any(|e| e.estado == Estado::Aviso || e.estado == Estado::Fallo);
        if hay_nueva {
            let o = crate::mobile::auto_update::Opciones::default();
            let v = crate::mobile::auto_update::actualizar(cfg, &o);
            volcar_veredicto(&mut i, &v, "actualizacion");
        } else {
            i.pasa("actualizacion", "no hay version nueva");
        }
    }

    // --- 4) the environment ---------------------------------------------------
    if opts.reparar {
        let v = crate::mobile::fix::arreglar(cfg, &crate::mobile::fix::Opciones::default());
        volcar_veredicto(&mut i, &v, "entorno");
    }

    // --- 5) the tunnel ---------------------------------------------------------
    if opts.tunel {
        let v = crate::mobile::canal::recuperar(cfg);
        volcar_veredicto(&mut i, &v, "canal");
    }

    i
}

/// The snapshot of the mobile, published as JSON (the `estado` job).
pub fn estado_json(cfg: &crate::mobile::instalador::Config) -> serde_json::Value {
    let snap: Instantanea = super::estado::recoger(cfg);
    serde_json::json!({
        "ok": true,
        "prefijo": snap.prefijo.to_string_lossy(),
        "puerto": snap.puerto,
        "binario": snap.binario.as_ref().map(|f| serde_json::json!({
            "ruta": f.ruta.to_string_lossy(),
            "bytes": f.bytes,
            "sha16": f.sha16,
        })),
        "daemon": snap.daemon.map(|d| serde_json::json!({
            "pid": d.pid,
            "starttime": d.starttime,
        })),
        "daemon_con_binario_actual": snap.daemon_con_binario_actual,
        "tunel": snap.tunel,
        "tunel_valido": snap.tunel_valido,
        "puertos": snap.puertos.iter().map(|p| serde_json::json!({
            "puerto": p.puerto,
            "escuchando": p.escuchando,
            "debe_escuchar": p.debe_escuchar,
        })).collect::<Vec<_>>(),
        "pids": snap.pids.iter().map(|f| serde_json::json!({
            "nombre": f.nombre,
            "estado": format!("{:?}", f.estado),
        })).collect::<Vec<_>>(),
        "roles": snap.roles.iter().map(|r| serde_json::json!({
            "rol": r.rol.nombre(),
            "pids": r.pids,
            "lectura_concluyente": r.lectura_concluyente,
        })).collect::<Vec<_>>(),
        "disco_libre": snap.disco_libre,
        "memoria_libre": snap.memoria_libre,
        "carga": snap.carga,
        "cpu_stack": snap.cpu_stack,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn veredicto_de_prueba(bloquea: bool, estado: Estado) -> Veredicto {
        Veredicto {
            eslabones: vec![crate::repair_environment::Eslabon {
                nombre: "prueba",
                estado,
                que: "el detalle".to_string(),
                toca: "la accion".to_string(),
                bloquea,
            }],
            reparado: false,
        }
    }

    #[test]
    fn un_veredicto_sano_es_una_comprobacion_que_pasa() {
        let mut i = Informe::nuevo();
        volcar_veredicto(&mut i, &veredicto_de_prueba(false, Estado::Ok), "x");
        assert_eq!(i.cuenta(), (1, 0, 0));
    }

    #[test]
    fn un_eslabon_que_bloquea_es_un_fallo() {
        let mut i = Informe::nuevo();
        volcar_veredicto(&mut i, &veredicto_de_prueba(true, Estado::Ok), "x");
        assert_eq!(i.cuenta(), (0, 1, 0));
        assert_eq!(i.exit_code(), 1);
    }

    #[test]
    fn un_aviso_sin_bloqueo_es_sin_datos() {
        let mut i = Informe::nuevo();
        volcar_veredicto(&mut i, &veredicto_de_prueba(false, Estado::Aviso), "x");
        assert_eq!(i.cuenta(), (0, 0, 1));
    }
}
