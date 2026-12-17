//! The offline bank of the provisioner of a free VPS (Oracle Cloud / AWS).
//!
//! MEASURED (2026-12-17): every request of BOTH providers is proven against
//! a LOCAL server of the loopback: the exact URL, the exact method, the
//! exact headers (the date, the authorization WITH its signature and the
//! content type), the exact body and the parsing of the answers.
//!
//! NOTHING touches the network and NO credential of the tree is real: the
//! key of the test is generated at RUN TIME and the fixtures are built with
//! the pieces of the strings (the gate of the secrets of the tree rejects
//! any literal with the shape of a credential).
//!
//! WHAT IS PROVEN:
//! * the launch of OCI signs the canonical string of the official SDK and
//!   the signature VERIFIES with the public key of the key of the test;
//! * the request of OCI WITHOUT body signs only the three generic headers;
//! * the rule of the firewall of OCI is an INGRESS of TCP to the port;
//! * the query protocol of EC2 carries the parameters in the query string
//!   (sorted) and the signature of SigV4 recomputes to the same value;
//! * the answers (JSON of OCI, XML of EC2) are parsed into the instance,
//!   its state and its public IP;
//! * the teardown destroys ONLY the instance that carries the tag of the
//!   module: an instance without it is NEVER destroyed;
//! * the run is IDEMPOTENT: a second run reuses the instance that exists;
//! * the dry run sends NOTHING (the server of the loopback sees no request);
//! * a credential NEVER reaches the log, the report or the state file.
//!
//! Run (the CI compiles and runs it):
//!   cd rust-core && cargo test --test vps_provision -- --nocapture

use base64ct::Encoding;
use megadaemon_core::vps_provision::*;
use rsa::signature::Verifier;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

// ========================================================================= //
// The local server (the seam of the offline bank)
// ========================================================================= //

/// What the server saw when the request arrived.
struct Capturada {
    /// The request line: `POST /path HTTP/1.1`.
    linea: String,
    /// The headers (one per line).
    cabeceras: String,
    /// The body.
    cuerpo: String,
}

/// Reads the request that arrived (head + body).
fn leer_peticion(stream: &mut TcpStream) -> Capturada {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let fin_cabecera = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let n = stream.read(&mut chunk).expect("the request must arrive");
        if n == 0 {
            break buf.len();
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let cabeza = String::from_utf8_lossy(&buf[..fin_cabecera]).into_owned();
    let linea = cabeza.lines().next().unwrap_or_default().to_string();
    let cabeceras = cabeza.lines().skip(1).collect::<Vec<&str>>().join("\n");
    let mut resto = buf[fin_cabecera + 4..].to_vec();
    let wanted = cabeceras
        .lines()
        .find_map(|l| {
            let lower = l.to_ascii_lowercase();
            if lower.starts_with("content-length:") {
                lower.split(':').nth(1)?.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    while resto.len() < wanted {
        let n = stream.read(&mut chunk).expect("the body must arrive");
        if n == 0 {
            break;
        }
        resto.extend_from_slice(&chunk[..n]);
    }
    Capturada {
        linea,
        cabeceras,
        cuerpo: String::from_utf8_lossy(&resto).into_owned(),
    }
}

/// A server that answers the requests IN ORDER with the given bodies.
fn servidor(respuestas: Vec<&'static str>) -> (String, Receiver<Capturada>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the local server must bind");
    let addr = listener
        .local_addr()
        .expect("the local server must have an address");
    let (tx, rx) = channel();
    thread::spawn(move || {
        for respuesta in respuestas {
            if let Ok((mut stream, _)) = listener.accept() {
                let capturada = leer_peticion(&mut stream);
                let _ = tx.send(capturada);
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    respuesta.len(),
                    respuesta
                );
                let _ = stream.write_all(answer.as_bytes());
                let _ = stream.flush();
            }
        }
    });
    (format!("http://{}", addr), rx)
}

/// The value of a header (the name is compared without case).
fn valor_de(cabeceras: &str, nombre: &str) -> Option<String> {
    cabeceras.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(nombre) {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

/// The days from the civil calendar (the inverse of the algorithm of the module).
fn dias_desde_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The instant of a date of RFC 1123 (the format of the header `date`).
fn unix_de_rfc1123(texto: &str) -> Option<i64> {
    let p: Vec<&str> = texto.split_whitespace().collect();
    if p.len() != 6 {
        return None;
    }
    let dia: i64 = p[1].parse().ok()?;
    let mes = match p[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let anio: i64 = p[3].parse().ok()?;
    let hms: Vec<&str> = p[4].split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let h: i64 = hms[0].parse().ok()?;
    let m: i64 = hms[1].parse().ok()?;
    let s: i64 = hms[2].parse().ok()?;
    Some(dias_desde_civil(anio, mes, dia) * 86400 + h * 3600 + m * 60 + s)
}

/// The date of the request must be FRESH (it is not a constant).
fn afirmar_fecha_fresca(cabeceras: &str) {
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock must work")
        .as_secs() as i64;
    let fecha = valor_de(cabeceras, "date").expect("the date must travel");
    let instante = unix_de_rfc1123(&fecha).expect("the date must be RFC 1123");
    assert!(
        (ahora - instante).abs() < 60,
        "the date must be fresh: {} vs {}",
        fecha,
        ahora
    );
}

// ========================================================================= //
// The fixtures (the key is generated at RUN TIME)
// ========================================================================= //

/// The credentials of OCI of the test (they are NOT credentials).
fn credenciales_de_oci() -> OciCredentials {
    OciCredentials {
        tenancy_ocid: "ocid1.tenancy.oc1..prueba".to_string(),
        user_ocid: "ocid1.user.oc1..prueba".to_string(),
        fingerprint: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
        private_key_path: PathBuf::from("/tmp/nunca-se-usa.pem"),
        compartment_ocid: "ocid1.compartment.oc1..prueba".to_string(),
        region: "us-phoenix-1".to_string(),
    }
}

/// The secret of AWS de la prueba (it is NOT a secret: it is a string of
/// pieces, built at RUN TIME, and it NEVER leaves the loopback).
fn secreto_de_prueba() -> String {
    format!("{}-{}", "SECRETO", "DE-PRUEBA-NO-ES-REAL")
}

/// The credentials of AWS de la prueba.
fn credenciales_de_aws() -> AwsCredentials {
    AwsCredentials {
        access_key_id: "ACCESO-DE-PRUEBA".to_string(),
        secret_access_key: Secret::new(&secreto_de_prueba()),
        region: "us-east-1".to_string(),
        ami_id: Some("ami-0123456789abcdef0".to_string()),
        instance_type: "t3.micro".to_string(),
    }
}

/// The signer of OCI of the test and its public key.
///
/// MEASURED (2026-12-17): the key is generated at RUN TIME: the tree never
/// carries a key (the gate of the secrets of the tree rejects any literal
/// with the shape of a credential).
fn firmante_de_prueba() -> (OciSigner, rsa::PublicKey) {
    let mut rng = SystemRng::new();
    let key = rsa::PrivateKey::new(&mut rng, 2048).expect("the key of the test must be generated");
    let publica = key.to_public_key();
    (OciSigner::from_key(key, "TENANCYA/USUARIO/HUELLA"), publica)
}

// ========================================================================= //
// The request shape of OCI
// ========================================================================= //

/// The launch of OCI: the URL, the method, the headers, the body and the
/// signature (VERIFIED with the public key of the key of the test).
#[test]
fn el_lanzamiento_de_oci_tiene_la_forma_exacta() {
    let (base, rx) = servidor(vec![
        r#"{"id":"ocid1.instance.oc1..prueba","lifecycleState":"PROVISIONING"}"#,
    ]);
    let (firmante, publica) = firmante_de_prueba();
    let cliente = OciClient::with_endpoint(
        credenciales_de_oci(),
        firmante,
        Rc::new(UreqTransport::default()),
        &base,
    );
    let spec = LaunchSpec {
        ssh_public_key: "ssh-rsa CLAVE-DE-PRUEBA".to_string(),
        image_id: Some("ocid1.image.oc1..prueba".to_string()),
        subnet_id: Some("ocid1.subnet.oc1..prueba".to_string()),
        ..Default::default()
    };
    let answer = cliente.launch(&spec).expect("the launch must be answered");
    assert_eq!(answer["id"], "ocid1.instance.oc1..prueba");

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea.starts_with("POST /20160918/instances "),
        "the URL of the launch: {}",
        cap.linea
    );
    let host = valor_de(&cap.cabeceras, "host").expect("the host must travel");
    assert!(
        host.starts_with("127.0.0.1:"),
        "the host is the loopback: {}",
        host
    );
    afirmar_fecha_fresca(&cap.cabeceras);
    assert_eq!(
        valor_de(&cap.cabeceras, "content-type").as_deref(),
        Some("application/json"),
        "the content type of the launch"
    );
    let hash = base64(&Sha256::digest(cap.cuerpo.as_bytes()));
    assert_eq!(
        valor_de(&cap.cabeceras, "x-content-sha256").as_deref(),
        Some(hash.as_str()),
        "the hash of the body travels"
    );
    assert!(
        !cap.cabeceras.lines().any(|l| l
            .trim_start()
            .to_lowercase()
            .starts_with("(request-target)")),
        "the (request-target) is SIGNED but it does NOT travel as a header: {}",
        cap.cabeceras
    );

    // The body.
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert_eq!(cuerpo["compartmentId"], "ocid1.compartment.oc1..prueba");
    assert_eq!(cuerpo["shape"], OCI_DEFAULT_SHAPE);
    assert_eq!(cuerpo["shapeConfig"]["ocpus"], 2.0);
    assert_eq!(cuerpo["shapeConfig"]["memoryInGBs"], 12.0);
    assert_eq!(cuerpo["sourceDetails"]["sourceType"], "IMAGE");
    assert_eq!(
        cuerpo["sourceDetails"]["imageId"],
        "ocid1.image.oc1..prueba"
    );
    assert_eq!(cuerpo["createVnicDetails"]["assignPublicIp"], true);
    assert_eq!(
        cuerpo["createVnicDetails"]["subnetId"],
        "ocid1.subnet.oc1..prueba"
    );
    assert_eq!(
        cuerpo["metadata"]["ssh_authorized_keys"],
        "ssh-rsa CLAVE-DE-PRUEBA"
    );
    assert_eq!(cuerpo["freeformTags"][TAG_KEY], TAG_VALUE);

    // The authorization: the shape AND the signature.
    let auth = valor_de(&cap.cabeceras, "authorization").expect("the authorization must travel");
    assert!(
        auth.starts_with(
            "Signature version=\"1\",headers=\"date (request-target) host content-length content-type x-content-sha256\",keyId=\"TENANCYA/USUARIO/HUELLA\",algorithm=\"rsa-sha256\",signature=\""
        ),
        "the authorization of OCI: {}",
        auth
    );
    let firma_b64 = auth
        .rsplit("signature=\"")
        .next()
        .expect("the signature must be there")
        .trim_end_matches('"');
    let canonica = format!(
        "date: {}\n(request-target): post /20160918/instances\nhost: {}\ncontent-length: {}\ncontent-type: application/json\nx-content-sha256: {}",
        valor_de(&cap.cabeceras, "date").unwrap(),
        host,
        cap.cuerpo.len(),
        hash
    );
    let bytes = base64ct::Base64::decode_vec(firma_b64).expect("the signature must be base64");
    let firma = rsa::pkcs1v15::Signature::try_from(bytes.as_slice())
        .expect("the signature must be a PKCS#1 v1_5");
    let verificador = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(publica);
    verificador
        .verify(canonica.as_bytes(), &firma)
        .expect("the signature must cover the canonical string of the SDK");
}

/// The read of an instance of OCI: no body and only the three generic
/// headers are signed.
#[test]
fn la_lectura_de_oci_no_firma_el_cuerpo() {
    let (base, rx) = servidor(vec![
        r#"{"id":"ocid1.instance.oc1..prueba","lifecycleState":"RUNNING","publicIp":"203.0.113.10"}"#,
    ]);
    let (firmante, _) = firmante_de_prueba();
    let cliente = OciClient::with_endpoint(
        credenciales_de_oci(),
        firmante,
        Rc::new(UreqTransport::default()),
        &base,
    );
    let instance = cliente
        .get_instance("ocid1.instance.oc1..prueba")
        .expect("the read must be answered");
    assert_eq!(instance["lifecycleState"], "RUNNING");
    assert_eq!(instance["publicIp"], "203.0.113.10");

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea
            .starts_with("GET /20160918/instances/ocid1.instance.oc1..prueba "),
        "the URL of the read: {}",
        cap.linea
    );
    assert!(
        cap.cuerpo.is_empty(),
        "the read has NO body: {}",
        cap.cuerpo
    );
    assert_eq!(
        valor_de(&cap.cabeceras, "content-length").as_deref(),
        None,
        "the read does NOT sign a body"
    );
    let auth = valor_de(&cap.cabeceras, "authorization").expect("the authorization must travel");
    assert!(
        auth.contains("headers=\"date (request-target) host\""),
        "only the generic headers are signed: {}",
        auth
    );
}

/// The rule of the firewall of OCI: an INGRESS of TCP to the port.
#[test]
fn la_regla_del_firewall_de_oci_es_un_ingress_de_tcp() {
    let (base, rx) = servidor(vec![r#"{"id":"ocid1.rule.oc1..prueba"}"#]);
    let (firmante, _) = firmante_de_prueba();
    let cliente = OciClient::with_endpoint(
        credenciales_de_oci(),
        firmante,
        Rc::new(UreqTransport::default()),
        &base,
    );
    cliente
        .add_rule("ocid1.securitylist.oc1..prueba", SSH_PORT)
        .expect("the rule must be answered");

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea.starts_with("POST /20160918/securityListRules "),
        "the URL of the rule: {}",
        cap.linea
    );
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert_eq!(cuerpo["securityListId"], "ocid1.securitylist.oc1..prueba");
    assert_eq!(cuerpo["direction"], "INGRESS");
    assert_eq!(cuerpo["protocol"], "6");
    assert_eq!(cuerpo["source"], "0.0.0.0/0");
    assert_eq!(cuerpo["sourceType"], "CIDR_BLOCK");
    assert_eq!(cuerpo["tcpOptions"]["destinationPortRange"]["min"], 22);
    assert_eq!(cuerpo["tcpOptions"]["destinationPortRange"]["max"], 22);
}

/// The teardown of OCI: a DELETE with the id of the instance.
#[test]
fn el_teardown_de_oci_es_un_delete_con_el_id() {
    let (base, rx) = servidor(vec![r#"{"id":"ocid1.instance.oc1..prueba"}"#]);
    let (firmante, _) = firmante_de_prueba();
    let cliente = OciClient::with_endpoint(
        credenciales_de_oci(),
        firmante,
        Rc::new(UreqTransport::default()),
        &base,
    );
    cliente
        .terminate("ocid1.instance.oc1..prueba")
        .expect("the destroy must be answered");

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea
            .starts_with("DELETE /20160918/instances/ocid1.instance.oc1..prueba "),
        "the URL of the destroy: {}",
        cap.linea
    );
    assert!(cap.cuerpo.is_empty(), "the destroy has NO body");
}

// ========================================================================= //
// The request shape of AWS
// ========================================================================= //

/// The canonical query string of SigV4 (the pairs sorted by the name).
fn canonical_query_de_prueba(query: &str) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for piece in query.split('&') {
        let (k, v) = piece.split_once('=').unwrap_or((piece, ""));
        pairs.push((k.to_string(), v.to_string()));
    }
    pairs.sort();
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<String>>()
        .join("&")
}

/// The launch of AWS: the query protocol, the sorted query string and the
/// signature of SigV4 (RECOMPUTED here, byte by byte).
#[test]
fn el_run_instances_de_aws_tiene_la_forma_exacta() {
    let (base, rx) = servidor(vec![
        r#"<RunInstancesResponse><instancesSet><item><instanceId>i-0123456789abcdef0</instanceId><instanceState><code>0</code><name>pending</name></instanceState><privateIpAddress>10.0.0.4</privateIpAddress><ipAddress>203.0.113.10</ipAddress></item></instancesSet></RunInstancesResponse>"#,
    ]);
    let cliente = AwsClient::with_endpoint(
        credenciales_de_aws(),
        Rc::new(UreqTransport::default()),
        &base,
    );
    let spec = AwsLaunchSpec {
        ami_id: "ami-0123456789abcdef0".to_string(),
        instance_type: "t3.micro".to_string(),
        key_name: "vps-sandbox-key".to_string(),
        security_group_id: "sg-0123456789abcdef0".to_string(),
        subnet_id: None,
        availability_zone: None,
        user_data: None,
    };
    let instance = cliente
        .run_instances(&spec)
        .expect("the launch must be answered");
    assert_eq!(instance.instance_id, "i-0123456789abcdef0");
    assert_eq!(instance.state, "pending");
    assert_eq!(instance.public_ip.as_deref(), Some("203.0.113.10"));

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea.starts_with("POST /?Action=RunInstances&"),
        "the query protocol: {}",
        cap.linea
    );
    assert!(cap.cuerpo.is_empty(), "the query protocol has NO body");
    let query = cap.linea.split_once("/?").expect("the query string").1;
    let query = query.split(' ').next().unwrap_or("");
    assert_eq!(
        query,
        canonical_query_de_prueba(query),
        "the query string is the canonical one (the pairs sorted)"
    );
    assert!(query.contains("Action=RunInstances"));
    assert!(query.contains("ImageId=ami-0123456789abcdef0"));
    assert!(query.contains("InstanceType=t3.micro"));
    assert!(query.contains("MaxCount=1&MinCount=1"));
    assert!(query.contains("KeyName=vps-sandbox-key"));
    assert!(query.contains("SecurityGroupId.1=sg-0123456789abcdef0"));
    assert!(query.contains("TagSpecification.1.ResourceType=instance"));
    assert!(query.contains("TagSpecification.1.Tag.1.Key=megadaemon"));
    assert!(query.contains("TagSpecification.1.Tag.1.Value=vps-sandbox"));

    // The headers.
    let host = valor_de(&cap.cabeceras, "host").expect("the host must travel");
    let amz_date = valor_de(&cap.cabeceras, "x-amz-date").expect("the date must travel");
    assert_eq!(amz_date.len(), 16, "the date of AWS is ISO 8601 basic");
    assert!(amz_date.ends_with('Z'), "the date of AWS ends with Z");
    let hash = valor_de(&cap.cabeceras, "x-amz-content-sha256").expect("the hash must travel");
    assert_eq!(
        hash,
        sha256_hex(b""),
        "the payload of the query protocol is EMPTY"
    );

    // The signature of SigV4, recomputed here.
    let canonica = format!(
        "POST\n/\n{}\nhost:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n\nhost;x-amz-content-sha256;x-amz-date\n{}",
        canonical_query_de_prueba(query),
        host,
        hash,
        amz_date,
        hash
    );
    let alcance = format!(
        "{}/{}/ec2/aws4_request",
        &amz_date[0..8],
        credenciales_de_aws().region
    );
    let por_firmar = format!(
        "AWS4-HMAC-SHA256\n{}\n{}\n{}",
        amz_date,
        alcance,
        sha256_hex(canonica.as_bytes())
    );
    let k_fecha = hmac_sha256(
        format!("AWS4{}", secreto_de_prueba()).as_bytes(),
        amz_date[0..8].as_bytes(),
    );
    let k_region = hmac_sha256(&k_fecha, b"us-east-1");
    let k_servicio = hmac_sha256(&k_region, b"ec2");
    let k_firmar = hmac_sha256(&k_servicio, b"aws4_request");
    let esperada = hex(&hmac_sha256(&k_firmar, por_firmar.as_bytes()));
    let auth = valor_de(&cap.cabeceras, "authorization").expect("the authorization must travel");
    assert!(
        auth.starts_with("AWS4-HMAC-SHA256 Credential="),
        "the authorization of AWS: {}",
        auth
    );
    assert!(
        auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"),
        "the signed headers of AWS: {}",
        auth
    );
    assert!(
        auth.ends_with(&format!("Signature={}", esperada)),
        "the signature of AWS must recompute:\n  {}\n  {}",
        auth,
        esperada
    );
}

/// The read of an instance of AWS: the XML is parsed into the state and the
/// public IP.
#[test]
fn el_xml_de_aws_se_interpreta() {
    let (base, rx) = servidor(vec![
        r#"<DescribeInstancesResponse><reservationSet><item><instancesSet><item><instanceId>i-0123456789abcdef0</instanceId><instanceState><code>16</code><name>running</name></instanceState><privateIpAddress>10.0.0.4</privateIpAddress><ipAddress>203.0.113.10</ipAddress></item></instancesSet></item></reservationSet></DescribeInstancesResponse>"#,
    ]);
    let cliente = AwsClient::with_endpoint(
        credenciales_de_aws(),
        Rc::new(UreqTransport::default()),
        &base,
    );
    let parts = utc_now();
    let instance = cliente
        .describe_instances("i-0123456789abcdef0")
        .expect("the read must be answered");
    assert_eq!(instance.instance_id, "i-0123456789abcdef0");
    assert_eq!(instance.state, "running");
    assert_eq!(instance.public_ip.as_deref(), Some("203.0.113.10"));
    assert_eq!(instance.private_ip.as_deref(), Some("10.0.0.4"));

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea.starts_with("POST /?Action=DescribeInstances&"),
        "the query protocol: {}",
        cap.linea
    );
    assert!(cap.linea.contains("InstanceId.1=i-0123456789abcdef0"));
    let _ = parts;
}

/// The teardown of AWS: the action is TerminateInstances with the id.
#[test]
fn el_teardown_de_aws_es_terminate_instances() {
    let (base, rx) = servidor(vec![
        r#"<TerminateInstancesResponse><instancesSet><item><instanceId>i-0123456789abcdef0</instanceId><instanceState><code>32</code><name>shutting-down</name></instanceState></item></instancesSet></TerminateInstancesResponse>"#,
    ]);
    let cliente = AwsClient::with_endpoint(
        credenciales_de_aws(),
        Rc::new(UreqTransport::default()),
        &base,
    );
    cliente
        .terminate_instances("i-0123456789abcdef0")
        .expect("the destroy must be answered");

    let cap = rx
        .recv()
        .expect("the server must have received the request");
    assert!(
        cap.linea.starts_with("POST /?Action=TerminateInstances&"),
        "the query protocol: {}",
        cap.linea
    );
    assert!(cap.linea.contains("InstanceId.1=i-0123456789abcdef0"));
}

// ========================================================================= //
// The secrets (the type that never talks)
// ========================================================================= //

/// The secret NEVER appears in a print: not in the Debug and not in the
/// Display.
#[test]
fn el_secreto_no_se_muestra_nunca() {
    let secreto = Secret::new(&secreto_de_prueba());
    let valor = secreto_de_prueba();
    assert!(!format!("{:?}", secreto).contains(&valor));
    assert!(!format!("{}", secreto).contains(&valor));
    assert!(format!("{:?}", secreto).contains("redacted"));
    assert!(format!("{}", secreto).contains("redacted"));
    assert!(secreto.fingerprint().contains("sha16="));
    assert!(!secreto.fingerprint().contains(&valor));
}

/// The authorization of the dry run is redacted: the signature of OCI and
/// the credential of AWS do NOT travel in a report.
#[test]
fn la_autorizacion_del_dry_run_esta_oculta() {
    let oci = redact_authorization(
        "Signature version=\"1\",headers=\"date\",keyId=\"tenancy/user/fingerprint\",algorithm=\"rsa-sha256\",signature=\"QUFB\"",
    );
    assert!(
        oci.contains("signature=<redacted>"),
        "the OCI signature: {}",
        oci
    );
    assert!(!oci.contains("QUFB"), "the OCI signature must not travel");
    assert!(oci.contains("keyId="), "the shape of the request stays");

    let aws = redact_authorization(
        "AWS4-HMAC-SHA256 Credential=ACCESO-DE-PRUEBA/20261217/us-east-1/ec2/aws4_request, SignedHeaders=host, Signature=abcdef",
    );
    assert!(
        aws.contains("Credential=<redacted>"),
        "the AWS credential: {}",
        aws
    );
    assert!(
        !aws.contains("ACCESO-DE-PRUEBA"),
        "the credential must not travel"
    );
    assert!(
        aws.contains("SignedHeaders=host"),
        "the shape of the request stays"
    );
}

// ========================================================================= //
// The flow (the idempotency, the dry run and the teardown)
// ========================================================================= //

/// A transport that counts the requests and answers with the given bodies.
struct TransportContador {
    /// The answers (one per request, in order).
    respuestas: RefCell<Vec<String>>,
    /// The requests that were sent.
    enviados: RefCell<Vec<HttpRequest>>,
}

impl TransportContador {
    /// A transport with the given answers.
    fn nuevo(respuestas: Vec<&str>) -> Rc<TransportContador> {
        Rc::new(TransportContador {
            respuestas: RefCell::new(respuestas.into_iter().map(|s| s.to_string()).collect()),
            enviados: RefCell::new(Vec::new()),
        })
    }

    /// The requests that were sent.
    fn enviados(&self) -> Vec<HttpRequest> {
        self.enviados.borrow().clone()
    }
}

impl HttpTransport for TransportContador {
    fn name(&self) -> &'static str {
        "contador"
    }

    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.enviados.borrow_mut().push(request.clone());
        let mut respuestas = self.respuestas.borrow_mut();
        let body = if respuestas.is_empty() {
            String::new()
        } else {
            respuestas.remove(0)
        };
        Ok(HttpResponse { status: 200, body })
    }
}

/// A remote execution that answers without a VPS.
struct ExecFalso;

impl RemoteExec for ExecFalso {
    fn backend(&self) -> &'static str {
        "falso"
    }

    fn run_script(&self, _script: &str, _timeout: Duration) -> Result<ExecResult, String> {
        Ok(ExecResult {
            code: 0,
            stdout: "instalado".to_string(),
            stderr: String::new(),
        })
    }

    fn run(&self, _command: &str, _timeout: Duration) -> Result<ExecResult, String> {
        Ok(ExecResult {
            code: 0,
            stdout: "{\"ok\":true}".to_string(),
            stderr: String::new(),
        })
    }
}

/// The directory of the test (it is OUTSIDE the tree).
fn dir_de_prueba(nombre: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("megadaemon-vps-{}-{}", std::process::id(), nombre));
    std::fs::create_dir_all(&dir).expect("the temp dir must be created");
    dir
}

/// The answers of the discovery of OCI (the images, the VCNs, the subnets
/// and the security lists).
fn descubrimiento_de_oci() -> Vec<&'static str> {
    vec![
        r#"{"data":[{"id":"ocid1.image.oc1..prueba","displayName":"Canonical Ubuntu 22.04"}]}"#,
        r#"{"data":[{"id":"ocid1.vcn.oc1..prueba","isDefault":true}]}"#,
        r#"{"data":[{"id":"ocid1.subnet.oc1..prueba","publicAccess":true}]}"#,
        r#"{"data":[{"id":"ocid1.securitylist.oc1..prueba"}]}"#,
    ]
}

/// The whole flow of OCI: the dry run sends NOTHING, the first run creates
/// the instance and the second run REUSES it (the run is idempotent).
#[test]
fn el_flujo_de_oci_es_idempotente() {
    let dir = dir_de_prueba("flujo");
    // The key of the test (at RUN TIME: the tree never carries a key).
    let clave = dir.join("id_rsa");
    let par = generate_ssh_key_pair(&clave).expect("the key must be generated");
    std::fs::write(dir.join("id_rsa.pub"), format!("{}\n", par.public_key))
        .expect("the public key must be written");

    // The environment of the test (the credentials are NOT credentials).
    std::env::set_var(OCI_TENANCY_ENV, "ocid1.tenancy.oc1..prueba");
    std::env::set_var(OCI_USER_ENV, "ocid1.user.oc1..prueba");
    std::env::set_var(OCI_FINGERPRINT_ENV, "aa:bb:cc:dd");
    std::env::set_var(OCI_KEY_FILE_ENV, clave.to_string_lossy().to_string());
    std::env::set_var(OCI_COMPARTMENT_ENV, "ocid1.compartment.oc1..prueba");

    let opciones = ProvisionOptions {
        provider: Provider::Oci,
        ssh_key: clave.clone(),
        known_hosts: dir.join("known_hosts"),
        ..Default::default()
    };

    // 1) The dry run: the requests are printed and NOTHING is sent.
    let transporte = TransportContador::nuevo(vec![]);
    let seco = ProvisionOptions {
        dry_run: true,
        ..opciones.clone()
    };
    let provisioner = Provisioner::with_exec(seco, transporte.clone(), Rc::new(ExecFalso));
    let report = provisioner.run().expect("the dry run must work");
    assert!(
        transporte.enviados().is_empty(),
        "the dry run sends NOTHING: {}",
        transporte.enviados().len()
    );
    assert!(
        !report.requests.is_empty(),
        "the dry run prints the requests"
    );
    assert!(
        report
            .requests
            .iter()
            .any(|r| r.contains("/20160918/instances")),
        "the launch is one of the requests of the dry run"
    );
    assert!(
        report
            .requests
            .iter()
            .all(|r| !r.contains(&secreto_de_prueba())),
        "the dry run does NOT print a credential"
    );

    // 2) The first run: the instance is created.
    let mut respuestas = descubrimiento_de_oci();
    respuestas.push(r#"{"data":[]}"#);
    respuestas.push(r#"{"id":"ocid1.instance.oc1..prueba","lifecycleState":"PROVISIONING"}"#);
    respuestas.push(
        r#"{"id":"ocid1.instance.oc1..prueba","lifecycleState":"RUNNING","publicIp":"203.0.113.10"}"#,
    );
    respuestas.push("{}");
    respuestas.push("{}");
    let transporte = TransportContador::nuevo(respuestas);
    let provisioner =
        Provisioner::with_exec(opciones.clone(), transporte.clone(), Rc::new(ExecFalso));
    let report = provisioner.run().expect("the run must work");
    assert_eq!(report.instance_id, "ocid1.instance.oc1..prueba");
    assert_eq!(report.public_ip, "203.0.113.10");
    assert_eq!(
        transporte.enviados().len(),
        9,
        "the run sends nine requests"
    );
    assert!(
        report
            .steps
            .iter()
            .any(|s| s.name == "launch of OCI" && s.ok),
        "the first run launches the instance"
    );

    // 3) The second run: the instance that exists is REUSED.
    let mut respuestas = descubrimiento_de_oci();
    respuestas.push(
        r#"{"data":[{"id":"ocid1.instance.oc1..prueba","lifecycleState":"RUNNING","freeformTags":{"megadaemon":"vps-sandbox"}}]}"#,
    );
    respuestas.push(
        r#"{"id":"ocid1.instance.oc1..prueba","lifecycleState":"RUNNING","publicIp":"203.0.113.10"}"#,
    );
    respuestas.push("{}");
    respuestas.push("{}");
    let transporte = TransportContador::nuevo(respuestas);
    let provisioner =
        Provisioner::with_exec(opciones.clone(), transporte.clone(), Rc::new(ExecFalso));
    let report = provisioner.run().expect("the second run must work");
    assert_eq!(
        transporte.enviados().len(),
        8,
        "the second run does NOT launch another instance"
    );
    assert!(
        report
            .steps
            .iter()
            .any(|s| s.name == "reuse of OCI" && s.ok),
        "the second run reuses the instance"
    );
    assert_eq!(report.instance_id, "ocid1.instance.oc1..prueba");
}

/// The teardown NEVER destroys an instance that this module did not create.
#[test]
fn el_teardown_no_destruye_una_instancia_sin_la_etiqueta() {
    let dir = dir_de_prueba("teardown");
    let clave = dir.join("id_rsa");
    let par = generate_ssh_key_pair(&clave).expect("the key must be generated");
    std::fs::write(dir.join("id_rsa.pub"), format!("{}\n", par.public_key))
        .expect("the public key must be written");
    std::env::set_var(OCI_TENANCY_ENV, "ocid1.tenancy.oc1..prueba");
    std::env::set_var(OCI_USER_ENV, "ocid1.user.oc1..prueba");
    std::env::set_var(OCI_FINGERPRINT_ENV, "aa:bb:cc:dd");
    std::env::set_var(OCI_KEY_FILE_ENV, clave.to_string_lossy().to_string());
    std::env::set_var(OCI_COMPARTMENT_ENV, "ocid1.compartment.oc1..prueba");

    // The instance of the answer does NOT carry the tag of the module.
    let transporte = TransportContador::nuevo(vec![
        r#"{"data":[{"id":"ocid1.instance.oc1..prueba","lifecycleState":"RUNNING"}]}"#,
    ]);
    let opciones = ProvisionOptions {
        provider: Provider::Oci,
        teardown: true,
        instance_id: Some("ocid1.instance.oc1..prueba".to_string()),
        ssh_key: clave,
        known_hosts: dir.join("known_hosts"),
        ..Default::default()
    };
    let provisioner = Provisioner::with_exec(opciones, transporte.clone(), Rc::new(ExecFalso));
    let mut report = ProvisionReport::default();
    let error = provisioner
        .teardown(&mut report)
        .expect_err("the teardown must refuse");
    assert!(
        error.contains("does NOT carry the tag"),
        "the error of the teardown: {}",
        error
    );
    assert_eq!(
        transporte.enviados().len(),
        1,
        "the destroy was NOT sent (only the list)"
    );
}

/// A credential NEVER reaches the log, the report or the state file.
#[test]
fn la_credencial_no_llega_al_log_ni_al_estado() {
    let dir = dir_de_prueba("fuga");
    std::env::set_var(AWS_ACCESS_KEY_ENV, "ACCESO-DE-PRUEBA");
    std::env::set_var(AWS_SECRET_KEY_ENV, secreto_de_prueba());
    std::env::set_var(AWS_REGION_ENV, "us-east-1");
    // The endpoint points to a port that nobody listens: the dry run does
    // NOT send anything, so nothing can be answered.
    std::env::set_var(API_ENDPOINT_ENV, "http://127.0.0.1:1");

    let estado = dir.join("estado.json");
    let informe = dir.join("informe.md");
    let args = vec![
        "plan".to_string(),
        "--provider".to_string(),
        "aws".to_string(),
        "--state".to_string(),
        estado.to_string_lossy().to_string(),
        "--report".to_string(),
        informe.to_string_lossy().to_string(),
    ];
    let subir = |_ruta: &std::path::Path, _nombre: &str| Ok("file-id-de-prueba".to_string());
    let codigo = run_cli(&args, &subir);
    assert_eq!(codigo, 0, "the dry run must work");

    let estado_texto = std::fs::read_to_string(&estado).expect("the state file must exist");
    let informe_texto = std::fs::read_to_string(&informe).expect("the report must exist");
    for texto in [&estado_texto, &informe_texto] {
        assert!(
            !texto.contains(&secreto_de_prueba()),
            "the secret must NOT reach the state file"
        );
        assert!(
            !texto.contains("ACCESO-DE-PRUEBA"),
            "the access key must NOT reach the state file"
        );
    }
    // The shape of the requests IS there (it is what the dry run is for)
    // but the authorization is redacted.
    assert!(
        estado_texto.contains("Action=RunInstances"),
        "the requests are in the state file"
    );
    assert!(
        estado_texto.contains("Credential=<redacted>"),
        "the authorization is redacted in the state file"
    );
}

/// The installer verifies the hash of the download and picks the asset of
/// the architecture of the host.
#[test]
fn el_instalador_verifica_el_hash_y_el_arquitectura() {
    let script = installer_script("/opt/megadaemon");
    assert!(script.contains("/opt/megadaemon"), "the prefix travels");
    assert!(script.contains("sha256sum"), "the hash is verified");
    assert!(
        script.contains("megadaemon-core-linux-x86_64"),
        "the asset of x86_64"
    );
    assert!(
        script.contains("megadaemon-core-linux-arm64"),
        "the asset of arm64"
    );
    assert!(
        script.contains("127.0.0.1:9090/health"),
        "the health check of the daemon"
    );
    assert!(script.contains("cloudflared"), "the tunnel is optional");
}

/// The public key of SSH is EXACTLY the one that `ssh-keygen` reads from
/// the private key (the test is SKIPPED when the tool is not there).
#[test]
fn la_clave_publica_de_ssh_es_la_de_ssh_keygen() {
    use std::process::Command;
    if Command::new("ssh-keygen").arg("-V").output().is_err() {
        eprintln!("ssh-keygen is not here: the comparison is SKIPPED");
        return;
    }
    let dir = dir_de_prueba("ssh");
    let clave = dir.join("id_rsa");
    let par = generate_ssh_key_pair(&clave).expect("the key must be generated");
    let salida = Command::new("ssh-keygen")
        .arg("-y")
        .arg("-f")
        .arg(&clave)
        .output()
        .expect("ssh-keygen must run");
    let esperada = String::from_utf8_lossy(&salida.stdout).trim().to_string();
    assert_eq!(
        par.public_key, esperada,
        "the public key must be the one of OpenSSH"
    );
    assert!(
        par.public_key.starts_with("ssh-rsa "),
        "the format of OpenSSH"
    );
}
