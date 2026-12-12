//! md-proto-regen - rebuilds the .proto files of a protobuf descriptor set.
//!
//! WHAT IT IS
//! ----------
//! The native replacement of tools/proto-regen/proto_a_texto.py (the script
//! is preserved in artifacts/preserved/tools/proto-regen/proto_a_texto.py).
//! It reads a FileDescriptorSet (the bytes that protoc-gen-go embeds in the
//! binary) and writes one .proto file per descriptor, with the syntax, the
//! package, the imports, the options, the messages (with their fields, the
//! oneofs, the maps, the groups and the reserved ranges), the enums, the
//! services and the extensions.
//!
//! The text is generated from the DESCRIPTOR, not from the Go code: that is
//! the right way (the generated Go is 65,230 of the 161,682 functions of the
//! binary).
//!
//! THE DECISIONS (measured over the 557 descriptors that were extracted)
//!   * The types are written with the name RELATIVE to the package when they
//!     are in the same package (the same as protoc) and with the full name
//!     when they are in another one.  That way protoc resolves them the same
//!     as in the original.
//!   * The maps are rebuilt from the nested message with
//!     options.map_entry = true (that is how protobuf represents them).
//!   * The label: in proto2 the optional/required/repeated are written; in
//!     proto3 and editions only the optional of the fields proto3_optional
//!     is written (the others are implicitly optional and protoc refuses the
//!     optional in a normal proto3).
//!   * The custom options (the extensions of FileOptions and family, the
//!     field >= 1000) CANNOT be re-emitted without the definitions of those
//!     extensions: they are listed apart in the TSV of the options that are
//!     not representable, so that the data is not lost and nothing is
//!     invented.
//!
//! USAGE
//! -----
//!     md-proto-regen --descriptor-set FILE --out DIR [--stats FILE]
//!                     [--no-representables FILE] [--max-edition N]
//!                     [--selftest]
//!
//!     md-proto-regen <binary ELF> [manifest.tsv]
//!
//! The second form extracts the descriptors that the binary embeds and
//! writes the TSV manifest of them (the same as the extraction of the
//! rust-core crate).

use megadaemon_herramientas::json::Json;
use megadaemon_herramientas::sha::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The version of the tool.
const VERSION: &str = "1.0.0";

// / The types of a field (FieldDescriptorProto.Type).
const TIPOS: [(u32, &str); 18] = [
    (1, "double"),
    (2, "float"),
    (3, "int64"),
    (4, "uint64"),
    (5, "int32"),
    (6, "fixed64"),
    (7, "fixed32"),
    (8, "bool"),
    (9, "string"),
    (10, "group"),
    (11, "message"),
    (12, "bytes"),
    (13, "uint32"),
    (14, "enum"),
    (15, "sfixed32"),
    (16, "sfixed64"),
    (17, "sint32"),
    (18, "sint64"),
];

// / The labels of a field (FieldDescriptorProto.Label).
const LABEL_OPTIONAL: u32 = 1;
const LABEL_REQUIRED: u32 = 2;
const LABEL_REPEATED: u32 = 3;

// ---------------------------------------------------------------------------
// The reader of the protobuf wire format
// ---------------------------------------------------------------------------

/// A reader of the protobuf wire format.
struct Lector<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Lector<'a> {
    fn nuevo(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn varint(&mut self) -> Option<u64> {
        let mut res = 0u64;
        let mut shift = 0u32;
        loop {
            if self.pos >= self.buf.len() {
                return None;
            }
            let c = self.buf[self.pos];
            self.pos += 1;
            res |= ((c & 0x7f) as u64) << shift;
            if c & 0x80 == 0 {
                return Some(res);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }

    fn fixed(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.buf.len() {
            return None;
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let l = self.varint()? as usize;
        self.fixed(l)
    }

    fn skip(&mut self, wt: u8) -> Option<()> {
        match wt {
            0 => {
                self.varint()?;
            }
            1 => {
                self.fixed(8)?;
            }
            2 => {
                self.bytes()?;
            }
            5 => {
                self.fixed(4)?;
            }
            _ => return None,
        }
        Some(())
    }
}

/// The text of a field of protobuf (the invalid UTF-8 is replaced).
fn str_of(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

// ---------------------------------------------------------------------------
// The model of the descriptors
// ---------------------------------------------------------------------------

/// A value of an options message.
#[derive(Clone, Debug)]
enum ValorOpcion {
    Varint(u64),
    Bytes(Vec<u8>),
}

/// The options of a message (the field number and its value).
type Opciones = BTreeMap<u32, ValorOpcion>;

/// A field of a message.
#[derive(Clone, Debug, Default)]
struct Campo {
    name: String,
    number: u32,
    label: u32,
    tipo: u32,
    type_name: String,
    extendee: String,
    oneof_index: Option<u32>,
    proto3_optional: bool,
    options: Option<Opciones>,
}

/// A message.
#[derive(Clone, Debug, Default)]
struct Mensaje {
    name: String,
    field: Vec<Campo>,
    nested_type: Vec<Mensaje>,
    enum_type: Vec<Enum>,
    extension_range: Vec<(u32, u32)>,
    extension: Vec<Campo>,
    options: Option<Opciones>,
    oneof_decl: Vec<String>,
    reserved_range: Vec<(u32, u32)>,
    reserved_name: Vec<String>,
}

/// A value of an enum.
#[derive(Clone, Debug, Default)]
struct ValorEnum {
    name: String,
    number: i64,
    deprecated: bool,
}

/// An enum.
#[derive(Clone, Debug, Default)]
struct Enum {
    name: String,
    value: Vec<ValorEnum>,
    options: Option<Opciones>,
    reserved_range: Vec<(u32, u32)>,
    reserved_name: Vec<String>,
}

/// A method of a service.
#[derive(Clone, Debug, Default)]
struct Metodo {
    name: String,
    input_type: String,
    output_type: String,
    client_streaming: bool,
    server_streaming: bool,
    options: Option<Opciones>,
}

/// A service.
#[derive(Clone, Debug, Default)]
struct Servicio {
    name: String,
    method: Vec<Metodo>,
    options: Option<Opciones>,
}

/// A file of the descriptor set.
#[derive(Clone, Debug, Default)]
struct FicheroProto {
    name: String,
    package: String,
    dependency: Vec<String>,
    public_dependency: Vec<u32>,
    weak_dependency: Vec<u32>,
    message_type: Vec<Mensaje>,
    enum_type: Vec<Enum>,
    service: Vec<Servicio>,
    extension: Vec<Campo>,
    options: Option<Opciones>,
    syntax: String,
    edition: Option<i64>,
}

/// Parses a range (the start and the end, the end is exclusive).
fn parse_range(buf: &[u8]) -> Option<(u32, u32)> {
    let mut l = Lector::nuevo(buf);
    let mut ini = 0u32;
    let mut fin = 0u32;
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 0) => ini = l.varint()? as u32,
            (2, 0) => fin = l.varint()? as u32,
            _ => l.skip(wt)?,
        }
    }
    Some((ini, fin))
}

/// Parses the options of a message.
fn parse_options(buf: &[u8]) -> Option<Opciones> {
    let mut out: Opciones = BTreeMap::new();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match wt {
            0 => {
                let v = l.varint()?;
                out.insert(num, ValorOpcion::Varint(v));
            }
            1 | 2 | 5 => {
                let b = if wt == 1 {
                    l.fixed(8)?.to_vec()
                } else if wt == 5 {
                    l.fixed(4)?.to_vec()
                } else {
                    l.bytes()?.to_vec()
                };
                out.insert(num, ValorOpcion::Bytes(b));
            }
            _ => l.skip(wt)?,
        }
    }
    Some(out)
}

/// Parses a field of a message.
fn parse_field(buf: &[u8]) -> Option<Campo> {
    let mut f = Campo::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => f.name = str_of(l.bytes()?),
            (2, 2) => f.extendee = str_of(l.bytes()?),
            (3, 0) => f.number = l.varint()? as u32,
            (4, 0) => f.label = l.varint()? as u32,
            (5, 0) => f.tipo = l.varint()? as u32,
            (6, 2) => f.type_name = str_of(l.bytes()?),
            (8, 2) => f.options = Some(parse_options(l.bytes()?)?),
            (9, 0) => f.oneof_index = Some(l.varint()? as u32),
            (10, 2) => {
                l.bytes()?;
            }
            (17, 0) => f.proto3_optional = l.varint()? != 0,
            _ => l.skip(wt)?,
        }
    }
    Some(f)
}

/// Parses a message.
fn parse_message(buf: &[u8]) -> Option<Mensaje> {
    let mut m = Mensaje::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => m.name = str_of(l.bytes()?),
            (2, 2) => m.field.push(parse_field(l.bytes()?)?),
            (3, 2) => m.nested_type.push(parse_message(l.bytes()?)?),
            (4, 2) => m.enum_type.push(parse_enum(l.bytes()?)?),
            (5, 2) => {
                let b = l.bytes()?;
                m.extension_range.push(parse_range(b)?);
            }
            (6, 2) => m.extension.push(parse_field(l.bytes()?)?),
            (7, 2) => m.options = Some(parse_options(l.bytes()?)?),
            (8, 2) => {
                let b = l.bytes()?;
                let mut o = Lector::nuevo(b);
                let mut nombre = String::new();
                while o.pos < b.len() {
                    let key = o.varint()?;
                    let num = (key >> 3) as u32;
                    let wt = (key & 7) as u8;
                    match (num, wt) {
                        (1, 2) => nombre = str_of(o.bytes()?),
                        _ => o.skip(wt)?,
                    }
                }
                m.oneof_decl.push(nombre);
            }
            (9, 2) => {
                let b = l.bytes()?;
                m.reserved_range.push(parse_range(b)?);
            }
            (10, 2) => m.reserved_name.push(str_of(l.bytes()?)),
            _ => l.skip(wt)?,
        }
    }
    Some(m)
}

/// Parses a value of an enum.
fn parse_enum_value(buf: &[u8]) -> Option<ValorEnum> {
    let mut v = ValorEnum::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => v.name = str_of(l.bytes()?),
            (2, 0) => v.number = l.varint()? as i64,
            (3, 2) => {
                let b = l.bytes()?;
                let o = parse_options(b)?;
                v.deprecated = bool_de(&o, 1);
            }
            _ => l.skip(wt)?,
        }
    }
    Some(v)
}

/// Parses an enum.
fn parse_enum(buf: &[u8]) -> Option<Enum> {
    let mut e = Enum::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => e.name = str_of(l.bytes()?),
            (2, 2) => e.value.push(parse_enum_value(l.bytes()?)?),
            (3, 2) => e.options = Some(parse_options(l.bytes()?)?),
            (4, 2) => {
                let b = l.bytes()?;
                e.reserved_range.push(parse_range(b)?);
            }
            (5, 2) => e.reserved_name.push(str_of(l.bytes()?)),
            _ => l.skip(wt)?,
        }
    }
    Some(e)
}

/// Parses a method of a service.
fn parse_method(buf: &[u8]) -> Option<Metodo> {
    let mut m = Metodo::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => m.name = str_of(l.bytes()?),
            (2, 2) => m.input_type = str_of(l.bytes()?),
            (3, 2) => m.output_type = str_of(l.bytes()?),
            (4, 0) => m.client_streaming = l.varint()? != 0,
            (5, 0) => m.server_streaming = l.varint()? != 0,
            (6, 2) => m.options = Some(parse_options(l.bytes()?)?),
            _ => l.skip(wt)?,
        }
    }
    Some(m)
}

/// Parses a service.
fn parse_service(buf: &[u8]) -> Option<Servicio> {
    let mut s = Servicio::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => s.name = str_of(l.bytes()?),
            (2, 2) => s.method.push(parse_method(l.bytes()?)?),
            (3, 2) => s.options = Some(parse_options(l.bytes()?)?),
            _ => l.skip(wt)?,
        }
    }
    Some(s)
}

/// Parses a file of the descriptor set.
fn parse_fichero(buf: &[u8]) -> Option<FicheroProto> {
    let mut f = FicheroProto::default();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint()?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => f.name = str_of(l.bytes()?),
            (2, 2) => f.package = str_of(l.bytes()?),
            (3, 2) => f.dependency.push(str_of(l.bytes()?)),
            (4, 2) => f.message_type.push(parse_message(l.bytes()?)?),
            (5, 2) => f.enum_type.push(parse_enum(l.bytes()?)?),
            (6, 2) => f.service.push(parse_service(l.bytes()?)?),
            (7, 2) => f.extension.push(parse_field(l.bytes()?)?),
            (8, 2) => f.options = Some(parse_options(l.bytes()?)?),
            (9, 2) => {
                l.bytes()?;
            }
            (10, 0) => f.public_dependency.push(l.varint()? as u32),
            (11, 0) => f.weak_dependency.push(l.varint()? as u32),
            (12, 2) => f.syntax = str_of(l.bytes()?),
            (14, 0) => f.edition = Some(l.varint()? as i64),
            (15, 2) => {
                l.bytes()?;
            }
            _ => l.skip(wt)?,
        }
    }
    Some(f)
}

/// Parses a FileDescriptorSet.
fn parse_descriptor_set(buf: &[u8]) -> Result<Vec<FicheroProto>, String> {
    let mut out = Vec::new();
    let mut l = Lector::nuevo(buf);
    while l.pos < buf.len() {
        let key = l.varint().ok_or("the descriptor set is corrupted")?;
        let num = (key >> 3) as u32;
        let wt = (key & 7) as u8;
        match (num, wt) {
            (1, 2) => {
                let b = l.bytes().ok_or("the descriptor set is corrupted")?;
                out.push(parse_fichero(b).ok_or("the descriptor is corrupted")?);
            }
            _ => l.skip(wt).ok_or("the descriptor set is corrupted")?,
        }
    }
    Ok(out)
}


// ---------------------------------------------------------------------------
// The options that can be written
// ---------------------------------------------------------------------------

/// The kind of a known option.
#[derive(Clone, Copy)]
enum TipoOpcion {
    Bool,
    Str,
    Enum(&'static [(&'static str, u64)]),
}

/// The modes of the optimizer.
const OPTIMIZE_MODE: &[(&str, u64)] = &[
    ("SPEED", 1),
    ("CODE_SIZE", 2),
    ("LITE_RUNTIME", 3),
];

/// The types of the C representation of a string.
const CTYPE: &[(&str, u64)] = &[("STRING", 0), ("CORD", 1), ("STRING_PIECE", 2)];

/// The types of the JavaScript representation.
const JSTYPE: &[(&str, u64)] = &[("JS_NORMAL", 0), ("JS_STRING", 1), ("JS_NUMBER", 2)];

/// The levels of idempotence of a method.
const IDEMPOTENCY: &[(&str, u64)] = &[
    ("IDEMPOTENCY_UNKNOWN", 0),
    ("NO_SIDE_EFFECTS", 1),
    ("IDEMPOTENT", 2),
];

/// The known options of the file.
const OPCIONES_FILE: &[(&str, u32, TipoOpcion)] = &[
    ("java_package", 1, TipoOpcion::Str),
    ("java_outer_classname", 8, TipoOpcion::Str),
    ("java_multiple_files", 10, TipoOpcion::Bool),
    ("java_generate_equals_and_hash", 20, TipoOpcion::Bool),
    ("java_string_check_utf8", 27, TipoOpcion::Bool),
    ("optimize_for", 9, TipoOpcion::Enum(OPTIMIZE_MODE)),
    ("go_package", 11, TipoOpcion::Str),
    ("cc_generic_services", 16, TipoOpcion::Bool),
    ("java_generic_services", 17, TipoOpcion::Bool),
    ("py_generic_services", 18, TipoOpcion::Bool),
    ("php_generic_services", 42, TipoOpcion::Bool),
    ("deprecated", 23, TipoOpcion::Bool),
    ("cc_enable_arenas", 31, TipoOpcion::Bool),
    ("objc_class_prefix", 36, TipoOpcion::Str),
    ("csharp_namespace", 37, TipoOpcion::Str),
    ("swift_prefix", 39, TipoOpcion::Str),
    ("php_class_prefix", 41, TipoOpcion::Str),
    ("php_namespace", 44, TipoOpcion::Str),
    ("php_metadata_namespace", 45, TipoOpcion::Str),
];

/// The known options of a message.
const OPCIONES_MESSAGE: &[(&str, u32, TipoOpcion)] = &[
    ("message_set_wire_format", 1, TipoOpcion::Bool),
    ("no_standard_descriptor_accessor", 2, TipoOpcion::Bool),
    ("deprecated", 3, TipoOpcion::Bool),
];

/// The known options of a field.
const OPCIONES_FIELD: &[(&str, u32, TipoOpcion)] = &[
    ("ctype", 1, TipoOpcion::Enum(CTYPE)),
    ("packed", 2, TipoOpcion::Bool),
    ("jstype", 6, TipoOpcion::Enum(JSTYPE)),
    ("lazy", 5, TipoOpcion::Bool),
    ("deprecated", 3, TipoOpcion::Bool),
    ("weak", 10, TipoOpcion::Bool),
];

/// The known options of an enum.
const OPCIONES_ENUM: &[(&str, u32, TipoOpcion)] = &[
    ("allow_alias", 2, TipoOpcion::Bool),
    ("deprecated", 3, TipoOpcion::Bool),
];

/// The known options of a value of an enum.
const OPCIONES_ENUM_VALUE: &[(&str, u32, TipoOpcion)] = &[("deprecated", 1, TipoOpcion::Bool)];

/// The known options of a service.
const OPCIONES_SERVICE: &[(&str, u32, TipoOpcion)] = &[("deprecated", 33, TipoOpcion::Bool)];

/// The known options of a method.
const OPCIONES_METHOD: &[(&str, u32, TipoOpcion)] = &[
    ("deprecated", 33, TipoOpcion::Bool),
    ("idempotency_level", 34, TipoOpcion::Enum(IDEMPOTENCY)),
];

/// The known options of a class of options message.
fn opciones_conocidas(clase: &str) -> &'static [(&'static str, u32, TipoOpcion)] {
    match clase {
        "FileOptions" => OPCIONES_FILE,
        "MessageOptions" => OPCIONES_MESSAGE,
        "FieldOptions" => OPCIONES_FIELD,
        "EnumOptions" => OPCIONES_ENUM,
        "EnumValueOptions" => OPCIONES_ENUM_VALUE,
        "ServiceOptions" => OPCIONES_SERVICE,
        "MethodOptions" => OPCIONES_METHOD,
        _ => &[],
    }
}

/// The field number of the features of a class of options message.
fn campo_features(clase: &str) -> Option<u32> {
    match clase {
        "FileOptions" => Some(50),
        "MessageOptions" => Some(12),
        "FieldOptions" => Some(21),
        "EnumOptions" => Some(7),
        "EnumValueOptions" => Some(2),
        "ServiceOptions" => Some(34),
        "MethodOptions" => Some(35),
        _ => None,
    }
}

/// The value of a boolean option.
fn bool_de(o: &Opciones, num: u32) -> bool {
    match o.get(&num) {
        Some(ValorOpcion::Varint(v)) => *v != 0,
        Some(ValorOpcion::Bytes(b)) => !b.is_empty() && b[0] != 0,
        None => false,
    }
}

/// The value of an option that is a whole number.
fn varint_de(o: &Opciones, num: u32) -> Option<u64> {
    match o.get(&num) {
        Some(ValorOpcion::Varint(v)) => Some(*v),
        Some(ValorOpcion::Bytes(b)) => {
            if b.is_empty() {
                None
            } else {
                Some(b[0] as u64)
            }
        }
        None => None,
    }
}

/// The text of a string option (with the quotes of proto).
fn cadena_proto(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

// ---------------------------------------------------------------------------
// The index of the messages and the enums
// ---------------------------------------------------------------------------

/// The index of every message and enum of the descriptor set.
#[derive(Default)]
struct Indice {
    mensajes: BTreeMap<String, Mensaje>,
    enums: BTreeMap<String, Enum>,
    todos: std::collections::BTreeSet<String>,
}

impl Indice {
    fn nuevo(ficheros: &[FicheroProto]) -> Indice {
        let mut idx = Indice::default();
        for f in ficheros {
            let pre = if f.package.is_empty() {
                String::new()
            } else {
                format!(".{}", f.package)
            };
            for m in &f.message_type {
                idx.indexar_msg(&pre, m);
            }
            for e in &f.enum_type {
                let clave = format!("{pre}.{}", e.name);
                idx.enums.insert(clave.clone(), e.clone());
                idx.todos.insert(clave);
            }
            for s in &f.service {
                idx.todos.insert(format!("{pre}.{}", s.name));
            }
        }
        idx
    }

    fn indexar_msg(&mut self, pre: &str, m: &Mensaje) {
        let fqn = format!("{pre}.{}", m.name);
        self.mensajes.insert(fqn.clone(), m.clone());
        self.todos.insert(fqn.clone());
        for n in &m.nested_type {
            self.indexar_msg(&fqn, n);
        }
        for e in &m.enum_type {
            let clave = format!("{fqn}.{}", e.name);
            self.enums.insert(clave.clone(), e.clone());
            self.todos.insert(clave);
        }
    }

    /// Whether the message is the synthetic one of a map.
    fn es_map_entry(&self, fqn: &str) -> bool {
        self.mensajes
            .get(fqn)
            .map(|m| {
                m.options
                    .as_ref()
                    .map(|o| bool_de(o, 7))
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// The writer of the .proto text
// ---------------------------------------------------------------------------

/// An identifier of proto has to be valid; if it is not, it is quoted.
fn ident(valor: &str) -> String {
    let mut cs = valor.chars();
    let primero = cs.next();
    let valido = match primero {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {
            cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        _ => false,
    };
    if valido {
        valor.to_string()
    } else {
        cadena_proto(valor)
    }
}

/// Writes the .proto files of a descriptor set.
struct Escritor {
    idx: Indice,
    /// The options that cannot be written (file, where, detail).
    no_representables: Vec<(String, String, String)>,
    /// The editions that were clamped (file, the original, the written one).
    ediciones_ajustadas: Vec<(String, String, String)>,
    max_edition: i64,
}

impl Escritor {
    /// The chain of scopes of the resolution, from the innermost to the
    /// outermost.
    fn cadena_ambitos(ambito: &str) -> Vec<String> {
        let partes: Vec<&str> = ambito
            .trim_start_matches('.')
            .split('.')
            .filter(|s| !s.is_empty())
            .collect();
        let mut out = Vec::new();
        for i in (1..=partes.len()).rev() {
            out.push(partes[..i].join("."));
        }
        out
    }

    /// Whether the symbol exists in that scope.
    fn existe_en(&self, ambito: &str, comp: &str) -> bool {
        let clave = format!(".{ambito}.{comp}");
        if self.idx.mensajes.contains_key(&clave) || self.idx.enums.contains_key(&clave) {
            return true;
        }
        let pre = format!("{clave}.");
        self.idx.todos.iter().any(|k| k.starts_with(&pre))
    }

    /// The name of a type as protoc will resolve it.
    fn nombre_tipo(&self, tipo_fqn: &str, ambito: &str) -> String {
        let fqn = tipo_fqn.trim_start_matches('.').to_string();
        let relativo = if ambito.is_empty() {
            fqn.clone()
        } else {
            let ambito_plano = ambito.trim_start_matches('.');
            if fqn.starts_with(&format!("{ambito_plano}.")) {
                fqn[ambito_plano.len() + 1..].to_string()
            } else {
                fqn.clone()
            }
        };
        let comp = relativo.split('.').next().unwrap_or("").to_string();
        for amb in Self::cadena_ambitos(ambito) {
            if self.existe_en(&amb, &comp) {
                if format!("{amb}.{relativo}") == fqn {
                    return relativo;
                }
                return format!(".{fqn}");
            }
        }
        relativo
    }

    /// The simple type of a field.
    fn tipo_simple(&self, campo: Option<&Campo>, ambito: &str) -> String {
        let Some(c) = campo else {
            return "string".to_string();
        };
        if c.tipo == 11 || c.tipo == 14 {
            return self.nombre_tipo(&c.type_name, ambito);
        }
        self.nombre_de_tipo(c.tipo)
    }

    /// The name of a type of the enum of protobuf.
    fn nombre_de_tipo(&self, tipo: u32) -> String {
        for (n, t) in TIPOS {
            if n == tipo {
                return t.to_string();
            }
        }
        "bytes".to_string()
    }

    /// The type of a field, whether it is a map, and the types of its keys
    /// and its values.
    fn tipo_campo(&self, campo: &Campo, ambito: &str) -> (String, bool, String, String) {
        if campo.tipo == 11 || campo.tipo == 10 {
            let refn = format!(".{}", campo.type_name.trim_start_matches('.'));
            if campo.label == LABEL_REPEATED && self.idx.es_map_entry(&refn) {
                let entrada = self.idx.mensajes.get(&refn);
                let k = entrada
                    .and_then(|m| m.field.iter().find(|f| f.number == 1))
                    .cloned();
                let v = entrada
                    .and_then(|m| m.field.iter().find(|f| f.number == 2))
                    .cloned();
                let kt = self.tipo_simple(k.as_ref(), ambito);
                let vt = self.tipo_simple(v.as_ref(), ambito);
                return (format!("map<{kt}, {vt}>"), true, kt, vt);
            }
            return (self.nombre_tipo(&campo.type_name, ambito), false, String::new(), String::new());
        }
        if campo.tipo == 14 {
            return (
                self.nombre_tipo(&campo.type_name, ambito),
                false,
                String::new(),
                String::new(),
            );
        }
        (self.nombre_de_tipo(campo.tipo), false, String::new(), String::new())
    }

    /// The lines of the options of a message of options.
    fn opciones_texto(
        &mut self,
        opciones: Option<&Opciones>,
        clase: &str,
        sangria: &str,
        fichero: &str,
        donde: &str,
        permitir_features: bool,
    ) -> Vec<String> {
        let Some(o) = opciones else {
            return Vec::new();
        };
        let mut lineas = Vec::new();
        for (nombre, num, tipo) in opciones_conocidas(clase) {
            let Some(valor) = o.get(num) else {
                continue;
            };
            let texto = match tipo {
                TipoOpcion::Bool => match valor {
                    ValorOpcion::Varint(v) => {
                        if *v != 0 {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        }
                    }
                    ValorOpcion::Bytes(b) => {
                        if !b.is_empty() && b[0] != 0 {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        }
                    }
                },
                TipoOpcion::Str => match valor {
                    ValorOpcion::Bytes(b) => cadena_proto(&str_of(b)),
                    ValorOpcion::Varint(v) => cadena_proto(&v.to_string()),
                },
                TipoOpcion::Enum(tabla) => {
                    let v = match valor {
                        ValorOpcion::Varint(v) => *v,
                        ValorOpcion::Bytes(b) => b.first().copied().unwrap_or(0) as u64,
                    };
                    match tabla.iter().find(|(_, num)| *num == v) {
                        Some((n, _)) => n.to_string(),
                        None => v.to_string(),
                    }
                }
            };
            lineas.push(format!("{sangria}option {nombre} = {texto};"));
        }
        // The features (the FeatureSet) only make sense in the files of the
        // edition.
        if let Some(num) = campo_features(clase) {
            if o.contains_key(&num) {
                if permitir_features {
                    // The features of the field are not written one by one
                    // (the text of a FeatureSet needs the edition).
                    lineas.push(format!("{sangria}option features.<not written>;"));
                } else {
                    self.no_representables.push((
                        fichero.to_string(),
                        donde.to_string(),
                        "features (only valid in the files of the edition)".to_string(),
                    ));
                }
            }
        }
        // The custom options (the fields >= 1000): they cannot be written
        // without the definitions of those extensions.
        let mut nums: Vec<u32> = o
            .keys()
            .copied()
            .filter(|n| *n >= 1000)
            .collect();
        nums.sort_unstable();
        for num in nums {
            self.no_representables.push((
                fichero.to_string(),
                donde.to_string(),
                format!("custom option (field {num})"),
            ));
        }
        lineas
    }

    /// Writes a message.
    fn escribir_mensaje(
        &mut self,
        m: &Mensaje,
        ambito: &str,
        salida: &mut Vec<String>,
        sangria: &str,
        modo: &str,
    ) {
        let pre = if ambito.is_empty() {
            String::new()
        } else {
            format!("{ambito}.")
        };
        let fqn = format!("{pre}{}", m.name);
        salida.push(format!("{sangria}message {} {{", ident(&m.name)));
        let i2 = format!("{sangria}  ");
        let mut por_oneof: BTreeMap<u32, Vec<&Campo>> = BTreeMap::new();
        let mut normales: Vec<&Campo> = Vec::new();
        for f in &m.field {
            if f.proto3_optional {
                normales.push(f);
            } else if let Some(idx) = f.oneof_index {
                por_oneof.entry(idx).or_default().push(f);
            } else {
                normales.push(f);
            }
        }
        let grupos: std::collections::BTreeSet<String> = m
            .field
            .iter()
            .filter(|f| f.tipo == 10)
            .map(|f| {
                f.type_name
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        for f in normales {
            if f.tipo == 10 {
                self.escribir_grupo(f, &fqn, &i2, salida, modo);
            } else {
                self.escribir_campo(f, &fqn, &i2, salida, modo, false, false);
            }
        }
        for (idx, decl) in m.oneof_decl.iter().enumerate() {
            let Some(campos) = por_oneof.get(&(idx as u32)) else {
                // The synthetic oneof of a field proto3_optional.
                continue;
            };
            salida.push(format!("{i2}oneof {} {{", ident(decl)));
            for f in campos {
                self.escribir_campo(f, &fqn, &format!("{i2}  "), salida, modo, true, false);
            }
            salida.push(format!("{i2}}}"));
        }
        for (ini, fin) in &m.reserved_range {
            let fin = fin.saturating_sub(1);
            if fin > *ini {
                salida.push(format!("{i2}reserved {ini} to {fin};"));
            } else {
                salida.push(format!("{i2}reserved {ini};"));
            }
        }
        if !m.reserved_name.is_empty() {
            let nombres: Vec<String> = m
                .reserved_name
                .iter()
                .map(|n| {
                    if modo == "editions" {
                        ident(n)
                    } else {
                        cadena_proto(n)
                    }
                })
                .collect();
            salida.push(format!("{i2}reserved {};", nombres.join(", ")));
        }
        // The extension ranges.
        for (ini, fin) in &m.extension_range {
            if *fin >= 536_870_912 {
                salida.push(format!("{i2}extensions {ini} to max;"));
            } else if fin.saturating_sub(1) > *ini {
                salida.push(format!("{i2}extensions {ini} to {};", fin - 1));
            } else {
                salida.push(format!("{i2}extensions {ini};"));
            }
        }
        let ops = self.opciones_texto(
            m.options.as_ref(),
            "MessageOptions",
            &i2,
            "",
            &fqn,
            modo != "proto2",
        );
        for l in ops {
            salida.push(l);
        }
        for (extendee, exts) in Self::agrupar_extensiones(&m.extension, &fqn) {
            salida.push(format!("{i2}extend {extendee} {{"));
            for e in &exts {
                self.escribir_campo(e, &fqn, &format!("{i2}  "), salida, modo, false, true);
            }
            salida.push(format!("{i2}}}"));
        }
        for e in &m.enum_type {
            self.escribir_enum(e, &fqn, &i2, salida, modo);
        }
        for n in &m.nested_type {
            if self.idx.es_map_entry(&format!("{fqn}.{}", n.name)) {
                continue;
            }
            if grupos.contains(&n.name) {
                // The group was already written inline.
                continue;
            }
            self.escribir_mensaje(n, &fqn, salida, &i2, modo);
        }
        salida.push(format!("{sangria}}}"));
    }

    /// Writes a group of proto2 (a group is a nested message).
    fn escribir_grupo(
        &mut self,
        f: &Campo,
        ambito: &str,
        sangria: &str,
        salida: &mut Vec<String>,
        modo: &str,
    ) {
        let nombre = f.type_name.rsplit('.').next().unwrap_or("").to_string();
        let clave = format!(".{}", f.type_name.trim_start_matches('.'));
        let Some(gm) = self.idx.mensajes.get(&clave).cloned() else {
            self.escribir_campo(f, ambito, sangria, salida, modo, false, false);
            return;
        };
        let prefijo = if f.label == LABEL_REPEATED {
            "repeated "
        } else if f.label == LABEL_REQUIRED {
            "required "
        } else {
            "optional "
        };
        salida.push(format!(
            "{sangria}{prefijo}group {} = {} {{",
            ident(&nombre),
            f.number
        ));
        for sub in &gm.field {
            self.escribir_campo(
                sub,
                &clave,
                &format!("{sangria}  "),
                salida,
                modo,
                false,
                false,
            );
        }
        salida.push(format!("{sangria}}}"));
    }

    /// Writes a field.
    fn escribir_campo(
        &mut self,
        f: &Campo,
        ambito: &str,
        sangria: &str,
        salida: &mut Vec<String>,
        modo: &str,
        en_oneof: bool,
        es_extension: bool,
    ) {
        let (tipo, es_mapa, _k, _v) = self.tipo_campo(f, ambito);
        let mut prefijo = String::new();
        let repetido = f.label == LABEL_REPEATED;
        if !es_mapa {
            if es_extension {
                if repetido {
                    prefijo = "repeated ".to_string();
                } else if modo == "editions" {
                    prefijo = String::new();
                } else if f.label == LABEL_REQUIRED {
                    prefijo = "required ".to_string();
                } else if f.label == LABEL_OPTIONAL {
                    prefijo = "optional ".to_string();
                } else {
                    prefijo = String::new();
                }
            } else if en_oneof {
                prefijo = String::new();
            } else if repetido {
                prefijo = "repeated ".to_string();
            } else if modo == "proto2" {
                if f.label == LABEL_REQUIRED {
                    prefijo = "required ".to_string();
                } else {
                    prefijo = "optional ".to_string();
                }
            } else if modo == "proto3" && f.proto3_optional {
                prefijo = "optional ".to_string();
            }
        }
        let mut partes = vec![format!(
            "{sangria}{prefijo}{tipo} {} = {}",
            ident(&f.name),
            f.number
        )];
        let mut ops: Vec<String> = Vec::new();
        if let Some(o) = &f.options {
            if let Some(v) = varint_de(o, 1) {
                let nombre = CTYPE
                    .iter()
                    .find(|(_, n)| *n == v)
                    .map(|(n, _)| *n)
                    .unwrap_or("STRING");
                ops.push(format!("ctype = {nombre}"));
            }
            if let Some(v) = varint_de(o, 6) {
                let nombre = JSTYPE
                    .iter()
                    .find(|(_, n)| *n == v)
                    .map(|(n, _)| *n)
                    .unwrap_or("JS_NORMAL");
                ops.push(format!("jstype = {nombre}"));
            }
            // The packed only makes sense in the repeated primitive fields.
            let primitivo = f.tipo != 11 && f.tipo != 14 && f.tipo != 10;
            if o.contains_key(&2) && repetido && primitivo {
                let v = bool_de(o, 2);
                ops.push(format!("packed = {}", if v { "true" } else { "false" }));
            }
            if bool_de(o, 3) {
                ops.push("deprecated = true".to_string());
            }
        }
        if !ops.is_empty() {
            partes.push(format!("[{}]", ops.join(", ")));
        }
        let mut linea = partes.join(" ");
        linea.push(';');
        salida.push(linea);
    }

    /// Groups the extensions by the type they extend.
    fn agrupar_extensiones(extensiones: &[Campo], ambito: &str) -> Vec<(String, Vec<Campo>)> {
        let mut grupos: Vec<(String, Vec<Campo>)> = Vec::new();
        for e in extensiones {
            let mut extendee = e.extendee.trim_start_matches('.').to_string();
            if !ambito.is_empty() {
                let plano = ambito.trim_start_matches('.');
                if extendee.starts_with(&format!("{plano}.")) {
                    extendee = extendee[plano.len() + 1..].to_string();
                }
            }
            match grupos.iter_mut().find(|(k, _)| *k == extendee) {
                Some((_, v)) => v.push(e.clone()),
                None => grupos.push((extendee, vec![e.clone()])),
            }
        }
        grupos
    }

    /// Writes an enum.
    fn escribir_enum(
        &mut self,
        e: &Enum,
        ambito: &str,
        sangria: &str,
        salida: &mut Vec<String>,
        modo: &str,
    ) {
        salida.push(format!("{sangria}enum {} {{", ident(&e.name)));
        let i2 = format!("{sangria}  ");
        for v in &e.value {
            let mut partes = vec![format!("{}{} = {}", i2, ident(&v.name), v.number)];
            if v.deprecated {
                partes.push("[deprecated = true]".to_string());
            }
            partes.push(";".to_string());
            salida.push(partes.join(" "));
        }
        for (ini, fin) in &e.reserved_range {
            let fin = fin.saturating_sub(1);
            if fin > *ini {
                salida.push(format!("{i2}reserved {ini} to {fin};"));
            } else {
                salida.push(format!("{i2}reserved {ini};"));
            }
        }
        if !e.reserved_name.is_empty() {
            let nombres: Vec<String> = e
                .reserved_name
                .iter()
                .map(|n| {
                    if modo == "editions" {
                        ident(n)
                    } else {
                        cadena_proto(n)
                    }
                })
                .collect();
            salida.push(format!("{i2}reserved {};", nombres.join(", ")));
        }
        let ops = self.opciones_texto(
            e.options.as_ref(),
            "EnumOptions",
            &i2,
            "",
            ambito,
            modo == "editions",
        );
        for l in ops {
            salida.push(l);
        }
        salida.push(format!("{sangria}}}"));
    }

    /// Writes a service.
    fn escribir_servicio(
        &mut self,
        s: &Servicio,
        ambito: &str,
        salida: &mut Vec<String>,
        sangria: &str,
    ) {
        salida.push(format!("{sangria}service {} {{", ident(&s.name)));
        let i2 = format!("{sangria}  ");
        for m in &s.method {
            let ent = self.nombre_tipo(&m.input_type, ambito);
            let sal = self.nombre_tipo(&m.output_type, ambito);
            let cs = if m.client_streaming { "stream " } else { "" };
            let ss = if m.server_streaming { "stream " } else { "" };
            let mut partes = vec![format!("{i2}rpc {} ({cs}{ent}) returns ({ss}{sal})", ident(&m.name))];
            let mut ops: Vec<String> = Vec::new();
            if let Some(o) = &m.options {
                if bool_de(o, 33) {
                    ops.push("deprecated = true".to_string());
                }
                if let Some(v) = varint_de(o, 34) {
                    let nombre = IDEMPOTENCY
                        .iter()
                        .find(|(_, n)| *n == v)
                        .map(|(n, _)| *n)
                        .unwrap_or("IDEMPOTENCY_UNKNOWN");
                    ops.push(format!("idempotency_level = {nombre}"));
                }
            }
            if !ops.is_empty() {
                let texto: Vec<String> = ops.iter().map(|o| format!("option {o};")).collect();
                partes.push(format!("{{ {} }}", texto.join(" ")));
            }
            let mut linea = partes.join(" ");
            linea.push(';');
            salida.push(linea);
        }
        salida.push(format!("{sangria}}}"));
    }

    /// Writes a file of the descriptor set.
    fn escribir_fichero(&mut self, f: &FicheroProto) -> String {
        let mut salida: Vec<String> = Vec::new();
        salida.push("// Rebuilt from the FileDescriptorProto that the binary embeds.".to_string());
        salida.push(format!("// Rebuilt with md-proto-regen (v{VERSION})."));
        salida.push(format!("// Original file: {}", f.name));
        salida.push(String::new());
        let mut modo = "proto2".to_string();
        if f.syntax == "proto3" {
            salida.push("syntax = \"proto3\";".to_string());
            modo = "proto3".to_string();
        } else if f.syntax == "proto2" {
            salida.push("syntax = \"proto2\";".to_string());
        } else if let Some(ed) = f.edition {
            let mut ed = ed;
            if ed > self.max_edition {
                self.ediciones_ajustadas.push((
                    f.name.clone(),
                    ed.to_string(),
                    self.max_edition.to_string(),
                ));
                ed = self.max_edition;
            }
            salida.push(format!("edition = \"{ed}\";"));
            modo = "editions".to_string();
        } else {
            salida.push("syntax = \"proto2\";".to_string());
        }
        if !f.package.is_empty() {
            salida.push(String::new());
            salida.push(format!("package {};", f.package));
        }
        if !f.dependency.is_empty() {
            salida.push(String::new());
            for (i, dep) in f.dependency.iter().enumerate() {
                let mut modif = "";
                if f.public_dependency.contains(&(i as u32)) {
                    modif = "public ";
                } else if f.weak_dependency.contains(&(i as u32)) {
                    modif = "weak ";
                }
                salida.push(format!("import {modif}\"{dep}\";"));
            }
        }
        let ops = self.opciones_texto(
            f.options.as_ref(),
            "FileOptions",
            "",
            &f.name,
            &f.name,
            modo != "proto2",
        );
        if !ops.is_empty() {
            salida.push(String::new());
            for l in ops {
                salida.push(l);
            }
        }
        let ambito = if f.package.is_empty() {
            String::new()
        } else {
            format!(".{}", f.package)
        };
        if !f.message_type.is_empty() {
            salida.push(String::new());
            for m in &f.message_type {
                self.escribir_mensaje(m, &ambito, &mut salida, "", &modo);
            }
        }
        if !f.enum_type.is_empty() {
            salida.push(String::new());
            for e in &f.enum_type {
                self.escribir_enum(e, &ambito, "", &mut salida, &modo);
            }
        }
        if !f.extension.is_empty() {
            salida.push(String::new());
            for (extendee, exts) in Self::agrupar_extensiones(&f.extension, &ambito) {
                salida.push(format!("extend {extendee} {{"));
                for e in &exts {
                    self.escribir_campo(e, &ambito, "  ", &mut salida, &modo, false, true);
                }
                salida.push("}".to_string());
            }
        }
        if !f.service.is_empty() {
            salida.push(String::new());
            for s in &f.service {
                self.escribir_servicio(s, &ambito, &mut salida, "");
            }
        }
        salida.push(String::new());
        salida.join("\n")
    }
}


// ---------------------------------------------------------------------------
// The extraction of the descriptors that the binary embeds
// ---------------------------------------------------------------------------

/// The specification of a FileDescriptorProto: the field number, the
/// wire-type and whether it is repeated.
const ESPECIFICACION: [(u32, u8, bool); 14] = [
    (1, 2, false),  // name
    (2, 2, false),  // package
    (3, 2, true),   // dependency
    (4, 2, true),   // message_type
    (5, 2, true),   // enum_type
    (6, 2, true),   // service
    (7, 2, true),   // extension
    (8, 2, false),  // options
    (9, 2, false),  // source_code_info
    (10, 0, true),  // public_dependency
    (11, 0, true),  // weak_dependency
    (12, 2, false), // syntax
    (14, 0, false), // edition
    (15, 2, true),  // option_dependency
];

/// Reads a varint of protobuf (None when it is truncated).
fn leer_varint(buf: &[u8], mut i: usize) -> Option<(u64, usize)> {
    let mut res = 0u64;
    let mut shift = 0u32;
    loop {
        if i >= buf.len() {
            return None;
        }
        let c = buf[i];
        i += 1;
        res |= ((c & 0x7f) as u64) << shift;
        if c & 0x80 == 0 {
            return Some((res, i));
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Walks a FileDescriptorProto in a strict way.
///
/// It returns the offset right after the descriptor (the offset where it
/// broke when the path is broken).
fn parse_file_descriptor_proto(buf: &[u8], inicio: usize) -> usize {
    let mut i = inicio;
    let mut vistos: Vec<u32> = Vec::new();
    let mut ultimo = 0u32;
    loop {
        let antes = i;
        let Some((clave, sig)) = leer_varint(buf, i) else {
            return antes;
        };
        i = sig;
        let num = (clave >> 3) as u32;
        let wt = (clave & 7) as u8;
        let Some((_, wt_esperado, repetido)) =
            ESPECIFICACION.iter().find(|(n, _, _)| *n == num).copied()
        else {
            return antes;
        };
        if wt != wt_esperado {
            return antes;
        }
        // protoc serializes in ASCENDING order of the field number.
        if num < ultimo {
            return antes;
        }
        // The singular fields do not repeat.
        if !repetido && vistos.contains(&num) {
            return antes;
        }
        if wt == 2 {
            let Some((ln, sig)) = leer_varint(buf, i) else {
                return antes;
            };
            i = sig;
            let l = ln as usize;
            if i + l > buf.len() {
                return antes;
            }
            i += l;
        } else {
            let Some((_v, sig)) = leer_varint(buf, i) else {
                return antes;
            };
            i = sig;
        }
        vistos.push(num);
        ultimo = num;
    }
}

/// Whether the text is a plausible name of a .proto file.
///
/// It filters the false positives: the payload of the custom options has
/// the same form as a descriptor (the tag 0x0A + the length + the text) but
/// its name carries two dots or upper cases.
pub fn nombre_proto_valido(nombre: &str) -> bool {
    if !nombre.ends_with(".proto") || nombre.len() < 5 {
        return false;
    }
    let head = &nombre[..nombre.len() - 6];
    if head.is_empty() {
        return false;
    }
    let primero = head.chars().next().unwrap_or(' ');
    if !(primero.is_ascii_alphanumeric() || primero == '_') {
        return false;
    }
    head.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '/' || c == '-')
}

/// A PT_LOAD segment of an ELF64.
#[derive(Clone, Copy)]
struct Segmento {
    offset: u64,
    filesz: u64,
    flags: u32,
}

fn u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn u64_le(buf: &[u8], off: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[off..off + 8]);
    u64::from_le_bytes(b)
}

/// The PT_LOAD segments of an ELF64 little-endian.
fn segmentos_elf64(buf: &[u8]) -> Result<Vec<Segmento>, String> {
    if buf.len() < 64 || &buf[0..4] != b"\x7fELF" {
        return Err("it is not an ELF".to_string());
    }
    if buf[4] != 2 {
        return Err("only ELF64 is supported".to_string());
    }
    if buf[5] != 1 {
        return Err("only little-endian is supported".to_string());
    }
    let e_phoff = u64_le(buf, 32) as usize;
    let e_phentsize = u16_le(buf, 54) as usize;
    let e_phnum = u16_le(buf, 56) as usize;
    let mut out = Vec::new();
    for i in 0..e_phnum {
        let off = e_phoff + i * e_phentsize;
        if off + 56 > buf.len() {
            return Err("the table of programs is truncated".to_string());
        }
        let p_type = u32_le(buf, off);
        let p_flags = u32_le(buf, off + 4);
        if p_type != 1 {
            continue;
        }
        out.push(Segmento {
            offset: u64_le(buf, off + 8),
            filesz: u64_le(buf, off + 32),
            flags: p_flags,
        });
    }
    Ok(out)
}

/// The read-only zones of the binary (where the .rodata lives).
fn zonas_solo_lectura(buf: &[u8]) -> Result<Vec<(usize, usize)>, String> {
    const PF_W: u32 = 0x2;
    let mut zonas = Vec::new();
    for s in segmentos_elf64(buf)? {
        if s.flags & PF_W != 0 || s.filesz == 0 {
            continue;
        }
        let ini = s.offset as usize;
        let fin = ini + s.filesz as usize;
        if fin <= buf.len() {
            zonas.push((ini, fin));
        }
    }
    Ok(zonas)
}

/// A descriptor that the binary embeds.
struct Descriptor {
    offset: usize,
    fin: usize,
}

/// Extracts the protobuf descriptors that the binary embeds.
fn extraer_descriptores(buf: &[u8]) -> Result<BTreeMap<String, Descriptor>, String> {
    let mut candidatos: Vec<(usize, String)> = Vec::new();
    for (ini, fin) in zonas_solo_lectura(buf)? {
        let mut i = ini;
        while i < fin {
            if buf[i] != 0x0A {
                i += 1;
                continue;
            }
            let Some((ln, sig)) = leer_varint(buf, i + 1) else {
                i += 1;
                continue;
            };
            let l = ln as usize;
            if !(4..=400).contains(&l) || sig + l > buf.len() {
                i += 1;
                continue;
            }
            let trozo = &buf[sig..sig + l];
            if !trozo.ends_with(b".proto") {
                i += 1;
                continue;
            }
            if !trozo.iter().all(|c| (32..127).contains(c)) {
                i += 1;
                continue;
            }
            if let Ok(nombre) = std::str::from_utf8(trozo) {
                if nombre_proto_valido(nombre) {
                    candidatos.push((i, nombre.to_string()));
                }
            }
            i += 1;
        }
    }
    candidatos.sort_by(|a, b| a.0.cmp(&b.0));
    candidatos.dedup_by(|a, b| a.0 == b.0);

    let mut out: BTreeMap<String, Descriptor> = BTreeMap::new();
    for (offset, nombre) in candidatos {
        let fin = parse_file_descriptor_proto(buf, offset);
        if fin <= offset {
            continue;
        }
        let crudo = &buf[offset..fin];
        // The name (the field 1) has to come first and to match the
        // candidate: if it does not, it is not a FileDescriptorProto.
        if crudo.len() < 2 || crudo[0] != 0x0A {
            continue;
        }
        let Some((ln, sig)) = leer_varint(crudo, 1) else {
            continue;
        };
        let l = ln as usize;
        if sig + l > crudo.len() {
            continue;
        }
        if &crudo[sig..sig + l] != nombre.as_bytes() {
            continue;
        }
        let d = Descriptor { offset, fin };
        match out.get(&nombre) {
            Some(prev) if prev.fin - prev.offset >= d.fin - d.offset => {}
            _ => {
                out.insert(nombre, d);
            }
        }
    }
    Ok(out)
}

/// Extracts the descriptors of a file and writes the TSV manifest.
fn escribir_manifiesto(binario: &Path, salida: &Path) -> Result<usize, String> {
    let buf = fs::read(binario).map_err(|e| format!("cannot read {}: {e}", binario.display()))?;
    let descriptores = extraer_descriptores(&buf)?;
    let mut texto = String::from("name\toffset\tbytes\tsha256\n");
    for (nombre, d) in &descriptores {
        let crudo = &buf[d.offset..d.fin];
        texto.push_str(&format!(
            "{}\t{:#x}\t{}\t{}\n",
            nombre,
            d.offset,
            d.fin - d.offset,
            sha256_hex(crudo)
        ));
    }
    if let Some(dir) = salida.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
    }
    fs::write(salida, texto).map_err(|e| format!("cannot write {}: {e}", salida.display()))?;
    Ok(descriptores.len())
}

// ---------------------------------------------------------------------------
// The command line and the self-test
// ---------------------------------------------------------------------------

/// The usage of the tool.
const USO: &str = "\
usage: md-proto-regen --descriptor-set FILE --out DIR [--stats FILE]
                    [--no-representables FILE] [--max-edition N] [--selftest]
       md-proto-regen <binary ELF> [manifest.tsv]";

/// The options of the tool.
struct Argumentos {
    descriptor_set: Option<PathBuf>,
    out: Option<PathBuf>,
    stats: Option<PathBuf>,
    no_representables: Option<PathBuf>,
    max_edition: i64,
    selftest: bool,
    positional: Vec<String>,
}

/// Parses the command line.
fn parsear_opciones(args: &[String]) -> Result<Argumentos, String> {
    let mut o = Argumentos {
        descriptor_set: None,
        out: None,
        stats: None,
        no_representables: None,
        max_edition: 2024,
        selftest: false,
        positional: Vec::new(),
    };
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].clone();
        match a.as_str() {
            "--descriptor-set" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --descriptor-set needs a value".to_string())?;
                o.descriptor_set = Some(PathBuf::from(v));
            }
            "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --out needs a value".to_string())?;
                o.out = Some(PathBuf::from(v));
            }
            "--stats" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --stats needs a value".to_string())?;
                o.stats = Some(PathBuf::from(v));
            }
            "--no-representables" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --no-representables needs a value".to_string())?;
                o.no_representables = Some(PathBuf::from(v));
            }
            "--max-edition" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --max-edition needs a value".to_string())?;
                o.max_edition = v
                    .parse()
                    .map_err(|_| format!("--max-edition needs a number: {v}"))?;
            }
            "--selftest" => o.selftest = true,
            "--help" | "-h" => {
                println!("{USO}");
                std::process::exit(0);
            }
            otro if otro.starts_with('-') => {
                return Err(format!("unknown option: {otro}"));
            }
            otro => o.positional.push(otro.to_string()),
        }
        i += 1;
    }
    Ok(o)
}

/// Writes the .proto files of a descriptor set.
fn convertir(
    descriptor_set: &Path,
    out: &Path,
    stats_path: Option<&Path>,
    no_representables: Option<&Path>,
    max_edition: i64,
) -> Result<Json, (u16, String)> {
    let buf = fs::read(descriptor_set)
        .map_err(|e| (1, format!("cannot read {}: {e}", descriptor_set.display())))?;
    let ficheros = parse_descriptor_set(&buf).map_err(|e| (1, e))?;
    let idx = Indice::nuevo(&ficheros);
    let mut esc = Escritor {
        idx,
        no_representables: Vec::new(),
        ediciones_ajustadas: Vec::new(),
        max_edition,
    };
    fs::create_dir_all(out).map_err(|e| (1, format!("cannot create {}: {e}", out.display())))?;

    let mut n_proto = 0usize;
    let mut bytes_total = 0usize;
    let mut ordenados: Vec<&FicheroProto> = ficheros.iter().collect();
    ordenados.sort_by(|a, b| a.name.cmp(&b.name));
    for f in ordenados {
        if !nombre_proto_valido(&f.name) {
            return Err((
                1,
                format!("the name of the file is not valid: {}", f.name),
            ));
        }
        if f.name.split('/').any(|c| c == "..") {
            return Err((1, format!("the name of the file escapes: {}", f.name)));
        }
        let texto = esc.escribir_fichero(f);
        let ruta = out.join(&f.name);
        if let Some(dir) = ruta.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| (1, format!("cannot create {}: {e}", dir.display())))?;
        }
        fs::write(&ruta, &texto)
            .map_err(|e| (1, format!("cannot write {}: {e}", ruta.display())))?;
        n_proto += 1;
        bytes_total += texto.len();
    }

    if let Some(ruta) = no_representables {
        let mut texto = String::from("file\twhere\tdetail\n");
        for (f, donde, detalle) in &esc.no_representables {
            texto.push_str(&format!("{f}\t{donde}\t{detalle}\n"));
        }
        fs::write(ruta, texto)
            .map_err(|e| (1, format!("cannot write {}: {e}", ruta.display())))?;
        let ruta2 = ruta.with_extension(format!(
            "{}.editions.tsv",
            ruta
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default()
        ));
        let mut texto = String::from("file\toriginal_edition\twritten_edition\n");
        for (f, o, n) in &esc.ediciones_ajustadas {
            texto.push_str(&format!("{f}\t{o}\t{n}\n"));
        }
        let _ = fs::write(ruta2, texto);
    }

    let total_mensajes: usize = ficheros.iter().map(|f| f.message_type.len()).sum();
    let total_enums: usize = ficheros.iter().map(|f| f.enum_type.len()).sum();
    let stats = Json::Obj(vec![
        ("proto_files".to_string(), Json::Int(n_proto as i64)),
        ("proto_bytes".to_string(), Json::Int(bytes_total as i64)),
        ("top_level_messages".to_string(), Json::Int(total_mensajes as i64)),
        ("top_level_enums".to_string(), Json::Int(total_enums as i64)),
        (
            "services".to_string(),
            Json::Int(ficheros.iter().map(|f| f.service.len()).sum::<usize>() as i64),
        ),
        (
            "total_messages_including_nested".to_string(),
            Json::Int(esc.idx.mensajes.len() as i64),
        ),
        (
            "total_enums_including_nested".to_string(),
            Json::Int(esc.idx.enums.len() as i64),
        ),
        (
            "dependencies".to_string(),
            Json::Int(ficheros.iter().map(|f| f.dependency.len()).sum::<usize>() as i64),
        ),
        (
            "options_not_representable".to_string(),
            Json::Int(esc.no_representables.len() as i64),
        ),
        (
            "editions_clamped".to_string(),
            Json::Int(esc.ediciones_ajustadas.len() as i64),
        ),
    ]);
    if let Some(ruta) = stats_path {
        fs::write(ruta, stats.pretty_indent(2))
            .map_err(|e| (1, format!("cannot write {}: {e}", ruta.display())))?;
    }
    Ok(stats)
}

/// The self-test: the tool with a descriptor set of its own.
fn selftest() -> ExitCode {
    // A FileDescriptorSet with one proto3 file: a message with a nested
    // message, an enum and a service.
    let mut msg = Vec::new();
    pb_string(&mut msg, 1, "ProbeRequest");
    let mut field = Vec::new();
    pb_string(&mut field, 1, "id");
    pb_u64(&mut field, 3, 1);
    pb_u64(&mut field, 4, 1);
    pb_u64(&mut field, 5, 9);
    pb_bytes(&mut msg, 2, &field);
    let mut nested = Vec::new();
    pb_string(&mut nested, 1, "Detail");
    let mut nfield = Vec::new();
    pb_string(&mut nfield, 1, "note");
    pb_u64(&mut nfield, 3, 1);
    pb_u64(&mut nfield, 4, 1);
    pb_u64(&mut nfield, 5, 9);
    pb_bytes(&mut nested, 2, &nfield);
    pb_bytes(&mut msg, 3, &nested);
    let mut ev = Vec::new();
    pb_string(&mut ev, 1, "STATUS_OK");
    pb_u64(&mut ev, 2, 1);
    let mut en = Vec::new();
    pb_string(&mut en, 1, "Status");
    pb_bytes(&mut en, 2, &ev);
    let mut method = Vec::new();
    pb_string(&mut method, 1, "Check");
    pb_string(&mut method, 2, ".demo.v1.ProbeRequest");
    pb_string(&mut method, 3, ".demo.v1.ProbeRequest");
    let mut svc = Vec::new();
    pb_string(&mut svc, 1, "ProbeService");
    pb_bytes(&mut svc, 2, &method);
    let mut file = Vec::new();
    pb_string(&mut file, 1, "demo/v1/probe.proto");
    pb_string(&mut file, 2, "demo.v1");
    pb_bytes(&mut file, 4, &msg);
    pb_bytes(&mut file, 5, &en);
    pb_bytes(&mut file, 6, &svc);
    pb_string(&mut file, 12, "proto3");
    let mut fds = Vec::new();
    pb_bytes(&mut fds, 1, &file);

    let raiz = std::env::temp_dir().join(format!("md-proto-regen-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let pb = raiz.join("fds.pb");
    let out = raiz.join("protos");
    if fs::create_dir_all(&raiz).is_err() || fs::write(&pb, &fds).is_err() {
        eprintln!("[md-proto-regen] SELFTEST FAILED: cannot write the fixture");
        return ExitCode::from(1);
    }
    let stats = match convertir(&pb, &out, None, None, 2024) {
        Ok(s) => s,
        Err((code, msg)) => {
            eprintln!("[md-proto-regen] SELFTEST FAILED: {msg}");
            return ExitCode::from(code as u8);
        }
    };
    let proto = fs::read_to_string(out.join("demo/v1/probe.proto")).unwrap_or_default();
    let ok = proto.contains("syntax = \"proto3\";")
        && proto.contains("package demo.v1;")
        && proto.contains("message ProbeRequest")
        && proto.contains("message Detail")
        && proto.contains("enum Status")
        && proto.contains("service ProbeService")
        && proto.contains("rpc Check")
        && stats.compacto().contains("\"proto_files\":1");
    let _ = fs::remove_dir_all(&raiz);
    if !ok {
        eprintln!("[md-proto-regen] SELFTEST FAILED: the .proto is not the expected one");
        eprintln!("{proto}");
        return ExitCode::from(1);
    }
    println!("SELFTEST OK: the .proto of the fixture is the expected one");
    ExitCode::SUCCESS
}

/// Encodes an unsigned 64-bit integer as a varint of protobuf.
fn pb_varint(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Encodes a field tag of protobuf.
fn pb_tag(out: &mut Vec<u8>, field: u32, wire_type: u8) {
    pb_varint(out, ((field as u64) << 3) | (wire_type as u64));
}

/// Encodes a length-delimited field of protobuf.
fn pb_bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    pb_tag(out, field, 2);
    pb_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Encodes a string field of protobuf.
fn pb_string(out: &mut Vec<u8>, field: u32, s: &str) {
    pb_bytes(out, field, s.as_bytes());
}

/// Encodes a varint field of protobuf.
fn pb_u64(out: &mut Vec<u8>, field: u32, val: u64) {
    pb_tag(out, field, 0);
    pb_varint(out, val);
}

/// The entry point.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match parsear_opciones(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("md-proto-regen: {e}");
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    };
    if o.selftest {
        return selftest();
    }
    // The form of the extraction: md-proto-regen <binary ELF> [manifest.tsv]
    if o.descriptor_set.is_none() {
        if o.positional.is_empty() {
            eprintln!("md-proto-regen: the descriptor set is required (or use --selftest)");
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
        let binario = PathBuf::from(&o.positional[0]);
        let manifiesto = o
            .positional
            .get(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("descriptors.tsv"));
        return match escribir_manifiesto(&binario, &manifiesto) {
            Ok(n) => {
                println!("descriptors extracted: {n}");
                println!("manifest: {}", manifiesto.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("md-proto-regen: {e}");
                ExitCode::from(1)
            }
        };
    }
    let Some(descriptor_set) = o.descriptor_set else {
        return ExitCode::from(2);
    };
    let Some(out) = o.out else {
        eprintln!("md-proto-regen: the option --out is required");
        eprintln!("{USO}");
        return ExitCode::from(2);
    };
    match convertir(
        &descriptor_set,
        &out,
        o.stats.as_deref(),
        o.no_representables.as_deref(),
        o.max_edition,
    ) {
        Ok(stats) => {
            println!("{}", stats.pretty_indent(2));
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            eprintln!("md-proto-regen: {msg}");
            ExitCode::from(code as u8)
        }
    }
}

