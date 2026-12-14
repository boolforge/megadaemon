//! Swift Backup Container Format **`v1:::`** (measured 2026-11-21).
//!
//! # What it is
//!
//! Swift Backup (`org.swiftapps.swiftbackup`) saves each piece of a backup
//! as a text file with this form:
//!
//! ```text
//! v1:::<base64 block 1>:::<base64 block 2>
//! ```
//!
//! Measured on mobile (account `fcf724b2ae9147c8`), in
//! `apps/cloud/com.samsung.android.mtp/20261119-063712-BY/`:
//!
//! | File | Bytes | Content |
//! |---|---|---|
//! | `com.samsung.android.mtp.xml`  | 374 | MTP backup metadata |
//! | `com.samsung.android.mtp.extra`| 788 | MTP backup data |
//!
//! # What is known (measured, not assumed)
//!
//! * The text prefix is exactly `v1:::` (two blocks separated by
//!   `:::`).
//! * Blocks are in **standard base64** with line breaks (76
//!   characters), like Java's `MimeEncoder`/`Base64.encodeToString`.
//! * **Both blocks start with the same two bytes: `01 02`.**
//!   ⇒ there is a common 2-byte binary header before the content.
//! * From there, the bytes are **high entropy** (encrypted or
//!   compressed): they are not text or XML.
//! * The `base64` does **not** start with `SBA1`: this container is
//!   **distinct** from the `.dat`/`SBA1` export format already
//!   documented in `swift_archive.rs`.
//!
//! # What is NOT known (and not invented)
//!
//! * What `01 02` means exactly (version + type, or flags).
//! * What encryption is used (not even if there is one: it could just be compression).
//! * How `01 02` is related to the `SBA1` of the export.
//!
//! That's why this module **does not decrypt anything**: it **parses, separates, measures, and
//! reports**. When the complete file (or the APK) is brought in, we can
//! close the format with evidence.
//!
//! # Usage
//!
//! ```no_run
//! let v = swift_v1::parse_bytes(b"v1:::AAAA\n:::\nBBBB").unwrap();
//! assert_eq!(v.bloques.len(), 2);
//! assert!(v.bloques[0].empieza_con_0102());
//! ```

use serde_json::{json, Value};

/// Text prefix of the container.
pub const PREFIJO: &str = "v1:::";

/// Separator between blocks.
pub const SEPARADOR: &str = ":::";

/// Bytes preceding the content in each block (measured: `01 02`).
pub const CABECERA_COMUN: [u8; 2] = [0x01, 0x02];

/// A binary block inside the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bloque {
    /// Position (0 = first).
    pub indice: usize,
    /// Decoded bytes.
    pub datos: Vec<u8>,
}

impl Bloque {
    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.datos.len()
    }

    /// Is it empty?
    pub fn is_empty(&self) -> bool {
        self.datos.is_empty()
    }

    /// Does it start with the common header `01 02`?
    pub fn empieza_con_0102(&self) -> bool {
        self.datos.len() >= 2
            && self.datos[0] == CABECERA_COMUN[0]
            && self.datos[1] == CABECERA_COMUN[1]
    }

    /// Header bytes as is (the first 2, or whatever).
    pub fn cabecera(&self) -> Vec<u8> {
        self.datos.iter().take(2).copied().collect()
    }

    /// Content without the header.
    pub fn cuerpo(&self) -> &[u8] {
        if self.datos.len() > 2 {
            &self.datos[2..]
        } else {
            &[]
        }
    }

    /// Shannon entropy (bits per byte, maximum 8).
    ///
    /// Used to distinguish "encrypted/compressed" (≈8) from "text/structure"
    /// (much less) **without guessing the algorithm**.
    pub fn entropia(&self) -> f64 {
        entropia(&self.datos)
    }

    /// Does the body look like printable plain text?
    pub fn parece_texto(&self) -> bool {
        let c = self.cuerpo();
        if c.is_empty() {
            return false;
        }
        let imprimibles = c
            .iter()
            .filter(|b| b.is_ascii_graphic() || **b == b'\n' || **b == b'\r' || **b == b'\t')
            .count();
        imprimibles * 100 / c.len() >= 90
    }
}

/// Shannon entropy in bits per byte.
pub fn entropia(datos: &[u8]) -> f64 {
    if datos.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for b in datos {
        counts[*b as usize] += 1;
    }
    let n = datos.len() as f64;
    let mut h = 0.0f64;
    for c in counts.iter() {
        if *c > 0 {
            let p = *c as f64 / n;
            h -= p * p.log2();
        }
    }
    h
}

/// Parsed `v1:::` container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contenedor {
    /// Decoded blocks.
    pub bloques: Vec<Bloque>,
    /// Length of the original text.
    pub longitud_texto: usize,
}

impl Contenedor {
    /// Do all blocks start with `01 02`?
    pub fn cabecera_consistente(&self) -> bool {
        !self.bloques.is_empty() && self.bloques.iter().all(|b| b.empieza_con_0102())
    }

    /// JSON report (for documenting and comparing versions).
    pub fn informe(&self) -> Value {
        json!({
            "formato": "v1:::",
            "longitud_texto": self.longitud_texto,
            "bloques": self.bloques.len(),
            "cabecera_consistente": self.cabecera_consistente(),
            "detalle": self.bloques.iter().map(|b| json!({
                "indice": b.indice,
                "bytes": b.len(),
                "cabecera": b.cabecera().iter().map(|x| format!("{x:02x}")).collect::<Vec<String>>(),
                "entropia_bits_por_byte": (b.entropia() * 100.0).round() / 100.0,
                "parece_texto": b.parece_texto(),
            })).collect::<Vec<Value>>(),
        })
    }
}

/// Error while parsing the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Does not start with `v1:::`.
    PrefijoInvalido,
    /// invalid base64.
    Base64Invalido(String),
    /// Fewer than two blocks.
    BloquesInsuficientes,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::PrefijoInvalido => write!(f, "el fichero no empieza por 'v1:::'"),
            Error::Base64Invalido(e) => write!(f, "invalid base64: {e}"),
            Error::BloquesInsuficientes => write!(f, "hacen falta al menos dos bloques"),
        }
    }
}

/// Parses the container text.
///
/// Accepts line breaks inside base64 (inserted by Java's `Base64.encodeToString`
/// with standard `BASE64`, which wraps at 76 characters).
pub fn parse_texto(texto: &str) -> Result<Contenedor, Error> {
    let t = texto.trim();
    if !t.starts_with(PREFIJO) {
        return Err(Error::PrefijoInvalido);
    }
    let resto = &t[PREFIJO.len()..];
    let partes: Vec<&str> = resto.split(SEPARADOR).collect();
    if partes.len() < 2 {
        return Err(Error::BloquesInsuficientes);
    }
    let mut bloques = Vec::new();
    for (i, p) in partes.iter().enumerate() {
        let limpio: String = p.chars().filter(|c| !c.is_whitespace()).collect();
        if limpio.is_empty() {
            continue;
        }
        let datos = base64_decode(&limpio).map_err(Error::Base64Invalido)?;
        bloques.push(Bloque { indice: i, datos });
    }
    if bloques.len() < 2 {
        return Err(Error::BloquesInsuficientes);
    }
    Ok(Contenedor {
        bloques,
        longitud_texto: t.len(),
    })
}

/// Parses from bytes.
pub fn parse_bytes(datos: &[u8]) -> Result<Contenedor, Error> {
    let texto = String::from_utf8_lossy(datos);
    parse_texto(&texto)
}

/// Standard Base64 (with `+` and `/`), optional `=` padding.
fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    const TABLA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut rev = [255u8; 256];
    for (i, c) in TABLA.iter().enumerate() {
        rev[*c as usize] = i as u8;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        // Java's base64 inserts line breaks: ignore them.
        if c.is_ascii_whitespace() {
            continue;
        }
        let v = rev[c as usize];
        if v == 255 {
            return Err(format!("caracter invalido {:?}", c as char));
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// Standard Base64 with padding (for writing).
pub fn base64_encode(datos: &[u8]) -> String {
    const TABLA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for (i, trio) in datos.chunks(3).enumerate() {
        let b0 = trio[0] as u32;
        let b1 = *trio.get(1).unwrap_or(&0) as u32;
        let b2 = *trio.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLA[(n >> 18) as usize & 63] as char);
        out.push(TABLA[(n >> 12) as usize & 63] as char);
        out.push(if trio.len() > 1 {
            TABLA[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if trio.len() > 2 {
            TABLA[n as usize & 63] as char
        } else {
            '='
        });
        // Line breaks every 76 characters (like `Base64.encodeToString`).
        if (i + 1) % 19 == 0 && i + 1 < datos.len().div_ceil(3) {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REAL sample measured on mobile (20261119-063712-BY, .xml).
    const MUESTRA_XML: &str = "v1:::AQL7810KHg6TWid2NqFGI88/CP6v5Wn//iaXz4cFqqotFMciY+5hedNMz+WHjDjmNdh1PC2Q0fUJ\niw==\n:::AQKE+kIheaARMujL8+C/pPbwvnJqlqfObqorVjW1oB5SGu/4g7+AA8IJqD62zWxI8gfgb3M/jQ0a\nFjljmMzWFo0PZJIVPZRMu6hHq9tmpIKENST1N+BONuGs6uMQPOrgtHv/qy+Pvci7vvDwLBckDivi\nIGrc8AYAVoO9IcCt44VjZMXU67UqR4BmF3ajNqvIzJic1f9qZkP9G6nc\n";

    #[test]
    fn la_muestra_real_se_parsea() {
        let c = parse_texto(MUESTRA_XML).expect("debe parsear");
        assert_eq!(c.bloques.len(), 2, "dos bloques");
        assert_eq!(c.bloques[0].len(), 58);
        assert_eq!(c.bloques[1].len(), 156);
    }

    #[test]
    fn los_dos_bloques_empiezan_por_0102() {
        let c = parse_texto(MUESTRA_XML).unwrap();
        assert!(c.bloques[0].empieza_con_0102(), "bloque 0");
        assert!(c.bloques[1].empieza_con_0102(), "bloque 1");
        assert!(c.cabecera_consistente());
    }

    #[test]
    fn el_cuerpo_es_de_alta_entropia() {
        // NOTE: the maximum entropy of a sample of n bytes is log2(n). With
        // 58 bytes the ceiling is 5.86 bits/byte: requiring >7 would be impossible.
        // What is checked is that the body is close to the ceiling, that is:
        // uniform distribution, not text or structure.
        let c = parse_texto(MUESTRA_XML).unwrap();
        for b in &c.bloques {
            let techo = (b.len() as f64).log2();
            assert!(
                b.entropia() > techo * 0.9,
                "bloque {}: entropia {} de un techo de {techo}",
                b.indice,
                b.entropia()
            );
            assert!(!b.parece_texto(), "bloque {} no es texto", b.indice);
        }
    }

    #[test]
    fn el_prefijo_invalido_falla() {
        assert_eq!(parse_texto("hola"), Err(Error::PrefijoInvalido));
        assert_eq!(parse_texto("v2:::AAA:::BBB"), Err(Error::PrefijoInvalido));
    }

    #[test]
    fn un_solo_bloque_no_suficiente() {
        assert_eq!(parse_texto("v1:::AAAA"), Err(Error::BloquesInsuficientes));
    }

    #[test]
    fn el_base64_invalido_falla() {
        assert!(matches!(
            parse_texto("v1:::!!!!:::AAAA"),
            Err(Error::Base64Invalido(_))
        ));
    }

    #[test]
    fn base64_ida_y_vuelta() {
        for datos in [
            vec![],
            vec![0u8],
            vec![0u8, 1],
            vec![0u8, 1, 2],
            (0..=255u8).collect::<Vec<u8>>(),
            b"hola mundo".to_vec(),
        ] {
            let s = base64_encode(&datos);
            assert_eq!(base64_decode(&s).unwrap(), datos, "ida y vuelta");
        }
    }

    #[test]
    fn el_base64_de_java_usa_saltos_de_76() {
        // 57 bytes -> 76 characters -> one line break.
        let datos = vec![0xABu8; 57];
        let s = base64_encode(&datos);
        let primera = s.lines().next().unwrap();
        assert_eq!(primera.len(), 76);
    }

    #[test]
    fn el_informe_es_json_valido() {
        let c = parse_texto(MUESTRA_XML).unwrap();
        let j = c.informe();
        assert_eq!(j["formato"], json!("v1:::"));
        assert_eq!(j["bloques"], json!(2));
        assert_eq!(j["cabecera_consistente"], json!(true));
        assert!(j["detalle"].is_array());
    }

    #[test]
    fn la_entropia_de_un_texto_es_baja() {
        let e = entropia(b"aaaaaaaa");
        assert!(e < 1.0, "entropia de texto repetido: {e}");
        let e2 = entropia(&(0..=255u8).collect::<Vec<u8>>());
        assert!(e2 > 7.9, "entropia de bytes aleatorios: {e2}");
    }
}
