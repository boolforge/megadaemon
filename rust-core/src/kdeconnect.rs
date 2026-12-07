//! **KDE Connect** protocol core in pure Rust.
//!
//! # Qué resuelve
//!
//! Today the swarm's stable channel depends on the **home PC** being
//! on: if it is not, the mobile is blind (the canonical
//! `mdtmfnc.duckdns.org` lo publica ese PC).  Este módulo da la pieza que
//! missing: a **discovery + identity + matching protocol** that
//! works on LAN, without internet and without third parties, with encryption and with a
//! frontera de seguridad explícita (el PIN).
//!
//! # Formato de paquete (compatible con KDE Connect)
//!
//! ```json
//! {"id": "<uuid>", "type": "kdeconnect.pair", "body": {}}
//! ```
//!
//! Es el mismo esquema que usa la app oficial (`NetworkPacket::serialize()`
//! en `kdeconnect-kde`: `id` + `type` + `body`), salvo en el `id`: aquí es
//! un UUID v4 en vez del timestamp en milisegundos (el `id` oficial es un
//! `QVariant`, así que ambos lo aceptan; el nuestro sirve para correlacionar
//! `md.request` ↔ `md.response`).
//!
//! # Descubrimiento
//!
//! * **UDP broadcast** to port **1716** (the official one for KDE Connect) with
//!   un paquete `kdeconnect.identity`, y al puerto **1776** (el del enjambre
//!   MegaDaemon) con un paquete `kdeconnect.discovery` de cuerpo idéntico.
//!   Los dos cuerpos llevan `deviceId`, `deviceName`, `deviceType`,
//!   `protocolVersion`, `incomingCapabilities`, `outgoingCapabilities`,
//!   `tcpPort` y `appName`.
//! * The datagram is **flat JSON**, without framing (as in the official one).
//!
//! # Transporte TCP
//!
//! * Framing **oficial**: JSON compacto + `\n` (verificado contra
//!   `kdeconnect-kde/core/networkpacket.cpp:59` y
//!   `kdeconnect-android/.../BoundedLineReader.kt`).
//! * Framing **alternative** (the swarm request): **2 bytes
//!   big-endian de longitud + payload**.
//! * The two coexist: the *framing* is negotiated in the connection packet in
//!   claro (campo extra `framing`) y, si no viene, se autodetecta por los
//!   primeros bytes (`{` ⇒ newline, otra cosa ⇒ longitud).  Con esto un
//! MegaDaemon node talks to the official app and to another MegaDaemon node.
//!
//! # Cifrado
//!
//! El canal TCP va **cifrado con TLS** (`rustls`, con el proveedor `ring`
//! which is already on the tree).  It starts clear as in the official one (the
//! identity packet is clear, that's what the protocol says), and
//! continuación **ambos extremos suben a TLS**:
//!
//! * the one that **initiated** the TCP connection acts as a **TLS server**,
//! * the one who **accepted** it acts as a TLS **client**,
//!
//! igual que en KDE Connect (`protocol.md`, sección "Device Connection").
//!
//! Each node presents its own **self-signed certificate** (CN =
//! `deviceId`, clave Ed25519) y la confianza se hace por **pinning**: al
//! pair, each side stores the SHA-256 fingerprint of the certificate of the
//! another and from there it demands that it be **exactly** the same.  It is the
//! modelo de SSH (`known_hosts`), no el de una CA.
//!
//! # Frontera de seguridad (lo importante)
//!
//! * An **unpaired node cannot do anything**: the only packet that is
//!   acepta de un par desconocido es `kdeconnect.pair`; el resto se tira.
//! * Pairing **requires 8-digit PIN and explicit confirmation of the
//! user**.  A correct PIN without human confirmation is
//!   `NeedsUserConfirmation`, no `Accept`.
//! * The PIN comparison is **constant time**.
//! * The PIN is **never** saved clear: your digest is saved with salt, and
//! only while the pairing request is pending.
//!
//! # What this module does NOT do
//!
//! * Does not talk to the official KDE Connect app (that requires the handshake
//!   completo de KDE Connect: ver `docs/KDE_CONNECT_Y_SIN_PC.md`).
//! * Does not implement the official app plugins (notifications, SMS,
//! clipboard...).  There is only one minimal control channel here and the
//!   `md.request` que delega en el daemon local.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ═══════════════════════════════════════════════════════════════════════════
// Constantes del protocolo
// ═══════════════════════════════════════════════════════════════════════════

/// Version of the KDE Connect protocol that we implement (the current one).
pub const PROTOCOL_VERSION: u16 = 8;

/// Puerto UDP **oficial** de descubrimiento de KDE Connect.
pub const UDP_PORT_OFFICIAL: u16 = 1716;

/// UDP port **of the swarm** (the one requested by the user).
pub const UDP_PORT_MESH: u16 = 1776;

/// The two ports on which it is listened to and announced.
pub const UDP_PORTS: [u16; 2] = [UDP_PORT_OFFICIAL, UDP_PORT_MESH];

/// Range of TCP ports that KDE Connect uses (the official 1716..=1764).
pub const TCP_PORT_MIN: u16 = 1716;
/// Final del rango de puertos TCP de KDE Connect.
pub const TCP_PORT_MAX: u16 = 1764;

/// Default TCP port of this module.
pub const TCP_PORT_DEFAULT: u16 = 1716;

/// Maximum size of a packet (the official one uses 10 MiB).
pub const MAX_PACKET_SIZE: usize = 10 * 1024 * 1024;

/// Maximum size of the clear identity packet (the official one, 64 KiB).
pub const MAX_IDENTITY_PACKET_SIZE: usize = 64 * 1024;

/// Longitud del PIN de empareado.
pub const PIN_DIGITS: usize = 8;

/// Validity window for a pairing request (30 min, like the official one).
pub const PAIR_REQUEST_TTL_S: u64 = 1_800;

/// Life of a **pending** sandwich request in the warehouse.
pub const PENDING_PAIR_TTL_S: u64 = 300;

/// Tamaño máximo del cuerpo de un `md.request`.
pub const MD_REQUEST_MAX_BODY: usize = 1024 * 1024;

/// Tamaño máximo de la respuesta de un `md.request` que vuelve por el cable.
pub const MD_RESPONSE_MAX_BODY: usize = 256 * 1024;

/// Name of the application that is advertised in discovery.
pub const APP_NAME: &str = "MegaDaemon KDE Connect";

/// Package types used by this module.
pub mod ptype {
    /// Identidad (oficial).  En UDP = descubrimiento; en TCP = conexión.
    pub const IDENTITY: &str = "kdeconnect.identity";
    /// Descubrimiento del enjambre (alias de `identity` con otro tipo).
    pub const DISCOVERY: &str = "kdeconnect.discovery";
    /// Empareado (oficial, extendido con `pin`).
    pub const PAIR: &str = "kdeconnect.pair";
    /// Ping (oficial).
    pub const PING: &str = "kdeconnect.ping";
    /// Pong (respuesta al ping).
    pub const PONG: &str = "kdeconnect.pong";
    /// Eco (el plugin `mock.echo` del oficial).
    pub const ECHO: &str = "kdeconnect.mock.echo";
    /// Own request: "forward this to your local daemon."
    pub const MD_REQUEST: &str = "md.request";
    /// Respuesta propia a [`MD_REQUEST`].
    pub const MD_RESPONSE: &str = "md.response";
}

// ═══════════════════════════════════════════════════════════════════════════
// Aleatoriedad
// ═══════════════════════════════════════════════════════════════════════════

/// Bytes aleatorios criptográficos (usa `ring`, que ya está en el árbol).
pub fn random_bytes(n: usize) -> Vec<u8> {
    use ring::rand::SecureRandom;
    let mut out = vec![0u8; n];
    let rng = ring::rand::SystemRandom::new();
    // `SystemRandom` no puede fallar: si fallara es que el SO está roto.
    rng.fill(&mut out).expect("SystemRandom no puede fallar");
    out
}

/// UUID v4 en formato canónico (con guiones).
pub fn new_uuid() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40; // versión 4
    b[8] = (b[8] & 0x3f) | 0x80; // variante RFC 4122
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// `deviceId` de KDE Connect: UUID v4 **sin guiones** (32 caracteres).
///
/// El oficial exige el patrón `^[a-zA-Z0-9_-]{32,38}$` y genera el id
/// quitando los guiones de un UUID v4 (`protocol.md`).
pub fn new_device_id() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 8-digit PIN generated without bias (reject, not module).
pub fn generate_pin() -> String {
    let mut out = String::with_capacity(PIN_DIGITS);
    while out.len() < PIN_DIGITS {
        for b in random_bytes(16) {
            if b < 250 {
                // 250 = 10 * 25: reject 6 out of 256 to avoid bias.
                out.push(char::from(b'0' + (b % 10)));
                if out.len() == PIN_DIGITS {
                    break;
                }
            }
        }
    }
    out
}

/// Comparación de **tiempo constante** (PIN, huellas).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// ═══════════════════════════════════════════════════════════════════════════
// Paquete
// ═══════════════════════════════════════════════════════════════════════════

/// Paquete del protocolo: `{"id": ..., "type": ..., "body": {...}}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Packet {
    /// Package identifier (UUID v4).  It is used to correlate.
    pub id: String,
    /// Tipo del paquete (`kdeconnect.pair`, `md.request`, ...).
    pub ptype: String,
    /// Cuerpo del paquete.
    pub body: Value,
}

impl Packet {
    /// Paquete nuevo con `id` autogenerado.
    pub fn new(ptype: &str, body: Value) -> Packet {
        Packet {
            id: new_uuid(),
            ptype: ptype.to_string(),
            body,
        }
    }

    /// Paquete con `id` explícito.
    pub fn with_id(id: &str, ptype: &str, body: Value) -> Packet {
        Packet {
            id: id.to_string(),
            ptype: ptype.to_string(),
            body,
        }
    }

    /// Serializa a JSON (el `body` siempre es un objeto).
    pub fn to_json(&self) -> Value {
        let body = if self.body.is_object() {
            self.body.clone()
        } else {
            json!({ "value": self.body })
        };
        json!({ "id": self.id, "type": self.ptype, "body": body })
    }

    /// Serializa a bytes JSON compactos (sin framing).
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.to_json()).unwrap_or_default()
    }

    /// Parse a package from JSON.
    ///
    /// El `id` puede ser string (el nuestro) o número (el oficial lo manda
    /// como timestamp en ms): se normaliza a string.
    pub fn from_json(v: &Value) -> Option<Packet> {
        let ptype = v.get("type").and_then(|t| t.as_str())?.to_string();
        if ptype.is_empty() {
            return None;
        }
        let id = match v.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => new_uuid(),
        };
        let body = v
            .get("body")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));
        let body = if body.is_object() {
            body
        } else {
            json!({ "value": body })
        };
        Some(Packet { id, ptype, body })
    }

    /// Parses a packet from JSON bytes.
    pub fn from_slice(b: &[u8]) -> Option<Packet> {
        let v: Value = serde_json::from_slice(b).ok()?;
        Packet::from_json(&v)
    }

    /// Campo del cuerpo como `&str`.
    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.body.get(key).and_then(|v| v.as_str())
    }

    /// Campo del cuerpo como `u64`.
    pub fn u64_field(&self, key: &str) -> Option<u64> {
        self.body.get(key).and_then(|v| v.as_u64())
    }

    /// Campo del cuerpo como `bool`.
    pub fn bool_field(&self, key: &str) -> Option<bool> {
        self.body.get(key).and_then(|v| v.as_bool())
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Framing del transporte TCP
// ═══════════════════════════════════════════════════════════════════════════

/// Framing del canal TCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// **Oficial de KDE Connect**: JSON compacto + `\n`.
    Newline,
    /// **Del enjambre**: 2 bytes big-endian de longitud + payload.
    LengthPrefixed,
}

impl Framing {
    /// Short name (to be negotiated in the connection packet).
    pub fn name(&self) -> &'static str {
        match self {
            Framing::Newline => "newline",
            Framing::LengthPrefixed => "length",
        }
    }

    /// Traduce el nombre recibido en el paquete de conexión.
    pub fn from_name(s: &str) -> Option<Framing> {
        match s {
            "newline" => Some(Framing::Newline),
            "length" => Some(Framing::LengthPrefixed),
            _ => None,
        }
    }

    /// Package a payload with this framing.
    pub fn encode(&self, payload: &[u8]) -> Vec<u8> {
        match self {
            Framing::Newline => {
                let mut v = Vec::with_capacity(payload.len() + 1);
                v.extend_from_slice(payload);
                v.push(b'\n');
                v
            }
            Framing::LengthPrefixed => {
                let n = payload.len().min(u16::MAX as usize) as u16;
                let mut v = Vec::with_capacity(payload.len() + 2);
                v.extend_from_slice(&n.to_be_bytes());
                v.extend_from_slice(payload);
                v
            }
        }
    }

    /// Autodetects framing by the first bytes.
    ///
    /// Un paquete JSON empieza por `{`; un prefijo de longitud de 2 bytes
    /// starts with a high byte (0x00 for short payloads).
    pub fn detect(bytes: &[u8]) -> Option<Framing> {
        match bytes.first() {
            Some(b'{') => Some(Framing::Newline),
            Some(_) => Some(Framing::LengthPrefixed),
            None => None,
        }
    }
}

/// Error de troceado.
#[derive(Debug, Clone, PartialEq)]
pub enum FrameError {
    /// El paquete declarado supera el máximo permitido.
    TooLarge(usize),
    /// Longitud inválida en el prefijo.
    InvalidLength(usize),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::TooLarge(n) => write!(f, "paquete demasiado grande: {n} bytes"),
            FrameError::InvalidLength(n) => write!(f, "longitud de frame inválida: {n}"),
        }
    }
}

/// Troceador de frames: acumula bytes sueltos y devuelve payloads completos.
///
/// It tolerates bytes arriving in pieces as desired (requirement of the
/// protocolo real: un `read()` puede devolver medio paquete).
#[derive(Debug, Clone)]
pub struct FrameDecoder {
    framing: Option<Framing>,
    buf: Vec<u8>,
    max_packet: usize,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        FrameDecoder::new()
    }
}

impl FrameDecoder {
    /// Troceador con framing conocido.
    pub fn with_framing(framing: Framing) -> FrameDecoder {
        FrameDecoder {
            framing: Some(framing),
            buf: Vec::new(),
            max_packet: MAX_PACKET_SIZE,
        }
    }

    /// Chopper with a stop of its own size (for tests and for tunnels).
    pub fn with_max_packet(max_packet: usize) -> FrameDecoder {
        FrameDecoder {
            framing: None,
            buf: Vec::new(),
            max_packet,
        }
    }

    /// Slicer that autodetects the framing in the first frame.
    pub fn new() -> FrameDecoder {
        FrameDecoder {
            framing: None,
            buf: Vec::new(),
            max_packet: MAX_PACKET_SIZE,
        }
    }

    /// Set the framing (disable auto-detection).
    pub fn set_framing(&mut self, framing: Framing) {
        self.framing = Some(framing);
    }

    /// Framing en uso (si ya se ha detectado).
    pub fn framing(&self) -> Option<Framing> {
        self.framing
    }

    /// Bytes pendientes en el búfer interno.
    pub fn pending(&self) -> usize {
        self.buf.len()
    }

    /// Add bytes and return complete payloads that can now be read.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, FrameError> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            if self.framing.is_none() {
                match Framing::detect(&self.buf) {
                    Some(f) => self.framing = Some(f),
                    None => break, // aún no hay bytes
                }
            }
            match self.framing.expect("framing fijado") {
                Framing::Newline => {
                    if let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
                        let mut payload: Vec<u8> = self.buf.drain(..=pos).collect();
                        payload.pop(); // el '\n'
                        if payload.len() > self.max_packet {
                            return Err(FrameError::TooLarge(payload.len()));
                        }
                        out.push(payload);
                    } else {
                        if self.buf.len() > self.max_packet {
                            return Err(FrameError::TooLarge(self.buf.len()));
                        }
                        break;
                    }
                }
                Framing::LengthPrefixed => {
                    if self.buf.len() < 2 {
                        break;
                    }
                    let n = u16::from_be_bytes([self.buf[0], self.buf[1]]) as usize;
                    if n > self.max_packet {
                        return Err(FrameError::TooLarge(n));
                    }
                    if n == 0 {
                        return Err(FrameError::InvalidLength(0));
                    }
                    if self.buf.len() < n + 2 {
                        break;
                    }
                    let frame: Vec<u8> = self.buf.drain(..n + 2).collect();
                    out.push(frame[2..].to_vec());
                }
            }
        }
        Ok(out)
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Identidad del nodo
// ═══════════════════════════════════════════════════════════════════════════

/// Identity of a node (the one that travels in the discovery and in the handshake).
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    /// Unique id of the node (32 hex, officer pattern).
    pub device_id: String,
    /// Nombre legible (1..=32 caracteres saneados).
    pub device_name: String,
    /// Tipo (`phone`, `desktop`, ...).
    pub device_type: String,
    /// Versión del protocolo.
    pub protocol_version: u16,
    /// TCP port where this node listens.
    pub tcp_port: u16,
    /// Types of packet this node **receives**.
    pub incoming_capabilities: Vec<String>,
    /// Types of packet this node **sends**.
    pub outgoing_capabilities: Vec<String>,
    /// Nombre de la aplicación.
    pub app_name: String,
}

impl Default for Identity {
    fn default() -> Self {
        Identity {
            device_id: String::new(),
            device_name: String::new(),
            device_type: "desktop".to_string(),
            protocol_version: PROTOCOL_VERSION,
            tcp_port: TCP_PORT_DEFAULT,
            incoming_capabilities: default_capabilities(),
            outgoing_capabilities: default_capabilities(),
            app_name: APP_NAME.to_string(),
        }
    }
}

/// Capabilities that this module implements (both halves).
pub fn default_capabilities() -> Vec<String> {
    vec![
        ptype::PING.to_string(),
        ptype::PONG.to_string(),
        ptype::ECHO.to_string(),
        ptype::MD_REQUEST.to_string(),
        ptype::MD_RESPONSE.to_string(),
    ]
}

impl Identity {
    /// ¿Es válido un `deviceId` según el patrón del oficial?
    pub fn is_valid_device_id(id: &str) -> bool {
        let n = id.chars().count();
        (32..=38).contains(&n)
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }

    /// Sanitize the device name like the official one does
    /// (`DeviceInfo::filterName`): quita `"',;:.!?()[]<>` y corta a 32.
    pub fn sanitize_device_name(name: &str) -> String {
        let filtered: String = name
            .chars()
            .filter(|c| {
                !matches!(
                    c,
                    '"' | '\'' | ';' | ':' | '.' | '!' | '?' | '(' | ')' | '[' | ']' | '<' | '>'
                )
            })
            .collect();
        filtered.chars().take(32).collect()
    }

    /// Cuerpo del paquete de descubrimiento / identidad.
    pub fn to_body(&self) -> Value {
        json!({
            "deviceId": self.device_id,
            "deviceName": self.device_name,
            "deviceType": self.device_type,
            "protocolVersion": self.protocol_version,
            "tcpPort": self.tcp_port,
            "incomingCapabilities": self.incoming_capabilities,
            "outgoingCapabilities": self.outgoing_capabilities,
            "appName": self.app_name,
        })
    }

    /// Paquete de descubrimiento UDP.
    ///
    /// `ptype` decide si es el oficial (`kdeconnect.identity`) o el del
    /// enjambre (`kdeconnect.discovery`).  El cuerpo es el mismo.
    pub fn to_discovery_packet(&self, ptype: &str) -> Packet {
        Packet {
            id: new_uuid(),
            ptype: ptype.to_string(),
            body: self.to_body(),
        }
    }

    /// Paquete de identidad completo (post-TLS).
    pub fn to_identity_packet(&self) -> Packet {
        self.to_discovery_packet(ptype::IDENTITY)
    }

    /// Clear connection packet (the first on the TCP channel).
    ///
    /// Incluye `targetDeviceId`/`targetProtocolVersion` (obligatorios en el
    /// oficial) y un campo extra `framing` para negociar el troceado.
    pub fn to_connection_packet(&self, target_device_id: &str, framing: Framing) -> Packet {
        let mut body = self.to_body();
        if let Some(obj) = body.as_object_mut() {
            obj.insert(
                "targetDeviceId".to_string(),
                Value::String(target_device_id.to_string()),
            );
            obj.insert(
                "targetProtocolVersion".to_string(),
                json!(self.protocol_version),
            );
            obj.insert(
                "framing".to_string(),
                Value::String(framing.name().to_string()),
            );
        }
        Packet {
            id: new_uuid(),
            ptype: ptype::IDENTITY.to_string(),
            body,
        }
    }

    /// Extracts the identity from a discovery or identity packet.
    pub fn from_packet(p: &Packet) -> Option<Identity> {
        if p.ptype != ptype::IDENTITY && p.ptype != ptype::DISCOVERY {
            return None;
        }
        let device_id = p.str_field("deviceId")?.to_string();
        if !Identity::is_valid_device_id(&device_id) {
            return None;
        }
        let device_name = Identity::sanitize_device_name(p.str_field("deviceName").unwrap_or(""));
        let device_type = p.str_field("deviceType").unwrap_or("desktop").to_string();
        let protocol_version = p.u64_field("protocolVersion").unwrap_or(0) as u16;
        let tcp_port = p.u64_field("tcpPort").unwrap_or(0) as u16;
        let caps = |k: &str| -> Vec<String> {
            p.body
                .get(k)
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(Identity {
            device_id,
            device_name,
            device_type,
            protocol_version,
            tcp_port,
            incoming_capabilities: caps("incomingCapabilities"),
            outgoing_capabilities: caps("outgoingCapabilities"),
            app_name: p.str_field("appName").unwrap_or(APP_NAME).to_string(),
        })
    }
}

/// Identidad **persistente** de este nodo (vive en el `state_dir`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceIdentity {
    /// Node ID (never changes).
    pub device_id: String,
    /// Node name (user can change it).
    pub device_name: String,
}

impl DeviceIdentity {
    /// Identity file path.
    pub fn path(state_dir: &str) -> PathBuf {
        Path::new(state_dir).join("kde").join("device.json")
    }

    /// Carga la identidad; si no existe, la crea (id nuevo + nombre pedido).
    pub fn load_or_create(state_dir: &str, device_name: &str) -> std::io::Result<DeviceIdentity> {
        let path = DeviceIdentity::path(state_dir);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                let id = v
                    .get("device_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = v
                    .get("device_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if Identity::is_valid_device_id(&id) && !name.is_empty() {
                    return Ok(DeviceIdentity {
                        device_id: id,
                        device_name: name,
                    });
                }
            }
        }
        let id = DeviceIdentity {
            device_id: new_device_id(),
            device_name: Identity::sanitize_device_name(device_name),
        };
        id.save(state_dir)?;
        Ok(id)
    }

    /// Save the identity to disk (0600).
    pub fn save(&self, state_dir: &str) -> std::io::Result<()> {
        let path = DeviceIdentity::path(state_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            set_dir_private(parent)?;
        }
        let body = json!({
            "device_id": self.device_id,
            "device_name": self.device_name,
        });
        std::fs::write(&path, body.to_string())?;
        set_file_private(&path)
    }

    /// Identidad completa (con tipo, puerto y capacidades).
    pub fn to_identity(&self, device_type: &str, tcp_port: u16) -> Identity {
        Identity {
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            device_type: device_type.to_string(),
            protocol_version: PROTOCOL_VERSION,
            tcp_port,
            incoming_capabilities: default_capabilities(),
            outgoing_capabilities: default_capabilities(),
            app_name: APP_NAME.to_string(),
        }
    }
}

/// Permissions 0600 for a file (or 0600 in Unix).
#[cfg(unix)]
fn set_file_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// Permissions 0600 for a file (in Windows there is no POSIX mode).
#[cfg(not(unix))]
fn set_file_private(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// 0700 permissions for a directory.
#[cfg(unix)]
fn set_dir_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// Permissions 0700 for a directory (there is no POSIX mode on Windows).
#[cfg(not(unix))]
fn set_dir_private(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// Empareado (PIN)
// ═══════════════════════════════════════════════════════════════════════════

/// Petición de empareado (paquete `kdeconnect.pair`).
#[derive(Debug, Clone, PartialEq)]
pub struct PairRequest {
    /// `true` = petición/aceptación, `false` = rechazo o "desemparear".
    pub pair: bool,
    /// 8-digit PIN (own extension: the officer does not carry it).
    pub pin: Option<String>,
    /// Seconds from epoch (the officer uses this for the code
    /// verificación y para descartar peticiones viejas).
    pub timestamp: u64,
    /// Name of the requested node (to display in the UI).
    pub device_name: Option<String>,
    /// Id of the requesting node.
    pub device_id: Option<String>,
}

impl PairRequest {
    /// Read a sandwich request from a packet.
    pub fn from_packet(p: &Packet) -> Option<PairRequest> {
        if p.ptype != ptype::PAIR {
            return None;
        }
        let pair = p.bool_field("pair")?;
        let pin = p
            .str_field("pin")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Some(PairRequest {
            pair,
            pin,
            timestamp: p.u64_field("timestamp").unwrap_or(0),
            device_name: p.str_field("deviceName").map(|s| s.to_string()),
            device_id: p.str_field("deviceId").map(|s| s.to_string()),
        })
    }

    /// Write the request (or response) as a packet.
    pub fn to_packet(&self) -> Packet {
        let mut body = Map::new();
        body.insert("pair".to_string(), Value::Bool(self.pair));
        body.insert("timestamp".to_string(), json!(self.timestamp));
        if let Some(pin) = &self.pin {
            body.insert("pin".to_string(), Value::String(pin.clone()));
        }
        if let Some(n) = &self.device_name {
            body.insert("deviceName".to_string(), Value::String(n.clone()));
        }
        if let Some(id) = &self.device_id {
            body.insert("deviceId".to_string(), Value::String(id.clone()));
        }
        Packet {
            id: new_uuid(),
            ptype: ptype::PAIR.to_string(),
            body: Value::Object(body),
        }
    }
}

/// Decision on a petition for pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairDecision {
    /// Accepted (and already confirmed by the user).
    Accept,
    /// Explicitly rejected by the user.
    Deny,
    /// The PIN (if any) is correct, but **confirmation is missing
    /// human**: cannot be paired yet.
    NeedsUserConfirmation,
    /// El PIN no coincide.
    WrongPin,
    /// The request does not include a PIN and it was required.
    MissingPin,
    /// The request is too old (more than 30 minutes).
    Expired,
}

impl PairDecision {
    /// Can you match this decision?
    pub fn is_accept(&self) -> bool {
        matches!(self, PairDecision::Accept)
    }
}

/// Política de empareado del nodo local.
#[derive(Debug, Clone)]
pub struct PairPolicy {
    /// ¿Se exige PIN?
    pub require_pin: bool,
    /// PIN esperado (si se conoce; si es `None` y `require_pin`, el PIN
    /// It has to come in the request and it is enough for the user to confirm).
    pub expected_pin: Option<String>,
    /// ¿Se exige confirmación explícita del usuario?  **Siempre `true`**.
    pub require_user_confirmation: bool,
}

impl Default for PairPolicy {
    fn default() -> Self {
        PairPolicy {
            require_pin: true,
            expected_pin: None,
            require_user_confirmation: true,
        }
    }
}

/// Comprueba un PIN en **tiempo constante**.
pub fn verify_pin(expected: &str, received: &str) -> bool {
    constant_time_eq(expected.as_bytes(), received.as_bytes())
}

/// Decide what to do with a sandwich request.
///
/// Reglas (en este orden):
///
/// 1. `pair == false` ⇒ `Deny` (desemparear / rechazo).
/// 2. Más de [`PAIR_REQUEST_TTL_S`] segundos ⇒ `Expired`.
/// 3. Si la política exige PIN:
///    * sin PIN en la petición ⇒ `MissingPin`;
///    * con PIN esperado y distinto ⇒ `WrongPin`;
/// 4. PIN correcto pero sin confirmación humana ⇒ `NeedsUserConfirmation`;
/// 5. si no ⇒ `Accept`.
pub fn decide_pairing(
    req: &PairRequest,
    policy: &PairPolicy,
    user_confirmed: bool,
    now: u64,
) -> PairDecision {
    if !req.pair {
        return PairDecision::Deny;
    }
    if req.timestamp > 0 && now.saturating_sub(req.timestamp) > PAIR_REQUEST_TTL_S {
        return PairDecision::Expired;
    }
    if policy.require_pin {
        let received = match req.pin.as_deref() {
            Some(p) if !p.is_empty() => p,
            _ => return PairDecision::MissingPin,
        };
        if let Some(expected) = policy.expected_pin.as_deref() {
            if !verify_pin(expected, received) {
                return PairDecision::WrongPin;
            }
        }
    }
    if policy.require_user_confirmation && !user_confirmed {
        return PairDecision::NeedsUserConfirmation;
    }
    PairDecision::Accept
}

/// Digest the PIN with salt (to **not** keep it clear).
pub fn pin_digest(pin: &str, salt: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(salt);
    h.update(b"megadaemon-kde-pin-v1");
    h.update(pin.as_bytes());
    let out = h.finalize();
    let mut d = [0u8; 32];
    d.copy_from_slice(&out);
    d
}

// ═══════════════════════════════════════════════════════════════════════════
// Almacén de peers (confianza)
// ═══════════════════════════════════════════════════════════════════════════

/// Ficha de un peer emparejado.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PeerRecord {
    /// Id del peer.
    pub device_id: String,
    /// Nombre del peer.
    pub device_name: String,
    /// SHA-256 fingerprint (hex) of your TLS certificate (the "pin").
    pub cert_fingerprint: String,
    /// Epoch del empareado.
    pub paired_at: u64,
    /// Epoch of last time seen.
    pub last_seen: u64,
    /// ¿Sigue siendo de fiar?
    pub trusted: bool,
}

/// Almacén de peers emparejados (JSON en el `state_dir`, 0600).
#[derive(Debug, Clone)]
pub struct PeerStore {
    path: PathBuf,
    peers: BTreeMap<String, PeerRecord>,
}

impl PeerStore {
    /// Ruta del almacén.
    pub fn path(state_dir: &str) -> PathBuf {
        Path::new(state_dir).join("kde").join("peers.json")
    }

    /// Open (without reading) the warehouse.
    pub fn open(state_dir: &str) -> PeerStore {
        PeerStore {
            path: PeerStore::path(state_dir),
            peers: BTreeMap::new(),
        }
    }

    /// Loads the disk store (if it does not exist, it is empty).
    pub fn load(&mut self) -> std::io::Result<()> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if let Some(obj) = v.get("peers").and_then(|p| p.as_object()) {
            for (id, rec) in obj {
                if let Ok(r) = serde_json::from_value::<PeerRecord>(rec.clone()) {
                    self.peers.insert(id.clone(), r);
                }
            }
        }
        Ok(())
    }

    /// Save the warehouse (0600).
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
            set_dir_private(parent)?;
        }
        let peers: Map<String, Value> = self
            .peers
            .iter()
            .map(|(k, v)| (k.clone(), serde_json::to_value(v).unwrap_or(Value::Null)))
            .collect();
        let body = json!({ "peers": Value::Object(peers) });
        std::fs::write(&self.path, body.to_string())?;
        set_file_private(&self.path)
    }

    /// Ficha de un peer.
    pub fn get(&self, device_id: &str) -> Option<&PeerRecord> {
        self.peers.get(device_id)
    }

    /// Is the peer matched and trustworthy?
    pub fn is_trusted(&self, device_id: &str) -> bool {
        self.peers
            .get(device_id)
            .map(|p| p.trusted)
            .unwrap_or(false)
    }

    /// Fingerprint (pin) of the peer certificate, if paired.
    pub fn fingerprint(&self, device_id: &str) -> Option<String> {
        self.peers
            .get(device_id)
            .filter(|p| p.trusted)
            .map(|p| p.cert_fingerprint.clone())
    }

    /// Empareja (o actualiza) un peer.
    pub fn trust(&mut self, rec: PeerRecord) -> std::io::Result<()> {
        self.peers.insert(rec.device_id.clone(), rec);
        self.save()
    }

    /// Revoke pairing of a peer (immediate, no reboot required).
    pub fn revoke(&mut self, device_id: &str) -> std::io::Result<bool> {
        let existed = self.peers.remove(device_id).is_some();
        if existed {
            self.save()?;
        }
        Ok(existed)
    }

    /// Marks that a peer has been seen (without touching the trust).
    pub fn touch(&mut self, device_id: &str, now: u64) {
        if let Some(p) = self.peers.get_mut(device_id) {
            p.last_seen = now;
        }
    }

    /// All peers (to list).
    pub fn all(&self) -> Vec<&PeerRecord> {
        self.peers.values().collect()
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Daemon local (destino del `md.request`)
// ═══════════════════════════════════════════════════════════════════════════

/// Configuración del daemon local al que se reenvían las peticiones `md.request`.
#[derive(Debug, Clone)]
pub struct LocalDaemon {
    /// Base URL local (por defecto `http://127.0.0.1:9090`).
    pub base_url: String,
    /// API key local (se lee del `state_dir`; **nunca** sale del nodo).
    pub api_key: Option<String>,
    /// Timeout de la petición local.
    pub timeout: Duration,
}

impl Default for LocalDaemon {
    fn default() -> Self {
        LocalDaemon {
            base_url: "http://127.0.0.1:9090".to_string(),
            api_key: None,
            timeout: Duration::from_secs(15),
        }
    }
}

impl LocalDaemon {
    /// Construye el descriptor leyendo la API key del `state_dir`.
    pub fn from_state_dir(state_dir: &str) -> LocalDaemon {
        let mut d = LocalDaemon::default();
        // The API key stays on the node: it is only used to call the
        // daemon local (que además exime al loopback).
        if let Ok(text) = std::fs::read_to_string(Path::new(state_dir).join("megadaemon_api.key")) {
            let k = text.trim().to_string();
            if !k.is_empty() {
                d.api_key = Some(k);
            }
        }
        d
    }

    /// Forwards an HTTP request to the local daemon and returns the response.
    ///
    /// `path` debe ser una ruta **relativa** (empieza por `/`): el host es
    /// always that of the local daemon, so a peer cannot do SSRF.
    pub fn forward(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<HttpReply, String> {
        if !path.starts_with('/') || path.contains("://") || path.contains('\n') {
            return Err("ruta inválida en md.request".into());
        }
        if path.len() > 2048 {
            return Err("ruta demasiado larga en md.request".into());
        }
        let method = method.to_ascii_uppercase();
        if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "DELETE" | "HEAD") {
            return Err(format!("método no permitido en md.request: {method}"));
        }
        if let Some(b) = body {
            if b.len() > MD_REQUEST_MAX_BODY {
                return Err("cuerpo demasiado grande en md.request".into());
            }
        }
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .timeout_connect(Some(Duration::from_secs(3)))
            // A 404 from the local daemon is also useful information for the
            // peer: con `http_status_as_error` (por defecto) ureq tiraría
            // the body and would only leave the code.
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);

        // `ureq` usa dos tipos de builder (con cuerpo / sin cuerpo), así que
        // each branch builds its own and calls its own dispatch.
        let result = match method.as_str() {
            "GET" => with_headers(agent.get(&url), self.api_key.as_deref()).call(),
            "DELETE" => with_headers(agent.delete(&url), self.api_key.as_deref()).call(),
            "HEAD" => with_headers(agent.head(&url), self.api_key.as_deref()).call(),
            "POST" | "PUT" => {
                let req = with_headers(agent.post(&url), self.api_key.as_deref());
                match body {
                    Some(b) => req.send(b.as_bytes()),
                    None => req.send_empty(),
                }
            }
            _ => return Err(format!("método no permitido en md.request: {method}")),
        };

        match result {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let content_type = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                let (text, truncated) = read_capped(resp.into_body());
                Ok(HttpReply {
                    status,
                    body: text,
                    content_type,
                    truncated,
                })
            }
            Err(e) => Err(format!("md.request: el daemon local no respondió: {e}")),
        }
    }
}

/// Adds authentication and channel headers to a request.
///
/// Genérico a propósito: `ureq` tiene dos tipos de `RequestBuilder`
/// (con cuerpo y sin cuerpo) y los dos implementan `header`.
fn with_headers<B>(
    mut req: ureq::RequestBuilder<B>,
    api_key: Option<&str>,
) -> ureq::RequestBuilder<B> {
    if let Some(key) = api_key {
        req = req.header("X-API-Key", key);
    }
    req.header("X-MegaDaemon-Channel", "kdeconnect")
}

/// Reads the body of a local HTTP response with a size cap.
fn read_capped(mut body: ureq::Body) -> (String, bool) {
    let mut text = match body.read_to_string() {
        Ok(t) => t,
        Err(_) => String::new(),
    };
    let mut truncated = false;
    if text.len() > MD_RESPONSE_MAX_BODY {
        // Cut by character (not by byte) to avoid splitting a UTF-8.
        let cut = text
            .char_indices()
            .nth(MD_RESPONSE_MAX_BODY)
            .map(|(i, _)| i)
            .unwrap_or(text.len());
        text.truncate(cut);
        truncated = true;
    }
    (text, truncated)
}

/// Respuesta de un `md.request`.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpReply {
    /// Código HTTP.
    pub status: u16,
    /// Cuerpo (recortado a [`MD_RESPONSE_MAX_BODY`]).
    pub body: String,
    /// `Content-Type` (si lo hubo).
    pub content_type: Option<String>,
    /// Did he trim his body?
    pub truncated: bool,
}

// ═══════════════════════════════════════════════════════════════════════════
// Canal de control
// ═══════════════════════════════════════════════════════════════════════════

/// Context in which a received packet is resolved.
pub struct ControlContext<'a> {
    /// Identidad del nodo local.
    pub identity: &'a Identity,
    /// Peer store (to decide if the peer is peered).
    pub peers: &'a PeerStore,
    /// Local daemon to which requests can be forwarded.
    pub local_daemon: Option<&'a LocalDaemon>,
    /// Id of the peer that sent the packet.
    pub peer_id: String,
    /// Is the peer paired?
    pub peer_trusted: bool,
}

/// Resolves a control packet and returns the response (if any).
///
/// * `kdeconnect.ping` → `kdeconnect.pong`
/// * `kdeconnect.mock.echo` → `kdeconnect.mock.echo`
/// * `md.request` → `md.response`
///
/// **Only if peer is paired**: any packet from a peer without
/// emparejar (y cualquier tipo desconocido) se **descarta**: `None`.
pub fn handle_control(packet: &Packet, ctx: &ControlContext<'_>) -> Option<Packet> {
    // SECURITY BORDER: without pairing, the peer gets NOTHING.
    // In official KDE Connect packages an unpaired device
    // se descartan todos salvo los de pareado (`protocol.md`).
    if !ctx.peer_trusted {
        return None;
    }
    match packet.ptype.as_str() {
        ptype::PING => {
            let msg = packet.str_field("message").unwrap_or("").to_string();
            Some(Packet::new(
                ptype::PONG,
                json!({ "message": msg, "deviceName": ctx.identity.device_name }),
            ))
        }
        ptype::ECHO => {
            let msg = packet.str_field("message").unwrap_or("").to_string();
            Some(Packet::new(ptype::ECHO, json!({ "message": msg })))
        }
        ptype::MD_REQUEST => {
            let daemon = ctx.local_daemon?;
            let method = packet.str_field("method").unwrap_or("GET").to_string();
            let path = packet.str_field("path").unwrap_or("/").to_string();
            let body = packet.str_field("body").map(|s| s.to_string());
            // The response **keeps the request id**: thus the one
            // asked, he knows that the answer is his and not someone else's.
            match daemon.forward(&method, &path, body.as_deref()) {
                Ok(reply) => Some(Packet::with_id(
                    &packet.id,
                    ptype::MD_RESPONSE,
                    json!({
                        "status": reply.status,
                        "body": reply.body,
                        "contentType": reply.content_type,
                        "truncated": reply.truncated,
                    }),
                )),
                Err(e) => Some(Packet::with_id(
                    &packet.id,
                    ptype::MD_RESPONSE,
                    json!({ "status": 0, "body": e, "truncated": false }),
                )),
            }
        }
        _ => None,
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// TLS
// ═══════════════════════════════════════════════════════════════════════════

/// Material TLS del nodo (certificado + clave), persistido en el `state_dir`.
#[derive(Clone)]
pub struct TlsMaterial {
    /// Certificado DER.
    pub cert_der: Vec<u8>,
    /// Clave privada en PKCS#8.
    pub key_pkcs8: Vec<u8>,
    /// SHA-256 fingerprint of the certificate (the "pin").
    pub fingerprint: String,
}

impl std::fmt::Debug for TlsMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsMaterial")
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl TlsMaterial {
    /// Ruta del certificado.
    pub fn cert_path(state_dir: &str) -> PathBuf {
        Path::new(state_dir).join("kde").join("cert.pem")
    }

    /// Ruta de la clave privada.
    pub fn key_path(state_dir: &str) -> PathBuf {
        Path::new(state_dir).join("kde").join("key.pem")
    }

    /// Carga el material TLS; si no existe, lo genera (autofirmado).
    pub fn load_or_create(state_dir: &str, device_id: &str) -> std::io::Result<TlsMaterial> {
        let cert_path = TlsMaterial::cert_path(state_dir);
        let key_path = TlsMaterial::key_path(state_dir);
        if let (Ok(cert_pem), Ok(key_pem)) = (
            std::fs::read_to_string(&cert_path),
            std::fs::read_to_string(&key_path),
        ) {
            if let (Some(der), Some(key)) = (
                crate::selfsigned_cert::from_pem(&cert_pem),
                crate::selfsigned_cert::key_from_pem(&key_pem),
            ) {
                let fingerprint = crate::selfsigned_cert::fingerprint_hex(&der);
                return Ok(TlsMaterial {
                    cert_der: der,
                    key_pkcs8: key,
                    fingerprint,
                });
            }
        }
        let cert = crate::selfsigned_cert::generate(device_id, 3650)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        if let Some(parent) = cert_path.parent() {
            std::fs::create_dir_all(parent)?;
            set_dir_private(parent)?;
        }
        std::fs::write(&cert_path, crate::selfsigned_cert::to_pem(&cert.der))?;
        set_file_private(&cert_path)?;
        std::fs::write(
            &key_path,
            crate::selfsigned_cert::key_to_pem(&cert.key_pkcs8),
        )?;
        set_file_private(&key_path)?;
        Ok(TlsMaterial {
            cert_der: cert.der,
            key_pkcs8: cert.key_pkcs8,
            fingerprint: cert.fingerprint,
        })
    }

    /// TLS server configuration (we present our certificate).
    ///
    /// The client is **asked** for a certificate (mutual TLS, as in KDE Connect) and
    /// any is accepted (TOFU): the actual *pin* check is done by
    /// the session layer, which is where you know which peer is paired.
    pub fn server_config(&self) -> Result<Arc<rustls::ServerConfig>, String> {
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let certs = vec![CertificateDer::from(self.cert_der.clone())];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_pkcs8.clone()));
        let cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS: no se pudieron elegir versiones: {e}"))?
            .with_client_cert_verifier(Arc::new(AcceptAnyClientCert))
            .with_single_cert(certs, key)
            .map_err(|e| format!("TLS: el certificado propio no sirve: {e}"))?;
        Ok(Arc::new(cfg))
    }

    /// TLS client configuration with peer certificate **pinning**.
    ///
    /// * if there is a saved pin ⇒ only that exact certificate is accepted;
    /// * if there is no pin (unpaired peer) ⇒ any is accepted, but the
    /// peer **cannot do anything** until paired (see
    ///   [`handle_control`]): sólo se le acepta `kdeconnect.pair`.
    pub fn client_config(&self, pinned: Option<&str>) -> Result<Arc<rustls::ClientConfig>, String> {
        use rustls::client::danger::ServerCertVerifier;
        use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
        use rustls::{ClientConfig, Error as TlsError, SignatureScheme};

        #[derive(Debug)]
        struct PinnedVerifier {
            expected: Option<Vec<u8>>,
        }

        impl ServerCertVerifier for PinnedVerifier {
            fn verify_server_cert(
                &self,
                end_entity: &CertificateDer<'_>,
                _intermediates: &[CertificateDer<'_>],
                _server_name: &ServerName<'_>,
                _ocsp_response: &[u8],
                _now: UnixTime,
            ) -> Result<rustls::client::danger::ServerCertVerified, TlsError> {
                let fp = crate::selfsigned_cert::fingerprint_hex(end_entity.as_ref());
                match &self.expected {
                    Some(exp) => {
                        if constant_time_eq(exp.as_slice(), fp.as_bytes()) {
                            Ok(rustls::client::danger::ServerCertVerified::assertion())
                        } else {
                            Err(TlsError::General(
                                "el certificado del peer no es el que se emparejó".into(),
                            ))
                        }
                    }
                    // No pin: only handshake is allowed to be able to
                    // pair.  No other packages are accepted without
                    // emparejar (eso lo decide `handle_control`).
                    None => Ok(rustls::client::danger::ServerCertVerified::assertion()),
                }
            }

            fn verify_tls12_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &rustls::DigitallySignedStruct,
            ) -> Result<rustls::client::danger::HandshakeSignatureValid, TlsError> {
                rustls::crypto::verify_tls12_signature(
                    message,
                    cert,
                    dss,
                    &rustls::crypto::ring::default_provider().signature_verification_algorithms,
                )
            }

            fn verify_tls13_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &rustls::DigitallySignedStruct,
            ) -> Result<rustls::client::danger::HandshakeSignatureValid, TlsError> {
                rustls::crypto::verify_tls13_signature(
                    message,
                    cert,
                    dss,
                    &rustls::crypto::ring::default_provider().signature_verification_algorithms,
                )
            }

            fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
                rustls::crypto::ring::default_provider()
                    .signature_verification_algorithms
                    .supported_schemes()
            }
        }

        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = Arc::new(PinnedVerifier {
            expected: pinned.map(|p| p.as_bytes().to_vec()),
        });
        // Mutual TLS: we also send our certificate, so that the peer
        // (which in this role is the TLS server) can pin it.
        let certs = vec![rustls::pki_types::CertificateDer::from(
            self.cert_der.clone(),
        )];
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(
            rustls::pki_types::PrivatePkcs8KeyDer::from(self.key_pkcs8.clone()),
        );
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS: no se pudieron elegir versiones: {e}"))?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(certs, key)
            .map_err(|e| format!("TLS: no se pudo mandar el certificado propio: {e}"))?;
        Ok(Arc::new(cfg))
    }
}

/// Client certificate verifier that accepts anyone (TOFU).
///
/// The TLS cannot decide if the peer is trustworthy (there is no CA): that decides it
/// the **session layer**, comparing the certificate fingerprint with the *pin*
/// saved when pairing.  Here we only check that the certificate is
/// usable and signs the handshake well.
#[derive(Debug)]
struct AcceptAnyClientCert;

impl rustls::server::danger::ClientCertVerifier for AcceptAnyClientCert {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }

    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        // Not required: a peer without a certificate (e.g. a deployment
        // that does not send it) can connect, but then it cannot be
        // match (there is no fingerprint to pin).
        false
    }

    fn verify_client_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Flujo TLS (cliente o servidor) sobre un `TcpStream`.
enum Secure {
    /// We are the TLS client (we accept TCP connection).
    Client(rustls::StreamOwned<rustls::ClientConnection, TcpStream>),
    /// We are the TLS server (we initiate the TCP connection).
    Server(rustls::StreamOwned<rustls::ServerConnection, TcpStream>),
}

/// Termina el handshake TLS sobre el `TcpStream` (que todavía está fuera del
/// `StreamOwned`).
///
/// The socket has a read timeout: if the peer does not respond, the error is
/// de tiempo, no un cuelgue.
fn complete_tls_io(
    conn: &mut rustls::ClientConnection,
    stream: &mut TcpStream,
) -> Result<(), String> {
    tls_io_result(conn.complete_io(stream))
}

/// Same, but in the TLS server role.
fn complete_tls_io_server(
    conn: &mut rustls::ServerConnection,
    stream: &mut TcpStream,
) -> Result<(), String> {
    tls_io_result(conn.complete_io(stream))
}

/// Translates the result of the handshake into a usable message.
fn tls_io_result(r: std::io::Result<(usize, usize)>) -> Result<(), String> {
    match r {
        Ok(_) => Ok(()),
        Err(e)
            if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut =>
        {
            Err("TLS: el handshake se quedó sin tiempo".into())
        }
        Err(e) => Err(format!("TLS: handshake fallido: {e}")),
    }
}

/// Reading and writing over the TLS flow.
impl Secure {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Secure::Client(s) => s.read(buf),
            Secure::Server(s) => s.read(buf),
        }
    }

    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        match self {
            Secure::Client(s) => s.write_all(buf),
            Secure::Server(s) => s.write_all(buf),
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Sesión
// ═══════════════════════════════════════════════════════════════════════════

/// Setting up a session.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// Framing preferido (si es `None`, se usa el que indique el peer).
    pub framing: Option<Framing>,
    /// Timeout de las operaciones de red.
    pub timeout: Duration,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            framing: None,
            timeout: Duration::from_secs(10),
        }
    }
}

/// Session with a peer: identity, trust and control channel.
pub struct Session {
    /// Identidad del peer.
    pub peer: Identity,
    /// Is the peer paired?
    pub trusted: bool,
    /// Framing en uso.
    pub framing: Framing,
    /// Identidad local.
    pub local: Identity,
    /// SHA-256 fingerprint of the certificate presented by the peer (if presented).
    pub peer_cert_fingerprint: Option<String>,
    secure: Secure,
    decoder: FrameDecoder,
}

impl Session {
    /// Connect to a peer (we are the TLS server, as in the official one).
    pub fn connect(
        addr: SocketAddr,
        target_device_id: &str,
        local: &Identity,
        material: &TlsMaterial,
        peers: &PeerStore,
        cfg: &SessionConfig,
    ) -> Result<Session, String> {
        let mut stream = TcpStream::connect_timeout(&addr, cfg.timeout)
            .map_err(|e| format!("no se pudo conectar a {addr}: {e}"))?;
        stream
            .set_read_timeout(Some(cfg.timeout))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(cfg.timeout))
            .map_err(|e| e.to_string())?;

        let framing = cfg.framing.unwrap_or(Framing::Newline);
        let conn_pkt = local.to_connection_packet(target_device_id, framing);
        stream
            .write_all(&Framing::Newline.encode(&conn_pkt.to_bytes()))
            .map_err(|e| format!("no se pudo enviar la identidad: {e}"))?;
        stream.flush().ok();

        // The identity of the peer is made clear (as in the official one).
        let raw = read_line_bounded(&mut stream, MAX_IDENTITY_PACKET_SIZE)
            .map_err(|e| format!("no se pudo leer la identidad del peer: {e}"))?;
        let peer_conn = Packet::from_slice(&raw).ok_or("la identidad del peer no es un paquete")?;
        if peer_conn.ptype != ptype::IDENTITY {
            return Err("el peer no mandó un paquete de identidad".into());
        }
        let target = peer_conn.str_field("targetDeviceId").unwrap_or("");
        if !target.is_empty() && target != local.device_id {
            return Err(format!(
                "el peer se conectó pensando que era otro nodo (target {target})"
            ));
        }
        // Negotiated framing: what the peer says (if not, the official).
        let framing = peer_conn
            .str_field("framing")
            .and_then(Framing::from_name)
            .unwrap_or(framing);

        // TLS: As the initiators of TCP, we are the TLS SERVER.
        let server_cfg = material.server_config()?;
        let mut conn = rustls::ServerConnection::new(server_cfg).map_err(|e| e.to_string())?;
        complete_tls_io_server(&mut conn, &mut stream)?;
        // The peer certificate (send it to us as a TLS client).
        let peer_cert_fingerprint = conn
            .peer_certificates()
            .and_then(|c| c.first())
            .map(|c| crate::selfsigned_cert::fingerprint_hex(c.as_ref()));
        let mut secure = Secure::Server(rustls::StreamOwned::new(conn, stream));

        let mut decoder = FrameDecoder::with_framing(framing);
        // Identidad completa, ya cifrada.
        secure
            .write_all(&framing.encode(&local.to_identity_packet().to_bytes()))
            .map_err(|e| format!("no se pudo enviar la identidad cifrada: {e}"))?;
        let peer_raw = read_packet(&mut secure, &mut decoder)?;
        let peer_pkt = Packet::from_slice(&peer_raw)
            .ok_or("la identidad cifrada del peer no es un paquete")?;
        let peer =
            Identity::from_packet(&peer_pkt).ok_or("la identidad cifrada del peer no es válida")?;
        let trusted = peers.is_trusted(&peer.device_id);
        check_pin(peers, &peer.device_id, peer_cert_fingerprint.as_deref())?;

        Ok(Session {
            peer,
            trusted,
            framing,
            local: local.clone(),
            peer_cert_fingerprint,
            secure,
            decoder,
        })
    }

    /// Accepts an incoming connection (we are the **TLS client**).
    pub fn accept(
        mut stream: TcpStream,
        local: &Identity,
        material: &TlsMaterial,
        peers: &PeerStore,
        cfg: &SessionConfig,
    ) -> Result<Session, String> {
        stream
            .set_read_timeout(Some(cfg.timeout))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(cfg.timeout))
            .map_err(|e| e.to_string())?;

        let raw = read_line_bounded(&mut stream, MAX_IDENTITY_PACKET_SIZE)
            .map_err(|e| format!("no se pudo leer la identidad del peer: {e}"))?;
        let peer_conn = Packet::from_slice(&raw).ok_or("la identidad del peer no es un paquete")?;
        if peer_conn.ptype != ptype::IDENTITY {
            return Err("el peer no mandó un paquete de identidad".into());
        }
        let target = peer_conn.str_field("targetDeviceId").unwrap_or("");
        if !target.is_empty() && target != local.device_id {
            return Err(format!(
                "el peer se conectó pensando que era otro nodo (target {target})"
            ));
        }
        let framing = peer_conn
            .str_field("framing")
            .and_then(Framing::from_name)
            .unwrap_or(Framing::Newline);
        let conn_pkt =
            local.to_connection_packet(peer_conn.str_field("deviceId").unwrap_or(""), framing);
        stream
            .write_all(&Framing::Newline.encode(&conn_pkt.to_bytes()))
            .map_err(|e| format!("no se pudo enviar la identidad: {e}"))?;
        stream.flush().ok();

        // TLS: As TCP acceptors, we are the TLS CLIENT.
        let pinned = peer_conn
            .str_field("deviceId")
            .and_then(|id| peers.fingerprint(id));
        let client_cfg = material.client_config(pinned.as_deref())?;
        let server_name = rustls::pki_types::ServerName::try_from(
            peer_conn
                .str_field("deviceId")
                .filter(|id| Identity::is_valid_device_id(id))
                .unwrap_or("kdeconnect")
                .to_string(),
        )
        .map_err(|e| format!("nombre de servidor inválido: {e}"))?;
        let mut conn = rustls::ClientConnection::new(client_cfg, server_name)
            .map_err(|e| format!("TLS: no se pudo crear la conexión: {e}"))?;
        complete_tls_io(&mut conn, &mut stream)?;
        // The peer certificate (that of the TLS server).
        let peer_cert_fingerprint = conn
            .peer_certificates()
            .and_then(|c| c.first())
            .map(|c| crate::selfsigned_cert::fingerprint_hex(c.as_ref()));
        let mut secure = Secure::Client(rustls::StreamOwned::new(conn, stream));

        let mut decoder = FrameDecoder::with_framing(framing);
        secure
            .write_all(&framing.encode(&local.to_identity_packet().to_bytes()))
            .map_err(|e| format!("no se pudo enviar la identidad cifrada: {e}"))?;
        let peer_raw = read_packet(&mut secure, &mut decoder)?;
        let peer_pkt = Packet::from_slice(&peer_raw)
            .ok_or("la identidad cifrada del peer no es un paquete")?;
        let peer =
            Identity::from_packet(&peer_pkt).ok_or("la identidad cifrada del peer no es válida")?;
        let trusted = peers.is_trusted(&peer.device_id);
        check_pin(peers, &peer.device_id, peer_cert_fingerprint.as_deref())?;

        Ok(Session {
            peer,
            trusted,
            framing,
            local: local.clone(),
            peer_cert_fingerprint,
            secure,
            decoder,
        })
    }

    /// Envía un paquete.
    pub fn send(&mut self, packet: &Packet) -> Result<(), String> {
        self.secure
            .write_all(&self.framing.encode(&packet.to_bytes()))
            .map_err(|e| format!("no se pudo enviar el paquete: {e}"))
    }

    /// Recibe un paquete.
    pub fn recv(&mut self) -> Result<Packet, String> {
        let raw = read_packet(&mut self.secure, &mut self.decoder)?;
        Packet::from_slice(&raw).ok_or_else(|| "el peer mandó un paquete inválido".to_string())
    }

    /// Hace un `ping` y devuelve el RTT (mide sólo el ida y vuelta del ping).
    pub fn ping(&mut self) -> Result<Duration, String> {
        let t0 = std::time::Instant::now();
        self.send(&Packet::new(ptype::PING, json!({ "message": "ping" })))?;
        loop {
            let p = self.recv()?;
            if p.ptype == ptype::PONG {
                return Ok(t0.elapsed());
            }
        }
    }

    // ── Empareado ─────────────────────────────────────────────────────────

    /// Send the peer a **pairing request** with PIN.
    ///
    /// El par la responde con `kdeconnect.pair` (accepted / denied).  El
    /// PIN is the one that the user has to verify on the other screen.
    pub fn request_pairing(&mut self, pin: &str) -> Result<(), String> {
        let req = PairRequest {
            pair: true,
            pin: Some(pin.to_string()),
            timestamp: now_epoch(),
            device_name: Some(self.local.device_name.clone()),
            device_id: Some(self.local.device_id.clone()),
        };
        self.send(&req.to_packet())
    }

    /// Resuelve una **petición de empareado entrante**.
    ///
    /// * `Accept` ⇒ se empareja al par (se guarda su huella de certificado
    ///   como *pin*) y se le responde `pair: true` con el PIN devuelto;
    /// * `NeedsUserConfirmation` ⇒ **no** se responde todavía: falta el
    /// "yes" from the user (which is the security boundary);
    /// * cualquier otra ⇒ se responde `pair: false`.
    ///
    /// Returns the decision that was made.
    pub fn handle_pair_request(
        &mut self,
        packet: &Packet,
        policy: &PairPolicy,
        user_confirmed: bool,
        peers: &mut PeerStore,
    ) -> Result<PairDecision, String> {
        let req = PairRequest::from_packet(packet).ok_or("no es un paquete de pareado")?;
        let decision = decide_pairing(&req, policy, user_confirmed, now_epoch());
        match decision {
            PairDecision::Accept => {
                let fingerprint = self
                    .peer_cert_fingerprint
                    .clone()
                    .ok_or("el peer no presentó certificado: no se puede emparejar")?;
                peers
                    .trust(PeerRecord {
                        device_id: self.peer.device_id.clone(),
                        device_name: self.peer.device_name.clone(),
                        cert_fingerprint: fingerprint,
                        paired_at: now_epoch(),
                        last_seen: now_epoch(),
                        trusted: true,
                    })
                    .map_err(|e| format!("no se pudo guardar el empareado: {e}"))?;
                self.trusted = true;
                // The response **returns the PIN**: the one who requested the
                // paired sees that the other read it (and checked it).
                let reply = PairRequest {
                    pair: true,
                    pin: req.pin.clone(),
                    timestamp: now_epoch(),
                    device_name: Some(self.local.device_name.clone()),
                    device_id: Some(self.local.device_id.clone()),
                };
                self.send(&reply.to_packet())?;
            }
            PairDecision::NeedsUserConfirmation => {
                // Without human confirmation there is no response: the pair waits.
            }
            _ => {
                let reply = PairRequest {
                    pair: false,
                    pin: None,
                    timestamp: now_epoch(),
                    device_name: Some(self.local.device_name.clone()),
                    device_id: Some(self.local.device_id.clone()),
                };
                self.send(&reply.to_packet())?;
            }
        }
        Ok(decision)
    }

    /// Envía un `md.request` y espera su `md.response`.
    ///
    /// Devuelve `Err` si el peer no responde (p. ej. porque no está
    /// emparejado y descarta la petición).
    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<Value, String> {
        let mut b = Map::new();
        b.insert("method".to_string(), Value::String(method.to_string()));
        b.insert("path".to_string(), Value::String(path.to_string()));
        if let Some(body) = body {
            b.insert("body".to_string(), Value::String(body.to_string()));
        }
        let id = new_uuid();
        let pkt = Packet::with_id(&id, ptype::MD_REQUEST, Value::Object(b));
        self.send(&pkt)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            let p = self.recv()?;
            if p.ptype == ptype::MD_RESPONSE && p.id == id {
                return Ok(p.body);
            }
        }
        Err("el peer no respondió al md.request".into())
    }
}

/// Check the *pin* of the peer if it is already paired.
///
/// It is the **symmetric** verification of the match: in the client role
/// TLS the rustls verifier already did it, but in the TLS server role
/// (the one who initiated the connection) there was no verification: here it is closed.
fn check_pin(peers: &PeerStore, peer_id: &str, presented: Option<&str>) -> Result<(), String> {
    let Some(expected) = peers.fingerprint(peer_id) else {
        return Ok(());
    };
    match presented {
        Some(actual) if constant_time_eq(expected.as_bytes(), actual.as_bytes()) => Ok(()),
        Some(_) => Err("el certificado del peer no es el que se emparejó".into()),
        None => Err("el peer no presentó certificado: no se puede comprobar el pin".into()),
    }
}

/// Reads a packet (with framing) from the TLS flow.
fn read_packet(secure: &mut Secure, decoder: &mut FrameDecoder) -> Result<Vec<u8>, String> {
    let mut buf = [0u8; 16 * 1024];
    let limite = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        let n = match secure.read(&mut buf) {
            Ok(n) => n,
            // MEASURED el 2026-11-21 (test `dos_nodos_hacen_ping_por_el_canal_
            // cifrado`): con un timeout de lectura configurado, Rust devuelve
            // `WouldBlock` (os error 11) cuando todavia no han llegado bytes.
            // Before that translated into an error and the test failed according to the
            // ritmo (mas rapido en release que en debug).
            //
            // Now it is WAITED: a timeout in the middle of the plot does not kill the
            // session, it is retried until the deadline.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if std::time::Instant::now() >= limite {
                    return Err("timeout esperando datos del peer".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(e) => return Err(format!("error de lectura: {e}")),
        };
        if n == 0 {
            return Err("el peer cerró la conexión".into());
        }
        let frames = decoder
            .push(&buf[..n])
            .map_err(|e| format!("error de framing: {e}"))?;
        if let Some(f) = frames.into_iter().next() {
            return Ok(f);
        }
    }
}

/// Lee una línea terminada en `\n` (byte a byte, como hace el oficial).
///
/// Byte by byte on purpose: it is the only way to not leave bytes in a buffer
/// intermediate, because right after the same socket goes to TLS.
fn read_line_bounded(stream: &mut TcpStream, max: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = stream.read(&mut byte)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "el peer cerró antes de enviar la identidad",
            ));
        }
        if byte[0] == b'\n' {
            return Ok(out);
        }
        out.push(byte[0]);
        if out.len() > max {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "paquete de identidad demasiado largo",
            ));
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Descubrimiento (UDP en difusión)
// ═══════════════════════════════════════════════════════════════════════════

/// Peer seen by the discovery.
#[derive(Debug, Clone)]
pub struct DiscoveredPeer {
    /// Identidad del peer.
    pub identity: Identity,
    /// Address from which the datagram arrived.
    pub addr: SocketAddr,
    /// UDP port over which it was heard (1716 official / 1776 swarm).
    pub udp_port: u16,
    /// Epoch de la recepción.
    pub seen_at: u64,
}

/// Type of packet sent on each discovery port.
///
/// En 1716 (oficial) va `kdeconnect.identity`; en 1776 (enjambre) va
/// `kdeconnect.discovery`.  El cuerpo es idéntico en los dos casos.
pub fn discovery_type_for_port(port: u16) -> &'static str {
    if port == UDP_PORT_OFFICIAL {
        ptype::IDENTITY
    } else {
        ptype::DISCOVERY
    }
}

/// Announces the identity of this node on broadcast (UDP).
///
/// Devuelve cuántos datagrams se han enviado.
pub fn broadcast_discovery(
    sock: &UdpSocket,
    identity: &Identity,
    tcp_port: u16,
    ports: &[u16],
) -> usize {
    let mut n = 0;
    for port in ports {
        let mut id = identity.clone();
        id.tcp_port = tcp_port;
        let payload = id
            .to_discovery_packet(discovery_type_for_port(*port))
            .to_bytes();
        let targets = [
            // Difusión global.
            SocketAddr::from((Ipv4Addr::BROADCAST, *port)),
            // Loopback: allows two processes on the **same** host to connect.
            // See (and to try without a second machine).  It is harmless: a node
            // se filtra a sí mismo por `deviceId`.
            SocketAddr::from((Ipv4Addr::LOCALHOST, *port)),
        ];
        for t in targets {
            if sock.send_to(&payload, t).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Escucha paquetes de descubrimiento durante `timeout`.
///
/// Listens on the indicated ports (1716 and 1776 by default) and returns
/// los peers vistos (sin repetir el mismo `deviceId`).
pub fn listen_discovery(timeout: Duration, ports: &[u16]) -> Vec<DiscoveredPeer> {
    let mut out: Vec<DiscoveredPeer> = Vec::new();
    let deadline = std::time::Instant::now() + timeout;
    let mut socks: Vec<(u16, UdpSocket)> = Vec::new();
    for p in ports {
        if let Ok(s) = UdpSocket::bind(("0.0.0.0", *p)) {
            let _ = s.set_read_timeout(Some(Duration::from_millis(250)));
            let _ = s.set_broadcast(true);
            socks.push((*p, s));
        }
    }
    let mut buf = [0u8; 8192];
    while std::time::Instant::now() < deadline {
        for (port, sock) in socks.iter() {
            match sock.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let Some(pkt) = Packet::from_slice(&buf[..n]) else {
                        continue;
                    };
                    let Some(identity) = Identity::from_packet(&pkt) else {
                        continue;
                    };
                    if out
                        .iter()
                        .any(|d| d.identity.device_id == identity.device_id)
                    {
                        continue;
                    }
                    out.push(DiscoveredPeer {
                        identity,
                        addr: from,
                        udp_port: *port,
                        seen_at: now_epoch(),
                    });
                }
                Err(_) => continue,
            }
        }
    }
    out
}

/// Epoch actual en segundos.
pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ═══════════════════════════════════════════════════════════════════════════
// Tests
// ═══════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    fn identidad_de_prueba() -> Identity {
        Identity {
            device_id: new_device_id(),
            device_name: "movil-de-prueba".into(),
            device_type: "phone".into(),
            protocol_version: PROTOCOL_VERSION,
            tcp_port: TCP_PORT_DEFAULT,
            incoming_capabilities: default_capabilities(),
            outgoing_capabilities: default_capabilities(),
            app_name: APP_NAME.into(),
        }
    }

    // ── Paquete ────────────────────────────────────────────────────────────

    #[test]
    fn el_paquete_seria_como_kde_connect() {
        let p = Packet::new(ptype::PAIR, json!({ "pair": true, "timestamp": 42 }));
        let v = p.to_json();
        // Esquema oficial: id + type + body.
        assert!(v.get("id").is_some());
        assert_eq!(v["type"], json!(ptype::PAIR));
        assert_eq!(v["body"]["pair"], json!(true));
        assert_eq!(v["body"]["timestamp"], json!(42));
        // El `id` es un UUID (string).
        let id = v["id"].as_str().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(id.chars().filter(|c| *c == '-').count(), 4);
    }

    #[test]
    fn el_paquete_ida_y_vuelve() {
        let p = Packet::new(ptype::PING, json!({ "message": "hola" }));
        let bytes = p.to_bytes();
        let back = Packet::from_slice(&bytes).expect("debe releerse");
        assert_eq!(back.ptype, ptype::PING);
        assert_eq!(back.id, p.id);
        assert_eq!(back.body["message"], json!("hola"));
    }

    #[test]
    fn el_id_numerico_del_oficial_se_acepta() {
        // El oficial manda el `id` como timestamp en milisegundos.
        let v = json!({ "id": 1599051054076u64, "type": "kdeconnect.identity", "body": {} });
        let p = Packet::from_json(&v).expect("debe parsear");
        assert_eq!(p.id, "1599051054076");
        assert_eq!(p.ptype, ptype::IDENTITY);
    }

    #[test]
    fn un_json_sin_type_no_es_un_paquete() {
        assert!(Packet::from_json(&json!({ "id": "x", "body": {} })).is_none());
        assert!(Packet::from_json(&json!({ "type": "", "body": {} })).is_none());
    }

    // ── Framing ────────────────────────────────────────────────────────────

    #[test]
    fn el_framing_oficial_es_json_mas_nueva_linea() {
        let f = Framing::Newline;
        let out = f.encode(b"{\"a\":1}");
        assert_eq!(out, b"{\"a\":1}\n".to_vec());
    }

    #[test]
    fn el_framing_de_longitud_es_dos_bytes_big_endian() {
        let f = Framing::LengthPrefixed;
        let out = f.encode(b"hola");
        assert_eq!(&out[..2], &[0x00, 0x04]);
        assert_eq!(&out[2..], b"hola");
    }

    #[test]
    fn el_framing_ida_y_vuelve_troceado_en_bytes_arbitrarios() {
        // Se trocea el flujo en trozos de 1, 3, 7 y 1000 bytes: el
        // protocolo real entrega lo que puede en cada `read()`.
        for framing in [Framing::Newline, Framing::LengthPrefixed] {
            let mut esperado: Vec<Vec<u8>> = Vec::new();
            let mut flujo: Vec<u8> = Vec::new();
            for i in 0..5u8 {
                let payload = format!("{{\"n\":{i},\"texto\":\"ñáéí\"}}").into_bytes();
                esperado.push(payload.clone());
                flujo.extend_from_slice(&framing.encode(&payload));
            }
            for trozo in [1usize, 3, 7, 1000] {
                let mut dec = FrameDecoder::with_framing(framing);
                let mut recibido: Vec<Vec<u8>> = Vec::new();
                for bloque in flujo.chunks(trozo) {
                    let frames = dec.push(bloque).expect("no debe fallar");
                    recibido.extend(frames);
                }
                assert_eq!(
                    recibido, esperado,
                    "framing {framing:?} troceado en {trozo}"
                );
                assert_eq!(dec.pending(), 0);
            }
        }
    }

    #[test]
    fn el_framing_se_autodetecta() {
        let mut dec = FrameDecoder::new();
        assert!(dec.framing().is_none());
        // Un paquete JSON empieza por '{' -> newline.
        let frames = dec.push(b"{\"a\":1}\n").unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(dec.framing(), Some(Framing::Newline));

        let mut dec2 = FrameDecoder::new();
        let frames = dec2.push(&Framing::LengthPrefixed.encode(b"xyz")).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(dec2.framing(), Some(Framing::LengthPrefixed));
    }

    #[test]
    fn un_frame_demasiado_grande_se_rechaza() {
        // Tope de 32 bytes: el prefijo declara 64 y no cabe.
        let mut dec = FrameDecoder::with_max_packet(32);
        let bytes = vec![0x00, 0x40];
        assert!(matches!(dec.push(&bytes), Err(FrameError::TooLarge(_))));

        // With official framing, what happens is that the buffer grows without
        // encontrar el '\n'.
        let mut dec2 = FrameDecoder::with_max_packet(32);
        assert!(matches!(
            dec2.push(&vec![b'x'; 64]),
            Err(FrameError::TooLarge(_))
        ));
    }

    // ── Descubrimiento ─────────────────────────────────────────────────────

    #[test]
    fn el_paquete_de_descubrimiento_tiene_los_campos_obligatorios() {
        let id = identidad_de_prueba();
        let p = id.to_discovery_packet(discovery_type_for_port(UDP_PORT_OFFICIAL));
        let b = &p.body;
        for campo in [
            "deviceId",
            "deviceName",
            "deviceType",
            "protocolVersion",
            "incomingCapabilities",
            "outgoingCapabilities",
            "tcpPort",
            "appName",
        ] {
            assert!(
                b.get(campo).is_some(),
                "falta el campo {campo} en el descubrimiento"
            );
        }
        assert_eq!(p.ptype, ptype::IDENTITY);
        assert_eq!(b["deviceId"], json!(id.device_id));
        assert_eq!(b["deviceName"], json!(id.device_name));
        assert_eq!(b["protocolVersion"], json!(PROTOCOL_VERSION));
        assert_eq!(b["tcpPort"], json!(TCP_PORT_DEFAULT));
        assert!(b["incomingCapabilities"].as_array().unwrap().len() >= 3);
        assert!(b["outgoingCapabilities"].as_array().unwrap().len() >= 3);
        // And the swarm guy is the other one.
        let mesh = id.to_discovery_packet(discovery_type_for_port(UDP_PORT_MESH));
        assert_eq!(mesh.ptype, ptype::DISCOVERY);
        assert_eq!(mesh.body["deviceId"], b["deviceId"]);
    }

    #[test]
    fn la_identidad_ida_y_vuelve() {
        let id = identidad_de_prueba();
        let p = id.to_identity_packet();
        let back = Identity::from_packet(&p).expect("debe releerse");
        assert_eq!(back.device_id, id.device_id);
        assert_eq!(back.device_name, id.device_name);
        assert_eq!(back.device_type, id.device_type);
        assert_eq!(back.protocol_version, id.protocol_version);
        assert_eq!(back.tcp_port, id.tcp_port);
        assert_eq!(back.incoming_capabilities, id.incoming_capabilities);
    }

    #[test]
    fn el_device_id_sigue_el_patrono_del_oficial() {
        let id = new_device_id();
        assert_eq!(id.len(), 32);
        assert!(Identity::is_valid_device_id(&id));
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        // Two ids are never the same.
        assert_ne!(id, new_device_id());
    }

    #[test]
    fn el_nombre_se_sanea_como_el_oficial() {
        assert_eq!(
            Identity::sanitize_device_name("a\"b'c;d:e.f!g?h(i)j[k]l<m>n"),
            "abcdefghijklmn"
        );
        assert_eq!(Identity::sanitize_device_name(&"x".repeat(50)).len(), 32);
    }

    #[test]
    fn una_identidad_con_id_invalido_se_rechaza() {
        let mut p = identidad_de_prueba().to_identity_packet();
        p.body["deviceId"] = json!("corto");
        assert!(Identity::from_packet(&p).is_none());
    }

    // ── Pareado (PIN) ──────────────────────────────────────────────────────

    fn peticion(pin: Option<&str>) -> PairRequest {
        PairRequest {
            pair: true,
            pin: pin.map(|s| s.to_string()),
            timestamp: 1_000,
            device_name: Some("otro-nodo".into()),
            device_id: Some(new_device_id()),
        }
    }

    #[test]
    fn el_pin_correcto_se_acepta() {
        let policy = PairPolicy {
            require_pin: true,
            expected_pin: Some("48219037".into()),
            require_user_confirmation: true,
        };
        let d = decide_pairing(&peticion(Some("48219037")), &policy, true, 1_000);
        assert_eq!(d, PairDecision::Accept);
        assert!(d.is_accept());
    }

    #[test]
    fn el_pin_incorrecto_se_rechaza() {
        let policy = PairPolicy {
            require_pin: true,
            expected_pin: Some("48219037".into()),
            require_user_confirmation: true,
        };
        let d = decide_pairing(&peticion(Some("00000000")), &policy, true, 1_000);
        assert_eq!(d, PairDecision::WrongPin);
        assert!(!d.is_accept());
    }

    #[test]
    fn un_paquete_sin_pin_se_rechaza() {
        let policy = PairPolicy {
            require_pin: true,
            expected_pin: Some("48219037".into()),
            require_user_confirmation: true,
        };
        let d = decide_pairing(&peticion(None), &policy, true, 1_000);
        assert_eq!(d, PairDecision::MissingPin);
        assert!(!d.is_accept());
    }

    #[test]
    fn sin_confirmacion_del_usuario_no_se_empareja() {
        let policy = PairPolicy {
            require_pin: true,
            expected_pin: Some("48219037".into()),
            require_user_confirmation: true,
        };
        let d = decide_pairing(&peticion(Some("48219037")), &policy, false, 1_000);
        assert_eq!(d, PairDecision::NeedsUserConfirmation);
        assert!(!d.is_accept());
    }

    #[test]
    fn una_peticion_vieja_se_rechaza() {
        let policy = PairPolicy::default();
        let ahora = 1_000 + PAIR_REQUEST_TTL_S + 60;
        let d = decide_pairing(&peticion(Some("48219037")), &policy, true, ahora);
        assert_eq!(d, PairDecision::Expired);
    }

    #[test]
    fn pair_false_es_un_desempareado() {
        let policy = PairPolicy::default();
        let mut req = peticion(Some("48219037"));
        req.pair = false;
        let d = decide_pairing(&req, &policy, true, 1_000);
        assert_eq!(d, PairDecision::Deny);
    }

    #[test]
    fn el_paquete_de_pareado_ida_y_vuelve_con_el_pin() {
        let req = peticion(Some("48219037"));
        let pkt = req.to_packet();
        assert_eq!(pkt.ptype, ptype::PAIR);
        assert_eq!(pkt.body["pair"], json!(true));
        assert_eq!(pkt.body["pin"], json!("48219037"));
        let back = PairRequest::from_packet(&pkt).expect("debe releerse");
        assert_eq!(back, req);
    }

    #[test]
    fn la_comparacion_de_pin_es_de_tiempo_constante() {
        assert!(verify_pin("48219037", "48219037"));
        assert!(!verify_pin("48219037", "48219038"));
        assert!(!verify_pin("48219037", "4821903"));
        assert!(!verify_pin("48219037", ""));
        // Digest with salt is not the clear PIN.
        let d = pin_digest("48219037", b"sal");
        assert_ne!(d[..], b"48219037"[..]);
        assert_eq!(d, pin_digest("48219037", b"sal"));
        assert_ne!(d, pin_digest("48219037", b"otra"));
    }

    #[test]
    fn el_pin_generado_son_ocho_digitos() {
        for _ in 0..20 {
            let pin = generate_pin();
            assert_eq!(pin.len(), PIN_DIGITS);
            assert!(
                pin.chars().all(|c| c.is_ascii_digit()),
                "pin no numérico: {pin}"
            );
        }
    }

    // ── Canal de control ───────────────────────────────────────────────────

    #[test]
    fn el_ping_devuelve_un_pong() {
        let id = identidad_de_prueba();
        let peers = PeerStore::open("/tmp/kde-test-inexistente");
        let ctx = ControlContext {
            identity: &id,
            peers: &peers,
            local_daemon: None,
            peer_id: "otro".into(),
            peer_trusted: true,
        };
        let resp = handle_control(
            &Packet::new(ptype::PING, json!({ "message": "hola" })),
            &ctx,
        )
        .expect("debe responder");
        assert_eq!(resp.ptype, ptype::PONG);
        assert_eq!(resp.body["message"], json!("hola"));
    }

    #[test]
    fn el_echo_devuelve_el_mismo_texto() {
        let id = identidad_de_prueba();
        let peers = PeerStore::open("/tmp/kde-test-inexistente");
        let ctx = ControlContext {
            identity: &id,
            peers: &peers,
            local_daemon: None,
            peer_id: "otro".into(),
            peer_trusted: true,
        };
        let resp = handle_control(&Packet::new(ptype::ECHO, json!({ "message": "abc" })), &ctx)
            .expect("debe responder");
        assert_eq!(resp.ptype, ptype::ECHO);
        assert_eq!(resp.body["message"], json!("abc"));
    }

    #[test]
    fn un_md_request_de_un_peer_no_emparejado_se_descarta() {
        // SECURITY BORDER: without pairing, the peer cannot request anything
        // (even if the local daemon is available).
        let id = identidad_de_prueba();
        let peers = PeerStore::open("/tmp/kde-test-inexistente");
        let daemon = LocalDaemon::default();
        let ctx = ControlContext {
            identity: &id,
            peers: &peers,
            local_daemon: Some(&daemon),
            peer_id: "desconocido".into(),
            peer_trusted: false,
        };
        let resp = handle_control(
            &Packet::new(
                ptype::MD_REQUEST,
                json!({ "method": "GET", "path": "/api/status" }),
            ),
            &ctx,
        );
        assert!(resp.is_none(), "un peer sin emparejar no obtiene respuesta");
    }

    #[test]
    fn un_tipo_desconocido_se_descarta() {
        let id = identidad_de_prueba();
        let peers = PeerStore::open("/tmp/kde-test-inexistente");
        let ctx = ControlContext {
            identity: &id,
            peers: &peers,
            local_daemon: None,
            peer_id: "otro".into(),
            peer_trusted: true,
        };
        assert!(handle_control(&Packet::new("kdeconnect.runcommand", json!({})), &ctx).is_none());
    }

    #[test]
    fn el_md_request_rechaza_rutas_absolutas() {
        let d = LocalDaemon::default();
        assert!(d.forward("GET", "http://evil.example/", None).is_err());
        assert!(d.forward("GET", "/api/status\n", None).is_err());
        assert!(d.forward("TRACE", "/api/status", None).is_err());
    }

    // ── Almacén de peers ───────────────────────────────────────────────────

    #[test]
    fn el_almacen_de_peers_guarda_y_revisa() {
        let dir = std::env::temp_dir().join(format!("md-kde-peers-{}", std::process::id()));
        let state = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = PeerStore::open(&state);
        store.load().expect("carga vacía");
        let id = new_device_id();
        assert!(!store.is_trusted(&id));
        store
            .trust(PeerRecord {
                device_id: id.clone(),
                device_name: "pc".into(),
                cert_fingerprint: "aa:bb".into(),
                paired_at: 1,
                last_seen: 1,
                trusted: true,
            })
            .expect("guarda");
        assert!(store.is_trusted(&id));
        assert_eq!(store.fingerprint(&id).as_deref(), Some("aa:bb"));

        // Reloading from disk preserves confidence.
        let mut store2 = PeerStore::open(&state);
        store2.load().expect("carga");
        assert!(store2.is_trusted(&id));

        // Y revocar la quita.
        assert!(store2.revoke(&id).expect("revoca"));
        assert!(!store2.is_trusted(&id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── Sesión completa (TCP + TLS + canal de control) ────────────────────

    #[test]
    fn dos_nodos_hacen_ping_por_el_canal_cifrado() {
        // End-to-end testing in loopback: discovery doesn't do
        // missing, but the complete handshake is (clear identity → TLS →
        // identidad cifrada → pin/pong) y el `md.request`.
        use std::net::TcpListener;

        // MEASURED (2026-11-26, CI): este test era **flaky** (fallaba a
        // veces en el CI y pasaba en local).  Dos causas:
        // a) the temporary directory depended ONLY on the PID ⇒ two executions
        // (or two test binaries at the same time) stepped on the state;
        // b) the session timeout was 5 s, too fair with the CI loaded
        //      (handshake TLS + ping) ⇒ `expect("ping")` reventaba.
        // Now the directory is unique per execution and the timeout is long
        // (el RTT medido sigue teniendo que ser < 5 s).
        let unico = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir_a = std::env::temp_dir().join(format!("md-kde-a-{}-{unico}", std::process::id()));
        let dir_b = std::env::temp_dir().join(format!("md-kde-b-{}-{unico}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        let state_a = dir_a.to_string_lossy().to_string();
        let state_b = dir_b.to_string_lossy().to_string();

        let id_a = DeviceIdentity::load_or_create(&state_a, "nodo-a").expect("identidad A");
        let id_b = DeviceIdentity::load_or_create(&state_b, "nodo-b").expect("identidad B");
        let mat_a = TlsMaterial::load_or_create(&state_a, &id_a.device_id).expect("cert A");
        let mat_b = TlsMaterial::load_or_create(&state_b, &id_b.device_id).expect("cert B");

        // Each side trusts the other (with their actual pin).
        let mut store_a = PeerStore::open(&state_a);
        store_a
            .trust(PeerRecord {
                device_id: id_b.device_id.clone(),
                device_name: id_b.device_name.clone(),
                cert_fingerprint: mat_b.fingerprint.clone(),
                paired_at: 0,
                last_seen: 0,
                trusted: true,
            })
            .expect("trust A");
        let mut store_b = PeerStore::open(&state_b);
        store_b
            .trust(PeerRecord {
                device_id: id_a.device_id.clone(),
                device_name: id_a.device_name.clone(),
                cert_fingerprint: mat_a.fingerprint.clone(),
                paired_at: 0,
                last_seen: 0,
                trusted: true,
            })
            .expect("trust B");

        let identity_a = id_a.to_identity("desktop", 0);
        let identity_b = id_b.to_identity("desktop", 0);
        let cfg = SessionConfig {
            framing: Some(Framing::LengthPrefixed),
            // MEASURED (2026-11-26, CI): 5s was too fair with the CI
            // charged (the test sometimes failed).  The measured RTT follows
            // teniendo que ser < 5 s (eso lo comprueba el assert de abajo).
            timeout: Duration::from_secs(20),
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");

        // The one that accepts the connection is the TLS client; the one who starts is the
        // TLS server (KDE Connect protocol roles).
        let cfg_hilo = cfg.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut sess = Session::accept(stream, &identity_a, &mat_a, &store_a, &cfg_hilo)
                .expect("sesion A");
            assert!(sess.trusted);
            assert_eq!(sess.framing, Framing::LengthPrefixed);
            // Contesta al ping y al md.request.
            loop {
                // Cuando B cierra la sesión, `recv` falla y el hilo sale.
                let Ok(p) = sess.recv() else { break };
                match p.ptype.as_str() {
                    ptype::PING => {
                        let resp = handle_control(
                            &p,
                            &ControlContext {
                                identity: &sess.local,
                                peers: &store_a,
                                local_daemon: Some(&LocalDaemon::default()),
                                peer_id: sess.peer.device_id.clone(),
                                peer_trusted: true,
                            },
                        );
                        if let Some(r) = resp {
                            sess.send(&r).expect("pong");
                        }
                    }
                    ptype::MD_REQUEST => {
                        let resp = handle_control(
                            &p,
                            &ControlContext {
                                identity: &sess.local,
                                peers: &store_a,
                                local_daemon: Some(&LocalDaemon::default()),
                                peer_id: sess.peer.device_id.clone(),
                                peer_trusted: true,
                            },
                        );
                        if let Some(r) = resp {
                            sess.send(&r).expect("md.response");
                        }
                    }
                    _ => {}
                }
            }
        });

        let mut sess = Session::connect(addr, &id_a.device_id, &identity_b, &mat_b, &store_b, &cfg)
            .expect("sesion B");
        assert!(sess.trusted, "B debe ver a A como emparejado");
        assert_eq!(sess.peer.device_id, id_a.device_id);

        let rtt = sess.ping().expect("ping");
        assert!(rtt.as_secs_f64() < 5.0, "RTT razonable: {rtt:?}");

        // The md.request reaches the other node and returns the response (the daemon
        // local is not in the test, so the status is 0 with the error).
        let resp = sess
            .request("GET", "/api/status", None)
            .expect("md.response");
        assert_eq!(resp["status"], json!(0));

        // Close the session so that thread A is not left waiting.
        drop(sess);
        handle.join().expect("hilo A");
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
    }

    // ── TLS ────────────────────────────────────────────────────────────────

    #[test]
    fn el_certificado_propio_lo_acepta_rustls() {
        // Si rustls acepta el certificado (SPKI correcto, DER válido), el
        // canal TLS puede arrancar.
        let cert = crate::selfsigned_cert::generate("nodo-test", 30).expect("cert");
        let material = TlsMaterial {
            cert_der: cert.der,
            key_pkcs8: cert.key_pkcs8,
            fingerprint: cert.fingerprint,
        };
        let cfg = material.server_config().expect("rustls acepta el cert");
        assert!(cfg.alpn_protocols.is_empty());
        // The client can also be built (with and without pin).
        assert!(material.client_config(None).is_ok());
        assert!(material.client_config(Some("00")).is_ok());
    }
}
