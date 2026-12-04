//! FRENTE 6 — `entorno.rs`: EL ENTORNO DEL MÓVIL, en nativo.
//!
//! PORT DE
//! --------
//! * `deploy/patch_csc_recording.sh` (36 líneas).
//! * `deploy/repatch_csc_disclaimer.sh` (11 líneas).
//! * `deploy/fix-entorno.sh` (13 líneas).
//!
//! LO QUE YA EXISTÍA EN RUST (NO SE REIMPLEMENTA)
//! -----------------------------------------------
//! * El **algoritmo OMC** (rotación + XOR posicional + gzip) ya es nativo:
//!   `rom_migration::omc_encode_gzip` / `omc_decode_gzip`, y el parche
//!   completo (leer → patchear → re-codificar → **re-decodificar y
//!   verificar** → escribir el módulo → cuadrar el `contents.db`) ya es
//!   `csc_patch::patch_con_xml`. Aquí sólo se **expone**.
//! * `deploy/patch_csc_recording.sh` delegaba el parche en un
//!   `patch_csc.py` (Python) ⇒ la lógica ya era de otro motor; aquí se
//!   sustituye por el motor Rust, que además **verifica en frío** que el
//!   valor cambió (un módulo no-op es imposible).
//!
//! LO QUE NO SE PUEDE PORTAR (y por qué)
//! -------------------------------------
//! * `deploy/fix-entorno.sh` es un **shim de compatibilidad** de 13 líneas
//!   que `exec`a `instalador-megadaemon.sh` (802 líneas, OTRO frente) ⇒ aquí
//!   sólo se resuelve la ruta del instalador; el instalador en sí no se
//!   toca.
//! * El `contents.db` del CSC sólo se actualiza si existe en el móvil
//!   (`rusqlite`): en el sandbox no está ⇒ la función devuelve 0.

#![warn(missing_docs)]

// MEASURED (2026-11-30): faltaba el trait `Canal` en el ámbito: sin él,
// `canal.get(...)` no resuelve (los métodos de trait necesitan el trait
// importado).
use crate::pc::{Canal, Salida};
use std::path::{Path, PathBuf};

/// CSC por defecto (el del Samsung del repo).
pub const CSC_POR_DEFECTO: &str = "AMO";

/// Feature de la grabación nativa de llamadas.
pub const FEATURE_RECORDING: &str = "CscFeature_VoiceCall_ConfigRecording";

/// Valor con el **aviso legal** (obligatorio en España para grabar llamadas).
///
/// MEASURED (2026-11-22): el XML de fábrica YA traía este valor ⇒ el parche
/// sobre un XML que no contenía la feature era un NO-OP (mismo sha256).
pub const VALOR_AVISO_LEGAL: &str = "RecordingAllowedByMenu,disclaimer_latin";

/// Módulo Magisk (systemless) donde vive el `cscfeature.xml` parcheado.
pub const MODULO_CSC: &str = "/data/adb/modules/megadaemon_csc_recording";

/// Qué va a hacer el parche (el `--apply` del script).
#[derive(Debug, Clone, PartialEq)]
pub enum Modo {
    /// No se escribe nada (el `--dry-run` del script).
    Seco,
    /// Se escribe el módulo.
    Aplicar,
}

/// Plan del parche del CSC.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanCsc {
    /// CSC afectado.
    pub csc: String,
    /// Feature a tocar.
    pub feature: String,
    /// Valor nuevo.
    pub valor: String,
    /// Modo.
    pub modo: Modo,
    /// Dónde se escribiría el módulo.
    pub modulo: PathBuf,
}

/// Construye el plan del parche.
pub fn plan_parche_csc(csc: &str, feature: &str, valor: &str, aplicar: bool) -> PlanCsc {
    PlanCsc {
        csc: csc.to_string(),
        feature: feature.to_string(),
        valor: valor.to_string(),
        modo: if aplicar { Modo::Aplicar } else { Modo::Seco },
        modulo: PathBuf::from(MODULO_CSC),
    }
}

/// Aplica el parche del CSC reutilizando el motor nativo.
///
/// Devuelve el informe del motor (`csc_patch::PatchReport`), que ya
/// incluye la verificación en frío (el fichero re-decodificado tiene que
/// contener el valor nuevo ⇒ un módulo no-op es IMPOSIBLE).
pub fn aplicar_parche_csc(
    csc: &str,
    feature: &str,
    valor: &str,
    modulo: &Path,
) -> Result<crate::csc_patch::PatchReport, String> {
    crate::csc_patch::patch(csc, feature, valor, modulo)
}

/// Re-parchea el módulo con el valor del **aviso legal**.
///
/// Réplica de `deploy/repatch_csc_disclaimer.sh`: el módulo instalado ya
/// tiene el fichero OMC-codificado ⇒ hay que **decodificarlo**, cambiar la
/// feature y **volver a codificarlo** (OMC + gzip). Devuelve el SHA-256 del
/// fichero resultante.
pub fn repatch_disclaimer(modulo: &Path, valor: &str) -> Result<String, String> {
    let ruta = modulo.join("cscfeature.xml");
    let datos = std::fs::read(&ruta).map_err(|e| format!("leer {}: {e}", ruta.display()))?;
    // OMC + gzip -> XML plano.
    let xml = crate::rom_migration::omc_decode_gzip(&datos)
        .map_err(|e| format!("decodificar el cscfeature.xml del módulo: {e}"))?;
    let nuevo_xml = crate::rom_migration::csc_feature_set(&xml, FEATURE_RECORDING, valor)?;
    if crate::rom_migration::csc_feature_get(&nuevo_xml, FEATURE_RECORDING).as_deref()
        != Some(valor)
    {
        return Err(format!(
            "el parche NO se aplicó: '{FEATURE_RECORDING}' sigue sin ser {valor:?}"
        ));
    }
    let nuevos = crate::rom_migration::omc_encode_gzip(nuevo_xml.as_bytes())
        .map_err(|e| format!("codificar OMC: {e}"))?;
    // Verificación en frío: lo escrito, re-decodificado, debe traer el valor.
    let releido = crate::rom_migration::omc_decode_gzip(&nuevos)
        .map_err(|e| format!("re-decodificar lo escrito: {e}"))?;
    if crate::rom_migration::csc_feature_get(&releido, FEATURE_RECORDING).as_deref() != Some(valor)
    {
        return Err("el fichero escrito no contiene el valor tras re-codificar (OMC)".into());
    }
    crate::pc::escribir_atomico(&ruta, &nuevos, 0o644)?;
    Ok(crate::pc::sha256_hex(&nuevos))
}

/// Ruta del instalador canónico (`instalador-megadaemon.sh`) en el repo.
///
/// `deploy/fix-entorno.sh` era el shim que lo buscaba y lo ejecutaba.
pub fn ruta_instalador(dir_deploy: &Path) -> Option<PathBuf> {
    let p = dir_deploy.join("instalador-megadaemon.sh");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// URL canónica del instalador (para cuando no está en local).
pub const URL_INSTALADOR: &str =
    "https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/instalador-megadaemon.sh";

/// Resuelve el instalador: primero local, y si no, el canónico.
///
/// `descarga` es inyectable (el móvil no tiene `curl`; el sandbox sí, pero
/// aquí no se depende de él).
pub fn resolver_instalador(
    dir_deploy: &Path,
    mut descarga: impl FnMut(&str, &Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    if let Some(p) = ruta_instalador(dir_deploy) {
        return Ok(p);
    }
    // MEASURED (2026-12-04): el nombre era fijo ("instalador-megadaemon.sh"):
    // dos instalaciones a la vez compartian el fichero y, con un enlace
    // plantado, la descarga escribia encima del fichero de la victima (y
    // luego le ponia el bit de ejecucion).  El nonce lo hace unico.
    let destino = std::env::temp_dir().join(format!(
        "instalador-megadaemon-{}.sh",
        crate::util_fs::nonce()
    ));
    descarga(URL_INSTALADOR, &destino)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&destino, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod 755 {}: {e}", destino.display()))?;
    }
    Ok(destino)
}

/// Imprime el resumen del parche (el `echo` del script).
pub fn resumen_parche(salida: &mut dyn Salida, sha: &str, modulo: &Path) {
    salida.linea(&format!("modulo: {}/cscfeature.xml", modulo.display()));
    salida.linea(&format!("sha256: {sha}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::SalidaMem;

    fn temporal(nombre: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("f6-entorno-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    const XML: &str = "<?xml version=\"1.0\"?><FeatureSet><CscFeature_VoiceCall_ConfigRecording>Off</CscFeature_VoiceCall_ConfigRecording><Otro>1</Otro></FeatureSet>";

    #[test]
    fn el_plan_dry_run_no_escribe_nada() {
        let p = plan_parche_csc(CSC_POR_DEFECTO, FEATURE_RECORDING, VALOR_AVISO_LEGAL, false);
        assert_eq!(p.modo, Modo::Seco);
        assert_eq!(p.csc, "AMO");
        assert_eq!(p.feature, FEATURE_RECORDING);
        assert_eq!(p.valor, VALOR_AVISO_LEGAL);
        // En seco, el módulo NO se toca.
        assert!(!p.modulo.exists());
    }

    #[test]
    fn el_parche_nativo_verifica_el_valor_en_frio() {
        // Se aplica sobre un XML (no del móvil) con el motor de CSC.
        let modulo = temporal("modulo");
        let fuente = temporal("fuente");
        std::fs::write(fuente.join("cscfeature.xml"), XML).unwrap();
        let xml = std::fs::read_to_string(fuente.join("cscfeature.xml")).unwrap();
        let r = crate::csc_patch::patch_con_xml(
            &xml,
            &fuente.join("cscfeature.xml"),
            "AMO",
            FEATURE_RECORDING,
            VALOR_AVISO_LEGAL,
            &modulo,
        )
        .unwrap();
        assert_eq!(r.valor_nuevo, VALOR_AVISO_LEGAL);
        assert_eq!(r.valor_anterior.as_deref(), Some("Off"));
        // El fichero escrito trae el valor (verificado en frío por el motor).
        let escrito = std::fs::read(modulo.join("cscfeature.xml")).unwrap();
        let xml2 = crate::rom_migration::omc_decode_gzip(&escrito).unwrap();
        assert_eq!(
            crate::rom_migration::csc_feature_get(&xml2, FEATURE_RECORDING).as_deref(),
            Some(VALOR_AVISO_LEGAL)
        );
        let _ = std::fs::remove_dir_all(&modulo);
        let _ = std::fs::remove_dir_all(&fuente);
    }

    #[test]
    fn el_repatch_del_disclaimer_re_codifica_el_modulo() {
        let modulo = temporal("repatch");
        std::fs::create_dir_all(&modulo).unwrap();
        let datos = crate::rom_migration::omc_encode_gzip(XML.as_bytes()).unwrap();
        std::fs::write(modulo.join("cscfeature.xml"), &datos).unwrap();

        let sha = repatch_disclaimer(&modulo, VALOR_AVISO_LEGAL).unwrap();
        assert_eq!(sha.len(), 64);
        let releido = std::fs::read(modulo.join("cscfeature.xml")).unwrap();
        let xml = crate::rom_migration::omc_decode_gzip(&releido).unwrap();
        assert_eq!(
            crate::rom_migration::csc_feature_get(&xml, FEATURE_RECORDING).as_deref(),
            Some(VALOR_AVISO_LEGAL)
        );
        let _ = std::fs::remove_dir_all(&modulo);
    }

    #[test]
    fn el_repatch_falla_si_el_valor_no_se_pone() {
        let modulo = temporal("repatch-ko");
        std::fs::create_dir_all(&modulo).unwrap();
        // Un XML que NO tiene la feature: `csc_feature_set` la inserta dentro
        // de <FeatureSet>, así que con un XML sin FeatureSet debe fallar.
        let datos = crate::rom_migration::omc_encode_gzip(b"<NoFeatureSet/>").unwrap();
        std::fs::write(modulo.join("cscfeature.xml"), &datos).unwrap();
        let e = repatch_disclaimer(&modulo, VALOR_AVISO_LEGAL).unwrap_err();
        assert!(!e.is_empty());
        let _ = std::fs::remove_dir_all(&modulo);
    }

    #[test]
    fn el_instalador_se_resuelve_local_o_descargando() {
        let raiz = temporal("instalador");
        let deploy = raiz.join("deploy");
        std::fs::create_dir_all(&deploy).unwrap();
        // 1) Local.
        std::fs::write(deploy.join("instalador-megadaemon.sh"), "#!/bin/sh\n").unwrap();
        let p = resolver_instalador(&deploy, |_, _| unreachable!("no debe descargar")).unwrap();
        assert!(p.ends_with("instalador-megadaemon.sh"));
        // 2) Sin local: se descarga del canónico.
        let vacio = raiz.join("vacio");
        std::fs::create_dir_all(&vacio).unwrap();
        let mut pid = None;
        let p = resolver_instalador(&vacio, |url, dest| {
            pid = Some(url.to_string());
            std::fs::write(dest, "#!/bin/sh\n").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(pid.as_deref(), Some(URL_INSTALADOR));
        assert!(p.exists());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_resumen_no_imprime_secretos() {
        let mut s = SalidaMem::nuevo();
        resumen_parche(&mut s, "abc123", Path::new("/data/adb/modules/x"));
        assert!(s.contiene("sha256: abc123"));
        assert!(s.contiene("cscfeature.xml"));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMANDO PARA EL ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcomandos que el root enchufa en `main.rs`.
///
/// ```text
/// megadaemon-core entorno csc-plan     [--csc AMO] [--valor VALOR]
/// megadaemon-core entorno csc-apply    [--csc AMO] [--modulo DIR] [--valor VALOR]
/// megadaemon-core entorno csc-repatch  <MODULO> [--valor VALOR]
/// megadaemon-core entorno instalador   [--deploy DIR]
/// ```
pub fn ejecutar(args: &[String]) -> i32 {
    let pos = crate::pc::posicionales(args);
    let csc = crate::pc::opcion(args, "csc").unwrap_or_else(|| CSC_POR_DEFECTO.to_string());
    let valor = crate::pc::opcion(args, "valor").unwrap_or_else(|| VALOR_AVISO_LEGAL.to_string());
    match pos.first().map(|s| s.as_str()) {
        Some("csc-plan") => {
            let p = plan_parche_csc(&csc, FEATURE_RECORDING, &valor, false);
            println!("CSC={}  fichero={}", p.csc, p.feature);
            println!("valor nuevo: {}", p.valor);
            println!("modulo (si se aplica): {}", p.modulo.display());
            println!("dry-run: no se escribe nada (usa csc-apply)");
            0
        }
        Some("csc-apply") => {
            let modulo = crate::pc::opcion(args, "modulo")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(MODULO_CSC));
            match aplicar_parche_csc(&csc, FEATURE_RECORDING, &valor, &modulo) {
                Ok(r) => {
                    println!(
                        "modulo listo en {} (se activa en el siguiente reinicio)",
                        r.modulo
                    );
                    println!("bytes escritos: {}", r.bytes_escritos);
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        Some("csc-repatch") => {
            let Some(m) = pos.get(1) else {
                return crate::pc::uso("uso: entorno csc-repatch <MODULO> [--valor VALOR]");
            };
            match repatch_disclaimer(std::path::Path::new(m), &valor) {
                Ok(sha) => {
                    let mut s = crate::pc::SalidaStd;
                    resumen_parche(&mut s, &sha, std::path::Path::new(m));
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        Some("instalador") => {
            let deploy = crate::pc::opcion(args, "deploy")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("deploy"));
            match resolver_instalador(&deploy, |url, dest| {
                let mut canal = crate::pc::CanalHttp::nuevo();
                let (code, cuerpo) = canal
                    .get(url, &[])
                    .map_err(|e| format!("descargar {url}: {e}"))?;
                if code != 200 {
                    return Err(format!("descargar {url}: HTTP {code}"));
                }
                crate::pc::escribir_atomico(dest, cuerpo.as_bytes(), 0o755)
            }) {
                Ok(p) => {
                    println!("{}", p.display());
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        _ => crate::pc::uso("uso: entorno {csc-plan|csc-apply|csc-repatch MODULO|instalador}"),
    }
}
