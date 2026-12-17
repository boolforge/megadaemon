//! The descriptors of the protobuf of the original: the
//! FileDescriptorProto that the generated Go of Google carries, compressed,
//! inside the binary.
//!
//! It is the FULL contract of the original: every message, every field (with
//! its number and its type) and every service (with the type of its request
//! and of its response).  The metadata of Go only holds the types that the
//! code touches; the descriptor holds all of them.
//!
//! The wire format of the protobuf is read here (the varints, the tags), so
//! no dependency is needed.

/// One field of a message.
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub number: i32,
    pub label: i32,
    pub kind: i32,
    pub type_name: String,
    pub json_name: String,
}

/// One message.
#[derive(Debug, Clone)]
pub struct Message {
    pub name: String,
    pub fields: Vec<Field>,
    pub nested: Vec<Message>,
}

/// One method of a service.
#[derive(Debug, Clone)]
pub struct Method {
    pub name: String,
    pub input_type: String,
    pub output_type: String,
    pub client_streaming: bool,
    pub server_streaming: bool,
}

/// One service.
#[derive(Debug, Clone)]
pub struct Service {
    pub name: String,
    pub methods: Vec<Method>,
}

/// One enum.
#[derive(Debug, Clone)]
pub struct Enum {
    pub name: String,
    pub values: Vec<(String, i32)>,
}

/// One file of the protobuf (the FileDescriptorProto).
#[derive(Debug, Clone)]
pub struct FileDescriptor {
    pub name: String,
    pub package: String,
    pub messages: Vec<Message>,
    pub enums: Vec<Enum>,
    pub services: Vec<Service>,
}

/// The Rust type of a field of a message, as the generated contract writes it.
///
/// It lives here so that the contract and the spec bundle of the parasite
/// speak the SAME types: the body that an LLM writes has to use the types
/// that the contract declares.
pub fn rust_kind(field: &Field) -> String {
    let kind = match field.kind {
        1 | 13 | 14 => "i32",
        2 => "i64",
        3 => "u64",
        4 => "u32",
        5 => "f32",
        6 => "f64",
        8 => "String",
        _ => "serde_json::Value",
    };
    // The label 3 of the protobuf is "repeated".
    if field.label == 3 {
        format!("Vec<{kind}>")
    } else {
        format!("Option<{kind}>")
    }
}

/// The name of a type of the protobuf, as the descriptors number them.
pub fn kind_name(kind: i32) -> &'static str {
    match kind {
        1 => "double",
        2 => "float",
        3 => "int64",
        4 => "uint64",
        5 => "int32",
        6 => "fixed64",
        7 => "fixed32",
        8 => "bool",
        9 => "string",
        10 => "group",
        11 => "message",
        12 => "bytes",
        13 => "uint32",
        14 => "enum",
        15 => "sfixed32",
        16 => "sfixed64",
        17 => "sint32",
        18 => "sint64",
        _ => "unknown",
    }
}

/// The reader of the wire format of the protobuf.
struct Wire<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Wire<'a> {
    fn new(data: &'a [u8]) -> Self {
        Wire { data, at: 0 }
    }

    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = *self.data.get(self.at)?;
            self.at += 1;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }

    fn tag(&mut self) -> Option<(u32, u32)> {
        let value = self.varint()?;
        Some(((value >> 3) as u32, (value & 7) as u32))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = self.varint()? as usize;
        let slice = self.data.get(self.at..self.at + length)?;
        self.at += length;
        Some(slice)
    }

    fn string(&mut self) -> Option<String> {
        Some(String::from_utf8_lossy(self.bytes()?).to_string())
    }

    fn skip(&mut self, kind: u32) -> Option<()> {
        match kind {
            0 => {
                self.varint()?;
            }
            1 => {
                self.at += 8;
            }
            2 => {
                self.bytes()?;
            }
            5 => {
                self.at += 4;
            }
            _ => return None,
        }
        Some(())
    }
}

/// The FileDescriptorProto of a file of the protobuf.
pub fn parse_file(data: &[u8]) -> Option<FileDescriptor> {
    let mut wire = Wire::new(data);
    let mut file = FileDescriptor {
        name: String::new(),
        package: String::new(),
        messages: Vec::new(),
        enums: Vec::new(),
        services: Vec::new(),
    };
    while let Some((field, kind)) = wire.tag() {
        // The FileDescriptorProto ends at its last field (12): the data that
        // follows it in the binary is another literal, and the parser stops
        // there instead of reading it as a message.
        if field == 0 || field > 12 || kind > 5 {
            break;
        }
        match (field, kind) {
            (1, 2) => file.name = wire.string()?,
            (2, 2) => file.package = wire.string()?,
            (4, 2) => file.messages.push(parse_message(wire.bytes()?)?),
            (5, 2) => file.enums.push(parse_enum(wire.bytes()?)?),
            (6, 2) => file.services.push(parse_service(wire.bytes()?)?),
            _ => wire.skip(kind)?,
        }
    }
    Some(file)
}

/// One DescriptorProto.
fn parse_message(data: &[u8]) -> Option<Message> {
    let mut wire = Wire::new(data);
    let mut message = Message {
        name: String::new(),
        fields: Vec::new(),
        nested: Vec::new(),
    };
    while let Some((field, kind)) = wire.tag() {
        match (field, kind) {
            (1, 2) => message.name = wire.string()?,
            (2, 2) => message.fields.push(parse_field(wire.bytes()?)?),
            (3, 2) => message.nested.push(parse_message(wire.bytes()?)?),
            _ => wire.skip(kind)?,
        }
    }
    Some(message)
}

/// One FieldDescriptorProto.
fn parse_field(data: &[u8]) -> Option<Field> {
    let mut wire = Wire::new(data);
    let mut field = Field {
        name: String::new(),
        number: 0,
        label: 0,
        kind: 0,
        type_name: String::new(),
        json_name: String::new(),
    };
    while let Some((tag, kind)) = wire.tag() {
        match (tag, kind) {
            (1, 2) => field.name = wire.string()?,
            (3, 0) => field.number = wire.varint()? as i32,
            (4, 0) => field.label = wire.varint()? as i32,
            (5, 0) => field.kind = wire.varint()? as i32,
            (6, 2) => field.type_name = wire.string()?,
            (10, 2) => field.json_name = wire.string()?,
            _ => wire.skip(kind)?,
        }
    }
    Some(field)
}

/// One EnumDescriptorProto.
fn parse_enum(data: &[u8]) -> Option<Enum> {
    let mut wire = Wire::new(data);
    let mut result = Enum {
        name: String::new(),
        values: Vec::new(),
    };
    while let Some((field, kind)) = wire.tag() {
        match (field, kind) {
            (1, 2) => result.name = wire.string()?,
            (2, 2) => {
                let mut value_wire = Wire::new(wire.bytes()?);
                let mut name = String::new();
                let mut number = 0;
                while let Some((tag, kind)) = value_wire.tag() {
                    match (tag, kind) {
                        (1, 2) => name = value_wire.string()?,
                        (2, 0) => number = value_wire.varint()? as i32,
                        _ => value_wire.skip(kind)?,
                    }
                }
                result.values.push((name, number));
            }
            _ => wire.skip(kind)?,
        }
    }
    Some(result)
}

/// One ServiceDescriptorProto.
fn parse_service(data: &[u8]) -> Option<Service> {
    let mut wire = Wire::new(data);
    let mut service = Service {
        name: String::new(),
        methods: Vec::new(),
    };
    while let Some((field, kind)) = wire.tag() {
        match (field, kind) {
            (1, 2) => service.name = wire.string()?,
            (2, 2) => service.methods.push(parse_method(wire.bytes()?)?),
            _ => wire.skip(kind)?,
        }
    }
    Some(service)
}

/// One MethodDescriptorProto.
fn parse_method(data: &[u8]) -> Option<Method> {
    let mut wire = Wire::new(data);
    let mut method = Method {
        name: String::new(),
        input_type: String::new(),
        output_type: String::new(),
        client_streaming: false,
        server_streaming: false,
    };
    while let Some((field, kind)) = wire.tag() {
        match (field, kind) {
            (1, 2) => method.name = wire.string()?,
            (2, 2) => method.input_type = wire.string()?,
            (3, 2) => method.output_type = wire.string()?,
            (5, 0) => method.client_streaming = wire.varint()? != 0,
            (6, 0) => method.server_streaming = wire.varint()? != 0,
            _ => wire.skip(kind)?,
        }
    }
    Some(method)
}

/// The kind of a field of a message: the Rust type that carries it.
pub fn rust_type_of(field: &Field) -> String {
    let scalar = match field.kind {
        1 => "Option<i32>",
        2 => "Option<i64>",
        3 => "Option<u64>",
        4 => "Option<u32>",
        5 => "Option<f32>",
        6 => "Option<f64>",
        7 => "Option<serde_json::Value>",
        8 => "Option<String>",
        9 | 10 | 11 => "Option<serde_json::Value>",
        12 => "Option<serde_json::Value>",
        13 => "Option<i32>",
        14 => "Option<i32>",
        _ => "Option<serde_json::Value>",
    };
    let _ = scalar;
    "serde_json::Value".to_string()
}

/// The label of a field: 1 optional, 2 required, 3 repeated.
pub fn is_repeated(field: &Field) -> bool {
    field.label == 3
}
