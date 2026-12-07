//! El banco del tool: un Google FALSO en localhost, sin red.
//!
//! Sustituye a `tools/test-renovar-drive.sh` (490 lineas de shell, que
//! falseaban el `curl`).  Aqui se falsea el SERVIDOR (Google), que es lo
//! unico que hace falta: el tool habla HTTPS con ureq de verdad y contra un
//! fake HTTP en localhost.
//!
//! Las ramas que cubre (las mismas que cubria el banco de shell):
//!   1. sin credencial: el tool dice DONDE la espera;
//!   2. el token revocado (invalid_grant): dice REVOKED;
//!   3. el token bueno: dice OK;
//!   4. el flujo de pegar el codigo: canjea, valida contra Drive y guarda
//!      el token nuevo con 0600;
//!   5. el canje fallido: la credencial buena queda INTACTA;
//!   6. NINGUN secreto se imprime (solo la huella sha16);
//!   7. se imprime UNA sola url de autorizacion (con un solo redirect_uri);
//!   8. la idempotencia: si el token actual sirve, no se pide nada.
//!
//! El fake se arranca en un hilo y se apaga al final (el drop).

use megadaemon_drive_oauth::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// El token que el fake considera MUERTO (revocado).
const MUERTO: &str = "1//muerto";
/// El token que el fake considera BUENO.
const BUENO: &str = "1//bueno";
/// El token que el fake devuelve en el canje del codigo.
const NUEVO: &str = "1//nuevo";

/// Un Google falso: responde al endpoint de token y al de Drive.
struct GoogleFalso {
    /// La url base (http://127.0.0.1:<puerto>).
    url: String,
    /// La bandera que para el hilo.
    parada: Arc<AtomicBool>,
}

impl GoogleFalso {
    /// Arranca el fake (en un hilo) y devuelve su url.
    fn arrancar() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("the fake Google did not bind");
        let url = format!("http://{}", listener.local_addr().unwrap());
        let parada = Arc::new(AtomicBool::new(false));
        let flag = parada.clone();
        std::thread::spawn(move || {
            for conexion in listener.incoming() {
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                let mut stream = match conexion {
                    Ok(s) => s,
                    Err(_) => break,
                };
                if let Some((head, body)) = leer_peticion(&mut stream) {
                    let respuesta = responder(&head, &body);
                    let _ = stream.write_all(respuesta.as_bytes());
                    let _ = stream.flush();
                }
            }
        });
        GoogleFalso { url, parada }
    }
}

impl Drop for GoogleFalso {
    fn drop(&mut self) {
        self.parada.store(true, Ordering::Relaxed);
    }
}

/// Lee la peticion entera (cabeceras + cuerpo).
fn leer_peticion(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let leidos = stream.read(&mut chunk).ok()?;
        if leidos == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..leidos]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let cabecera = String::from_utf8_lossy(&buf[..pos]).to_string();
            let largo = cabecera
                .lines()
                .find_map(|linea| {
                    let mut partes = linea.splitn(2, ':');
                    let clave = partes.next()?;
                    let valor = partes.next()?;
                    if clave.trim().eq_ignore_ascii_case("content-length") {
                        valor.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let mut cuerpo = buf[pos + 4..].to_vec();
            while cuerpo.len() < largo {
                let leidos = stream.read(&mut chunk).ok()?;
                if leidos == 0 {
                    break;
                }
                cuerpo.extend_from_slice(&chunk[..leidos]);
            }
            return Some((cabecera, String::from_utf8_lossy(&cuerpo).to_string()));
        }
    }
}

/// La respuesta del fake.
fn responder(cabecera: &str, cuerpo: &str) -> String {
    let ruta = cabecera
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    if ruta.starts_with("/drive/v3/about") {
        return http(200, r#"{"user":{"emailAddress":"bajo@example.com"}}"#);
    }
    if ruta.starts_with("/token") {
        if cuerpo.contains("grant_type=refresh_token") {
            if cuerpo.contains(&format!("refresh_token={}", percent_encode(MUERTO))) {
                return http(
                    400,
                    r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
                );
            }
            return http(200, r#"{"access_token":"ya29.acceso","expires_in":3599}"#);
        }
        if cuerpo.contains("grant_type=authorization_code") {
            if cuerpo.contains("code=codigo-malo") {
                // La descripcion de Google es TEXTO LIBRE: aqui se
                // equivoca a ECHAR el secreto del cliente.  El tool no lo
                // debe imprimir (la revision del 2026-12-07 lo encontro).
                return http(
                    400,
                    r#"{"error":"invalid_grant","error_description":"el secreto es sec y el token es ya29.acceso"}"#,
                );
            }
            return http(
                200,
                r#"{"access_token":"ya29.nuevo","refresh_token":"1//nuevo","expires_in":3599}"#,
            );
        }
    }
    http(400, r#"{"error":"invalid_request"}"#)
}

/// Una respuesta HTTP completa.
fn http(codigo: u16, cuerpo: &str) -> String {
    format!(
        "HTTP/1.1 {} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        codigo,
        cuerpo.len(),
        cuerpo
    )
}

/// El fake global (arranca una vez) y los puntos de las variables de entorno.
fn fake() -> &'static GoogleFalso {
    static FAKE: OnceLock<GoogleFalso> = OnceLock::new();
    FAKE.get_or_init(|| {
        let google = GoogleFalso::arrancar();
        std::env::set_var(ENV_TOKEN_URL, format!("{}/token", google.url));
        std::env::set_var(ENV_DRIVE_URL, format!("{}/drive/v3/about", google.url));
        google
    })
}

/// Un directorio temporal con la credencial escrita.
fn credencial(tag: &str, refresh_token: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("md_drive_banco_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(CREDENTIALS_FILE);
    let cuerpo = format!(
        "{{\"type\":\"authorized_user\",\"client_id\":\"cid\",\"client_secret\":\"sec\",\"refresh_token\":\"{}\"}}",
        refresh_token
    );
    std::fs::write(&path, cuerpo).unwrap();
    (dir, path)
}

/// La linea de comandos con el state dir del banco.
fn cli(dir: &Path, codigo: Option<&str>) -> Cli {
    Cli {
        command: if codigo.is_some() {
            Command::Authorize
        } else {
            Command::Verify
        },
        state_dir: Some(dir.to_string_lossy().into_owned()),
        code: codigo.map(|c| c.to_string()),
        ..Cli::default()
    }
}

/// Un sink que guarda todo lo que se imprimio.
#[derive(Default)]
struct Banco {
    lineas: Vec<String>,
    urls: Vec<String>,
}

impl Sink for Banco {
    fn message(&mut self, texto: &str) {
        self.lineas.push(texto.to_string());
    }

    fn authorization_url(&mut self, url: &str) {
        self.urls.push(url.to_string());
    }
}

#[test]
fn sin_credencial_dice_donde_la_espera() {
    let _ = fake();
    let dir = std::env::temp_dir().join("md_drive_banco_vacio");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cli = cli(&dir, None);
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let error = run_verify(&transporte, &cli, &paths, &RetryPolicy::default()).unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{:?}", error);
    assert!(
        error.to_string().contains("gdrive_credentials.json"),
        "{}",
        error
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_token_revocado_dice_revoked() {
    let _ = fake();
    let (dir, _path) = credencial("revocado", MUERTO);
    let cli = cli(&dir, None);
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let resultado = run_verify(&transporte, &cli, &paths, &RetryPolicy::default()).unwrap();
    assert_eq!(resultado.status.label(), "REVOKED");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_token_bueno_dice_ok() {
    let _ = fake();
    let (dir, _path) = credencial("bueno", BUENO);
    let cli = cli(&dir, None);
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let resultado = run_verify(&transporte, &cli, &paths, &RetryPolicy::default()).unwrap();
    assert_eq!(resultado.status.label(), "OK");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_flujo_de_pegar_el_codigo_canjea_valida_y_guarda() {
    let _ = fake();
    let (dir, path) = credencial("canje", MUERTO);
    let cli = cli(&dir, Some("el-codigo"));
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo("el-codigo".to_string());
    let resultado = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    )
    .unwrap();
    match resultado {
        AuthorizeOutcome::Renewed {
            refresh_token_fingerprint,
            ..
        } => {
            // La huella es la del token NUEVO (nunca el token en claro).
            assert_ne!(refresh_token_fingerprint, sha16_hex(MUERTO.as_bytes()));
        }
        otro => panic!("unexpected outcome: {:?}", otro),
    }
    let credencial = read_credential(&path).unwrap();
    assert_eq!(credencial.refresh_token, NUEVO);
    assert_eq!(credencial.client_id, "cid");
    // El fichero queda con 0600.
    let modo = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo, 0o600, "the mode is {:o}", modo);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn un_canje_fallido_no_toca_la_credencial() {
    let _ = fake();
    // El token actual esta MUERTO (el flujo sigue) y el canje del codigo falla.
    let (dir, path) = credencial("fallido", MUERTO);
    let antes = std::fs::read_to_string(&path).unwrap();
    let cli = cli(&dir, Some("codigo-malo"));
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo("codigo-malo".to_string());
    let error = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    )
    .unwrap_err();
    assert!(matches!(error, Error::OAuth(_)), "{:?}", error);
    let despues = std::fs::read_to_string(&path).unwrap();
    assert_eq!(antes, despues, "the credential was touched");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ningun_secreto_se_imprime() {
    let _ = fake();
    let (dir, _path) = credencial("secretos", MUERTO);
    let cli = cli(&dir, Some("el-codigo"));
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo("el-codigo".to_string());
    let _ = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    );
    let salida = format!("{:?} {:?}", banco.lineas, banco.urls);
    for secreto in [MUERTO, NUEVO, "sec", "ya29.nuevo", "ya29.acceso"] {
        assert!(
            !salida.contains(secreto),
            "the secret {} leaked: {}",
            secreto,
            salida
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn la_descripcion_de_google_no_esparce_el_secreto() {
    let _ = fake();
    let (dir, _path) = credencial("fuga", MUERTO);
    let cli = cli(&dir, Some("codigo-malo"));
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo("codigo-malo".to_string());
    let error = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    )
    .unwrap_err();
    // El error se imprime: el cliente_secret y el token de acceso que
    // Google echoes en su descripcion NO pueden salir.
    let salida = format!("{} {:?}", error, banco.lineas);
    assert!(!salida.contains("ya29.acceso"), "{}", salida);
    assert!(!salida.contains("sec"), "{}", salida);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn la_descripcion_del_error_de_la_url_pegada_no_esparce_nada() {
    let _ = fake();
    let (dir, _path) = credencial("urlerror", MUERTO);
    // El jefe pega una url de redireccion con un error: su descripcion la
    // escribio el servidor de la redireccion (texto libre).
    let url = "http://localhost/?error=access_denied&error_description=el+secreto+GOCSPX-secreto-de-prueba";
    let cli = cli(&dir, Some(url));
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo(String::new());
    let error = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    )
    .unwrap_err();
    let salida = format!("{} {:?}", error, banco.lineas);
    assert!(!salida.contains("GOCSPX-secreto-de-prueba"), "{}", salida);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn se_imprime_una_sola_url_de_autorizacion() {
    let _ = fake();
    let (dir, _path) = credencial("url", MUERTO);
    let cli = cli(&dir, None);
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Codigo("el-codigo".to_string());
    let _ = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    );
    assert_eq!(banco.urls.len(), 1, "{:?}", banco.urls);
    let url = &banco.urls[0];
    assert!(url.starts_with(AUTH_URL), "{}", url);
    assert_eq!(url.matches("redirect_uri").count(), 1, "{}", url);
    assert!(url.contains("response_type=code"), "{}", url);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn es_idempotente_cuando_el_token_actual_sirve() {
    let _ = fake();
    let (dir, path) = credencial("idempotente", BUENO);
    let antes = std::fs::read_to_string(&path).unwrap();
    let cli = cli(&dir, None);
    let paths = resolve_paths(&cli, None, None);
    let transporte = HttpTransport::new(std::time::Duration::from_secs(5));
    let mut banco = Banco::default();
    let mut fuente = Fuente::Nunca;
    let resultado = run_authorize(
        &transporte,
        &mut fuente,
        &mut banco,
        &cli,
        &paths,
        &RetryPolicy::default(),
    )
    .unwrap();
    assert!(matches!(resultado, AuthorizeOutcome::NotNeeded { .. }));
    assert!(
        banco.lineas.iter().any(|l| l.contains("NO HACE FALTA")),
        "{:?}",
        banco.lineas
    );
    assert!(banco.urls.is_empty(), "no URL should be printed");
    assert_eq!(antes, std::fs::read_to_string(&path).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// La fuente del codigo: fija o imposible.
enum Fuente {
    /// Un codigo fijo.
    Codigo(String),
    /// No se puede leer (el flujo no debe preguntar).
    Nunca,
}

impl CodeSource for Fuente {
    fn read(&mut self) -> megadaemon_drive_oauth::Result<String> {
        match self {
            Fuente::Codigo(code) => Ok(code.clone()),
            Fuente::Nunca => panic!("the flow asked for a code when it did not have to"),
        }
    }
}

use std::os::unix::fs::PermissionsExt;
