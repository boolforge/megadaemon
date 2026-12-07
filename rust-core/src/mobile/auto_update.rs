//! **Auto-actualización nativa** (porta `deploy/auto-update.sh`).
//!
//! QUÉ HACÍA EL SHELL
//! ------------------
//! `deploy/auto-update.sh` (169 líneas) era el actualizador de la instancia:
//!
//! 1. consulta el manifiesto `latest.json` del release de GitHub;
//! 2. if there is a new commit, download the binary of YOUR architecture;
//! 3. verifica el SHA-256 contra el `.sha256` publicado;
//! 4. install in a **versioned** path, do the **atomic swap** and reboot;
//! 5. if the new binary fails to boot, automatic **ROLLBACK** to the
//! previous version (which remains in the previous directory).
//!
//! Shell guarantees: you never delete the old version until the new one
//! arranca bien; todo queda auditado en `$STATE/update.log`; es idempotente.
//!
//! QUÉ CAMBIA AL PORTARLO
//! ----------------------
//! * **Download, hash verification and installation already exist**:
//!   [`crate::self_update::aplicar`] (descarga el asset, **exige** el
//!   `.sha256`, comprueba que el SHA coincide, **ejecuta `self-test` antes de
//!   instalar**, deja el `.prev` para el rollback y anota
//!   `binario_malo.sha256` para no reinstalar un asset que ya murió).
//! None of that is reimplemented here.
//! * What WAS typical of the shell and is preserved: the **versioned directory**
//!   (`<prefijo>/versions/<sha>/`), el enlace `current`, la poda de las
//! old versions, the removal of obsolete web templates (so that
//!   se sirva la embebida) y el `current_sha` del estado.
//! * Todo se escribe **de forma atómica**.
//!
//! Autor: sesión root de MegaDaemon (2026-11-30).

use std::path::{Path, PathBuf};

use crate::repair_environment::{Estado, Veredicto};

use super::{eslabon, veredicto};

/// How many versions are saved by default (the shell: 3).
pub const VERSIONES_POR_DEFECTO: usize = 3;

// ---------------------------------------------------------------------------
// THE KNOBS OF THE AUTO-UPDATER OF THE PHONE
// ---------------------------------------------------------------------------

/// How many versions are kept in the `versions/` directory.
fn conservar_versiones() -> usize {
    crate::effective_config::u64_de(
        "auto_update.versions_a_conservar",
        VERSIONES_POR_DEFECTO as u64,
    ) as usize
}

/// Whether the update is applied (false = only check).
fn aplicar() -> bool {
    crate::effective_config::bool_de("auto_update.aplicar", true)
}

/// Whether the daemon is restarted after the install.
fn reiniciar() -> bool {
    crate::effective_config::bool_de("auto_update.reiniciar_despues", true)
}

/// How many lines of the log of the updater are kept in the report.
fn rastro_lineas() -> usize {
    crate::effective_config::u64_de("auto_update.rastro_lineas", 25) as usize
}

/// Nombre del fichero con la versión activa (`<state_dir>/current_sha`).
pub const NOMBRE_CURRENT_SHA: &str = "current_sha";

/// Opciones del auto-actualizador.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// ¿Cuántas versiones se conservan en `versions/`?
    pub conservar_versiones: usize,
    /// Is the update applied?  (false = just check)
    pub aplicar: bool,
    /// Does the daemon restart after installing?
    pub reiniciar: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            conservar_versiones: conservar_versiones(),
            aplicar: aplicar(),
            reiniciar: reiniciar(),
        }
    }
}

/// El directorio de versiones (`<prefijo>/versions`).
pub fn directorio_de_versiones(cfg: &super::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("versions")
}

/// El fichero con la versión activa (`<state_dir>/current_sha`).
pub fn ruta_current_sha(cfg: &super::Config) -> PathBuf {
    Path::new(&cfg.state_dir).join(NOMBRE_CURRENT_SHA)
}

/// The active version (the one that says the status).
pub fn current_sha(cfg: &super::Config) -> Option<String> {
    std::fs::read_to_string(ruta_current_sha(cfg))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// **ESTADO**: qué versión está activa y qué hay en `versions/`.
pub fn estado(cfg: &super::Config) -> Veredicto {
    let mut eslabones = Vec::new();

    let activa = current_sha(cfg);
    eslabones.push(eslabon(
        "version_activa",
        if activa.is_some() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &match &activa {
            Some(s) => s.clone(),
            None => "no consta (nunca se ha auto-actualizado)".to_string(),
        },
        "nada",
        false,
    ));

    let versiones = listar_versiones(cfg);
    eslabones.push(eslabon(
        "versiones",
        Estado::Ok,
        &format!("{} version(es) en disco", versiones.len()),
        "nada",
        false,
    ));

    // El binario en disco frente al **en servicio**: si difieren, el proceso
    // continue with the old code (MEASURED 2026-11-25: the mobile was 7 hours
    // with the old binary in memory).
    let desfasado = crate::self_update::desfasado();
    eslabones.push(eslabon(
        "en_servicio",
        if desfasado { Estado::Aviso } else { Estado::Ok },
        &format!(
            "disco {} | en servicio {}",
            &crate::self_update::sha_en_disco()[..crate::self_update::sha_prefijo_chars()
                .min(crate::self_update::sha_en_disco().len())],
            &crate::self_update::sha_de_arranque()[..crate::self_update::sha_prefijo_chars()
                .min(crate::self_update::sha_de_arranque().len())]
        ),
        "reiniciar el daemon",
        false,
    ));

    veredicto(eslabones)
}

/// **CHECK**: is there a new version?  It doesn't download anything.
pub fn comprobar(cfg: &super::Config) -> Veredicto {
    let bin = cfg.binario();
    match crate::self_update::comprobar(&bin) {
        crate::self_update::Estado::Actual => veredicto(vec![eslabon(
            "actualizacion",
            Estado::Ok,
            "ya esta en la ultima version",
            "nada",
            false,
        )]),
        crate::self_update::Estado::Actualizable { short } => veredicto(vec![eslabon(
            "actualizacion",
            Estado::Aviso,
            &format!("hay version nueva ({short})"),
            "ejecutar el auto-actualizador",
            false,
        )]),
        crate::self_update::Estado::Desconocido { motivo } => veredicto(vec![eslabon(
            "actualizacion",
            Estado::Aviso,
            &format!("no se pudo saber: {motivo}"),
            "nada (no se toca el movil)",
            false,
        )]),
    }
}

/// **ACTUALIZAR**: comprueba, instala (verificada), versiona y poda.
///
/// It is **idempotent**: if it is already up to date, it does not download or write anything.
pub fn actualizar(cfg: &super::Config, opts: &Opciones) -> Veredicto {
    let mut eslabones = Vec::new();
    let bin = cfg.binario();

    // 1) what's up?  (without a network you don't touch your phone)
    let estado_actual = crate::self_update::comprobar(&bin);
    let short_nueva = match &estado_actual {
        crate::self_update::Estado::Actualizable { short } => short.clone(),
        crate::self_update::Estado::Actual => {
            eslabones.push(eslabon(
                "actualizacion",
                Estado::Ok,
                "ya estaba en la ultima version: no se descarga nada",
                "nada",
                false,
            ));
            return veredicto(eslabones);
        }
        crate::self_update::Estado::Desconocido { motivo } => {
            eslabones.push(eslabon(
                "actualizacion",
                Estado::Aviso,
                &format!("no se pudo comprobar la release: {motivo}"),
                "nada (no se toca el movil)",
                false,
            ));
            return veredicto(eslabones);
        }
    };

    if !opts.aplicar {
        eslabones.push(eslabon(
            "actualizacion",
            Estado::Aviso,
            &format!("hay version nueva ({short_nueva}) pero no se aplica (--check)"),
            "nada",
            false,
        ));
        return veredicto(eslabones);
    }

    // 2) instalar: **el motor que ya existe** (sha256 obligatorio + `self-test`
    //    antes de instalar + `.prev` + `binario_malo.sha256`).
    let resultado = match crate::self_update::aplicar(&bin) {
        Ok(r) => r,
        Err(e) => {
            eslabones.push(eslabon(
                "actualizacion",
                Estado::Fallo,
                &e,
                "no se instala nada sin verificar",
                true,
            ));
            return veredicto(eslabones);
        }
    };
    eslabones.push(eslabon(
        "actualizacion",
        if resultado.instalado {
            Estado::Reparado
        } else {
            Estado::Ok
        },
        &resultado.detalle,
        "nada",
        false,
    ));

    if !resultado.instalado {
        // Nada nuevo en disco: no se versiona ni se poda nada.
        return veredicto(eslabones);
    }

    // 3) la copia versionada (lo propio del shell) + el enlace `current`.
    match publicar_version(cfg, &short_nueva, &bin) {
        Ok(ruta) => eslabones.push(eslabon(
            "version",
            Estado::Reparado,
            &format!("versionada en {}", ruta.display()),
            "nada",
            false,
        )),
        Err(e) => eslabones.push(eslabon("version", Estado::Aviso, &e, "nada", false)),
    }

    // 4) obsolete web templates: if they are OLDER than the binary
    // new, they are deleted ⇒ the daemon serves the embedded one (that of the binary
    // new).  MEASURED (2026-11-23): with the old template on disk, the
    // mobile still served UI V1.
    let retiradas = retirar_plantillas_obsoletas(cfg, &bin);
    eslabones.push(eslabon(
        "plantillas_web",
        if retiradas.is_empty() {
            Estado::Ok
        } else {
            Estado::Reparado
        },
        &format!("{} plantilla(s) obsoleta(s) retirada(s)", retiradas.len()),
        "nada",
        false,
    ));

    // 5) pruning: the most recent N are preserved.
    let podadas = podar_versiones(cfg, opts.conservar_versiones);
    eslabones.push(eslabon(
        "poda",
        Estado::Reparado,
        &format!("{} version(es) vieja(s) eliminada(s)", podadas.len()),
        "nada",
        false,
    ));

    // 6) the active version, in the state.
    if let Err(e) = crate::util_fs::write_atomic(
        &ruta_current_sha(cfg),
        format!("{short_nueva}\n").as_bytes(),
        0o644,
    ) {
        eslabones.push(eslabon("current_sha", Estado::Aviso, &e, "nada", false));
    } else {
        eslabones.push(eslabon(
            "current_sha",
            Estado::Reparado,
            &short_nueva,
            "nada",
            false,
        ));
    }

    // 7) reboot (the daemon exits with code 10 and the supervisor relaunches it).
    //
    // MEASURED (2026-12-04): the knob `auto_update.reiniciar_despues` was
    // documented and NOBODY read it: the daemon ALWAYS restarted after the
    // update.  Now the configuration decides: with the knob off the new
    // binary stays installed and enters service on the next restart.
    let reiniciar = opts.reiniciar && resultado.reiniciar;
    if reiniciar && crate::self_update::reiniciar_despues() {
        crate::stack::reiniciar_supervisor();
        eslabones.push(eslabon(
            "reinicio",
            Estado::Reparado,
            "el supervisor relanza el daemon con el binario nuevo",
            "nada",
            false,
        ));
    } else if reiniciar {
        eslabones.push(eslabon(
            "reinicio",
            Estado::Aviso,
            "the restart after the update is disabled by the configuration (auto_update.reiniciar_despues)",
            "the new binary enters service on the next restart",
            false,
        ));
    }

    veredicto(eslabones)
}

/// The **HISTORY** of versions: those on disk (with their date and
/// size), which is active, which is in service and the trace of what has been
/// passed (the auto-updater log).
///
/// MEASURED (2026-12-04, el jefe): el panel de actualización daba TRES
/// links and nothing more: neither what versions there were, nor when each was installed.
/// one, or what happened.  This is what was missing to be able to answer "what
/// have it installed and why hasn't it been updated?" without leaving the UI.
pub fn historial(cfg: &super::Config) -> serde_json::Value {
    use serde_json::json;
    let dir = directorio_de_versiones(cfg);
    let activa = current_sha(cfg);
    let en_servicio = crate::self_update::sha_de_arranque().to_string();
    let mut versiones: Vec<serde_json::Value> = Vec::new();
    for short in listar_versiones(cfg) {
        let bin = dir.join(&short).join(super::NOMBRE_BINARIO);
        let meta = std::fs::metadata(&bin).ok();
        let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let when = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map(|t| {
                let s: u64 = t
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                s
            })
            .unwrap_or(0);
        let sha = if bin.is_file() {
            crate::self_update::sha256_de_fichero(&bin).unwrap_or_default()
        } else {
            String::new()
        };
        let sha16 = &sha[..crate::self_update::sha_prefijo_chars().min(sha.len())];
        versiones.push(json!({
            "short": short,
            "bytes": bytes,
            "when": when,
            "sha16": sha16,
            "activa": activa.as_deref() == Some(short.as_str()),
            "en_servicio": !sha.is_empty() && en_servicio.starts_with(sha16),
            "ruta": bin.display().to_string(),
            "instalado": bin.is_file(),
        }));
    }
    // The trace: what the self-updater has left written.
    let sd = crate::cockpit_server::state_dir();
    let mut rastro: Vec<String> = Vec::new();
    for nombre in ["auto_update.log", "update.log"] {
        let ruta = std::path::Path::new(&sd).join(nombre);
        if let Ok(texto) = std::fs::read_to_string(&ruta) {
            for l in texto.lines().rev().take(rastro_lineas()) {
                rastro.push(format!("{nombre}: {l}"));
            }
        }
    }
    rastro.reverse();
    json!({
        "ok": true,
        "activa": activa,
        "en_servicio_sha16": &en_servicio[..crate::self_update::sha_prefijo_chars().min(en_servicio.len())],
        "desfasado": crate::self_update::desfasado(),
        "versiones": versiones,
        "rastro": rastro,
        "directorio": dir.display().to_string(),
    })
}

/// **Publish version**: Copy the installed binary to the versioned directory
/// y apunta el enlace `current` a él.
///
/// Es la parte del shell que NO existía en `self_update` (que sólo deja el
/// `.prev`).  La copia se hace **de forma atómica** y el enlace se cambia con
/// `rename` (atómico) ⇒ nunca hay un `current` a medias.
pub fn publicar_version(
    cfg: &super::Config,
    short: &str,
    origen: &Path,
) -> Result<PathBuf, String> {
    let dir = directorio_de_versiones(cfg).join(short);
    let destino = dir.join(super::NOMBRE_BINARIO);
    let datos = std::fs::read(origen).map_err(|e| format!("leer {}: {e}", origen.display()))?;
    crate::util_fs::write_atomic(&destino, &datos, 0o755)?;

    // El enlace `current`: se crea en `.new` y se renombra encima (atómico).
    let current = Path::new(&cfg.prefijo).join("current");
    let tmp = Path::new(&cfg.prefijo).join("current.new");
    let _ = std::fs::remove_file(&tmp);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&destino, &tmp)
            .map_err(|e| format!("enlace {}: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, &current)
        .map_err(|e| format!("renombrar {} -> {}: {e}", tmp.display(), current.display()))?;
    Ok(destino)
}

/// The versions that are on disk (name = the short of the commit).
pub fn listar_versiones(cfg: &super::Config) -> Vec<String> {
    let dir = directorio_de_versiones(cfg);
    let Ok(entradas) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entradas
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    out.sort();
    out
}

/// **Poda** las versiones viejas: conserva las `conservar` más recientes (por
/// fecha de modificación) y borra el resto.
///
/// MEASURED: el shell usaba `ls -1dt "$VERSIONS"/* | tail -n +4` (la más nueva
/// primero, se quedaban las tres primeras).  Aquí lo mismo, pero sin `ls`.
pub fn podar_versiones(cfg: &super::Config, conservar: usize) -> Vec<String> {
    let dir = directorio_de_versiones(cfg);
    let conservar = conservar.max(1);
    let Ok(entradas) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for e in entradas.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let mtime = std::fs::metadata(&p)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        items.push((p, mtime));
    }
    // From newest to oldest.
    items.sort_by(|a, b| b.1.cmp(&a.1));
    let mut borradas = Vec::new();
    for (p, _) in items.into_iter().skip(conservar) {
        let nombre = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if std::fs::remove_dir_all(&p).is_ok() {
            borradas.push(nombre);
        }
    }
    borradas
}

/// **Retira las plantillas web obsoletas** (más antiguas que `referencia`).
///
/// MEASURED (2026-11-23): An OLD web template on disk takes precedence over
/// the embedded ⇒ after updating the binary, the mobile continued serving the UI
/// old.  Rule: If the template is older than the new binary, it is
/// deletes ⇒ the daemon serves the embed (that of the new binary).
pub fn retirar_plantillas_obsoletas(cfg: &super::Config, referencia: &Path) -> Vec<String> {
    let mut retiradas = Vec::new();
    for nombre in [
        "web/cockpit_v2.html",
        "web/webui_v2.css",
        "web/cockpit_template.html",
    ] {
        let ruta = Path::new(&cfg.prefijo).join(nombre);
        if !ruta.is_file() {
            continue;
        }
        if es_mas_viejo(&ruta, referencia) {
            if std::fs::remove_file(&ruta).is_ok() {
                retiradas.push(ruta.display().to_string());
            }
        }
    }
    retiradas
}

/// ¿Es `a` más antiguo que `b`?  (por fecha de modificación)
pub fn es_mas_viejo(a: &Path, b: &Path) -> bool {
    let Ok(ma) = std::fs::metadata(a).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(mb) = std::fs::metadata(b).and_then(|m| m.modified()) else {
        return false;
    };
    ma < mb
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` cuelga del padre (`instalador`), no de `movil`.
    use super::super::pruebas::{foto, nombres, temporal};
    use std::time::{Duration, SystemTime};

    fn movil_falso(nombre: &str) -> (std::path::PathBuf, super::super::Config) {
        let raiz = temporal(nombre);
        let cfg = super::super::Config::de_prueba(&raiz);
        (raiz, cfg)
    }

    /// Crea una versión en `versions/<short>` con una fecha concreta.
    fn crear_version(cfg: &super::super::Config, short: &str, edad: Duration) {
        let dir = directorio_de_versiones(cfg).join(short);
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join(super::super::NOMBRE_BINARIO);
        std::fs::write(&ruta, short.as_bytes()).unwrap();
        // MEASURED (2026-12-01): the date goes in the DIRECTORY of the version
        // (es lo que ordena la poda, igual que el `ls -1dt` del shell), NO
        // in the binary inside: with the date of the file the 5 versions
        // They came out with the SAME one and the pruning took one at random.
        let cuando = SystemTime::now() - edad;
        let f = std::fs::File::open(&dir).unwrap();
        f.set_modified(cuando).unwrap();
    }

    // ------------------------------------------------------------------
    // LA PODA
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-21): the mobile phone was left with **41 MB per version** ⇒
    /// without pruning, the prefix was filled.  The shell kept the last 3
    /// (`ls -1dt … | tail -n +4`); aquí lo mismo, sin `ls`.
    #[test]
    fn la_poda_conserva_las_tres_mas_recientes() {
        let (raiz, cfg) = movil_falso("au-poda");
        crear_version(&cfg, "v1", Duration::from_secs(4000));
        crear_version(&cfg, "v2", Duration::from_secs(3000));
        crear_version(&cfg, "v3", Duration::from_secs(2000));
        crear_version(&cfg, "v4", Duration::from_secs(1000));
        crear_version(&cfg, "v5", Duration::from_secs(10));

        let borradas = podar_versiones(&cfg, 3);
        assert_eq!(
            borradas.len(),
            2,
            "se borran las dos mas viejas: {borradas:?}"
        );

        let quedan = listar_versiones(&cfg);
        assert_eq!(quedan.len(), 3, "{quedan:?}");
        assert!(quedan.contains(&"v5".to_string()), "{quedan:?}");
        assert!(quedan.contains(&"v4".to_string()), "{quedan:?}");
        assert!(quedan.contains(&"v3".to_string()), "{quedan:?}");
        assert!(!quedan.contains(&"v1".to_string()), "{quedan:?}");
        assert!(!quedan.contains(&"v2".to_string()), "{quedan:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Podar dos veces no cambia nada (idempotente).
    #[test]
    fn la_poda_es_idempotente() {
        let (raiz, cfg) = movil_falso("au-poda-idem");
        for (i, s) in ["v1", "v2", "v3", "v4"].iter().enumerate() {
            crear_version(&cfg, s, Duration::from_secs(4000 - (i as u64) * 1000));
        }
        podar_versiones(&cfg, 3);
        let foto1 = foto(&raiz);
        let segunda = podar_versiones(&cfg, 3);
        assert!(
            segunda.is_empty(),
            "la segunda poda no tiene que borrar nada"
        );
        assert_eq!(foto1, foto(&raiz));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LAS PLANTILLAS OBSOLETAS
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-23): an OLD web template on disk takes priority
    /// about the embedded ⇒ after updating the binary, the mobile still
    /// serving UI V1.  Rule: If the template is **older** than the
    /// binario nuevo, se borra.
    #[test]
    fn la_plantilla_obsoleta_se_retira_y_la_nueva_no() {
        let (raiz, cfg) = movil_falso("au-plantilla");
        let web = Path::new(&cfg.prefijo).join("web");
        std::fs::create_dir_all(&web).unwrap();

        let bin = cfg.binario();
        std::fs::write(&bin, b"binario nuevo").unwrap();

        // La plantilla es 10 minutos más ANTIGUA que el binario => se retira.
        let vieja = web.join("cockpit_v2.html");
        std::fs::write(&vieja, b"<html>vieja</html>").unwrap();
        let f = std::fs::File::options().write(true).open(&vieja).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(600))
            .unwrap();

        // La del CSS es MÁS NUEVA que el binario => se queda.
        let nueva = web.join("webui_v2.css");
        std::fs::write(&nueva, b"/* nueva */").unwrap();
        let f2 = std::fs::File::options().write(true).open(&nueva).unwrap();
        f2.set_modified(SystemTime::now() + Duration::from_secs(600))
            .unwrap();

        let retiradas = retirar_plantillas_obsoletas(&cfg, &bin);
        assert_eq!(retiradas.len(), 1, "{}", retiradas.join(", "));
        assert!(retiradas[0].contains("cockpit_v2.html"));
        assert!(
            !vieja.exists(),
            "la plantilla obsoleta tiene que estar fuera"
        );
        assert!(nueva.exists(), "la plantilla nueva tiene que quedarse");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LA VERSIÓN PUBLICADA
    // ------------------------------------------------------------------

    /// Publishing the version twice leaves the same status (the link
    /// `current` se cambia con `rename` ⇒ atómico).
    #[test]
    fn publicar_version_es_idempotente() {
        let (raiz, cfg) = movil_falso("au-version");
        let bin = cfg.binario();
        std::fs::create_dir_all(Path::new(&cfg.prefijo)).unwrap();
        std::fs::write(&bin, b"contenido del binario").unwrap();

        let r1 = publicar_version(&cfg, "abc1234", &bin).expect("publicar");
        assert!(r1.is_file());
        assert_eq!(std::fs::read(&r1).unwrap(), b"contenido del binario");

        let foto1 = foto(&raiz);
        let r2 = publicar_version(&cfg, "abc1234", &bin).expect("publicar 2");
        assert_eq!(r1, r2);
        assert_eq!(foto1, foto(&raiz), "publicar dos veces deja lo mismo");

        // El enlace `current` apunta a la versión.
        let current = Path::new(&cfg.prefijo).join("current");
        assert!(current.exists(), "tiene que estar el enlace current");
        let destino = std::fs::read_link(&current).unwrap();
        assert_eq!(destino, r1);
        // Y no queda ningún temporal.
        let sucios: Vec<String> = nombres(&Path::new(&cfg.prefijo))
            .into_iter()
            .filter(|n| n.contains(".tmp-") || n == "current.new")
            .collect();
        assert!(sucios.is_empty(), "temporales sucios: {sucios:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// The status tells which version is active.
    #[test]
    fn el_estado_dice_la_version_activa() {
        let (raiz, cfg) = movil_falso("au-estado");
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        assert!(current_sha(&cfg).is_none());
        crate::util_fs::write_atomic(&ruta_current_sha(&cfg), b"abc1234\n", 0o644).unwrap();
        assert_eq!(current_sha(&cfg).as_deref(), Some("abc1234"));
        let v = estado(&cfg);
        assert!(!v.eslabones.is_empty());
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
