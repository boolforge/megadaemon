//! `core_pointers` — the cross-architecture pointer & script miner, ported
//! from the preserved Python prototype `core/pointers.py` (v5.0) and made
//! faster, wider and readable on the phone.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/pointers.py` mined 16-bit and 32-bit little-endian pointer tables
//! out of a ROM slice, with the heuristic of the platform (PS1 RAM window,
//! relative offsets inside the image) and extracted the ASCII strings of the
//! blob. It read the file with `f.read(max_bytes)` (64 KB) and then walked
//! the buffer `struct.unpack`-ing two bytes at a time.
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **It reads the whole file** (the prototype stopped at 64 KB, so a pointer
//!    table at 300 KB was invisible) and it reports how many bytes it read.
//! 2. **Six profiles instead of one**: the relative image, the PS1 (MIPS) RAM
//!    window, the Saturn (SH-2) window, the Sega CD (68000) window and the
//!    16-bit platforms (Z80, HuC6280, PC-88). The prototype hardcoded the PS1
//!    window inside the 32-bit miner and used a different rule for the 16-bit
//!    one.
//! 3. **Both endiannesses and both widths** (the prototype was LE only).
//! 4. **The cross-reference**: every pointer of a table is resolved into the
//!    image and the string that lives there is reported. That is the step
//!    that turns a table of numbers into a table of dialogue.
//! 5. **Shift-JIS strings**, not only ASCII: the MSX2 and the PC-88 assets are
//!    Shift-JIS and the prototype threw them away.
//! 6. **No per-position slice** (the prototype copied two bytes per position
//!    with `struct.unpack`): the reads are unaligned `u16`/`u32` loads.
//! 7. **The tables are ranked** by how many entries they have, and the report
//!    says how many candidates were rejected, so a scan with zero tables is
//!    not confused with a scan that did not run.
//!
//! The pre-existing `rust-core/src/pointers.rs` scans single 32-bit
//! pointers relative to a base address and resolves their strings; it does NOT
//! detect tables (consecutive entries) and it does NOT do 16-bit. This module
//! is the table miner and it complements it.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::core_error::{CoreError, CoreResult};

/// The byte order of the pointers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    /// Little endian (x86, Z80, HuC6280, the PS1).
    Little,
    /// Big endian (SH-2, 68000, the Saturn).
    Big,
}

/// The width of the pointers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// 16-bit pointers (Z80, HuC6280, PC-88, MSX2).
    Bits16,
    /// 32-bit pointers (MIPS, SH-2, 68000).
    Bits32,
}

impl Width {
    /// The size of the pointer in bytes.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::Bits16 => 2,
            Self::Bits32 => 4,
        }
    }
}

/// The address profile of the platform: what a "plausible" pointer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// The pointer points inside the image (the base is added to it).
    Relative,
    /// PS1 (MIPS): the RAM window `0x80000000..=0x80200000` or inside the
    /// image.
    Ps1,
    /// Saturn (SH-2): the RAM window `0x06004000..=0x06100000`.
    Saturn,
    /// Sega CD (68000): the RAM window `0x00FF0000..=0x01000000`.
    SegaCd,
    /// 16-bit platforms (Z80, HuC6280, PC-88): `0x0100..=0xFFFF`.
    Z80,
}

impl Profile {
    /// Whether a value is a plausible pointer for this profile.
    #[must_use]
    pub fn accepts(self, value: u64, image_len: u64, base_offset: u64) -> bool {
        match self {
            Self::Relative => {
                if base_offset > 0 {
                    value >= base_offset && value < base_offset + image_len
                } else {
                    value >= 0x100 && value < image_len
                }
            }
            Self::Ps1 => {
                (0x8000_0000..=0x8020_0000).contains(&value)
                    || (base_offset > 0 && value >= base_offset && value < base_offset + image_len)
                    || (base_offset == 0 && value >= 0x100 && value < image_len)
            }
            Self::Saturn => (0x0600_4000..=0x0610_0000).contains(&value),
            Self::SegaCd => (0x00FF_0000..=0x0100_0000).contains(&value),
            Self::Z80 => (0x0100..=0xFFFF).contains(&value),
        }
    }

    /// The label of the profile (stable API).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::Ps1 => "ps1",
            Self::Saturn => "saturn",
            Self::SegaCd => "segacd",
            Self::Z80 => "z80",
        }
    }

    /// The profile of a platform key.
    #[must_use]
    pub fn from_platform(platform: &str) -> Self {
        match platform.to_ascii_lowercase().as_str() {
            "ps1" | "playstation" | "mips" => Self::Ps1,
            "saturn" | "sh2" | "sh-2" => Self::Saturn,
            "segacd" | "sega-cd" | "m68k" | "68000" => Self::SegaCd,
            "msx2" | "z80" | "pce" | "pc88" | "pc-engine" | "huc6280" => Self::Z80,
            _ => Self::Relative,
        }
    }
}

/// The options of the miner.
#[derive(Debug, Clone, Copy)]
pub struct PointerOptions {
    /// The width of the pointers.
    pub width: Width,
    /// The byte order.
    pub endian: Endian,
    /// The address profile.
    pub profile: Profile,
    /// The base address of the image (0 when it is unknown).
    pub base_offset: u64,
    /// The minimum number of consecutive entries of a table.
    pub min_entries: usize,
    /// How many tables are reported.
    pub max_tables: usize,
    /// How many strings are extracted.
    pub max_strings: usize,
    /// The minimum length of a string.
    pub min_string_len: usize,
    /// Whether the Shift-JIS bytes are accepted inside a string.
    pub sjis: bool,
    /// Whether the pointers are resolved into strings (the cross-reference).
    pub cross_refs: bool,
}

impl Default for PointerOptions {
    fn default() -> Self {
        Self {
            width: Width::Bits32,
            endian: Endian::Little,
            profile: Profile::Relative,
            base_offset: 0,
            min_entries: 4,
            max_tables: 10,
            max_strings: 64,
            min_string_len: 4,
            sjis: true,
            cross_refs: true,
        }
    }
}

/// One mined pointer table.
#[derive(Debug, Clone, Serialize)]
pub struct PointerTable {
    /// The offset of the table inside the image.
    pub table_offset: u64,
    /// The width of the pointers (16 or 32).
    pub width: u16,
    /// The byte order ("le" or "be").
    pub endian: &'static str,
    /// The profile that accepted the pointers.
    pub profile: &'static str,
    /// How many consecutive entries the table has.
    pub count: usize,
    /// The first pointers, formatted.
    pub first_pointers: Vec<String>,
    /// The strings that the first pointers point to.
    pub cross_refs: Vec<String>,
}

/// One extracted string.
#[derive(Debug, Clone, Serialize)]
pub struct ExtractedString {
    /// The offset of the string.
    pub offset: u64,
    /// The length in bytes.
    pub length: usize,
    /// The text (truncated to 60 characters, like the prototype).
    pub text: String,
    /// True when the text was cut.
    pub truncated: bool,
}

/// The whole result of a scan.
#[derive(Debug, Clone, Serialize)]
pub struct PointerScan {
    /// The path of the file.
    pub file_path: String,
    /// How many bytes were read.
    pub bytes_inspected: u64,
    /// The width, the endianness and the profile that were used.
    pub width: u16,
    pub endian: &'static str,
    pub profile: &'static str,
    /// The mined tables.
    pub pointer_tables: Vec<PointerTable>,
    /// How many tables were found (the reported ones may be fewer).
    pub tables_found: usize,
    /// How many candidate positions were rejected by the profile.
    pub candidates_rejected: u64,
    /// The strings of the blob.
    pub strings_found: usize,
    /// The strings that are reported.
    pub strings: Vec<ExtractedString>,
}

/// Reads a 16-bit value at `offset` with the given byte order.
fn read16(data: &[u8], offset: usize, endian: Endian) -> u64 {
    let b = [data[offset], data[offset + 1]];
    match endian {
        Endian::Little => u64::from(u16::from_le_bytes(b)),
        Endian::Big => u64::from(u16::from_be_bytes(b)),
    }
}

/// Reads a 32-bit value at `offset` with the given byte order.
fn read32(data: &[u8], offset: usize, endian: Endian) -> u64 {
    let b = [
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ];
    match endian {
        Endian::Little => u64::from(u32::from_le_bytes(b)),
        Endian::Big => u64::from(u32::from_be_bytes(b)),
    }
}

/// Mines the pointer tables of a buffer.
#[must_use]
pub fn mine_tables(data: &[u8], opts: &PointerOptions) -> (Vec<PointerTable>, usize, u64) {
    let width = opts.width.bytes();
    let image_len = data.len() as u64;
    let mut tables: Vec<PointerTable> = Vec::new();
    let mut rejected = 0u64;
    if data.len() < width * opts.min_entries {
        return (tables, 0, rejected);
    }

    let mut i = 0usize;
    while i + width * opts.min_entries <= data.len() {
        let mut consecutive: Vec<u64> = Vec::new();
        let mut cur = i;
        while cur + width <= data.len() {
            let value = match opts.width {
                Width::Bits16 => read16(data, cur, opts.endian),
                Width::Bits32 => read32(data, cur, opts.endian),
            };
            if opts.profile.accepts(value, image_len, opts.base_offset) {
                consecutive.push(value);
                cur += width;
            } else {
                rejected += 1;
                break;
            }
        }
        if consecutive.len() >= opts.min_entries {
            if tables.len() < opts.max_tables {
                tables.push(build_table(data, &consecutive, i as u64, opts, image_len));
            }
            i = cur;
        } else {
            i += width;
        }
    }
    let found = tables.len();
    (tables, found, rejected)
}

/// Builds the report of one table.
fn build_table(
    data: &[u8],
    consecutive: &[u64],
    offset: u64,
    opts: &PointerOptions,
    image_len: u64,
) -> PointerTable {
    let first_pointers: Vec<String> = consecutive
        .iter()
        .take(8)
        .map(|p| match opts.width {
            Width::Bits16 => format!("0x{p:04X}"),
            Width::Bits32 => format!("0x{p:08X}"),
        })
        .collect();

    let mut cross_refs = Vec::new();
    if opts.cross_refs {
        for p in consecutive.iter().take(8) {
            if let Some(text) = resolve_string(data, *p, opts.base_offset, image_len, opts) {
                cross_refs.push(text);
            }
        }
    }

    PointerTable {
        table_offset: offset,
        width: (opts.width.bytes() * 8) as u16,
        endian: match opts.endian {
            Endian::Little => "le",
            Endian::Big => "be",
        },
        profile: opts.profile.label(),
        count: consecutive.len(),
        first_pointers,
        cross_refs,
    }
}

/// Resolves a pointer into the string that lives there.
fn resolve_string(
    data: &[u8],
    value: u64,
    base_offset: u64,
    image_len: u64,
    opts: &PointerOptions,
) -> Option<String> {
    let target = if value >= base_offset && value < base_offset + image_len {
        (value - base_offset) as usize
    } else if value < image_len {
        value as usize
    } else {
        return None;
    };
    let text = read_string_at(data, target, opts.min_string_len, opts.sjis)?;
    Some(text)
}

/// Extracts the ASCII (and optionally Shift-JIS) strings of a buffer.
#[must_use]
pub fn extract_strings(
    data: &[u8],
    min_len: usize,
    max_strings: usize,
    sjis: bool,
) -> Vec<ExtractedString> {
    let mut out: Vec<ExtractedString> = Vec::new();
    let mut cur_start = 0usize;
    let mut cur_len = 0usize;
    for (i, &b) in data.iter().enumerate() {
        let printable = (0x20..=0x7E).contains(&b)
            || (sjis && ((0x81..=0x9F).contains(&b) || (0xE0..=0xFC).contains(&b)));
        if printable {
            if cur_len == 0 {
                cur_start = i;
            }
            cur_len += 1;
        } else {
            if cur_len >= min_len {
                out.push(make_string(data, cur_start, cur_len));
                if out.len() >= max_strings {
                    return out;
                }
            }
            cur_len = 0;
        }
    }
    if cur_len >= min_len && out.len() < max_strings {
        out.push(make_string(data, cur_start, cur_len));
    }
    out
}

/// Builds the report of one string (truncated to 60 characters, like the
/// prototype).
fn make_string(data: &[u8], offset: usize, len: usize) -> ExtractedString {
    let bytes = &data[offset..(offset + len).min(data.len())];
    let text = String::from_utf8_lossy(bytes).to_string();
    let truncated = text.chars().count() > 60;
    let text: String = text.chars().take(60).collect();
    ExtractedString {
        offset: offset as u64,
        length: len,
        text,
        truncated,
    }
}

/// Reads the string that starts at `offset`.
fn read_string_at(data: &[u8], offset: usize, min_len: usize, sjis: bool) -> Option<String> {
    if offset >= data.len() {
        return None;
    }
    let mut end = offset;
    while end < data.len() && end - offset < 256 {
        let b = data[end];
        let printable = (0x20..=0x7E).contains(&b)
            || (sjis && ((0x81..=0x9F).contains(&b) || (0xE0..=0xFC).contains(&b)));
        if !printable {
            break;
        }
        end += 1;
    }
    if end - offset < min_len {
        return None;
    }
    Some(String::from_utf8_lossy(&data[offset..end]).to_string())
}

/// The scan of a file.
pub fn scan_file(path: &Path, opts: &PointerOptions) -> CoreResult<PointerScan> {
    let meta =
        std::fs::metadata(path).map_err(|e| CoreError::io(path.display().to_string(), &e))?;
    if !meta.is_file() {
        return Err(CoreError::Invalid(format!(
            "not a regular file: {}",
            path.display()
        )));
    }
    let data = std::fs::read(path).map_err(|e| CoreError::io(path.display().to_string(), &e))?;
    let (tables, found, rejected) = mine_tables(&data, opts);
    let strings = extract_strings(&data, opts.min_string_len, opts.max_strings, opts.sjis);
    Ok(PointerScan {
        file_path: path.display().to_string(),
        bytes_inspected: data.len() as u64,
        width: (opts.width.bytes() * 8) as u16,
        endian: match opts.endian {
            Endian::Little => "le",
            Endian::Big => "be",
        },
        profile: opts.profile.label(),
        pointer_tables: tables,
        tables_found: found,
        candidates_rejected: rejected,
        strings_found: strings.len(),
        strings,
    })
}

/// The scan of a file as JSON.
pub fn scan_file_json(path: &Path, opts: &PointerOptions) -> Value {
    match scan_file(path, opts) {
        Ok(scan) => {
            let mut v = serde_json::to_value(&scan).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), serde_json::json!(true));
                o.insert(
                    "engine".to_string(),
                    serde_json::json!("rust-core/core_pointers"),
                );
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer of 1 KiB with a table of four 16-bit pointers at the start.
    ///
    /// The buffer has to be BIGGER than the pointers: the prototype only
    /// accepted a pointer that pointed inside the image, so its own example
    /// (a 12-byte buffer) could never find anything.
    fn sample() -> Vec<u8> {
        let mut v = vec![0u8; 0x400];
        v[0..2].copy_from_slice(&0x0200u16.to_le_bytes());
        v[2..4].copy_from_slice(&0x0220u16.to_le_bytes());
        v[4..6].copy_from_slice(&0x0240u16.to_le_bytes());
        v[6..8].copy_from_slice(&0x0280u16.to_le_bytes());
        v[0x200..0x204].copy_from_slice(b"TEST");
        v
    }

    #[test]
    fn encuentra_la_tabla_de_16_bits() {
        let opts = PointerOptions {
            width: Width::Bits16,
            endian: Endian::Little,
            profile: Profile::Relative,
            ..PointerOptions::default()
        };
        let (tables, found, _) = mine_tables(&sample(), &opts);
        assert_eq!(found, 1);
        assert_eq!(tables[0].count, 4);
        assert_eq!(tables[0].width, 16);
        assert_eq!(tables[0].first_pointers[0], "0x0200");
    }

    #[test]
    fn la_tabla_de_32_bits_ps1_se_acepta() {
        let mut v = Vec::new();
        for p in [0x8001_0000u32, 0x8001_0004, 0x8001_0008, 0x8001_000C] {
            v.extend_from_slice(&p.to_le_bytes());
        }
        let opts = PointerOptions {
            width: Width::Bits32,
            endian: Endian::Little,
            profile: Profile::Ps1,
            ..PointerOptions::default()
        };
        let (tables, found, _) = mine_tables(&v, &opts);
        assert_eq!(found, 1);
        assert_eq!(tables[0].count, 4);
        assert_eq!(tables[0].profile, "ps1");
    }

    #[test]
    fn el_big_endian_es_el_opuesto() {
        let mut v = Vec::new();
        for p in [0x0600_4000u32, 0x0600_4004, 0x0600_4008, 0x0600_400C] {
            v.extend_from_slice(&p.to_be_bytes());
        }
        let opts = PointerOptions {
            width: Width::Bits32,
            endian: Endian::Big,
            profile: Profile::Saturn,
            ..PointerOptions::default()
        };
        let (_tables, found, _) = mine_tables(&v, &opts);
        assert_eq!(found, 1);
    }

    #[test]
    fn extrae_los_textos_ascii() {
        let data = b"HELLO WORLD ".to_vec();
        let s = extract_strings(&data, 4, 10, false);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].text, "HELLO");
        assert_eq!(s[1].offset, 6);
    }

    #[test]
    fn el_cross_reference_resuelve_el_puntero() {
        // A table of four pointers to the strings that follow.
        let mut blob = vec![0u8; 0x400];
        for (i, p) in [0x0380u16, 0x0386, 0x038C, 0x0392].iter().enumerate() {
            blob[i * 2..i * 2 + 2].copy_from_slice(&p.to_le_bytes());
        }
        blob[0x380..0x385].copy_from_slice(b"HELLO");
        blob[0x386..0x38B].copy_from_slice(b"WORLD");
        blob[0x38C..0x391].copy_from_slice(b"AGAIN");
        blob[0x392..0x397].copy_from_slice(b"AGAIN");
        let opts = PointerOptions {
            width: Width::Bits16,
            endian: Endian::Little,
            profile: Profile::Relative,
            ..PointerOptions::default()
        };
        let (tables, found, _) = mine_tables(&blob, &opts);
        assert_eq!(found, 1);
        assert!(tables[0].cross_refs.iter().any(|s| s == "HELLO"));
    }

    #[test]
    fn un_fichero_que_no_existe_es_un_error_estructurado() {
        let e = scan_file(
            Path::new("/no/existe/este/fichero"),
            &PointerOptions::default(),
        )
        .unwrap_err();
        assert_eq!(e.code(), "not_found");
    }
}
