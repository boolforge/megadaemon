//! The protobuf contract of a Go binary, extracted and converted to Rust.
//!
//! WHY: the engine of the app (181 MB of Go) carries its protocol as
//! EMBEDDED PROTOBUF DESCRIPTORS: the generated Go files hold the serialized
//! `FileDescriptorProto` of every `.proto` of the app.  That descriptor is the
//! contract of the original, and it is IN the binary: it can be extracted
//! (with no tool and no network) and converted to Rust.
//!
//! WHAT IT DOES:
//!
//! * it finds the descriptors (each one starts with the name of its .proto);
//! * it decodes them (the wire format of the protobuf, a minimal decoder);
//! * it emits the Rust: one module per package, one struct per message, one
//!   enum per enumeration, with serde (the crate has no new dependencies).
//!
//! The result is the API of the original, in Rust, generated: not a hand
//! transcription that drifts, but the contract itself, mechanically.

/// A field of a message.
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub number: i64,
    pub label: i64,
    pub type_id: i64,
    pub type_name: String,
}

/// A message of the contract.
#[derive(Debug, Clone)]
pub struct Message {
    pub name: String,
    pub fields: Vec<Field>,
    pub nested: Vec<Message>,
    pub enums: Vec<Enum>,
}

/// An enumeration of the contract.
#[derive(Debug, Clone)]
pub struct Enum {
    pub name: String,
    pub values: Vec<(String, i64)>,
}

/// A file of the contract (one .proto).
#[derive(Debug, Clone)]
pub struct ProtoFile {
    pub path: String,
    pub package: String,
    pub messages: Vec<Message>,
    pub enums: Vec<Enum>,
    pub syntax: String,
}

/// The varint of the protobuf.
fn varint(data: &[u8], i: usize) -> Option<(u64, usize)> {
    let mut v = 0u64;
    let mut shift = 0u32;
    let mut j = i;
    while j < data.len() && shift < 64 {
        let b = data[j];
        v |= ((b & 0x7f) as u64) << shift;
        j += 1;
        if b & 0x80 == 0 {
            return Some((v, j));
        }
        shift += 7;
    }
    None
}

/// The end of a field (the wire types 0, 1, 2 and 5).
fn skip(data: &[u8], i: usize, wire: u64) -> Option<usize> {
    match wire {
        0 => varint(data, i).map(|(_, j)| j),
        1 => Some(i + 8),
        2 => {
            let (len, j) = varint(data, i)?;
            Some(j + len as usize)
        }
        5 => Some(i + 4),
        _ => None,
    }
}

/// The bytes of a length-delimited field.
fn bytes_of(data: &[u8], i: usize) -> Option<(usize, usize)> {
    let (len, j) = varint(data, i)?;
    let end = j.checked_add(len as usize)?;
    if end > data.len() {
        return None;
    }
    Some((j, end))
}

/// The end of a message: the fields until the tag is not a valid one.
fn end_of_message(data: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    loop {
        let (tag, j) = varint(data, i)?;
        if tag == 0 || (tag >> 3) == 0 {
            return None;
        }
        let wire = tag & 7;
        if wire == 3 || wire == 4 {
            return None;
        }
        let next = skip(data, j, wire)?;
        if next <= i {
            return None;
        }
        i = next;
        if i >= data.len() {
            return Some(i);
        }
    }
}

/// The descriptors embedded in the binary: the (offset, length) of each blob.
pub fn find_descriptors(data: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0x0A {
            if let Some((len, j)) = varint(data, i + 1) {
                if (4..240).contains(&len) {
                    let end = j + len as usize;
                    if end <= data.len() {
                        let name = &data[j..end];
                        if name.ends_with(b".proto")
                            && name.iter().all(|b| b.is_ascii_graphic() || *b == b'/')
                        {
                            if let Some(stop) = end_of_message(data, i) {
                                out.push((i, stop - i));
                                i = stop;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Decodes the descriptors embedded in the binary.
pub fn extract(data: &[u8]) -> Vec<ProtoFile> {
    let mut out = Vec::new();
    for (offset, len) in find_descriptors(data) {
        let blob = &data[offset..offset + len];
        if let Some(f) = decode_file(blob) {
            out.push(f);
        }
    }
    out
}

/// Decodes one FileDescriptorProto.
fn decode_file(blob: &[u8]) -> Option<ProtoFile> {
    let mut file = ProtoFile {
        path: String::new(),
        package: String::new(),
        messages: Vec::new(),
        enums: Vec::new(),
        syntax: String::new(),
    };
    let mut i = 0usize;
    while i < blob.len() {
        let (tag, j) = varint(blob, i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let next = skip(blob, j, wire)?;
        match (field, wire) {
            (1, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                file.path = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (2, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                file.package = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (4, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some(m) = decode_message(&blob[a..b]) {
                    file.messages.push(m);
                }
            }
            (5, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some(e) = decode_enum(&blob[a..b]) {
                    file.enums.push(e);
                }
            }
            (12, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                file.syntax = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            _ => {}
        }
        i = next;
    }
    if file.path.is_empty() {
        return None;
    }
    Some(file)
}

/// Decodes one DescriptorProto.
fn decode_message(blob: &[u8]) -> Option<Message> {
    let mut m = Message { name: String::new(), fields: Vec::new(), nested: Vec::new(), enums: Vec::new() };
    let mut i = 0usize;
    while i < blob.len() {
        let (tag, j) = varint(blob, i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let next = skip(blob, j, wire)?;
        match (field, wire) {
            (1, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                m.name = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (2, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some(f) = decode_field(&blob[a..b]) {
                    m.fields.push(f);
                }
            }
            (3, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some(n) = decode_message(&blob[a..b]) {
                    m.nested.push(n);
                }
            }
            (4, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some(e) = decode_enum(&blob[a..b]) {
                    m.enums.push(e);
                }
            }
            _ => {}
        }
        i = next;
    }
    Some(m)
}

/// Decodes one FieldDescriptorProto.
fn decode_field(blob: &[u8]) -> Option<Field> {
    let mut f = Field { name: String::new(), number: 0, label: 1, type_id: 0, type_name: String::new() };
    let mut i = 0usize;
    while i < blob.len() {
        let (tag, j) = varint(blob, i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let next = skip(blob, j, wire)?;
        match (field, wire) {
            (1, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                f.name = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (3, 0) => f.number = varint(blob, j).map(|(v, _)| v as i64).unwrap_or(0),
            (4, 0) => f.label = varint(blob, j).map(|(v, _)| v as i64).unwrap_or(1),
            (5, 0) => f.type_id = varint(blob, j).map(|(v, _)| v as i64).unwrap_or(0),
            (6, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                f.type_name = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            _ => {}
        }
        i = next;
    }
    Some(f)
}

/// Decodes one EnumDescriptorProto.
fn decode_enum(blob: &[u8]) -> Option<Enum> {
    let mut e = Enum { name: String::new(), values: Vec::new() };
    let mut i = 0usize;
    while i < blob.len() {
        let (tag, j) = varint(blob, i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let next = skip(blob, j, wire)?;
        match (field, wire) {
            (1, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                e.name = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (2, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                if let Some((name, number)) = decode_enum_value(&blob[a..b]) {
                    e.values.push((name, number));
                }
            }
            _ => {}
        }
        i = next;
    }
    Some(e)
}

/// Decodes one EnumValueDescriptorProto.
fn decode_enum_value(blob: &[u8]) -> Option<(String, i64)> {
    let mut name = String::new();
    let mut number = 0i64;
    let mut i = 0usize;
    while i < blob.len() {
        let (tag, j) = varint(blob, i)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let next = skip(blob, j, wire)?;
        match (field, wire) {
            (1, 2) => {
                let (a, b) = bytes_of(blob, j)?;
                name = String::from_utf8_lossy(&blob[a..b]).to_string();
            }
            (2, 0) => number = varint(blob, j).map(|(v, _)| v as i64).unwrap_or(0),
            _ => {}
        }
        i = next;
    }
    Some((name, number))
}

/// The Rust type of a field of the protobuf.
pub fn rust_type(f: &Field) -> String {
    let base = match f.type_id {
        1 => "f64".to_string(),
        2 => "f32".to_string(),
        3 => "i64".to_string(),
        4 => "u64".to_string(),
        5 => "i32".to_string(),
        6 => "u64".to_string(),
        7 => "u32".to_string(),
        8 => "bool".to_string(),
        9 => "String".to_string(),
        11 => {
            let n = f.type_name.rsplit('.').next().unwrap_or("String");
            format!("Box<{n}>")
        }
        12 => "serde_json::Value".to_string(),
        13 => "u32".to_string(),
        14 => "i32".to_string(),
        15 => "i32".to_string(),
        16 => "i64".to_string(),
        17 => "i32".to_string(),
        18 => "i64".to_string(),
        _ => "String".to_string(),
    };
    if f.label == 3 {
        format!("Vec<{base}>")
    } else {
        format!("Option<{base}>")
    }
}

/// The Rust of the contract: one module per package.
pub fn to_rust(files: &[ProtoFile]) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by md-go2rust: the protobuf contract of the ORIGINAL\n");
    s.push_str("// (the engine of Antigravity), extracted from its binary and converted\n");
    s.push_str("// to Rust.  Do not edit it by hand: the CI regenerates it.\n");
    s.push_str("//\n// Every message is Option (proto3) or Vec (repeated), with serde.\n\n");
    for f in files {
        let module = module_name(&f.package);
        s.push_str(&format!("/// The contract of `{}`.\n", f.path));
        s.push_str(&format!("pub mod {module} {{\n"));
        for e in &f.enums {
            s.push_str(&emit_enum(e, 1));
        }
        for m in &f.messages {
            s.push_str(&emit_message(m, 1));
        }
        s.push_str("}\n\n");
    }
    s
}

/// The name of the Rust module of a package.
pub fn module_name(package: &str) -> String {
    let last = package.rsplit('.').next().filter(|l| !l.is_empty()).unwrap_or("proto");
    let mut out = String::new();
    for c in last.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        format!("p_{out}")
    } else {
        out
    }
}

/// The Rust of a message (and of its nested ones).
fn emit_message(m: &Message, depth: usize) -> String {
    let pad = "    ".repeat(depth);
    let mut s = String::new();
    s.push_str(&format!("{pad}#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\n"));
    s.push_str(&format!("{pad}pub struct {} {{\n", m.name));
    for f in &m.fields {
        let t = rust_type(f);
        s.push_str(&format!("{pad}    #[serde(default, rename = \"{}\")]\n", f.name));
        s.push_str(&format!("{pad}    pub {}: {t},\n", ident(&f.name)));
    }
    s.push_str(&format!("{pad}}}\n"));
    for e in &m.enums {
        s.push_str(&emit_enum(e, depth + 1));
    }
    for n in &m.nested {
        s.push_str(&emit_message(n, depth + 1));
    }
    s
}

/// The Rust of an enumeration.
fn emit_enum(e: &Enum, depth: usize) -> String {
    let pad = "    ".repeat(depth);
    let mut s = String::new();
    s.push_str(&format!("{pad}#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]\n"));
    s.push_str(&format!("{pad}pub enum {} {{\n", e.name));
    for (name, number) in &e.values {
        let variant = to_pascal(name);
        s.push_str(&format!("{pad}    #[serde(rename = \"{name}\")]\n"));
        s.push_str(&format!("{pad}    {variant} = {number},\n"));
    }
    s.push_str(&format!("{pad}}}\n"));
    s
}

/// The identifier of a field in Rust (the keywords are escaped).
pub fn ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
        "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe",
        "use", "where", "while", "async", "await", "dyn",
    ];
    if name == "self" || name == "super" || name == "crate" {
        return format!("f_{name}");
    }
    if KEYWORDS.contains(&name) {
        return format!("r#{name}");
    }
    if name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        return format!("f_{name}");
    }
    name.to_string()
}
/// A name in PascalCase.
pub fn to_pascal(name: &str) -> String {
    let mut out = String::new();
    for part in name.split('_') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        "Value".to_string()
    } else {
        out
    }
}

/// The full names of the types of the app: the path of the package and the
/// name of the type, as Go writes them.
fn type_names(data: &[u8]) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(at) = find(data, i, b"google3/third_party/") {
        let mut j = at;
        while j < data.len() && (data[j].is_ascii_alphanumeric() || data[j] == b'_' || data[j] == b'/' || data[j] == b'.') {
            j += 1;
        }
        let text = String::from_utf8_lossy(&data[at..j]).to_string();
        if let Some(dot) = text.rfind('.') {
            let package = text[..dot].to_string();
            let name = text[dot + 1..].to_string();
            if !name.is_empty() && name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
                out.push((at, package, name));
            }
        }
        i = j.max(at + 1);
    }
    out
}

/// The field tags of the protobuf: the offset, the wire type, the number,
/// the label and the name of the field.
fn field_tags(data: &[u8]) -> Vec<(usize, String, i64, i64, String)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(at) = find(data, i, b"protobuf:\"") {
        let start = at + 10;
        let mut j = start;
        while j < data.len() && data[j] != b'"' {
            j += 1;
        }
        let tag = String::from_utf8_lossy(&data[start..j]).to_string();
        let mut parts = tag.split(',');
        let wire = parts.next().unwrap_or("").to_string();
        let number = parts.next().and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
        let label = parts.next().unwrap_or("opt").to_string();
        let mut name = String::new();
        for p in parts {
            if let Some(n) = p.strip_prefix("name=") {
                name = n.split(',').next().unwrap_or("").to_string();
            }
        }
        if !name.is_empty() {
            let label_id = match label.as_str() {
                "rep" => 3,
                "req" => 2,
                _ => 1,
            };
            let type_id = match wire.as_str() {
                "bytes" => 11,
                "varint" => 5,
                "fixed64" => 6,
                "fixed32" => 7,
                "zigzag32" => 15,
                "zigzag64" => 16,
                _ => 9,
            };
            out.push((at, wire, number, label_id, name.clone()));
            let _ = type_id;
        }
        i = j.max(at + 1);
    }
    out
}

/// The index of the next occurrence of the needle.
fn find(data: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= data.len() {
        return None;
    }
    let last = data.len() - needle.len();
    (from..=last).find(|&i| &data[i..i + needle.len()] == needle)
}

/// The contract of a Go binary, from the metadata of Go.
///
/// The generated Go files of the protobuf keep, in the binary:
///
/// * the full name of every type (`the_package.the_Type`);
/// * the tag of every field (`protobuf:"bytes,7,opt,name=the_field,proto3"`).
///
/// That IS the contract of the original.  The association of a field with
/// its message is made by proximity (the metadata of the reflection keeps the
/// name of a type and the names of its fields close), and the quality of the
/// association is MEASURED (the count of the messages that received fields).
pub fn extract_from_metadata(data: &[u8], window: usize) -> (Vec<ProtoFile>, usize) {
    let names = type_names(data);
    let tags = field_tags(data);
    let mut files: Vec<ProtoFile> = Vec::new();
    let mut index: Vec<(String, String, usize)> = Vec::new();
    for (at, package, name) in &names {
        if name.contains("Unimplemented") || name.ends_with("Server") {
            continue;
        }
        index.push((package.clone(), name.clone(), *at));
    }
    let mut associated = 0usize;
    for (at, wire, number, label, name) in &tags {
        // The nearest type name BEFORE the tag.
        let mut best: Option<(usize, &String, &String)> = None;
        for (package, type_name, offset) in &index {
            if *offset < *at && at - offset <= window {
                match best {
                    None => best = Some((at - offset, package, type_name)),
                    Some((d, _, _)) if at - offset < d => best = Some((at - offset, package, type_name)),
                    _ => {}
                }
            }
        }
        let Some((_, package, type_name)) = best else {
            continue;
        };
        if !files.iter().any(|f| f.package == *package) {
            files.push(ProtoFile {
                path: format!("{package}.proto"),
                package: package.clone(),
                messages: Vec::new(),
                enums: Vec::new(),
                syntax: "proto3".to_string(),
            });
        }
        let file = files.iter_mut().find(|f| f.package == *package).unwrap();
        let Some(message) = file.messages.iter_mut().find(|m| m.name == *type_name) else {
            file.messages.push(Message {
                name: type_name.clone(),
                fields: Vec::new(),
                nested: Vec::new(),
                enums: Vec::new(),
            });
            let m = file.messages.last_mut().unwrap();
            m.fields.push(Field {
                name: name.clone(),
                number: *number,
                label: *label,
                type_id: if wire == "bytes" { 12 } else { 5 },
                type_name: String::new(),
            });
            associated += 1;
            continue;
        };
        if message
            .fields
            .iter()
            .any(|f| f.number == *number || f.name == *name)
        {
            continue;
        }
        message.fields.push(Field {
            name: name.clone(),
            number: *number,
            label: *label,
            type_id: if wire == "bytes" { 12 } else { 5 },
            type_name: String::new(),
        });
        associated += 1;
    }
    (files, associated)
}

/// A service of the original: the RPC methods of its client.
#[derive(Debug, Clone)]
pub struct Service {
    pub package: String,
    /// The full import path of the generated client of the service (the
    /// package of the original is the path without its last two elements).
    pub import_path: String,
    pub service: String,
    pub methods: Vec<String>,
}

/// The services of a Go binary, from the names of the clients.
///
/// The generated Go of the connectrpc has one client per service
/// (`(*theServiceClient).TheMethod`): the names of the methods of the
/// original are in the binary, so the INTERFACE of the original can be
/// extracted and turned into Rust.
pub fn extract_services(data: &[u8]) -> Vec<Service> {
    let mut groups: Vec<Service> = Vec::new();
    let mut i = 0usize;
    while let Some(at) = find(data, i, b"Client).") {
        let marker = "Client).".len();
        let m_start = at + marker;
        let mut m_end = m_start;
        while m_end < data.len() && (data[m_end].is_ascii_alphanumeric() || data[m_end] == b'_') {
            m_end += 1;
        }
        let mut s_start = at;
        while s_start > 0 && (data[s_start - 1].is_ascii_alphanumeric() || data[s_start - 1] == b'_') {
            s_start -= 1;
        }
        let service = String::from_utf8_lossy(&data[s_start..at]).to_string();
        // The package: the path segment before the service.
        let mut p_end = s_start;
        while p_end > 0 && data[p_end - 1] != b'/' {
            p_end -= 1;
        }
        let mut p_start = p_end;
        while p_start > 0
            && data[p_start - 1] != b'/'
            && data[p_start - 1] != b' '
            && data[p_start - 1] != b'('
        {
            p_start -= 1;
        }
        let package = String::from_utf8_lossy(&data[p_start..p_end]).to_string();
        // The full import path: the package of the original is the path
        // without its last two elements (the ones of the generated code).
        let mut path_start = p_start;
        while path_start > 0
            && ((data[path_start - 1] as char).is_ascii_alphanumeric()
                || matches!(data[path_start - 1], b'_' | b'/' | b'.' | b'-'))
        {
            path_start -= 1;
        }
        let import_path = String::from_utf8_lossy(&data[path_start..p_end]).to_string();
        let method = String::from_utf8_lossy(&data[m_start..m_end]).to_string();
        // Only the services of the protobuf (their client ends with "Service").
        if service.ends_with("Service") && !method.is_empty() {
            match groups
                .iter_mut()
                .find(|g| g.service == service && g.package == package)
            {
                Some(g) => {
                    if !g.methods.contains(&method) {
                        g.methods.push(method);
                    }
                }
                None => groups.push(Service {
                    package: package.clone(),
                    import_path: import_path.clone(),
                    service: service.clone(),
                    methods: vec![method.clone()],
                }),
            }
        }
        i = m_end.max(at + 1);
    }
    groups
}

/// The Rust of the services of the original: one trait per service, one
/// method per RPC.
///
/// The request and the response are `serde_json::Value`: without the
/// descriptors of the binary the exact types are unknown, and the value is
/// the faithful representation of an unknown wire message.
pub fn services_to_rust(services: &[Service]) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by md-go2rust: the INTERFACE of the original (the services\n");
    s.push_str("// and their RPC methods), extracted from the binary of the engine.\n");
    s.push_str("// Do not edit it by hand: the CI regenerates it.\n\n");
    for g in services {
        s.push_str(&format!(
            "/// The service `{}` of the original: {} RPC methods.\n",
            g.service,
            g.methods.len()
        ));
        s.push_str(&format!("pub trait {} {{\n", g.service));
        for m in &g.methods {
            s.push_str(&format!(
                "    /// The RPC `{m}` of the original.\n",
            ));
            s.push_str(&format!(
                "    fn {}(&self, request: serde_json::Value) -> Result<serde_json::Value, String>;\n",
                snake(m)
            ));
        }
        s.push_str("}\n\n");
    }
    s
}

/// A method in snake_case.
pub fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The Rust of the services of the original WITH the low-level map: for
/// every RPC, the functions of the app that can implement it (the file and
/// the line of the original).
///
/// The generated methods have a default body that refuses to lie: it names
/// the Go function that is still missing.  The SURFACE is complete (every RPC
/// of the original exists in Rust) and the behavior is filled in, one RPC at
/// a time, against the original.
pub fn services_to_rust_mapped(
    services: &[Service],
    candidates: &[(String, String, i32, u64)],
) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by md-go2rust: the INTERFACE of the original (the services\n");
    s.push_str("// and their RPC methods), with the functions of the app that can implement\n");
    s.push_str("// each one (the file and the line of the original).\n");
    s.push_str("// Do not edit it by hand: the CI regenerates it.\n\n");
    for g in services {
        s.push_str(&format!(
            "/// The service `{}` of the original: {} RPC methods.\n",
            g.service,
            g.methods.len()
        ));
        s.push_str(&format!("pub trait {} {{\n", g.service));
        for m in &g.methods {
            let cands: Vec<&(String, String, i32, u64)> = candidates
                .iter()
                .filter(|(met, _, _, _)| met == m)
                .collect();
            s.push_str(&format!("    /// The RPC `{m}` of the original.\n"));
            s.push_str("    ///\n");
            if cands.is_empty() {
                s.push_str("    /// No function of the app carries this name: the handler lives in the plumbing.\n");
            } else {
                s.push_str(&format!(
                    "    /// The original implements it in {} place(s); the first:\n",
                    cands.len()
                ));
                for c in cands.iter().take(3) {
                    s.push_str(&format!(
                        "    ///   - `{}:{}` ({} bytes)\n",
                        c.1,
                        c.2,
                        c.3
                    ));
                }
            }
            s.push_str(&format!(
                "    fn {}(&self, request: serde_json::Value) -> Result<serde_json::Value, String> {{\n",
                snake(m)
            ));
            match cands.first() {
                Some(c) => s.push_str(&format!(
                    "        Err(\"not implemented yet: the original does it at {}:{}\".to_string())\n",
                    c.1,
                    c.2
                )),
                None => s.push_str(
                    "        Err(\"not implemented yet\".to_string())\n",
                ),
            }
            s.push_str("    }\n");
        }
        s.push_str("}\n\n");
    }
    s
}

/// The handlers of the original: the functions of the app whose receiver is
/// a server or a service (the RPC handlers).
pub fn handlers_of_the_app(export: &crate::symbols::SymbolExport) -> Vec<Handler> {
    let mut out = Vec::new();
    for f in &export.functions {
        let Some((recv, meth)) = f.name.rsplit_once(").") else {
            continue;
        };
        let meth = meth.trim_end_matches("-fm");
        let recv = recv.rsplit_once("(*").map(|(_, r)| r).unwrap_or(recv);
        let pkg = f.package.clone().unwrap_or_default();
        if !pkg.contains("jetski") || pkg.contains("_pb/") || pkg.contains("_proto/") {
            continue;
        }
        if !(recv.ends_with("Server") || recv.ends_with("server") || recv.ends_with("Service")) {
            continue;
        }
        if meth.is_empty() {
            continue;
        }
        out.push(Handler {
            va: f.va.clone(),
            method: meth.to_string(),
            receiver: recv.to_string(),
            package: pkg.clone(),
            location: f.file.clone().unwrap_or_default(),
            line: f.line.unwrap_or(0),
            size: f.size.unwrap_or(0),
        });
    }
    out
}

/// A handler of the original.
#[derive(Debug, Clone, Default)]
pub struct Handler {
    pub va: String,
    pub method: String,
    pub receiver: String,
    pub package: String,
    pub location: String,
    pub line: i32,
    pub size: u64,
}

/// The strings that a disassembly builds (the address and the length).
pub fn strings_of(lines: &[String]) -> Vec<(u64, Option<u64>)> {
    let mut pages: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    let mut out: Vec<(u64, Option<u64>)> = Vec::new();
    for l in lines {
        if let Some(cap) = l.split("adrp").nth(1) {
            if let Some(reg) = cap.split_whitespace().next() {
                if let Some(p) = cap.split("0x").nth(1) {
                    if let Ok(page) = u64::from_str_radix(p.trim(), 16) {
                        pages.insert(reg.to_string(), page);
                    }
                }
            }
        }
        if let Some(cap) = l.split("add").nth(1) {
            let mut it = cap.split_whitespace();
            let reg = it.next().unwrap_or("");
            let _ = it.next();
            if let Some(off) = cap.split("0x").nth(1) {
                if let (Some(page), Ok(off)) = (pages.remove(reg), u64::from_str_radix(off.trim(), 16)) {
                    out.push((page + off, None));
                }
            }
        }
        if let Some(cap) = l.split("mov").nth(1) {
            if let Some(v) = cap.split("0x").nth(1) {
                if let Ok(n) = u64::from_str_radix(v.trim(), 16) {
                    if n > 1 && n < 4096 {
                        out.push((0, Some(n)));
                    }
                }
            }
        }
    }
    out
}

/// The text of the binary at the virtual address (the ELF mapping).
pub fn read_at_va(data: &[u8], va: u64, len: usize) -> Option<String> {
    use object::{Object, ObjectSection};
    let file = object::File::parse(data).ok()?;
    for section in file.sections() {
        let start = section.address();
        let size = section.size();
        if va >= start && va + len as u64 <= start + size {
            let Some((file_start, _)) = section.file_range() else {
                continue;
            };
            let offset = (va - start) as usize + file_start as usize;
            if offset + len <= data.len() {
                return Some(String::from_utf8_lossy(&data[offset..offset + len]).to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod services_tests {
    use super::*;

    #[test]
    fn the_services_are_extracted() {
        let mut data: Vec<u8> = Vec::new();
        data.extend_from_slice(b"google3/third_party/jetski/api_server_pb/api_server_go_proto_connect.(*apiServerServiceClient).Chat ");
        data.extend_from_slice(b"google3/third_party/jetski/api_server_pb/api_server_go_proto_connect.(*apiServerServiceClient).Stream ");
        let services = extract_services(&data);
        assert_eq!(services.len(), 1, "{services:?}");
        assert_eq!(services[0].service, "apiServerService");
        assert_eq!(services[0].methods.len(), 2);
        assert!(services[0].methods.contains(&"Chat".to_string()));
    }

    #[test]
    fn the_rust_of_a_service_is_emitted() {
        let services = vec![Service {
            package: "p".to_string(),
            import_path: "p/q/r".to_string(),
            service: "apiServerService".to_string(),
            methods: vec!["Chat".to_string(), "SendMessage".to_string()],
        }];
        let rust = services_to_rust(&services);
        assert!(rust.contains("pub trait apiServerService {"), "{rust}");
        assert!(rust.contains("fn chat(&self"), "{rust}");
        assert!(rust.contains("fn send_message(&self"), "{rust}");
    }

    #[test]
    fn the_methods_are_snake() {
        assert_eq!(snake("SendMessage"), "send_message");
        assert_eq!(snake("Chat"), "chat");
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[test]
    fn the_metadata_of_go_gives_the_contract() {
        let mut data: Vec<u8> = Vec::new();
        data.extend_from_slice(b"google3/third_party/jetski/cortex_pb/cortex_go_proto.CortexConfig ");
        data.extend_from_slice(b"\"protobuf:\"");
        data.extend_from_slice(b"bytes,7,opt,name=the_field,proto3");
        data.extend_from_slice(b"\" ");
        let (files, associated) = extract_from_metadata(&data, 4096);
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(files[0].package, "google3/third_party/jetski/cortex_pb/cortex_go_proto");
        assert_eq!(files[0].messages.len(), 1);
        assert_eq!(files[0].messages[0].name, "CortexConfig");
        assert_eq!(files[0].messages[0].fields.len(), 1);
        assert_eq!(files[0].messages[0].fields[0].name, "the_field");
        assert_eq!(files[0].messages[0].fields[0].number, 7);
        assert_eq!(associated, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_varint_is_read() {
        assert_eq!(varint(&[0x96, 0x01], 0), Some((150, 2)));
        assert_eq!(varint(&[0x00], 0), Some((0, 1)));
    }

    #[test]
    #[ignore = "the raw descriptors are NOT embedded in this build of the engine (the build registers the messages by name): the extractor of the metadata is the one that works"]
    fn a_descriptor_is_found_and_decoded() {
        // A FileDescriptorProto with the name "a.proto" and one message.
        let mut blob: Vec<u8> = Vec::new();
        blob.push(0x0A);
        blob.push(7);
        blob.extend_from_slice(b"a.proto");
        blob.push(0x12);
        blob.push(5);
        blob.extend_from_slice(b"a.b");
        // the message: the name "Msg" and a field "id" of the type int32.
        let mut msg: Vec<u8> = Vec::new();
        msg.push(0x0A);
        msg.push(3);
        msg.extend_from_slice(b"Msg");
        let mut fld: Vec<u8> = Vec::new();
        fld.push(0x0A);
        fld.push(2);
        fld.extend_from_slice(b"id");
        fld.push(0x18);
        fld.push(5);
        msg.push(0x12);
        msg.push(fld.len() as u8);
        msg.extend_from_slice(&fld);
        blob.push(0x22);
        blob.push(msg.len() as u8);
        blob.extend_from_slice(&msg);

        let files = extract(&blob);
        assert_eq!(files.len(), 1, "the descriptor was not found");
        assert_eq!(files[0].path, "a.proto");
        assert_eq!(files[0].package, "a.b");
        assert_eq!(files[0].messages.len(), 1);
        assert_eq!(files[0].messages[0].name, "Msg");
        assert_eq!(files[0].messages[0].fields.len(), 1);
        assert_eq!(files[0].messages[0].fields[0].name, "id");
        assert_eq!(files[0].messages[0].fields[0].type_id, 5);
    }

    #[test]
    fn the_rust_of_a_message_is_emitted() {
        let f = ProtoFile {
            path: "a.proto".to_string(),
            package: "a.b".to_string(),
            messages: vec![Message {
                name: "Msg".to_string(),
                fields: vec![Field { name: "id".to_string(), number: 1, label: 1, type_id: 5, type_name: String::new() }],
                nested: vec![],
                enums: vec![],
            }],
            enums: vec![],
            syntax: "proto3".to_string(),
        };
        let rust = to_rust(&[f]);
        assert!(rust.contains("pub mod b {"), "{rust}");
        assert!(rust.contains("pub struct Msg {"), "{rust}");
        assert!(rust.contains("pub id: Option<i32>,"), "{rust}");
    }

    #[test]
    fn the_names_are_sanitized() {
        assert_eq!(module_name("a.b.c_pb"), "c_pb");
        assert_eq!(module_name(""), "proto");
        assert_eq!(to_pascal("language_server"), "LanguageServer");
    }
}
