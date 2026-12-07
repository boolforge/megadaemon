//! Puente de endpoint: hacer que el language server (LS) de Antigravity
//! hable **siempre** con el MegaDaemon canónico, y que el selector de la
//! GUI ofrezca el modelo `megadaemon`.
//!
//! # Qué está medido (móvil S21, `com.agy` 2.11.0, 2026-11-22)
//!
//! 1. `runtime/bin/liblanguage_server.so` (ELF aarch64, 181.358.800 B) contiene
//!    **una** vez la cadena `https://daily-cloudcode-pa.googleapis.com`
//!    (42 B) → es el endpoint de Cloud Code. El LS llama
//!    `<base>/v1internal:generateContent` (MEASURED: strings
//!    `/v1internal:generateContent` y `/v1internal:streamGenerateContent`).
//! 2. `web/generated/main.js` contiene la condición del selector de modelos:
//!    `osName==="linux"&&k.isGoogleInternal` ⇒ en Android los modelos
//!    personalizados se marcan `disabled=true` y **la GUI no los ofrece**
//!    (aunque el BYOM esté registrado en `antigravity_state.pbtxt`).
//!
//! # Referencia externa
//!
//! Proyecto `vahapogut/antigravity-add-model` (Apache-2.0), encontrado en el
//! móvil en `/data/user/0/com.agy/files/antigravity-add-model`. Hace lo mismo
//! que aquí pero con **su** proxy:
//!   - `scripts/language-server-binary-patch.mjs`: sustituye la URL de Cloud
//!     Code por `http://localhost:50999/v1internal/xxxxxxx` (42 B ⇒ el
//!     reemplazo **conserva la longitud**, por eso vale para cualquier SO).
//!   - `scripts/ide.mjs`: el IDE lee el ajuste oculto
//!     `jetski.cloudCodeUrl` y lo inyecta como `CLOUD_CODE_URL` (o
//!     `AGY_LLM_GATEWAY_URL`, que **sustituye la lista de modelos** nativa).
//!
//! Aquí no se reimplementa ese proxy: se usa el **gateway canónico** del
//! MegaDaemon (dialecto Gemini ya implementado en `llm_gateway.rs`), de modo
//! que no hay un tercer motor de inferencia.
//!
//! # Reglas
//!
//! * Todo parche es **reversible**: copia `.bak-megadaemon` antes de tocar.
//! * El parche del binario **conserva la longitud** ⇒ no cambia el layout
//!   del ELF y el sha256 del manifiesto se actualiza después.
//! * Nada se escribe sin `confirm=true` (MCP) / `--confirm` (CLI).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Endpoint de Cloud Code presente en el LS de Antigravity (42 bytes).
pub const CLOUCODE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";

/// Condición que la GUI usa para habilitar los modelos personalizados.
pub const GATE_CONDICION: &str = "osName===\"linux\"&&k.isGoogleInternal";

/// Puerto por defecto del gateway (cockpit) del MegaDaemon en el móvil.
pub const PUERTO_GATEWAY: u16 = 9090;

/// Puertos que el daemon **escucha de verdad** (principal + alias).
///
/// MEASURED (2026-11-28, captura del jefe en el móvil): el parche del
/// language server se aplicó con el puerto **8080** y el daemon **no
/// escuchaba** ahí ⇒ la app de Antigravity respondía
/// `ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8080: Connection
/// refused (os error 111)` y el modelo no llegaba nunca.
///
/// 8080 es un **alias** del cockpit (ver `cockpit_server::ALIAS_PORTS`):
/// sirve la MISMA instancia, así que las rutas del dialecto Gemini (que
/// en loopback están exentas de token) responden ahí igual que en 9090.
pub const PUERTOS_SERVIDOS: &[u16] = &[8080, 9090];

/// The endpoint of Cloud Code inside the language server.
///
/// MEASURED (2026-12-04): the endpoint, the condition of the GUI and the
/// ports of the daemon were constants; now the configuration decides them.
pub fn cloudcode_url() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_url", CLOUCODE_URL)
}

/// The condition that the GUI uses to enable the custom models.
pub fn gate_condicion() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_gate", GATE_CONDICION)
}

/// The port of the gateway of the daemon on the phone.
pub fn puerto_gateway() -> u16 {
    crate::effective_config::u64_de("instrumentacion_agy.endpoint_puerto", PUERTO_GATEWAY as u64)
        .min(65535) as u16
}

/// The ports that the daemon really serves (the main one and its aliases).
pub fn puertos_servidos() -> Vec<u16> {
    let v: Vec<u16> =
        crate::effective_config::vector_de("instrumentacion_agy.endpoint_puertos_servidos")
            .map(|l| {
                l.iter()
                    .filter_map(|s| s.trim().parse::<u16>().ok())
                    .collect()
            })
            .unwrap_or_default();
    if v.is_empty() {
        vec![8080, 9090]
    } else {
        v
    }
}

/// The root of the data of the app on the phone.
pub fn raiz_app() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_raiz_app", RAIZ_APP)
}

/// The candidates of the binary of the language server.
pub fn candidatas_ls() -> Vec<String> {
    let v = crate::effective_config::vector_de("instrumentacion_agy.endpoint_candidatas_ls")
        .unwrap_or_default();
    if v.is_empty() {
        CANDIDATAS_LS.iter().map(|s| s.to_string()).collect()
    } else {
        v
    }
}

/// The length of the local secret of the agent (hex characters).
pub fn largo_secreto() -> usize {
    crate::effective_config::u64_de("seguridad.agy_largo_secreto", LARGO_SECRETO as u64) as usize
}

/// The prefix of the route that the language server uses to reach the gateway.
pub fn prefijo_agente() -> String {
    crate::effective_config::string_de("protocolos.agy_prefijo_agente", PREFIJO_AGENTE)
}

/// The file (0600) where the local secret of the agent lives.
pub fn fichero_secreto() -> String {
    crate::effective_config::string_de("seguridad.agy_fichero_secreto", "agy_proxy.secret")
}

/// ¿El daemon escucha en ese puerto?
pub fn puerto_servido(p: u16) -> bool {
    puertos_servidos().contains(&p)
}

/// ¿Hay **algo** escuchando en `127.0.0.1:p` AHORA?
///
/// MEASURED (2026-11-28, telemetría del móvil): el 8080 lo sirve el **web
/// bridge** (`web_bridge.py`, un proceso de Termux) que reenvía al 9090 del
/// daemon; y si el bridge no está, lo sirve el propio daemon con su alias.
/// O sea: "puerto del daemon" y "puerto con listener" NO son lo mismo, y
/// lo que decide si el agente llega al modelo es que **haya** alguien
/// escuchando.
pub fn puerto_con_listener(p: u16) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = SocketAddr::from(([127, 0, 0, 1], p));
    TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
}

/// ¿Tiene sentido parchear el language server a este puerto?
///
/// * el daemon lo sirve (alias o principal) ⇒ sí; o
/// * hay alguien escuchando ahora mismo (el web bridge del móvil).
///
/// MEASURED (2026-11-28): parchear a un puerto sin listener deja al agente
/// apuntando a un puerto muerto ⇒ `ERR_LLM_UNREACHABLE:127.0.0.1:8080`.
pub fn puerto_usable(p: u16) -> bool {
    puerto_servido(p) || puerto_con_listener(p)
}

/// Puertos con listener ahora mismo (para la Web UI).
pub fn puertos_con_listener() -> Vec<u16> {
    let mut out: Vec<u16> = puertos_servidos()
        .into_iter()
        .filter(|p| puerto_con_listener(*p))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Texto del error cuando se parchea a un puerto que nadie escucha.
fn error_puerto_muerto(p: u16) -> String {
    format!(
        "puerto_muerto: MegaDaemon does not listen on {} (it serves {:?}). \
         If the agent points at a port without a listener, the app gives \
         ERR_LLM_UNREACHABLE and the model never arrives.",
        p,
        puertos_servidos()
    )
}

/// Raíz de los datos de la app en el móvil.
pub const RAIZ_APP: &str = "/data/user/0/com.agy/files";

fn sha256_hex(datos: &[u8]) -> String {
    crate::self_update::sha256_hex(datos)
}

fn sha256_de(p: &Path) -> Option<String> {
    let datos = std::fs::read(p).ok()?;
    Some(sha256_hex(&datos))
}

/// Candidatas del binario del language server.
///
/// MEASURED (2026-11-23): la ruta estaba HARDCODEADA y Antigravity, al
/// actualizarse, movió su runtime: el `.so` ya no está en
/// `runtime/bin/liblanguage_server.so` sino en
/// `standalone_runtime/bin/language_server`, y en `agy_standalone/bin` hay
/// un **symlink roto** al path viejo.  Con la ruta fija, la
/// instrumentación fallaba con «No such file or directory» y el usuario
/// veía que «no pasaba nada».
const CANDIDATAS_LS: &[&str] = &[
    "runtime/bin/liblanguage_server.so",
    "standalone_runtime/bin/liblanguage_server.so",
    "standalone_runtime/bin/language_server",
    "agy_standalone/bin/liblanguage_server.so",
    "agy_standalone/bin/language_server",
];

/// Ruta del binario del language server.
///
/// Se prueban las candidatas conocidas y, si ninguna existe, se **descubre**
/// en el árbol de la app (con presupuesto acotado y cacheado: el árbol de
/// la app es enorme).
pub fn ruta_ls() -> PathBuf {
    let candidatas = candidatas_ls();
    for rel in &candidatas {
        let p = PathBuf::from(raiz_app()).join(rel.as_str());
        if p.exists() {
            return p;
        }
    }
    let primera = candidatas.first().cloned().unwrap_or_default();
    descubrir_ls().unwrap_or_else(|| PathBuf::from(raiz_app()).join(primera))
}

/// Cache del descubrimiento (la búsqueda en el árbol de la app no es gratis).
static LS_DESCUBIERTO: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Busca el language server en el árbol de la app (profundidad acotada).
fn descubrir_ls() -> Option<PathBuf> {
    if let Some(v) = LS_DESCUBIERTO.get() {
        return v.clone();
    }
    let mut mejor: Option<(u64, PathBuf)> = None;
    let base = PathBuf::from(raiz_app());
    let nombres = ["liblanguage_server.so", "language_server"];
    fn visitar(dir: &Path, prof: usize, nombres: &[&str], mejor: &mut Option<(u64, PathBuf)>) {
        if prof > 3 {
            return;
        }
        let Ok(entradas) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entradas.flatten() {
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().into_owned();
            // Se ignoran los directorios gigantes que no tienen nada que ver.
            if nombre == "google-cloud-sdk"
                || nombre == "gpui-mobile"
                || nombre == "node_modules"
                || nombre.starts_with('.')
            {
                continue;
            }
            if p.is_dir() {
                visitar(&p, prof + 1, nombres, mejor);
                continue;
            }
            if !nombres.contains(&nombre.as_str()) {
                continue;
            }
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let tam = meta.len();
            // El language server real pesa ~180 MB: un symlink o un stub no
            // sirve.  A igualdad de tamano, gana el mas reciente.
            let fecha = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let clave = tam.saturating_mul(1000).saturating_add(fecha);
            if tam > 50 * 1024 * 1024 && mejor.as_ref().map(|(c, _)| clave > *c).unwrap_or(true) {
                *mejor = Some((clave, p.clone()));
            }
        }
    }
    visitar(&base, 0, &nombres, &mut mejor);
    let r = mejor.map(|(_, p)| p);
    let _ = LS_DESCUBIERTO.set(r.clone());
    r
}

/// Ruta del manifiesto del runtime (sha256 por fichero).
///
/// También con candidatas: el manifiesto va junto al runtime y este se
/// movió al actualizarse la app (medido el 2026-11-23).
pub fn ruta_manifest() -> PathBuf {
    for rel in [
        "runtime/manifest.json",
        "standalone_runtime/manifest.json",
        "agy_standalone/manifest.json",
    ] {
        let p = PathBuf::from(raiz_app()).join(rel);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(raiz_app()).join("runtime/manifest.json")
}

/// Ruta del bundle web que decide si los modelos personalizados se ofrecen.
pub fn ruta_gate() -> PathBuf {
    PathBuf::from(raiz_app()).join("web/generated/main.js")
}

/// Longitud del secreto local del agente (hex).
///
/// MEASURED (2026-11-23): la URL original (`https://daily-cloudcode-pa.googleapis.com`)
/// mide **41** bytes, no 42 ⇒ con el prefijo "/mda/" (5) el secreto tiene que
/// medir 15 (21 + 5 + 15 = 41) o la URL no cabe y el parche se rechaza.
pub const LARGO_SECRETO: usize = 15;

/// Prefijo de la ruta que usa el **language server** para hablar con el
/// gateway.
///
/// MEASURED (2026-11-23): con el prefijo anterior (`/v1internal/xxxx…`) las
/// peticiones del LS al gateway acababan en **403 «falta la cabecera
/// X-Seere-Auth-Token»**: el LS no lleva nuestro token de sesión (no puede
/// saberlo) y el gate lo rechazaba antes de llegar al shim ⇒ la app no
/// podía usar el modelo de MegaDaemon.
///
/// Ahora el prefijo lleva un **secreto local**: `/mda/<16 hex>`.  El
/// daemon valida el secreto, da la petición por autenticada y quita el
/// prefijo para que el shim la enrute como una petición Gemini normal.
/// El secreto vive en `<state>/agy_proxy.secret` (0600) y en el binario
/// de la app (que sólo leen la app y root) ⇒ el túnel público no puede
/// adivinarlo.
pub const PREFIJO_AGENTE: &str = "/mda";

/// Secreto local del proxy del agente (15 hex, 0600, estable).
///
/// Se crea la primera vez y no cambia: si cambiara, el binario parcheado
/// dejaría de validar (y habría que re-patchear los 181 MB).
pub fn secreto_agente() -> String {
    // Cache: se consulta en CADA petición del agente (el gate lo llama) y
    // el fichero es de 16 bytes: no hace falta leerlo cada vez.
    //
    // MEASURED (2026-11-23): con `get` + `set` dos hilos podían inicializar a
    // la vez y obtener **secretos DISTINTOS** (el plan B usaba el reloj) ⇒ la
    // URL parcheada y el secreto del gate no cuadraban (y el fichero
    // acababa con otro valor).  `get_or_init` garantiza una sola
    // inicialización.
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(secreto_agente_real).clone()
}

fn secreto_agente_real() -> String {
    let dir = crate::cockpit_server::state_dir();
    let ruta = std::path::PathBuf::from(&dir).join(fichero_secreto());
    if let Ok(s) = std::fs::read_to_string(&ruta) {
        let t = s.trim().to_string();
        if t.len() == largo_secreto() && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return t;
        }
    }
    // 8 bytes de /dev/urandom en hexadecimal (16 caracteres).
    let mut buf = [0u8; 8];
    let nuevo = match std::fs::File::open("/dev/urandom") {
        Ok(mut f) => {
            use std::io::Read;
            f.read_exact(&mut buf).is_ok()
        }
        Err(_) => false,
    };
    let hex = if nuevo {
        buf.iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            .chars()
            .take(largo_secreto())
            .collect::<String>()
    } else {
        // Plan B (sin /dev/urandom): el UUID del kernel (Linux y Android lo
        // tienen) => 32 hex de verdad aleatorios.
        //
        // MEASURED (2026-12-06, the forensic audit): the OLD plan B derived
        // the secret from the COMMIT of the build, and that commit is PUBLIC
        // (it is in the URL of the release) => anybody could compute the
        // secret of the phone.  The old last resort (the clock and the PID)
        // was the same thing.  Now, with no entropy at all, the secret is
        // EMPTY: the patcher refuses to patch and the route of the agent
        // stays closed (FAIL-CLOSED: better no agent than an agent with a
        // public secret).
        let ruta_uuid = "/proc/sys/kernel/random/uuid";
        let uuid = std::fs::read_to_string(ruta_uuid).unwrap_or_default();
        let t: String = uuid
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .take(largo_secreto())
            .collect();
        if t.len() == largo_secreto() {
            t
        } else {
            String::new()
        }
    };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&ruta, format!("{hex}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600));
    }
    hex
}

/// URL destino para el LS, **de la misma longitud** que [`CLOUCODE_URL`].
///
/// `http://127.0.0.1:<puerto>/mda/<15 hex>` → 41 bytes exactos con un
/// puerto de 4 dígitos (21 + 5 + 15), los mismos que la URL original.
pub fn url_destino(puerto: u16) -> String {
    let base = format!("http://127.0.0.1:{puerto}{}/", prefijo_agente());
    let hex = secreto_agente();
    let mut s = format!("{base}{hex}");
    let largo = cloudcode_url().len();
    if s.len() > largo {
        s.truncate(largo);
    } else {
        s.push_str(&"x".repeat(largo - s.len()));
    }
    s
}

/// ¿Esta ruta viene del language server instrumentado (secreto correcto)?
///
/// Si es así, la petición está autenticada por el secreto y hay que
/// **quitar el prefijo** antes de enrutar.
pub fn quitar_prefijo_agente(path: &str) -> Option<String> {
    let p = path.trim();
    let pref = format!("{}/", prefijo_agente());
    let resto = p.strip_prefix(pref.as_str())?;
    // `get(..16)` devuelve None si no hay 16 bytes o si el 16 no cae en un
    // borde de carácter (nada de `split_at`, que entra en pánico).
    let largo = largo_secreto();
    let secreto = resto.get(..largo)?;
    let cola = &resto[largo..];
    if !secreto.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if secreto != secreto_agente() {
        return None;
    }
    if cola.is_empty() {
        return Some("/".to_string());
    }
    // Relleno de 'x' (si el URL quedó corto: el LS añade su ruta detrás).
    let cola = cola.trim_start_matches('x');
    if cola.is_empty() {
        return Some("/".to_string());
    }
    if cola.starts_with('/') || cola.starts_with(':') {
        return Some(cola.to_string());
    }
    None
}

/// Is this route one of the ones that the language server really uses?
///
/// MEASURED (2026-12-06, the forensic audit): the prefix of the agent was a
/// UNIVERSAL password: it skipped the authentication of EVERY route of the
/// cockpit (not only the Gemini ones), so anybody with the secret could call
/// `/api/reparar`, `/api/autorreparar`, `/api/credenciales` or
/// `/api/chat` (which executes root commands) without any token.
///
/// The language server is the ONLY client of the prefix and it only speaks
/// the routes of the proxy (`/v1internal`, `/v1beta`, `/proxy`): that is
/// the whole of the shortcut now.
pub fn es_ruta_del_agente(ruta: &str) -> bool {
    let p = ruta.trim();
    // The route can arrive with a colon instead of a slash (`:v1internal:…`).
    let p = match p.strip_prefix(':') {
        Some(r) => format!("/{r}"),
        None => p.to_string(),
    };
    crate::agyshim::es_ruta_proxy(&p)
}

/// ¿La URL destino conserva la longitud exacta de la original?
pub fn url_destino_valido(puerto: u16) -> bool {
    let u = url_destino(puerto);
    // MEASURED (2026-12-06): with an EMPTY secret (no entropy at all) the
    // patch must NOT be applied: the URL would be a trap and the route of
    // the agent would be open to anybody.
    !secreto_agente().is_empty()
        && u.len() == cloudcode_url().len()
        && u.contains(&secreto_agente())
}

/// Catálogo de modelos en formato Gemini (`GET /v1beta/models`).
///
/// Lo consume el LS de Antigravity cuando su endpoint apunta al gateway
/// (modo "LLM gateway"): la lista **sustituye** a la nativa de Google, así
/// que aquí sale el modelo `megadaemon` y los proveedores del vault.
pub fn catalogo_gemini() -> Value {
    let vault = crate::providers::load_vault();
    let mut models: Vec<Value> = Vec::new();

    models.push(json!({
        "name": "models/megadaemon",
        "version": "1.0",
        "displayName": "MegaDaemon",
        "description": "Canonical gateway of MegaDaemon: it routes to the vault providers with a real fallback.",
        "inputTokenLimit": 1_000_000,
        "outputTokenLimit": 65_536,
        "supportedGenerationMethods": ["generateContent", "countTokens", "streamGenerateContent"],
        "temperature": 0.7,
        "topP": 0.9,
        "topK": 40,
    }));

    for p in vault.providers.iter().filter(|p| p.enabled) {
        models.push(json!({
            "name": format!("models/{}", p.id),
            "version": "1.0",
            "displayName": if p.name.trim().is_empty() { p.id.clone() } else { p.name.clone() },
            "description": format!("MegaDaemon provider: {} ({}).", p.vendor, p.model),
            "inputTokenLimit": 200_000,
            "outputTokenLimit": 32_768,
            "supportedGenerationMethods": ["generateContent", "countTokens", "streamGenerateContent"],
            "temperature": 0.7,
            "topP": 0.9,
            "topK": 40,
        }));
    }

    json!({ "models": models })
}

/// Estado (sólo lectura) de las dos palancas.
pub fn estado() -> Value {
    let ls = ruta_ls();
    let gate = ruta_gate();
    let manifest = ruta_manifest();

    let (occ, parcheado, url_en_disco, sha) = match std::fs::read(&ls) {
        Ok(d) => {
            let original_url = cloudcode_url();
            let original = original_url.as_bytes();
            let occ = d.windows(original.len()).filter(|w| *w == original).count();
            // MEASURED (2026-11-28): el parche puede haberse aplicado con
            // CUALQUIERA de los puertos servidos (8080 o 9090).  Mirar sólo
            // el de por defecto daba "parcheado: false" con el binario
            // parcheado de verdad ⇒ el Web UI no podía ni mostrar el estado.
            let mut parcheado = false;
            let mut url_en_disco: Option<String> = None;
            for p in puertos_servidos() {
                let destino = url_destino(p);
                if d.windows(destino.len()).any(|w| w == destino.as_bytes()) {
                    parcheado = true;
                    url_en_disco = Some(destino);
                    break;
                }
            }
            (occ, parcheado, url_en_disco, Some(sha256_hex(&d)))
        }
        Err(_) => (0, false, None, None),
    };

    let gate_info = match std::fs::read_to_string(&gate) {
        Ok(t) => {
            let condicion = gate_condicion();
            let occ = t.matches(&condicion).count();
            json!({
                "ruta": gate.to_string_lossy(),
                "ocurrencias": occ,
                "parcheado": occ == 0 && t.contains("isGoogleInternal") == false,
                "nota": "patched = the condition `osName===\"linux\"&&k.isGoogleInternal` does not appear any more",
            })
        }
        Err(e) => json!({ "ruta": gate.to_string_lossy(), "error": e.to_string() }),
    };

    let manifest_sha = std::fs::read_to_string(&manifest)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v.get("files")
                .and_then(|f| f.get("bin/liblanguage_server.so"))
                .and_then(|s| s.as_str().map(|s| s.to_string()))
        });

    json!({
        "endpoint": {
            "ruta": ls.to_string_lossy(),
            "ocurrencias_url_original": occ,
            "parcheado": parcheado,
            "url_original": cloudcode_url(),
            "url_destino": url_destino(puerto_gateway()),
            "url_en_disco": url_en_disco,
            "puertos_servidos": puertos_servidos(),
            "puertos_con_listener": puertos_con_listener(),
            "longitud_conservada": url_destino_valido(puerto_gateway()),
            "sha256": sha,
            "sha256_manifesto": manifest_sha,
            "sha256_coincide_manifesto": match (&sha, &manifest_sha) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
        },
        "gate": gate_info,
        "ok": true,
    })
}

/// Plan del parche del binario (no escribe nada).
pub fn plan_endpoint(puerto: u16) -> Value {
    let url = url_destino(puerto);
    // MEASURED (2026-11-28): el aviso del puerto va ANTES de leer el binario:
    // si el LS no está (o no se puede leer) el aviso se perdía, y el
    // puerto muerto era justo lo que había que decir.
    let servido = puerto_servido(puerto);
    let usable = puerto_usable(puerto);
    let aviso = if usable {
        Value::Null
    } else {
        Value::String(error_puerto_muerto(puerto))
    };
    let datos = match std::fs::read(ruta_ls()) {
        Ok(d) => d,
        Err(e) => {
            return json!({
                "ok": false,
                "error": e.to_string(),
                "ruta": ruta_ls().to_string_lossy(),
                "puerto": puerto,
                "puerto_servido": servido,
                "puerto_usable": usable,
                "aviso": aviso,
            });
        }
    };
    let original_url = cloudcode_url();
    let occ = datos
        .windows(original_url.len())
        .filter(|w| *w == original_url.as_bytes())
        .count();
    json!({
        "ok": true,
        "ruta": ruta_ls().to_string_lossy(),
        "ocurrencias": occ,
        "de": original_url,
        "a": url,
        "puerto": puerto,
        "puerto_servido": servido,
        "puerto_usable": usable,
        "aviso": aviso,
        "longitud_original": original_url.len(),
        "longitud_destino": url.len(),
        "conserva_longitud": url.len() == original_url.len(),
        "respaldo": format!("{}.bak-megadaemon", ruta_ls().to_string_lossy()),
        "nota": "the manifest (runtime/manifest.json) is updated with the new sha256",
    })
}

/// Aplica el parche del binario: copia de seguridad + sustitución + manifiesto.
pub fn aplicar_endpoint(puerto: u16, confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    // MEASURED (2026-11-28): aplicar el parche hacia un puerto que nadie
    // escucha deja al agente apuntando a un puerto muerto => la app da
    // ERR_LLM_UNREACHABLE.  Se rechaza ANTES de tocar el binario.
    //
    // Se acepta si lo sirve el daemon (alias) O si hay un listener AHORA
    // (el web bridge del móvil sirve el 8080 hacia el 9090 del daemon).
    if !puerto_usable(puerto) {
        return Err(error_puerto_muerto(puerto));
    }
    if !url_destino_valido(puerto) {
        return Err(format!(
            "url_destino_invalida: {} bytes ({} are needed)",
            url_destino(puerto).len(),
            cloudcode_url().len()
        ));
    }
    let ruta = ruta_ls();
    let respaldo = ruta.with_extension("so.bak-megadaemon");
    let mut datos = std::fs::read(&ruta).map_err(|e| e.to_string())?;
    let destino = url_destino(puerto);
    let original_url = cloudcode_url();
    let antes = original_url.as_bytes();
    let despues = destino.as_bytes();

    let mut pos = 0usize;
    let mut cambios = 0usize;
    while pos + antes.len() <= datos.len() {
        if datos[pos..pos + antes.len()] == *antes {
            datos[pos..pos + antes.len()].copy_from_slice(despues);
            cambios += 1;
            pos += antes.len();
        } else {
            pos += 1;
        }
    }
    if cambios == 0 {
        return Err("sin_cambios: the original URL does not appear (already patched?)".to_string());
    }

    if !respaldo.exists() {
        std::fs::copy(&ruta, &respaldo).map_err(|e| format!("backup: {e}"))?;
        // MEASURED (2026-11-23): la copia la crea ROOT ⇒ si queda dentro del
        // runtime de la app, la app no lo puede borrar al desempaquetar y
        // NO ARRANCA.  Se devuelve al dueño de la app.
        crate::antigravity_clone::devolver_al_dueno_de_la_app(&respaldo);
    }
    std::fs::write(&ruta, &datos).map_err(|e| format!("write: {e}"))?;

    let sha = sha256_hex(&datos);
    let actualizado = actualizar_manifesto(&sha);

    Ok(json!({
        "ok": true,
        "cambios": cambios,
        "ruta": ruta.to_string_lossy(),
        "respaldo": respaldo.to_string_lossy(),
        "sha256_nuevo": sha,
        "manifesto_actualizado": actualizado,
        "url_destino": destino,
    }))
}

/// Actualiza el sha256 del LS en `runtime/manifest.json` (expuesto para
/// que el módulo del "falso" (`antigravity_fake_so`) reutilice ESTA
/// función y no duplique la lógica del manifiesto).
pub fn actualizar_manifesto_publico(sha: &str) -> bool {
    actualizar_manifesto(sha)
}

/// Actualiza el sha256 del LS en el manifiesto del runtime.
///
/// MEASURED (2026-11-23): el manifiesto declara `bin/liblanguage_server.so`,
/// pero tras actualizarse la app el fichero se llama `language_server` y
/// vive en otro directorio.  Si el manifiesto no cuadra, la app **restaura
/// su runtime** y la instrumentación se pierde (y el ciclo vuelve a
/// aplicarla: un bucle).
///
/// Por eso se actualizan TODAS las claves que hablen de «language_server»,
/// además de la del nombre real del fichero.
fn actualizar_manifesto(sha: &str) -> bool {
    let nombre_real = ruta_ls()
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "liblanguage_server.so".to_string());
    let mut alguno = false;
    for ruta in manifiestos() {
        let texto = match std::fs::read_to_string(&ruta) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let mut v: Value = match serde_json::from_str(&texto) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let ok = v
            .get_mut("files")
            .and_then(|f| f.as_object_mut())
            .map(|f| {
                // 1) la clave del nombre real del fichero
                f.insert(format!("bin/{nombre_real}"), Value::String(sha.to_string()));
                // 2) cualquier clave que ya hable del language server
                let claves: Vec<String> = f
                    .keys()
                    .filter(|k| k.contains("language_server"))
                    .cloned()
                    .collect();
                for k in claves {
                    f.insert(k, Value::String(sha.to_string()));
                }
                true
            })
            .unwrap_or(false);
        if ok {
            if let Ok(s) = serde_json::to_string_pretty(&v) {
                let _ = std::fs::write(&ruta, s);
                alguno = true;
            }
        }
    }
    alguno
}

/// Todos los manifiestos de runtime que existen (el de la app actual puede
/// estar en más de un sitio tras actualizarse).
fn manifiestos() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for rel in [
        "runtime/manifest.json",
        "standalone_runtime/manifest.json",
        "agy_standalone/manifest.json",
    ] {
        let p = PathBuf::from(raiz_app()).join(rel);
        if p.exists() {
            out.push(p);
        }
    }
    if out.is_empty() {
        out.push(ruta_manifest());
    }
    out
}

/// Plan del parche del gate de la GUI (no escribe nada).
pub fn plan_gate() -> Value {
    let ruta = ruta_gate();
    match std::fs::read_to_string(&ruta) {
        Ok(t) => {
            let gate = gate_condicion();
            let occ = t.matches(&gate).count();
            json!({
                "ok": true,
                "ruta": ruta.to_string_lossy(),
                "ocurrencias": occ,
                "de": gate,
                "a": "!0",
                "nota": "`!0` is true in JS: it enables the custom models in any binary",
                "riesgo": "web bundle regenerated by the app => it can lose the patch",
            })
        }
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

/// Aplica el parche del gate de la GUI (con respaldo).
pub fn aplicar_gate(confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    let ruta = ruta_gate();
    let respaldo = ruta.with_extension("js.bak-megadaemon");
    let texto = std::fs::read_to_string(&ruta).map_err(|e| e.to_string())?;
    let gate = gate_condicion();
    let occ = texto.matches(&gate).count();
    if occ == 0 {
        return Err("sin_cambios: the gate condition does not appear".to_string());
    }
    let nuevo = texto.replace(&gate, "!0");
    if !respaldo.exists() {
        std::fs::copy(&ruta, &respaldo).map_err(|e| format!("backup: {e}"))?;
        crate::antigravity_clone::devolver_al_dueno_de_la_app(&respaldo);
    }
    std::fs::write(&ruta, nuevo).map_err(|e| format!("write: {e}"))?;
    Ok(json!({
        "ok": true,
        "cambios": occ,
        "ruta": ruta.to_string_lossy(),
        "respaldo": respaldo.to_string_lossy(),
    }))
}

/// Restaura los dos ficheros desde sus respaldos.
pub fn restaurar(confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    let mut restaurados = Vec::new();
    for (orig, bak) in [
        (ruta_ls(), ruta_ls().with_extension("so.bak-megadaemon")),
        (ruta_gate(), ruta_gate().with_extension("js.bak-megadaemon")),
    ] {
        if bak.exists() {
            std::fs::copy(&bak, &orig)
                .map_err(|e| format!("restore {}: {e}", orig.to_string_lossy()))?;
            restaurados.push(orig.to_string_lossy().to_string());
        }
    }
    // Tras restaurar, el sha256 vuelve a ser el original: hay que reponerlo
    // en el manifiesto o la app lo consideraría alterado.
    if let Some(sha) = sha256_de(&ruta_ls()) {
        let _ = actualizar_manifesto(&sha);
    }
    Ok(json!({ "ok": true, "restaurados": restaurados }))
}

/// CLI + MCP: `antigravity_endpoint`.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    if name != "antigravity_endpoint" {
        return None;
    }
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let accion = {
        let a = s("action");
        if a.trim().is_empty() {
            "estado".to_string()
        } else {
            a
        }
    };
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let puerto: u16 = args
        .get("puerto")
        .and_then(|v| v.as_u64())
        .unwrap_or(puerto_gateway() as u64) as u16;

    let v = match accion.as_str() {
        "estado" => estado(),
        "plan" => plan_endpoint(puerto),
        "plan_gate" => plan_gate(),
        "catalogo" => catalogo_gemini(),
        "aplicar" => match aplicar_endpoint(puerto, confirm) {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "aplicar_gate" => match aplicar_gate(confirm) {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "restaurar" => match restaurar(confirm) {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "error": e }),
        },
        _ => json!({
            "ok": false,
            "error": "accion_desconocida",
            "acciones": ["estado", "plan", "plan_gate", "catalogo", "aplicar", "aplicar_gate", "restaurar"],
        }),
    };
    Some(json!({ "tool": "antigravity_endpoint", "accion": accion, "resultado": v }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_prefix_only_skips_the_auth_of_the_proxy_routes() {
        // The routes of the language server: the shortcut works.
        assert!(es_ruta_del_agente("/v1internal:generateContent"));
        assert!(es_ruta_del_agente("/v1internal/loadCodeAssist"));
        assert!(es_ruta_del_agente("/v1beta/models/gemini:generateContent"));
        assert!(es_ruta_del_agente("/proxy/v1internal:generateContent"));
        assert!(es_ruta_del_agente(":v1internal:generateContent"));
        // The cockpit of the phone: the token is required as always.
        assert!(!es_ruta_del_agente("/api/reparar"));
        assert!(!es_ruta_del_agente("/api/autorreparar"));
        assert!(!es_ruta_del_agente("/api/credenciales"));
        assert!(!es_ruta_del_agente("/api/chat"));
        assert!(!es_ruta_del_agente("/"));
    }

    #[test]
    fn url_destino_conserva_longitud() {
        // El prefijo del agente con su secreto ocupa 21 bytes: con un puerto
        // de 4 dígitos la URL encaja EXACTA (42 bytes, como la original). Con
        // 5 dígitos NO cabe el secreto ⇒ `url_destino_valido` lo dice (y el
        // parche se niega, en vez de escribir una URL rota en el binario).
        for p in [9090u16, 8080, 443] {
            assert_eq!(url_destino(p).len(), CLOUCODE_URL.len(), "puerto {p}");
            assert!(url_destino_valido(p), "puerto {p}");
        }
        assert!(
            !url_destino_valido(50999),
            "with 5 digits the secret does not fit"
        );
    }

    #[test]
    fn la_url_del_agente_cabe_exacta_como_la_original() {
        // MEASURED (2026-11-23): la URL original mide 41 bytes; con el
        // prefijo y el secreto hay que llegar EXACTAMENTE a 41 o el parche
        // se rechaza (el binario es ELF: cambiar la longitud lo rompe).
        let u = url_destino(9090);
        assert_eq!(u.len(), CLOUCODE_URL.len(), "{}", u);
        assert_eq!(u.len(), 41);
        assert!(url_destino_valido(9090));
    }

    #[test]
    fn url_destino_apunta_al_gateway() {
        let u = url_destino(9090);
        assert!(u.starts_with("http://127.0.0.1:9090/mda/"), "{}", u);
        assert!(
            u.contains(&secreto_agente()),
            "the URL must carry the secret"
        );
    }

    /// MEASURED (2026-11-23): el LS llama al gateway con el prefijo del
    /// agente; si el secreto no cuadra, la petición NO está autenticada.
    #[test]
    fn el_prefijo_del_agente_autentica_y_se_quita() {
        let sec = secreto_agente();
        let ruta = format!("/mda/{sec}/v1internal:generateContent");
        assert_eq!(
            quitar_prefijo_agente(&ruta),
            Some("/v1internal:generateContent".to_string())
        );
        // Con el relleno de 'x' (puerto de menos dígitos) también vale.
        let ruta_x = format!("/mda/{sec}x/v1internal:streamGenerateContent");
        assert_eq!(
            quitar_prefijo_agente(&ruta_x),
            Some("/v1internal:streamGenerateContent".to_string())
        );
        // Un secreto equivocado NO autentica.
        let falsa = if sec == "0123456789abcde" {
            "0123456789abcde0".to_string()
        } else {
            "0123456789abcde".to_string()
        };
        assert!(quitar_prefijo_agente(&format!("/mda/{falsa}/v1internal:x")).is_none());
        // Y una ruta normal, tampoco.
        assert!(quitar_prefijo_agente("/api/v2/dashboard").is_none());
    }

    #[test]
    fn catalogo_incluye_megadaemon() {
        let c = catalogo_gemini();
        let nombres: Vec<String> = c["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(nombres.contains(&"models/megadaemon".to_string()));
    }

    #[test]
    fn dispatch_rechaza_otros_nombres() {
        assert!(dispatch("otro", &json!({})).is_none());
    }
    #[test]
    fn solo_se_puede_parchear_a_un_puerto_que_el_daemon_escucha() {
        // MEASURED (2026-11-28): el parche se aplico con el 8080 y el daemon no
        // lo escuchaba => la app: ERR_LLM_UNREACHABLE:127.0.0.1:8080.
        assert!(puerto_servido(8080), "8080 is an alias of the cockpit");
        assert!(puerto_servido(9090), "9090 is the main port");
        assert!(!puerto_servido(50999), "with 5 digits the URL does not fit");
        assert!(!puerto_servido(3000), "3000 is not used by the agent");
    }

    #[test]
    fn el_puerto_usable_acepta_el_del_daemon_y_descarta_los_muertos() {
        // MEASURED (2026-11-28, móvil): el 8080 lo sirve el web bridge hacia
        // el 9090 del daemon; si el bridge no esta, lo sirve el daemon con
        // su alias.  Lo que decide es que HAYA listener.
        assert!(puerto_usable(8080), "MegaDaemon serves the 8080");
        assert!(puerto_usable(9090), "MegaDaemon serves the 9090");
        assert!(!puerto_usable(50999), "nobody listens on a weird port");
    }

    #[test]
    fn aplicar_a_un_puerto_muerto_falla_antes_de_tocar_el_binario() {
        // Sin telefono no hay binario: si el guardia de puerto esta antes de
        // leer el fichero, el error es el del puerto y no "no such file".
        let e = aplicar_endpoint(50999, true).unwrap_err();
        assert!(
            e.contains("puerto_muerto"),
            "it must point at the dead port: {}",
            e
        );
        // Y sin confirmar tampoco se toca nada.
        let e2 = aplicar_endpoint(8080, false).unwrap_err();
        assert_eq!(e2, "confirm_required");
    }

    #[test]
    fn el_plan_avisa_del_puerto_muerto() {
        let p = plan_endpoint(50999);
        assert_eq!(
            p.get("puerto_servido").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert!(p
            .get("aviso")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("puerto_muerto"));
    }

    #[test]
    fn el_dispatch_reconoce_las_acciones_del_hook() {
        for accion in [
            "estado",
            "plan",
            "plan_gate",
            "catalogo",
            "aplicar",
            "aplicar_gate",
            "restaurar",
        ] {
            let v = dispatch("antigravity_endpoint", &json!({ "action": accion }))
                .expect("the tool always answers");
            assert_eq!(v.get("accion").and_then(|x| x.as_str()), Some(accion));
            assert!(
                v.get("resultado").is_some(),
                "the result of {} is missing",
                accion
            );
        }
        let v = dispatch("antigravity_endpoint", &json!({ "action": "inventada" })).unwrap();
        assert_eq!(
            v.pointer("/resultado/error").and_then(|x| x.as_str()),
            Some("accion_desconocida")
        );
    }
}
