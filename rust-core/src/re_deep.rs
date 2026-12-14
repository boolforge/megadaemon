//! `re_deep` — **deep** APK/DEX reverse engineering for MegaDaemon.
//!
//! WHY IT EXISTS
//! -------------
//! `dex_decompile` + `apk_deobfuscator` + `apk_inventory` already cover the
//! disassembly, the manifest, the signature and the obfuscation fingerprint.
//! What they **do not** cover (and this module adds) are the five things that
//! were needed to rebuild the data spending subsystem of a
//! real carrier:
//!
//! 1. **Xrefs**: what class and what method each string uses. Without this, a string
//! as `"consumption-api/subscriptions/{id}/summary"` cannot be bound to
//! the interface that serves it.
//! 2. **REST routes**: `extract_endpoints` returns *absolute* URLs; the
//! endpoint inventory of a real backend are *relative* routes
//!    (`consumption-api/subscriptions/{subscriptionId}/summary`) classified
//!    by API family.
//! 3. **Asset entropy**: an APK with an encrypted payload in `assets/` is
//! a protected packaging/module signal that the current inventory does not see.
//! 4. **Certificate Pin**: Carrier APKs store the SHA-256 of the
//! *server* certificate in an asset (e.g. `stamp-cert-sha256`).
//! Comparing it with the APK signing certificates tells if a proxy with CA
//! username will be accepted or rejected.
//! 5. **Symbolic execution**: execute a DEX method **at runtime
//! analysis** to recover clearly the strings that the app decrypts in
//! runtime (the string decryptors that the detector marks).
//!
//! Additionally, the decryption detector **discriminates**: a candidate with material
//! cryptographic material (`javax/crypto/*`) is not a string obfuscator but a
//! 3DS2 payment SDK => classifying it as `crypto_material` avoids 200 false
//! positives.
//!
//! DEPENDENCIES: **no new ones**. Uses `serde_json`, `sha2`, and the daemon's
//! own `dex_decompile` crate. The `zip` crate is the same one used by
//! `apk_inventory`.
//!
//! STATUS: registered in `lib.rs` and usable from the CLI
//! (`megadaemon-core redeep <apk>`) and from the MCP tool `re_profunda`.
//! See `docs/RE_GASTO_DATOS_JAZZTEL.md` §C.13 for the map of which part already
//! existed and what part this module contributes.
//!
//! ARTIFACTS: APKs and their dumps **do not** go to the repo (it is public): they are
//! They are left out, in the working directory of the agent doing the RE.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::dex_decompile::{DexFile, DexType};

// ========================================================================= //
// 1) XREFS: string -> (class, method)
// ========================================================================= //

/// A reference to a string from the code.
#[derive(Debug, Clone, Serialize)]
pub struct StringXref {
    /// The referenced string.
    pub string: String,
    /// Class that uses it (descriptor `Lcom/foo/Bar;`).
    pub class: String,
    /// Method that uses it.
    pub method: String,
    /// DEX where the method lives.
    pub dex: String,
}

/// Builds the xrefs index of a DEX.
///
/// Scans the `code_item` of each method looking for `const-string` (0x1A) and
/// `const-string/jumbo` (0x1B), which are the only instructions that
/// materialize a constant from the string pool.
///
/// The traversal respects the instruction widths (it is not read "raw"): yes
/// no, a `const-string` that falls within the operands of another
/// instruction would yield false positives.
pub fn string_xrefs(dex: &DexFile, dex_name: &str) -> Vec<StringXref> {
    let mut out = Vec::new();
    for class in &dex.classes {
        for m in class
            .direct_methods
            .iter()
            .chain(class.virtual_methods.iter())
        {
            let Some(code) = m.code.as_ref() else {
                continue;
            };
            let Some(name) = dex.methods.get(m.method_idx as usize) else {
                continue;
            };
            for sidx in const_string_indexes(&code.insns) {
                if let Some(text) = dex.strings.get(sidx as usize) {
                    out.push(StringXref {
                        string: text.clone(),
                        class: class.class_name.clone(),
                        method: name.name.clone(),
                        dex: dex_name.to_string(),
                    });
                }
            }
        }
    }
    out
}

/// String pool indices used by `const-string` in a code block.
pub fn const_string_indexes(insns: &[u16]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < insns.len() {
        let op = (insns[i] & 0xFF) as u8;
        match op {
            0x1A => {
                out.push(*insns.get(i + 1).unwrap_or(&0) as u32);
                i += 2;
            }
            0x1B => {
                let lo = *insns.get(i + 1).unwrap_or(&0) as u32;
                let hi = *insns.get(i + 2).unwrap_or(&0) as u32;
                out.push(lo | (hi << 16));
                i += 3;
            }
            _ => i = siguiente_insn(insns, i),
        }
    }
    out
}

/// Width in 16-bit code units of a Dalvik instruction.
///
/// Delegates to [`dalvik_width`], which is the **measurement** table of this module
/// (see the block of measured conventions below).
///
/// Why `dex_decompile::instruction_width` is NOT used directly: the repo's
/// table sets `goto` (0x28, format `10t`) to **two** units, and with
/// To this extent, the disassembly of this app is misaligned after each jump.
/// MEASURED on the real APK (5 DEX, 36,248 classes, 323,861 methods):
///
/// | `goto` width | reserved opcodes (never issued by a compiler) | methods ending in `return`/`throw` |
/// |---|---|---|
/// | 2 (like the repo table) | 5,549 / 4,009,270 | 93.60% |
/// | 1 (measured here) | **0 / 4,147,865** | **96.35%** |
///
/// The hallmarks of the wrong table are *reserved* opcodes
/// (0x3e-0x43, 0x73, 0x79-0x7a, 0xf3-0xf9): a compiler will **never**
/// emits, so each one that appears is a byte of code read as
/// instruction ⇒ the sweep is misaligned.
pub fn insn_width(op: u8) -> usize {
    dalvik_width(op)
}

/// Index of the next statement starting with `i`.
///
/// Respects Dalvik *payloads* (packed-switch, sparse-switch, and
/// fill-array-data), which are **not** instructions: their data must be
/// skipped in full.
///
/// The payload identifier travels in the high byte **in its place**
/// (0x0100, 0x0200, 0x0300). Reading it as `unidad >> 8` gives 0x01/0x02/0x03 and the
/// comparison never matches: that was a real bug of this module (the sweep
/// remained within the data). The four sweepers in the module use
/// **this** helper, so that they do not diverge from each other again.
fn siguiente_insn(insns: &[u16], i: usize) -> usize {
    let u = insns[i];
    let op = (u & 0xFF) as u8;
    if op == 0x00 {
        match u & 0xff00 {
            // packed-switch-payload: ident + size + first_key(2) + targets(2*size)
            0x0100 => {
                let size = *insns.get(i + 1).unwrap_or(&0) as usize;
                return i + 4 + size * 2;
            }
            // sparse-switch-payload: ident + size + keys(2*size) + targets(2*size)
            0x0200 => {
                let size = *insns.get(i + 1).unwrap_or(&0) as usize;
                return i + 2 + size * 4;
            }
            // fill-array-data-payload: ident + width + size(2) + data
            0x0300 => {
                let ew = *insns.get(i + 1).unwrap_or(&0) as usize;
                let size = *insns.get(i + 2).unwrap_or(&0) as usize
                    | ((*insns.get(i + 3).unwrap_or(&0) as usize) << 16);
                return i + 4 + (size * ew).div_ceil(2);
            }
            // actual `nop`: one unit.
            _ => return i + 1,
        }
    }
    i + insn_width(op)
}

/// Does the code block use any **XOR** operations?
///
/// XOR is the mark of the string obfuscator: the static table is
/// decrypt by hand, character by character, with XOR.
///
/// Search by opcode **name** (the repo already has the canonical table in
/// `dex_decompile::opcode_info`), not with a hand-written list of numbers.
/// The list from before had `0x98` (= `shl-int`) and `0xE0` (= `shl-int/lit8`)
/// as if they were XOR, and missed `xor-long` (0xa2), `xor-long/2addr`
/// (0xc2), and `xor-int/lit16` (0xd7).
pub fn tiene_xor(insns: &[u16]) -> bool {
    let mut i = 0usize;
    while i < insns.len() {
        let op = (insns[i] & 0xFF) as u8;
        if op != 0x00 && crate::dex_decompile::opcode_info(op).0.starts_with("xor") {
            return true;
        }
        i = siguiente_insn(insns, i);
    }
    false
}

// ========================================================================= //
// 2) REST ROUTES: inventory and API family
// ========================================================================= //

/// A REST path relative to your API family.
#[derive(Debug, Clone, Serialize)]
pub struct RestPath {
    /// The route (`consumption-api/subscriptions/{subscriptionId}/summary`).
    pub path: String,
    /// API family (first segment): `consumption-api`, `balances-api`...
    pub family: String,
    /// Path parameters (`{subscriptionId}`).
    pub params: Vec<String>,
    /// Number of DEX classes that reference it.
    pub refs: usize,
}

/// Extracts the relative REST paths from the string pool and sorts them.
///
/// A path is a route if it matches `segment(/segment)+` where each segment
/// is `[a-z0-9_-]` or `{param}`. Typical false positives are discarded
/// (`assets/dexopt/baseline.prof`, `classes.dex`).
pub fn rest_paths(dex: &DexFile) -> Vec<RestPath> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for s in &dex.strings {
        if let Some(p) = classify_rest_path(s) {
            *counts.entry(p).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .map(|(path, refs)| {
            let segs: Vec<&str> = path.split('/').collect();
            let params = segs
                .iter()
                .filter(|s| s.starts_with('{') && s.ends_with('}'))
                .map(|s| s.trim_matches(|c| c == '{' || c == '}').to_string())
                .collect();
            RestPath {
                family: segs.first().copied().unwrap_or("").to_string(),
                path,
                params,
                refs,
            }
        })
        .collect()
}

/// Returns the path if the string **is** a relative REST path.
///
/// Per-segment rule:
///
/// * A **parameter** (`{subscriptionId}`) is accepted with camelCase: it is the
/// name of a Java variable, not a static segment. MEASURED in the app
/// from operator: **all** your routes carry parameters in camelCase
///   (`{subscriptionId}`, `{accountId}`, `{productId}`), so rejecting
///   uppercase here left the route inventory **empty**.
/// * A **static segment** is lowercase, with digits, `_`, or `-`.
///
/// The family (first segment) must be an API name: `<something>-api`, or a
/// name containing `api` or `services`.
pub fn classify_rest_path(s: &str) -> Option<String> {
    if s.len() < min_path_len() || s.len() > max_path_len() {
        return None;
    }
    if s.starts_with('/') || s.contains("://") || s.contains(' ') {
        return None;
    }
    let segs: Vec<&str> = s.split('/').collect();
    if segs.len() < 2 {
        return None;
    }
    for seg in &segs {
        let tiene_llave = seg.contains('{') || seg.contains('}');
        let es_parametro = seg.starts_with('{') && seg.ends_with('}') && seg.len() > 2;
        if tiene_llave && !es_parametro {
            // Loose key: It is neither a parameter nor a static segment.
            return None;
        }
        let core = seg.trim_matches(|c| c == '{' || c == '}');
        if core.is_empty() {
            return None;
        }
        let ok = if es_parametro {
            core.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        } else {
            core.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        };
        if !ok {
            return None;
        }
        // Known families: prefixed by "<something>-api" or domain names.
        let family_ok =
            segs[0].ends_with("-api") || segs[0].contains("api") || segs[0].contains("services");
        if !family_ok {
            return None;
        }
    }
    Some(s.to_string())
}

// ========================================================================= //
// 3) ASSET ENTROPY (encrypted payloads)
// ========================================================================= //

/// APK asset report.
#[derive(Debug, Clone, Serialize)]
pub struct AssetReport {
    /// Path inside the ZIP.
    pub name: String,
    /// Size in bytes.
    pub size: usize,
    /// Shannon entropy in bits/byte (0..8).
    pub entropy: f64,
    /// `true` if it looks encrypted (high entropy and no known magic).
    pub looks_encrypted: bool,
    /// Detected magic, if any (`dex`, `PK`, `gzip`...).
    pub magic: Option<String>,
}

/// Calculates the Shannon entropy of a buffer (bits per byte).
pub fn entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut hist = [0u32; 256];
    for b in data {
        hist[*b as usize] += 1;
    }
    let n = data.len() as f64;
    let mut h = 0.0f64;
    for c in hist.iter() {
        if *c > 0 {
            let p = *c as f64 / n;
            h -= p * p.log2();
        }
    }
    h
}

/// Detects known magics at the start of a buffer.
pub fn detect_magic(data: &[u8]) -> Option<&'static str> {
    const MAGICS: &[(&[u8], &str)] = &[
        (b"dex\n", "dex"),
        (b"PK\x03\x04", "zip"),
        (b"\x1f\x8b", "gzip"),
        (b"\x1f\x9d", "compress"),
        (b"7z\xbc\xaf\x27\x1c", "7z"),
        (b"Rar!", "rar"),
        (b"\x89PNG", "png"),
        (b"\xff\xd8\xff", "jpeg"),
        (b"SQLite format 3", "sqlite"),
        (b"\x04\x22\x4d\x18", "lz4"),
        (b"\x28\xb5\x2f\xfd", "zstd"),
        (b"BZh", "bzip2"),
    ];
    for (m, name) in MAGICS {
        if data.starts_with(m) {
            return Some(name);
        }
    }
    None
}

/// Entropy report for all assets.
///
/// An asset with entropy > 7.9 bits/byte and no recognizable magic is,
/// very likely, an **encrypted payload** (protected code module,
/// encrypted settings or an anti-fraud profile).
pub fn asset_reports(assets: &[(String, Vec<u8>)]) -> Vec<AssetReport> {
    assets
        .iter()
        .map(|(name, data)| {
            let e = entropy(data);
            let magic = detect_magic(data);
            AssetReport {
                name: name.clone(),
                size: data.len(),
                entropy: (e * 1000.0).round() / 1000.0,
                looks_encrypted: e > entropy_threshold()
                    && magic.is_none()
                    && data.len() > min_asset_bytes(),
                magic: magic.map(|s| s.to_string()),
            }
        })
        .collect()
}

// ========================================================================= //
// 4) CERTIFICATE PIN vs APK SIGNING CERTIFICATES
// ========================================================================= //

/// A certificate from the APK Signing Block.
#[derive(Debug, Clone, Serialize)]
pub struct SigningCert {
    /// Certificate SHA-256 (hex).
    pub sha256: String,
    /// Signing scheme (`v2`, `v3`).
    pub scheme: String,
}

/// Extract the certificates from the **APK Signing Block** (v2 and v3).
///
/// The signature block lives between the end of the content and the Center
/// Directory of the ZIP, located by the magic `APK Sig Block 42` (reverse).
/// Each entry is a pair (id u32, size u32); the ids that interest are
/// `0x7109871a` (v2) and `0xf05368c0` (v3).
pub fn signing_certs(apk: &[u8]) -> Vec<SigningCert> {
    const MAGIC: &[u8] = b"APK Sig Block 42";
    let Some(cd_off) = find_central_directory(apk) else {
        return Vec::new();
    };
    let Some(m) = find_bytes(apk, MAGIC, cd_off) else {
        return Vec::new();
    };
    if m < 8 {
        return Vec::new();
    }
    let block_size = u64::from_le_bytes([
        apk[m - 8],
        apk[m - 7],
        apk[m - 6],
        apk[m - 5],
        apk[m - 4],
        apk[m - 3],
        apk[m - 2],
        apk[m - 1],
    ]) as usize;
    if block_size < 24 || m + 16 > apk.len() {
        return Vec::new();
    }
    let start = m + 16 - block_size;
    let mut out = Vec::new();
    let mut p = start + 8;
    let end = m - 8;
    while p + 8 <= end && p + 8 <= apk.len() {
        let id = u32::from_le_bytes([apk[p], apk[p + 1], apk[p + 2], apk[p + 3]]);
        let len = u32::from_le_bytes([apk[p + 4], apk[p + 5], apk[p + 6], apk[p + 7]]) as usize;
        if len < 4 || p + 8 + len > end || p + 8 + len > apk.len() {
            break;
        }
        let scheme = match id {
            0x7109_871a => Some("v2"),
            0xf053_68c0 => Some("v3"),
            _ => None,
        };
        if let Some(scheme) = scheme {
            for digest in cert_digests(&apk[p + 8..p + 8 + len]) {
                out.push(SigningCert {
                    sha256: digest,
                    scheme: scheme.to_string(),
                });
            }
        }
        p += 8 + len;
    }
    out
}

/// SHA-256 certificates in a signature block (v2 or v3).
///
/// The block is a sequence of pieces with a length prefix: the first
/// piece is the *signed data*, and inside, the third, the list of certificates.
fn cert_digests(block: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut pieces = Vec::new();
    while i + 4 <= block.len() {
        let len = u32::from_le_bytes([block[i], block[i + 1], block[i + 2], block[i + 3]]) as usize;
        i += 4;
        if len > block.len() - i {
            break;
        }
        pieces.push(&block[i..i + len]);
        i += len;
    }
    let Some(signed) = pieces.get(1) else {
        return out;
    };
    // Inside signed data: (digests) (certificates) (additional attributes)
    let mut j = 0usize;
    let mut certs: &[u8] = &[];
    let mut seen = 0;
    while j + 4 <= signed.len() {
        let len =
            u32::from_le_bytes([signed[j], signed[j + 1], signed[j + 2], signed[j + 3]]) as usize;
        j += 4;
        if len > signed.len() - j {
            break;
        }
        seen += 1;
        if seen == 2 {
            certs = &signed[j..j + len];
        }
        j += len;
    }
    let mut k = 0usize;
    while k + 4 <= certs.len() {
        let len = u32::from_le_bytes([certs[k], certs[k + 1], certs[k + 2], certs[k + 3]]) as usize;
        k += 4;
        if len > certs.len() - k {
            break;
        }
        let der = &certs[k..k + len];
        if der.len() > 4 {
            out.push(sha256_hex(&der[4..]));
        }
        k += len;
    }
    out
}

/// Pinning report: what pins the APK declares and if they are from the server.
#[derive(Debug, Clone, Serialize)]
pub struct PinReport {
    /// Pins found (SHA-256 hex) with the asset that declares them.
    pub pins: Vec<Pin>,
    /// Signing certificates of the APK itself.
    pub signing_certs: Vec<SigningCert>,
    /// Pins that are **not** any signing certificate ⇒ are from the server.
    pub server_pins: Vec<String>,
}

/// A certificate pin declared by the app.
#[derive(Debug, Clone, Serialize)]
pub struct Pin {
    /// Asset that declares it.
    pub asset: String,
    /// SHA-256 in hex.
    pub sha256: String,
}

/// Compares pins declared in `assets/` against the signing certificates.
///
/// If a pin is **not** in the signing certificate list, the pin is from
/// **server**: a user CA is not enough and you have to hook the
/// verification.
pub fn pin_report(assets: &[(String, Vec<u8>)], apk: &[u8]) -> PinReport {
    let mut pins = Vec::new();
    for (name, data) in assets {
        if data.len() != 32 {
            continue;
        }
        let looks_hex = name.contains("cert") || name.contains("sha") || name.contains("pin");
        if !looks_hex {
            continue;
        }
        pins.push(Pin {
            asset: name.clone(),
            sha256: sha256_hex(data),
        });
    }
    let certs = signing_certs(apk);
    let server_pins = pins
        .iter()
        .filter(|p| {
            !certs
                .iter()
                .any(|c| c.sha256.eq_ignore_ascii_case(&p.sha256))
        })
        .map(|p| p.sha256.clone())
        .collect();
    PinReport {
        pins,
        signing_certs: certs,
        server_pins,
    }
}

/// SHA-256 in lowercase hex.
///
/// Delegates to the shared helper (`self_update::sha256_hex`): the repo already
/// had three local copies of this calculation and the order rule
/// imperative asks to **unify the equivalent** instead of propagating the fourth.
pub fn sha256_hex(data: &[u8]) -> String {
    crate::self_update::sha256_hex(data)
}

/// Finds the start of the ZIP Central Directory (`PK\x05\x06` signature).
fn find_central_directory(apk: &[u8]) -> Option<usize> {
    let sig = [0x50, 0x4B, 0x05, 0x06];
    let mut i = apk.len().checked_sub(22)?;
    let min = i.saturating_sub(0x10000);
    while i >= min {
        if apk[i..i + 4] == sig {
            let off =
                u32::from_le_bytes([apk[i + 16], apk[i + 17], apk[i + 18], apk[i + 19]]) as usize;
            return Some(off);
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    None
}

/// Searches for `needle` in `hay` before `limit` (backwards).
fn find_bytes(hay: &[u8], needle: &[u8], limit: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let end = limit.min(hay.len());
    if end < needle.len() {
        return None;
    }
    let mut i = end - needle.len();
    loop {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

// ========================================================================= //
// 5) STRING DECRYPTOR: distinguish crypto from obfuscation
// ========================================================================= //

/// A candidate for decipherer, already classified.
#[derive(Debug, Clone, Serialize)]
pub struct DecryptorCandidate {
    /// Class.
    pub class: String,
    /// Static table type (`[I`, `[C`, `[B`...).
    pub table: String,
    /// Methods that use XOR.
    pub xor_methods: Vec<String>,
    /// Methods that construct a `String`.
    pub string_methods: Vec<String>,
    /// **Classification**: `string_decryptor` or `crypto_material`.
    pub kind: String,
    /// Evidence of why it is classified as such.
    pub reason: String,
    /// Confidence 0..100.
    pub confidence: u32,
}

/// Detects decryptor candidates and **filters out** false positives.
///
/// A candidate that also uses `javax/crypto/*` or `java/security/*` (and a
/// table that is used as *material* and not as *index*) is a paid SDK
/// 3DS2, not a string obfuscator. Without this discriminator, an app with
/// legitimate cryptography generates hundreds of false positives.
pub fn decryptor_candidates(dex: &DexFile) -> Vec<DecryptorCandidate> {
    let crypto_classes = BTreeSet::from([
        "Ljavax/crypto/Cipher;",
        "Ljavax/crypto/spec/SecretKeySpec;",
        "Ljavax/crypto/KeyGenerator;",
        "Ljavax/crypto/Mac;",
        "Ljava/security/MessageDigest;",
        "Ljava/security/KeyFactory;",
        "Ljava/security/spec/PKCS8EncodedKeySpec;",
    ]);
    let mut out = Vec::new();
    for class in &dex.classes {
        let table = class
            .static_fields
            .iter()
            .filter_map(|f| dex.fields.get(f.field_idx as usize))
            .find(|f| {
                matches!(
                    f.field_type.as_str(),
                    "[I" | "[B" | "[C" | "[Ljava/lang/String;"
                )
            })
            .map(|f| f.field_type.clone());
        let Some(table) = table else { continue };
        let mut xor_methods = Vec::new();
        let mut string_methods = Vec::new();
        let mut uses_crypto = false;
        for m in class
            .direct_methods
            .iter()
            .chain(class.virtual_methods.iter())
        {
            let Some(code) = m.code.as_ref() else {
                continue;
            };
            let Some(name) = dex.methods.get(m.method_idx as usize) else {
                continue;
            };
            let calls = method_calls(dex, &code.insns);
            // XOR is not an invocation: `method_calls` does not see it. Previously we
            // searched in the list of invocations (impossible to match, ⇒ the
            // detector NEVER found a decryptor) and with a list of
            // hand-written opcodes that also had `shl-int` instead of `xor`.
            let has_xor = tiene_xor(&code.insns);
            let creates = calls
                .iter()
                .any(|c| c.1 == "Ljava/lang/String;" && c.2 == "<init>");
            if has_xor {
                xor_methods.push(name.name.clone());
            }
            if creates {
                string_methods.push(name.name.clone());
            }
            if calls.iter().any(|c| crypto_classes.contains(&c.1.as_str())) {
                uses_crypto = true;
            }
        }
        if xor_methods.is_empty() || string_methods.is_empty() {
            continue;
        }
        let (kind, reason, confidence) = if uses_crypto {
            (
                "crypto_material",
                "usa javax/crypto o java/security: es material criptográfico, no una tabla de sustitución",
                86,
            )
        } else {
            (
                "string_decryptor",
                "array estático + XOR + construcción de String: patrón del playbook §5.1",
                86,
            )
        };
        out.push(DecryptorCandidate {
            class: class.class_name.clone(),
            table,
            xor_methods: xor_methods
                .into_iter()
                .take(max_candidate_methods())
                .collect(),
            string_methods: string_methods
                .into_iter()
                .take(max_candidate_methods())
                .collect(),
            kind: kind.to_string(),
            reason: reason.to_string(),
            confidence,
        });
    }
    out.sort_by(|a, b| b.confidence.cmp(&a.confidence));
    out
}

/// Returns the method invocations of a block of code.
///
/// Each item is `(opcode, class, name)`. Note: only **invocations** are
/// recorded here; to check for XOR use
/// [`tiene_xor`] (an XOR does not invoke anything).
pub fn method_calls(dex: &DexFile, insns: &[u16]) -> Vec<(u8, String, String)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < insns.len() {
        let op = (insns[i] & 0xFF) as u8;
        match op {
            0x6E..=0x72 | 0x74..=0x78 => {
                if let Some(idx) = insns.get(i + 1) {
                    if let Some(m) = dex.methods.get(*idx as usize) {
                        out.push((op, m.class_name.clone(), m.name.clone()));
                    }
                }
                i += 3;
            }
            _ => i = siguiente_insn(insns, i),
        }
    }
    out
}

// ========================================================================= //
// 6) SYMBOLIC EXECUTION: bounded Dalvik interpreter
// ========================================================================= //

/// Value manipulated by the interpreter.
#[derive(Debug, Clone)]
pub enum Val {
    /// 32-bit integer.
    Int(i32),
    /// 64-bit integer.
    Long(i64),
    /// Null reference.
    Null,
    /// Object reference.
    Ref(Obj),
}

/// A virtual model object.
#[derive(Debug, Clone)]
pub struct Obj {
    /// Object type (`java.lang.String`, `int[]`, `char[]`...).
    pub class: String,
    /// Content if it is a `String`.
    pub text: String,
    /// Content if it is an array (`int[]`/`char[]`).
    pub items: Vec<i32>,
    /// Array type, if it is one.
    pub elem: String,
    /// Extra fields (only for custom types; `Box` avoids an infinite-size
    /// cycle `Val -> Obj -> BTreeMap<String, Val>`).
    pub fields: Box<BTreeMap<String, Val>>,
}

/// Reason why the interpreter stops.
#[derive(Debug, Clone, Serialize)]
pub struct ExecError {
    /// Human-readable reason.
    pub reason: String,
    /// Class and method where it stopped.
    pub where_: String,
}

/// Maximum steps of the interpreter (`re.deep_max_steps`).
///
/// MEASURED (2026-12-04): the ceiling was a constant (200000 steps), so the
/// operator could not tune how long the emulator runs.
fn max_steps() -> usize {
    crate::effective_config::u64_de("re.deep_max_steps", 200_000) as usize
}

/// Maximum recursion depth between the methods of the DEX (`re.deep_max_depth`).
fn max_depth() -> usize {
    crate::effective_config::u64_de("re.deep_max_depth", 12) as usize
}

/// Minimum length of a REST path (`re.deep_min_path_len`).
fn min_path_len() -> usize {
    crate::effective_config::u64_de("re.deep_min_path_len", 3) as usize
}

/// Maximum length of a REST path (`re.deep_max_path_len`).
fn max_path_len() -> usize {
    crate::effective_config::u64_de("re.deep_max_path_len", 120) as usize
}

/// Entropy above which an asset looks encrypted (`re.deep_entropy_threshold`).
fn entropy_threshold() -> f64 {
    crate::effective_config::f64_de("re.deep_entropy_threshold", 7.9)
}

/// Minimum size of an asset that can be called encrypted (`re.deep_min_asset_bytes`).
fn min_asset_bytes() -> usize {
    crate::effective_config::u64_de("re.deep_min_asset_bytes", 512) as usize
}

/// Methods reported per decryptor candidate (`re.deep_max_candidate_methods`).
fn max_candidate_methods() -> usize {
    crate::effective_config::u64_de("re.deep_max_candidate_methods", 8) as usize
}

/// Registers read of one instruction (`re.deep_max_regs`).
fn max_regs() -> usize {
    crate::effective_config::u64_de("re.deep_max_regs", 4) as usize
}

/// Minimum ratio of the audit that means a correct decoding (`re.deep_audit_min_ratio`).
fn audit_min_ratio() -> f64 {
    crate::effective_config::f64_de("re.deep_audit_min_ratio", 0.99)
}

/// Executes a DEX method in a bounded interpreter and returns its value.
///
/// This is true **symbolic execution**: the method is interpreted
/// instruction by instruction and calls to other methods of the **same DEX**
/// are interpreted recursively. It is used to recover the strings clearly
/// that the app decrypts at runtime (typical case: a `decrypt(String)` whose
/// result never appears in the string pool).
///
/// It is not a complete interpreter: if you touch a platform API that is not
/// cannot emulate, it **stops and reports it** (`ExecError`), never guesses.
pub fn interpret_method(dex: &DexFile, class: &str, method: &str) -> Result<Value, ExecError> {
    let mut state = ExecState { steps: 0, depth: 0 };
    let v = exec_method(dex, class, method, &[], &mut state)?;
    Ok(match v {
        Val::Int(i) => json!({ "tipo": "int", "valor": i }),
        Val::Long(l) => json!({ "tipo": "long", "valor": l }),
        Val::Null => json!({ "tipo": "null" }),
        Val::Ref(o) => json!({ "tipo": o.class, "texto": o.text, "items": o.items.len() }),
    })
}

/// Interpreter state (step budget and depth).
struct ExecState {
    steps: usize,
    depth: usize,
}

/// Executes a method with the given arguments.
fn exec_method(
    dex: &DexFile,
    class: &str,
    method: &str,
    args: &[Val],
    st: &mut ExecState,
) -> Result<Val, ExecError> {
    if st.depth > max_depth() {
        return Err(ExecError {
            reason: "profundidad máxima de recursión".into(),
            where_: format!("{}->{}", class, method),
        });
    }
    let Some(cls) = dex.classes.iter().find(|c| c.class_name == class) else {
        return Err(ExecError {
            reason: "clase no encontrada en el DEX".into(),
            where_: class.to_string(),
        });
    };
    let enc = cls
        .direct_methods
        .iter()
        .chain(cls.virtual_methods.iter())
        .find(|m| {
            dex.methods
                .get(m.method_idx as usize)
                .map(|x| x.name == method)
                .unwrap_or(false)
        });
    let Some(enc) = enc else {
        return Err(ExecError {
            reason: "método no encontrado".into(),
            where_: format!("{}->{}", class, method),
        });
    };
    let Some(code) = enc.code.as_ref() else {
        return Err(ExecError {
            reason: "método sin cuerpo (abstracto/nativo)".into(),
            where_: format!("{}->{}", class, method),
        });
    };
    let insns = &code.insns;
    let mut regs: Vec<Val> = vec![Val::Int(0); code.registers_size as usize];
    // The parameters are copied to the last registers (Dalvik convention).
    let n = args.len();
    for (k, a) in args.iter().enumerate() {
        let idx = regs.len().saturating_sub(n - k);
        if idx < regs.len() {
            regs[idx] = a.clone();
        }
    }
    let mut pc = 0usize;
    let mut last: Option<Val> = None;
    while pc < insns.len() {
        st.steps += 1;
        if st.steps > max_steps() {
            return Err(ExecError {
                reason: "presupuesto de pasos agotado (¿bucle infinito?)".into(),
                where_: format!("{}->{}", class, method),
            });
        }
        let u = insns[pc];
        let op = (u & 0xFF) as u8;
        let a = (u >> 8) as usize;
        let b = (u >> 12) as usize;
        let c = (u & 0xFF) as usize;
        macro_rules! get {
            ($i:expr) => {
                regs.get($i).cloned().unwrap_or(Val::Int(0))
            };
        }
        macro_rules! set {
            ($i:expr, $v:expr) => {
                if $i < regs.len() {
                    regs[$i] = $v;
                }
            };
        }
        match op {
            0x00 => {
                // `nop` or Dalvik payload: the shared helper decides
                // How much data do you have to skip?
                pc = siguiente_insn(insns, pc);
            }
            0x0A | 0x0B | 0x0C => {
                last = Some(get!(a));
                pc += 1;
            }
            0x0E => return Ok(last.unwrap_or(Val::Null)),
            0x0F | 0x10 | 0x11 => {
                let v = get!(a);
                last = Some(v);
                pc += 1;
            }
            0x12 => {
                set!(a, Val::Int(((u >> 12) & 0xF) as i32));
                pc += 1;
            }
            0x13 => {
                let v = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32;
                set!(a, Val::Int(v));
                pc += 2;
            }
            0x14 => {
                let v = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32
                    | ((*insns.get(pc + 2).unwrap_or(&0) as i16 as i32) << 16);
                set!(a, Val::Int(v));
                pc += 3;
            }
            0x16 => {
                let v = *insns.get(pc + 1).unwrap_or(&0) as i16 as i64;
                set!(a, Val::Long(v));
                pc += 2;
            }
            0x1A => {
                let sidx = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let s = dex.strings.get(sidx).cloned().unwrap_or_default();
                set!(
                    a,
                    Val::Ref(Obj {
                        class: "java.lang.String".into(),
                        text: s,
                        items: vec![],
                        elem: String::new(),
                        fields: Box::new(BTreeMap::new())
                    })
                );
                pc += 2;
            }
            0x1B => {
                let lo = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let hi = *insns.get(pc + 2).unwrap_or(&0) as usize;
                let s = dex
                    .strings
                    .get(lo | (hi << 16))
                    .cloned()
                    .unwrap_or_default();
                set!(
                    a,
                    Val::Ref(Obj {
                        class: "java.lang.String".into(),
                        text: s,
                        items: vec![],
                        elem: String::new(),
                        fields: Box::new(BTreeMap::new())
                    })
                );
                pc += 3;
            }
            0x22 => {
                let ti = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let desc = dex
                    .types
                    .get(ti)
                    .map(|t: &DexType| t.descriptor.clone())
                    .unwrap_or_default();
                set!(
                    a,
                    Val::Ref(Obj {
                        class: desc,
                        text: String::new(),
                        items: vec![],
                        elem: String::new(),
                        fields: Box::new(BTreeMap::new())
                    })
                );
                pc += 2;
            }
            0x23 => {
                let ti = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let desc = dex
                    .types
                    .get(ti)
                    .map(|t: &DexType| t.descriptor.clone())
                    .unwrap_or_default();
                let n = match get!(c) {
                    Val::Int(i) => i.max(0) as usize,
                    _ => 0,
                };
                set!(
                    a,
                    Val::Ref(Obj {
                        class: desc,
                        text: String::new(),
                        items: vec![0i32; n],
                        elem: "int".into(),
                        fields: Box::new(BTreeMap::new())
                    })
                );
                pc += 2;
            }
            0x21 => {
                let n = match get!(b) {
                    Val::Ref(o) => o.items.len() as i32,
                    _ => 0,
                };
                set!(a, Val::Int(n));
                pc += 1;
            }
            0x01 | 0x07 => {
                set!(a, get!(b));
                pc += 1;
            }
            0x02 | 0x08 => {
                let v = get!(*insns.get(pc + 1).unwrap_or(&0) as usize);
                set!(a, v);
                pc += 2;
            }
            0x04 | 0x05 => {
                let v = get!(b);
                set!(a, v);
                pc += if op == 0x04 { 1 } else { 2 };
            }
            0x24 => {
                // filled-new-array
                let ti = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let desc = dex
                    .types
                    .get(ti)
                    .map(|t: &DexType| t.descriptor.clone())
                    .unwrap_or_default();
                let count = (u >> 8) as usize & 0xF;
                let mut items = Vec::new();
                for k in 0..count {
                    items.push(match get!(c + k) {
                        Val::Int(i) => i,
                        _ => 0,
                    });
                }
                set!(
                    a,
                    Val::Ref(Obj {
                        class: desc,
                        text: String::new(),
                        items,
                        elem: "int".into(),
                        fields: Box::new(BTreeMap::new())
                    })
                );
                pc += 3;
            }
            0x44..=0x4D => {
                // aget*
                let arr = get!(b);
                let idx = match get!(c) {
                    Val::Int(i) => i,
                    _ => 0,
                };
                let v = match arr {
                    Val::Ref(o) => o
                        .items
                        .get(idx as usize)
                        .copied()
                        .map(Val::Int)
                        .unwrap_or(Val::Int(0)),
                    _ => Val::Int(0),
                };
                set!(a, v);
                pc += 2;
            }
            0x4B..=0x51 => {
                // aput*
                let val = match get!(b) {
                    Val::Int(i) => i,
                    _ => 0,
                };
                let idx = match get!(c) {
                    Val::Int(i) => i,
                    _ => 0,
                };
                if let Val::Ref(o) = get!(a) {
                    let mut o = o;
                    if let Some(slot) = o.items.get_mut(idx as usize) {
                        *slot = val;
                    }
                    set!(a, Val::Ref(o));
                }
                pc += 2;
            }
            0x90..=0xAF => {
                let x = as_int(&get!(b));
                let y = as_int(&get!(c));
                let r = match op {
                    0x90 => x.wrapping_add(y),
                    0x91 => x.wrapping_sub(y),
                    0x92 => x.wrapping_mul(y),
                    0x93 => {
                        if y == 0 {
                            return Err(ExecError {
                                reason: "división por cero".into(),
                                where_: format!("{}->{}", class, method),
                            });
                        }
                        x / y
                    }
                    0x94 => {
                        if y == 0 {
                            return Err(ExecError {
                                reason: "módulo por cero".into(),
                                where_: format!("{}->{}", class, method),
                            });
                        }
                        x % y
                    }
                    0x95 => x & y,
                    0x96 => x | y,
                    0x97 => x ^ y,
                    0x98 => x ^ y,
                    0x99 => x << (y & 31),
                    0x9A => x >> (y & 31),
                    0x9B => ((x as u32) >> (y & 31)) as i32,
                    _ => 0,
                };
                set!(a, Val::Int(r));
                pc += 2;
            }
            0xB0..=0xCF => {
                let x = as_int(&get!(b));
                let y = as_int(&get!(c));
                let r = match op {
                    0xB1 => x.wrapping_add(y),
                    0xB2 => x.wrapping_sub(y),
                    0xB3 => x.wrapping_mul(y),
                    0xB8 => x ^ y,
                    0xB9 => x << (y & 31),
                    0xBA => x >> (y & 31),
                    0xBB => ((x as u32) >> (y & 31)) as i32,
                    _ => 0,
                };
                set!(a, Val::Int(r));
                pc += 1;
            }
            0xD0..=0xE2 => {
                let x = as_int(&get!(b));
                let lit = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32;
                let r = match op {
                    0xD0 => x.wrapping_add(lit),
                    0xD1 => lit.wrapping_sub(x),
                    0xD2 => x.wrapping_mul(lit),
                    0xD5 => x & lit,
                    0xD6 => x | lit,
                    0xD7 => x ^ lit,
                    0xD8 => x.wrapping_add(lit),
                    0xD9 => lit.wrapping_sub(x),
                    0xDA => x.wrapping_mul(lit),
                    0xDD => x & lit,
                    0xDE => x | lit,
                    0xDF => x ^ lit,
                    0xE0 => x << (lit & 31),
                    0xE1 => x >> (lit & 31),
                    0xE2 => ((x as u32) >> (lit & 31)) as i32,
                    _ => 0,
                };
                set!(a, Val::Int(r));
                pc += 2;
            }
            0x7B => {
                set!(a, Val::Int(as_int(&get!(b)).wrapping_neg()));
                pc += 1;
            }
            0x7C => {
                set!(a, Val::Int(!as_int(&get!(b))));
                pc += 1;
            }
            0x8E => {
                set!(a, Val::Int(as_int(&get!(b)) as u8 as i32));
                pc += 1;
            }
            0x8F => {
                set!(a, Val::Int(as_int(&get!(b)) as i16 as i32));
                pc += 1;
            }
            0x81 => {
                set!(a, Val::Long(as_int(&get!(b)) as i64));
                pc += 1;
            }
            0x84 => {
                set!(a, Val::Int(as_long(&get!(b)) as i32));
                pc += 1;
            }
            0x32..=0x37 => {
                let x = as_int(&get!(a));
                let y = as_int(&get!(b));
                let take = match op {
                    0x32 => x == y,
                    0x33 => x != y,
                    0x34 => x < y,
                    0x35 => x >= y,
                    0x36 => x > y,
                    _ => x <= y,
                };
                let off = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32;
                pc += if take { 2 + off as usize } else { 2 };
            }
            0x38..=0x3D => {
                let x = as_int(&get!(a));
                let take = match op {
                    0x38 => x == 0,
                    0x39 => x != 0,
                    0x3A => x < 0,
                    0x3B => x >= 0,
                    0x3C => x > 0,
                    _ => x <= 0,
                };
                let off = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32;
                pc += if take { 2 + off as usize } else { 2 };
            }
            0x28 => {
                let off = (u as u8) as i8 as i32;
                pc = (pc as i32 + off) as usize;
            }
            0x29 => {
                let off = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32;
                pc = (pc as i32 + off) as usize;
            }
            0x2A => {
                let off = *insns.get(pc + 1).unwrap_or(&0) as i16 as i32
                    | ((*insns.get(pc + 2).unwrap_or(&0) as i16 as i32) << 16);
                pc = (pc as i32 + off) as usize;
            }
            0x6E..=0x72 | 0x74..=0x78 => {
                let midx = *insns.get(pc + 1).unwrap_or(&0) as usize;
                let Some(m) = dex.methods.get(midx) else {
                    return Err(ExecError {
                        reason: "método no encontrado".into(),
                        where_: format!("{}->{}", class, method),
                    });
                };
                let (nargs, base) = if op <= 0x72 {
                    // 35c: A|G|op BBBB -> A = arg count (u>>12), G = 1st reg (u&0xF)
                    (((u >> 12) & 0xF) as usize, (u & 0xF) as usize)
                } else {
                    // 3rc: AA|op BBBB -> AA = arg count (u>>8), 1st reg = u&0xF
                    ((u >> 8) as usize, (u & 0xF) as usize)
                };
                let mut args: Vec<Val> = Vec::with_capacity(nargs);
                for k in 0..nargs {
                    args.push(get!(base + k));
                }
                let (rc, rn) = (m.class_name.clone(), m.name.clone());
                let res = call(dex, &rc, &rn, &args, st)?;
                set!(a, res.clone());
                last = Some(res);
                pc += 3;
            }
            0x1C | 0x1F => {
                // const-class / check-cast: do not change the value
                pc += 2;
            }
            0x20 => {
                // instance-of: assumed false (no class hierarchy model)
                set!(a, Val::Int(0));
                pc += 2;
            }
            _ => {
                // Instruction not emulated: stops with the exact reason.
                return Err(ExecError {
                    reason: format!("opcode 0x{:02X} no emulado", op),
                    where_: format!("{}->{} @{}", class, method, pc),
                });
            }
        }
    }
    Ok(last.unwrap_or(Val::Null))
}

/// Converts a value to `i32` for arithmetic.
fn as_int(v: &Val) -> i32 {
    match v {
        Val::Int(i) => *i,
        Val::Long(l) => *l as i32,
        Val::Null => 0,
        Val::Ref(o) => o.items.first().copied().unwrap_or(0),
    }
}

/// Converts a value to `i64`.
fn as_long(v: &Val) -> i64 {
    match v {
        Val::Int(i) => *i as i64,
        Val::Long(l) => *l,
        Val::Null => 0,
        Val::Ref(o) => o.items.first().copied().unwrap_or(0) as i64,
    }
}

/// Execute a call: first the emulable APIs, then the DEX itself.
fn call(
    dex: &DexFile,
    class: &str,
    method: &str,
    args: &[Val],
    st: &mut ExecState,
) -> Result<Val, ExecError> {
    // --- Platform APIs that can be emulated -------------------------
    match (class, method) {
        ("java/lang/String", "length") => {
            return Ok(Val::Int(text(args, 0).chars().count() as i32));
        }
        ("java/lang/String", "isEmpty") => {
            return Ok(Val::Int(text(args, 0).is_empty() as i32));
        }
        ("java/lang/String", "charAt") => {
            let s: Vec<char> = text(args, 0).chars().collect();
            let i = args.get(1).map(as_int).unwrap_or(0) as usize;
            return Ok(Val::Int(s.get(i).map(|c| *c as i32).unwrap_or(0)));
        }
        ("java/lang/String", "substring") => {
            let s: Vec<char> = text(args, 0).chars().collect();
            let start = args.get(1).map(as_int).unwrap_or(0) as usize;
            let end = if args.len() > 2 {
                as_int(&args[2]) as usize
            } else {
                s.len()
            };
            // `s.get(rango)` returns `Option<&[char]>`: slicing is done on
            // the `char` vector, not the original string (`substring` indices
            // are `char` indices, not byte indices: with emojis or
            // accents, cut by bytes, part the character in the middle).
            let sub: String = s
                .get(start.min(s.len())..end.min(s.len()))
                .map(|trozo| trozo.iter().collect::<String>())
                .unwrap_or_default();
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: sub,
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "indexOf") => {
            let hay = text(args, 0);
            let needle = text(args, 1);
            return Ok(Val::Int(match hay.find(&needle) {
                Some(p) => hay[..p].chars().count() as i32,
                None => -1,
            }));
        }
        ("java/lang/String", "toLowerCase") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: text(args, 0).to_lowercase(),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "trim") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: text(args, 0).trim().to_string(),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "concat") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: format!("{}{}", text(args, 0), text(args, 1)),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "toCharArray") => {
            let s: Vec<char> = text(args, 0).chars().collect();
            let items: Vec<i32> = s.iter().map(|c| *c as i32).collect();
            return Ok(Val::Ref(Obj {
                class: "[C".into(),
                text: String::new(),
                items,
                elem: "char".into(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "getBytes") => {
            let s = text(args, 0);
            let items: Vec<i32> = s.bytes().map(|b| b as i32).collect();
            return Ok(Val::Ref(Obj {
                class: "[B".into(),
                text: String::new(),
                items,
                elem: "byte".into(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "valueOf") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: text(args, 0),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/String", "equals") => {
            return Ok(Val::Int((text(args, 0) == text(args, 1)) as i32));
        }
        ("java/lang/String", "<init>") => {
            return Ok(Val::Null);
        }
        ("java/lang/StringBuilder", "<init>") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.StringBuilder".into(),
                text: String::new(),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/StringBuilder", "append") => {
            let mut acc = match args.first() {
                Some(Val::Ref(o)) => o.text.clone(),
                _ => String::new(),
            };
            acc.push_str(&text(args, 0));
            return Ok(Val::Ref(Obj {
                class: "java.lang.StringBuilder".into(),
                text: acc,
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/StringBuilder", "toString") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: text(args, 0),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/Math", "abs") => return Ok(Val::Int(as_int(&args[0]).abs())),
        ("java/lang/Math", "max") => {
            return Ok(Val::Int(
                as_int(&args[0]).max(args.get(1).map(as_int).unwrap_or(0)),
            ));
        }
        ("java/lang/Math", "min") => {
            return Ok(Val::Int(
                as_int(&args[0]).min(args.get(1).map(as_int).unwrap_or(0)),
            ));
        }
        ("java/lang/Integer", "parseInt") => {
            let s = text(args, 0);
            let v = s.trim().parse::<i32>().map_err(|_| ExecError {
                reason: format!("Integer.parseInt(\"{}\") no numérico", s),
                where_: "java.lang.Integer.parseInt".into(),
            })?;
            return Ok(Val::Int(v));
        }
        ("java/lang/Integer", "toString") => {
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: as_int(&args[0]).to_string(),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        ("java/lang/Character", "toString") => {
            let ch = char::from_u32(as_int(&args[0]) as u32).unwrap_or('\u{FFFD}');
            return Ok(Val::Ref(Obj {
                class: "java.lang.String".into(),
                text: ch.to_string(),
                items: vec![],
                elem: String::new(),
                fields: Box::new(BTreeMap::new()),
            }));
        }
        _ => {}
    }
    // --- If the method is in the DEX, it is interpreted -----------------------
    if dex.classes.iter().any(|c| c.class_name == class) {
        st.depth += 1;
        let r = exec_method(dex, class, method, args, st);
        st.depth -= 1;
        return r;
    }
    Err(ExecError {
        reason: format!("API no emulada: {}->{}", class, method),
        where_: format!("{}->{}", class, method),
    })
}

/// Text of an argument (String or number).
fn text(args: &[Val], i: usize) -> String {
    match args.get(i) {
        Some(Val::Ref(o)) => o.text.clone(),
        Some(Val::Int(v)) => v.to_string(),
        Some(Val::Long(v)) => v.to_string(),
        _ => String::new(),
    }
}

// ========================================================================= //
// 7) JSON REPORT of all of the above
// ========================================================================= //

/// Complete deep RE report for an APK.
///
/// `apk_bytes` are the APK bytes; `dexes` are the already-parsed DEXs (with their
/// name so they can be located).
pub fn deep_report(
    apk_bytes: &[u8],
    assets: &[(String, Vec<u8>)],
    dexes: &[(String, DexFile)],
) -> Value {
    let mut xrefs: Vec<StringXref> = Vec::new();
    let mut paths: BTreeMap<String, usize> = BTreeMap::new();
    let mut decryptors: Vec<DecryptorCandidate> = Vec::new();
    let asset_rows = asset_reports(assets);
    for (name, dex) in dexes {
        xrefs.extend(string_xrefs(dex, name));
        for p in rest_paths(dex) {
            *paths.entry(p.path).or_insert(0) += p.refs;
        }
        decryptors.extend(decryptor_candidates(dex));
    }
    // Paths: reconstructed from aggregate count
    let mut path_rows: Vec<RestPath> = Vec::new();
    for (path, refs) in paths {
        let segs: Vec<&str> = path.split('/').collect();
        let params = segs
            .iter()
            .filter(|s| s.starts_with('{') && s.ends_with('}'))
            .map(|s| s.trim_matches(|c| c == '{' || c == '}').to_string())
            .collect();
        path_rows.push(RestPath {
            family: segs.first().copied().unwrap_or("").to_string(),
            path,
            params,
            refs,
        });
    }
    path_rows.sort_by(|a, b| a.path.cmp(&b.path));

    json!({
        "assets": asset_rows,
        "pins": pin_report(assets, apk_bytes),
        "rest_paths": path_rows,
        "decryptors": decryptors,
        "xrefs": xrefs,
        "resumen": {
            "xrefs": xrefs.len(),
            "rest_paths": path_rows.len(),
            "decryptors": decryptors.len(),
            "decryptors_reales": decryptors.iter().filter(|d| d.kind == "string_decryptor").count(),
            "assets_cifrados": asset_rows.iter().filter(|a| a.looks_encrypted).count(),
        }
    })
}

/// Index of strings by class (for quick searches in the UI).
pub fn string_index(dex: &DexFile) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for class in &dex.classes {
        let mut names: Vec<String> = Vec::new();
        for m in class
            .direct_methods
            .iter()
            .chain(class.virtual_methods.iter())
        {
            let Some(code) = m.code.as_ref() else {
                continue;
            };
            for sidx in const_string_indexes(&code.insns) {
                if let Some(s) = dex.strings.get(sidx as usize) {
                    names.push(s.clone());
                }
            }
        }
        names.sort();
        names.dedup();
        out.insert(class.class_name.clone(), names);
    }
    out
}

// ========================================================================= //
// DISPATCH: CLI + MCP tool
// ========================================================================= //

/// Load an APK from disk.
///
/// Returns the raw bytes (to read the signature block), the assets, the
/// DEXs already parsed and the list of DEXs that **could not** be parsed (so as not to
/// silence a failure: a broken DEX is a fact, not a detail).
pub fn cargar_apk(
    ruta: &str,
) -> Result<
    (
        Vec<u8>,
        Vec<(String, Vec<u8>)>,
        Vec<(String, DexFile)>,
        Vec<String>,
    ),
    String,
> {
    let bundle = crate::apk_deobfuscator::open_bundle(ruta)?;
    let raw = std::fs::read(ruta).map_err(|e| format!("no se pudo leer {ruta}: {e}"))?;
    let mut dexes = Vec::new();
    let mut fallos = Vec::new();
    for (nombre, bytes) in &bundle.dex_files {
        match DexFile::parse(bytes) {
            Ok(d) => dexes.push((nombre.clone(), d)),
            Err(e) => fallos.push(format!("{nombre}: {e}")),
        }
    }
    Ok((raw, bundle.assets, dexes, fallos))
}

/// Complete report for an APK (same as [`deep_report`]).
pub fn analizar_apk(ruta: &str) -> Result<Value, String> {
    let (raw, assets, dexes, fallos) = cargar_apk(ruta)?;
    let mut informe = deep_report(&raw, &assets, &dexes);
    informe["apk"] = json!({
        "ruta": ruta,
        "sha256": sha256_hex(&raw),
        "bytes": raw.len(),
        "dex_parseados": dexes.len(),
    });
    if !fallos.is_empty() {
        informe["dex_fallidos"] = json!(fallos);
    }
    Ok(informe)
}

/// Dispatches the MCP tool and CLI subcommand.
///
/// Actions:
/// * `analizar` — full report (xrefs, REST routes, asset entropy,
/// pins and decoders). It is the default one.
/// * `rutas` — REST route inventory only.
/// * `pins` — declared pins and which ones are server pins only.
/// * `descifradores` — string decryptor candidates only.
/// * `xrefs` — xrefs whose string contains `buscar` (empty = all).
pub fn dispatch(args: &Value) -> Value {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    // Both "accion" and "action" are accepted: the MCP tool declares the first.
    let accion = {
        let a = s("accion");
        if a.is_empty() {
            s("action")
        } else {
            a
        }
    };
    let ruta = s("ruta");
    if ruta.is_empty() {
        return json!({"ok": false, "error": "the APK path is missing"});
    }
    let (raw, assets, dexes, fallos) = match cargar_apk(&ruta) {
        Ok(t) => t,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    let informe = deep_report(&raw, &assets, &dexes);
    match accion.as_str() {
        "analizar" | "" => {
            let mut completo = informe;
            completo["apk"] = json!({
                "ruta": ruta,
                "sha256": sha256_hex(&raw),
                "bytes": raw.len(),
                "dex_parseados": dexes.len(),
            });
            if !fallos.is_empty() {
                completo["dex_fallidos"] = json!(fallos);
            }
            json!({"ok": true, "informe": completo})
        }
        "rutas" => json!({"ok": true, "rutas": informe["rest_paths"]}),
        "pins" => json!({
            "ok": true,
            "pins": informe["pins"],
            "server_pins": informe["pins"]["server_pins"],
        }),
        "descifradores" => json!({"ok": true, "descifradores": informe["decryptors"]}),
        "xrefs" => {
            let buscar = s("buscar").to_lowercase();
            let todos = informe["xrefs"].as_array().cloned().unwrap_or_default();
            let filtrados: Vec<Value> = todos
                .iter()
                .filter(|x| {
                    let texto = x["string"].as_str().unwrap_or("").to_lowercase();
                    buscar.is_empty() || texto.contains(&buscar)
                })
                .cloned()
                .collect();
            json!({
                "ok": true,
                "total": informe["resumen"]["xrefs"],
                "coincidencias": filtrados.len(),
                "xrefs": filtrados,
            })
        }
        otra => json!({"ok": false, "error": format!("acción desconocida: {otra}")}),
    }
}

// ========================================================================= //
// 12) VALIDATED DALVIK DECODER AND SELF-CALIBRATION
// ========================================================================= //
//
// WHY ANOTHER DECODER
// -------------------------
// `dex_decompile::instruction_width` and `apk_deobfuscator::instruction_width`
// set **`"10t" => 2`** (two code units) for `goto`. Dalvik's `goto`
// occupies **ONE** unit (byte 1 = signed offset).  Measured on a real APK
// (36,248 classes, 323,861 methods):
//
//   | `goto` width    | jump targets landing on an instruction boundary             |
//   |-----------------|-------------------------------------------------------------|
//   | 2 (repo table)  | 109,616 / 171,226  = 63.4%                                  |
//   | 1 (correct)     | 183,049 / 183,049  = 100.0%                                 |
//
// With the wrong width, everything after a `goto` is attributed to the
// wrong instruction: strings, xrefs and calls come out messy.
//
// Two other measured bugs in `apk_deobfuscator::decode_insn`:
//   - `new-array`/`instance-of` (format 22c) read the type index from
//     `unit2`; the index is in **`unit1`**.
//   - `iget`/`iput` (format 22c) read the field index from `unit2`; it is in
//     **`unit1`**.
//
// And in `35c` the repo swaps arg count and register `G`
// (`argc = unit0>>8`, `g = unit0>>12`); correct is `argc = unit0>>12`
// (bits 12-15) and `G = unit0>>8` (bits 8-11). Measured: with the method
// index in `unit1`, the **callee signature matches in 100.0%** of the
// 88,600 invocations with arguments; with `unit2`, in 39.3%.
//
// MEASURED CONVENTIONS (see `docs/RE_GASTO_DATOS_JAZZTEL.md` §E.3)
// ----------------------------------------------------------------
//   12x, 11n, 22t, 22s, 22c : A = bits 8-11, B = bits 12-15
//   23x                     : A = 8 bits (byte1), B = byte2, C = byte3
// 22b: literal in the HIGH byte of unit1, register B in the LOW
//   22c                     : index (type/field/method) in unit1
//   35c                     : method index in unit1, register word in unit2,
//                             arg count in bits 12-15 of unit0
// 10t : ONE unit, signed offset in byte 1 of unit0
//
// STATUS: this block is **self-verifying** (`audit_decode`) and does not
// depends on the repo tables being correct: if someone changes them,
// the audit says it instead of producing silent garbage.

/// **Measured** width of a Dalvik instruction, in 16-bit units.
///
/// Only difference from `dex_decompile::instruction_width` (which is also
/// `pub`): here `goto` (0x28, format 10t) takes **1** unit, not 2.
pub fn dalvik_width(op: u8) -> usize {
    match crate::dex_decompile::opcode_info(op).1 {
        "10x" | "12x" | "11n" | "11x" => 1,
        // MEASURED: `goto` (10t) takes ONE unit; the repo has 2.
        "10t" => 1,
        "20t" | "20bc" | "22x" | "21t" | "21s" | "21h" | "21c" | "23x" | "22b" | "22t" | "22s"
        | "22c" => 2,
        "30t" | "32x" | "31i" | "31t" | "31c" | "35c" | "3rc" => 3,
        "45cc" | "4rcc" => 4,
        "51l" => 5,
        _ => 1,
    }
}

/// A Dalvik instruction decoded with the measured conventions.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DecodedInsn {
    /// Offset in 16-bit code units inside `code_item`.
    pub offset: u32,
    /// Opcode (low byte of the first code unit).
    pub opcode: u8,
    /// Mnemonic (`invoke-static`, `aget-char`...).
    pub mnemonic: String,
    /// Instruction format (`35c`, `22b`...).
    pub format: String,
    /// Width in code units.
    pub width: u32,
    /// Operand A.
    pub a: i64,
    /// Operand B.
    pub b: i64,
    /// Operand C.
    pub c: i64,
    /// Immediate literal (const, lit8, lit16...).
    pub literal: i64,
    /// Referenced index (string, type, field, method).
    pub ref_index: u32,
    /// Jump destination (absolute offset in code units), if any.
    pub branch_target: Option<i64>,
    /// Argument registers of an `invoke` (35c/3rc).
    pub regs: Vec<u8>,
    /// `true` if this is a data payload and not an instruction.
    pub is_payload: bool,
}

/// Decodes a complete `code_item`, including payloads.
///
/// Unlike the repo disassemblers, here the widths and
/// Operand conventions are the **measurements**, not the assumed ones.
pub fn decode_code(insns: &[u16]) -> Vec<DecodedInsn> {
    let mut out: Vec<DecodedInsn> = Vec::new();
    let mut i = 0usize;
    while i < insns.len() {
        let u0 = insns[i];
        let op = (u0 & 0xff) as u8;
        // --- payloads (nop with ident 0x0100/0x0200/0x0300) --------------- //
        if op == 0x00 && (u0 >> 8) != 0 {
            let ident = u0 >> 8;
            let w = match ident {
                0x01 => 4 + 2 * insns.get(i + 1).copied().unwrap_or(0) as usize,
                0x02 => 2 + 4 * insns.get(i + 1).copied().unwrap_or(0) as usize,
                0x03 => {
                    let ew = insns.get(i + 1).copied().unwrap_or(1) as usize;
                    let count = insns.get(i + 2).copied().unwrap_or(0) as usize
                        | ((insns.get(i + 3).copied().unwrap_or(0) as usize) << 16);
                    4 + count.saturating_mul(ew).div_ceil(2)
                }
                _ => 1,
            };
            out.push(DecodedInsn {
                offset: i as u32,
                opcode: op,
                mnemonic: "payload".to_string(),
                format: "payload".to_string(),
                width: w as u32,
                is_payload: true,
                ..Default::default()
            });
            i += w;
            continue;
        }
        let (mnem, fmt) = crate::dex_decompile::opcode_info(op);
        let w = dalvik_width(op);
        let u1 = insns.get(i + 1).copied().unwrap_or(0);
        let u2 = insns.get(i + 2).copied().unwrap_or(0);
        let mut ins = DecodedInsn {
            offset: i as u32,
            opcode: op,
            mnemonic: mnem.to_string(),
            format: fmt.to_string(),
            width: w as u32,
            ..Default::default()
        };
        match fmt {
            "10t" => {
                // The signed offset goes in byte 1 of the FIRST code unit.
                let delta = (((u0 >> 8) & 0xff) as u8 as i8) as i64;
                ins.branch_target = Some(i as i64 + delta);
            }
            "20t" => ins.branch_target = Some(i as i64 + (u1 as i16) as i64),
            "30t" => {
                let delta = (((u2 as u32) << 16 | u1 as u32) as i32) as i64;
                ins.branch_target = Some(i as i64 + delta);
            }
            "21t" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.branch_target = Some(i as i64 + (u1 as i16) as i64);
            }
            "31t" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                let delta = (((u2 as u32) << 16 | u1 as u32) as i32) as i64;
                ins.branch_target = Some(i as i64 + delta);
            }
            "12x" => {
                ins.a = ((u0 >> 8) & 0x0f) as i64;
                ins.b = ((u0 >> 12) & 0x0f) as i64;
            }
            "11n" => {
                ins.a = ((u0 >> 8) & 0x0f) as i64;
                ins.literal = (((u0 >> 12) & 0x0f) as u8 as i8) as i64;
            }
            "11x" => ins.a = ((u0 >> 8) & 0xff) as i64,
            "21s" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.literal = (u1 as i16) as i64;
            }
            "21h" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.literal = ((u1 as i16) as i64) << 16;
            }
            "21c" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.ref_index = u1 as u32;
            }
            "22c" => {
                // MEASURED: index is on unit1 (not unit2).
                ins.a = ((u0 >> 8) & 0x0f) as i64;
                ins.b = ((u0 >> 12) & 0x0f) as i64;
                ins.ref_index = u1 as u32;
            }
            "23x" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.b = ((u1 >> 8) & 0xff) as i64;
                ins.c = (u1 & 0xff) as i64;
            }
            "22b" => {
                // MEASURED: literal in the HIGH byte, register B in the LOW.
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.b = (u1 & 0xff) as i64;
                ins.literal = (((u1 >> 8) & 0xff) as u8 as i8) as i64;
            }
            "22t" => {
                ins.a = ((u0 >> 8) & 0x0f) as i64;
                ins.b = ((u0 >> 12) & 0x0f) as i64;
                ins.branch_target = Some(i as i64 + (u1 as i16) as i64);
            }
            "22s" => {
                ins.a = ((u0 >> 8) & 0x0f) as i64;
                ins.b = ((u0 >> 12) & 0x0f) as i64;
                ins.literal = (u1 as i16) as i64;
            }
            "22x" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.b = u1 as i64;
            }
            "31i" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.literal = (((u2 as u32) << 16 | u1 as u32) as i32) as i64;
            }
            "31c" => {
                ins.a = ((u0 >> 8) & 0xff) as i64;
                ins.ref_index = (u2 as u32) << 16 | u1 as u32;
            }
            "35c" => {
                // MEASURED: arg count in bits 12-15, G in bits 8-11,
                // method index in unit1, register word in unit2.
                let cnt = ((u0 >> 12) & 0x0f) as usize;
                let g = ((u0 >> 8) & 0x0f) as u8;
                ins.a = cnt as i64;
                ins.ref_index = u1 as u32;
                let mut regs: Vec<u8> = Vec::with_capacity(cnt);
                for k in 0..cnt.min(max_regs()) {
                    regs.push(((u2 >> (4 * k)) & 0x0f) as u8);
                }
                if cnt > 4 {
                    regs.push(g);
                }
                ins.regs = regs;
            }
            "3rc" => {
                let cnt = ((u0 >> 8) & 0xff) as usize;
                ins.a = cnt as i64;
                ins.ref_index = u1 as u32;
                ins.b = (u2 & 0xff) as i64;
            }
            _ => {}
        }
        out.push(ins);
        i += w;
    }
    out
}

/// Decryption audit result of a DEX pool.
///
/// The three invariants are **independent** of each other and each one detects a
/// distinct class of bug in the opcode tables:
///
/// 1. `encaje_bloques`: widths sum to exactly `insns_size`.
/// 2. `alineacion_saltos`: every jump target is the start of an instruction.
/// 3. `encaje_firmas`: an `invoke` arg count matches the signature
/// of the invoked method (counting the receiver and wide parameters).
#[derive(Debug, Clone, Default, Serialize)]
pub struct DecodeAudit {
    /// Analyzed `code_item`s.
    pub code_blocks: u64,
    /// `code_item`s whose widths sum to exactly `insns_size`.
    pub blocks_exactos: u64,
    /// Conditional and unconditional jumps found.
    pub branches_total: u64,
    /// Jumps whose destination is the beginning of an instruction.
    pub branches_on_boundary: u64,
    /// Invocations with known argument count.
    pub invokes: u64,
    /// Invocations whose number of arguments coincides with the callee's signature.
    pub invokes_firma_ok: u64,
    /// `branches_on_boundary / branches_total` (0.0 if no jumps).
    pub alineacion_saltos: f64,
    /// `blocks_exactos / code_blocks`.
    pub encaje_bloques: f64,
    /// `invokes_firma_ok / invokes`.
    pub encaje_firmas: f64,
    /// `ok` if all three ratios pass the threshold; If not, the reason.
    pub veredicto: String,
}

/// Audits decoding of one or more DEX files.
///
/// It is the **self-test** of the engine: if someone touches the opcode tables (or if
/// the DEX uses an exotic variant), the audit says so instead of the
/// analysis silently produces garbage.
pub fn audit_decode(dexes: &[&DexFile]) -> DecodeAudit {
    let mut a = DecodeAudit::default();
    for dex in dexes {
        for class in &dex.classes {
            for m in class
                .direct_methods
                .iter()
                .chain(class.virtual_methods.iter())
            {
                let Some(code) = m.code.as_ref() else {
                    continue;
                };
                let decoded = decode_code(&code.insns);
                a.code_blocks += 1;
                let total: usize = decoded.iter().map(|i| i.width as usize).sum();
                if total == code.insns.len() {
                    a.blocks_exactos += 1;
                }
                let starts: std::collections::HashSet<u32> =
                    decoded.iter().map(|i| i.offset).collect();
                for ins in &decoded {
                    if let Some(t) = ins.branch_target {
                        a.branches_total += 1;
                        if t >= 0 && starts.contains(&(t as u32)) {
                            a.branches_on_boundary += 1;
                        }
                    }
                }
                for ins in &decoded {
                    if !matches!(
                        ins.mnemonic.as_str(),
                        "invoke-virtual"
                            | "invoke-super"
                            | "invoke-direct"
                            | "invoke-static"
                            | "invoke-interface"
                    ) {
                        continue;
                    }
                    // The number of arguments is only defined in 35c/3rc.
                    if ins.format != "35c" && ins.format != "3rc" {
                        continue;
                    }
                    a.invokes += 1;
                    let Some(md) = dex.methods.get(ins.ref_index as usize) else {
                        continue;
                    };
                    let Some(proto) = dex.protos.get(md.proto_idx as usize) else {
                        continue;
                    };
                    let mut expected: i64 = if ins.mnemonic == "invoke-static" {
                        0
                    } else {
                        1
                    };
                    for p in &proto.parameters {
                        expected += if p.starts_with('J') || p.starts_with('D') {
                            2
                        } else {
                            1
                        };
                    }
                    if ins.a == expected {
                        a.invokes_firma_ok += 1;
                    }
                }
            }
        }
    }
    a.alineacion_saltos = ratio(a.branches_on_boundary, a.branches_total);
    a.encaje_bloques = ratio(a.blocks_exactos, a.code_blocks);
    a.encaje_firmas = ratio(a.invokes_firma_ok, a.invokes);
    let mut motivos: Vec<String> = Vec::new();
    if a.encaje_bloques < audit_min_ratio() {
        motivos.push(format!(
            "anchuras: sólo encajan {:.2} % de los bloques",
            a.encaje_bloques * 100.0
        ));
    }
    if a.alineacion_saltos < audit_min_ratio() {
        motivos.push(format!(
            "saltos: sólo el {:.2} % cae en una frontera de instrucción",
            a.alineacion_saltos * 100.0
        ));
    }
    if a.encaje_firmas < audit_min_ratio() {
        motivos.push(format!(
            "firmas: sólo el {:.2} % coincide con la firma del callee",
            a.encaje_firmas * 100.0
        ));
    }
    a.veredicto = if motivos.is_empty() {
        "ok".to_string()
    } else {
        format!("degradado: {}", motivos.join("; "))
    };
    a
}

fn ratio(num: u64, den: u64) -> f64 {
    if den == 0 {
        return 1.0;
    }
    num as f64 / den as f64
}

/// A basic block of the control graph.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BasicBlock {
    /// Offset of the first code unit in the block.
    pub inicio: u32,
    /// Offset of the last code unit in the block.
    pub fin: u32,
    /// Number of instructions in the block.
    pub n_insns: u32,
    /// Successor offsets (jumps and fallthrough).
    pub successors: Vec<i64>,
}

/// Builds the control-flow graph (CFG) of a `code_item`.
///
/// It is the basis for detecting **flow flattening**: a flattened method is
/// a single loop with a huge `switch`, i.e. many blocks that only
/// They connect with the dispatcher block.
pub fn build_cfg(insns: &[u16]) -> Vec<BasicBlock> {
    let decoded = decode_code(insns);
    if decoded.is_empty() {
        return Vec::new();
    }
    let mut leaders: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    leaders.insert(0);
    for ins in &decoded {
        if let Some(t) = ins.branch_target {
            if t >= 0 {
                leaders.insert(t as u32);
            }
        }
        let condicional = matches!(ins.opcode, 0x32..=0x3d);
        let incondicional = ins.opcode == 0x28 || ins.opcode == 0x29 || ins.opcode == 0x2a;
        let termina = ins.mnemonic.starts_with("return") || ins.mnemonic == "throw";
        if (condicional || incondicional) && !termina {
            let siguiente = ins.offset + ins.width;
            if siguiente < (decoded.last().map(|x| x.offset + x.width).unwrap_or(0)) {
                leaders.insert(siguiente);
            }
        }
    }
    let mut bloques: Vec<BasicBlock> = Vec::new();
    let mut actual: Option<BasicBlock> = None;
    for ins in &decoded {
        let es_lider = leaders.contains(&ins.offset);
        if es_lider {
            if let Some(b) = actual.take() {
                bloques.push(b);
            }
            actual = Some(BasicBlock {
                inicio: ins.offset,
                fin: ins.offset + ins.width,
                n_insns: 1,
                successors: Vec::new(),
            });
        } else if let Some(b) = actual.as_mut() {
            b.fin = ins.offset + ins.width;
            b.n_insns += 1;
        }
    }
    if let Some(b) = actual.take() {
        bloques.push(b);
    }
    // Successors: those of the last instruction of each block.
    let por_offset: std::collections::HashMap<u32, usize> = bloques
        .iter()
        .enumerate()
        .map(|(i, b)| (b.inicio, i))
        .collect();
    for (bi, b) in bloques.iter_mut().enumerate() {
        let ultimo = decoded
            .iter()
            .find(|i| i.offset + i.width == b.fin)
            .or_else(|| decoded.iter().find(|i| i.offset == b.inicio));
        let Some(ultimo) = ultimo else { continue };
        if let Some(t) = ultimo.branch_target {
            b.successors.push(t);
            let condicional = matches!(ultimo.opcode, 0x32..=0x3d);
            if condicional {
                let siguiente = ultimo.offset + ultimo.width;
                if por_offset.contains_key(&siguiente) {
                    b.successors.push(siguiente as i64);
                }
            }
        } else if !ultimo.mnemonic.starts_with("return") && ultimo.mnemonic != "throw" {
            let siguiente = ultimo.offset + ultimo.width;
            if por_offset.contains_key(&siguiente) {
                b.successors.push(siguiente as i64);
            }
        }
        let _ = bi;
    }
    bloques
}

/// A conditional branch whose condition can be resolved at parse time.
///
/// It is the trace of an **opaque predicate**: a condition that the obfuscator
/// guarantees that it is always true or always false, and whose only role is
/// hide the real flow behind dead code.
#[derive(Debug, Clone, Default, Serialize)]
pub struct OpaqueBranch {
    /// Branch offset.
    pub offset: u32,
    /// Branch mnemonic (`if-eq`, `if-lt`...).
    pub kind: String,
    /// Constant value to which the condition is reduced (1 = taken, 0 = not).
    pub valor: i64,
    /// `true` if the branch is always taken.
    pub taken: bool,
    /// The two sides of the comparison, already evaluated.
    pub texto: String,
}

/// Detects opaque predicates by **propagation of constants** within each
/// basic block.
///
/// Covers the most common integer arithmetic operations (those used by
/// obfuscators to hide constants: MBA, masked `xor`, shifts...).
pub fn opaque_branches(insns: &[u16]) -> Vec<OpaqueBranch> {
    let decoded = decode_code(insns);
    let mut out: Vec<OpaqueBranch> = Vec::new();
    let mut consts: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for ins in &decoded {
        match ins.opcode {
            0x12 | 0x13 | 0x14 | 0x15 => {
                consts.insert(ins.a, ins.literal);
            }
            0x01 => {
                // move vA, vB
                if let Some(v) = consts.get(&ins.b).copied() {
                    consts.insert(ins.a, v);
                } else {
                    consts.remove(&ins.a);
                }
            }
            0x07 => {
                // move-object: not a constant integer
                consts.remove(&ins.a);
            }
            0xb0..=0xcf => {
                // 2addr arithmetic: vA = vA op vB
                if let (Some(x), Some(y)) =
                    (consts.get(&ins.a).copied(), consts.get(&ins.b).copied())
                {
                    if let Some(r) = eval_2addr(ins.opcode, x, y) {
                        consts.insert(ins.a, r);
                        continue;
                    }
                }
                consts.remove(&ins.a);
            }
            0x90..=0xaf => {
                // 23x arithmetic: vA = vB op vC
                if let (Some(x), Some(y)) =
                    (consts.get(&ins.b).copied(), consts.get(&ins.c).copied())
                {
                    if let Some(r) = eval_2addr(ins.opcode - 0x90, x, y) {
                        consts.insert(ins.a, r);
                        continue;
                    }
                }
                consts.remove(&ins.a);
            }
            0xd0..=0xd7 => {
                // lit16 arithmetic: vA = vB op #lit
                if let Some(x) = consts.get(&ins.b).copied() {
                    let y = ins.literal;
                    let kind = ins.opcode - 0xd0;
                    let r: Option<i64> = if kind == 1 {
                        Some(y - x)
                    } else {
                        eval_2addr(kind, x, y)
                    };
                    if let Some(r) = r {
                        consts.insert(ins.a, r);
                        continue;
                    }
                }
                consts.remove(&ins.a);
            }
            0xd8..=0xe2 => {
                // lit8 arithmetic: vA = vB op #lit
                if let Some(x) = consts.get(&ins.b).copied() {
                    let y = ins.literal;
                    let kind = ins.opcode - 0xd8;
                    let r: Option<i64> = if kind == 1 {
                        Some(y - x)
                    } else {
                        eval_2addr(kind, x, y)
                    };
                    if let Some(r) = r {
                        consts.insert(ins.a, r);
                        continue;
                    }
                }
                consts.remove(&ins.a);
            }
            0x32..=0x37 => {
                // if-eq/ne/lt/ge/gt/le vA, vB
                if let (Some(x), Some(y)) =
                    (consts.get(&ins.a).copied(), consts.get(&ins.b).copied())
                {
                    let taken = match ins.opcode {
                        0x32 => x == y,
                        0x33 => x != y,
                        0x34 => x < y,
                        0x35 => x >= y,
                        0x36 => x > y,
                        _ => x <= y,
                    };
                    out.push(OpaqueBranch {
                        offset: ins.offset,
                        kind: ins.mnemonic.clone(),
                        valor: if taken { 1 } else { 0 },
                        taken,
                        texto: format!(
                            "{} vs {} => {}",
                            x,
                            y,
                            if taken {
                                "siempre se toma"
                            } else {
                                "nunca se toma"
                            }
                        ),
                    });
                }
            }
            0x38..=0x3d => {
                // if-eqz/nez/ltz/gez/gtz/lez vAA
                if let Some(x) = consts.get(&ins.a).copied() {
                    let taken = match ins.opcode {
                        0x38 => x == 0,
                        0x39 => x != 0,
                        0x3a => x < 0,
                        0x3b => x >= 0,
                        0x3c => x > 0,
                        _ => x <= 0,
                    };
                    out.push(OpaqueBranch {
                        offset: ins.offset,
                        kind: ins.mnemonic.clone(),
                        valor: if taken { 1 } else { 0 },
                        taken,
                        texto: format!(
                            "{} => {}",
                            x,
                            if taken {
                                "siempre se toma"
                            } else {
                                "nunca se toma"
                            }
                        ),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Evaluates a 2-operand integer operation with the Dalvik opcode table.
///
/// `kind` follows the numbering of `add-int` (0), `sub-int` (1), `mul-int` (2),
/// `div-int` (3), `rem-int` (4), `and-int` (5), `or-int` (6), `xor-int` (7),
/// `shl-int` (8), `shr-int` (9), `ushr-int` (10).
fn eval_2addr(kind: u8, x: i64, y: i64) -> Option<i64> {
    let r = match kind {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => x.wrapping_mul(y),
        3 => {
            if y == 0 {
                return None;
            }
            x.wrapping_div(y)
        }
        4 => {
            if y == 0 {
                return None;
            }
            x.wrapping_rem(y)
        }
        5 => x & y,
        6 => x | y,
        7 => x ^ y,
        8 => x.wrapping_shl((y & 0x1f) as u32),
        9 => x.wrapping_shr((y & 0x1f) as u32),
        10 => ((x as u32).wrapping_shr((y & 0x1f) as u32)) as i64,
        _ => return None,
    };
    Some(r as i32 as i64)
}

// ========================================================================= //
// TESTS
// ========================================================================= //

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dex_decompile::{
        DexClassDef, DexCode, DexEncodedField, DexEncodedMethod, DexField, DexMethod,
    };

    /// Synthetic DEX: no bytes, just the tables used by the module.
    fn dex_minimo() -> DexFile {
        DexFile {
            bytes: Vec::new(),
            version: "035".to_string(),
            checksum: 0,
            checksum_valid: false,
            signature: String::new(),
            signature_valid: false,
            sha256: String::new(),
            file_size: 0,
            endian_tag: 0x1234_5678,
            header_size: 112,
            link_size: 0,
            link_off: 0,
            map_off: 0,
            strings: Vec::new(),
            types: Vec::new(),
            protos: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            classes: Vec::new(),
            map_items: Vec::new(),
        }
    }

    /// **Deterministic** high-entropy bytes (period 251 => ~7.97 bits/byte).
    fn ruido_alto(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * 37) % 251) as u8).collect()
    }

    // ---------------------------------------------------------------- //
    // 1) Instruction widths
    // ---------------------------------------------------------------- //

    #[test]
    fn los_anchos_de_instruccion_son_los_medidos() {
        assert_eq!(insn_width(0x00), 1, "nop");
        assert_eq!(insn_width(0x12), 1, "const/4");
        assert_eq!(insn_width(0x0E), 1, "return-void");
        assert_eq!(insn_width(0x1A), 2, "const-string");
        assert_eq!(insn_width(0x22), 2, "new-instance");
        assert_eq!(insn_width(0x1B), 3, "const-string/jumbo");
        assert_eq!(insn_width(0x6E), 3, "invoke-virtual");
        assert_eq!(insn_width(0x18), 5, "const-wide");
        assert_eq!(insn_width(0x97), 2, "xor-int");
        assert_eq!(insn_width(0xB7), 1, "xor-int/2addr");
        // MEASURED on the real APK: `goto` (0x28, format 10t) takes ONE
        // unit.  The repo table (`dex_decompile::instruction_width`) says
        // 2, and with 2 the disassembly is misaligned after each jump:
        // 5,549 reserved opcodes (which no compiler emits) and only the
        // 93.60% of methods end in `return` (with 1: **0** reserved
        // and 96.35%).
        assert_eq!(
            insn_width(0x28),
            1,
            "goto (medido, no como la tabla del repo)"
        );
        assert_eq!(insn_width(0x29), 2, "goto/16");
    }

    #[test]
    fn el_xor_se_detecta_por_el_nombre_del_opcode() {
        // `xor-int` (0x97), `xor-long` (0xa2), `xor-int/2addr` (0xb7),
        // `xor-long/2addr` (0xc2), `xor-int/lit16` (0xd7), `xor-int/lit8` (0xdf).
        for op in [0x97u16, 0xA2, 0xB7, 0xC2, 0xD7, 0xDF] {
            assert!(tiene_xor(&[op, 0x0000]), "0x{op:02x} es un XOR");
        }
        // And these are NOT XOR, although the list of opcodes before had them:
        assert!(!tiene_xor(&[0x98, 0x0000]), "0x98 es shl-int");
        assert!(!tiene_xor(&[0xE0, 0x0000]), "0xe0 es shl-int/lit8");
        assert!(!tiene_xor(&[]), "código vacío");
    }

    // ---------------------------------------------------------------- //
    // 2) Dalvik payloads (regression: misread identifier)
    // ---------------------------------------------------------------- //

    #[test]
    fn los_payloads_de_dalvik_se_saltan_enteros() {
        // packed-switch-payload: ident 0x0100, size 1 => 4 + 2*size units.
        // The string goes AFTER the payload: if the payload is not skipped, the
        // sweep eats the data and returns bogus indices.
        let insns = [
            0x0100, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, // payload (6 units)
            0x001A, 0x0009, // const-string v0, string@9
        ];
        assert_eq!(const_string_indexes(&insns), vec![9]);

        // sparse-switch-payload: ident 0x0200, size 1 => 2 + 4*size units.
        let insns = [
            0x0200, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, // payload (6 units)
            0x001A, 0x000A,
        ];
        assert_eq!(const_string_indexes(&insns), vec![10]);

        // fill-array-data-payload: ident 0x0300, element_width 1, size 2
        // => 4 + (2*1+1)/2 = 5 units (ident, width, size x2, data).
        let insns = [
            0x0300, 0x0001, 0x0002, 0x0000, 0x00AA, // payload (5 units)
            0x001A, 0x000B,
        ];
        assert_eq!(const_string_indexes(&insns), vec![11]);

        // The same criteria for method calls: the payload must not
        // produce phantom invocations.
        let mut dex = dex_minimo();
        dex.methods.push(DexMethod {
            class_name: "Ljava/lang/String;".to_string(),
            name: "<init>".to_string(),
            ..Default::default()
        });
        let insns = [
            0x0100, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, // payload
            0x0070, 0x0000, 0x0000, // invoke-direct {v0}, String-><init>
        ];
        let calls = method_calls(&dex, &insns);
        assert_eq!(calls.len(), 1, "sólo la invocacion real: {calls:?}");
        assert_eq!(calls[0].2, "<init>");
    }

    // ---------------------------------------------------------------- //
    // 3) Reading `const-string`
    // ---------------------------------------------------------------- //

    #[test]
    fn los_indices_de_string_se_leen_respetando_el_ancho() {
        assert_eq!(const_string_indexes(&[0x001A, 0x0005]), vec![5]);
        assert_eq!(const_string_indexes(&[0x001B, 0x0001, 0x0000]), vec![1]);
        assert_eq!(const_string_indexes(&[0x0000, 0x001A, 0x0007]), vec![7]);
        assert!(const_string_indexes(&[]).is_empty());
        // A block with `invoke-virtual` (3 units) should not lose the
        // `const-string` right after it.
        let insns = [0x006E, 0x0000, 0x0000, 0x001A, 0x000C];
        assert_eq!(const_string_indexes(&insns), vec![12]);
    }

    // ---------------------------------------------------------------- //
    // 4) REST route classification
    // ---------------------------------------------------------------- //

    #[test]
    fn una_ruta_relativa_se_reconoce_y_lo_demas_se_descarta() {
        assert_eq!(
            classify_rest_path("consumption-api/subscriptions/{subscriptionId}/summary"),
            Some("consumption-api/subscriptions/{subscriptionId}/summary".to_string())
        );
        assert_eq!(
            classify_rest_path("balances-api/balance"),
            Some("balances-api/balance".to_string())
        );
        // Without bar: it is not a route.
        assert_eq!(classify_rest_path("classes.dex"), None);
        // Absolute URL: not a *relative* route.
        assert_eq!(classify_rest_path("https://api.jazztel.es/v1/x"), None);
        // Route with bars but without API family.
        assert_eq!(classify_rest_path("assets/dexopt/baseline.prof"), None);
        // Shift in a static segment: Not an API route.
        assert_eq!(classify_rest_path("Api/Path"), None);
        // Loose brace: neither parameter nor segment.
        assert_eq!(classify_rest_path("api/{sin-cerrar/x"), None);
        // With spaces.
        assert_eq!(classify_rest_path("api con espacios/x"), None);
        // Too short.
        assert_eq!(classify_rest_path("ab"), None);
    }

    #[test]
    fn los_parametros_en_camel_case_no_descartan_la_ruta() {
        // MEASURED in the operator app (docs/RE_GASTO_DATOS_JAZZTEL.md §B.4):
        // **all** your routes take parameters in camelCase.  with the filter
        // previous (capital letters prohibited in any segment) the
        // route inventory came out EMPTY on the real app.
        for ruta in [
            "consumption-api/subscriptions/{subscriptionId}/summary",
            "consumption-api/subscriptions/{subscriptionId}/consumptions",
            "balances-api/accounts/{accountId}/subscriptions/{subscriptionId}/events",
            "balances-api/accounts/{accountId}/subscriptions/{subscriptionId}/user-tariffs",
            "products-api/accounts/{accountId}/penalties",
            "products-api/subscriptions/{subscriptionId}/products/{productId}/balance",
            "invoices-api/subscriptions/{subscriptionId}/billing/periods",
            "services-api/subscriptions/{subscriptionId}/data-cession",
        ] {
            assert_eq!(
                classify_rest_path(ruta),
                Some(ruta.to_string()),
                "la ruta {ruta} debe reconocerse"
            );
        }
    }

    // ---------------------------------------------------------------- //
    // 5) Entropy and magics
    // ---------------------------------------------------------------- //

    #[test]
    fn la_entropia_distingue_el_ruido_del_texto() {
        assert_eq!(entropy(&[]), 0.0);
        assert_eq!(entropy(&[7u8; 100]), 0.0);
        assert!((entropy(&(0..=255u8).collect::<Vec<u8>>()) - 8.0).abs() < 1e-9);
        assert!((entropy(&[0u8, 1u8]) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn los_magics_se_detectan() {
        assert_eq!(detect_magic(b"dex\n035\0"), Some("dex"));
        assert_eq!(detect_magic(b"PK\x03\x04"), Some("zip"));
        assert_eq!(detect_magic(b"\x1f\x8b\x08"), Some("gzip"));
        assert_eq!(detect_magic(b"hola que tal"), None);
        assert_eq!(detect_magic(&[]), None);
    }

    #[test]
    fn un_asset_con_ruido_y_sin_magic_parece_cifrado() {
        let assets = vec![
            (
                "assets/leeme.txt".to_string(),
                b"texto plano de verdad".to_vec(),
            ),
            ("assets/payload.bin".to_string(), ruido_alto(2048)),
            ("assets/cortito.bin".to_string(), ruido_alto(64)),
        ];
        let rows = asset_reports(&assets);
        assert_eq!(rows.len(), 3);
        assert!(!rows[0].looks_encrypted, "el texto no va cifrado");
        assert!(
            rows[1].looks_encrypted,
            "el payload de 2 KiB de ruido va cifrado"
        );
        assert!(
            !rows[2].looks_encrypted,
            "con menos de 512 B no se afirma nada"
        );
        assert!(rows[1].entropy > 7.9);
    }

    #[test]
    fn un_asset_con_magic_conocido_no_se_marca_como_cifrado() {
        let assets = vec![("assets/classes.dex".to_string(), {
            let mut v = ruido_alto(2048);
            v[0..4].copy_from_slice(b"dex\n");
            v
        })];
        let rows = asset_reports(&assets);
        assert_eq!(rows[0].magic.as_deref(), Some("dex"));
        assert!(!rows[0].looks_encrypted);
    }

    // ---------------------------------------------------------------- //
    // 6) SHA-256 (known NIST vectors)
    // ---------------------------------------------------------------- //

    #[test]
    fn el_sha256_coincide_con_los_vectores_conocidos() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    // ---------------------------------------------------------------- //
    // 7) Certificate pins
    // ---------------------------------------------------------------- //

    #[test]
    fn un_pin_que_no_es_de_firma_es_del_servidor() {
        let bruto = vec![9u8; 32];
        let esperado = sha256_hex(&bruto);
        let assets = vec![("assets/stamp-cert-sha256".to_string(), bruto)];
        // Empty APK: no signing certificates, then the pin is from the server.
        let informe = pin_report(&assets, &[]);
        assert_eq!(informe.pins.len(), 1);
        assert_eq!(informe.pins[0].sha256, esperado);
        assert_eq!(informe.server_pins, vec![esperado]);
        assert!(informe.signing_certs.is_empty());
    }

    #[test]
    fn los_assets_que_no_declaran_un_pin_se_ignoran() {
        let assets = vec![
            ("assets/config.json".to_string(), vec![0u8; 32]),
            ("assets/cert-sha256".to_string(), vec![0u8; 31]),
            ("assets/cert-sha256".to_string(), vec![0u8; 33]),
        ];
        let informe = pin_report(&assets, &[]);
        assert!(
            informe.pins.is_empty(),
            "ningún asset cumple las tres reglas"
        );
    }

    #[test]
    fn un_apk_sin_bloque_de_firma_no_tiene_certificados() {
        assert!(signing_certs(&[]).is_empty());
        assert!(signing_certs(b"no es un apk en absoluto").is_empty());
    }

    // ---------------------------------------------------------------- //
    // 8) Inventory of REST routes on a synthetic DEX
    // ---------------------------------------------------------------- //

    #[test]
    fn las_rutas_rest_se_inventarian_con_su_familia() {
        let mut dex = dex_minimo();
        dex.strings = vec![
            "consumption-api/subscriptions/{subscriptionId}/summary".to_string(),
            "balances-api/balance".to_string(),
            "classes.dex".to_string(),
        ];
        let rutas = rest_paths(&dex);
        assert_eq!(rutas.len(), 2);
        let primera = &rutas[0];
        assert_eq!(primera.family, "balances-api");
        let segunda = &rutas[1];
        assert_eq!(segunda.family, "consumption-api");
        assert_eq!(segunda.params, vec!["subscriptionId".to_string()]);
    }

    // ---------------------------------------------------------------- //
    // 9) Xrefs and method calls
    // ---------------------------------------------------------------- //

    /// Synthetic DEX with one class, one method, and one `const-string`.
    fn dex_con_clase() -> DexFile {
        let mut dex = dex_minimo();
        dex.strings = vec![
            "consumption-api/subscriptions/{id}/summary".to_string(),
            "https://api.jazztel.es".to_string(),
        ];
        dex.methods.push(DexMethod {
            class_name: "Lcom/orange/bluu/jazztel/Consumo;".to_string(),
            name: "resumen".to_string(),
            ..Default::default()
        });
        dex.classes.push(DexClassDef {
            class_name: "Lcom/orange/bluu/jazztel/Consumo;".to_string(),
            direct_methods: vec![DexEncodedMethod {
                method_idx: 0,
                code: Some(DexCode {
                    registers_size: 2,
                    ins_size: 1,
                    insns: vec![0x001A, 0x0000], // const-string v0, string@0
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        });
        dex
    }

    #[test]
    fn los_xrefs_apuntan_a_la_clase_al_metodo_y_al_dex() {
        let dex = dex_con_clase();
        let xrefs = string_xrefs(&dex, "classes.dex");
        assert_eq!(xrefs.len(), 1);
        assert_eq!(
            xrefs[0].string,
            "consumption-api/subscriptions/{id}/summary"
        );
        assert_eq!(xrefs[0].class, "Lcom/orange/bluu/jazztel/Consumo;");
        assert_eq!(xrefs[0].method, "resumen");
        assert_eq!(xrefs[0].dex, "classes.dex");
    }

    #[test]
    fn el_indice_de_strings_por_clase_esta_ordenado_y_sin_repetidos() {
        let mut dex = dex_con_clase();
        // A second `const-string` is added to the same method.
        if let Some(c) = dex.classes.first_mut() {
            if let Some(m) = c.direct_methods.first_mut() {
                if let Some(code) = m.code.as_mut() {
                    code.insns.extend_from_slice(&[0x001A, 0x0001]);
                }
            }
        }
        let indice = string_index(&dex);
        let claves = indice.get("Lcom/orange/bluu/jazztel/Consumo;").unwrap();
        assert_eq!(claves.len(), 2);
        assert_eq!(claves[0], "consumption-api/subscriptions/{id}/summary");
        assert_eq!(claves[1], "https://api.jazztel.es");
    }

    #[test]
    fn las_llamadas_a_metodo_se_detectan() {
        let mut dex = dex_minimo();
        dex.methods.push(DexMethod {
            class_name: "Ljava/lang/String;".to_string(),
            name: "<init>".to_string(),
            ..Default::default()
        });
        let insns = [0x0070, 0x0000, 0x0000]; // invoke-direct {v0}, String-><init>
        let calls = method_calls(&dex, &insns);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, 0x70);
        assert_eq!(calls[0].1, "Ljava/lang/String;");
        assert_eq!(calls[0].2, "<init>");
    }

    // ---------------------------------------------------------------- //
    // 10) String decryptor discrimination
    // ---------------------------------------------------------------- //

    /// DEX with a static `int[]` table, an XOR, and a String construction.
    /// `con_cripto` also adds a call to `javax/crypto/Cipher`.
    fn dex_descifrador(con_cripto: bool) -> DexFile {
        let mut dex = dex_minimo();
        dex.strings = vec!["texto".to_string()];
        dex.fields.push(DexField {
            class_name: "Lcom/orange/bluu/jazztel/Str;".to_string(),
            field_type: "[I".to_string(),
            name: "TABLE".to_string(),
            ..Default::default()
        });
        dex.methods.push(DexMethod {
            class_name: "Lcom/orange/bluu/jazztel/Str;".to_string(),
            name: "decrypt".to_string(),
            ..Default::default()
        });
        dex.methods.push(DexMethod {
            class_name: "Ljava/lang/String;".to_string(),
            name: "<init>".to_string(),
            ..Default::default()
        });
        if con_cripto {
            dex.methods.push(DexMethod {
                class_name: "Ljavax/crypto/Cipher;".to_string(),
                name: "getInstance".to_string(),
                ..Default::default()
            });
        }
        let indice_cripto = if con_cripto { 2 } else { 0 };
        let insns = vec![
            0x0097,
            0x0000, // xor-int v0, v1, v2
            0x0070,
            0x0001,
            0x0000, // invoke-direct {v0}, String-><init>
            0x0071,
            indice_cripto,
            0x0000, // invoke-static -> Cipher.getInstance
        ];
        dex.classes.push(DexClassDef {
            class_name: "Lcom/orange/bluu/jazztel/Str;".to_string(),
            static_fields: vec![DexEncodedField {
                field_idx: 0,
                ..Default::default()
            }],
            direct_methods: vec![DexEncodedMethod {
                method_idx: 0,
                code: Some(DexCode {
                    registers_size: 4,
                    ins_size: 1,
                    insns,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        });
        dex
    }

    #[test]
    fn un_descifrador_de_strings_se_distingue_de_un_sdk_de_pago() {
        let ofuscador = decryptor_candidates(&dex_descifrador(false));
        assert_eq!(ofuscador.len(), 1);
        assert_eq!(ofuscador[0].kind, "string_decryptor");
        assert_eq!(ofuscador[0].table, "[I");
        assert_eq!(ofuscador[0].xor_methods, vec!["decrypt".to_string()]);
        assert_eq!(ofuscador[0].string_methods, vec!["decrypt".to_string()]);

        let cripto = decryptor_candidates(&dex_descifrador(true));
        assert_eq!(cripto.len(), 1);
        assert_eq!(
            cripto[0].kind, "crypto_material",
            "con javax/crypto no es un ofuscador de strings"
        );
    }

    // ---------------------------------------------------------------- //
    // 11) Full report
    // ---------------------------------------------------------------- //

    #[test]
    fn el_informe_completo_cuadra_el_resumen() {
        let dex = dex_descifrador(false);
        let assets = vec![("assets/payload.bin".to_string(), ruido_alto(2048))];
        let informe = deep_report(
            b"no-es-un-apk",
            &assets,
            &[("classes.dex".to_string(), dex)],
        );
        assert_eq!(informe["resumen"]["assets_cifrados"], 1);
        assert_eq!(informe["resumen"]["decryptors"], 1);
        assert_eq!(informe["resumen"]["decryptors_reales"], 1);
        assert_eq!(informe["resumen"]["xrefs"], 0);
    }

    // ---------------------------------------------------------------- //
    // 12) Validated decoder: MEASURED conventions
    // ---------------------------------------------------------------- //

    /// MEASURED: `goto` (format 10t) takes **one** unit. The repo has it
    /// has at 2 and with 2 36.6% of jump destinations fall outside of
    /// an instruction boundary (with 1: 100%).
    #[test]
    fn el_goto_ocupa_una_unidad() {
        assert_eq!(dalvik_width(0x28), 1);
    }

    /// MEASURED: in `35c` the method index is in `unit1` and the register word
    /// is in `unit2`. With the index in `unit1`, the callee signature
    /// matches in 100% of invocations with arguments.
    #[test]
    fn en_35c_el_indice_de_metodo_esta_en_unit1() {
        // invoke-static {v0}, method@0x1234
        let insns: Vec<u16> = vec![0x1071, 0x1234, 0x0000];
        let d = decode_code(&insns);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].mnemonic, "invoke-static");
        assert_eq!(d[0].ref_index, 0x1234);
        assert_eq!(d[0].regs, vec![0u8]);
    }

    /// MEASURED: in `22b` the literal goes in the HIGH byte of `unit1` and register
    /// B in the LOW byte (with the opposite convention only 53% of
    /// instructions have registers within `registers_size`).
    #[test]
    fn en_22b_el_literal_va_en_el_byte_alto() {
        // add-int/lit8 v0, v1, #5
        let insns: Vec<u16> = vec![0x00d8, 0x0501];
        let d = decode_code(&insns);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].a, 0);
        assert_eq!(d[0].b, 1);
        assert_eq!(d[0].literal, 5);
    }

    /// The `goto` carries its signed offset in byte 1 of the first code unit.
    ///
    /// REAL BUG that this test caught: the unit code is **little-endian** and the
    /// opcode goes in the **LOW byte**. The test used `0x28ff` (which is opcode
    /// `0xff` = reserved) instead of `0xff28`, so the mnemonic output another
    /// thing and the test had been unable to pass since its creation.  It runs
    /// in the CI from the commit that integrated the module.
    #[test]
    fn decodifica_un_goto_con_su_destino() {
        // `0x1028` = opcode 0x28 (`goto`) + AA=0x10 => signed offset +16.
        let insns: Vec<u16> = vec![0x1028];
        let d = decode_code(&insns);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].mnemonic, "goto");
        // Measured convention: destination is `offset + delta` (relative offset
        // to the instruction itself; It is the one that gives 100% of destinations in a
        // instruction boundary).
        assert_eq!(d[0].branch_target, Some(16));
    }
}
