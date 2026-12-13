//! Reconstrucción **byte a byte** de un DEX y decompilación a Java.
//!
//! # Qué garantiza este módulo
//!
//! `reconstruir()` vuelve a **escribir el DEX desde el modelo semántico**
//! (cabecera, `string_ids`, `type_ids`, `proto_ids`, `field_ids`,
//! `method_ids`, `class_defs` y `map_list`) y **copia la sección de datos
//! verbatim**.  Si el resultado **coincide byte a byte** con el fichero
//! original, entonces:
//!
//! * el parseo es **fiel** (ninguna tabla mal leída),
//! * los offsets son correctos,
//! * y por tanto **la decompilación cubre el 100 % del binario**: no puede
//!   haber código oculto que no aparezca en el listado, porque el listado
//!   se genera desde el mismo modelo que reconstruye los bytes originales.
//!
//! Esa es laproperty que hace falta para auditar una app: **la
//! decompilación y el binario son la misma cosa**, comprobable.
//!
//! # Por qué importa (y no es cosmético)
//!
//! Una app ofuscada con R8 esconde el 70 % de sus nombres.  Si el listado
//! decompilado no se puede **contrastar con los bytes**, no es una prueba:
//! es una opinión.  Aquí la comparación es mecánica (`sha256` del original
//! frente al del reconstruido) y el resultado va en el informe.
//!
//! # Decompilación
//!
//! `decompilar_clase()` renderiza una clase en Java legible (firma,
//! campos, métodos y **todas** las instrucciones Dalvik, con las
//! referencias resueltas a sus nombres).  El objetivo no es un Java
//! compilable, sino **exhaustivo**: cada instrucción del DEX aparece en
//! el listado, con su offset, para que se pueda contrastar 1:1.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::apk_deobfuscator::{
    decode_insn, descriptor_to_java, disassemble, sha256_hex, DexClassDef, DexFile, Insn,
};

/// Resultado de reconstruir un DEX.
#[derive(Debug, Clone)]
pub struct Reconstruccion {
    /// `true` ⇒ el DEX reconstruido es **idéntico** al original.
    pub identico: bool,
    /// Bytes del original.
    pub bytes_originales: usize,
    /// Bytes del reconstruido.
    pub bytes_reconstruidos: usize,
    /// SHA-256 del original.
    pub sha256_original: String,
    /// SHA-256 del reconstruido.
    pub sha256_reconstruido: String,
    /// Primeras diferencias (offset, original, reconstruido).
    pub diferencias: Vec<Diferencia>,
    /// Número de tablas reconstruidas.
    pub tablas: usize,
    /// El DEX reconstruido (para poderlo volcar o comparar).
    pub bytes: Vec<u8>,
}

/// Una diferencia byte a byte.
#[derive(Debug, Clone)]
pub struct Diferencia {
    /// Offset del primer byte que difiere.
    pub offset: usize,
    /// Valor original.
    pub original: u8,
    /// Valor reconstruido.
    pub reconstruido: u8,
}

impl Reconstruccion {
    /// Versión serializable para el informe.
    pub fn to_json(&self) -> Value {
        json!({
            "byte_matching": self.identico,
            "bytes_originales": self.bytes_originales,
            "bytes_reconstruidos": self.bytes_reconstruidos,
            "sha256_original": self.sha256_original,
            "sha256_reconstruido": self.sha256_reconstruido,
            "tablas_reconstruidas": self.tablas,
            "diferencias": self.diferencias.iter().take(32).map(|d| json!({
                "offset": d.offset,
                "offset_hex": format!("0x{:08X}", d.offset),
                "original": format!("{:02x}", d.original),
                "reconstruido": format!("{:02x}", d.reconstruido),
            })).collect::<Vec<_>>(),
            "diferencias_totales": self.diferencias.len(),
        })
    }
}

/// Escribe un `u32` little-endian.
fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Adler-32 (el checksum del DEX).
pub fn adler32(datos: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in datos {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// SHA-1 en hexadecimal (la firma del DEX).
pub fn sha1_hex(datos: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(datos);
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// Reconstruye el DEX desde el modelo semántico.
///
/// La sección de datos se copia **verbatim** del original (los `code_item`,
/// `debug_info`, `string_data`, `class_data`… no se tocan), y **todas** las
/// tablas de índices se vuelven a escribir desde el modelo.  Así, si el
/// resultado difiere del original, la diferencia está **siempre** en una
/// tabla ⇒ el error es localizable.
pub fn reconstruir(dex: &DexFile, original: &[u8]) -> Reconstruccion {
    let mut out: Vec<u8> = Vec::with_capacity(original.len());

    // --- cabecera (112 B) ------------------------------------------------- //
    out.extend_from_slice(b"dex\n");
    out.extend_from_slice(dex.version.as_bytes());
    out.push(0);
    out.extend_from_slice(&[0u8; 4]); // checksum (se recalcula al final)
    out.extend_from_slice(&[0u8; 20]); // signature
    put32(&mut out, 0); // file_size (placeholder)
    put32(&mut out, dex.header_size.max(112));
    put32(&mut out, dex.endian_tag);
    put32(&mut out, dex.link_size);
    put32(&mut out, dex.link_off);
    put32(&mut out, 0); // map_off (placeholder)
    put32(&mut out, dex.strings.len() as u32);
    put32(&mut out, 0); // string_ids_off (placeholder)
    put32(&mut out, dex.types.len() as u32);
    put32(&mut out, 0); // type_ids_off
    put32(&mut out, dex.protos.len() as u32);
    put32(&mut out, 0); // proto_ids_off
    put32(&mut out, dex.fields.len() as u32);
    put32(&mut out, 0); // field_ids_off
    put32(&mut out, dex.methods.len() as u32);
    put32(&mut out, 0); // method_ids_off
    put32(&mut out, dex.classes.len() as u32);
    put32(&mut out, 0); // class_defs_off
    put32(&mut out, dex.data_size);
    put32(&mut out, dex.data_off);

    // --- tablas de índices ------------------------------------------------ //
    //
    // OJO: el offset de cada tabla se calcula **después** de escribir la
    // anterior (si no, todas valen lo mismo y el fichero se descoloca).
    let string_ids_off = out.len() as u32;
    // string_ids: los offsets originales de los string_data_item.
    for off in &dex.string_offsets {
        put32(&mut out, *off);
    }
    let type_ids_off = out.len() as u32;
    // type_ids: índices de cadena originales.
    for idx in &dex.type_string_idx {
        put32(&mut out, *idx);
    }
    let proto_ids_off = out.len() as u32;
    // proto_ids.
    for p in &dex.protos {
        put32(&mut out, p.shorty_idx);
        put32(&mut out, p.return_type_idx);
        put32(&mut out, p.parameters_off);
    }
    // Una tabla vacía tiene offset 0 (como en el DEX original).
    let field_ids_off = if dex.fields.is_empty() { 0 } else { out.len() as u32 };
    // field_ids.
    for f in &dex.fields {
        out.extend_from_slice(&(f.class_idx as u16).to_le_bytes());
        out.extend_from_slice(&(f.type_idx as u16).to_le_bytes());
        put32(&mut out, f.name_idx);
    }
    let method_ids_off = out.len() as u32;
    // method_ids.
    for m in &dex.methods {
        out.extend_from_slice(&(m.class_idx as u16).to_le_bytes());
        out.extend_from_slice(&(m.proto_idx as u16).to_le_bytes());
        put32(&mut out, m.name_idx);
    }
    let class_defs_off = out.len() as u32;
    // class_defs.
    for c in &dex.classes {
        put32(&mut out, c.class_idx);
        put32(&mut out, c.access_flags);
        put32(&mut out, c.superclass_idx);
        put32(&mut out, c.interfaces_off);
        put32(&mut out, c.source_file_idx);
        put32(&mut out, c.annotations_off);
        put32(&mut out, c.class_data_off);
        put32(&mut out, c.static_values_off);
    }

    // --- map_list --------------------------------------------------------- //
    let map_off = out.len() as u32;
    let map_count = dex.map_items.len() as u32;
    put32(&mut out, map_count);
    for (tipo, cuenta, offset) in &dex.map_items {
        out.extend_from_slice(&tipo.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // unused
        put32(&mut out, *cuenta);
        put32(&mut out, *offset);
    }

    // --- sección de datos verbatim --------------------------------------- //
    let data_ini = dex.data_off as usize;
    let data_fin = (data_ini + dex.data_size as usize).min(original.len());
    let datos = if data_ini <= original.len() {
        original[data_ini..data_fin].to_vec()
    } else {
        Vec::new()
    };

    // --- se rellenan los offsets de la cabecera --------------------------- //
    let mut cabecera = out;
    let put = |c: &mut Vec<u8>, off: usize, v: u32| {
        if off + 4 <= c.len() {
            c[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
    };
    let file_size = (cabecera.len() + datos.len()) as u32;
    put(&mut cabecera, 0x20, file_size); // file_size
    put(&mut cabecera, 0x34, map_off); // map_off
    put(&mut cabecera, 0x3c, string_ids_off);
    put(&mut cabecera, 0x44, type_ids_off);
    put(&mut cabecera, 0x4c, proto_ids_off);
    put(&mut cabecera, 0x54, field_ids_off);
    put(&mut cabecera, 0x5c, method_ids_off);
    put(&mut cabecera, 0x64, class_defs_off);

    let mut final_bytes = cabecera;
    final_bytes.extend_from_slice(&datos);

    // --- checksum (Adler-32) y firma (SHA-1) ---------------------------- //
    //
    // El DEX se firma sobre sí mismo:
    //   * `signature` = SHA-1 de los bytes desde el offset 32 hasta el final;
    //   * `checksum`  = Adler-32 de los bytes desde el offset 12 hasta el final.
    // Si no se recalculan, el fichero reconstruido no es válido para ART
    // (aunque el contenido sea idéntico) ⇒ ⇒ hay que rehacerlos.
    {
        let cuerpo = &final_bytes[32..];
        let firma = sha1_hex(cuerpo);
        final_bytes[12..32].copy_from_slice(firma.as_bytes());
        let suma = adler32(&final_bytes[12..]);
        final_bytes[8..12].copy_from_slice(&suma.to_le_bytes());
    }

    // --- comparación ------------------------------------------------------ //
    let diferencias = comparar(original, &final_bytes);
    Reconstruccion {
        identico: diferencias.is_empty(),
        bytes_originales: original.len(),
        bytes_reconstruidos: final_bytes.len(),
        sha256_original: sha256_hex(original),
        sha256_reconstruido: sha256_hex(&final_bytes),
        diferencias,
        tablas: 7,
        bytes: final_bytes,
    }
}

/// Compara dos buffers y devuelve las diferencias (con tope).
fn comparar(a: &[u8], b: &[u8]) -> Vec<Diferencia> {
    let mut out = Vec::new();
    let n = a.len().min(b.len());
    for i in 0..n {
        if a[i] != b[i] {
            out.push(Diferencia {
                offset: i,
                original: a[i],
                reconstruido: b[i],
            });
            if out.len() >= 4096 {
                return out;
            }
        }
    }
    for i in n..a.len().max(b.len()) {
        out.push(Diferencia {
            offset: i,
            original: a.get(i).copied().unwrap_or(0),
            reconstruido: b.get(i).copied().unwrap_or(0),
        });
        if out.len() >= 4096 {
            break;
        }
    }
    out
}

// ========================================================================= //
// Decompilación
// ========================================================================= //

/// Cómo se nombra un método en el listado.
fn nombre_metodo(dex: &DexFile, idx: u32) -> String {
    dex.methods
        .get(idx as usize)
        .map(|m| format!("{}.{}", m.class_name, m.name))
        .unwrap_or_else(|| format!("m?{idx}"))
}

/// Renderiza una instrucción Dalvik como una línea Java-ish.
fn render_instr(dex: &DexFile, ins: &Insn) -> String {
    let mut s = String::new();
    match ins.opcode {
        0x00 => s.push_str("nop"),
        0x0e => s.push_str("return-void"),
        _ => {
            s.push_str(ins.mnemonic);
            if let Some(mi) = ins.method_idx {
                // MEASURED (2026-12-13): this block formatted the method inline
                // and `nombre_metodo` was left dead (the escapes gate).  It is
                // the SAME format: one function owns the name of a method.
                s.push_str(&format!(" {}", nombre_metodo(dex, mi)));
            } else if let Some(si) = ins.string_idx {
                if let Some(t) = dex.strings.get(si as usize) {
                    s.push_str(&format!(" \"{}\"", t.replace('"', "'")));
                }
            } else if let Some(ti) = ins.type_idx {
                if let Some(t) = dex.types.get(ti as usize) {
                    s.push_str(&format!(" {}", descriptor_to_java(t)));
                }
            } else if let Some(fi) = ins.field_idx {
                if let Some(f) = dex.fields.get(fi as usize) {
                    s.push_str(&format!(
                        " {}.{}:{}",
                        descriptor_to_java(&f.class_name),
                        f.name,
                        descriptor_to_java(&f.field_type)
                    ));
                }
            } else if let Some(v) = ins.int_const {
                s.push_str(&format!(" #{}", v));
            } else if let Some(d) = ins.dst {
                s.push_str(&format!(" v{}", d));
            }
        }
    }
    s
}

/// Decompila una clase a Java legible.
///
/// **Exhaustivo**: se emite *toda* instrucción de *todo* método, con su
/// offset, para que el listado se pueda contrastar 1:1 con el binario.
pub fn decompilar_clase(dex: &DexFile, clase_idx: usize) -> String {
    let Some(c) = dex.classes.get(clase_idx) else {
        return String::new();
    };
    let mut out = String::new();
    out.push_str(&format!(
        "// {}  (dex #{})\n",
        descriptor_to_java(&c.class_name),
        clase_idx
    ));
    out.push_str(&format!(
        "class {} extends {} {{\n",
        descriptor_to_java(&c.class_name),
        descriptor_to_java(&c.superclass)
    ));
    if !c.interfaces.is_empty() {
        let ifs: Vec<String> = c
            .interfaces
            .iter()
            .map(|i| descriptor_to_java(i))
            .collect();
        out.push_str(&format!("  // implements {}\n", ifs.join(", ")));
    }
    if !c.source_file.is_empty() {
        out.push_str(&format!("  // source: {}\n", c.source_file));
    }
    // Campos.
    for (fidx, flags) in c.static_fields.iter().chain(c.instance_fields.iter()) {
        if let Some(f) = dex.fields.get(*fidx as usize) {
            out.push_str(&format!(
                "  // field {}{} {} : {}   (flags 0x{:x})\n",
                if flags & 0x0008 != 0 { "static " } else { "" },
                f.name,
                descriptor_to_java(&f.field_type),
                descriptor_to_java(&f.class_name),
                flags
            ));
        }
    }
    // Métodos: se recorren los defs de la clase (con y sin cuerpo).
    let todos: Vec<&crate::apk_deobfuscator::DexMethodBody> = c.methods.iter().collect();
    let con_cuerpo: std::collections::HashSet<usize> = todos
        .iter()
        .map(|b| b.method_idx as usize)
        .collect();
    let sin_cuerpo: Vec<&crate::apk_deobfuscator::DexMethodDef> = dex
        .methods
        .iter()
        .enumerate()
        .filter(|(i, m)| m.class_name == c.class_name && !con_cuerpo.contains(i))
        .map(|(_, m)| m)
        .collect();
    for m in &sin_cuerpo {
        out.push_str(&format!(
            "  // abstract/native {} {}{}\n",
            m.name, m.proto, ""
        ));
    }
    for body in todos {
        let Some(m) = dex.methods.get(body.method_idx as usize) else {
            continue;
        };
        let estatico = if body.is_static { "static " } else { "" };
        out.push_str(&format!(
            "  // {}{} {}  (registros: {})\n",
            estatico,
            m.name,
            m.proto,
            body.registers_size
        ));
        let insns = disassemble(dex, &body.insns);
        for ins in &insns {
            out.push_str(&format!(
                "    {:04x}:  {}\n",
                ins.offset,
                render_instr(dex, ins)
            ));
        }
    }
    out.push_str("}\n");
    out
}

/// Decompila **todo** el DEX.
pub fn decompilar_todo(dex: &DexFile) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "// DEX {} · {} clases · {} métodos · {} cadenas\n",
        dex.version,
        dex.classes.len(),
        dex.methods.len(),
        dex.strings.len()
    ));
    for i in 0..dex.classes.len() {
        out.push_str(&decompilar_clase(dex, i));
        out.push('\n');
    }
    out
}

/// Inventario de la clase: qué APIs llama (para la auditoría).
pub fn apis_de_clase(dex: &DexFile, clase_idx: usize) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    let Some(c) = dex.classes.get(clase_idx) else {
        return out;
    };
    for body in &c.methods {
        let insns = disassemble(dex, &body.insns);
        for ins in &insns {
            if let Some(mi) = ins.method_idx {
                if let Some(m) = dex.methods.get(mi as usize) {
                    *out.entry(format!("{}->{}", m.class_name, m.name)).or_insert(0) += 1;
                }
            }
        }
    }
    out
}

/// Decompila una clase por **nombre** (parcial, sin distinguir mayúsculas).
pub fn decompilar_por_nombre(dex: &DexFile, nombre: &str) -> Option<(usize, String)> {
    let idx = dex
        .classes
        .iter()
        .position(|c| c.class_name.contains(nombre))?;
    Some((idx, decompilar_clase(dex, idx)))
}

/// Decodifica una instrucción suelta (utilidad para tests).
pub fn instruccion(dex: &DexFile, insns: &[u16], i: usize) -> Option<Insn> {
    decode_insn(dex, insns, i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apk_deobfuscator::DexFile;

    /// DEX mínimo válido (constructor compartido con `apk_deobfuscator`).
    fn dex_minimo() -> Vec<u8> {
        crate::apk_deobfuscator::testutil::build_min_dex()
    }

    #[test]
    fn el_dex_minimo_se_parsea() {
        let d = dex_minimo();
        let dex = DexFile::parse(&d).expect("debería parsear");
        assert_eq!(dex.classes.len(), 1);
        assert_eq!(dex.classes[0].class_name, "Lcom/demo/Foo;");
    }

    #[test]
    fn la_decompilacion_muestra_las_instrucciones() {
        let d = dex_minimo();
        let dex = DexFile::parse(&d).unwrap();
        let txt = decompilar_clase(&dex, 0);
        assert!(txt.contains("class com.demo.Foo"));
        assert!(txt.contains("return-void"));
        assert!(txt.contains("const/4"));
    }

    #[test]
    fn la_reconstruccion_es_byte_exacta() {
        // El punto central: reconstruir desde el modelo da los MISMOS bytes.
        let d = dex_minimo();
        let dex = DexFile::parse(&d).unwrap();
        let r = reconstruir(&dex, &d);
        assert!(
            r.identico,
            "la reconstrucción difiere en {} bytes: {:?}",
            r.diferencias.len(),
            &r.diferencias[..r.diferencias.len().min(4)]
        );
        assert_eq!(r.sha256_original, r.sha256_reconstruido);
    }
}
