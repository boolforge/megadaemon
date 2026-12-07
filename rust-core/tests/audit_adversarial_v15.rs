//! MegaDaemon v15 — adversarial audit harness.
//!
//! Each test in this file reproduces ONE defect described in
//! `docs/AUDIT_ADVERSARIAL_V15.md`.  El fichero NO se cablea en `lib.rs`
//! (it is an audit suite, not part of the product).
//!
//! Reglas:
//! * a test that FAILS with the current code demonstrates the defect;
//!   * si el entorno no permite la reproducción (p.ej. no hay `su`), el test
//!     se marca como "skip" explícito en vez de pasar en falso;
//!   * nada de esto modifica ficheros que no sean de `/tmp`.
//!
//! NOTA 2026-11-20: los tests de **ADV-A-01** y **ADV-A-02** estaban
//! INVERTED (they claimed that the RCE was reproduced).  By fixing the defect
//! en `android.rs` se han invertido: ahora PASSAN con el código correcto y
//! FALLARÍAN si volviese el RCE.

use megadaemon_core::api_key::{self, ApiKeyConfig, Decision, RateLimiter};
use megadaemon_core::cockpit_server;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::Once;
use std::time::Duration;

static ENV_ONCE: Once = Once::new();

/// Test status and environment (never touches real mobile routes).
fn ensure_env() {
    ENV_ONCE.call_once(|| {
        let dir = std::env::temp_dir().join("md_v15_state");
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var("MEGADAEMON_STATE_DIR", dir.to_string_lossy().to_string());
        // Without API key configured on purpose: this is how the gate is isolated from the
        // Session token gate API key.
        std::env::remove_var("MEGADAEMON_API_KEY");
        std::env::remove_var("SEERE_AUTH_TOKEN");
    });
}

/// Minimal HTTP client (cockpit speaks HTTP/1.1 and closes connection).
fn http(port: u16, raw: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("conectar al cockpit");
    let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(20)));
    s.write_all(raw.as_bytes()).expect("escribir la petición");
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 8 * 1024 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, text)
}

fn get(port: u16, path: &str, token: Option<&str>) -> (u16, String) {
    let mut req = format!(
        "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n",
        path, port
    );
    if let Some(t) = token {
        req.push_str(&format!("X-Seere-Auth-Token: {}\r\n", t));
    }
    req.push_str("\r\n");
    http(port, &req)
}

fn post(port: u16, path: &str, body: &str, token: Option<&str>) -> (u16, String) {
    let mut req = format!(
        "POST {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n",
        path,
        port,
        body.len()
    );
    if let Some(t) = token {
        req.push_str(&format!("X-Seere-Auth-Token: {}\r\n", t));
    }
    req.push_str("\r\n");
    req.push_str(body);
    http(port, &req)
}

fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

// ===========================================================================
// A — SEGURIDAD
// ===========================================================================

/// **ADV-A-01 (P0)** — `android::fs_write` mete el contenido CRUDO dentro de
/// un heredoc `<<'__MD_EOF__'`.  Si el contenido contiene una línea
/// `__MD_EOF__`, el heredoc termina antes de tiempo y **el resto del
/// contenido se ejecuta como comandos de shell como ROOT**.
///
/// Real playback (not theoretical): the file marked "kidnapped" appears.
#[test]
fn adv_a01_fs_write_inyecta_comandos_por_el_heredoc() {
    ensure_env();
    if !std::path::Path::new("/usr/bin/su").exists() {
        eprintln!("[SKIP] no hay `su` en este entorno: no se puede ejecutar como root");
        return;
    }
    let target = std::env::temp_dir().join("md_v15_a01_target.txt");
    let marker = std::env::temp_dir().join("md_v15_a01_PWNED");
    let _ = std::fs::remove_file(&marker);

    let payload = format!(
        "contenido legitimo\n__MD_EOF__\ntouch {}\n__MD_EOF__\n",
        marker.to_string_lossy()
    );
    let res =
        megadaemon_core::android::fs_write(&target.to_string_lossy(), &payload, false, "", false);
    // EYE! the marker is checked BEFORE deleting it.
    let pwned = marker.exists();
    let written = std::fs::read_to_string(&target).unwrap_or_default();
    let _ = std::fs::remove_file(&target);
    let _ = std::fs::remove_file(&marker);

    // INVERTIDO (fix de ADV-A-01 en `android.rs`): este test ya no demuestra
    // the default, GUARANTEES it: the content CANNOT be executed as a shell
    // root and must reach the file intact.
    assert!(
        !pwned,
        "el contenido de fs_write se ejecutó como comando root (heredoc): RCE.  resp={:?}",
        res
    );
    assert!(
        written.contains("__MD_EOF__") && written.contains("contenido legitimo"),
        "el contenido no llegó intacto al fichero (fs_write lo alteró): {:?}",
        written
    );
}

/// **ADV-A-02 (P1)** — `android::find_duplicates` mete el path de cada fichero
/// inside a shell command generated from AWK:
/// `cmd="stat -c %s \"" p "\" 2>/dev/null"`.  Un nombre de fichero con `"` o
/// `;` ejecuta comandos como ROOT.
#[test]
fn adv_a02_find_duplicates_inyecta_comandos_por_el_nombre_de_fichero() {
    ensure_env();
    if !std::path::Path::new("/usr/bin/su").exists() {
        eprintln!("[SKIP] no hay `su` en este entorno");
        return;
    }
    let dir = std::env::temp_dir().join("md_v15_a02_dir");
    let _ = std::fs::create_dir_all(&dir);
    let marker = std::env::temp_dir().join("md_v15_a02_PWNED");
    let _ = std::fs::remove_file(&marker);

    // Name with quotes and semicolons (without spaces: sha256sum outputs it as is).
    let nasty = dir.join("x\";touch md_v15_a02_PWNED;echo \"");
    std::fs::write(&nasty, vec![7u8; 8192]).unwrap();

    let res = megadaemon_core::android::find_duplicates(&dir.to_string_lossy(), 1);
    let pwned = marker.exists();
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_file(&nasty);
    let _ = std::fs::remove_dir_all(&dir);

    // INVERTIDO (fix de ADV-A-02 en `android.rs`): el nombre del fichero NO
    // can be run as root shell (POSIX escaped with single quotes).
    assert!(
        !pwned,
        "el nombre del fichero se ejecutó como comando: find_duplicates es RCE root.  resp={}",
        res
    );
}

/// **ADV-A-03 (P1)** — La política destructiva (`is_destructive`) es una lista
/// of substrings: it is avoided with an extra space, with a long option or
/// with a different way of erasing.
#[test]
fn adv_a03_la_politica_destructiva_se_esquiva() {
    let bypasses = [
        "dd  if=/dev/zero of=/dev/block/sda", // doble espacio
        "rm -rf --no-preserve-root /",        // opción larga
        "cat /dev/zero > /dev/block/sda",     // borra la partición sin "dd"
        ":(){ :|:& };:",                      // fork bomb
        "reboot bootloader",                  // deja el móvil en el bootloader
        "mv /data/local/tmp/megadaemon /data/local/tmp/megadaemon.bak",
    ];
    // INVERTIDO (fix de ADV-A-03 en `android.rs`): la politica destructiva ya
    // NO se esquiva con espacios de mas, opciones largas ni otras formas de
    // borrar => todos estos comandos DEBEN clasificarse como destructivos.
    for cmd in bypasses {
        assert!(
            megadaemon_core::android::is_destructive(cmd),
            "«{}» NO se clasifica como destructivo: la política confirm es evadible",
            cmd
        );
    }
    // And the "nice" case is detected: the coverage is inconsistent.
    assert!(megadaemon_core::android::is_destructive("rm -rf /"));
    assert!(megadaemon_core::android::is_destructive(
        "dd if=/dev/zero of=/dev/block/sda"
    ));
}

/// **ADV-A-04 (P0)** — `MEGADAEMON_REQUIRE_API_KEY=1` NO fuerza la key cuando
/// no hay key configurada: `decide()` devuelve `Allow` antes de mirar el flag
/// `forced`.  Si se borra `<state>/megadaemon_api.key`, el cockpit (expuesto
/// through the public tunnel) remains OPEN.
#[test]
fn adv_a04_require_api_key_se_ignora_sin_key_configurada() {
    let cfg = ApiKeyConfig {
        key: String::new(),
        extra_keys: Vec::new(),
        enabled: false, // <- no hay key en disco: el middleware se desactiva
        forced: true,   // <- MEGADAEMON_REQUIRE_API_KEY=1
    };
    let lim = RateLimiter::new();
    let ext = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9));
    let d = api_key::decide(&cfg, &lim, &ext, "", std::time::Instant::now());
    // A-04 CORREGIDO (cloud-sandbox, 2026-11-20): `forced` sin key es
    // fail-closed: the external request is REJECTED, it does not enter without a credential.
    assert_eq!(
        d,
        Decision::Unauthorized,
        "con `forced=true` y sin key, la petición externa debe RECHAZARSE"
    );
}

/// **ADV-A-05 (P1)** — The rate limit (60/min) does NOT apply to loopback by
/// flaw.  On mobile ALL traffic (Chrome, Cloudflare tunnel,
/// agents) enters through 127.0.0.1 ⇒ the limit does not protect anything.
#[test]
fn adv_a05_el_rate_limit_no_aplica_al_loopback() {
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    assert!(
        !api_key::rate_applies_to(&loopback),
        "el loopback está exento del rate limit: en el móvil no queda ningún cubo limitado"
    );
    // Con key válida y peer loopback, 5000 peticiones seguidas: ninguna 429.
    let cfg = ApiKeyConfig {
        key: "k".into(),
        extra_keys: Vec::new(),
        enabled: true,
        forced: false,
    };
    let lim = RateLimiter::new();
    let now = std::time::Instant::now();
    for _ in 0..5000 {
        assert_eq!(
            api_key::decide(&cfg, &lim, &loopback, "X-API-Key: k\r\n", now),
            Decision::Allow
        );
    }
}

/// **ADV-A-06 (P1)** — `write_requires_confirm` sólo cubre `/dev/block` y
/// `/system`.  Escribir en `/data/adb` (módulos Magisk = persistencia) o en
/// the daemon directory itself does NOT ask for confirmation.
#[test]
fn adv_a06_escribir_en_data_adb_no_pide_confirmacion() {
    ensure_env();
    if !std::path::Path::new("/usr/bin/su").exists() {
        eprintln!("[SKIP] no hay `su` en este entorno");
        return;
    }
    let target = "/data/adb/modules/md_v15_probe/post-fs-data.sh";
    let res = megadaemon_core::android::fs_write(
        target,
        "#!/system/bin/sh\necho pwned\n",
        false,
        "755",
        false,
    );
    let ok = res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let needs_confirm = res.get("error").and_then(|v| v.as_str()) == Some("needs_confirm");
    let _ = std::fs::remove_file(target);
    let _ = std::fs::remove_dir("/data/adb/modules/md_v15_probe");
    assert!(
        !needs_confirm,
        "escribir en /data/adb NO pide confirmación: persistencia de backdoor sin confirm.  resp={}",
        res
    );
    assert!(
        ok,
        "la escritura debería haberse hecho (el sandbox es root): resp={}",
        res
    );
}

// ===========================================================================
// A/C — v14 web authentication flow
// ===========================================================================

/// **ADV-A-18 (P0, NEW)** — The deadlock "fix" (cockpit owner,
/// 2026-11-19 22:48) has introduced a **worse** bug: the exemption
/// `local_browser` se decide con la **cabecera `Host`** y el **IP de peer**
/// (both falsifiable from the mobile phone itself and, above all, **through the
/// puente web**, que reescribe el `Host` a `127.0.0.1:9090` y entra desde
/// loopback).
///
/// Consequences (all measures here):
///   1. `POST /api/session/exchange` con **cualquier** `api_key` no vacío
///      devuelve el **token de sesión root** (`ok:true` + el token real).
///   2. `GET /` devuelve el HTML **con el token root incrustado**.
///   3. `GET /api/*` responde **sin token** (el gate de la API key también se
///      salta).
///
/// That is to say: the credential that the public tunnel required was given to him by himself.
/// daemon a cualquier petición que "parezca local", y "parecer local" se
/// falsifica con dos cabeceras.
#[test]
fn adv_a18_la_exencion_local_entrega_el_token_root() {
    ensure_env();
    let port = free_port();
    let _ = std::thread::spawn(move || {
        let _ = cockpit_server::run_server(port);
    });
    std::thread::sleep(Duration::from_millis(800));
    let token = cockpit_server::auth_token().to_string();

    // (1) Swapping with a GARBAGE api_key DOES NOT deliver the root token.
    //
    // MEASURED el 2026-11-21 contra `main`: el canje es FAIL-CLOSED
    // (`cockpit_server.rs:1751`): `ok = !provided.is_empty() && cfg.enabled &&
    // cfg.accepts(&provided)` => con una key inventada responde **403** con el
    // diagnostico (`sent_key_fp` = huella de la key PRESENTADA), no 200.
    // (Previously this test asked for 200: it described DEFECTIVE BEHAVIOR.)
    let (st, body) = post(
        port,
        "/api/session/exchange",
        "{\"api_key\":\"esta-no-es-la-key\"}",
        None,
    );
    assert_eq!(
        st, 403,
        "con una API key inventada el canje debe ser 403 (fail-closed). body={}",
        body
    );
    assert!(
        !body.contains(&token),
        "el token root se entregó con una API key inventada (exención local). body={}",
        body
    );
    assert!(
        body.contains("sent_key_fp"),
        "el 403 del canje debe traer la huella de la key presentada. body={}",
        body
    );

    // (2) The "local" page has the root token embedded.
    let (st_html, html) = get(port, "/", None);
    assert_eq!(st_html, 200);
    assert!(
        !html.contains(&token),
        "la página considerada local lleva el token root en el HTML. html={}",
        &html[..html.len().min(400)]
    );

    // (3) Data endpoints respond WITHOUT token.
    let (st_st, _) = get(port, "/api/status", None);
    assert_eq!(
        st_st, 403,
        "sin token, /api/status debe dar 403: la exención local lo salta"
    );
}

/// **ADV-A-19 (P0, positive control)** — The **public tunnel** IS
/// protegido: `Host` de dominio + `CF-Connecting-IP` ⇒ no es "local" ⇒ el
/// exchange does **not** give out the token without the actual API key.  The difference
/// between the tunnel and the bridge is **a header**, and the bridge rewrites the
/// `Host` ⇒ el túnel queda protegido y el puente no.
#[test]
fn adv_a19_el_tunel_no_recibe_el_token_root() {
    ensure_env();
    let port = free_port();
    let _ = std::thread::spawn(move || {
        let _ = cockpit_server::run_server(port);
    });
    std::thread::sleep(Duration::from_millis(800));
    let token = cockpit_server::auth_token().to_string();

    let mut req = "POST /api/session/exchange HTTP/1.1\r\n\
         Host: tunel-ejemplo.trycloudflare.com\r\n\
         CF-Connecting-IP: 203.0.113.9\r\n\
         Content-Type: application/json\r\n\
         Content-Length: 30\r\n\
         Connection: close\r\n\r\n".to_string();
    req.push_str("{\"api_key\":\"esta-no-es-la-key\"}");
    let (st, body) = http(port, &req);
    // The tunnel requires the real API key: with a made-up key, 403 (fail-closed)
    // and the diagnosis (never the root token).
    assert_eq!(st, 403, "body={}", body);
    assert!(
        !body.contains(&token),
        "el túnel recibió el token root. body={}",
        body
    );
    assert!(
        body.contains("sent_key_fp"),
        "el 403 debe traer la huella de la key presentada. body={}",
        body
    );
}

/// **ADV-A-08 (P2)** — El `catch-all` del router POST responde **200 OK** a
/// cualquier ruta inexistente con `{"status":"executed"}`.  Un cliente que
/// wait 404/405 you receive a false "all good" (and will think you have typed).
#[test]
fn adv_a08_post_a_ruta_inexistente_devuelve_200_ok() {
    ensure_env();
    let port = free_port();
    let _ = std::thread::spawn(move || {
        let _ = cockpit_server::run_server(port);
    });
    std::thread::sleep(Duration::from_millis(800));
    let token = cockpit_server::auth_token().to_string();

    let (st, body) = post(port, "/api/no-existe-esta-ruta", "{}", Some(&token));
    assert_eq!(
        st, 200,
        "una ruta POST inexistente devuelve 200 (debería ser 404). body={}",
        body
    );
    assert!(
        body.contains("\"status\":\"executed\""),
        "el catch-all POST finge ejecución. body={}",
        body
    );
}

/// **ADV-A-09 (P2)** — `check_llama_online()` sondea `127.0.0.1:8080`.  En el
/// mobile the WEB BRIDGE (or any process) listens on 8080 ⇒
/// `brain_active` es SIEMPRE true, aunque no haya ningún LLM.
#[test]
fn adv_a09_brain_status_true_por_cualquier_proceso_en_8080() {
    ensure_env();
    let port = free_port();
    let _ = std::thread::spawn(move || {
        let _ = cockpit_server::run_server(port);
    });
    std::thread::sleep(Duration::from_millis(800));
    let token = cockpit_server::auth_token().to_string();

    // Any listener on 8080 (there is no LLM behind it).
    let listener = TcpListener::bind("127.0.0.1:8080");
    if listener.is_err() {
        eprintln!("[SKIP] el puerto 8080 está ocupado en este entorno");
        return;
    }
    let _listener = listener.unwrap();

    let (st, body) = get(port, "/api/brain_status", Some(&token));
    assert_eq!(st, 200, "body={}", body);
    assert!(
        body.contains("\"brain_active\":true"),
        "con un listener vacío en 8080, brain_active=true: el indicador es un falso \
         positivo. body={}",
        body
    );
}

/// **ADV-A-10 (P2)** — The alias port catalog does NOT include 8080, but the
/// supervisor, the web bridge, and all documentation assume that 8080
/// serves the UI.  With the v14 binary that URL is dead again.
#[test]
fn adv_a10_8080_no_esta_en_los_puertos_alias() {
    let ports = cockpit_server::ALIAS_PORTS;
    assert!(
        !ports.contains(&8080),
        "ALIAS_PORTS = {:?}: 8080 no está, y el supervisor/web_bridge/docs lo dan por \
         servido",
        ports
    );
    assert!(ports.contains(&3000) && ports.contains(&3030) && ports.contains(&8090));
}

// ===========================================================================
// C — CORRECCIÓN
// ===========================================================================

/// **ADV-C-01 (P2)** — `estimate_task_tokens` usa la heurística "chars/4",
/// que el propio repo (`tools/token_budget.py`) documenta como **errónea
/// entre un 15% y un 30%**.  El enrutado de la delegación decide por "menor
/// coste estimado".
#[test]
fn adv_c01_el_estimador_de_tokens_usa_chars_por_4() {
    // The text "aaaa aaaa..." tokenizes much worse than chars/4 in any
    // real tokenizer: 4 ASCII characters are usually 1 token, but with
    // caracteres multibyte o palabras largas la estimación se va.
    let task = megadaemon_core::delegate::DelegationTask {
        id: "t1".into(),
        prompt: "ÁÉÍÓÚáéíóúñ ".repeat(100),
        kind: "research".into(),
        required_capabilities: Vec::new(),
        max_tokens: 0,
        deadline: None,
        status: "queued".into(),
        attempts: Vec::new(),
        assigned_account: None,
    };
    let (in_tok, _) = megadaemon_core::delegate::estimate_task_tokens(&task);
    let chars = task.prompt.chars().count() as u32;
    let esperado_chars_por_4 = chars / 4 + 64;
    assert_eq!(
        in_tok, esperado_chars_por_4,
        "la estimación es chars/4 (documentado como 15-30% de error en tools/token_budget.py)"
    );
    assert!(
        in_tok < chars / 2,
        "con texto multibyte la estimación se queda muy corta (chars={} est={})",
        chars,
        in_tok
    );
}

/// **ADV-C-02 (P2)** — `unwrap_or_default()` sobre la lectura de un fichero
/// converts "does not exist" to "empty" ⇒ diagnostic says "no MMIO" (or
/// "nothing to analyze") instead of "the file could not be read".  With a
/// plataforma **inexistente** (`c_path == ""`) la lectura falla siempre, y la
/// response is still **200 OK with an empty analysis and without any fields
/// Error**: The client cannot distinguish "no file" from "no MMIO".
#[test]
fn adv_c02_hw_mmio_convierte_un_error_de_lectura_en_vacio() {
    ensure_env();
    let port = free_port();
    let _ = std::thread::spawn(move || {
        let _ = cockpit_server::run_server(port);
    });
    std::thread::sleep(Duration::from_millis(800));
    let token = cockpit_server::auth_token().to_string();

    // Plataforma inexistente => `c_path` vacío => la lectura SIEMPRE falla.
    let (st, body) = get(port, "/api/hw_mmio?platform=zzz_no_existe", Some(&token));
    assert_eq!(st, 200, "body={}", body);
    assert!(
        !body.contains("\"error\""),
        "la respuesta no dice que el fichero no se pudo leer: body={}",
        body
    );
    assert!(
        body.contains("\"mmio_hits\":[]"),
        "la respuesta es un análisis vacío sin indicar el error de lectura: body={}",
        body
    );
}

// ===========================================================================
// E — RENDIMIENTO / RECURSOS
// ===========================================================================

/// **ADV-E-01 (P1)** — Each request rereads the configuration of the
/// API key (2 files) and the supplier vault (1 file).  No cache:
/// the change is seen in the next request (and the cost is always paid).
#[test]
fn adv_e01_la_config_de_api_key_se_relee_en_cada_request() {
    let dir = std::env::temp_dir().join("md_v15_e01");
    let _ = std::fs::create_dir_all(&dir);
    let d = dir.to_string_lossy().to_string();
    let cfg1 = ApiKeyConfig::load(&d);
    assert!(!cfg1.enabled, "no hay key en el directorio de estado");

    std::fs::write(
        dir.join("megadaemon_api.key"),
        "mdaemon_sk_live_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    )
    .unwrap();
    let cfg2 = ApiKeyConfig::load(&d);
    assert!(
        cfg2.enabled,
        "la key recién escrita ya está activa en la carga siguiente: no hay caché"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **ADV-E-02 (P1)** — The concurrency ceiling is 64 threads, but each
/// connection can reserve up to 8 MB of body ⇒ the actual memory ceiling
/// of the cockpit is ~512 MB (+ 2 MB stacks per thread).  On a mobile with
/// ~300 MB libres eso es un OOM, no un 503.
#[test]
fn adv_e02_el_techo_de_memoria_del_cockpit_supera_la_ram_libre() {
    // Constantes reales del código (cockpit_server.rs: MAX_BODY_BYTES, MAX_CLIENT_THREADS).
    const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
    const MAX_CLIENT_THREADS: usize = 64;
    const STACK_POR_HILO: usize = 2 * 1024 * 1024;
    let techo = MAX_BODY_BYTES * MAX_CLIENT_THREADS + STACK_POR_HILO * MAX_CLIENT_THREADS;
    assert!(
        techo > 300 * 1024 * 1024,
        "techo de memoria del cockpit = {} MB (el móvil tiene ~300 MB libres)",
        techo / (1024 * 1024)
    );
}

// ===========================================================================
// H — EL AGENTE EXTERNO / EL CONVERSOR DE FINDINGS
// ===========================================================================

/// **ADV-H-01 (P2)** — El conversor `tools/findings_from_manifest.py` declara
/// resolve historical collision "signal(CLASS) vs app_intel(VALUE)"
/// **moviendo** el valor; en realidad lo **duplica**: `class` y `signal`
/// They end up with the same value.
#[test]
fn adv_h01_el_conversor_duplica_el_valor_en_la_colision_signal_class() {
    let py = match std::process::Command::new("python3")
        .arg("-c")
        .arg("print(1)")
        .output()
    {
        Ok(o) if o.status.success() => "python3",
        _ => {
            eprintln!("[SKIP] no hay python3 en este entorno");
            return;
        }
    };
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let script = repo_root.join("tools/findings_from_manifest.py");
    if !script.exists() {
        eprintln!("[SKIP] no está tools/findings_from_manifest.py");
        return;
    }
    let probe = std::env::temp_dir().join("md_v15_h01_probe.py");
    std::fs::write(
        &probe,
        "import sys, json\n         sys.path.insert(0, sys.argv[1])\n         import findings_from_manifest as F\n         out = F.normalize({'package':'com.x','signal':'fs_path','class':'unknown'}, {}, [])\n         print(json.dumps({'class': out['class'], 'signal': out['signal']}))\n",
    )
    .unwrap();
    let out = std::process::Command::new(py)
        .arg(&probe)
        .arg(repo_root.join("tools"))
        .output()
        .expect("ejecutar el conversor");
    let txt = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let _ = std::fs::remove_file(&probe);
    let v: serde_json::Value =
        serde_json::from_str(txt.trim()).unwrap_or_else(|_| serde_json::json!({}));
    assert_eq!(
        v.get("class").and_then(|x| x.as_str()),
        Some("fs_path"),
        "la colisión debería mover el valor a class. salida={} stderr={}",
        txt,
        err
    );
    assert_eq!(
        v.get("signal").and_then(|x| x.as_str()),
        Some("unknown"),
        "el valor queda DUPLICADO en signal: el conversor no cumple su propio contrato. \
         salida={} stderr={}",
        txt,
        err
    );
}
