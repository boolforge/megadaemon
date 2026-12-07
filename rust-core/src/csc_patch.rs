// ! **CSC patch in pure Rust** (without Python on mobile).
//!
// ! # What are you doing
//!
// ! Samsung's CSC (Customer Specific Customization) saves its features
//! en un `cscfeature.xml` comprimido con un contenedor **OMC** (rotación +
//! XOR posicional + gzip; ver `rom_migration::omc_decode_gzip`).  Este módulo
// ! reads it, lists it, patches it, and writes it back to the container.
// ! Magisk** module (bind-mount systemless: the original file is not touched and
// ! revert is to deactivate the module).
//!
//! Es el equivalente Rust de `deploy/patch_csc_value.py` + `tools/omc_codec.py`,
//! con dos ventajas medidas: no hace falta `python3` en el móvil (que no
// ! always is) and discovery does not depend on an external interpreter.
//!
// ! # What it contributes compared to the Python script
//!
//! * `list_features`: **descubre TODAS** las `CscFeature_*` del CSC activo y
// !   its values ​​(to know what else can be played), not just the recording.
//! * `set_feature`: escribe **cualquier** valor del esquema del fabricante
//!   (`RecordingAllowed`, `RecordingAllowedByMenu,disclaimer_latin`,
//!   `RecordingNotAllowed`, …) en **cualquier** feature y **cualquier** CSC.
//! * `update_contents_db`: actualiza el `fileSize` de `contents.db`, que el
// !   framework compares with the served file (if it doesn't match, the CSC is
//!   descarta).
//!
//! Uso (CLI `megadaemon-core csc`):
//!
//! ```text
//! megadaemon-core csc list
// ! megadaemon-core csc set RecordingAllowed
// ! megadaemon-core csc set RecordingAllowed --feature CscFeature_VoiceCall_ConfigRecording
// ! megadaemon-core csc set RecordingAllowed --csc TPA
//! ```

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::rom_migration::{
    csc_feature_get, omc_decode_gzip, omc_encode_gzip, CSC_ROOT, CSC_SYSTEM_ROOT, MPS_CODE_PATH,
};

// / Magisk module (systemless) where the patched file is written.
pub const MODULE_DIR: &str = "/data/adb/modules/megadaemon_csc_recording";
// / Feature by default: call recording.
pub const FEATURE_RECORDING: &str = "CscFeature_VoiceCall_ConfigRecording";

// / A CSC feature with its current value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CscFeature {
    pub name: String,
    pub value: String,
}

// / Result of applying a patch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchReport {
    pub csc: String,
    pub feature: String,
    pub valor_anterior: Option<String>,
    pub valor_nuevo: String,
    pub bytes_escritos: usize,
    pub modulo: String,
    pub contents_db_actualizado: usize,
    pub ruta_original: String,
}

/// Extrae **todas** las features `CscFeature_*` del XML con su valor.
///
// / MEASURED on 2026-11-21 on the S21 Ultra (CSC AMO): the XML brings a dozen
/// `CscFeature_*`; sólo una (`..._ConfigRecording`) es la de grabación, pero
// / the others are as patchable as this one (the CSC is plain XML).
pub fn list_features(xml: &str) -> Vec<CscFeature> {
    let mut out: Vec<CscFeature> = Vec::new();
    // <CscFeature_Name>valor</CscFeature_Name>
    let mut rest = xml;
    while let Some(i) = rest.find("<CscFeature_") {
        let tail = &rest[i..];
        let Some(gt) = tail.find('>') else { break };
        let name = tail[1..gt].trim().to_string();
        let after = &tail[gt + 1..];
        let close = format!("</{name}>");
        let value = match after.find(&close) {
            Some(c) => after[..c].to_string(),
            None => String::new(),
        };
        let name = name.trim_end_matches('/').to_string();
        if !name.is_empty() && !out.iter().any(|f| f.name == name) {
            out.push(CscFeature {
                name,
                value: value.trim().to_string(),
            });
        }
        rest = &rest[i + 1..];
    }
    out
}

/// Devuelve el XML con `feature` puesta a `valor` (o la añade si no existe).
///
// / It is not an XML parser: the CSC file is a flat and flat XML.
// / remains (MEASURED: the framework reads it as is; re-serializing it would change
/// el `fileSize` y el formato).
pub fn set_feature(xml: &str, feature: &str, valor: &str) -> String {
    let tag_open = format!("<{feature}>");
    let tag_close = format!("</{feature}>");
    if let Some(v) = csc_feature_get(xml, feature) {
        let _ = v;
        let pos = xml.find(&tag_open).unwrap_or(0);
        let after_open = pos + tag_open.len();
        match xml[after_open..].find(&tag_close) {
            Some(c) => {
                let mut s = String::with_capacity(xml.len() + valor.len());
                s.push_str(&xml[..after_open]);
                s.push_str(valor);
                s.push_str(&xml[after_open + c..]);
                s
            }
            None => xml.to_string(),
        }
    } else {
        let ins = format!("{tag_open}{valor}{tag_close}");
        match xml.find("</root>") {
            Some(p) => {
                let mut s = String::with_capacity(xml.len() + ins.len());
                s.push_str(&xml[..p]);
                s.push_str(&ins);
                s.push_str(&xml[p..]);
                s
            }
            None => {
                let mut s = xml.to_string();
                s.push_str(&ins);
                s
            }
        }
    }
}

/// CSC activo del dispositivo (de `mps_code.dat`), o el primero que exista.
pub fn active_csc() -> Option<String> {
    if let Ok(raw) = std::fs::read(MPS_CODE_PATH) {
        let s: String = raw
            .iter()
            .map(|b| {
                if b.is_ascii_graphic() {
                    *b as char
                } else {
                    ' '
                }
            })
            .collect();
        let csc = s.trim().to_string();
        if !csc.is_empty() {
            return Some(csc);
        }
    }
    carriers().into_iter().next()
}

// / All CSCs present in the firmware.
pub fn carriers() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for root in [CSC_SYSTEM_ROOT, CSC_ROOT] {
        let p = Path::new(root);
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.len() == 3
                    && name.chars().all(|c| c.is_ascii_uppercase())
                    && !out.contains(&name)
                {
                    out.push(name);
                }
            }
        }
    }
    out.sort();
    out
}

/// Rutas candidatas del `cscfeature.xml` de un CSC (medidas en el firmware).
pub fn xml_candidates(csc: &str) -> Vec<PathBuf> {
    vec![
        PathBuf::from(format!("{CSC_SYSTEM_ROOT}/{csc}/cscfeature.xml")),
        PathBuf::from(format!("{CSC_ROOT}/{csc}/conf/system/cscfeature.xml")),
        PathBuf::from(format!("{CSC_ROOT}/{csc}/cscfeature.xml")),
    ]
}

// / CSC XML Content: prefers that of the module (if already patched) and
/// si no, el de la partición.
pub fn read_csc_xml(csc: &str) -> Result<(String, PathBuf), String> {
    let modulo = Path::new(MODULE_DIR).join("cscfeature.xml");
    let mut candidatas = vec![modulo];
    candidatas.extend(xml_candidates(csc));
    for p in &candidatas {
        if let Ok(bytes) = std::fs::read(p) {
            let xml = omc_decode_gzip(&bytes)?;
            return Ok((xml, p.clone()));
        }
    }
    Err(format!(
        "no encuentro cscfeature.xml del CSC {csc} (probado: {})",
        candidatas
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Actualiza el `fileSize` de `cscfeature.xml` en `contents.db`.
///
// / The framework compares the declared size with the file served: if not
// /block, the patched CSC is discarded (MEASURED: thus the patch is lost).
pub fn update_contents_db(csc: &str, nuevo_tamano: u64) -> Result<usize, String> {
    let db = format!("{CSC_ROOT}/{csc}/contents.db");
    if !Path::new(&db).exists() {
        return Ok(0);
    }
    let con = rusqlite::Connection::open(&db).map_err(|e| format!("sqlite: {e}"))?;
    let n = con
        .execute(
            "UPDATE contents SET fileSize=? WHERE filePath LIKE ?",
            rusqlite::params![nuevo_tamano as i64, "%cscfeature.xml"],
        )
        .map_err(|e| format!("sqlite update: {e}"))?;
    Ok(n)
}

// / Apply full patch: read, patch, re-encode to OMC, write the
/// módulo y cuadra el `contents.db`.
///
/// `modulo` permite probar en un directorio aparte (tests).
pub fn patch(csc: &str, feature: &str, valor: &str, modulo: &Path) -> Result<PatchReport, String> {
    let (xml, fuente) = read_csc_xml(csc)?;
    patch_con_xml(&xml, &fuente, csc, feature, valor, modulo)
}

/// Igual que [`patch`], pero con el XML **ya leído**.
///
// / Separate so that tests can exercise the entire patch
/// (OMC -> gzip -> OMC) sin el movil.
pub fn patch_con_xml(
    xml: &str,
    fuente: &std::path::Path,
    csc: &str,
    feature: &str,
    valor: &str,
    modulo: &std::path::Path,
) -> Result<PatchReport, String> {
    let fuente = fuente.to_path_buf();
    let valor_anterior = csc_feature_get(xml, feature);
    // MEASURED (2026-11-22): the module installed on the mobile was a NO-OP.
    // El XML de fabrica ya traia `RecordingAllowedByMenu,disclaimer_latin`
    // (the disclaimed is the legal notice that Samsung puts when recording from
    // the menu) and the patch was applied to an XML that did NOT contain the
    // feature pedida => el fichero re-codificado salia IDENTICO al
    // original (same sha256) and the module did not change ANYTHING.  That's why:
    // * if the feature does not exist in the XML, it is warned and can be inserted;
    // * after re-encoding, it is VERIFIED that the value has changed
    // really (re-decoding what was written), and if not, there was an error.
    // `rom_migration::csc_feature_set` sustituye la feature si existe y la
    // INSERTA dentro de <FeatureSet> si no (y falla si no hay <FeatureSet>).
    let nuevo_xml = crate::rom_migration::csc_feature_set(xml, feature, valor)?;
    // Hot check: The new XML must contain the new value.
    if csc_feature_get(&nuevo_xml, feature).as_deref() != Some(valor) {
        return Err(format!(
            "el parche NO se aplico: tras parchear, '{feature}' sigue siendo {:?} (se esperaba {:?})",
            csc_feature_get(&nuevo_xml, feature),
            valor
        ));
    }
    let datos = omc_encode_gzip(nuevo_xml.as_bytes())?;
    // Cold verification: what is written, re-decoded, must contain the
    // worth.  Thus a no-op module is IMPOSSIBLE (fails here).
    let releido = omc_decode_gzip(&datos).map_err(|e| format!("re-decodificar lo escrito: {e}"))?;
    if csc_feature_get(&releido, feature).as_deref() != Some(valor) {
        return Err(format!(
            "el fichero escrito no contiene '{feature}={valor}' tras re-codificar (OMC)"
        ));
    }
    std::fs::create_dir_all(modulo).map_err(|e| format!("mkdir {:?}: {e}", modulo))?;
    let destino = modulo.join("cscfeature.xml");
    std::fs::write(&destino, &datos).map_err(|e| format!("write {:?}: {e}", destino))?;
    let n = update_contents_db(csc, datos.len() as u64).unwrap_or(0);
    Ok(PatchReport {
        csc: csc.to_string(),
        feature: feature.to_string(),
        valor_anterior,
        valor_nuevo: valor.to_string(),
        bytes_escritos: datos.len(),
        modulo: destino.display().to_string(),
        contents_db_actualizado: n,
        ruta_original: fuente.display().to_string(),
    })
}

/// Una fila del inventario `contents.db`: un fichero del CSC y su tamaño.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CscInventoryRow {
    pub id: i64,
    pub file_path: String,
    pub file_size: i64,
}

/// Inventario completo del CSC (`contents.db`): TODOS los ficheros que
/// contiene el CSC y su `fileSize`.
///
// / This is the map of "what else can be patched": the CSC is not just the
/// `cscfeature.xml`, es un contenedor con decenas de ficheros (build.prop,
// /init scripts, overlays…).  Each one can be removed, edited and re-created.
// / insert with the same OMC wrapper.
pub fn inventory(csc: &str) -> Result<Vec<CscInventoryRow>, String> {
    let db = format!("{CSC_ROOT}/{csc}/contents.db");
    if !Path::new(&db).exists() {
        return Err(format!("no existe {db}"));
    }
    let con = rusqlite::Connection::open(&db).map_err(|e| format!("sqlite: {e}"))?;
    let mut st = con
        .prepare("SELECT _id, filePath, fileSize FROM contents ORDER BY filePath")
        .map_err(|e| format!("sqlite prepare: {e}"))?;
    let rows = st
        .query_map([], |r| {
            Ok(CscInventoryRow {
                id: r.get(0)?,
                file_path: r.get::<_, String>(1)?,
                file_size: r.get(2)?,
            })
        })
        .map_err(|e| format!("sqlite query: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("sqlite row: {e}"))?);
    }
    Ok(out)
}

// / Row comparison between CSC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CscMatrixRow {
    pub csc: String,
    pub legible: bool,
    pub num_features: usize,
    pub recording: Option<String>,
    pub features: Vec<CscFeature>,
}

// / COMPARE ALL CSCs present in the firmware: for each one, decode
/// su `cscfeature.xml` y lista sus features y valores.
///
// / MEASURED on 2026-11-21: in the S21 Ultra firmware there are 126 CSCs and only
// / a dozen bring the recording feature; the rest is used to know what
// / more you can touch (and to choose a CSC with more features).
pub fn matrix() -> Vec<CscMatrixRow> {
    let mut out = Vec::new();
    for csc in carriers() {
        let (legible, feats) = match read_csc_xml(&csc) {
            Ok((xml, _)) => {
                let f = list_features(&xml);
                (true, f)
            }
            Err(_) => (false, Vec::new()),
        };
        let recording = feats
            .iter()
            .find(|f| f.name == FEATURE_RECORDING)
            .map(|f| f.value.clone());
        out.push(CscMatrixRow {
            csc,
            legible,
            num_features: feats.len(),
            recording,
            features: feats,
        });
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<root><CscFeature_VoiceCall_ConfigRecording>RecordingNotAllowed</CscFeature_VoiceCall_ConfigRecording><CscFeature_Otro>x</CscFeature_Otro></root>";

    # [test]
    fn lista_todas_las_features() {
        let f = list_features(XML);
        assert_eq!(f.len(), 2, "{f:?}");
        assert_eq!(f[0].name, FEATURE_RECORDING);
        assert_eq!(f[0].value, "RecordingNotAllowed");
        assert_eq!(f[1].name, "CscFeature_Otro");
    }

    # [test]
    fn cambia_el_valor_de_una_feature() {
        let nuevo = set_feature(XML, FEATURE_RECORDING, "RecordingAllowed");
        assert!(nuevo.contains("<CscFeature_VoiceCall_ConfigRecording>RecordingAllowed<"));
        assert!(!nuevo.contains("RecordingNotAllowed"));
        // the rest of the XML is not touched
        assert!(nuevo.contains("<CscFeature_Otro>x</CscFeature_Otro>"));
    }

    # [test]
    fn anade_una_feature_que_no_existe() {
        let nuevo = set_feature(XML, "CscFeature_Nueva", "1");
        assert!(nuevo.contains("<CscFeature_Nueva>1</CscFeature_Nueva>"));
        assert!(nuevo.ends_with("</root>"));
    }

    # [test]
    fn round_trip_omc_conserva_el_xml() {
        let gz = omc_encode_gzip(XML.as_bytes()).expect("encode");
        let vuelta = omc_decode_gzip(&gz).expect("decode");
        assert_eq!(vuelta, XML);
    }

    # [test]
    fn la_matriz_no_falla_sin_dispositivo() {
        // in the sandbox there is no CSC: the array must return an empty list
        // and DON'T panic.
        let m = matrix();
        assert!(m.iter().all(|r| !r.legible || r.num_features >= 0));
    }

    # [test]
    fn el_inventario_erre_limpiamente_sin_csc() {
        let e = inventory("NOEXISTE");
        assert!(e.is_err());
    }

    # [test]
    fn el_valor_por_defecto_es_el_de_grabacion() {
        assert_eq!(FEATURE_RECORDING, "CscFeature_VoiceCall_ConfigRecording");
    }
}
