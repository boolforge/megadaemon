//! MegaDaemon VPS provisioner: a free cloud tier, an instance, the ports,
//! the install, the tests and the report, with no human in the middle.
//!
//! WHY A MODULE OF ITS OWN
//! -----------------------
//! The credentials of a cloud provider are a SECRET.  They may only live in
//! the environment of the process: never in the tree, never in a log, never
//! in the state file and never in the report.  A module of its own keeps that
//! promise auditable: every request is built here, every answer is parsed
//! here, and the only thing that leaves this module is a measured report.
//!
//! THE TWO FREE TARGETS
//! --------------------
//! * **Oracle Cloud Always Free** (the native shape `VM.Standard.A1.Flex`,
//!   Arm).  The REST API of OCI is signed with **RSA-SHA256** over a
//!   canonical signing string (the rule of the official SDK:
//!   `date`, `(request-target)`, `host` and, for a body, `content-length`,
//!   `content-type` and `x-content-sha256`).
//! * **AWS Free Tier** (EC2).  The API of EC2 is the *query* protocol and it
//!   is signed with **SigV4** (HMAC-SHA256 chain).
//!
//! Both signers are implemented here with the crates that are ALREADY in the
//! tree (`rsa`, `sha2`, `base64ct`): **no new dependency enters the
//! repository**.
//!
//! WHAT IT DOES (each step can stop the run)
//! ----------------------------------------
//! 1. Reads the credentials from the ENVIRONMENT (a missing one is a clear
//!    error, never a silent default).
//! 2. Creates the instance (OCI: `POST /20160918/instances`; AWS:
//!    `POST /?Action=RunInstances`).
//! 3. Waits for it to run and resolves its public IP.
//! 4. Opens the ports of MegaDaemon (SSH, the cockpit and the bridge) in the
//!    security list of OCI or in the security group of AWS.
//! 5. Connects over SSH and runs the installer, the health check, the bank of
//!    tests and the publication of the report.
//! 6. Prints a MEASURED report: the instance id, the IP, the time of every
//!    step, the result of the health check and the URL of the tunnel.
//!
//! SAFETY
//! ------
//! * It NEVER deletes an instance that it did not create: everything it
//!   creates is tagged (`megadaemon=vps-sandbox`) and `--teardown` only
//!   destroys an instance whose tag AND whose id match.
//! * `--dry-run` prints the exact requests WITHOUT sending them.
//! * The private key and the secret of AWS never reach a log, an artifact or
//!   the state file (the tests prove it).

use base64ct::Encoding;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ========================================================================= //
// Constants
// ========================================================================= //

/// The free-form tag that marks EVERYTHING this module creates.
pub const TAG_KEY: &str = "megadaemon";
/// The value of the tag of the instances of this module.
pub const TAG_VALUE: &str = "vps-sandbox";

/// The port of SSH (the one that has to be open to install anything).
pub const SSH_PORT: u16 = 22;
/// The port of the cockpit of MegaDaemon (`rust-core/src/mobile/canal.rs`:
/// `PUERTO_COCKPIT = 9090`).  It answers `/health` with `{"ok":true,...}`.
pub const COCKPIT_PORT: u16 = 9090;

/// The ports that are opened in the firewall of the instance.
///
/// MEASURED (2026-12-17): the tree has NO listener on 8787 (the only hit of
/// that port in `rust-core/src` was this module) ⇒ the rule of the legacy
/// bridge was REMOVED: a rule that opens a port where nothing listens is
/// attack surface, not a feature.
pub const PORTS: &[u16] = &[SSH_PORT, COCKPIT_PORT];

/// The default region of OCI (the home region of the tenancy).
pub const OCI_DEFAULT_REGION: &str = "us-phoenix-1";
/// The default region of AWS.
pub const AWS_DEFAULT_REGION: &str = "us-east-1";
/// The default shape of OCI (the free one of the Always Free tier).
pub const OCI_DEFAULT_SHAPE: &str = "VM.Standard.A1.Flex";
/// The default instance type of AWS (it is in the list of the Free plan).
pub const AWS_DEFAULT_INSTANCE_TYPE: &str = "t3.micro";
/// The default user of the SSH connection (the one of the Ubuntu images).
pub const DEFAULT_SSH_USER: &str = "ubuntu";
/// The name of the security group that this module creates in AWS.
pub const AWS_SECURITY_GROUP: &str = "vps-sandbox-sg";
/// The name of the key pair that this module creates in AWS.
pub const AWS_KEY_PAIR: &str = "vps-sandbox-key";
/// The placeholder of the dry run: the id that the DISCOVERY answers.
pub const PLACEHOLDER_ID: &str = "<the id that the API answers>";

/// The timeout of the HTTP request to the cloud API.
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(60);
/// The timeout of the wait of the instance.
pub const BOOT_TIMEOUT: Duration = Duration::from_secs(600);

// ========================================================================= //
// The secret that never talks
// ========================================================================= //

/// A credential that never appears in a log, an artifact or the state file.
///
/// The `Debug` and the `Display` of this type print the LENGTH and
/// nothing else: a report that is printed by accident cannot leak the key.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps a value.
    pub fn new(value: &str) -> Secret {
        Secret(value.to_string())
    }

    /// The value itself (ONLY for the code that signs the request).
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// A safe description: the length and the fingerprint, never the value.
    pub fn fingerprint(&self) -> String {
        format!("len={} sha16={}", self.0.len(), sha16(self.0.as_bytes()))
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret(<redacted>, {})", self.0.len())
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted:{} chars>", self.0.len())
    }
}

/// The first 16 bits of the SHA-256 of a value, in hex.
///
/// MEASURED (2026-12-07): the fingerprint of a credential is what the
/// reports carry (it identifies the credential WITHOUT revealing it).
pub fn sha16(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest
        .iter()
        .take(2)
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
}

/// The SHA-256 of a value, in hex.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
}

/// The base64 of a value (the standard alphabet with padding).
pub fn base64(data: &[u8]) -> String {
    base64ct::Base64::encode_string(data)
}

// ========================================================================= //
// The environment: the ONLY place where a credential lives
// ========================================================================= //

/// Reads a variable of the environment that MUST exist.
///
/// A missing credential is a CLEAR error that names the variable: the
/// provisioner never invents a value and never continues with a default.
pub fn env_required(name: &str) -> Result<String, String> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        Ok(_) => Err(format!(
            "the environment variable {} is empty: the provisioner never invents a credential",
            name
        )),
        Err(_) => Err(format!(
            "the environment variable {} is missing: the provisioner never invents a credential",
            name
        )),
    }
}

/// Reads a variable of the environment that MAY exist.
pub fn env_optional(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The name of the private key of OCI (the file that the console gives).
pub const OCI_KEY_FILE_ENV: &str = "OCI_PRIVATE_KEY_FILE";
/// The name of the compartment of OCI.
pub const OCI_COMPARTMENT_ENV: &str = "OCI_COMPARTMENT_OCID";
/// The name of the user of OCI.
pub const OCI_USER_ENV: &str = "OCI_USER_OCID";
/// The name of the tenancy of OCI.
pub const OCI_TENANCY_ENV: &str = "OCI_TENANCY_OCID";
/// The name of the fingerprint of the key of OCI.
pub const OCI_FINGERPRINT_ENV: &str = "OCI_API_KEY_FINGERPRINT";
/// The name of the region of OCI.
pub const OCI_REGION_ENV: &str = "OCI_REGION";
/// The name of the access key of AWS.
pub const AWS_ACCESS_KEY_ENV: &str = "AWS_ACCESS_KEY_ID";
/// The name of the secret of AWS.
pub const AWS_SECRET_KEY_ENV: &str = "AWS_SECRET_ACCESS_KEY";
/// The name of the region of AWS.
pub const AWS_REGION_ENV: &str = "AWS_DEFAULT_REGION";
/// The name of the AMI of AWS (optional: the provisioner can discover it).
pub const AWS_AMI_ENV: &str = "AWS_AMI_ID";
/// The name of the type of instance of AWS.
pub const AWS_INSTANCE_TYPE_ENV: &str = "AWS_INSTANCE_TYPE";
/// The name of the credential of Drive (base64 of a JSON, NEVER in the tree).
pub const DRIVE_CREDENTIAL_ENV: &str = "MEGADAEMON_GDRIVE_CREDENTIAL";
/// The name of the key of SSH of the instance.
pub const SSH_KEY_ENV: &str = "VPS_SSH_KEY_FILE";
/// The name of the user of SSH.
pub const SSH_USER_ENV: &str = "VPS_SSH_USER";
/// The name of the file that holds the known hosts of SSH.
pub const SSH_KNOWN_HOSTS_ENV: &str = "VPS_SSH_KNOWN_HOSTS";
/// The name of the variable that overrides the endpoint of the API.
///
/// MEASURED (2026-12-17): the offline bank of tests points it to the
/// loopback (the request that leaves the process is the request that the
/// server of the test sees) and a proxy of the owner can point it to
/// another host.
pub const API_ENDPOINT_ENV: &str = "VPS_API_ENDPOINT";

/// The credentials of Oracle Cloud.
///
/// The private key is a FILE: the path is not a secret, the CONTENT is, and
/// the content is read once and kept in memory.
#[derive(Clone)]
pub struct OciCredentials {
    /// The OCID of the tenancy.
    pub tenancy_ocid: String,
    /// The OCID of the user.
    pub user_ocid: String,
    /// The fingerprint of the API key.
    pub fingerprint: String,
    /// The path of the PEM file of the private key.
    pub private_key_path: PathBuf,
    /// The OCID of the compartment.
    pub compartment_ocid: String,
    /// The region of the tenancy.
    pub region: String,
}

impl fmt::Debug for OciCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OciCredentials")
            .field("tenancy_ocid", &self.tenancy_ocid)
            .field("user_ocid", &self.user_ocid)
            .field("fingerprint", &self.fingerprint)
            .field("private_key_path", &self.private_key_path)
            .field("compartment_ocid", &self.compartment_ocid)
            .field("region", &self.region)
            .finish()
    }
}

impl OciCredentials {
    /// Reads the credentials of OCI from the environment.
    pub fn from_env() -> Result<OciCredentials, String> {
        Ok(OciCredentials {
            tenancy_ocid: env_required(OCI_TENANCY_ENV)?,
            user_ocid: env_required(OCI_USER_ENV)?,
            fingerprint: env_required(OCI_FINGERPRINT_ENV)?,
            private_key_path: PathBuf::from(env_required(OCI_KEY_FILE_ENV)?),
            compartment_ocid: env_required(OCI_COMPARTMENT_ENV)?,
            region: env_optional(OCI_REGION_ENV).unwrap_or_else(|| OCI_DEFAULT_REGION.to_string()),
        })
    }

    /// The `keyId` of the Authorization header: tenancy, user and fingerprint.
    pub fn key_id(&self) -> String {
        format!(
            "{}/{}/{}",
            self.tenancy_ocid, self.user_ocid, self.fingerprint
        )
    }

    /// The host of the API of this region.
    pub fn host(&self) -> String {
        format!("iaas.{}.oraclecloud.com", self.region)
    }

    /// The base URL of the API of this region.
    pub fn base_url(&self) -> String {
        format!("https://{}", self.host())
    }
}

/// The credentials of AWS.
#[derive(Clone)]
pub struct AwsCredentials {
    /// The access key id.
    pub access_key_id: String,
    /// The secret (NEVER printed).
    pub secret_access_key: Secret,
    /// The region.
    pub region: String,
    /// The AMI (optional: the provisioner can discover it).
    pub ami_id: Option<String>,
    /// The type of the instance.
    pub instance_type: String,
}

impl fmt::Debug for AwsCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AwsCredentials")
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &self.secret_access_key)
            .field("region", &self.region)
            .field("ami_id", &self.ami_id)
            .field("instance_type", &self.instance_type)
            .finish()
    }
}

impl AwsCredentials {
    /// Reads the credentials of AWS from the environment.
    pub fn from_env() -> Result<AwsCredentials, String> {
        Ok(AwsCredentials {
            access_key_id: env_required(AWS_ACCESS_KEY_ENV)?,
            secret_access_key: Secret::new(&env_required(AWS_SECRET_KEY_ENV)?),
            region: env_optional(AWS_REGION_ENV).unwrap_or_else(|| AWS_DEFAULT_REGION.to_string()),
            ami_id: env_optional(AWS_AMI_ENV),
            instance_type: env_optional(AWS_INSTANCE_TYPE_ENV)
                .unwrap_or_else(|| AWS_DEFAULT_INSTANCE_TYPE.to_string()),
        })
    }

    /// The host of the API of EC2 in this region.
    pub fn host(&self) -> String {
        format!("ec2.{}.amazonaws.com", self.region)
    }

    /// The base URL of the API of EC2 in this region.
    pub fn base_url(&self) -> String {
        format!("https://{}", self.host())
    }
}

// ========================================================================= //
// The clock (UTC, without a calendar crate)
// ========================================================================= //

/// The parts of a UTC instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcParts {
    /// The year (for example 2026).
    pub year: i64,
    /// The month (1..=12).
    pub month: u32,
    /// The day (1..=31).
    pub day: u32,
    /// The hour (0..=23).
    pub hour: u32,
    /// The minute (0..=59).
    pub minute: u32,
    /// The second (0..=59).
    pub second: u32,
    /// The day of the week (0 = Sunday).
    pub weekday: u32,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// The UTC instant of now.
pub fn utc_now() -> UtcParts {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_from_unix(secs)
}

/// The UTC instant of a count of seconds since the epoch.
///
/// The conversion is the one of the civil calendar (the algorithm of Howard
/// Hinnant): it is verified by the tests with known instants.
pub fn utc_from_unix(secs: i64) -> UtcParts {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    UtcParts {
        year,
        month: m as u32,
        day: d as u32,
        hour: (rem / 3600) as u32,
        minute: ((rem % 3600) / 60) as u32,
        second: (rem % 60) as u32,
        weekday: (((days % 7) + 7 + 4) % 7) as u32,
    }
}

/// The date of the HTTP header `date` (RFC 1123, the format of OCI).
///
/// MEASURED (2026-12-17): the example of the official documentation of OCI
/// is `Thu, 05 Jan 2014 21:31:40 GMT`.
pub fn rfc1123(parts: &UtcParts) -> String {
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        WEEKDAYS[parts.weekday as usize],
        parts.day,
        MONTHS[(parts.month - 1) as usize],
        parts.year,
        parts.hour,
        parts.minute,
        parts.second
    )
}

/// The date of the header `x-amz-date` of AWS (`20130708T220855Z`).
pub fn iso8601_basic(parts: &UtcParts) -> String {
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        parts.year, parts.month, parts.day, parts.hour, parts.minute, parts.second
    )
}

/// The scope of the date of AWS (`20130708`).
pub fn scope_date(parts: &UtcParts) -> String {
    format!("{:04}{:02}{:02}", parts.year, parts.month, parts.day)
}

// ========================================================================= //
// HMAC-SHA256 (the chain of SigV4), built on sha2
// ========================================================================= //

/// The HMAC-SHA256 of a message with a key (RFC 2104).
///
/// It is written here (and not taken from a crate) because the tree must not
/// grow: `sha2` is already there and HMAC is 20 lines.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut padded = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        padded[..digest.len()].copy_from_slice(&digest);
    } else {
        padded[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36u8; BLOCK];
    let mut outer_pad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        inner_pad[i] ^= padded[i];
        outer_pad[i] ^= padded[i];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer.finalize());
    out
}

/// The hex of a byte vector.
pub fn hex(data: &[u8]) -> String {
    data.iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
}

/// The host of an endpoint (the scheme and the trailing slash are removed).
///
/// It is the host that the signature of OCI and the canonical request of AWS
/// cover: with the loopback of the tests it is `127.0.0.1:PORT`.
pub fn host_of_endpoint(endpoint: &str) -> String {
    let rest = endpoint
        .strip_prefix("https://")
        .or_else(|| endpoint.strip_prefix("http://"))
        .unwrap_or(endpoint);
    rest.trim_end_matches('/').to_string()
}

/// The URI encoding of AWS (RFC 3986: the unreserved are `A-Za-z0-9-_.~`).
pub fn uri_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

// ========================================================================= //
// The HTTP transport (the seam that the tests replace)
// ========================================================================= //

/// A request that leaves the process.
#[derive(Clone, Debug, Default)]
pub struct HttpRequest {
    /// The method (POST, GET, DELETE).
    pub method: String,
    /// The URL (the query string included).
    pub url: String,
    /// The headers, in the order they are sent.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl HttpRequest {
    /// A request without body.
    pub fn new(method: &str, url: &str) -> HttpRequest {
        HttpRequest {
            method: method.to_string(),
            url: url.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Adds a header.
    pub fn header(mut self, name: &str, value: &str) -> HttpRequest {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Sets the body.
    pub fn body(mut self, body: Vec<u8>) -> HttpRequest {
        self.body = body;
        self
    }

    /// The body as text.
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The value of a header (the name is compared without case).
    pub fn header_value(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }

    /// The description of the request for the `--dry-run`.
    ///
    /// The VALUE of the signature is never printed: it is a derived value
    /// (not the secret itself), but a report does not need it and a report
    /// that leaks is a report that is copied around.
    pub fn describe(&self) -> String {
        let mut out = format!("{} {}", self.method, self.url);
        for (name, value) in &self.headers {
            let shown = if name.eq_ignore_ascii_case("authorization") {
                redact_authorization(value)
            } else {
                value.clone()
            };
            out.push_str(&format!("\n  {}: {}", name, shown));
        }
        if !self.body.is_empty() {
            out.push_str(&format!("\n  body: {}", self.body_text()));
        }
        out
    }
}

/// Hides the signature of an Authorization header (the rest is kept: the
/// shape of the request is what the dry run has to show).
pub fn redact_authorization(value: &str) -> String {
    // The signature is a DERIVED value and the credential of AWS is the
    // IDENTIFIER of the key: neither of them travels in a report.
    const OCULTOS: &[&str] = &["Credential=", "Signature=", "signature="];
    let mut out = String::new();
    for part in value.split(',') {
        let trimmed = part.trim();
        if !out.is_empty() {
            out.push_str(", ");
        }
        let mut piece = trimmed.to_string();
        for clave in OCULTOS {
            if let Some(at) = piece.find(clave) {
                let cabeza = &piece[..at];
                let cola = &piece[at + clave.len()..];
                // The value ends at the next space (the scope of AWS is
                // id/date/region/service/aws4_request).
                let largo = cola.find(' ').unwrap_or(cola.len());
                let resto = &cola[largo..];
                piece = format!(
                    "{}{}=<redacted>{}",
                    cabeza,
                    clave.trim_end_matches('='),
                    resto
                );
            }
        }
        out.push_str(&piece);
    }
    out
}

/// The answer of the server.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The body.
    pub body: String,
}

impl HttpResponse {
    /// The body parsed as JSON.
    pub fn json(&self) -> Result<Value, String> {
        serde_json::from_str(&self.body)
            .map_err(|e| format!("the answer of the API is not JSON: {}", e))
    }
}

/// Where the bytes come from.
pub trait HttpTransport {
    /// Sends a request and returns the answer (a 4xx or a 5xx is an ANSWER,
    /// not an error: the API explains its own refusals).
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
    /// The name of the transport (for the report).
    fn name(&self) -> &'static str;
}

/// The production transport: `ureq` over rustls (no subprocess, no curl).
pub struct UreqTransport {
    /// The deadline of every request.
    pub timeout: Duration,
}

impl Default for UreqTransport {
    fn default() -> UreqTransport {
        UreqTransport {
            timeout: HTTP_TIMEOUT,
        }
    }
}

impl HttpTransport for UreqTransport {
    fn name(&self) -> &'static str {
        "ureq"
    }

    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        // MEASURED (2026-12-17): the builder of `ureq` 3 has TWO types (the
        // one with a body and the one without it) and they do NOT fit in the
        // same `match`: the arms are built separately.
        let sent = match request.method.as_str() {
            "GET" => {
                let mut builder = agent.get(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(name, value);
                }
                builder.call()
            }
            "DELETE" => {
                let mut builder = agent.delete(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(name, value);
                }
                builder.call()
            }
            _ => {
                let mut builder = agent.post(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(name, value);
                }
                builder.send(request.body.as_slice())
            }
        };
        let response = match sent {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(code)) => {
                return Err(format!("the API answered the status {}", code))
            }
            Err(error) => return Err(format!("the API is unreachable: {}", error)),
        };
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .read_to_string()
            .map_err(|e| format!("the answer of the API could not be read: {}", e))?;
        Ok(HttpResponse { status, body })
    }
}

// ========================================================================= //
// The signer of Oracle Cloud (RSA-SHA256)
// ========================================================================= //

/// The signer of the requests of OCI.
///
/// The rule is the one of the official SDK (and the one of the official
/// documentation): the signing string is the list of the signed headers
/// `name: value`, joined with `\n` (WITHOUT a final newline), and the
/// signature is the base64 of the RSA-SHA256 of that string.
pub struct OciSigner {
    /// The private key (in memory, never printed).
    key: rsa::PrivateKey,
    /// The `keyId` of the Authorization header.
    key_id: String,
}

impl fmt::Debug for OciSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OciSigner")
            .field("key_id", &self.key_id)
            .field("key", &"<private>")
            .finish()
    }
}

/// The result of the signature of a request of OCI.
#[derive(Clone, Debug, Default)]
pub struct SignedRequest {
    /// The headers that TRAVEL (the `Authorization` is the last).
    pub headers: Vec<(String, String)>,
    /// The string that was signed (it is what the bank of tests verifies).
    pub signing_string: String,
}

/// The generic headers of OCI (the order is the one of the SDK).
pub const OCI_GENERIC_HEADERS: &[&str] = &["date", "(request-target)", "host"];
/// The headers of OCI that carry the body (only for POST, PUT and PATCH).
pub const OCI_BODY_HEADERS: &[&str] = &["content-length", "content-type", "x-content-sha256"];

impl OciSigner {
    /// Builds a signer with a key that is already in memory.
    pub fn from_key(key: rsa::PrivateKey, key_id: &str) -> OciSigner {
        OciSigner {
            key,
            key_id: key_id.to_string(),
        }
    }

    /// Loads the private key of a PEM file (PKCS#8 or PKCS#1).
    pub fn from_pem_file(path: &Path, key_id: &str) -> Result<OciSigner, String> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            format!(
                "the private key of OCI could not be read from {}: {}",
                path.display(),
                e
            )
        })?;
        let key = parse_rsa_pem(&text)?;
        Ok(OciSigner::from_key(key, key_id))
    }

    /// The `keyId` of this signer.
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// The headers of a signed request (the `Authorization` is the last).
    ///
    /// * `path_and_query` is the path of the request WITH its query string.
    /// * `content_type` is `None` for the requests without body.
    pub fn sign(
        &self,
        method: &str,
        path_and_query: &str,
        host: &str,
        date: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Result<SignedRequest, String> {
        // The string that is signed.
        let mut signing_parts: Vec<String> = Vec::new();
        signing_parts.push(format!("date: {}", date));
        signing_parts.push(format!(
            "(request-target): {} {}",
            method.to_lowercase(),
            path_and_query
        ));
        signing_parts.push(format!("host: {}", host));

        // The headers that TRAVEL.
        let mut headers: Vec<(String, String)> = Vec::new();
        headers.push(("date".to_string(), date.to_string()));

        let has_body = matches!(method.to_uppercase().as_str(), "POST" | "PUT" | "PATCH");
        if has_body {
            let content_type = content_type.unwrap_or("application/json");
            let body_hash = base64(&Sha256::digest(body));
            let length = body.len().to_string();
            // The length is NOT sent (the client HTTP computes it from the
            // body) but it IS signed.
            headers.push(("content-type".to_string(), content_type.to_string()));
            headers.push(("x-content-sha256".to_string(), body_hash.clone()));
            signing_parts.push(format!("content-length: {}", length));
            signing_parts.push(format!("content-type: {}", content_type));
            signing_parts.push(format!("x-content-sha256: {}", body_hash));
        }

        let signing_string = signing_parts.join("\n");
        let signature = self.sign_bytes(signing_string.as_bytes())?;

        let signed_names: Vec<&str> = if has_body {
            OCI_GENERIC_HEADERS
                .iter()
                .chain(OCI_BODY_HEADERS.iter())
                .copied()
                .collect()
        } else {
            OCI_GENERIC_HEADERS.to_vec()
        };
        let authorization = format!(
            "Signature version=\"1\",headers=\"{}\",keyId=\"{}\",algorithm=\"rsa-sha256\",signature=\"{}\"",
            signed_names.join(" "),
            self.key_id,
            signature
        );
        headers.push(("Authorization".to_string(), authorization));
        Ok(SignedRequest {
            headers,
            signing_string,
        })
    }

    /// The RSA-SHA256 of a message, in base64.
    pub fn sign_bytes(&self, message: &[u8]) -> Result<String, String> {
        use rsa::pkcs1v15::SigningKey;
        use rsa::signature::{SignatureEncoding, Signer};
        let signing_key = SigningKey::<Sha256>::new(self.key.clone());
        let signature = signing_key
            .try_sign(message)
            .map_err(|e| format!("the signature of OCI could not be computed: {}", e))?;
        Ok(base64(signature.to_bytes().as_ref()))
    }
}

/// Parses a PEM of a private key (PKCS#8 first, PKCS#1 after).
pub fn parse_rsa_pem(text: &str) -> Result<rsa::PrivateKey, String> {
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::DecodePrivateKey;
    if let Ok(key) = rsa::PrivateKey::from_pkcs8_pem(text) {
        return Ok(key);
    }
    if let Ok(key) = rsa::PrivateKey::from_pkcs1_pem(text) {
        return Ok(key);
    }
    Err("the private key is not a PEM of RSA (PKCS#8 or PKCS#1)".to_string())
}

// ========================================================================= //
// The signer of AWS (SigV4)
// ========================================================================= //

/// The signer of the requests of AWS (SigV4, HMAC-SHA256).
pub struct AwsSigner {
    /// The credentials (the secret is never printed).
    creds: AwsCredentials,
}

impl fmt::Debug for AwsSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AwsSigner")
            .field("access_key_id", &self.creds.access_key_id)
            .field("secret_access_key", &self.creds.secret_access_key)
            .field("region", &self.creds.region)
            .finish()
    }
}

impl AwsSigner {
    /// Builds the signer of these credentials.
    pub fn new(creds: AwsCredentials) -> AwsSigner {
        AwsSigner { creds }
    }

    /// The canonical query string of a request (the parameters sorted).
    pub fn canonical_query(params: &[(String, String)]) -> String {
        let mut sorted: Vec<&(String, String)> = params.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        sorted
            .iter()
            .map(|(k, v)| format!("{}={}", uri_encode(k), uri_encode(v)))
            .collect::<Vec<String>>()
            .join("&")
    }

    /// The headers of a signed request (the `Authorization` is the last).
    ///
    /// * `canonical_uri` is the path of the request (`/` for the query
    ///   protocol of EC2).
    /// * `params` are the parameters of the query string.
    pub fn headers(
        &self,
        method: &str,
        host: &str,
        canonical_uri: &str,
        params: &[(String, String)],
        payload: &[u8],
        parts: &UtcParts,
    ) -> Result<Vec<(String, String)>, String> {
        let amz_date = iso8601_basic(parts);
        let date = scope_date(parts);
        let payload_hash = hex(&Sha256::digest(payload));

        let canonical_request = format!(
            "{}\n{}\n{}\nhost:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n\nhost;x-amz-content-sha256;x-amz-date\n{}",
            method.to_uppercase(),
            canonical_uri,
            AwsSigner::canonical_query(params),
            host,
            payload_hash,
            amz_date,
            payload_hash
        );
        let scope = format!("{}/{}/ec2/aws4_request", date, self.creds.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{}\n{}\n{}",
            amz_date,
            scope,
            hex(&Sha256::digest(canonical_request.as_bytes()))
        );

        let k_date = hmac_sha256(
            format!("AWS4{}", self.creds.secret_access_key.expose()).as_bytes(),
            date.as_bytes(),
        );
        let k_region = hmac_sha256(&k_date, self.creds.region.as_bytes());
        let k_service = hmac_sha256(&k_region, b"ec2");
        let k_signing = hmac_sha256(&k_service, b"aws4_request");
        let signature = hex(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature={}",
            self.creds.access_key_id, scope, signature
        );

        Ok(vec![
            ("x-amz-date".to_string(), amz_date),
            ("x-amz-content-sha256".to_string(), payload_hash),
            ("Authorization".to_string(), authorization),
        ])
    }
}

// ========================================================================= //
// The XML of the answers of EC2 (the query protocol answers in XML)
// ========================================================================= //

/// The value of the first tag of an XML answer.
///
/// The answers of EC2 are XML (the query protocol): this scanner reads the
/// value of a tag without a parser (the tree of the tree is NOT in the
/// dependencies of the daemon and the answers are flat).
pub fn xml_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_string())
}

/// The public IP of an instance of EC2.
///
/// MEASURED (2026-12-17): the tag of the API of EC2 is `ipAddress` (the one
/// of OCI is `publicIp`): the reader accepts the two.
pub fn aws_public_ip(item: &str) -> Option<String> {
    xml_value(item, "ipAddress").or_else(|| xml_value(item, "publicIpAddress"))
}

/// The blocks of the items of a list of an XML answer.
pub fn xml_items(xml: &str, item: &str) -> Vec<String> {
    let open = format!("<{}>", item);
    let close = format!("</{}>", item);
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        match after.find(&close) {
            Some(j) => {
                out.push(after[..j].to_string());
                rest = &after[j + close.len()..];
            }
            None => break,
        }
    }
    out
}

// ========================================================================= //
// The client of Oracle Cloud
// ========================================================================= //

/// What has to be created in OCI.
#[derive(Clone, Debug)]
pub struct LaunchSpec {
    /// The name that the console shows.
    pub display_name: String,
    /// The shape (the free one of the Always Free tier).
    pub shape: String,
    /// The OCPUs (the Flex shape takes them).
    pub ocpus: f64,
    /// The memory, in GB.
    pub memory_gb: f64,
    /// The OCID of the image (when it is `None`, the caller picks it).
    pub image_id: Option<String>,
    /// The OCID of the subnet (when it is `None`, the caller picks it).
    pub subnet_id: Option<String>,
    /// The availability domain (optional in IaaS: the API picks one).
    pub availability_domain: Option<String>,
    /// The public key of SSH (the value of `ssh_authorized_keys`).
    pub ssh_public_key: String,
    /// The size of the boot volume, in GB (the free tier gives 200 GB).
    pub boot_volume_gb: Option<f64>,
}

impl Default for LaunchSpec {
    fn default() -> LaunchSpec {
        LaunchSpec {
            display_name: format!("{}-{}", TAG_VALUE, "sandbox"),
            shape: OCI_DEFAULT_SHAPE.to_string(),
            // MEASURED (2026-12-17, the official documentation of the free
            // tier): "ensure that you have no more than 2 OCPUs and 12 GB of
            // memory in total across all the OCI Ampere A1 Compute instances
            // in your tenancy".  The default is the SAFE one: more than the
            // allowance is NOT free.
            ocpus: 2.0,
            memory_gb: 12.0,
            image_id: None,
            subnet_id: None,
            availability_domain: None,
            ssh_public_key: String::new(),
            boot_volume_gb: Some(50.0),
        }
    }
}

/// The client of the REST API of OCI.
pub struct OciClient {
    /// The credentials.
    pub creds: OciCredentials,
    /// The signer (the private key, in memory).
    signer: OciSigner,
    /// The transport.
    transport: Rc<dyn HttpTransport>,
    /// The endpoint of the API when it is NOT the one of the region (the
    /// tests point it to the loopback: the shape of the request is the same).
    endpoint: Option<String>,
}

impl fmt::Debug for OciClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OciClient")
            .field("creds", &self.creds)
            .field("signer", &self.signer)
            .field("transport", &self.transport.name())
            .field("endpoint", &self.endpoint)
            .finish()
    }
}

impl OciClient {
    /// Builds the client.
    pub fn new(
        creds: OciCredentials,
        signer: OciSigner,
        transport: Rc<dyn HttpTransport>,
    ) -> OciClient {
        OciClient {
            creds,
            signer,
            transport,
            endpoint: None,
        }
    }

    /// Builds a client that talks to ANOTHER endpoint.
    ///
    /// MEASURED (2026-12-17): this is the seam that the offline bank of
    /// tests uses: the request that leaves the process is the request that
    /// the loopback sees, with the same method, the same URL, the same
    /// headers and the same body.
    pub fn with_endpoint(
        creds: OciCredentials,
        signer: OciSigner,
        transport: Rc<dyn HttpTransport>,
        endpoint: &str,
    ) -> OciClient {
        OciClient {
            creds,
            signer,
            transport,
            endpoint: Some(endpoint.to_string()),
        }
    }

    /// The host of the API (it is what the signature covers).
    pub fn host(&self) -> String {
        match &self.endpoint {
            Some(base) => host_of_endpoint(base),
            None => self.creds.host(),
        }
    }

    /// The base URL of the API.
    pub fn base(&self) -> String {
        match &self.endpoint {
            Some(base) => base.trim_end_matches('/').to_string(),
            None => self.creds.base_url(),
        }
    }

    /// The request that launches an instance (PURE: it can be printed).
    pub fn launch_request(&self, spec: &LaunchSpec, date: &str) -> HttpRequest {
        let mut body = json!({
            "compartmentId": self.creds.compartment_ocid,
            "displayName": spec.display_name,
            "shape": spec.shape,
            "shapeConfig": {
                "ocpus": spec.ocpus,
                "memoryInGBs": spec.memory_gb,
            },
            "sourceDetails": {
                "sourceType": "IMAGE",
            },
            "createVnicDetails": {
                "assignPublicIp": true,
            },
            "metadata": {
                "ssh_authorized_keys": spec.ssh_public_key,
            },
            "freeformTags": {
                TAG_KEY: TAG_VALUE,
            },
        });
        let object = body.as_object_mut().expect("the body is an object");
        if let Some(image) = &spec.image_id {
            object
                .get_mut("sourceDetails")
                .and_then(|v| v.as_object_mut())
                .expect("the source is an object")
                .insert("imageId".to_string(), json!(image));
        }
        if let Some(boot) = spec.boot_volume_gb {
            object
                .get_mut("sourceDetails")
                .and_then(|v| v.as_object_mut())
                .expect("the source is an object")
                .insert("bootVolumeSizeInGBs".to_string(), json!(boot));
        }
        if let Some(subnet) = &spec.subnet_id {
            object
                .get_mut("createVnicDetails")
                .and_then(|v| v.as_object_mut())
                .expect("the vnic is an object")
                .insert("subnetId".to_string(), json!(subnet));
        }
        if let Some(availability) = &spec.availability_domain {
            object.insert("availabilityDomain".to_string(), json!(availability));
        }
        self.signed("POST", "/20160918/instances", date, Some(body))
    }

    /// Launches an instance.
    pub fn launch(&self, spec: &LaunchSpec) -> Result<Value, String> {
        let date = rfc1123(&utc_now());
        let request = self.launch_request(spec, &date);
        let response = self.transport.send(&request)?;
        self.check(response, "launch the instance")
    }

    /// The request that reads an instance.
    pub fn get_instance_request(&self, instance_id: &str, date: &str) -> HttpRequest {
        self.signed(
            "GET",
            &format!("/20160918/instances/{}", instance_id),
            date,
            None,
        )
    }

    /// Reads an instance (its state and its public IP).
    pub fn get_instance(&self, instance_id: &str) -> Result<Value, String> {
        let date = rfc1123(&utc_now());
        let request = self.get_instance_request(instance_id, &date);
        let response = self.transport.send(&request)?;
        self.check(response, "read the instance")
    }

    /// The request that lists the instances of the compartment.
    pub fn list_instances_request(&self, date: &str) -> HttpRequest {
        let query = format!(
            "/20160918/instances?compartmentId={}",
            uri_encode(&self.creds.compartment_ocid)
        );
        self.signed("GET", &query, date, None)
    }

    /// Lists the instances of the compartment.
    pub fn list_instances(&self) -> Result<Vec<Value>, String> {
        let date = rfc1123(&utc_now());
        let request = self.list_instances_request(&date);
        let response = self.transport.send(&request)?;
        let value = self.check(response, "list the instances")?;
        let items = value
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items)
    }

    /// The request that destroys an instance.
    pub fn terminate_request(&self, instance_id: &str, date: &str) -> HttpRequest {
        self.signed(
            "DELETE",
            &format!("/20160918/instances/{}", instance_id),
            date,
            None,
        )
    }

    /// Destroys an instance.
    pub fn terminate(&self, instance_id: &str) -> Result<(), String> {
        let date = rfc1123(&utc_now());
        let request = self.terminate_request(instance_id, &date);
        let response = self.transport.send(&request)?;
        self.check(response, "destroy the instance")?;
        Ok(())
    }

    /// The request that opens a port in a security list.
    ///
    /// The rule is an INGRESS rule of TCP, from anywhere, to the port.
    pub fn add_rule_request(&self, security_list_id: &str, port: u16, date: &str) -> HttpRequest {
        let body = json!({
            "securityListId": security_list_id,
            "direction": "INGRESS",
            "protocol": "6",
            "source": "0.0.0.0/0",
            "sourceType": "CIDR_BLOCK",
            "tcpOptions": {
                "destinationPortRange": {
                    "min": port,
                    "max": port,
                },
            },
            "description": format!("megadaemon vps (port {})", port),
        });
        self.signed("POST", "/20160918/securityListRules", date, Some(body))
    }

    /// Opens a port in a security list.
    pub fn add_rule(&self, security_list_id: &str, port: u16) -> Result<Value, String> {
        let date = rfc1123(&utc_now());
        let request = self.add_rule_request(security_list_id, port, &date);
        let response = self.transport.send(&request)?;
        self.check(response, "open the port")
    }

    /// The request that lists the VCNs of the compartment.
    pub fn list_vcns_request(&self, date: &str) -> HttpRequest {
        let query = format!(
            "/20160918/vcns?compartmentId={}",
            uri_encode(&self.creds.compartment_ocid)
        );
        self.signed("GET", &query, date, None)
    }

    /// Lists the VCNs of the compartment.
    pub fn list_vcns(&self) -> Result<Vec<Value>, String> {
        let date = rfc1123(&utc_now());
        let request = self.list_vcns_request(&date);
        let response = self.transport.send(&request)?;
        let value = self.check(response, "list the VCNs")?;
        Ok(value
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// The request that lists the subnets of a VCN.
    pub fn list_subnets_request(&self, vcn_id: &str, date: &str) -> HttpRequest {
        let query = format!(
            "/20160918/subnets?compartmentId={}&vcnId={}",
            uri_encode(&self.creds.compartment_ocid),
            uri_encode(vcn_id)
        );
        self.signed("GET", &query, date, None)
    }

    /// Lists the subnets of a VCN.
    pub fn list_subnets(&self, vcn_id: &str) -> Result<Vec<Value>, String> {
        let date = rfc1123(&utc_now());
        let request = self.list_subnets_request(vcn_id, &date);
        let response = self.transport.send(&request)?;
        let value = self.check(response, "list the subnets")?;
        Ok(value
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// The request that lists the security lists of a VCN.
    pub fn list_security_lists_request(&self, vcn_id: &str, date: &str) -> HttpRequest {
        let query = format!(
            "/20160918/securityLists?compartmentId={}&vcnId={}",
            uri_encode(&self.creds.compartment_ocid),
            uri_encode(vcn_id)
        );
        self.signed("GET", &query, date, None)
    }

    /// Lists the security lists of a VCN.
    pub fn list_security_lists(&self, vcn_id: &str) -> Result<Vec<Value>, String> {
        let date = rfc1123(&utc_now());
        let request = self.list_security_lists_request(vcn_id, &date);
        let response = self.transport.send(&request)?;
        let value = self.check(response, "list the security lists")?;
        Ok(value
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// The request that lists the images of the compartment.
    pub fn list_images_request(&self, date: &str) -> HttpRequest {
        let query = format!(
            "/20160918/images?compartmentId={}",
            uri_encode(&self.creds.compartment_ocid)
        );
        self.signed("GET", &query, date, None)
    }

    /// Lists the images of the compartment.
    pub fn list_images(&self) -> Result<Vec<Value>, String> {
        let date = rfc1123(&utc_now());
        let request = self.list_images_request(&date);
        let response = self.transport.send(&request)?;
        let value = self.check(response, "list the images")?;
        Ok(value
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// Signs a request of this client.
    fn signed(
        &self,
        method: &str,
        path_and_query: &str,
        date: &str,
        body: Option<Value>,
    ) -> HttpRequest {
        let host = self.host();
        let url = format!("{}{}", self.base(), path_and_query);
        let (payload, content_type) = match body {
            Some(value) => (
                serde_json::to_vec(&value).unwrap_or_default(),
                Some("application/json"),
            ),
            None => (Vec::new(), None),
        };
        let signed = self
            .signer
            .sign(method, path_and_query, &host, date, content_type, &payload)
            .unwrap_or_default();
        let mut request = HttpRequest::new(method, &url).body(payload);
        for (name, value) in signed.headers {
            request = request.header(&name, &value);
        }
        request
    }

    /// Checks the answer of the API and returns its JSON.
    fn check(&self, response: HttpResponse, what: &str) -> Result<Value, String> {
        if !(200..300).contains(&response.status) {
            let code = response
                .json()
                .ok()
                .and_then(|v| v.get("code").and_then(|c| c.as_str()).map(String::from))
                .unwrap_or_else(|| String::from("unknown"));
            let message = response
                .json()
                .ok()
                .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(String::from))
                .unwrap_or_else(|| response.body.chars().take(240).collect());
            return Err(format!(
                "the API refused to {}: HTTP {} (code {}): {}",
                what, response.status, code, message
            ));
        }
        response.json()
    }
}

// ========================================================================= //
// The client of AWS (the query protocol of EC2)
// ========================================================================= //

/// What has to be created in AWS.
#[derive(Clone, Debug)]
pub struct AwsLaunchSpec {
    /// The AMI (the region decides which one).
    pub ami_id: String,
    /// The type of the instance.
    pub instance_type: String,
    /// The name of the key pair.
    pub key_name: String,
    /// The security group.
    pub security_group_id: String,
    /// The subnet (optional).
    pub subnet_id: Option<String>,
    /// The availability zone (optional).
    pub availability_zone: Option<String>,
    /// The user data (base64, optional).
    pub user_data: Option<String>,
}

impl AwsLaunchSpec {
    /// The tag that marks the instance (the same of OCI).
    pub fn tag_params(&self) -> Vec<(String, String)> {
        vec![
            (
                "TagSpecification.1.ResourceType".to_string(),
                "instance".to_string(),
            ),
            (
                "TagSpecification.1.Tag.1.Key".to_string(),
                TAG_KEY.to_string(),
            ),
            (
                "TagSpecification.1.Tag.1.Value".to_string(),
                TAG_VALUE.to_string(),
            ),
        ]
    }
}

/// The instance of AWS, as the API describes it.
#[derive(Clone, Debug, Default)]
pub struct AwsInstance {
    /// The id of the instance.
    pub instance_id: String,
    /// The public IP (when the instance has one).
    pub public_ip: Option<String>,
    /// The private IP.
    pub private_ip: Option<String>,
    /// The state (`pending`, `running`, `stopped`, ...).
    pub state: String,
}

/// The client of the API of EC2.
pub struct AwsClient {
    /// The credentials.
    pub creds: AwsCredentials,
    /// The signer.
    signer: AwsSigner,
    /// The transport.
    transport: Rc<dyn HttpTransport>,
    /// The endpoint of the API when it is NOT the one of the region (the
    /// tests point it to the loopback: the shape of the request is the same).
    endpoint: Option<String>,
}

impl fmt::Debug for AwsClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AwsClient")
            .field("creds", &self.creds)
            .field("transport", &self.transport.name())
            .field("endpoint", &self.endpoint)
            .finish()
    }
}

impl AwsClient {
    /// Builds the client.
    pub fn new(creds: AwsCredentials, transport: Rc<dyn HttpTransport>) -> AwsClient {
        let signer = AwsSigner::new(creds.clone());
        AwsClient {
            creds,
            signer,
            transport,
            endpoint: None,
        }
    }

    /// Builds a client that talks to ANOTHER endpoint (the seam of the
    /// offline bank of tests).
    pub fn with_endpoint(
        creds: AwsCredentials,
        transport: Rc<dyn HttpTransport>,
        endpoint: &str,
    ) -> AwsClient {
        let signer = AwsSigner::new(creds.clone());
        AwsClient {
            creds,
            signer,
            transport,
            endpoint: Some(endpoint.to_string()),
        }
    }

    /// The host of the API (it is what the signature covers).
    pub fn host(&self) -> String {
        match &self.endpoint {
            Some(base) => host_of_endpoint(base),
            None => self.creds.host(),
        }
    }

    /// The base URL of the API.
    pub fn base(&self) -> String {
        match &self.endpoint {
            Some(base) => base.trim_end_matches('/').to_string(),
            None => self.creds.base_url(),
        }
    }

    /// The request of an action of EC2 (the query protocol).
    ///
    /// The parameters travel in the query string of a POST, exactly as the
    /// examples of the official documentation do
    /// (`https://ec2.amazonaws.com/?Action=RunInstances&ImageId=...`).
    pub fn action_request(
        &self,
        action: &str,
        params: &[(String, String)],
        parts: &UtcParts,
    ) -> HttpRequest {
        let host = self.host();
        let mut all: Vec<(String, String)> = vec![("Action".to_string(), action.to_string())];
        all.extend(params.iter().cloned());
        let query = AwsSigner::canonical_query(&all);
        let url = format!("{}/?{}", self.base(), query);
        let headers = self
            .signer
            .headers("POST", &host, "/", &all, &[], parts)
            .unwrap_or_default();
        let mut request = HttpRequest::new("POST", &url);
        for (name, value) in headers {
            request = request.header(&name, &value);
        }
        request
    }

    /// The request that launches an instance.
    pub fn run_instances_request(&self, spec: &AwsLaunchSpec, parts: &UtcParts) -> HttpRequest {
        let mut params: Vec<(String, String)> = vec![
            ("Version".to_string(), "2016-11-15".to_string()),
            ("ImageId".to_string(), spec.ami_id.clone()),
            ("InstanceType".to_string(), spec.instance_type.clone()),
            ("MinCount".to_string(), "1".to_string()),
            ("MaxCount".to_string(), "1".to_string()),
            ("KeyName".to_string(), spec.key_name.clone()),
            (
                "SecurityGroupId.1".to_string(),
                spec.security_group_id.clone(),
            ),
        ];
        if let Some(subnet) = &spec.subnet_id {
            params.push(("SubnetId".to_string(), subnet.clone()));
        }
        if let Some(zone) = &spec.availability_zone {
            params.push(("Placement.AvailabilityZone".to_string(), zone.clone()));
        }
        if let Some(user_data) = &spec.user_data {
            params.push(("UserData".to_string(), user_data.clone()));
        }
        params.extend(spec.tag_params());
        self.action_request("RunInstances", &params, parts)
    }

    /// Launches an instance.
    pub fn run_instances(&self, spec: &AwsLaunchSpec) -> Result<AwsInstance, String> {
        let parts = utc_now();
        let request = self.run_instances_request(spec, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "launch the instance")?;
        let items = xml_items(&body, "item");
        let first = items
            .first()
            .ok_or_else(|| "the API launched no instance".to_string())?;
        Ok(AwsInstance {
            instance_id: xml_value(first, "instanceId").unwrap_or_default(),
            public_ip: aws_public_ip(first),
            private_ip: xml_value(first, "privateIpAddress"),
            state: xml_value(first, "name").unwrap_or_default(),
        })
    }

    /// The request that reads an instance.
    pub fn describe_instances_request(&self, instance_id: &str, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "DescribeInstances",
            &[("InstanceId.1".to_string(), instance_id.to_string())],
            parts,
        )
    }

    /// Reads an instance (its state and its public IP).
    pub fn describe_instances(&self, instance_id: &str) -> Result<AwsInstance, String> {
        let parts = utc_now();
        let request = self.describe_instances_request(instance_id, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the instance")?;
        let items = xml_items(&body, "item");
        let first = items
            .first()
            .ok_or_else(|| format!("the instance {} does not exist", instance_id))?;
        Ok(AwsInstance {
            instance_id: xml_value(first, "instanceId").unwrap_or_default(),
            public_ip: aws_public_ip(first),
            private_ip: xml_value(first, "privateIpAddress"),
            state: xml_value(first, "name").unwrap_or_default(),
        })
    }

    /// The request that asks for the default VPC of the region.
    pub fn describe_vpcs_request(&self, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "DescribeVpcs",
            &[
                ("Filter.1.Name".to_string(), "isDefault".to_string()),
                ("Filter.1.Value.1".to_string(), "true".to_string()),
            ],
            parts,
        )
    }

    /// The id of the default VPC of the region.
    pub fn default_vpc(&self) -> Result<String, String> {
        let parts = utc_now();
        let request = self.describe_vpcs_request(&parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the VPCs")?;
        let items = xml_items(&body, "item");
        items
            .first()
            .and_then(|item| xml_value(item, "vpcId"))
            .ok_or_else(|| "the region has no default VPC".to_string())
    }

    /// The request that asks for the images of Canonical.
    pub fn describe_images_request(&self, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "DescribeImages",
            &[
                ("ImageOwner.1".to_string(), "099720109477".to_string()),
                ("Filter.1.Name".to_string(), "name".to_string()),
                (
                    "Filter.1.Value.1".to_string(),
                    "ubuntu/images/hvm-ssd/ubuntu-jammy-22.04-amd64-server-*".to_string(),
                ),
            ],
            parts,
        )
    }

    /// The AMI of Ubuntu 22.04 of Canonical (the first one that answers).
    pub fn ubuntu_ami(&self) -> Result<String, String> {
        let parts = utc_now();
        let request = self.describe_images_request(&parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the images")?;
        let items = xml_items(&body, "item");
        items
            .first()
            .and_then(|item| xml_value(item, "imageId"))
            .ok_or_else(|| "the region has no image of Ubuntu 22.04".to_string())
    }

    /// The request that creates a security group.
    pub fn create_security_group_request(
        &self,
        group_name: &str,
        description: &str,
        vpc_id: &str,
        parts: &UtcParts,
    ) -> HttpRequest {
        self.action_request(
            "CreateSecurityGroup",
            &[
                ("GroupName".to_string(), group_name.to_string()),
                ("Description".to_string(), description.to_string()),
                ("VpcId".to_string(), vpc_id.to_string()),
            ],
            parts,
        )
    }

    /// Creates a security group and returns its id.
    pub fn create_security_group(
        &self,
        group_name: &str,
        description: &str,
        vpc_id: &str,
    ) -> Result<String, String> {
        let parts = utc_now();
        let request = self.create_security_group_request(group_name, description, vpc_id, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "create the security group")?;
        xml_value(&body, "groupId")
            .ok_or_else(|| "the API did not answer the id of the security group".to_string())
    }

    /// The request that opens a port in a security group.
    pub fn authorize_ingress_request(
        &self,
        group_id: &str,
        port: u16,
        parts: &UtcParts,
    ) -> HttpRequest {
        self.action_request(
            "AuthorizeSecurityGroupIngress",
            &[
                ("GroupId".to_string(), group_id.to_string()),
                ("IpPermissions.1.IpProtocol".to_string(), "tcp".to_string()),
                ("IpPermissions.1.FromPort".to_string(), port.to_string()),
                ("IpPermissions.1.ToPort".to_string(), port.to_string()),
                (
                    "IpPermissions.1.IpRanges.1.CidrIp".to_string(),
                    "0.0.0.0/0".to_string(),
                ),
            ],
            parts,
        )
    }

    /// Opens a port in a security group.
    pub fn authorize_ingress(&self, group_id: &str, port: u16) -> Result<(), String> {
        let parts = utc_now();
        let request = self.authorize_ingress_request(group_id, port, &parts);
        let response = self.transport.send(&request)?;
        self.check(response, "open the port")?;
        Ok(())
    }

    /// The request that creates a key pair.
    pub fn create_key_pair_request(&self, key_name: &str, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "CreateKeyPair",
            &[("KeyName".to_string(), key_name.to_string())],
            parts,
        )
    }

    /// Creates a key pair and returns its private key (base64, NEVER printed).
    pub fn create_key_pair(&self, key_name: &str) -> Result<String, String> {
        let parts = utc_now();
        let request = self.create_key_pair_request(key_name, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "create the key pair")?;
        xml_value(&body, "keyMaterial")
            .ok_or_else(|| "the API did not answer the key of the key pair".to_string())
    }

    /// The request that destroys an instance.
    pub fn terminate_instances_request(&self, instance_id: &str, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "TerminateInstances",
            &[("InstanceId.1".to_string(), instance_id.to_string())],
            parts,
        )
    }

    /// Destroys an instance.
    pub fn terminate_instances(&self, instance_id: &str) -> Result<(), String> {
        let parts = utc_now();
        let request = self.terminate_instances_request(instance_id, &parts);
        let response = self.transport.send(&request)?;
        self.check(response, "destroy the instance")?;
        Ok(())
    }

    /// Checks the answer of the API and returns its body.
    fn check(&self, response: HttpResponse, what: &str) -> Result<String, String> {
        if !(200..300).contains(&response.status) {
            let message = xml_value(&response.body, "message")
                .unwrap_or_else(|| response.body.chars().take(240).collect());
            let code = xml_value(&response.body, "code").unwrap_or_else(|| "unknown".to_string());
            return Err(format!(
                "the API refused to {}: HTTP {} (code {}): {}",
                what, response.status, code, message
            ));
        }
        Ok(response.body)
    }
}

// ========================================================================= //
// The keys of SSH
// ========================================================================= //

/// The CSPRNG of the keys that this module generates.
///
/// The entropy comes from `ring` (which is already in the tree) and the
/// traits are the ones of `rand_core` (re-exported by `rsa`): no new
/// dependency enters the repository.
pub struct SystemRng {
    inner: ring::rand::SystemRandom,
}

impl SystemRng {
    /// The generator of the system.
    pub fn new() -> SystemRng {
        SystemRng {
            inner: ring::rand::SystemRandom::new(),
        }
    }

    /// Fills a buffer with the bytes of the CSPRNG of the system.
    fn fill(&self, dst: &mut [u8]) -> Result<(), RngError> {
        use ring::rand::SecureRandom;
        self.inner.fill(dst).map_err(|_| RngError)
    }
}

/// The error of the CSPRNG of this module.
///
/// MEASURED (2026-12-17): the trait of `rand_core` 0.10 demands that the
/// error implements `core::error::Error` and the error of `ring`
/// (`Unspecified`) does NOT implement it: this wrapper is the type that the
/// trait accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RngError;

impl fmt::Display for RngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the system did not produce random bytes")
    }
}

impl std::error::Error for RngError {}

impl rsa::rand_core::TryRng for SystemRng {
    type Error = RngError;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.fill(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.fill(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        self.fill(dst)
    }
}

impl rsa::rand_core::TryCryptoRng for SystemRng {}

/// A key pair of SSH: the private key (a file) and the public key.
///
/// The private key is written with mode 0600 and NEVER printed.
#[derive(Clone, Debug)]
pub struct SshKeyPair {
    /// The path of the private key.
    pub private_key_path: PathBuf,
    /// The public key, in the format of OpenSSH (`ssh-rsa AAAA...`).
    pub public_key: String,
}

/// Writes a string of the wire format of SSH (a length and the bytes).
fn ssh_string(blob: &mut Vec<u8>, data: &[u8]) {
    blob.extend_from_slice(&(data.len() as u32).to_be_bytes());
    blob.extend_from_slice(data);
}

/// Writes a multiple precision integer of the wire format of SSH.
fn ssh_mpint(blob: &mut Vec<u8>, value: &[u8]) {
    let mut bytes: &[u8] = value;
    while bytes.len() > 1 && bytes[0] == 0 {
        bytes = &bytes[1..];
    }
    if bytes.is_empty() {
        blob.extend_from_slice(&0u32.to_be_bytes());
        blob.push(0);
        return;
    }
    if bytes[0] & 0x80 != 0 {
        blob.extend_from_slice(&((bytes.len() + 1) as u32).to_be_bytes());
        blob.push(0);
        blob.extend_from_slice(bytes);
    } else {
        blob.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        blob.extend_from_slice(bytes);
    }
}

/// The public key of an RSA key in the format of OpenSSH.
///
/// MEASURED (2026-12-17): the modulus and the exponent are read from the DER
/// of PKCS#1 (the `RSAPublicKey`), NOT from the integer type of `rsa`
/// (`crypto-bigint`): that crate is NOT a dependency of the daemon and the
/// DER is the serialization that every tool of the ecosystem reads.
pub fn openssh_public_key(key: &rsa::PublicKey) -> Result<String, String> {
    use rsa::pkcs1::EncodeRsaPublicKey;
    let der = key
        .to_pkcs1_der()
        .map_err(|e| format!("the public key could not be encoded: {}", e))?;
    let (n, e) = der_public_numbers(der.as_bytes())?;
    let mut blob = Vec::new();
    ssh_string(&mut blob, b"ssh-rsa");
    ssh_mpint(&mut blob, &e);
    ssh_mpint(&mut blob, &n);
    Ok(format!("ssh-rsa {}", base64(&blob)))
}

/// The reader of a DER (the tags and the lengths, nothing else).
struct DerCursor<'a> {
    /// The bytes that are left.
    data: &'a [u8],
    /// Where the reader is.
    at: usize,
}

impl<'a> DerCursor<'a> {
    /// Reads one element (its tag and its body).
    fn read_element(&mut self) -> Result<(u8, &'a [u8]), String> {
        if self.at >= self.data.len() {
            return Err("the DER ended before the element".to_string());
        }
        let tag = self.data[self.at];
        self.at += 1;
        if self.at >= self.data.len() {
            return Err("the DER ended before the length".to_string());
        }
        let first = self.data[self.at];
        self.at += 1;
        let length = if first & 0x80 == 0 {
            first as usize
        } else {
            let count = (first & 0x7f) as usize;
            if count == 0 || count > 4 {
                return Err("the length of the DER is not supported".to_string());
            }
            if self.at + count > self.data.len() {
                return Err("the DER ended before the length".to_string());
            }
            let mut value = 0usize;
            for byte in &self.data[self.at..self.at + count] {
                value = (value << 8) | *byte as usize;
            }
            self.at += count;
            value
        };
        if self.at + length > self.data.len() {
            return Err("the DER ended before the body".to_string());
        }
        let body = &self.data[self.at..self.at + length];
        self.at += length;
        Ok((tag, body))
    }
}

/// The modulus and the exponent of a public key, read from its DER.
///
/// The DER of PKCS#1 is `SEQUENCE { INTEGER n, INTEGER e }`: the reader
/// walks the two integers (the sign byte of the DER is NOT a part of the
/// number and the writer of the SSH format drops it as well).
fn der_public_numbers(der: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut outer = DerCursor { data: der, at: 0 };
    let (tag, body) = outer.read_element()?;
    if tag != 0x30 {
        return Err("the public key is not a DER SEQUENCE".to_string());
    }
    let mut inner = DerCursor { data: body, at: 0 };
    let (tag_n, n) = inner.read_element()?;
    if tag_n != 0x02 {
        return Err("the modulus is not a DER INTEGER".to_string());
    }
    let (tag_e, e) = inner.read_element()?;
    if tag_e != 0x02 {
        return Err("the exponent is not a DER INTEGER".to_string());
    }
    Ok((n.to_vec(), e.to_vec()))
}

/// Generates a key pair of SSH (RSA-2048) and writes the private key.
///
/// The private key is a PEM of PKCS#1 (the format that OpenSSH reads) with
/// mode 0600.  The public key is returned in the format of OpenSSH: it goes
/// to the metadata of the instance (the value of `ssh_authorized_keys`).
pub fn generate_ssh_key_pair(path: &Path) -> Result<SshKeyPair, String> {
    use rsa::pkcs1::EncodeRsaPrivateKey;
    let mut rng = SystemRng::new();
    let key = rsa::PrivateKey::new(&mut rng, 2048)
        .map_err(|e| format!("the key of SSH could not be generated: {}", e))?;
    let pem = key
        .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
        .map_err(|e| format!("the key of SSH could not be encoded: {}", e))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("{} could not be created: {}", parent.display(), e))?;
    }
    std::fs::write(path, pem.as_bytes())
        .map_err(|e| format!("{} could not be written: {}", path.display(), e))?;
    set_private_mode(path)?;
    let public_key = openssh_public_key(&key.to_public_key())?;
    Ok(SshKeyPair {
        private_key_path: path.to_path_buf(),
        public_key,
    })
}

/// Sets the mode of a file to 0600 (the private keys).
pub fn set_private_mode(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)
            .map_err(|e| format!("{} could not be read: {}", path.display(), e))?
            .permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(path, permissions)
            .map_err(|e| format!("{} could not be protected: {}", path.display(), e))?;
    }
    Ok(())
}

/// The public key of a file of a public key (the `ssh-rsa AAAA...` line).
pub fn read_public_key(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{} could not be read: {}", path.display(), e))?;
    let line = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or_else(|| format!("{} has no public key", path.display()))?;
    Ok(line.to_string())
}

// ========================================================================= //
// The remote execution (the seam that the tests replace)
// ========================================================================= //

/// The result of a command on the remote host.
#[derive(Clone, Debug, Default)]
pub struct ExecResult {
    /// The exit code of the command.
    pub code: i32,
    /// The standard output.
    pub stdout: String,
    /// The standard error.
    pub stderr: String,
}

impl ExecResult {
    /// The output (the standard output and, if it is not empty, the error).
    pub fn output(&self) -> String {
        if self.stderr.trim().is_empty() {
            self.stdout.clone()
        } else {
            format!("{}\n{}", self.stdout, self.stderr)
        }
    }

    /// The first lines of the output (the reports do not carry 10 MB).
    pub fn snippet(&self, lines: usize) -> String {
        let text = self.output();
        text.lines()
            .take(lines)
            .collect::<Vec<&str>>()
            .join("\n")
            .chars()
            .take(2000)
            .collect()
    }
}

/// Runs commands on the remote host.
///
/// This is the seam that the offline tests replace: the bank of tests proves
/// the SEQUENCE of the commands without touching the network.
pub trait RemoteExec {
    /// Runs a script (the body of a `sh -s`).
    fn run_script(&self, script: &str, timeout: Duration) -> Result<ExecResult, String>;
    /// Runs one command line.
    fn run(&self, command: &str, timeout: Duration) -> Result<ExecResult, String>;
    /// The name of the backend (for the report).
    fn backend(&self) -> &'static str;
}

/// The backend of SSH that uses the `ssh` of the system.
///
/// MEASURED (2026-12-17): the daemon of the VPS is a Linux host and the
/// OpenSSH client is there (`apt` installs it in the image of Oracle and of
/// AWS).  This backend works in EVERY build of the daemon (the native one
/// needs the optional feature `ssh`).
#[derive(Clone, Debug)]
pub struct OpenSshExec {
    /// The host (the public IP of the instance).
    pub host: String,
    /// The port of SSH.
    pub port: u16,
    /// The user.
    pub user: String,
    /// The private key.
    pub key_path: PathBuf,
    /// The file of the known hosts.
    pub known_hosts: PathBuf,
}

impl OpenSshExec {
    /// The arguments of the `ssh` (the same for every command).
    fn args(&self, remote: &str) -> Vec<String> {
        vec![
            "-p".to_string(),
            self.port.to_string(),
            "-i".to_string(),
            self.key_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            "StrictHostKeyChecking=accept-new".to_string(),
            "-o".to_string(),
            format!("UserKnownHostsFile={}", self.known_hosts.display()),
            "-o".to_string(),
            "ConnectTimeout=15".to_string(),
            "-o".to_string(),
            "ServerAliveInterval=30".to_string(),
            "-o".to_string(),
            "ServerAliveCountMax=4".to_string(),
            format!("{}@{}", self.user, self.host),
            remote.to_string(),
        ]
    }

    /// Runs the `ssh` and collects the answer.
    fn spawn_ssh(
        &self,
        remote: &str,
        stdin_data: Option<&str>,
        timeout: Duration,
    ) -> Result<ExecResult, String> {
        use std::io::{Read, Write};
        use std::process::{Command, Stdio};
        let mut command = Command::new("ssh");
        command.args(self.args(remote));
        command.stdin(Stdio::piped());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| format!("the ssh client could not be started: {}", e))?;
        if let Some(data) = stdin_data {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(data.as_bytes());
                let _ = stdin.flush();
            }
        }
        drop(child.stdin.take());
        let stdout = child.stdout.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = pipe.read_to_string(&mut text);
                text
            })
        });
        let stderr = child.stderr.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = pipe.read_to_string(&mut text);
                text
            })
        });
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => return Err(format!("the ssh client failed: {}", e)),
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                return Err(format!("the command timed out after {:?}", timeout));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let stdout_text = stdout
            .map(|handle| handle.join().unwrap_or_default())
            .unwrap_or_default();
        let stderr_text = stderr
            .map(|handle| handle.join().unwrap_or_default())
            .unwrap_or_default();
        Ok(ExecResult {
            code: status.code().unwrap_or(-1),
            stdout: stdout_text,
            stderr: stderr_text,
        })
    }
}

impl RemoteExec for OpenSshExec {
    fn backend(&self) -> &'static str {
        "openssh"
    }

    fn run_script(&self, script: &str, timeout: Duration) -> Result<ExecResult, String> {
        self.spawn_ssh("sh -s", Some(script), timeout)
    }

    fn run(&self, command: &str, timeout: Duration) -> Result<ExecResult, String> {
        self.spawn_ssh(command, None, timeout)
    }
}

// ========================================================================= //
// The installer of the VPS (the script that runs on the remote host)
// ========================================================================= //

/// The script that installs MegaDaemon on the VPS.
///
/// MEASURED (2026-12-17): the one-liner of the phone
/// (`deploy/megadaemon-oneliner.sh`) downloads the bundle
/// `megadaemon-movil.tar.gz`, which is the ARM64 build: it CANNOT run on an
/// x86_64 VPS.  The release publishes the native asset of the host
/// (`megadaemon-core-linux-x86_64`) and THIS script installs that one, with
/// the same rules of the one-liner: the hash is verified BY VALUE and the
/// install is atomic.
pub fn installer_script(prefix: &str) -> String {
    format!(
        r#"#!/bin/sh
# The installer of MegaDaemon on a free VPS (Linux).
# It is generated by the provisioner (rust-core/src/vps_provision.rs): the
# repository does NOT carry a script file for it.
set -eu

PREFIX="{prefix}"
STATE="$PREFIX/state"
BIN="$PREFIX/bin/megadaemon-core"
RELEASES="https://github.com/boolforge/megadaemon/releases/latest/download"

say() {{ printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }}
die() {{ printf '[%s] ERROR: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; exit 1; }}

mkdir -p "$PREFIX" "$STATE" "$PREFIX/bin" 2>/dev/null || {{
  command -v sudo >/dev/null 2>&1 || die "the state directory could not be created (no sudo)"
  sudo mkdir -p "$PREFIX" "$STATE" "$PREFIX/bin" || die "the state directory could not be created"
}}

case "$(uname -m)" in
  x86_64) ASSET="megadaemon-core-linux-x86_64" ;;
  aarch64|arm64) ASSET="megadaemon-core-linux-arm64" ;;
  *) die "the architecture $(uname -m) has no release asset" ;;
esac

WORK="$(mktemp -d)"
say "downloading $ASSET"
curl -fsSL --retry 3 -o "$WORK/$ASSET" "$RELEASES/$ASSET" || die "the asset could not be downloaded"
curl -fsSL --retry 3 -o "$WORK/$ASSET.sha256" "$RELEASES/$ASSET.sha256" || die "the hash could not be downloaded"
EXPECTED="$(cut -d' ' -f1 < "$WORK/$ASSET.sha256")"
ACTUAL="$(sha256sum "$WORK/$ASSET" | cut -d' ' -f1)"
[ "$EXPECTED" = "$ACTUAL" ] || die "the hash of the download does not match"
say "the hash matches ($ACTUAL)"

install -m 0755 "$WORK/$ASSET" "$BIN.new" || die "the binary could not be installed"
mv -f "$BIN.new" "$BIN" || die "the binary could not be put in place"
rm -rf "$WORK"

cat > "$PREFIX/megadaemon.env" <<ENVEOF
export MEGADAEMON_PREFIX="$PREFIX"
export MEGADAEMON_STATE_DIR="$STATE"
export MEGADAEMON_BIN="$BIN"
export MEGADAEMON_LISTEN="127.0.0.1:9090"
ENVEOF

export MEGADAEMON_PREFIX="$PREFIX"
export MEGADAEMON_STATE_DIR="$STATE"
export MEGADAEMON_BIN="$BIN"
export MEGADAEMON_LISTEN="127.0.0.1:9090"

if ! pgrep -f "$BIN supervisor" >/dev/null 2>&1; then
  say "starting the supervisor"
  nohup "$BIN" supervisor >> "$STATE/supervisor.log" 2>&1 &
  echo $! > "$STATE/supervisor.pid"
fi

# The tunnel is OPTIONAL: cloudflared is downloaded when it is not there and
# the run continues without it when the download fails.
CF="$PREFIX/bin/cloudflared"
if [ ! -x "$CF" ]; then
  case "$(uname -m)" in
    x86_64) CFASSET="cloudflared-linux-amd64" ;;
    aarch64|arm64) CFASSET="cloudflared-linux-arm64" ;;
  esac
  if curl -fsSL --retry 2 -o "$CF" \
      "https://github.com/cloudflare/cloudflared/releases/latest/download/$CFASSET"; then
    chmod 0755 "$CF"
    say "cloudflared installed"
  else
    rm -f "$CF"
    say "cloudflared is NOT available: the run continues without a tunnel"
  fi
fi
if [ -x "$CF" ]; then
  nohup "$CF" tunnel --url http://127.0.0.1:9090 --no-autoupdate >> "$STATE/tunel.log" 2>&1 &
  echo $! > "$STATE/tunel.pid"
fi

i=0
while [ "$i" -lt 90 ]; do
  if curl -fsS --max-time 5 http://127.0.0.1:9090/health > "$STATE/health.json" 2>/dev/null; then
    say "the daemon answers /health"
    break
  fi
  i=$((i + 1))
  sleep 2
done
if [ ! -s "$STATE/health.json" ]; then
  say "the daemon does NOT answer /health yet"
fi
say "installation finished"
"#
    )
}

// ========================================================================= //
// The report of the run
// ========================================================================= //

/// One step of the run.
#[derive(Clone, Debug)]
pub struct StepRecord {
    /// The name of the step.
    pub name: String,
    /// Did it work?
    pub ok: bool,
    /// How long it took (milliseconds).
    pub ms: u64,
    /// The detail (never a credential).
    pub detail: String,
}

/// The result of the health check.
#[derive(Clone, Debug)]
pub struct HealthCheck {
    /// The URL that was probed.
    pub url: String,
    /// Did it answer?
    pub ok: bool,
    /// The body (truncated).
    pub body: String,
    /// How long it took (milliseconds).
    pub ms: u64,
}

/// One test of the bank of tests.
#[derive(Clone, Debug)]
pub struct TestResult {
    /// The name of the test.
    pub name: String,
    /// Did it pass?
    pub ok: bool,
    /// The exit code.
    pub code: i32,
    /// The output (truncated).
    pub output: String,
    /// How long it took (milliseconds).
    pub ms: u64,
}

/// The measured report of a run.
#[derive(Clone, Debug, Default)]
pub struct ProvisionReport {
    /// The provider.
    pub provider: String,
    /// The id of the instance.
    pub instance_id: String,
    /// The public IP of the instance.
    pub public_ip: String,
    /// The steps of the run.
    pub steps: Vec<StepRecord>,
    /// The health check.
    pub health: Option<HealthCheck>,
    /// The bank of tests.
    pub tests: Vec<TestResult>,
    /// The URL of the tunnel (when it started).
    pub tunnel_url: Option<String>,
    /// The id of the file of the report in Drive (when it was published).
    pub drive_file_id: Option<String>,
    /// Was it a dry run?
    pub dry_run: bool,
    /// The requests of the dry run.
    pub requests: Vec<String>,
}

impl ProvisionReport {
    /// The report as JSON (the state file and the report of Drive).
    pub fn to_json(&self) -> Value {
        json!({
            "provider": self.provider,
            "instance_id": self.instance_id,
            "public_ip": self.public_ip,
            "dry_run": self.dry_run,
            "steps": self.steps.iter().map(|s| json!({
                "name": s.name,
                "ok": s.ok,
                "ms": s.ms,
                "detail": s.detail,
            })).collect::<Vec<Value>>(),
            "health": self.health.as_ref().map(|h| json!({
                "url": h.url,
                "ok": h.ok,
                "ms": h.ms,
                "body": h.body,
            })),
            "tests": self.tests.iter().map(|t| json!({
                "name": t.name,
                "ok": t.ok,
                "code": t.code,
                "ms": t.ms,
                "output": t.output,
            })).collect::<Vec<Value>>(),
            "tunnel_url": self.tunnel_url,
            "drive_file_id": self.drive_file_id,
            "requests": self.requests,
        })
    }

    /// The report as Markdown (the file that goes to Drive).
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "# MegaDaemon VPS sandbox (provider: {})\n\n",
            self.provider
        ));
        out.push_str(&format!("- instance: '{}'\n", self.instance_id));
        out.push_str(&format!("- public IP: '{}'\n", self.public_ip));
        if let Some(tunnel) = &self.tunnel_url {
            out.push_str(&format!("- tunnel: {}\n", tunnel));
        }
        out.push_str(&format!("- dry run: {}\n\n", self.dry_run));
        out.push_str("## Steps\n\n");
        for step in &self.steps {
            out.push_str(&format!(
                "- {} ({}) - {} ms - {}\n",
                step.name,
                if step.ok { "ok" } else { "FAILED" },
                step.ms,
                step.detail
            ));
        }
        if let Some(health) = &self.health {
            out.push_str("\n## Health\n\n");
            out.push_str(&format!(
                "- {} - {} - {}\n",
                health.url,
                if health.ok { "ok" } else { "NO ANSWER" },
                health.body
            ));
        }
        if !self.tests.is_empty() {
            out.push_str("\n## Tests\n\n");
            for test in &self.tests {
                out.push_str(&format!(
                    "- {} - {} - code {} - {} ms\n",
                    test.name,
                    if test.ok { "PASS" } else { "FAIL" },
                    test.code,
                    test.ms
                ));
                if !test.output.is_empty() {
                    out.push_str(&format!("  {}\n", test.output.replace('\n', "\n  ")));
                }
            }
        }
        out
    }
}

/// The provider of the free tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Oracle Cloud (the Always Free tier).
    Oci,
    /// AWS (the Free plan).
    Aws,
}

impl Provider {
    /// The name of the provider.
    pub fn name(&self) -> &'static str {
        match self {
            Provider::Oci => "oci",
            Provider::Aws => "aws",
        }
    }

    /// The provider of a name.
    pub fn parse(name: &str) -> Option<Provider> {
        match name.to_lowercase().as_str() {
            "oci" | "oracle" => Some(Provider::Oci),
            "aws" | "amazon" => Some(Provider::Aws),
            _ => None,
        }
    }
}

/// The state directory of the daemon.
///
/// It is the SINGLE source of truth of the tree (`rust-core/src/state_dir.rs`):
/// this module does NOT invent a second one.
pub fn default_state_dir() -> PathBuf {
    PathBuf::from(crate::state_dir::state_dir())
}

/// The name of the image of OCI (optional: the provisioner can discover it).
pub const OCI_IMAGE_ENV: &str = "OCI_IMAGE_OCID";
/// The name of the subnet of OCI (optional: the provisioner can discover it).
pub const OCI_SUBNET_ENV: &str = "OCI_SUBNET_OCID";
/// The name of the availability domain of OCI (optional).
pub const OCI_AD_ENV: &str = "OCI_AVAILABILITY_DOMAIN";

impl AwsClient {
    /// The request that asks for the instances that carry the tag of this
    /// module (the teardown only destroys those).
    pub fn describe_instances_by_tag_request(&self, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "DescribeInstances",
            &[
                ("Filter.1.Name".to_string(), format!("tag:{}", TAG_KEY)),
                ("Filter.1.Value.1".to_string(), TAG_VALUE.to_string()),
            ],
            parts,
        )
    }

    /// The instances that carry the tag of this module.
    pub fn describe_instances_by_tag(&self) -> Result<Vec<AwsInstance>, String> {
        let parts = utc_now();
        let request = self.describe_instances_by_tag_request(&parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the tagged instances")?;
        let mut out = Vec::new();
        for item in xml_items(&body, "item") {
            out.push(AwsInstance {
                instance_id: xml_value(&item, "instanceId").unwrap_or_default(),
                public_ip: aws_public_ip(&item),
                private_ip: xml_value(&item, "privateIpAddress"),
                state: xml_value(&item, "name").unwrap_or_default(),
            });
        }
        Ok(out)
    }
}

/// What the provisioner has to do.
#[derive(Clone, Debug)]
pub struct ProvisionOptions {
    /// The provider of the free tier.
    pub provider: Provider,
    /// Print the requests WITHOUT sending them.
    pub dry_run: bool,
    /// Destroy ONLY the instance that this module created.
    pub teardown: bool,
    /// The id of the instance (the teardown needs it).
    pub instance_id: Option<String>,
    /// The user of SSH.
    pub ssh_user: String,
    /// The private key of SSH.
    pub ssh_key: PathBuf,
    /// The file of the known hosts.
    pub known_hosts: PathBuf,
    /// The prefix of the installation on the VPS.
    pub prefix: String,
    /// The file of the state (the report of the last run).
    pub state_path: Option<PathBuf>,
    /// The file of the report that goes to Drive.
    pub report_path: Option<PathBuf>,
    /// How long the wait of the instance lasts.
    pub wait_timeout: Duration,
}

impl Default for ProvisionOptions {
    fn default() -> ProvisionOptions {
        // The key of SSH and the known hosts live in the state of the daemon
        // (NOT in /tmp: a private key in /tmp is readable by every user of
        // the machine that has a sticky /tmp).
        let vps = default_state_dir().join("vps");
        ProvisionOptions {
            provider: Provider::Oci,
            dry_run: false,
            teardown: false,
            instance_id: None,
            ssh_user: env_optional(SSH_USER_ENV).unwrap_or_else(|| DEFAULT_SSH_USER.to_string()),
            ssh_key: PathBuf::from(
                env_optional(SSH_KEY_ENV)
                    .unwrap_or_else(|| vps.join("id_rsa").to_string_lossy().into_owned()),
            ),
            known_hosts: PathBuf::from(
                env_optional(SSH_KNOWN_HOSTS_ENV)
                    .unwrap_or_else(|| vps.join("known_hosts").to_string_lossy().into_owned()),
            ),
            prefix: "/opt/megadaemon".to_string(),
            state_path: None,
            report_path: None,
            wait_timeout: BOOT_TIMEOUT,
        }
    }
}

/// The provisioner: the flow that creates the instance and installs the
/// daemon on it.
pub struct Provisioner {
    options: ProvisionOptions,
    transport: Rc<dyn HttpTransport>,
    exec: Option<Rc<dyn RemoteExec>>,
}

impl Provisioner {
    /// Builds the provisioner.
    pub fn new(options: ProvisionOptions, transport: Rc<dyn HttpTransport>) -> Provisioner {
        Provisioner {
            options,
            transport,
            exec: None,
        }
    }

    /// Builds the provisioner with a remote execution that is INJECTED (the
    /// offline tests use it: the flow is proven without touching the net).
    pub fn with_exec(
        options: ProvisionOptions,
        transport: Rc<dyn HttpTransport>,
        exec: Rc<dyn RemoteExec>,
    ) -> Provisioner {
        Provisioner {
            options,
            transport,
            exec: Some(exec),
        }
    }

    /// The client of OCI (with the endpoint of the environment, when it is
    /// there).
    fn cliente_oci(&self, creds: OciCredentials, signer: OciSigner) -> OciClient {
        match env_optional(API_ENDPOINT_ENV) {
            Some(base) => OciClient::with_endpoint(creds, signer, self.transport.clone(), &base),
            None => OciClient::new(creds, signer, self.transport.clone()),
        }
    }

    /// The client of AWS (with the endpoint of the environment, when it is
    /// there).
    fn cliente_aws(&self, creds: AwsCredentials) -> AwsClient {
        match env_optional(API_ENDPOINT_ENV) {
            Some(base) => AwsClient::with_endpoint(creds, self.transport.clone(), &base),
            None => AwsClient::new(creds, self.transport.clone()),
        }
    }

    /// The remote execution of the run (the injected one, or the backend of
    /// SSH that talks to the instance that was just created).
    ///
    /// MEASURED (2026-12-17): the backend is ALWAYS the client of OpenSSH:
    /// it is in EVERY image of Linux (the one of Oracle and the one of
    /// Canonical) and it does NOT need the optional feature `ssh` of the
    /// daemon (that feature is the SERVER of the daemon, not its client).
    pub fn exec_for(&self, ip: &str) -> Rc<dyn RemoteExec> {
        if let Some(exec) = &self.exec {
            return exec.clone();
        }
        Rc::new(OpenSshExec {
            host: ip.to_string(),
            port: SSH_PORT,
            user: self.options.ssh_user.clone(),
            key_path: self.options.ssh_key.clone(),
            known_hosts: self.options.known_hosts.clone(),
        })
    }

    /// Runs the flow and returns the measured report.
    pub fn run(&self) -> Result<ProvisionReport, String> {
        let mut report = ProvisionReport {
            provider: self.options.provider.name().to_string(),
            dry_run: self.options.dry_run,
            ..Default::default()
        };
        match self.options.provider {
            Provider::Oci => self.provision_oci(&mut report)?,
            Provider::Aws => self.provision_aws(&mut report)?,
        }
        Ok(report)
    }

    /// Records a step of the run.
    fn record(
        &self,
        report: &mut ProvisionReport,
        name: &str,
        start: Instant,
        ok: bool,
        detail: String,
    ) {
        report.steps.push(StepRecord {
            name: name.to_string(),
            ok,
            ms: start.elapsed().as_millis() as u64,
            detail,
        });
    }

    /// The key pair of SSH (generated when it is not there).
    fn ssh_key_pair(&self) -> Result<SshKeyPair, String> {
        let public_path = PathBuf::from(format!("{}.pub", self.options.ssh_key.display()));
        if self.options.ssh_key.exists() {
            if public_path.exists() {
                return Ok(SshKeyPair {
                    private_key_path: self.options.ssh_key.clone(),
                    public_key: read_public_key(&public_path)?,
                });
            }
            return Err(format!(
                "the public key {} is missing: the private key {} is not enough to launch the instance",
                public_path.display(),
                self.options.ssh_key.display()
            ));
        }
        let pair = generate_ssh_key_pair(&self.options.ssh_key)?;
        let _ = std::fs::write(&public_path, format!("{}\n", pair.public_key));
        Ok(pair)
    }

    /// The flow of OCI.
    fn provision_oci(&self, report: &mut ProvisionReport) -> Result<(), String> {
        let start = Instant::now();
        let creds = OciCredentials::from_env()?;
        let signer = OciSigner::from_pem_file(&creds.private_key_path, &creds.key_id())?;
        let client = self.cliente_oci(creds.clone(), signer);
        self.record(
            report,
            "credentials of OCI",
            start,
            true,
            format!(
                "tenancy {}, user {}, region {}, key {}",
                creds.tenancy_ocid,
                creds.user_ocid,
                creds.region,
                creds.private_key_path.display()
            ),
        );

        let pair = self.ssh_key_pair()?;
        let mut spec = LaunchSpec {
            ssh_public_key: pair.public_key.clone(),
            availability_domain: env_optional(OCI_AD_ENV),
            ..Default::default()
        };
        spec.image_id = env_optional(OCI_IMAGE_ENV);
        spec.subnet_id = env_optional(OCI_SUBNET_ENV);

        // The DRY RUN: the exact requests are printed and NOTHING is sent.
        if self.options.dry_run {
            let dry_start = Instant::now();
            report.requests = self.oci_dry_run(&client, &spec);
            self.record(
                report,
                "the requests of OCI (dry run)",
                dry_start,
                true,
                format!("{} requests, NOTHING was sent", report.requests.len()),
            );
            return Ok(());
        }

        // The image: the one of the environment or the one of Canonical.
        let image_start = Instant::now();
        if spec.image_id.is_none() {
            let images = client.list_images()?;
            spec.image_id = images
                .iter()
                .find(|image| {
                    image
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .map(|name| name.starts_with("Canonical Ubuntu"))
                        .unwrap_or(false)
                })
                .and_then(|image| image.get("id").and_then(|v| v.as_str()).map(String::from));
        }
        self.record(
            report,
            "image of OCI",
            image_start,
            spec.image_id.is_some(),
            format!("{:?}", spec.image_id),
        );

        // The network: the VCN, the public subnet and its security list.
        let net_start = Instant::now();
        let mut security_list = String::new();
        if spec.subnet_id.is_none() {
            let vcns = client.list_vcns()?;
            let vcn = vcns
                .iter()
                .find(|v| {
                    v.get("isDefault")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                })
                .or_else(|| vcns.first())
                .and_then(|v| v.get("id").and_then(|v| v.as_str()).map(String::from))
                .ok_or_else(|| "the compartment has no VCN".to_string())?;
            let subnets = client.list_subnets(&vcn)?;
            let subnet = subnets
                .iter()
                .find(|s| {
                    s.get("publicAccess")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                })
                .or_else(|| subnets.first())
                .and_then(|s| s.get("id").and_then(|v| v.as_str()).map(String::from))
                .ok_or_else(|| "the VCN has no subnet".to_string())?;
            spec.subnet_id = Some(subnet.clone());
            let lists = client.list_security_lists(&vcn)?;
            security_list = lists
                .first()
                .and_then(|l| l.get("id").and_then(|v| v.as_str()).map(String::from))
                .unwrap_or_default();
        }
        self.record(
            report,
            "network of OCI",
            net_start,
            spec.subnet_id.is_some(),
            format!(
                "subnet {:?}, security list {}",
                spec.subnet_id, security_list
            ),
        );

        // The IDEMPOTENCY: an instance that carries the tag of this module
        // and that is NOT terminated is REUSED (a second run does NOT
        // create a second instance).
        let reuse_start = Instant::now();
        let existing = client
            .list_instances()?
            .into_iter()
            .find(|instance| oci_is_mine(instance) && oci_is_alive(instance));
        let instance_id = match existing {
            Some(instance) => {
                let id = instance
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                self.record(
                    report,
                    "reuse of OCI",
                    reuse_start,
                    true,
                    format!("the instance {} already exists: it is REUSED", id),
                );
                id
            }
            None => {
                let launch_start = Instant::now();
                let answer = client.launch(&spec)?;
                let id = answer
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .ok_or_else(|| "the API did not answer the id of the instance".to_string())?;
                self.record(
                    report,
                    "launch of OCI",
                    launch_start,
                    true,
                    format!("instance {}", id),
                );
                id
            }
        };
        report.instance_id = instance_id.clone();

        // The wait and the public IP.
        let wait_start = Instant::now();
        let ip = self.wait_for_oci(&client, &instance_id)?;
        report.public_ip = ip.clone();
        self.record(
            report,
            "boot of OCI",
            wait_start,
            true,
            format!("public IP {}", ip),
        );

        // The ports.
        let ports_start = Instant::now();
        if security_list.is_empty() {
            self.record(
                report,
                "ports of OCI",
                ports_start,
                false,
                "the VCN has no security list".to_string(),
            );
        } else {
            let mut opened = Vec::new();
            let mut failure = None;
            for port in PORTS {
                match client.add_rule(&security_list, *port) {
                    Ok(_) => opened.push(port.to_string()),
                    Err(e) => {
                        // A rule that ALREADY exists is NOT a failure: the
                        // run is idempotent.
                        if is_duplicate(&e) {
                            opened.push(format!("{} (it was already open)", port));
                        } else {
                            failure = Some(e);
                            break;
                        }
                    }
                }
            }
            self.record(
                report,
                "ports of OCI",
                ports_start,
                failure.is_none(),
                match failure {
                    Some(e) => format!("opened {:?}, then: {}", opened, e),
                    None => format!("opened {:?}", opened),
                },
            );
        }

        // The installation, the health check and the bank of tests.
        self.post_install(report, &ip)?;
        Ok(())
    }

    /// The requests of the dry run of OCI (NOTHING is sent).
    ///
    /// The ids that need a discovery are marked with [PLACEHOLDER_ID]: the
    /// request is EXACT (the method, the URL, the headers, the body) and the
    /// value is the one that the discovery of the lines above answers.
    fn oci_dry_run(&self, client: &OciClient, spec: &LaunchSpec) -> Vec<String> {
        let date = rfc1123(&utc_now());
        let mut out = Vec::new();
        if spec.image_id.is_none() {
            out.push(client.list_images_request(&date).describe());
        }
        if spec.subnet_id.is_none() {
            out.push(client.list_vcns_request(&date).describe());
            out.push(
                client
                    .list_subnets_request(PLACEHOLDER_ID, &date)
                    .describe(),
            );
            out.push(
                client
                    .list_security_lists_request(PLACEHOLDER_ID, &date)
                    .describe(),
            );
        }
        let mut shown = spec.clone();
        if shown.image_id.is_none() {
            shown.image_id = Some(PLACEHOLDER_ID.to_string());
        }
        if shown.subnet_id.is_none() {
            shown.subnet_id = Some(PLACEHOLDER_ID.to_string());
        }
        out.push(client.launch_request(&shown, &date).describe());
        for port in PORTS {
            out.push(
                client
                    .add_rule_request(PLACEHOLDER_ID, *port, &date)
                    .describe(),
            );
        }
        out
    }

    /// Waits for the instance of OCI and returns its public IP.
    fn wait_for_oci(&self, client: &OciClient, instance_id: &str) -> Result<String, String> {
        let deadline = Instant::now() + self.options.wait_timeout;
        loop {
            let instance = client.get_instance(instance_id)?;
            let state = instance
                .get("lifecycleState")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if state == "RUNNING" {
                let ip = instance
                    .get("publicIp")
                    .and_then(|v| v.as_str())
                    .or_else(|| instance.get("publicIpV4").and_then(|v| v.as_str()))
                    .map(String::from)
                    .unwrap_or_default();
                if ip.is_empty() {
                    return Err("the instance runs but it has no public IP".to_string());
                }
                return Ok(ip);
            }
            if state == "TERMINATED" || state == "TERMINATING" {
                return Err(format!("the instance ended in the state {}", state));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "the instance did not run in {:?} (the last state was {})",
                    self.options.wait_timeout, state
                ));
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    }

    /// The flow of AWS.
    fn provision_aws(&self, report: &mut ProvisionReport) -> Result<(), String> {
        let start = Instant::now();
        let creds = AwsCredentials::from_env()?;
        let client = self.cliente_aws(creds.clone());
        self.record(
            report,
            "credentials of AWS",
            start,
            true,
            format!(
                "access key sha16 {}, region {}, instance type {}",
                sha16(creds.access_key_id.as_bytes()),
                creds.region,
                creds.instance_type
            ),
        );

        // The DRY RUN: the exact requests are printed and NOTHING is sent.
        if self.options.dry_run {
            let dry_start = Instant::now();
            report.requests = self.aws_dry_run(&client, &creds);
            self.record(
                report,
                "the requests of AWS (dry run)",
                dry_start,
                true,
                format!("{} requests, NOTHING was sent", report.requests.len()),
            );
            return Ok(());
        }

        let ami_start = Instant::now();
        let ami_id = match creds.ami_id.clone() {
            Some(ami) => ami,
            None => client.ubuntu_ami()?,
        };
        self.record(
            report,
            "image of AWS",
            ami_start,
            true,
            format!("AMI {}", ami_id),
        );

        let net_start = Instant::now();
        let vpc_id = client.default_vpc()?;
        let group_id = match client.create_security_group(
            AWS_SECURITY_GROUP,
            "MegaDaemon VPS sandbox (the ports of the daemon)",
            &vpc_id,
        ) {
            Ok(group) => group,
            Err(e) => {
                // The group of a previous run exists: it is REUSED (the
                // teardown never destroys a group that it did not create).
                if e.contains("InvalidGroup.Duplicate") {
                    client.describe_security_group_by_name(AWS_SECURITY_GROUP)?
                } else {
                    return Err(e);
                }
            }
        };
        self.record(
            report,
            "network of AWS",
            net_start,
            true,
            format!("VPC {}, security group {}", vpc_id, group_id),
        );

        // The key pair: the private key of AWS is written with mode 0600 and
        // NEVER printed.
        let key_start = Instant::now();
        let key_name = AWS_KEY_PAIR.to_string();
        let key_name_for_instance = if client.describe_key_pair(&key_name).is_ok() {
            if !self.options.ssh_key.exists() {
                return Err(format!(
                    "the key pair {} already exists in AWS but its private key is not in {}: the private key of a key pair of AWS is shown ONCE, at its creation",
                    key_name,
                    self.options.ssh_key.display()
                ));
            }
            key_name.clone()
        } else {
            let material = client.create_key_pair(&key_name)?;
            let decoded = base64ct::Base64::decode_vec(material.trim())
                .map_err(|e| format!("the key of AWS is not base64: {}", e))?;
            if let Some(parent) = self.options.ssh_key.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&self.options.ssh_key, &decoded).map_err(|e| {
                format!(
                    "{} could not be written: {}",
                    self.options.ssh_key.display(),
                    e
                )
            })?;
            set_private_mode(&self.options.ssh_key)?;
            key_name.clone()
        };
        self.record(
            report,
            "key pair of AWS",
            key_start,
            true,
            format!(
                "key pair {} (the private key is never printed)",
                key_name_for_instance
            ),
        );

        // The launch.
        let spec = AwsLaunchSpec {
            ami_id: ami_id.clone(),
            instance_type: creds.instance_type.clone(),
            key_name: key_name_for_instance.clone(),
            security_group_id: group_id.clone(),
            subnet_id: None,
            availability_zone: None,
            user_data: None,
        };

        // The IDEMPOTENCY: an instance that carries the tag of this module
        // and that is NOT terminated is REUSED.
        let reuse_start = Instant::now();
        let existing = client
            .describe_instances_by_tag()?
            .into_iter()
            .find(|instance| instance.state != "terminated" && instance.state != "shutting-down");
        let instance = match existing {
            Some(instance) => {
                self.record(
                    report,
                    "reuse of AWS",
                    reuse_start,
                    true,
                    format!(
                        "the instance {} already exists: it is REUSED",
                        instance.instance_id
                    ),
                );
                instance
            }
            None => {
                let launch_start = Instant::now();
                let instance = client.run_instances(&spec)?;
                self.record(
                    report,
                    "launch of AWS",
                    launch_start,
                    true,
                    format!("instance {}", instance.instance_id),
                );
                instance
            }
        };
        report.instance_id = instance.instance_id.clone();

        // The wait and the public IP.
        let wait_start = Instant::now();
        let ip = self.wait_for_aws(&client, &instance.instance_id)?;
        report.public_ip = ip.clone();
        self.record(
            report,
            "boot of AWS",
            wait_start,
            true,
            format!("public IP {}", ip),
        );

        // The ports.
        let ports_start = Instant::now();
        let mut opened = Vec::new();
        let mut failure = None;
        for port in PORTS {
            match client.authorize_ingress(&group_id, *port) {
                Ok(_) => opened.push(port.to_string()),
                Err(e) => {
                    // A rule that ALREADY exists is NOT a failure: the run
                    // is idempotent.
                    if is_duplicate(&e) {
                        opened.push(format!("{} (it was already open)", port));
                    } else {
                        failure = Some(e);
                        break;
                    }
                }
            }
        }
        self.record(
            report,
            "ports of AWS",
            ports_start,
            failure.is_none(),
            match failure {
                Some(e) => format!("opened {:?}, then: {}", opened, e),
                None => format!("opened {:?}", opened),
            },
        );

        // The installation, the health check and the bank of tests.
        self.post_install(report, &ip)?;
        Ok(())
    }

    /// The requests of the dry run of AWS (NOTHING is sent).
    fn aws_dry_run(&self, client: &AwsClient, creds: &AwsCredentials) -> Vec<String> {
        let parts = utc_now();
        let mut out = Vec::new();
        if creds.ami_id.is_none() {
            out.push(client.describe_images_request(&parts).describe());
        }
        out.push(client.describe_vpcs_request(&parts).describe());
        out.push(
            client
                .create_security_group_request(
                    AWS_SECURITY_GROUP,
                    "MegaDaemon VPS sandbox (the ports of the daemon)",
                    PLACEHOLDER_ID,
                    &parts,
                )
                .describe(),
        );
        out.push(
            client
                .create_key_pair_request(AWS_KEY_PAIR, &parts)
                .describe(),
        );
        let spec = AwsLaunchSpec {
            ami_id: creds
                .ami_id
                .clone()
                .unwrap_or_else(|| PLACEHOLDER_ID.to_string()),
            instance_type: creds.instance_type.clone(),
            key_name: AWS_KEY_PAIR.to_string(),
            security_group_id: PLACEHOLDER_ID.to_string(),
            subnet_id: None,
            availability_zone: None,
            user_data: None,
        };
        out.push(client.run_instances_request(&spec, &parts).describe());
        for port in PORTS {
            out.push(
                client
                    .authorize_ingress_request(PLACEHOLDER_ID, *port, &parts)
                    .describe(),
            );
        }
        out
    }

    /// Waits for the instance of AWS and returns its public IP.
    fn wait_for_aws(&self, client: &AwsClient, instance_id: &str) -> Result<String, String> {
        let deadline = Instant::now() + self.options.wait_timeout;
        loop {
            let instance = client.describe_instances(instance_id)?;
            if instance.state == "running" {
                let ip = instance.public_ip.clone().unwrap_or_default();
                if ip.is_empty() {
                    return Err("the instance runs but it has no public IP".to_string());
                }
                return Ok(ip);
            }
            if instance.state == "terminated" || instance.state == "shutting-down" {
                return Err(format!(
                    "the instance ended in the state {}",
                    instance.state
                ));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "the instance did not run in {:?} (the last state was {})",
                    self.options.wait_timeout, instance.state
                ));
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    }

    /// The installation, the health check, the bank of tests and the tunnel.
    fn post_install(&self, report: &mut ProvisionReport, ip: &str) -> Result<(), String> {
        let exec = self.exec_for(ip);
        let binary = format!("{}/bin/megadaemon-core", self.options.prefix);

        // 1) The installation.
        let start = Instant::now();
        let script = installer_script(&self.options.prefix);
        let install = exec.run_script(&script, Duration::from_secs(900));
        match install {
            Ok(result) => self.record(
                report,
                "installation",
                start,
                result.code == 0,
                format!("code {}: {}", result.code, result.snippet(6)),
            ),
            Err(e) => self.record(report, "installation", start, false, e),
        }

        // 2) The health check.
        let start = Instant::now();
        let health = exec.run(
            "curl -fsS --max-time 10 http://127.0.0.1:9090/health",
            Duration::from_secs(30),
        );
        match health {
            Ok(result) => {
                let ok = result.code == 0 && result.stdout.contains("ok");
                report.health = Some(HealthCheck {
                    url: "http://127.0.0.1:9090/health".to_string(),
                    ok,
                    body: result.snippet(4),
                    ms: start.elapsed().as_millis() as u64,
                });
                self.record(report, "health check", start, ok, result.snippet(4));
            }
            Err(e) => {
                report.health = Some(HealthCheck {
                    url: "http://127.0.0.1:9090/health".to_string(),
                    ok: false,
                    body: e.clone(),
                    ms: start.elapsed().as_millis() as u64,
                });
                self.record(report, "health check", start, false, e);
            }
        }

        // 3) The bank of tests of the daemon.
        let bank: Vec<(&str, String)> = vec![
            ("self-test", format!("{} self-test", binary)),
            ("doctor", format!("{} doctor", binary)),
            (
                "probe of the health route",
                format!("{} probe http://127.0.0.1:9090/health", binary),
            ),
        ];
        for (name, command) in bank {
            let start = Instant::now();
            match exec.run(&command, Duration::from_secs(120)) {
                Ok(result) => {
                    let ok = result.code == 0;
                    report.tests.push(TestResult {
                        name: name.to_string(),
                        ok,
                        code: result.code,
                        output: result.snippet(12),
                        ms: start.elapsed().as_millis() as u64,
                    });
                }
                Err(e) => report.tests.push(TestResult {
                    name: name.to_string(),
                    ok: false,
                    code: -1,
                    output: e,
                    ms: start.elapsed().as_millis() as u64,
                }),
            }
        }

        // 4) The URL of the tunnel (when cloudflared started).
        let start = Instant::now();
        let log = format!("{}/state/tunel.log", self.options.prefix);
        let command = format!(
            "grep -o 'https://[a-z0-9-]*\\.trycloudflare\\.com' {} 2>/dev/null | head -1",
            log
        );
        if let Ok(result) = exec.run(&command, Duration::from_secs(30)) {
            let url = result.stdout.trim().to_string();
            if !url.is_empty() {
                report.tunnel_url = Some(url);
            }
        }
        self.record(
            report,
            "tunnel",
            start,
            report.tunnel_url.is_some(),
            report
                .tunnel_url
                .clone()
                .unwrap_or_else(|| "no tunnel (cloudflared is optional)".to_string()),
        );
        Ok(())
    }

    /// Destroys ONLY the instance that this module created.
    ///
    /// The instance is destroyed ONLY when its id AND its tag match: an
    /// instance that this module did not create is NEVER destroyed (the tag
    /// is what proves it).
    pub fn teardown(&self, report: &mut ProvisionReport) -> Result<(), String> {
        let instance_id = self.options.instance_id.clone().ok_or_else(|| {
            "the teardown needs the id of the instance (--instance-id)".to_string()
        })?;
        match self.options.provider {
            Provider::Oci => {
                let creds = OciCredentials::from_env()?;
                let signer = OciSigner::from_pem_file(&creds.private_key_path, &creds.key_id())?;
                let client = self.cliente_oci(creds, signer);
                if self.options.dry_run {
                    let date = rfc1123(&utc_now());
                    report
                        .requests
                        .push(client.list_instances_request(&date).describe());
                    report
                        .requests
                        .push(client.terminate_request(&instance_id, &date).describe());
                    self.record(
                        report,
                        "teardown of OCI (dry run)",
                        Instant::now(),
                        true,
                        "NOTHING was sent".to_string(),
                    );
                    return Ok(());
                }
                let instances = client.list_instances()?;
                let mine = instances
                    .iter()
                    .find(|instance| {
                        instance.get("id").and_then(|v| v.as_str()) == Some(instance_id.as_str())
                    })
                    .ok_or_else(|| {
                        format!(
                            "the instance {} does not exist in the compartment",
                            instance_id
                        )
                    })?;
                if !oci_is_mine(mine) {
                    return Err(format!(
                        "the instance {} does NOT carry the tag {}={}: the teardown refuses to destroy it",
                        instance_id, TAG_KEY, TAG_VALUE
                    ));
                }
                let start = Instant::now();
                client.terminate(&instance_id)?;
                report.instance_id = instance_id.clone();
                self.record(
                    report,
                    "teardown of OCI",
                    start,
                    true,
                    format!("the instance {} was destroyed", instance_id),
                );
                Ok(())
            }
            Provider::Aws => {
                let creds = AwsCredentials::from_env()?;
                let client = self.cliente_aws(creds);
                if self.options.dry_run {
                    let parts = utc_now();
                    report
                        .requests
                        .push(client.describe_instances_by_tag_request(&parts).describe());
                    report.requests.push(
                        client
                            .terminate_instances_request(&instance_id, &parts)
                            .describe(),
                    );
                    self.record(
                        report,
                        "teardown of AWS (dry run)",
                        Instant::now(),
                        true,
                        "NOTHING was sent".to_string(),
                    );
                    return Ok(());
                }
                let instances = client.describe_instances_by_tag()?;
                let mine = instances
                    .iter()
                    .find(|instance| instance.instance_id == instance_id);
                if mine.is_none() {
                    return Err(format!(
                        "the instance {} does NOT carry the tag {}={}: the teardown refuses to destroy it",
                        instance_id, TAG_KEY, TAG_VALUE
                    ));
                }
                let start = Instant::now();
                client.terminate_instances(&instance_id)?;
                report.instance_id = instance_id.clone();
                self.record(
                    report,
                    "teardown of AWS",
                    start,
                    true,
                    format!("the instance {} was destroyed", instance_id),
                );
                Ok(())
            }
        }
    }
}

impl AwsClient {
    /// The request that asks for a security group by its name.
    pub fn describe_security_groups_request(
        &self,
        group_name: &str,
        parts: &UtcParts,
    ) -> HttpRequest {
        self.action_request(
            "DescribeSecurityGroups",
            &[
                ("Filter.1.Name".to_string(), "group-name".to_string()),
                ("Filter.1.Value.1".to_string(), group_name.to_string()),
            ],
            parts,
        )
    }

    /// The id of the security group of this name (the one of a previous run
    /// is REUSED: the teardown never destroys a group that it did not
    /// create).
    pub fn describe_security_group_by_name(&self, group_name: &str) -> Result<String, String> {
        let parts = utc_now();
        let request = self.describe_security_groups_request(group_name, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the security groups")?;
        let items = xml_items(&body, "item");
        items
            .first()
            .and_then(|item| xml_value(item, "groupId"))
            .ok_or_else(|| format!("there is no security group named {}", group_name))
    }

    /// The request that asks for a key pair.
    pub fn describe_key_pairs_request(&self, key_name: &str, parts: &UtcParts) -> HttpRequest {
        self.action_request(
            "DescribeKeyPairs",
            &[
                ("KeyName".to_string(), key_name.to_string()),
                ("Filter.1.Name".to_string(), "key-name".to_string()),
                ("Filter.1.Value.1".to_string(), key_name.to_string()),
            ],
            parts,
        )
    }

    /// The fingerprint of the key pair (it fails when it does not exist).
    pub fn describe_key_pair(&self, key_name: &str) -> Result<String, String> {
        let parts = utc_now();
        let request = self.describe_key_pairs_request(key_name, &parts);
        let response = self.transport.send(&request)?;
        let body = self.check(response, "read the key pairs")?;
        let items = xml_items(&body, "item");
        items
            .first()
            .and_then(|item| xml_value(item, "keyFingerprint"))
            .ok_or_else(|| format!("there is no key pair named {}", key_name))
    }
}

/// Is this instance of OCI one of THIS module (it carries the tag)?
fn oci_is_mine(instance: &Value) -> bool {
    instance
        .get("freeformTags")
        .and_then(|v| v.get(TAG_KEY))
        .and_then(|v| v.as_str())
        == Some(TAG_VALUE)
}

/// Is this instance of OCI alive (it can be reused)?
fn oci_is_alive(instance: &Value) -> bool {
    !matches!(
        instance.get("lifecycleState").and_then(|v| v.as_str()),
        Some("TERMINATED") | Some("TERMINATING")
    )
}

/// Is this refusal the one of a rule that ALREADY exists?
///
/// The run is idempotent: a port that is already open is NOT a failure.
fn is_duplicate(error: &str) -> bool {
    error.contains("AlreadyExists") || error.contains("Duplicate")
}

// ========================================================================= //
// The command line
// ========================================================================= //

/// The help of the command line.
pub const HELP: &str = r#"megadaemon-core vps - the provisioner of a free VPS (Oracle Cloud / AWS)

  megadaemon-core vps plan      --provider oracle|aws   the requests, NOTHING is sent
  megadaemon-core vps provision --provider oracle|aws   the instance, the ports, the install, the tests
  megadaemon-core vps teardown --provider oracle|aws --instance-id ID   destroys ONLY what it created
  megadaemon-core vps doctor                           which credentials are there

  --provider oracle|aws   the free tier (default: oracle)
  --dry-run               the requests are printed, not sent
  --teardown              destroys ONLY the instance that carries the tag of the module
  --instance-id ID        the instance of the teardown
  --ssh-key PATH          the private key of SSH (it is generated when it is missing)
  --ssh-user NAME         the user of SSH (default: ubuntu)
  --known-hosts PATH      the file of the known hosts
  --prefix PATH           the prefix of the installation on the VPS (default: /opt/megadaemon)
  --state PATH            the file of the state (the report of the last run)
  --report PATH           the file of the report that goes to Drive
  --timeout SECONDS       how long the wait of the instance lasts

  The credentials come from the ENVIRONMENT ONLY:
    OCI: OCI_TENANCY_OCID OCI_USER_OCID OCI_API_KEY_FINGERPRINT OCI_PRIVATE_KEY_FILE OCI_COMPARTMENT_OCID
         (optional: OCI_REGION OCI_IMAGE_OCID OCI_SUBNET_OCID OCI_AVAILABILITY_DOMAIN)
    AWS: AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_DEFAULT_REGION
         (optional: AWS_AMI_ID AWS_INSTANCE_TYPE)
    Drive: MEGADAEMON_GDRIVE_CREDENTIAL (the credential of Drive, for the report)
"#;

/// The command line of the provisioner.
///
/// The uploader of Drive is INJECTED: the module does not depend on the
/// client of Drive of the tree (so it can be proven offline) and the caller
/// passes the one of the tree.
pub fn run_cli(args: &[String], uploader: &dyn Fn(&Path, &str) -> Result<String, String>) -> i32 {
    let mut options = ProvisionOptions::default();
    let mut doctor_only = false;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].clone();
        let take = |index: &mut usize| -> Option<String> {
            *index += 1;
            args.get(*index).cloned()
        };
        match arg.as_str() {
            "plan" => {
                options.dry_run = true;
            }
            "provision" => {}
            "teardown" => {
                options.teardown = true;
            }
            "doctor" => doctor_only = true,
            "--provider" => {
                let value = take(&mut index).unwrap_or_default();
                match Provider::parse(&value) {
                    Some(provider) => options.provider = provider,
                    None => {
                        eprintln!(
                            "vps: the provider must be oracle or aws (received {})",
                            value
                        );
                        return 2;
                    }
                }
            }
            "--dry-run" => options.dry_run = true,
            "--teardown" => options.teardown = true,
            "--instance-id" => options.instance_id = take(&mut index),
            "--ssh-key" => {
                if let Some(value) = take(&mut index) {
                    options.ssh_key = PathBuf::from(value);
                }
            }
            "--ssh-user" => {
                if let Some(value) = take(&mut index) {
                    options.ssh_user = value;
                }
            }
            "--known-hosts" => {
                if let Some(value) = take(&mut index) {
                    options.known_hosts = PathBuf::from(value);
                }
            }
            "--prefix" => {
                if let Some(value) = take(&mut index) {
                    options.prefix = value;
                }
            }
            "--state" => options.state_path = take(&mut index).map(PathBuf::from),
            "--report" => options.report_path = take(&mut index).map(PathBuf::from),
            "--timeout" => {
                if let Some(value) = take(&mut index) {
                    if let Ok(seconds) = value.parse::<u64>() {
                        options.wait_timeout = Duration::from_secs(seconds);
                    }
                }
            }
            "-h" | "--help" | "help" => {
                println!("{}", HELP);
                return 0;
            }
            other => {
                eprintln!("vps: unknown option ({})", other);
                println!("{}", HELP);
                return 2;
            }
        }
        index += 1;
    }

    if doctor_only {
        return doctor();
    }

    let transport: Rc<dyn HttpTransport> = Rc::new(UreqTransport::default());
    let provisioner = Provisioner::new(options.clone(), transport);
    let mut report = ProvisionReport {
        provider: options.provider.name().to_string(),
        dry_run: options.dry_run,
        ..Default::default()
    };
    let outcome: Result<(), String> = if options.teardown {
        provisioner.teardown(&mut report)
    } else {
        match provisioner.run() {
            Ok(finished) => {
                report = finished;
                Ok(())
            }
            Err(error) => Err(error),
        }
    };

    let report = match outcome {
        Ok(()) => report,
        Err(error) => {
            eprintln!("vps: {}", error);
            return 1;
        }
    };

    // The report, on the screen.
    print_report(&report);
    if !report.requests.is_empty() {
        println!("\n--- the requests (dry run: NOTHING was sent) ---");
        for request in &report.requests {
            println!("{}", request);
        }
    }

    // The state file (the report of the last run, NEVER a credential).
    let state_path = options.state_path.clone().unwrap_or_else(|| {
        default_state_dir()
            .join("vps")
            .join(format!("{}.json", report.provider))
    });
    if let Some(parent) = state_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let state = serde_json::to_string_pretty(&report.to_json()).unwrap_or_default();
    if let Err(e) = std::fs::write(&state_path, state.as_bytes()) {
        eprintln!("vps: the state file could not be written: {}", e);
    } else {
        println!("\nstate: {}", state_path.display());
    }

    // The report of Drive (the uploader is the one of the tree).
    let report_path = options.report_path.clone().unwrap_or_else(|| {
        default_state_dir()
            .join("vps")
            .join(format!("{}-report.md", report.provider))
    });
    if let Some(parent) = report_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(&report_path, report.to_markdown().as_bytes()) {
        eprintln!("vps: the report file could not be written: {}", e);
    } else {
        println!("report: {}", report_path.display());
        match uploader(&report_path, &format!("vps-{}.md", report.provider)) {
            Ok(file_id) => println!("drive: the report was published (file {})", file_id),
            Err(e) => eprintln!("drive: the report was NOT published: {}", e),
        }
    }
    0
}

/// Prints the report of the run.
fn print_report(report: &ProvisionReport) {
    println!(
        "=== MegaDaemon VPS sandbox (provider: {}) ===",
        report.provider
    );
    if !report.instance_id.is_empty() {
        println!("instance: {}", report.instance_id);
    }
    if !report.public_ip.is_empty() {
        println!("public IP: {}", report.public_ip);
    }
    if let Some(tunnel) = &report.tunnel_url {
        println!("tunnel: {}", tunnel);
    }
    for step in &report.steps {
        println!(
            "- {:<28} {:<6} {:>6} ms  {}",
            step.name,
            if step.ok { "ok" } else { "FAILED" },
            step.ms,
            step.detail
        );
    }
    if let Some(health) = &report.health {
        println!(
            "- {:<28} {:<6} {:>6} ms  {}",
            "health check",
            if health.ok { "ok" } else { "FAILED" },
            health.ms,
            health.body.lines().next().unwrap_or("")
        );
    }
    for test in &report.tests {
        println!(
            "- {:<28} {:<6} {:>6} ms  code {}",
            test.name,
            if test.ok { "PASS" } else { "FAIL" },
            test.ms,
            test.code
        );
    }
}

/// Prints which credentials are there (the values are NEVER printed).
fn doctor() -> i32 {
    let mut missing = 0;
    for (provider, names) in [
        (
            "oci",
            vec![
                OCI_TENANCY_ENV,
                OCI_USER_ENV,
                OCI_FINGERPRINT_ENV,
                OCI_KEY_FILE_ENV,
                OCI_COMPARTMENT_ENV,
            ],
        ),
        (
            "aws",
            vec![AWS_ACCESS_KEY_ENV, AWS_SECRET_KEY_ENV, AWS_REGION_ENV],
        ),
    ] {
        println!("[{}]", provider);
        for name in names {
            match env_optional(name) {
                Some(_) => println!("  {}: present", name),
                None => {
                    println!("  {}: MISSING", name);
                    missing += 1;
                }
            }
        }
    }
    println!("[drive]");
    match env_optional(DRIVE_CREDENTIAL_ENV) {
        Some(_) => println!("  {}: present", DRIVE_CREDENTIAL_ENV),
        None => println!("  {}: MISSING", DRIVE_CREDENTIAL_ENV),
    }
    if missing > 0 {
        println!();
        println!(
            "{} credentials are missing: the provisioner cannot run without them",
            missing
        );
        return 1;
    }
    0
}
