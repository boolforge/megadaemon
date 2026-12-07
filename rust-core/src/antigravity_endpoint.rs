// ! Endpoint Bridge: Make Antigravity Language Server (LS)
// ! talk **always** to the canonical MegaDaemon, and that the selector of the
//! GUI ofrezca el modelo `megadaemon`.
//!
//! # Qué está medido (móvil S21, `com.agy` 2.11.0, 2026-11-22)
//!
//! 1. `runtime/bin/liblanguage_server.so` (ELF aarch64, 181.358.800 B) contiene
//!    **una** vez la cadena `https://daily-cloudcode-pa.googleapis.com`
// !    (42 B) → is the Cloud Code endpoint. The LS calls
//!    `<base>/v1internal:generateContent` (MEASURED: strings
//!    `/v1internal:generateContent` y `/v1internal:streamGenerateContent`).
//! 2. `web/generated/main.js` contiene la condición del selector de modelos:
//!    `osName==="linux"&&k.isGoogleInternal` ⇒ en Android los modelos
//!    personalizados se marcan `disabled=true` y **la GUI no los ofrece**
//!    (aunque el BYOM esté registrado en `antigravity_state.pbtxt`).
//!
// ! # External reference
//!
//! Proyecto `vahapogut/antigravity-add-model` (Apache-2.0), encontrado en el
//! móvil en `/data/user/0/com.agy/files/antigravity-add-model`. Hace lo mismo
// ! than here but with **your** proxy:
//!   - `scripts/language-server-binary-patch.mjs`: sustituye la URL de Cloud
//!     Code por `http://localhost:50999/v1internal/xxxxxxx` (42 B ⇒ el
// !     replacement **preserves the length**, so it works for any OS).
//!   - `scripts/ide.mjs`: el IDE lee el ajuste oculto
//!     `jetski.cloudCodeUrl` y lo inyecta como `CLOUD_CODE_URL` (o
//!     `AGY_LLM_GATEWAY_URL`, que **sustituye la lista de modelos** nativa).
//!
// ! This proxy is not reimplemented here: the **canonical gateway** of the
//! MegaDaemon (dialecto Gemini ya implementado en `llm_gateway.rs`), de modo
// ! that there is no third inference engine.
//!
// ! # Rules
//!
//! * Todo parche es **reversible**: copia `.bak-megadaemon` antes de tocar.
// ! * The binary patch **preserves the length** ⇒ does not change the layout
// !   of the ELF and the sha256 of the manifest is updated afterwards.
//! * Nada se escribe sin `confirm=true` (MCP) / `--confirm` (CLI).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// / Cloud Code endpoint present in the Antigravity LS (42 bytes).
pub const CLOUCODE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";

// / Condition that the GUI uses to enable custom models.
pub const GATE_CONDICION: &str = "osName===\"linux\"&&k.isGoogleInternal";

// / Default port of the MegaDaemon gateway (cockpit) on the mobile.
pub const PUERTO_GATEWAY: u16 = 9090;

// / Ports that the daemon **actually listens on** (main + alias).
///
// / MEASURED (2026-11-28, boss capture on mobile): the patch of the
// / language server was applied with port **8080** and the daemon **was not
// / listened** there ⇒ the Antigravity app responded
/// `ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8080: Connection
/// refused (os error 111)` y el modelo no llegaba nunca.
///
/// 8080 es un **alias** del cockpit (ver `cockpit_server::ALIAS_PORTS`):
// / serves the SAME instance, so the Gemini dialect routes (which
// / in loopback they are token-free) they respond there the same as in 9090.
pub const PUERTOS_SERVIDOS: &[u16] = &[8080, 9090];

// / The endpoint of Cloud Code inside the language server.
///
// / MEASURED (2026-12-04): the endpoint, the condition of the GUI and the
// / ports of the daemon were constants; now the configuration decides them.
pub fn cloudcode_url() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_url", CLOUCODE_URL)
}

// / The condition that the GUI uses to enable the custom models.
pub fn gate_condicion() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_gate", GATE_CONDICION)
}

// / The port of the gateway of the daemon on the phone.
pub fn puerto_gateway() -> u16 {
    crate::effective_config::u64_de("instrumentacion_agy.endpoint_puerto", PUERTO_GATEWAY as u64)
        .min(65535) as u16
}

// / The ports that the daemon really serves (the main one and its aliases).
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

// / The root of the data of the app on the phone.
pub fn raiz_app() -> String {
    crate::effective_config::string_de("instrumentacion_agy.endpoint_raiz_app", RAIZ_APP)
}

// / The candidates of the binary of the language server.
pub fn candidatas_ls() -> Vec<String> {
    let v = crate::effective_config::vector_de("instrumentacion_agy.endpoint_candidatas_ls")
        .unwrap_or_default();
    if v.is_empty() {
        CANDIDATAS_LS.iter().map(|s| s.to_string()).collect()
    } else {
        v
    }
}

// / The length of the local secret of the agent (hex characters).
pub fn largo_secreto() -> usize {
    crate::effective_config::u64_de("seguridad.agy_largo_secreto", LARGO_SECRETO as u64) as usize
}

// / The prefix of the route that the language server uses to reach the gateway.
pub fn prefijo_agente() -> String {
    crate::effective_config::string_de("protocolos.agy_prefijo_agente", PREFIJO_AGENTE)
}

// / The file (0600) where the local secret of the agent lives.
pub fn fichero_secreto() -> String {
    crate::effective_config::string_de("seguridad.agy_fichero_secreto", "agy_proxy.secret")
}

// / Is the daemon listening on that port?
pub fn puerto_servido(p: u16) -> bool {
    puertos_servidos().contains(&p)
}

/// ¿Hay **algo** escuchando en `127.0.0.1:p` AHORA?
///
// / MEASURED (2026-11-28, mobile telemetry): 8080 is served by **web
/// bridge** (`web_bridge.py`, un proceso de Termux) que reenvía al 9090 del
// /daemon; and if the bridge is not there, it is served by the daemon itself with its alias.
// / That is: "daemon port" and "port with listener" are NOT the same, and
// / what decides whether the agent reaches the model is that there **is** someone
// / listening.
pub fn puerto_con_listener(p: u16) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = SocketAddr::from(([127, 0, 0, 1], p));
    TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
}

// / Does it make sense to patch the language server to this port?
///
// /* served by daemon (alias or main) ⇒ yes; either
// /* there is someone listening right now (the mobile web bridge).
///
// /MEASURED (2026-11-28): patching to a port without a listener leaves the agent
/// apuntando a un puerto muerto ⇒ `ERR_LLM_UNREACHABLE:127.0.0.1:8080`.
pub fn puerto_usable(p: u16) -> bool {
    puerto_servido(p) || puerto_con_listener(p)
}

// / Ports with listener right now (for Web UI).
pub fn puertos_con_listener() -> Vec<u16> {
    let mut out: Vec<u16> = puertos_servidos()
        .into_iter()
        .filter(|p| puerto_con_listener(*p))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

// / Error text when patching to a port that no one is listening to.
fn error_puerto_muerto(p: u16) -> String {
    format!(
        "puerto_muerto: MegaDaemon does not listen on {} (it serves {:?}). \
         If the agent points at a port without a listener, the app gives \
         ERR_LLM_UNREACHABLE and the model never arrives.",
        p,
        puertos_servidos()
    )
}

// / Root of the app data on the mobile.
pub const RAIZ_APP: &str = "/data/user/0/com.agy/files";

fn sha256_hex(datos: &[u8]) -> String {
    crate::self_update::sha256_hex(datos)
}

fn sha256_de(p: &Path) -> Option<String> {
    let datos = std::fs::read(p).ok()?;
    Some(sha256_hex(&datos))
}

// / Language server binary candidates.
///
// / MEASURED (2026-11-23): the route was HARDCODED and Antigravity, at
/// actualizarse, movió su runtime: el `.so` ya no está en
/// `runtime/bin/liblanguage_server.so` sino en
/// `standalone_runtime/bin/language_server`, y en `agy_standalone/bin` hay
// / a **broken symlink** to the old path.  With the fixed route, the
// /instrumentation failed with "No such file or directory" and user
// / I saw that "nothing was happening."
const CANDIDATAS_LS: &[&str] = &[
    "runtime/bin/liblanguage_server.so",
    "standalone_runtime/bin/liblanguage_server.so",
    "standalone_runtime/bin/language_server",
    "agy_standalone/bin/liblanguage_server.so",
    "agy_standalone/bin/language_server",
];

// / Language server binary path.
///
// / Known candidates are tested and, if none exist, **discovered**
// / in the app tree (with limited and cached budget: the app tree
// / the app is huge).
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

// / Discovery cache (searching the app tree is not free).
static LS_DESCUBIERTO: OnceLock<Option<PathBuf>> = OnceLock::new();

// / Search for the language server in the app tree (limited depth).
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
            // Giant directories that have nothing to do with it are ignored.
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
            // The actual language server is ~180 MB: a symlink or stub will not
            // serves.  With equal size, the most recent wins.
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

// / Runtime manifest path (sha256 per file).
///
// / Also with candidates: the manifest goes together with the runtime and this is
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

// / Web bundle path that decides if custom models are offered.
pub fn ruta_gate() -> PathBuf {
    PathBuf::from(raiz_app()).join("web/generated/main.js")
}

// / Agent local secret length (hex).
///
/// MEASURED (2026-11-23): la URL original (`https://daily-cloudcode-pa.googleapis.com`)
// / measures **41** bytes, not 42 ⇒ with the prefix "/mda/" (5) the secret must
// / measure 15 (21 + 5 + 15 = 41) or the URL does not fit and the patch is rejected.
pub const LARGO_SECRETO: usize = 15;

// / Prefix of the route that the **language server** uses to talk to the
/// gateway.
///
/// MEASURED (2026-11-23): con el prefijo anterior (`/v1internal/xxxx…`) las
// / requests from LS to the gateway ended in **403 "header missing
// /X-Seere-Auth-Token»**: The LS does not carry our session token (it cannot
// / know it) and the gate rejected it before reaching the shim ⇒ the app does not
// / could use the MegaDaemon model.
///
/// Ahora el prefijo lleva un **secreto local**: `/mda/<16 hex>`.  El
// / daemon validates the secret, considers the request authenticated and removes the
// / prefix for the shim to route it like a normal Gemini request.
/// El secreto vive en `<state>/agy_proxy.secret` (0600) y en el binario
// / from the app (which only the app and root read) ⇒ the public tunnel cannot
// /guess it.
pub const PREFIJO_AGENTE: &str = "/mda";

// / Agent proxy local secret (15 hex, 0600, stable).
///
// / Created the first time and does not change: if it changed, the patched binary
// / would stop validating (and the 181 MB would have to be re-patched).
pub fn secreto_agente() -> String {
    // Cache: it is consulted in EVERY request from the agent (the gate calls it) and
    // The file is 16 bytes: it is not necessary to read it every time.
    //
    // MEASURED (2026-11-23): con `get` + `set` dos hilos podían inicializar a
    // at the same time and obtain **DIFFERENT secrets** (plan B used the watch) ⇒ the
    // Patched URL and gate secret did not match (and the file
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
    // 8 bytes of /dev/urandom in hexadecimal (16 characters).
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
        // Plan B (without /dev/urandom): the kernel UUID (Linux and Android
        // tienen) => 32 hex de verdad aleatorios.
        //
        // MEASURED (2026-12-06, the forensic audit): the OLD plan B derived
        // the secret from the COMMIT of the build, and that commit is PUBLIC
        // (it is in the URL of the release) => anybody could compute the
        // secret of the phone.  The old last resort (the clock and the PID)
        // it was the same thing.  Now, with no entropy at all, the secret is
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
// /port 4 digits (21 + 5 + 15), the same as the original URL.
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

// / Does this path come from the instrumented language server (correct secret)?
///
// / If so, the request is authenticated by the secret and must be
// / **remove prefix** before routing.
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
    // Padding 'x' (if the URL was short: the LS adds its path after it).
    let cola = cola.trim_start_matches('x');
    if cola.is_empty() {
        return Some("/".to_string());
    }
    if cola.starts_with('/') || cola.starts_with(':') {
        return Some(cola.to_string());
    }
    None
}

// / Is this route one of the ones that the language server really uses?
///
// / MEASURED (2026-12-06, the forensic audit): the prefix of the agent was a
// / UNIVERSAL password: it skipped the authentication of EVERY route of the
// / cockpit (not only the Gemini ones), so anybody with the secret could call
/// `/api/reparar`, `/api/autorreparar`, `/api/credenciales` or
/// `/api/chat` (which executes root commands) without any token.
///
// / The language server is the ONLY client of the prefix and it only speaks
/// the routes of the proxy (`/v1internal`, `/v1beta`, `/proxy`): that is
// / the whole of the shortcut now.
pub fn es_ruta_del_agente(ruta: &str) -> bool {
    let p = ruta.trim();
    // The route can arrive with a colon instead of a slash (`:v1internal:…`).
    let p = match p.strip_prefix(':') {
        Some(r) => format!("/{r}"),
        None => p.to_string(),
    };
    crate::agyshim::es_ruta_proxy(&p)
}

// / Does the destination URL retain the exact length of the original?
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
// / Consumed by Antigravity LS when your endpoint points to the gateway
// / ("LLM gateway" mode): the list **replaces** the native Google one, like this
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

// / Status (read only) of the two levers.
pub fn estado() -> Value {
    let ls = ruta_ls();
    let gate = ruta_gate();
    let manifest = ruta_manifest();

    let (occ, parcheado, url_en_disco, sha) = match std::fs::read(&ls) {
        Ok(d) => {
            let original_url = cloudcode_url();
            let original = original_url.as_bytes();
            let occ = d.windows(original.len()).filter(|w| *w == original).count();
            // MEASURED (2026-11-28): The patch may have been applied with
            // ANY of the ports served (8080 or 9090).  just look
            // the default one gave "patched: false" with the binary
            // really patched ⇒ the Web UI couldn't even show the status.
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

// / Binary patch plan (does not write anything).
pub fn plan_endpoint(puerto: u16) -> Value {
    let url = url_destino(puerto);
    // MEASURED (2026-11-28): port warning goes BEFORE reading the binary:
    // if the LS is not there (or cannot be read) the warning was lost, and the
    // dead port was just the thing to say.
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

// / Applies binary patch: backup + replace + manifest.
pub fn aplicar_endpoint(puerto: u16, confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    // MEASURED (2026-11-28): apply the patch to a port that no one
    // escucha deja al agente apuntando a un puerto muerto => la app da
    // ERR_LLM_UNREACHABLE.  It is rejected BEFORE touching the binary.
    //
    // Accepted if served by the daemon (alias) OR if there is a listener NOW
    // (the mobile web bridge serves the 8080 to the 9090 of the daemon).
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
        // MEASURED (2026-11-23): the copy is created by ROOT ⇒ if it is within the
        // runtime of the app, the app cannot delete it when unpacking and
        // DOES NOT START.  It is returned to the owner of the app.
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
// /function and don't duplicate the manifest logic).
pub fn actualizar_manifesto_publico(sha: &str) -> bool {
    actualizar_manifesto(sha)
}

// / Update the LS sha256 in the runtime manifest.
///
/// MEASURED (2026-11-23): el manifiesto declara `bin/liblanguage_server.so`,
/// pero tras actualizarse la app el fichero se llama `language_server` y
// / lives in another directory.  If the manifest does not match, the app **restores
// / its runtime** and the instrumentation is lost (and the loop starts again
// / apply it: a loop).
///
// / That is why ALL the keys that talk about "language_server" are updated,
// / in addition to the actual name of the file.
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
                // 1) the key of the real name of the file
                f.insert(format!("bin/{nombre_real}"), Value::String(sha.to_string()));
                // 2) any key that already speaks of the language server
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

// / All runtime manifests that exist (the one for the current app can
// / be in more than one place after updating).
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

// / GUI gate patch plan (writes nothing).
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

// / Applies GUI gate patch (with backup).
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

// / Restore the two files from their backups.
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
    // After restoring, the sha256 is the original again: it must be replaced
    // in the manifest or the app I would consider it altered.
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

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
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

    # [test]
    fn url_destino_conserva_longitud() {
        // The agent prefix with its secret occupies 21 bytes: with one port
        // of 4 digits the URL fits EXACTLY (42 bytes, like the original). With
        // 5 dígitos NO cabe el secreto ⇒ `url_destino_valido` lo dice (y el
        // patch refuses, instead writing a broken URL to the binary).
        for p in [9090u16, 8080, 443] {
            assert_eq!(url_destino(p).len(), CLOUCODE_URL.len(), "puerto {p}");
            assert!(url_destino_valido(p), "puerto {p}");
        }
        assert!(
            !url_destino_valido(50999),
            "with 5 digits the secret does not fit"
        );
    }

    # [test]
    fn la_url_del_agente_cabe_exacta_como_la_original() {
        // MEASURED (2026-11-23): The original URL is 41 bytes; with the
        // prefix and the secret you have to reach EXACTLY 41 or the patch
        // is rejected (the binary is ELF: changing the length breaks it).
        let u = url_destino(9090);
        assert_eq!(u.len(), CLOUCODE_URL.len(), "{}", u);
        assert_eq!(u.len(), 41);
        assert!(url_destino_valido(9090));
    }

    # [test]
    fn url_destino_apunta_al_gateway() {
        let u = url_destino(9090);
        assert!(u.starts_with("http://127.0.0.1:9090/mda/"), "{}", u);
        assert!(
            u.contains(&secreto_agente()),
            "the URL must carry the secret"
        );
    }

    // / MEASURED (2026-11-23): the LS calls the gateway with the prefix of the
    // / agent; If the secret does not match, the request is NOT authenticated.
    # [test]
    fn el_prefijo_del_agente_autentica_y_se_quita() {
        let sec = secreto_agente();
        let ruta = format!("/mda/{sec}/v1internal:generateContent");
        assert_eq!(
            quitar_prefijo_agente(&ruta),
            Some("/v1internal:generateContent".to_string())
        );
        // With the padding of 'x' (port with fewer digits) it is also valid.
        let ruta_x = format!("/mda/{sec}x/v1internal:streamGenerateContent");
        assert_eq!(
            quitar_prefijo_agente(&ruta_x),
            Some("/v1internal:streamGenerateContent".to_string())
        );
        // A wrong secret does NOT authenticate.
        let falsa = if sec == "0123456789abcde" {
            "0123456789abcde0".to_string()
        } else {
            "0123456789abcde".to_string()
        };
        assert!(quitar_prefijo_agente(&format!("/mda/{falsa}/v1internal:x")).is_none());
        // And a normal route, either.
        assert!(quitar_prefijo_agente("/api/v2/dashboard").is_none());
    }

    # [test]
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

    # [test]
    fn dispatch_rechaza_otros_nombres() {
        assert!(dispatch("otro", &json!({})).is_none());
    }
    # [test]
    fn solo_se_puede_parchear_a_un_puerto_que_el_daemon_escucha() {
        // MEASURED (2026-11-28): the patch was applied with the 8080 and the daemon did not
        // lo escuchaba => la app: ERR_LLM_UNREACHABLE:127.0.0.1:8080.
        assert!(puerto_servido(8080), "8080 is an alias of the cockpit");
        assert!(puerto_servido(9090), "9090 is the main port");
        assert!(!puerto_servido(50999), "with 5 digits the URL does not fit");
        assert!(!puerto_servido(3000), "3000 is not used by the agent");
    }

    # [test]
    fn el_puerto_usable_acepta_el_del_daemon_y_descarta_los_muertos() {
        // MEASURED (2026-11-28, mobile): 8080 is served by the web bridge to
        // daemon 9090; If the bridge is not there, the daemon serves it with
        // his alias.  What decides is that there IS a listener.
        assert!(puerto_usable(8080), "MegaDaemon serves the 8080");
        assert!(puerto_usable(9090), "MegaDaemon serves the 9090");
        assert!(!puerto_usable(50999), "nobody listens on a weird port");
    }

    # [test]
    fn aplicar_a_un_puerto_muerto_falla_antes_de_tocar_el_binario() {
        // Without a phone there is no binary: if the port guard is before
        // read the file, the error is the port error and not "no such file".
        let e = aplicar_endpoint(50999, true).unwrap_err();
        assert!(
            e.contains("puerto_muerto"),
            "it must point at the dead port: {}",
            e
        );
        // And without confirming nothing is touched either.
        let e2 = aplicar_endpoint(8080, false).unwrap_err();
        assert_eq!(e2, "confirm_required");
    }

    # [test]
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

    # [test]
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
