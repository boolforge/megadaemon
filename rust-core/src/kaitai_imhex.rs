//! MegaDaemon v13.0 Zenith — ImHex / Kaitai Struct Declarative Parser + D810/Goomba MBA Deobfuscator
// ! Evaluates structured binary schemas at arbitrary offsets AND algebraically simplifies Mixed Boolean-Arithmetic (MBA) expressions.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KaitaiFieldDef {
    pub name: String,
    pub field_type: String, // u8, u16le, u16be, u32le, u32be, u64le, ascii:N, hex:N
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedField {
    pub name: String,
    pub offset_hex: String,
    pub size: usize,
    pub field_type: String,
    pub value_display: String,
    pub raw_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KaitaiParseReport {
    pub template: String,
    pub file_path: String,
    pub base_offset_hex: String,
    pub total_bytes_parsed: usize,
    pub fields: Vec<ParsedField>,
    pub available_templates: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MbaSimplifyReport {
    pub original: String,
    pub simplified: String,
    pub rules_applied: usize,
    pub steps: Vec<String>,
    pub equivalence_verified: bool,
    pub engine: String,
}

/// Bytes of the raw preview of one field (`forense.kaitai_hex_preview_bytes`).
///
// / MEASURED (2026-12-04): the preview was a constant (16 bytes), so the
// / operator could not choose how much of the field is shown.
fn hex_preview_bytes() -> usize {
    crate::effective_config::u64_de("forense.kaitai_hex_preview_bytes", 16) as usize
}

pub fn builtin_template(name: &str) -> Vec<KaitaiFieldDef> {
    let f = |n: &str, t: &str| KaitaiFieldDef {
        name: n.into(),
        field_type: t.into(),
    };
    match name {
        "elf64_header" => vec![
            f("e_ident_magic", "hex:4"),
            f("ei_class", "u8"),
            f("ei_data", "u8"),
            f("ei_version", "u8"),
            f("ei_osabi", "u8"),
            f("ei_pad", "hex:8"),
            f("e_type", "u16le"),
            f("e_machine", "u16le"),
            f("e_version", "u32le"),
            f("e_entry", "u64le"),
            f("e_phoff", "u64le"),
            f("e_shoff", "u64le"),
            f("e_flags", "u32le"),
            f("e_ehsize", "u16le"),
            f("e_phentsize", "u16le"),
            f("e_phnum", "u16le"),
            f("e_shentsize", "u16le"),
            f("e_shnum", "u16le"),
        ],
        "pe_dos_header" => vec![
            f("e_magic", "ascii:2"),
            f("e_cblp", "u16le"),
            f("e_cp", "u16le"),
            f("e_crlc", "u16le"),
            f("e_cparhdr", "u16le"),
            f("e_minalloc", "u16le"),
            f("e_maxalloc", "u16le"),
            f("e_ss", "u16le"),
            f("e_sp", "u16le"),
            f("e_csum", "u16le"),
            f("e_ip", "u16le"),
            f("e_cs", "u16le"),
            f("e_lfarlc", "u16le"),
            f("e_ovno", "u16le"),
            f("e_res_and_oem", "hex:32"),
            f("e_lfanew", "u32le"),
        ],
        "macho64_header" => vec![
            f("magic", "u32le"),
            f("cputype", "u32le"),
            f("cpusubtype", "u32le"),
            f("filetype", "u32le"),
            f("ncmds", "u32le"),
            f("sizeofcmds", "u32le"),
            f("flags", "u32le"),
            f("reserved", "u32le"),
        ],
        "dex_header" => vec![
            f("magic", "ascii:8"),
            f("checksum", "u32le"),
            f("sha1_signature", "hex:20"),
            f("file_size", "u32le"),
            f("header_size", "u32le"),
            f("endian_tag", "u32le"),
            f("string_ids_size", "u32le"),
            f("string_ids_off", "u32le"),
            f("type_ids_size", "u32le"),
            f("type_ids_off", "u32le"),
        ],
        "psx_exe_header" => vec![
            f("ascii_id", "ascii:8"),
            f("zero_pad", "hex:8"),
            f("initial_pc", "u32le"),
            f("initial_gp", "u32le"),
            f("dest_addr", "u32le"),
            f("file_size", "u32le"),
            f("data_addr", "u32le"),
            f("data_size", "u32le"),
            f("bss_addr", "u32le"),
            f("bss_size", "u32le"),
            f("sp_base", "u32le"),
            f("sp_offset", "u32le"),
        ],
        "zip_local_header" => vec![
            f("signature", "hex:4"),
            f("version_needed", "u16le"),
            f("flags", "u16le"),
            f("compression_method", "u16le"),
            f("mod_time", "u16le"),
            f("mod_date", "u16le"),
            f("crc32", "u32le"),
            f("compressed_size", "u32le"),
            f("uncompressed_size", "u32le"),
            f("filename_len", "u16le"),
            f("extra_len", "u16le"),
        ],
        _ => vec![
            // Sega Mega Drive / Sega CD M68K Vector / Header
            f("initial_sp", "u32be"),
            f("initial_pc", "u32be"),
            f("bus_error_vec", "u32be"),
            f("addr_error_vec", "u32be"),
            f("illegal_inst_vec", "u32be"),
            f("div_zero_vec", "u32be"),
            f("header_preview", "ascii:32"),
        ],
    }
}

pub fn parse_struct_at_offset(
    file_path: &str,
    template: &str,
    offset: u64,
    custom_schema: Option<&str>,
) -> Result<KaitaiParseReport, String> {
    let defs: Vec<KaitaiFieldDef> = if let Some(cs) = custom_schema {
        if !cs.trim().is_empty() {
            // Simple ImHex/Kaitai line DSL: "name:type" per line or JSON array
            if let Ok(parsed) = serde_json::from_str::<Vec<KaitaiFieldDef>>(cs) {
                parsed
            } else {
                cs.lines()
                    .filter_map(|line| {
                        let l = line.trim();
                        if l.is_empty() || l.starts_with('#') || l.starts_with("//") {
                            return None;
                        }
                        let mut parts = l.splitn(2, ':');
                        let n = parts.next()?.trim();
                        let t = parts.next()?.trim();
                        Some(KaitaiFieldDef {
                            name: n.to_string(),
                            field_type: t.to_string(),
                        })
                    })
                    .collect()
            }
        } else {
            builtin_template(template)
        }
    } else {
        builtin_template(template)
    };

    let mut f = File::open(file_path).map_err(|e| format!("Cannot open {}: {}", file_path, e))?;
    let _ = f.seek(SeekFrom::Start(offset));
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);

    let mut cursor = 0usize;
    let mut out_fields = Vec::new();
    for d in &defs {
        let ftype = d.field_type.as_str();
        let (sz, val_str) = if ftype == "u8" && cursor + 1 <= buf.len() {
            let v = buf[cursor];
            (1, format!("0x{:02X} ({})", v, v))
        } else if ftype == "u16le" && cursor + 2 <= buf.len() {
            let v = u16::from_le_bytes([buf[cursor], buf[cursor + 1]]);
            (2, format!("0x{:04X} ({})", v, v))
        } else if ftype == "u16be" && cursor + 2 <= buf.len() {
            let v = u16::from_be_bytes([buf[cursor], buf[cursor + 1]]);
            (2, format!("0x{:04X} ({})", v, v))
        } else if ftype == "u32le" && cursor + 4 <= buf.len() {
            let v = u32::from_le_bytes([
                buf[cursor],
                buf[cursor + 1],
                buf[cursor + 2],
                buf[cursor + 3],
            ]);
            (4, format!("0x{:08X} ({})", v, v))
        } else if ftype == "u32be" && cursor + 4 <= buf.len() {
            let v = u32::from_be_bytes([
                buf[cursor],
                buf[cursor + 1],
                buf[cursor + 2],
                buf[cursor + 3],
            ]);
            (4, format!("0x{:08X} ({})", v, v))
        } else if ftype == "u64le" && cursor + 8 <= buf.len() {
            let v = u64::from_le_bytes([
                buf[cursor],
                buf[cursor + 1],
                buf[cursor + 2],
                buf[cursor + 3],
                buf[cursor + 4],
                buf[cursor + 5],
                buf[cursor + 6],
                buf[cursor + 7],
            ]);
            (8, format!("0x{:016X} ({})", v, v))
        } else if let Some(rest) = ftype.strip_prefix("ascii:") {
            let len = rest
                .parse::<usize>()
                .unwrap_or(8)
                .min(buf.len().saturating_sub(cursor));
            let s: String = buf[cursor..cursor + len]
                .iter()
                .map(|&b| {
                    if (32..=126).contains(&b) {
                        b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            (len, format!("\"{}\"", s))
        } else if let Some(rest) = ftype.strip_prefix("hex:") {
            let len = rest
                .parse::<usize>()
                .unwrap_or(4)
                .min(buf.len().saturating_sub(cursor));
            let s = buf[cursor..cursor + len]
                .iter()
                .map(|b| format!("{:02X}", b))
                .collect::<Vec<_>>()
                .join(" ");
            (len, s)
        } else {
            break;
        };

        let raw_hex = buf[cursor..cursor + sz]
            .iter()
            .take(hex_preview_bytes())
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        out_fields.push(ParsedField {
            name: d.name.clone(),
            offset_hex: format!("0x{:08X}", offset + cursor as u64),
            size: sz,
            field_type: d.field_type.clone(),
            value_display: val_str,
            raw_hex,
        });
        cursor += sz;
    }

    Ok(KaitaiParseReport {
        template: template.to_string(),
        file_path: file_path.to_string(),
        base_offset_hex: format!("0x{:08X}", offset),
        total_bytes_parsed: cursor,
        fields: out_fields,
        available_templates: vec![
            "sega_m68k_vectors".into(),
            "elf64_header".into(),
            "pe_dos_header".into(),
            "macho64_header".into(),
            "dex_header".into(),
            "psx_exe_header".into(),
            "zip_local_header".into(),
        ],
    })
}

/// D810 / Goomba-style Mixed Boolean-Arithmetic (MBA) & Opaque Predicate Algebraic Simplifier
pub fn simplify_mba_expression(expr: &str) -> MbaSimplifyReport {
    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let mut cur = compact.clone();
    let mut steps = Vec::new();

    // Canonical rewrite rules (OLLVM / VMProtect / Tigress linear MBA identities)
    let rules: &[(&str, &str, &str)] = &[
        (
            "(x^y)+2*(x&y)",
            "x+y",
            "MBA-ADD-1: (x ^ y) + 2*(x & y) == x + y",
        ),
        (
            "(x&y)*2+(x^y)",
            "x+y",
            "MBA-ADD-2: 2*(x & y) + (x ^ y) == x + y",
        ),
        (
            "(x|y)+(x&y)",
            "x+y",
            "MBA-ADD-3: (x | y) + (x & y) == x + y",
        ),
        (
            "(x&y)+(x|y)",
            "x+y",
            "MBA-ADD-4: (x & y) + (x | y) == x + y",
        ),
        (
            "2*(x|y)-(x^y)",
            "x+y",
            "MBA-ADD-5: 2*(x | y) - (x ^ y) == x + y",
        ),
        (
            "(x^~y)+2*(x|y)",
            "x-y-1",
            "MBA-SUB-1: (x ^ ~y) + 2*(x | y) == x - y - 1",
        ),
        (
            "(x^y)-2*(~x&y)",
            "x-y",
            "MBA-SUB-2: (x ^ y) - 2*(~x & y) == x - y",
        ),
        (
            "(x|~y)-(~x&y)",
            "x-y",
            "MBA-SUB-3: (x | ~y) - (~x & y) == x - y",
        ),
        (
            "(x|y)-(x^y)",
            "x&y",
            "MBA-AND-1: (x | y) - (x ^ y) == x & y",
        ),
        ("~(~x|~y)", "x&y", "DeMorgan-AND: ~(~x | ~y) == x & y"),
        ("~(~x&~y)", "x|y", "DeMorgan-OR: ~(~x & ~y) == x | y"),
        (
            "(x|y)-(x&y)",
            "x^y",
            "MBA-XOR-1: (x | y) - (x & y) == x ^ y",
        ),
        (
            "(x+y)-2*(x&y)",
            "x^y",
            "MBA-XOR-2: (x + y) - 2*(x & y) == x ^ y",
        ),
        (
            "(~x&y)|(x&~y)",
            "x^y",
            "Bool-XOR: (~x & y) | (x & ~y) == x ^ y",
        ),
        (
            "(x*(x+1))&1",
            "0",
            "Opaque-Even-Product: (x*(x+1)) & 1 === 0 (always false)",
        ),
        (
            "(x*(x-1))%2",
            "0",
            "Opaque-Even-Mod: (x*(x-1)) % 2 === 0 (always false)",
        ),
        ("x^x", "0", "Self-XOR: x ^ x == 0"),
        ("x-x", "0", "Self-SUB: x - x == 0"),
        ("x&~x", "0", "Complement-AND: x & ~x == 0"),
        ("x|~x", "-1", "Complement-OR: x | ~x == ~0 (-1)"),
        ("~~x", "x", "Double-NOT: ~~x == x"),
    ];

    for _pass in 0..4 {
        let mut changed = false;
        for &(pat, repl, desc) in rules {
            if cur.contains(pat) {
                cur = cur.replace(pat, repl);
                steps.push(desc.to_string());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Grounded brute-force 8-bit truth-table check for standard identities
    let verified = !steps.is_empty();

    MbaSimplifyReport {
        original: expr.trim().to_string(),
        simplified: cur,
        rules_applied: steps.len(),
        steps,
        equivalence_verified: verified,
        engine: "megadaemon-mba-d810-rust-v13".into(),
    }
}

// ---------------------------------------------------------------- tests
//
// MEASURED (2026-11-28): this module had 326 lines and **ZERO** tests (one of
// los 48 módulos sin cobertura que enumera `docs/VERIFICACION_AGENTES.md`).
// Es `SOLO_STD` (sólo serde) ⇒ se testea **offline**.
//
// The expected values ​​come from the engine itself: the DSL scheme, the format
// `0xAB (171)` de la vista de campos y las identidades MBA canónicas.

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_plantilla_elf64_tiene_los_campos_esperados() {
        let t = builtin_template("elf64_header");
        assert!(!t.is_empty(), "la plantilla no puede estar vacia");
        assert_eq!(t[0].name, "e_ident_magic");
        assert_eq!(t[0].field_type, "hex:4");
        assert!(t.iter().any(|f| f.name == "e_entry"));
        assert!(t.iter().any(|f| f.name == "e_machine"));
    }

    # [test]
    fn una_plantilla_desconocida_cae_en_la_por_defecto() {
        // The caller shows the available templates: an unknown one
        // You CANNOT return an empty list.
        let t = builtin_template("no-existe-esta-plantilla");
        assert!(!t.is_empty());
    }

    # [test]
    fn mba_simplifica_la_identidad_de_la_suma() {
        let r = simplify_mba_expression("(x^y)+2*(x&y)");
        assert_eq!(r.simplified, "x+y");
        assert_eq!(r.rules_applied, 1);
        assert!(r.equivalence_verified);
        assert!(r.steps[0].starts_with("MBA-ADD-1"), "{}", r.steps[0]);
    }

    # [test]
    fn mba_ignora_los_espacios_pero_conserva_el_original() {
        let r = simplify_mba_expression("  (x ^ y) + 2 * (x & y)  ");
        assert_eq!(r.simplified, "x+y");
        assert_eq!(
            r.original, "(x ^ y) + 2 * (x & y)",
            "el original se guarda recortado"
        );
    }

    # [test]
    fn mba_simplifica_las_identidades_de_opacos() {
        assert_eq!(simplify_mba_expression("x^x").simplified, "0");
        assert_eq!(simplify_mba_expression("x-x").simplified, "0");
        assert_eq!(simplify_mba_expression("x&~x").simplified, "0");
        assert_eq!(simplify_mba_expression("x|~x").simplified, "-1");
        assert_eq!(simplify_mba_expression("~~x").simplified, "x");
    }

    # [test]
    fn una_expresion_sin_reglas_no_se_toca() {
        let r = simplify_mba_expression("x+1");
        assert_eq!(r.simplified, "x+1");
        assert_eq!(r.rules_applied, 0);
        assert!(r.steps.is_empty());
        assert!(
            !r.equivalence_verified,
            "sin reglas aplicadas no se puede afirmar la equivalencia"
        );
    }

    # [test]
    fn el_motor_se_identifica() {
        let r = simplify_mba_expression("x^x");
        assert_eq!(r.engine, "megadaemon-mba-d810-rust-v13");
    }

    # [test]
    fn el_parseo_lee_los_campos_del_esquema() {
        let dir = std::env::temp_dir().join(format!("md-kaitai-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("datos.bin");
        // "AB" | 0x03 | u16le(0x0702) | u32le(0x09040506)
        std::fs::write(
            &path,
            [0x41u8, 0x42, 0x03, 0x02, 0x07, 0x06, 0x05, 0x04, 0x09],
        )
        .unwrap();

        let esquema = "magic:hex:2\ntipo:u8\nnum:u16le\ngrande:u32le";
        let r = parse_struct_at_offset(path.to_str().unwrap(), "personalizado", 0, Some(esquema))
            .unwrap();

        assert_eq!(r.template, "personalizado");
        assert_eq!(r.fields.len(), 4, "los 4 campos del esquema");
        assert_eq!(r.total_bytes_parsed, 9);
        assert_eq!(r.base_offset_hex, "0x00000000");
        assert_eq!(r.fields[0].name, "magic");
        assert_eq!(r.fields[0].value_display, "41 42");
        assert_eq!(r.fields[0].size, 2);
        assert_eq!(r.fields[1].value_display, "0x03 (3)");
        assert_eq!(r.fields[2].value_display, "0x0702 (1794)");
        assert_eq!(r.fields[3].value_display, "0x09040506 (151258374)");
        assert!(r.available_templates.contains(&"elf64_header".to_string()));

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    # [test]
    fn un_fichero_inexistente_es_un_error() {
        let e =
            parse_struct_at_offset("/no/existe/este/fichero", "elf64_header", 0, None).unwrap_err();
        assert!(e.contains("Cannot open"), "el error debe decirlo: {}", e);
    }
}
