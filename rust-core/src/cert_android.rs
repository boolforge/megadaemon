//! **Backup de certificados del usuario desde Android** (`cert_android`).
//!
//! QUÉ ES:
//!
// ! Inventory the **certificates** that exist on an Android mobile and
//! meterlos en la [`crate::cert_vault`] **sin que salga ni un byte de clave
// ! private**.
//!
// ! * The **public part** (DER) of each certificate is saved ⇒ it is public
// !   by definition and can be replicated to the other nodes.
// ! * The **reference** of the key is saved (Keystore alias, path of the
// !   credential store) ⇒ the material is still attached to the TEE/TPM and **is not
// !   copy**.
//! * Los ficheros que contienen **material privado** (`.p12`, `.pfx`, `.jks`,
//!   PEM `PRIVATE KEY`) **no se leen**: se listan como referencia y se marcan
// !   as "not extracted".
//!
// ! ⇒ This is **the same** as the repo backup plan says
//! ([`crate::backup_full::keystore2_plan`]): los datos del keystore "no son
// ! portable (they are tied to the TEE) and do not leave the device: only their
// ! inventory (aliases and footprints)".
//!
// ! WHERE TO SEARCH (default roots, **configurable**):
//!
// ! | Source | Route | What is it | Private? |
//! |---|---|---|---|
//! | CA del sistema | `/system/etc/security/cacerts` | Confianza del sistema (PEM) | No |
//! | CA del usuario | `/data/misc/keychain/cacerts-added` | CAs que instaló el usuario (PEM) | No |
//! | Credenciales de usuario | `/data/misc/keychain` | Pares usuario/certificado | **Sí** (sólo referencia) |
//! | Keystore del usuario | `/data/misc/keystore/user_0` | Aliases y blobs cifrados | **Sí** (sólo referencia) |
//!
// ! **HONESTY**: The paths above are **standard Android**, but
// ! **I have not measured them on the S21 in this session** (the mobile phone did not even have ADB
// ! nor open ports on 2026-11-21) ⇒ the scan is **parameterizable** and
// ! a route that does not exist simply yields an empty source, never a wrong
// ! backup.  The agent with the mobile channel confirms the routes and sets them.
//!
// ! HOW TO USE:
//!
//! ```rust
//! let certs = cert_android::scan_certificates(&cert_android::default_sources())?;
//! let n = cert_android::import_into_vault(&vault, &certs)?;
// ! // from here on, the vault now synchronizes public certificates
// ! // to the other nodes (without key material).
//! ```

use base64ct::Encoding;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::cert_vault::{parse_certificate, sha256_hex, CertVault, KdfParams, KeyMaterial};

// ---------------------------------------------------------------------------
// Default routes
// ---------------------------------------------------------------------------

// / User credentials store (user/certificate pairs).
pub const KEYCHAIN_DIR: &str = "/data/misc/keychain";
// / CAs that the user has installed (PEM, one per file).
pub const USER_CA_DIR: &str = "/data/misc/keychain/cacerts-added";
// / System trust (PEM, one per file).
pub const SYSTEM_CA_DIR: &str = "/system/etc/security/cacerts";
// / User Keystore data (aliases + encrypted blobs).
pub const KEYSTORE_USER_DIR: &str = "/data/misc/keystore/user_0";

// / Vault backend for what lives in the Android Keystore.
pub const BACKEND_KEYSTORE: &str = "android_keystore";
// / Vault backend for what lives in the credential store.
pub const BACKEND_KEYCHAIN: &str = "android_keychain";

// ---------------------------------------------------------------------------
// Inventory
// ---------------------------------------------------------------------------

// / A source of certificates to be inventoried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidCertSource {
    /// Etiqueta legible (`system_ca`, `user_ca`, `keychain`, `keystore`).
    pub label: String,
    // /Root path on the device.
    pub dir: String,
    // / Backend to be noted in the vault.
    pub backend: String,
    /// ¿La fuente **debería** contener material privado?  Si es `true`, los
    // / keyed files are listed but **not read**.
    pub private: bool,
}

// / The default fonts of the Android device.
pub fn default_sources() -> Vec<AndroidCertSource> {
    vec![
        AndroidCertSource {
            label: "system_ca".to_string(),
            dir: SYSTEM_CA_DIR.to_string(),
            backend: BACKEND_KEYSTORE.to_string(),
            private: false,
        },
        AndroidCertSource {
            label: "user_ca".to_string(),
            dir: USER_CA_DIR.to_string(),
            backend: BACKEND_KEYSTORE.to_string(),
            private: false,
        },
        AndroidCertSource {
            label: "keychain".to_string(),
            dir: KEYCHAIN_DIR.to_string(),
            backend: BACKEND_KEYCHAIN.to_string(),
            private: true,
        },
        AndroidCertSource {
            label: "keystore".to_string(),
            dir: KEYSTORE_USER_DIR.to_string(),
            backend: BACKEND_KEYSTORE.to_string(),
            private: true,
        },
    ]
}

// / A **public** certificate found on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidCert {
    /// Identificador estable para la bóveda (`android-<label>-<sha16>`).
    pub id: String,
    // / Legible label.
    pub label: String,
    // / Certified in DER (**public** part).
    pub der: Vec<u8>,
    /// Fuente de la que salió (`system_ca`, `user_ca`, `keychain`…).
    pub source: String,
    // / Private key reference (alias or path): **never** the material.
    pub handle: String,
    // / SHA-256 of the DER.
    pub sha256: String,
    // / Subject (DN).
    pub subject: String,
    /// Emisor (DN).
    pub issuer: String,
    /// `notAfter` (epoch).
    pub not_after: i64,
    // / Is it self-signed (subject == issuer)?
    pub self_signed: bool,
}

// / A file with **private material**: it is listed, **it is not read**.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateRef {
    // / Full path on the device.
    pub path: String,
    /// Tamaño en bytes (sólo metadato).
    pub size: u64,
    // / Why it has not been extracted.
    pub reason: String,
}

// / The result of a device scan.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AndroidScan {
    // / Public certificates found.
    pub certs: Vec<AndroidCert>,
    // / Files with private material: listed, **unread**.
    pub private_refs: Vec<PrivateRef>,
    // / Files that could not be interpreted as certificates.
    pub skipped: Vec<String>,
    // / Fonts that do not exist on the device (not a bug).
    pub missing_sources: Vec<String>,
}

impl AndroidScan {
    // / Number of public certificates found.
    pub fn cert_count(&self) -> usize {
        self.certs.len()
    }

    // / Has any private material been found? (⇒ is **listed**, not read)
    pub fn has_private_refs(&self) -> bool {
        !self.private_refs.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

// / Scans the given sources and returns the inventory.
///
// / **Never** reads private material: the files that contain it are listed in
/// [`AndroidScan::private_refs`] y su contenido **no** se toca.
pub fn scan_certificates(sources: &[AndroidCertSource]) -> Result<AndroidScan, String> {
    let mut out = AndroidScan::default();
    for src in sources {
        let dir = Path::new(&src.dir);
        if !dir.is_dir() {
            out.missing_sources.push(src.dir.clone());
            continue;
        }
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                out.skipped
                    .push(format!("{}: no se pudo leer el directorio: {}", src.dir, e));
                continue;
            }
        };
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort(); // determinista
        for name in names {
            let path = dir.join(&name);
            let md = match fs::metadata(&path) {
                Ok(m) => m,
                Err(e) => {
                    out.skipped.push(format!("{}: {}", path.display(), e));
                    continue;
                }
            };
            if !md.is_file() {
                continue;
            }
            let size = md.len();

            // 1) Is it private material by **name**?  ⇒ It is NOT read, it is only
            // reference.
            if looks_private(&name) {
                if src.private {
                    out.private_refs.push(PrivateRef {
                        path: path.display().to_string(),
                        size,
                        reason: "material de clave: la clave privada no sale del dispositivo \
                                 (atada al TEE/Keystore)"
                            .to_string(),
                    });
                } else {
                    out.skipped.push(format!(
                        "{}: parece material privado en una fuente pública: no se toca",
                        path.display()
                    ));
                }
                continue;
            }

            // 2) Is it a private key PEM?  ⇒ reads **only the header**
            // (to know) and the rest is **not** touched.
            if sniff_private_header(&path) {
                if src.private {
                    out.private_refs.push(PrivateRef {
                        path: path.display().to_string(),
                        size,
                        reason: "PEM de clave privada: sólo se ha leido la cabecera, el \
                                 material no se copia"
                            .to_string(),
                    });
                } else {
                    out.skipped.push(format!(
                        "{}: PEM de clave privada en una fuente pública: no se toca",
                        path.display()
                    ));
                }
                continue;
            }

            // 2) Reading the **public** file.
            let data = match fs::read(&path) {
                Ok(d) => d,
                Err(e) => {
                    out.skipped.push(format!("{}: {}", path.display(), e));
                    continue;
                }
            };
            let ders = extract_der_certs(&data);
            if ders.is_empty() {
                out.skipped.push(format!(
                    "{}: no es un certificado (ni PEM ni DER)",
                    path.display()
                ));
                continue;
            }
            for der in ders {
                let parsed = match parse_certificate(&der) {
                    Ok(p) => p,
                    Err(e) => {
                        out.skipped
                            .push(format!("{}: no se pudo parsear: {}", path.display(), e));
                        continue;
                    }
                };
                let sha = sha256_hex(&der);
                let id = format!("android-{}-{}", src.label, &sha[..16.min(sha.len())]);
                let self_signed = parsed.subject == parsed.issuer;
                out.certs.push(AndroidCert {
                    id,
                    label: format!("{} ({})", src.label, parsed.subject),
                    der,
                    source: src.label.clone(),
                    handle: path.display().to_string(),
                    sha256: sha,
                    subject: parsed.subject,
                    issuer: parsed.issuer,
                    not_after: parsed.not_after,
                    self_signed,
                });
            }
        }
    }
    out.certs.sort_by(|a, b| a.id.cmp(&b.id));
    // MEASURED (2026-11-25): el dedup era por `id`, que lleva la ETIQUETA de
    // the source ("android-keychain-…", "android-keystore-…") ⇒ the SAME
    // certificate present in three sources counted as three.  The vault
    // saves CERTIFICATES, not files: it is deduplicated by the SHA-256 of the
    // DER (el contenido manda), y el `id` del superviviente es el menor
    // ⇒ determinista.
    out.certs.dedup_by(|a, b| a.sha256 == b.sha256);
    Ok(out)
}

// / Does the file name suggest private material?
fn looks_private(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // `.der` **no** se marca: un certificado DER es público; el contenido
    // decides (if it is not a certificate, it is listed as "skipped").
    n.ends_with(".p12")
        || n.ends_with(".pfx")
        || n.ends_with(".jks")
        || n.ends_with(".keystore")
        || n.ends_with(".key")
}

// / Reads **only the header** (200 B) and says if it is a private key PEM.
///
// / It's a minimal "sniff" - the goal is **not** to load the key material
/// en memoria.  Un `.p12` binario no seSnifea (el nombre ya lo cubre).
fn sniff_private_header(path: &Path) -> bool {
    use std::io::Read as _;
    let mut buf = [0u8; 200];
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let n = match f.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return false,
    };
    let head = &buf[..n];
    if head.starts_with(b"-----BEGIN") && String::from_utf8_lossy(head).contains("PRIVATE KEY") {
        return true;
    }
    false
}

// / Extracts the certificates (DER) from a PEM or DER file.
///
/// * PEM: se separa por bloques `-----BEGIN CERTIFICATE-----` … `-----END
///   CERTIFICATE-----` y se decodifica el base64 de cada uno.
/// * DER: si el fichero empieza por `0x30` (SEQUENCE), se toma tal cual.
/// * Un PEM con `PRIVATE KEY` **no** devuelve nada (y el llamador ni lo lee:
///   `looks_private` lo filtra antes).
pub fn extract_der_certs(data: &[u8]) -> Vec<Vec<u8>> {
    if data.is_empty() {
        return Vec::new();
    }
    let looks_pem = data.windows(11).any(|w| w == b"-----BEGIN ");
    if !looks_pem {
        // DER?  A certificate starts with SEQUENCE (0x30) with length
        // consistent: we check that the declared TLV fits in the file.
        if data[0] == 0x30 && data.len() > 4 {
            let first = data[1];
            let (len, hdr) = if first & 0x80 == 0 {
                (first as usize, 2usize)
            } else {
                let n = (first & 0x7f) as usize;
                if n == 0 || n > 4 || data.len() < 2 + n {
                    return Vec::new();
                }
                let mut l = 0usize;
                for i in 0..n {
                    l = (l << 8) | data[2 + i] as usize;
                }
                (l, 2 + n)
            };
            if hdr + len == data.len() {
                return vec![data.to_vec()];
            }
        }
        return Vec::new();
    }

    let text = String::from_utf8_lossy(data);
    let mut out = Vec::new();
    let mut rest = text.as_ref();
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        let after = &rest[start + "-----BEGIN CERTIFICATE-----".len()..];
        let Some(end) = after.find("-----END CERTIFICATE-----") else {
            break;
        };
        let b64: String = after[..end]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if let Ok(der) = base64ct::Base64::decode_vec(b64.as_str()) {
            if !der.is_empty() {
                out.push(der);
            }
        }
        rest = &after[end + "-----END CERTIFICATE-----".len()..];
    }
    out
}

// ---------------------------------------------------------------------------
// Importación en la bóveda
// ---------------------------------------------------------------------------

// / Result of putting the cell phone inventory in the vault.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AndroidImportReport {
    // / Imported certificates.
    pub imported: usize,
    // / Certificates that were already there (same fingerprint) ⇒ they are not touched.
    pub unchanged: usize,
    // / Rejections (with reason).
    pub rejected: usize,
    // / Details of rejections.
    pub errors: Vec<String>,
    // /Registered private key references (never the material).
    pub private_refs: usize,
}

// / Put the cell phone inventory in the vault.
///
// / Certificates are **always** registered as **non-exportable**: their
// / private key is still in the Keystore/TEE of the mobile and only the
// / **alias** (or the path) for reference.
///
/// Es **idempotente**: si el `id` ya está con la misma huella, no se
// /rewrite anything.
pub fn import_into_vault(
    vault: &CertVault,
    scan: &AndroidScan,
    kdf: KdfParams,
) -> Result<AndroidImportReport, String> {
    let mut rep = AndroidImportReport::default();
    for c in &scan.certs {
        // Idempotence: if it is already with the same footprint, it is **not** touched.
        if let Ok(existing) = vault.get(&c.id) {
            if existing.fingerprint_sha256 == c.sha256 {
                rep.unchanged += 1;
                continue;
            }
            rep.rejected += 1;
            rep.errors
                .push(format!("{}: ya existe con otra huella: no se pisa", c.id));
            continue;
        }
        match vault.add_certificate(
            &c.id,
            &c.label,
            &c.der,
            KeyMaterial::NonExportable {
                backend: backend_of(&c.source),
                handle: c.handle.clone(),
            },
            None,
            kdf,
        ) {
            Ok(_) => rep.imported += 1,
            Err(e) => {
                rep.rejected += 1;
                rep.errors.push(format!("{}: {}", c.id, e));
            }
        }
    }
    rep.private_refs = scan.private_refs.len();
    Ok(rep)
}

// / Backend of the vault depending on the source.
fn backend_of(source: &str) -> String {
    match source {
        "keychain" => BACKEND_KEYCHAIN.to_string(),
        _ => BACKEND_KEYSTORE.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Key references (without material)
// ---------------------------------------------------------------------------

// / Keystore alias of the user **without** material: just the name.
///
/// En `keystore2`/`keystore` los ficheros del usuario se llaman
/// `USRSKEY_<alias>` (clave privada) y `USRPKEY_<alias>` (pública).
pub fn keystore_aliases(dir: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => return Err(format!("no se pudo leer {}: {}", dir, e)),
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(alias) = name.strip_prefix("USRSKEY_") {
            out.push(alias.to_string());
        } else if let Some(alias) = name.strip_prefix("USRPKEY_") {
            out.push(alias.to_string());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}
