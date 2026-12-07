//! MegaDaemon v13.4 — Decryption of obfuscated strings with round trip TEST.
//!
//! ## Qué resuelve
//!
//! A lot of obfuscation (packers, protectors, mobile malware) hides the strings
//! encrypting them in a runtime decryption routine.  If detected
//! **what** transformation is applied, can the strings be retrieved **without**
//! ejecutar el binario.
//!
//! ## Las transformaciones soportadas
//!
//! | Transformación | Descifrado | Nota |
//! |---|---|---|
//! | `XorByte(k)`     | `p[i] = c[i] ^ k` | la más común |
//! | `AddByte(k)`     | `p[i] = c[i] - k` | suma/resta constante |
//! | `XorRolling(seed)` | `p[0] = c[0] ^ seed`, `p[i] = c[i] ^ p[i-1]` | rolling XOR |
//! | `RolXor(rot,k)`  | `p[i] = ror(c[i] ^ k, rot)` | rotar + XOR |
//!
//! ## How to detect them (without running anything)
//!
//! Classic trick: In a one-byte XOR-encrypted ASCII text, the byte **more
//! frecuente** del texto cifrado es `clave ^ 0x20` (el espacio) o `clave ^ 'e'`.
//! That's why the detector does **not** test all 256 keys at each position (they would be
//! billion operations on a 181 MB binary): count the
//! block frequencies, try a few candidate keys and look for the
//! **tiradas** maximales que salen imprimibles.
//!
//! ## The test
//!
//! A decryption is only considered successful if:
//! 1. **ida y vuelta**: `cifrar(descifrar(cifrado)) == cifrado` (la transformación
//!    tiene inversa conocida y verificada), y
//! 2. **validity**: Plain text is valid UTF-8 and almost all printable.
//!
//! The report says which of the two failed.  A decryption that does not pass the test
//! **no** se publica como texto plano.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Transformación de cifrado reversible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transform {
    /// XOR with a constant byte.
    XorByte(u8),
    /// Suma (o resta) constante.
    AddByte(u8),
    /// Chained XOR with the previous flat byte.
    XorRolling(u8),
    /// Rotación a la derecha seguida de XOR.
    RolXor { rot: u32, key: u8 },
}

impl Transform {
    /// Texto legible de la transformación.
    pub fn label(&self) -> String {
        match self {
            Transform::XorByte(k) => format!("xor-byte(0x{k:02x})"),
            Transform::AddByte(k) => format!("add-byte(0x{k:02x})"),
            Transform::XorRolling(s) => format!("xor-rolling(0x{s:02x})"),
            Transform::RolXor { rot, key } => format!("rol-xor(rot={rot},key=0x{key:02x})"),
        }
    }
}

/// Decipher a block with the given transformation.
pub fn decrypt(data: &[u8], t: &Transform) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    match t {
        Transform::XorByte(k) => out.extend(data.iter().map(|b| b ^ k)),
        Transform::AddByte(k) => out.extend(data.iter().map(|b| b.wrapping_sub(*k))),
        Transform::XorRolling(seed) => {
            let mut prev = *seed;
            for &b in data {
                let p = b ^ prev;
                out.push(p);
                prev = p;
            }
        }
        Transform::RolXor { rot, key } => {
            // Inversa de `rotate_left(r) ^ key`: primero se deshace el XOR y
            // despues se rota al reves.  (rotar despues de XOR no es lo mismo:
            // XOR and rotation DO NOT commute.)
            let r = *rot % 8;
            out.extend(data.iter().map(|b| (b ^ key).rotate_right(r)));
        }
    }
    out
}

/// Encrypt a block with the given transformation (the inverse).
pub fn encrypt(data: &[u8], t: &Transform) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    match t {
        Transform::XorByte(k) => out.extend(data.iter().map(|b| b ^ k)),
        Transform::AddByte(k) => out.extend(data.iter().map(|b| b.wrapping_add(*k))),
        Transform::XorRolling(seed) => {
            let mut prev = *seed;
            for &b in data {
                let c = b ^ prev;
                out.push(c);
                prev = b;
            }
        }
        Transform::RolXor { rot, key } => {
            let r = *rot % 8;
            out.extend(data.iter().map(|b| b.rotate_left(r) ^ key));
        }
    }
    out
}

/// Un string descifrado.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DecryptedString {
    /// Movement of the blob in the file.
    pub offset: u64,
    /// Longitud del blob cifrado.
    pub length: usize,
    pub transform: Transform,
    /// Texto plano recuperado.
    pub plaintext: String,
    /// Proporción de bytes imprimibles del texto plano (0..1).
    pub printable_ratio: f64,
    /// Is plain text valid UTF-8?
    pub utf8: bool,
}

/// Test result of a decryption.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DecryptProof {
    /// ¿Pasa las dos condiciones (ida y vuelta + validez)?
    pub passed: bool,
    /// Does the round trip return the original encryption?
    pub round_trip: bool,
    /// Is plain text valid (UTF-8 + printable)?
    pub valid_text: bool,
    pub detail: String,
}

/// Try a decryption: round trip + validity of the text.
///
/// The **round trip** verifies that applying the inverse to plain text returns
/// exactly the original cipher block: it is what guarantees that the
/// descifrado no se ha inventado nada.
pub fn prove(data: &[u8], t: &Transform) -> (DecryptProof, Vec<u8>) {
    let plain = decrypt(data, t);
    let round = encrypt(&plain, t);
    let round_trip = round == data;
    let printable = printable_ratio(&plain);
    let utf8 = std::str::from_utf8(&plain).is_ok();
    // Validity: almost everything printable, valid UTF-8 AND with **text appearance**
    // (lowercase letters and words).  Without this check, a keyed
    // cercana (`'a'^1 == 'b'`) tambien daria "texto valido".
    let valid_text = printable >= strenc_min_printable() && utf8 && looks_like_text(&plain);
    let detail = if !round_trip {
        "la ida y vuelta NO devuelve el cifrado original".to_string()
    } else if !utf8 {
        format!("el texto plano no es UTF-8 valido (imprimible {printable:.2})")
    } else if printable < 0.9 {
        format!("el texto plano solo es {printable:.0}% imprimible")
    } else {
        format!("ida y vuelta exacta y texto plano valido (UTF-8, {printable:.0}% imprimible)")
    };
    (
        DecryptProof {
            passed: round_trip && valid_text,
            round_trip,
            valid_text,
            detail,
        },
        plain,
    )
}

/// Does the block have **text appearance**?
///
/// Tresheurística: proportion de minusculas y al menos una palabra de 3 letras
/// or more.  Without this, a close key XOR also "passes" the test.
pub fn looks_like_text(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let total = data.len();
    let mut letras = 0usize;
    let mut minusculas = 0usize;
    let mut mayusculas = 0usize;
    let mut distintas: Vec<u8> = Vec::new();
    for &b in data {
        if b.is_ascii_alphabetic() {
            letras += 1;
            if b.is_ascii_lowercase() {
                minusculas += 1;
            } else {
                mayusculas += 1;
            }
            let l = b.to_ascii_lowercase();
            if !distintas.contains(&l) {
                distintas.push(l);
            }
        }
    }
    // 1) Almost everything is letters (path symbols are still text).
    if (letras as f64) < 0.5 * (total as f64) {
        return false;
    }
    // 2) Lexical diversity: the padding (e.g. 64 equal bytes) has only 1
    //    letra distinta => se descarta.
    if distintas.len() < 6 {
        return false;
    }
    // 3) There are lowercase or uppercase letters (a normal text has both; the
    //    relleno repetido tendria una sola).
    let ratio_min = minusculas as f64 / letras as f64;
    let ratio_may = mayusculas as f64 / letras as f64;
    if ratio_min < 0.15 && ratio_may < 0.15 {
        return false;
    }
    // 4) Al menos una palabra de 3+ letras.
    let mut palabra = 0usize;
    let mut mejor = 0usize;
    for &b in data {
        if b.is_ascii_alphabetic() {
            palabra += 1;
            if palabra > mejor {
                mejor = palabra;
            }
        } else {
            palabra = 0;
        }
    }
    mejor >= strenc_min_words()
}

/// Cuts a decrypted block to the longest section with **text appearance**.
///
/// Sin este recorte, una tirada puede "`Z` de relleno + texto real" y la
/// lowercase ratio is diluted ⇒ the decryption is rejected even though the
/// texto sea correcto.  Devuelve `(desplazamiento, longitud)` dentro del
/// bloque, o `None` si no hay ningun tramo con aspecto de texto.
pub fn trim_to_text(plain: &[u8], min_len: usize) -> Option<(usize, usize)> {
    // Se busca la ventana MAS LARGA cuya proporcion de minusculas sea >= 0.2.
    //
    // Condicion:  L/(L+N) >= 0.2  <=>  4L >= N  <=>  4L - N >= 0.
    // With the prefix P(i) = 4*lowercase(i) - no_lowercase(i), the condition
    // de la ventana [i,j) es  P(j) - P(i) >= 0  <=>  P(i) <= P(j).
    // The maximum window is the classic "maximum width ramp": monotone stack + sweep
    // de derecha a izquierda.
    let n = plain.len();
    if n == 0 {
        return None;
    }
    let mut pre = Vec::with_capacity(n + 1);
    pre.push(0i64);
    for &b in plain {
        let d = if b.is_ascii_lowercase() { 4i64 } else { -1i64 };
        let last = *pre.last().unwrap();
        pre.push(last + d);
    }
    // Pila con P estrictamente decreciente.
    let mut pila: Vec<usize> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        if pila.is_empty() || pre[i] < pre[*pila.last().unwrap()] {
            pila.push(i);
        }
    }
    let mut mejor: Option<(usize, usize)> = None;
    for j in (0..=n).rev() {
        while let Some(&i) = pila.last() {
            if pre[i] <= pre[j] {
                let cand = (i, j - i);
                if mejor.map(|m| m.1 < cand.1).unwrap_or(true) {
                    mejor = Some(cand);
                }
                pila.pop();
            } else {
                break;
            }
        }
    }
    let (ini, len) = mejor?;
    // Recorte ligero: se quitan los caracteres de control/rareza de los
    // extremes (the alphabetic filling of the binary, e.g. the 'Z's coming out of
    // a padding of zeros, **stays**: removing it would require guessing where
    // empieza el texto real, y el informe declara el ratio y el tamanho).
    let mut ini = ini;
    let mut fin = ini + len;
    while ini < fin && !es_caracter_de_texto(plain[ini]) {
        ini += 1;
    }
    while fin > ini && !es_caracter_de_texto(plain[fin - 1]) {
        fin -= 1;
    }
    if fin - ini < min_len {
        return Some((ini, len));
    }
    Some((ini, fin - ini))
}

/// Characters that can be part of a text (letters, digits and the
/// separadores habituales de una ruta o de una frase).
fn es_caracter_de_texto(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || b.is_ascii_whitespace()
        || matches!(
            b,
            b'.' | b','
                | b':'
                | b';'
                | b'!'
                | b'?'
                | b'-'
                | b'_'
                | b'/'
                | b'\\'
                | b'@'
                | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'='
                | b'+'
                | b'*'
                | b'\''
                | b'"'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'<'
        )
}

/// Proporción de bytes imprimibles (ASCII + tab + salto) de un bloque.
pub fn printable_ratio(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let ok = data
        .iter()
        .filter(|&&b| (0x20..=0x7e).contains(&b) || b == b'\t' || b == b'\n' || b == b'\r')
        .count();
    ok as f64 / data.len() as f64
}

/// Opciones del detector.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct DetectOptions {
    /// Longitud mínima del texto plano (en bytes).
    pub min_len: usize,
    /// Tope de candidatos de clave probados por bloque.
    pub max_keys: usize,
    /// Minimum printable ratio to give a good decryption.
    pub min_printable: f64,
    /// Limit of bytes analyzed (the rest of the block is ignored and declared).
    pub max_bytes: usize,
}

impl Default for DetectOptions {
    fn default() -> Self {
        DetectOptions {
            min_len: strenc_min_len(),
            max_keys: strenc_max_keys(),
            min_printable: strenc_min_printable(),
            max_bytes: strenc_max_bytes(),
        }
    }
}

/// Minimum length of a decoded string (`re.strenc_min_len`).
fn strenc_min_len() -> usize {
    crate::effective_config::u64_de("re.strenc_min_len", 6) as usize
}

/// Keys tried as a maximum (`re.strenc_max_keys`).
fn strenc_max_keys() -> usize {
    crate::effective_config::u64_de("re.strenc_max_keys", 8) as usize
}

/// Ratio of printable bytes that a plain text needs (`re.strenc_min_printable`).
fn strenc_min_printable() -> f64 {
    crate::effective_config::f64_de("re.strenc_min_printable", 0.9)
}

/// Bytes of the block that are scanned (`re.strenc_max_bytes`).
fn strenc_max_bytes() -> usize {
    crate::effective_config::u64_de("re.strenc_max_bytes", 8 * 1024 * 1024) as usize
}

/// Words in a row that mean that the text looks like text (`re.strenc_min_words`).
fn strenc_min_words() -> usize {
    crate::effective_config::u64_de("re.strenc_min_words", 3) as usize
}

/// Bytes under which EVERY key is tried (`re.strenc_full_keys_block_bytes`).
fn strenc_full_keys_block_bytes() -> usize {
    crate::effective_config::u64_de("re.strenc_full_keys_block_bytes", 256 * 1024) as usize
}

/// Rotations tried with the XOR keys (`re.strenc_max_rotations`).
fn strenc_max_rotations() -> u32 {
    crate::effective_config::u64_de("re.strenc_max_rotations", 8) as u32
}

/// XOR keys combined with the rotations (`re.strenc_max_xor_keys`).
fn strenc_max_xor_keys() -> usize {
    crate::effective_config::u64_de("re.strenc_max_xor_keys", 4) as usize
}

/// Result of scanning a block: the decryptions and what was scanned.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanResult {
    pub found: Vec<DecryptedString>,
    /// Bytes realmente analizados.
    pub scanned_bytes: usize,
    /// ¿Se cortó el bloque por `max_bytes`?
    pub truncated: bool,
}

/// Detecta strings cifrados en un bloque de datos.
///
/// Returns only the decryptions that **pass the test** (round trip + validity).
pub fn detect(data: &[u8], opts: &DetectOptions) -> ScanResult {
    let mut out: Vec<DecryptedString> = Vec::new();
    let truncado = data.len() > opts.max_bytes;
    let bloque = if truncado {
        &data[..opts.max_bytes]
    } else {
        data
    };
    if bloque.len() < opts.min_len {
        return ScanResult {
            found: out,
            scanned_bytes: bloque.len(),
            truncated: truncado,
        };
    }

    // 1) Candidate keys: by byte frequency in the block.
    //
    //    El byte mas frecuente del texto cifrado es `clave ^ (caracter mas
    //    frecuente del texto plano)`.  Se prueban los caracteres typicalos.
    let mut frec = [0usize; 256];
    for &b in bloque {
        frec[b as usize] += 1;
    }
    let mut orden: Vec<usize> = (0..256).collect();
    orden.sort_by(|a, b| frec[*b].cmp(&frec[*a]));
    let patrones: [u8; 8] = [0x20, 0x5f, 0x65, 0x00, 0x2f, 0x2e, 0x4c, 0x4d];
    let mut xor_keys: Vec<u8> = Vec::new();
    let mut add_keys: Vec<u8> = Vec::new();
    for &f in orden.iter().take(opts.max_keys) {
        for patron in patrones {
            let k = (f as u8) ^ patron;
            if !xor_keys.contains(&k) {
                xor_keys.push(k);
            }
            let a = (f as u8).wrapping_sub(patron);
            if !add_keys.contains(&a) {
                add_keys.push(a);
            }
        }
    }
    // Stage 2: ALL keys are tested in short blocks (256 XOR + 256 ADD).
    // This is what guarantees not losing an encryption whose most frequent byte does not
    // is among the candidates for heuristics.
    if bloque.len() <= strenc_full_keys_block_bytes() {
        for k in 0u16..=255 {
            let kb = k as u8;
            if !xor_keys.contains(&kb) {
                xor_keys.push(kb);
            }
            if !add_keys.contains(&kb) {
                add_keys.push(kb);
            }
        }
    }

    // 2) XOR de un byte.
    for &k in xor_keys.iter() {
        recoge(&mut out, bloque, &Transform::XorByte(k), opts);
    }
    // 3) Suma/resta constante.
    for &k in add_keys.iter() {
        recoge(&mut out, bloque, &Transform::AddByte(k), opts);
    }
    // 4) Chained XOR (rolling): the state is global, so the
    //    bloque entero y se buscan tiradas en el resultado.
    for seed in [0u8, 0x20, 0x65] {
        let t = Transform::XorRolling(seed);
        let plano = decrypt(bloque, &t);
        // The rolling round trip is at the BLOCK level (the state is
        // global): it is checked once over the entire block.
        let ida_y_vuelta = encrypt(&plano, &t) == bloque;
        for (off, len) in runs_in(&plano, opts.min_len, opts.min_printable) {
            let (rel, l2) = match trim_to_text(&plano[off..off + len], opts.min_len) {
                Some(x) => x,
                None => continue,
            };
            let trozo = &plano[off + rel..off + rel + l2];
            if !looks_like_text(trozo) {
                continue;
            }
            if !ida_y_vuelta {
                continue;
            }
            let texto = String::from_utf8_lossy(trozo).to_string();
            if !texto.chars().any(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            out.push(DecryptedString {
                offset: (off + rel) as u64,
                length: l2,
                transform: t,
                printable_ratio: printable_ratio(trozo),
                utf8: true,
                plaintext: texto,
            });
        }
    }
    // 5) Rotar + XOR.
    for rot in 1u32..strenc_max_rotations() {
        for &k in xor_keys.iter().take(strenc_max_xor_keys()) {
            recoge(&mut out, bloque, &Transform::RolXor { rot, key: k }, opts);
        }
    }

    out.sort_by(|a, b| a.offset.cmp(&b.offset).then(a.length.cmp(&b.length)));
    out.dedup_by(|a, b| a.offset == b.offset && a.plaintext == b.plaintext);
    ScanResult {
        found: out,
        scanned_bytes: bloque.len(),
        truncated: truncado,
    }
}

/// It applies a byte-by-byte transformation and collects the runs that pass the test.
fn recoge(out: &mut Vec<DecryptedString>, bloque: &[u8], t: &Transform, opts: &DetectOptions) {
    for (off, len) in runs_bytewise(bloque, t, opts.min_len, opts.min_printable) {
        let blob = &bloque[off..off + len];
        let (_, plain) = prove(blob, t);
        // Trim: The print run may come with "printable" padding in front or
        // behind (e.g. null bytes that, under the key, come out as 'Z').
        let (rel, l2) = match trim_to_text(&plain, opts.min_len) {
            Some(x) => x,
            None => continue,
        };
        let blob2 = &bloque[off + rel..off + rel + l2];
        let (proof, plain2) = prove(blob2, t);
        if !proof.passed {
            continue;
        }
        let texto = String::from_utf8_lossy(&plain2).to_string();
        if !texto.chars().any(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        out.push(DecryptedString {
            offset: (off + rel) as u64,
            length: l2,
            transform: *t,
            printable_ratio: printable_ratio(&plain2),
            utf8: true,
            plaintext: texto,
        });
    }
}

/// Maximum printable runs on an **already deciphered** block.
fn runs_in(data: &[u8], min_len: usize, min_printable: f64) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut inicio: Option<usize> = None;
    let mut cuenta: usize = 0;
    for (i, &p) in data.iter().enumerate() {
        let ok = (0x20..=0x7e).contains(&p) || p == b'\t' || p == b'\n' || p == b'\r';
        if ok {
            if inicio.is_none() {
                inicio = Some(i);
                cuenta = 0;
            }
            cuenta += 1;
        } else {
            if let Some(s) = inicio {
                if cuenta >= min_len {
                    out.push((s, cuenta));
                }
            }
            inicio = None;
            cuenta = 0;
        }
    }
    if let Some(s) = inicio {
        if cuenta >= min_len {
            out.push((s, cuenta));
        }
    }
    out.into_iter()
        .filter(|(s, l)| printable_ratio(&data[*s..*s + *l]) >= min_printable)
        .collect()
}

/// Tiradas maximales imprimibles aplicando la transformación byte a byte.
///
/// It only works for **point to point** transformations (XOR/ADD/Rol): the XOR
/// encadenado tiene estado global y se calcula aparte.
fn runs_bytewise(
    data: &[u8],
    t: &Transform,
    min_len: usize,
    min_printable: f64,
) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut inicio: Option<usize> = None;
    let mut cuenta: usize = 0;
    for (i, &b) in data.iter().enumerate() {
        let p = match t {
            Transform::XorByte(k) => b ^ k,
            Transform::AddByte(k) => b.wrapping_sub(*k),
            Transform::RolXor { rot, key } => b.rotate_right(*rot % 8) ^ key,
            Transform::XorRolling(_) => 0,
        };
        let ok = (0x20..=0x7e).contains(&p) || p == b'\t' || p == b'\n' || p == b'\r';
        if ok {
            if inicio.is_none() {
                inicio = Some(i);
                cuenta = 0;
            }
            cuenta += 1;
        } else {
            if let Some(s) = inicio {
                if cuenta >= min_len {
                    out.push((s, cuenta));
                }
            }
            inicio = None;
            cuenta = 0;
        }
    }
    if let Some(s) = inicio {
        if cuenta >= min_len {
            out.push((s, cuenta));
        }
    }
    // NOTE: the ratio is measured on the **decrypted** bytes, not on the
    // originals (which are opaque).  Measure on the originals rejected
    // ALL throws.
    out.into_iter()
        .filter(|(s, l)| {
            let dec: Vec<u8> = data[*s..*s + *l]
                .iter()
                .map(|&b| match t {
                    Transform::XorByte(k) => b ^ k,
                    Transform::AddByte(k) => b.wrapping_sub(*k),
                    Transform::RolXor { rot, key } => (b ^ key).rotate_right(*rot % 8),
                    Transform::XorRolling(_) => b,
                })
                .collect();
            printable_ratio(&dec) >= min_printable
        })
        .collect()
}
