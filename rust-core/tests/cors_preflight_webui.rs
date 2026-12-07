//! Regression of the CORS of the Web UI: the "Failed to fetch" bug.
//!
//! MEASURED (2026-12-07, the SM-G998B phone): the 'OPTIONS' preflight was
//! answered BEFORE computing the origin, so the answer came back with an
//! EMPTY 'Access-Control-Allow-Origin' and the browser aborted EVERY
//! request of the Web UI with "Failed to fetch" (the page loaded; the
//! control panel and the actions did not).  Besides, 'X-API-Key' was not in
//! 'Access-Control-Allow-Headers', so the preflight of the browser was
//! rejected even with a valid origin.
//!
//! This test does NOT replicate the server: it starts the REAL cockpit
//! ('megadaemon_core::cockpit_server::run_server') and speaks HTTP over TCP,
//! like the browser and like 'cloudflared'.
//!
//! The contract it freezes:
//!   (a) 'OPTIONS' with an allowed origin => 200, 'Access-Control-Allow-Origin'
//!       = that origin, 'Access-Control-Allow-Headers' with 'X-API-Key' and
//!       'Access-Control-Max-Age'.
//!   (b) 'OPTIONS' with a NOT allowed origin => it does not reflect it.
//!   (c) 'GET' with 'X-API-Key' => it reaches the server (the key is
//!       accepted: without it the same GET answers 401) and with the session
//!       token it answers 200 with JSON.
//!
//! For the test to be the one of the real world (the tunnel), EVERY request
//! carries 'CF-Connecting-IP': without that header the server considers them
//! a "local browser" and exempts them from the API key
//! ('local_browser_request'), and the test would prove nothing.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// La llave de la API del test: 64 caracteres (el gate exige una key "real",
/// 'api_key_longitud_min()'), distinta de cualquier llave de verdad.
const KEY_DE_TEST: &str = "test0000000000000000000000000000000000000000000000000000000000000key";
/// IP de documentación (TEST-NET-3): emula a 'cloudflared' (que mete
/// 'CF-Connecting-IP') sin tocar la red de verdad.
const IP_DEL_TUNEL: &str = "203.0.113.7";

/// Un puerto libre en el bucle local.
fn puerto_libre() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("puerto libre");
    let p = l.local_addr().expect("addr").port();
    drop(l);
    p
}

/// El 'state_dir' del test: temporal y propio (nada de /data/adb).
fn state_dir_de_test() -> PathBuf {
    let d = std::env::temp_dir().join(format!("md-cors-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Arranca el cockpit de verdad y espera a que acepte conexiones.
fn arrancar_cockpit(puerto: u16) {
    std::thread::spawn(move || {
        let _ = megadaemon_core::cockpit_server::run_server(puerto);
    });
    let limite = Instant::now() + Duration::from_secs(30);
    while Instant::now() < limite {
        if TcpStream::connect(("127.0.0.1", puerto)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("el cockpit no levantó en el puerto {puerto}");
}

/// Una petición HTTP cruda y su respuesta cruda.
fn pedir(puerto: u16, peticion: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", puerto)).expect("conexión al cockpit");
    s.set_read_timeout(Some(Duration::from_secs(20))).ok();
    s.write_all(peticion.as_bytes()).expect("escritura");
    s.flush().ok();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).to_string()
}

/// El código de estado de una respuesta HTTP cruda.
fn estado(respuesta: &str) -> u16 {
    respuesta
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

/// El valor de una cabecera (case-insensitive) de una respuesta HTTP cruda.
fn cabecera(respuesta: &str, nombre: &str) -> Option<String> {
    let cabeza = respuesta.split("\r\n\r\n").next().unwrap_or(respuesta);
    for linea in cabeza.split("\r\n") {
        let Some((k, v)) = linea.split_once(':') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case(nombre) {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// El cuerpo de una respuesta HTTP cruda.
fn cuerpo(respuesta: &str) -> String {
    respuesta
        .split_once("\r\n\r\n")
        .map(|(_, c)| c.to_string())
        .unwrap_or_default()
}

/// Un preflight (OPTIONS) como lo manda un navegador.
fn preflight(puerto: u16, origin: &str) -> String {
    format!(
        "OPTIONS /api/v2/credenciales HTTP/1.1\r\n\
         Host: 127.0.0.1:{puerto}\r\n\
         Origin: {origin}\r\n\
         CF-Connecting-IP: {IP_DEL_TUNEL}\r\n\
         Access-Control-Request-Method: GET\r\n\
         Access-Control-Request-Headers: content-type, x-api-key\r\n\
         Content-Length: 0\r\n\
         Connection: close\r\n\r\n"
    )
}

/// Un GET con la API key (y, si se tiene, el token de sesión).
fn get_con_llave(puerto: u16, origin: &str, con_token: Option<&str>) -> String {
    let mut p = format!(
        "GET /api/v2/ui-config HTTP/1.1\r\n\
         Host: 127.0.0.1:{puerto}\r\n\
         Origin: {origin}\r\n\
         CF-Connecting-IP: {IP_DEL_TUNEL}\r\n\
         X-API-Key: {KEY_DE_TEST}\r\n"
    );
    if let Some(t) = con_token {
        p.push_str(&format!("X-Seere-Auth-Token: {t}\r\n"));
    }
    p.push_str("Connection: close\r\n\r\n");
    p
}

/// El token de sesión que el daemon materializa al arrancar.
fn token_de_sesion(state_dir: &PathBuf) -> Option<String> {
    let limite = Instant::now() + Duration::from_secs(10);
    while Instant::now() < limite {
        let p = state_dir.join("cockpit_token");
        if let Ok(t) = std::fs::read_to_string(&p) {
            let t = t.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

/// Prepara el entorno del test: state_dir temporal y la llave de la API.
fn preparar_entorno() -> PathBuf {
    let sd = state_dir_de_test();
    std::env::set_var("MEGADAEMON_STATE_DIR", &sd);
    std::env::set_var("MEGADAEMON_API_KEY", KEY_DE_TEST);
    std::env::set_var("MEGADAEMON_REQUIRE_API_KEY", "1");
    let p = sd.join("megadaemon_api.key");
    let _ = std::fs::write(&p, format!("{KEY_DE_TEST}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    sd
}

#[test]
fn preflight_con_origin_permitido_devuelve_200_y_refleja_el_origin() {
    let sd = preparar_entorno();
    let puerto = puerto_libre();
    arrancar_cockpit(puerto);

    // El mismo origen que el Host: 'cors_allowed' lo permite (mismo origen).
    let origin = format!("http://127.0.0.1:{puerto}");
    let r = pedir(puerto, &preflight(puerto, &origin));

    assert_eq!(
        estado(&r),
        200,
        "el preflight con origin permitido debe responder 200\nrespuesta: {r}"
    );

    let acao = cabecera(&r, "Access-Control-Allow-Origin").unwrap_or_default();
    assert_eq!(
        acao, origin,
        "el preflight debe REFLEJAR el origin permitido\nrespuesta: {r}"
    );

    let acah = cabecera(&r, "Access-Control-Allow-Headers").unwrap_or_default();
    assert!(
        acah.to_ascii_lowercase().contains("x-api-key"),
        "Access-Control-Allow-Headers debe incluir X-API-Key (el navegador lo manda en el preflight): valor = {acah:?}"
    );

    let max_age = cabecera(&r, "Access-Control-Max-Age").unwrap_or_default();
    assert!(
        max_age.parse::<u64>().map(|n| n > 0).unwrap_or(false),
        "el preflight debe traer Access-Control-Max-Age (>0) para no repetirlo: valor = {max_age:?}"
    );

    let _ = std::fs::remove_dir_all(&sd);
}

#[test]
fn preflight_con_origin_no_permitido_no_lo_refleja() {
    let sd = preparar_entorno();
    let puerto = puerto_libre();
    arrancar_cockpit(puerto);

    let atacante = "https://atacante.example.com";
    let r = pedir(puerto, &preflight(puerto, atacante));

    let acao = cabecera(&r, "Access-Control-Allow-Origin").unwrap_or_default();
    assert_ne!(
        acao, atacante,
        "un origin NO permitido NUNCA puede reflejarse\nrespuesta: {r}"
    );
    assert!(
        acao.is_empty(),
        "un origin NO permitido debe salir con Access-Control-Allow-Origin vacío: {acao:?}"
    );

    let _ = std::fs::remove_dir_all(&sd);
}

#[test]
fn un_get_con_api_key_llega_al_servidor() {
    let sd = preparar_entorno();
    let puerto = puerto_libre();
    arrancar_cockpit(puerto);

    let origin = format!("http://127.0.0.1:{puerto}");

    // (c1) SIN llave: el gate de la API key rechaza (401) => la llave es lo
    //      que autoriza (y no un atajo del navegador local).
    let con_llave = get_con_llave(puerto, &origin, None);
    let sin_llave = con_llave.replace(&format!("X-API-Key: {KEY_DE_TEST}\r\n"), "");
    let r_sin = pedir(puerto, &sin_llave);
    assert_eq!(
        estado(&r_sin),
        401,
        "sin X-API-Key el servidor debe responder 401 (el túnel exige llave)\nrespuesta: {r_sin}"
    );

    // (c2) CON llave: el gate la ACEPTA (no es 401 ni el 403 de llave inválida)
    //      => la petición ATRAVIESA el servidor.
    let r_con = pedir(puerto, &con_llave);
    assert_ne!(
        estado(&r_con),
        401,
        "con X-API-Key válida no puede ser 401\nrespuesta: {r_con}"
    );
    assert!(
        !cuerpo(&r_con).contains("API key invalida"),
        "con X-API-Key válida no puede ser la respuesta de llave inválida\nrespuesta: {r_con}"
    );
    assert_eq!(
        cabecera(&r_con, "Access-Control-Allow-Origin").unwrap_or_default(),
        origin,
        "la respuesta real también debe llevar el CORS del origin permitido\nrespuesta: {r_con}"
    );

    // (c3) CON llave Y el token de sesión que materializa el daemon:
    //      respuesta 200 con JSON => el plano de control responde de verdad.
    if let Some(token) = token_de_sesion(&sd) {
        let r_full = pedir(puerto, &get_con_llave(puerto, &origin, Some(&token)));
        assert_eq!(
            estado(&r_full),
            200,
            "con API key y token de sesión el GET debe responder 200\nrespuesta: {r_full}"
        );
        let c = cuerpo(&r_full);
        assert!(
            c.trim_start().starts_with('{'),
            "la respuesta debe ser JSON\ncuerpo: {c}"
        );
    }

    let _ = std::fs::remove_dir_all(&sd);
}
