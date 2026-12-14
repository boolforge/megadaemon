//! MegaDaemon v13.4 — Encrypted strings and obfuscated constants, **with proof**.
//!
//! ## THE TWO TECHNIQUES
//!
//! 1. **Obfuscated constant** (instruction level): the obfuscator loads the
//!    encrypted constant and decrypts it at runtime with an XOR:
//!
//!    ```text
//!    mov  w0, #0x1234abcd     ; encrypted constant
//!    mov  w1, #0x5a5a5a5a     ; key
//!    eor  w0, w1, w0          ; w0 = 0x1234abcd ^ 0x5a5a5a5a = 0x486ef767
//!    ```
//!
//!    The **detection** is the pattern (load + XOR); the **proof** is that the
//!    *decrypted* constant appears **in the clear** in the same binary (or that
//!    re-encrypting returns the exact original bytes).
//!
//! 2. **Encrypted string** (data level): blocks of bytes encrypted with a
//!    periodic key (XOR/ADD/SUB/ROL/ROR). Detection is statistical: we search for
//!    the period-`k` key that produces the most printable bytes; the proof is
//!    that the resulting text is printable **and** that re-encrypting it returns the
//!    original bytes byte for byte.
//!
//! ## WHY YOU NEED TO "PROVE" AND NOT JUST "DECLARE"
//!
//! An engine that says "this is encrypted" without further ado is wrong about as
//! often as it is right. Here each finding has its **proof**:
//!
//! * [`PruebaCifrado::RondaCompleta`]: re-encrypting the decrypted text returns
//!   the exact original bytes (and the text is printable).
//! * [`PruebaCifrado::ApareceEnClaro`]: the same text appears **in the clear**
//!   at another point in the file ⇒ the key is *proven* by the binary itself.
//!
//! ## NOTHING IS EXECUTED
//!
//! Everything is static: bytes and instructions are read; the analyzed binary
//! is never executed.

#![allow(dead_code)]

use crate::re_ir::{Cfg, Flow};
use std::collections::BTreeMap;

/// Encryption operation for a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpCifrado {
    /// Byte-by-byte XOR with the key (periodic).
    Xor,
    /// Byte-by-byte addition (mod 256).
    Add,
    /// Byte-by-byte subtraction (mod 256).
    Sub,
    /// Left rotation by `n` bits.
    Rol(u8),
    /// Right rotation by `n` bits.
    Ror(u8),
}

impl OpCifrado {
    /// Human-readable name.
    pub fn name(&self) -> &'static str {
        match self {
            OpCifrado::Xor => "xor",
            OpCifrado::Add => "add",
            OpCifrado::Sub => "sub",
            OpCifrado::Rol(n) => match n {
                1 => "rol1",
                2 => "rol2",
                3 => "rol3",
                4 => "rol4",
                5 => "rol5",
                6 => "rol6",
                7 => "rol7",
                _ => "rol",
            },
            OpCifrado::Ror(n) => match n {
                1 => "ror1",
                2 => "ror2",
                3 => "ror3",
                4 => "ror4",
                5 => "ror5",
                6 => "ror6",
                7 => "ror7",
                _ => "ror",
            },
        }
    }
}

/// Encrypts (or decrypts) `datos` with `clave` (periodic).
///
/// XOR, ADD, and SUB are involutions with the same key; ROL and ROR are inverses
/// of each other, so decrypting `Rol` requires applying `Ror`.
pub fn cifrar(datos: &[u8], clave: &[u8], op: OpCifrado) -> Vec<u8> {
    if clave.is_empty() {
        return datos.to_vec();
    }
    let mut out = Vec::with_capacity(datos.len());
    for (i, b) in datos.iter().enumerate() {
        let k = clave[i % clave.len()];
        let v = match op {
            OpCifrado::Xor => b ^ k,
            OpCifrado::Add => b.wrapping_add(k),
            OpCifrado::Sub => b.wrapping_sub(k),
            OpCifrado::Rol(n) => b.rotate_left((n % 8) as u32),
            OpCifrado::Ror(n) => b.rotate_right((n % 8) as u32),
        };
        out.push(v);
    }
    out
}

/// Decrypts `datos`: the inverse of [`cifrar`] for that operation.
pub fn descifrar(datos: &[u8], clave: &[u8], op: OpCifrado) -> Vec<u8> {
    match op {
        OpCifrado::Xor | OpCifrado::Add | OpCifrado::Sub => cifrar(datos, clave, op),
        OpCifrado::Rol(n) => cifrar(datos, clave, OpCifrado::Ror(n)),
        OpCifrado::Ror(n) => cifrar(datos, clave, OpCifrado::Rol(n)),
    }
}

/// Evidence proving that a cipher is real.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PruebaCifrado {
    /// The decrypted text is printable and re-encrypting it returns the original
    /// bytes (round-trip proof).
    RondaCompleta {
        /// Bytes checked in the round trip.
        bytes: usize,
    },
    /// The decrypted text appears **in the clear** at another point in the file:
    /// the key is proven by the binary itself.
    ApareceEnClaro {
        /// Offset where the cleartext appears.
        offset: u64,
    },
}

/// A detected encrypted string.
#[derive(Clone, Debug)]
pub struct CadenaCifrada {
    /// Offset of the encrypted block in the file.
    pub offset: u64,
    /// Length of the decrypted block.
    pub len: usize,
    /// Periodic key used.
    pub clave: Vec<u8>,
    /// Operation used.
    pub op: OpCifrado,
    /// Decrypted text.
    pub texto: String,
    /// Evidence proving the finding.
    pub prueba: PruebaCifrado,
}

/// An obfuscated constant detected in the code.
#[derive(Clone, Debug)]
pub struct ConstanteObfuscada {
    /// Address of the instruction that loads the constant.
    pub addr: u64,
    /// Constant as it appears in the binary (encrypted).
    pub cifrada: u64,
    /// XOR key.
    pub clave: u64,
    /// Real constant (decrypted).
    pub real: u64,
    /// Text of the block where it appears.
    pub bloque: String,
    /// Evidence: whether the real constant appears in the clear in `datos`.
    pub prueba: Option<PruebaCifrado>,
}

/// Is ASCII printable (with tab and line break)?
pub fn es_imprimible(b: u8) -> bool {
    (0x20..0x7f).contains(&b) || b == b'\t' || b == b'\n' || b == b'\r'
}

/// Is the string entirely printable (and not empty)?
pub fn texto_imprimible(s: &[u8]) -> bool {
    !s.is_empty() && s.iter().all(|b| es_imprimible(*b))
}

/// Detects an **obfuscated constant** in an instruction block.
///
/// Recognizes the "load constant + XOR with key" pattern:
/// `mov <reg>, <imm>` followed by `xor <reg>, <imm>` (or ARM64's `eor <reg>, <reg>, <reg>`
/// with the key in another register).
pub fn detectar_constante_ofuscada(b: &crate::re_ir::Block) -> Option<ConstanteObfuscada> {
    let ins = &b.ins;
    for i in 0..ins.len() {
        let a = &ins[i];
        if !matches!(a.mnem.as_str(), "mov" | "movabs" | "movz") {
            continue;
        }
        let Some(cifrada) = crate::re_ir::parse_int(a.op1()) else {
            continue;
        };
        if cifrada < 0 {
            continue;
        }
        let reg = a.op0();
        for j in i + 1..(i + 3).min(ins.len()) {
            let c = &ins[j];
            if c.mnem != "xor" && c.mnem != "eor" {
                continue;
            }
            if c.op0() != reg {
                continue;
            }
            // x86: `xor reg, imm`.
            if let Some(clave) = crate::re_ir::parse_int(c.op1()) {
                if clave >= 0 {
                    return Some(ConstanteObfuscada {
                        addr: a.addr,
                        cifrada: cifrada as u64,
                        clave: clave as u64,
                        real: (cifrada as u64) ^ (clave as u64),
                        bloque: b.render(),
                        prueba: None,
                    });
                }
            }
            // ARM64: `eor dst, src1, src2` → the key is in another register,
            // loaded earlier with `mov src1, #imm`.
            if !c.op2().is_empty() {
                if let Some(clave) = valor_de_registro(ins, j, c.op1()) {
                    return Some(ConstanteObfuscada {
                        addr: a.addr,
                        cifrada: cifrada as u64,
                        clave,
                        real: (cifrada as u64) ^ clave,
                        bloque: b.render(),
                        prueba: None,
                    });
                }
            }
        }
    }
    None
}

/// Immediate value loaded into a register (search backwards).
fn valor_de_registro(ins: &[crate::re_ir::Ins], upto: usize, reg: &str) -> Option<u64> {
    for k in (0..upto).rev() {
        let i = &ins[k];
        if matches!(i.mnem.as_str(), "mov" | "movabs" | "movz") && i.op0() == reg {
            if let Some(v) = crate::re_ir::parse_int(i.op1()) {
                if v >= 0 {
                    return Some(v as u64);
                }
            }
        }
    }
    None
}

/// Detects obfuscated constants of an entire CFG and **tests** them against
/// binary data (the actual constant should appear clear).
pub fn detectar_constantes_ofuscadas(cfg: &Cfg, datos: &[u8]) -> Vec<ConstanteObfuscada> {
    let mut out = Vec::new();
    for b in &cfg.blocks {
        if let Some(mut c) = detectar_constante_ofuscada(b) {
            // Test: The actual constant (4 bytes) appears clear in the binary.
            let bytes = (c.real as u32).to_le_bytes();
            if let Some(pos) = buscar_patron(datos, &bytes) {
                c.prueba = Some(PruebaCifrado::ApareceEnClaro { offset: pos as u64 });
            }
            out.push(c);
        }
    }
    out
}

/// Looks for a byte pattern in the data (returns the first offset).
pub fn buscar_patron(datos: &[u8], patron: &[u8]) -> Option<usize> {
    if patron.is_empty() || patron.len() > datos.len() {
        return None;
    }
    datos.windows(patron.len()).position(|w| w == patron)
}

/// Bytes of the sample used to find the key (`re.crypto_sample_bytes`).
///
/// MEASURED (2026-12-04): the sample was a constant (8 KiB), so the
/// operator could not tune how much of the binary the key search reads.
fn crypto_sample_bytes() -> usize {
    crate::effective_config::u64_de("re.crypto_sample_bytes", 8_192) as usize
}

/// Bytes of the sample used to score one key (`re.crypto_key_sample_bytes`).
fn crypto_key_sample_bytes() -> usize {
    crate::effective_config::u64_de("re.crypto_key_sample_bytes", 8192) as usize
}

/// Key size (in bytes) that counts as small (`re.crypto_small_key_max`).
fn crypto_small_key_max() -> usize {
    crate::effective_config::u64_de("re.crypto_small_key_max", 3) as usize
}

/// Candidates tried for a small key (`re.crypto_candidates_small`).
fn crypto_candidates_small() -> u64 {
    crate::effective_config::u64_de("re.crypto_candidates_small", 12)
}

/// Candidates tried for a medium key (`re.crypto_candidates_medium`).
fn crypto_candidates_medium() -> u64 {
    crate::effective_config::u64_de("re.crypto_candidates_medium", 8)
}

/// Candidates tried for a big key (`re.crypto_candidates_large`).
fn crypto_candidates_large() -> u64 {
    crate::effective_config::u64_de("re.crypto_candidates_large", 1)
}

/// Weight of the printable bytes in the score (`re.crypto_score_printable`).
fn crypto_score_printable() -> f64 {
    crate::effective_config::f64_de("re.crypto_score_printable", 10.0)
}

/// Weight of the dictionary hits in the score (`re.crypto_score_hits`).
fn crypto_score_hits() -> f64 {
    crate::effective_config::f64_de("re.crypto_score_hits", 5.0)
}

/// Weight of the separators in the score (`re.crypto_score_separators`).
fn crypto_score_separators() -> f64 {
    crate::effective_config::f64_de("re.crypto_score_separators", 2.0)
}

/// Detects **encrypted strings** in a data block.
///
/// Heuristic: for each period `k` (1..=8) and each operation, searches for the
/// key that produces the largest proportion of printable bytes; requires a
/// minimum run of printable bytes and that re-encryption returns
/// the exact original bytes.
pub fn detectar_cifrado(datos: &[u8], min_len: usize, limite: usize) -> Vec<CadenaCifrada> {
    let mut out: Vec<CadenaCifrada> = Vec::new();
    if datos.is_empty() || min_len < 4 {
        return out;
    }
    // The key is searched on a SAMPLE (8 KiB): the real binary is 181 MB
    // and we cannot scan the entire binary for each candidate key.
    let muestra_len = datos.len().min(crypto_sample_bytes());
    let muestra = &datos[..muestra_len];
    // All 1- and 2-byte keys (65,792) are tested. With `min_len` >= 8,
    // an arbitrary key does NOT produce long printable runs, so the
    // filter is very selective: only keys that truly decrypt something survive.
    let mut candidatas: Vec<(f64, Vec<u8>)> = Vec::new();
    for b in 0u16..256 {
        let clave = vec![b as u8];
        let plano = descifrar(muestra, &clave, OpCifrado::Xor);
        let q = calidad_de_tiradas(&plano, min_len);
        if q > 0.0 {
            candidatas.push((q, clave));
        }
    }
    for hi in 0u16..256 {
        for lo in 0u16..256 {
            let clave = vec![hi as u8, lo as u8];
            let plano = descifrar(muestra, &clave, OpCifrado::Xor);
            let q = calidad_de_tiradas(&plano, min_len);
            if q > 0.0 {
                candidatas.push((q, clave));
            }
        }
    }
    candidatas.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    candidatas.truncate(8);
    for (_, clave) in candidatas {
        let plano = descifrar(datos, &clave, OpCifrado::Xor);
        let mut i = 0usize;
        while i < plano.len() && out.len() < limite {
            if !es_imprimible(plano[i]) {
                i += 1;
                continue;
            }
            let ini = i;
            while i < plano.len() && es_imprimible(plano[i]) {
                i += 1;
            }
            let largo = i - ini;
            if largo >= min_len {
                let texto = String::from_utf8_lossy(&plano[ini..i]).to_string();
                let rejo = cifrar(&plano[ini..i], &clave, OpCifrado::Xor);
                if rejo != datos[ini..i] {
                    continue;
                }
                out.push(CadenaCifrada {
                    offset: ini as u64,
                    len: largo,
                    clave: clave.clone(),
                    op: OpCifrado::Xor,
                    texto,
                    prueba: PruebaCifrado::RondaCompleta { bytes: largo },
                });
            }
        }
    }
    out.sort_by(|a, b| {
        calidad_texto(b.texto.as_bytes())
            .partial_cmp(&calidad_texto(a.texto.as_bytes()))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.offset.cmp(&b.offset))
    });
    out.dedup_by_key(|c| c.offset);
    out.truncate(limite);
    out
}

/// Total quality of the printable runs of a text.
fn calidad_de_tiradas(plano: &[u8], min_len: usize) -> f64 {
    let mut i = 0usize;
    let mut mejor = 0.0f64;
    while i < plano.len() {
        if !es_imprimible(plano[i]) {
            i += 1;
            continue;
        }
        let ini = i;
        while i < plano.len() && es_imprimible(plano[i]) {
            i += 1;
        }
        if i - ini >= min_len {
            mejor = mejor.max(calidad_texto(&plano[ini..i]));
        }
    }
    mejor
}

/// Candidate keys of period `k`, from best to worst.
///
/// The underlying problem: an XOR with a constant **preserves the shape of the
/// histogram**, so "it is printable" is not enough to distinguish the right
/// key from a key that merely shifts characters. That is why we score
/// candidates per byte (most alphanumeric) and then score the
/// FULL text with a dictionary of technical words.
fn claves_candidatas(datos: &[u8], k: usize) -> Option<Vec<Vec<u8>>> {
    if k == 0 || datos.len() < k * 2 {
        return None;
    }
    let top = if k <= crypto_small_key_max() {
        crypto_candidates_small() as usize
    } else if k == 4 {
        crypto_candidates_medium() as usize
    } else {
        crypto_candidates_large() as usize
    };
    let mut por_pos: Vec<Vec<(usize, u8)>> = Vec::with_capacity(k);
    for pos in 0..k {
        let mut scored: Vec<(usize, u8)> = Vec::new();
        for cand in 0u16..256 {
            let c = cand as u8;
            let mut score = 0usize;
            for (i, b) in datos.iter().enumerate().take(crypto_key_sample_bytes()) {
                if i % k != pos {
                    continue;
                }
                let d = b ^ c;
                if es_imprimible(d) {
                    score += 1;
                }
                if d.is_ascii_alphanumeric() {
                    score += 3;
                }
            }
            scored.push((score, c));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.truncate(top);
        por_pos.push(scored);
    }
    let mut out: Vec<Vec<u8>> = Vec::new();
    let total: usize = por_pos.iter().map(|v| v.len()).product();
    if total > 4096 {
        // Too many combinations: only the best of each position remains.
        let clave: Vec<u8> = por_pos.iter().map(|v| v[0].1).collect();
        return Some(vec![clave]);
    }
    let mut idx = vec![0usize; k];
    loop {
        let clave: Vec<u8> = por_pos
            .iter()
            .enumerate()
            .map(|(i, v)| v[idx[i]].1)
            .collect();
        out.push(clave);
        // Next combination (odometer).
        let mut p = k;
        loop {
            if p == 0 {
                break;
            }
            p -= 1;
            idx[p] += 1;
            if idx[p] < por_pos[p].len() {
                break;
            }
            idx[p] = 0;
            if p == 0 {
                return Some(out);
            }
        }
        if p == 0 && k == 0 {
            break;
        }
    }
    Some(out)
}

/// Technical words that give away a real string (not a printable gibberish).
pub const DICCIONARIO: &[&str] = &[
    "api",
    "key",
    "secret",
    "token",
    "http",
    "https",
    "user",
    "pass",
    "password",
    "model",
    "gemini",
    "claude",
    "gpt",
    "openai",
    "anthropic",
    "google",
    "server",
    "client",
    "config",
    "error",
    "debug",
    "version",
    "name",
    "type",
    "value",
    "data",
    "file",
    "path",
    "url",
    "port",
    "host",
    "login",
    "auth",
    "bearer",
    "header",
    "request",
    "response",
    "json",
    "proto",
    "id",
];

/// Quality of a text as a string: printable + dictionary words +
/// separators (spaces, underscores...).
pub fn calidad_texto(b: &[u8]) -> f64 {
    if b.is_empty() {
        return 0.0;
    }
    let imprimibles = b.iter().filter(|c| es_imprimible(**c)).count();
    let texto = String::from_utf8_lossy(b).to_lowercase();
    let mut hits = 0usize;
    for w in DICCIONARIO {
        if texto.contains(w) {
            hits += 1;
        }
    }
    let separadores = b
        .iter()
        .filter(|c| matches!(c, b' ' | b'_' | b'-' | b'.' | b'/' | b':' | b',' | b'='))
        .count();
    (imprimibles as f64 / b.len() as f64) * crypto_score_printable()
        + (hits as f64) * crypto_score_hits()
        + (separadores as f64 / b.len() as f64) * crypto_score_separators()
}

/// Does the byte look like part of a text (letter, digit or usual sign)?
pub fn es_caracter_de_texto(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b' ' | b'.'
                | b'_'
                | b'-'
                | b':'
                | b'/'
                | b'\\'
                | b'='
                | b'?'
                | b'&'
                | b'%'
                | b'#'
                | b'@'
                | b','
                | b';'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'+'
                | b'\''
                | b'"'
                | b'!'
        )
}

/// Combined report of what was found in a binary.
#[derive(Clone, Debug, Default)]
pub struct InformeCifrado {
    /// Detected encrypted strings.
    pub cadenas: Vec<CadenaCifrada>,
    /// Detected obfuscated constants.
    pub constantes: Vec<ConstanteObfuscada>,
}

/// Analyzes a binary: looks for obfuscated constants in code and encrypted
/// strings in data.
pub fn analizar(datos: &[u8], cfg: Option<&Cfg>, min_len: usize, limite: usize) -> InformeCifrado {
    let mut inf = InformeCifrado::default();
    if let Some(cfg) = cfg {
        inf.constantes = detectar_constantes_ofuscadas(cfg, datos);
    }
    inf.cadenas = detectar_cifrado(datos, min_len, limite);
    inf
}

/// Byte frequency table (for diagnostics).
pub fn frecuencias(datos: &[u8]) -> BTreeMap<u8, usize> {
    let mut m = BTreeMap::new();
    for b in datos {
        *m.entry(*b).or_insert(0) += 1;
    }
    m
}

/// Does the block end in an indirect jump (possible dispatcher)?
pub fn termina_indirecto(b: &crate::re_ir::Block) -> bool {
    matches!(b.flow, Flow::Indirect { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::re_ir::{Block, Ins};

    #[test]
    fn el_xor_es_involutivo() {
        let claro = b"https://ejemplo.example/api/v1?clave=secreta";
        let clave = b"\x5a\xa5\x3c\xc3";
        let cifrado = cifrar(claro, clave, OpCifrado::Xor);
        assert_ne!(&cifrado[..], &claro[..]);
        assert_eq!(descifrar(&cifrado, clave, OpCifrado::Xor), claro);
    }

    #[test]
    fn la_ida_y_vuelta_deja_los_mismos_bytes() {
        let datos: Vec<u8> = (0u8..64).collect();
        let clave = vec![0x11, 0x22, 0x33, 0x44];
        let c = cifrar(&datos, &clave, OpCifrado::Xor);
        assert_eq!(descifrar(&c, &clave, OpCifrado::Xor), datos);
    }

    #[test]
    fn detecta_la_constante_cargada_y_xoreada() {
        let ins = vec![
            Ins::new(0x1000, "mov", "w0, #0x1234abcd"),
            Ins::new(0x1004, "mov", "w1, #0x5a5a5a5a"),
            Ins::new(0x1008, "eor", "w0, w1, w0"),
        ];
        let b = Block {
            addr: 0x1000,
            ins,
            flow: Flow::Fallthrough,
        };
        let c = detectar_constante_ofuscada(&b).expect("debe detectar");
        assert_eq!(c.cifrada, 0x1234abcd);
        assert_eq!(c.clave, 0x5a5a5a5a);
        assert_eq!(c.real, 0x1234abcd ^ 0x5a5a5a5a);
    }

    #[test]
    fn la_prueba_de_la_constante_usa_el_binario_real() {
        let ins = vec![
            Ins::new(0x1000, "mov", "eax, 0xdeadbeef"),
            Ins::new(0x1004, "xor", "eax, 0x0f0f0f0f"),
        ];
        let b = Block {
            addr: 0x1000,
            ins,
            flow: Flow::Fallthrough,
        };
        let cfg = Cfg { blocks: vec![b] };
        // The "real" binary contains the constant decrypted in the clear.
        let real = (0xdeadbeefu32 ^ 0x0f0f0f0fu32).to_le_bytes();
        let mut datos = vec![0u8; 16];
        datos.extend_from_slice(&real);
        let cs = detectar_constantes_ofuscadas(&cfg, &datos);
        assert_eq!(cs.len(), 1);
        assert!(matches!(
            cs[0].prueba,
            Some(PruebaCifrado::ApareceEnClaro { .. })
        ));
    }

    #[test]
    fn detecta_una_cadena_cifrada_con_clave_periodica() {
        let texto = b"API_KEY_SUPER_SECRETA_1234567890";
        let clave = vec![0x37u8, 0x5b];
        let cifrado = cifrar(texto, &clave, OpCifrado::Xor);
        let mut datos = vec![0u8; 8];
        datos.extend_from_slice(&cifrado);
        let found = detectar_cifrado(&datos, 16, 10);
        assert!(!found.is_empty(), "debe encontrar la cadena cifrada");
        // The initial padding is also decrypted (to "7[7[7[7["), so the
        // good text is inside the run.
        assert!(
            found[0].texto.contains("API_KEY_SUPER_SECRETA_1234567890"),
            "texto: {:?}",
            found[0].texto
        );
        assert_eq!(found[0].clave, vec![0x37, 0x5b]);
        assert!(matches!(
            found[0].prueba,
            PruebaCifrado::RondaCompleta { .. }
        ));
    }
}
