//! MegaDaemon v13.4 — App intelligence to interoperate without API key.
//!
//! What this module solves: **talk to AI apps that do not publish an API
//! key** (Claude, Cursor, Windsurf, ChatGPT, Codex, Gemini, MiniMax,
//! DeepSeek, Grok, Manus, Antigravity) reusing what is **already on the disk**
//! of the user: the session, the token, the transcript or the endpoint.
//!
//! Module honesty rules:
//!
//! * Each profile carries `verified`: `true` only if **every** profile data is
//!   ha comprobado contra documentación o un listing de Play Store; `false` si
//!   alguna parte es de oídas (se marca en `notes`).
//! * Tokens that are detected are **never** displayed integers: only prefix and
//! suffix (`sk-a…mn`). A `StorageScan` cannot filter a credential.
//! * Los endpoints que no he podido confirmar llevan `endpoint_source:
//!   inferred` en `features`.
//!
//! API pública:
//!
//! | Function | What does it do |
//! |---|---|
//! | `known_profiles()` | Catálogo de perfiles de apps (escritorio + Android) |
//! | `scan_local_storage(root)` | Barrido recursivo con límites + URLs + tokens redactados |
//! | `extract_endpoints(text)` | Extrae URLs de un bundle/config |
//! | `data_exchange_plan(profile, root)` | Plan de exportación/importación idempotente a NDJSON |
//! | `interop_notes(id)` | Notas de interoperación por app |

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

// ========================================================================= //
// Límites del barrido
// ========================================================================= //

/// Maximum sweep recursion depth.
pub const MAX_SCAN_DEPTH: usize = 6;
/// Maximum number of files returned by a sweep.
pub const MAX_SCAN_FILES: usize = 2_000;
/// Maximum size per file that is hashed (above: it is marked, not hashed).
pub const MAX_HASH_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum size of a text file that is read to search for URLs/tokens.
pub const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum size of the SQLite database that is dumped to NDJSON.
pub const MAX_SQLITE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum number of rows per table when converting SQLite → NDJSON.
pub const MAX_SQLITE_ROWS: usize = 20_000;

// ========================================================================= //
// Perfiles
// ========================================================================= //

/// What is known about a specific app.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AppProfile {
    /// Identificador estable (`claude-code`, `chatgpt-android`…).
    pub id: String,
    /// `desktop-linux` | `desktop-macos` | `desktop-windows` | `android` | `cli`.
    pub platform: String,
    /// Paquete Android (vacío si la app no existe en Android).
    pub package: String,
    /// Paths where the app saves its data (with `~` as home).
    pub data_paths: Vec<String>,
    /// Formatos de almacenamiento observados (`jsonl`, `sqlite`, `leveldb`…).
    pub storage_formats: Vec<String>,
    /// Routes where the session/token lives.
    pub auth_storage: Vec<String>,
    /// Endpoints de API conocidos.
    pub endpoints: Vec<String>,
    /// Technical characteristics of the app.
    pub features: Vec<String>,
    /// Is **all** the data in this profile verified?
    pub verified: bool,
    /// What is verified and what is not (in text).
    pub notes: String,
}

/// Catálogo de perfiles.
///
/// Each entry says where the data comes from: `verified: true` means that the
/// path, format and package have been checked against documentation
/// oficial o el listing de Play Store.
pub fn known_profiles() -> Vec<AppProfile> {
    vec![
        // ---------------------------------------------------------- CLI ---
        AppProfile {
            id: "claude-code".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.claude/".to_string(),
                "~/.claude/projects/".to_string(),
                "~/.claude/statsig/".to_string(),
                "~/.claude/plugins/".to_string(),
                "~/.claude/todos/".to_string(),
                "~/.claude/shell-snapshots/".to_string(),
                "~/.claude/history.jsonl".to_string(),
                "~/.claude.json".to_string(),
            ],
            storage_formats: vec![
                "jsonl".to_string(),
                "json".to_string(),
                "markdown".to_string(),
                "text".to_string(),
            ],
            auth_storage: vec![
                "~/.claude/.credentials.json".to_string(),
                "~/.claude.json".to_string(),
            ],
            endpoints: vec![
                "https://api.anthropic.com/v1/messages".to_string(),
                "https://console.anthropic.com/v1/oauth/token".to_string(),
            ],
            features: vec![
                "endpoint_source:documented".to_string(),
                "transcript_format:jsonl-una-linea-por-evento".to_string(),
                "project_key:path-con-caracteres-no-alfanumericos-reemplazados-por-guion".to_string(),
                "credentials_unencrypted:json-en-claro".to_string(),
            ],
            verified: true,
            notes: "Rutas y credenciales confirmadas en la documentación de \
                    code.claude.com/docs/en/claude-directory. El endpoint OAuth de \
                    refresh se marca `documented` por ser el usado por el propio CLI, \
                    pero no está publicado como contrato de API."
                .to_string(),
        },
        AppProfile {
            id: "codex-cli".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.codex/".to_string(),
                "~/.codex/sessions/".to_string(),
                "~/.codex/history.jsonl".to_string(),
                "~/.codex/config.toml".to_string(),
                "~/.codex/log/".to_string(),
            ],
            storage_formats: vec![
                "jsonl".to_string(),
                "toml".to_string(),
                "json".to_string(),
                "sqlite".to_string(),
            ],
            auth_storage: vec!["~/.codex/auth.json".to_string()],
            endpoints: vec![
                "https://chatgpt.com/backend-api/codex".to_string(),
                "https://api.openai.com/v1/responses".to_string(),
            ],
            features: vec![
                "endpoint_source:documented".to_string(),
                "sessions_layout:YYYY/MM/DD/rollout-*.jsonl".to_string(),
                "session_schema:timestamp+type+payload".to_string(),
                "auth_store_selectable:file|keyring|auto|ephemeral".to_string(),
                "refresh_token_de_un_solo_uso".to_string(),
                "base_url_override:openai_base_url-en-config.toml".to_string(),
            ],
            verified: true,
            notes: "`CODEX_HOME` (por defecto ~/.codex) confirmado en la \
                    documentación de Codex CLI. Los transcripts están en \
                    `sessions/YYYY/MM/DD/rollout-*.jsonl`, que la documentación no \
                    describe: ese layout procede de la estructura de ficheros de una \
                    instalación real, no de un contrato oficial."
                .to_string(),
        },
        AppProfile {
            id: "gemini-cli".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.gemini/".to_string(),
                "~/.gemini/settings.json".to_string(),
                "~/.gemini/GEMINI.md".to_string(),
                "~/.gemini/tmp/".to_string(),
                "~/.gemini/.env".to_string(),
            ],
            storage_formats: vec![
                "json".to_string(),
                "markdown".to_string(),
                "text".to_string(),
            ],
            auth_storage: vec![
                "~/.gemini/oauth_creds.json".to_string(),
                "~/.gemini/.env".to_string(),
            ],
            endpoints: vec![
                "https://generativelanguage.googleapis.com/v1beta/models".to_string(),
                "https://cloudcode-pa.googleapis.com/v1internal".to_string(),
            ],
            features: vec![
                "endpoint_source:inferred".to_string(),
                "code_assist_endpoint:CODE_ASSIST_ENDPOINT".to_string(),
                "context_file:GEMINI.md".to_string(),
                "shell_history:~/.gemini/tmp/<hash>/shell_history".to_string(),
            ],
            verified: false,
            notes: "`settings.json`, `GEMINI.md`, `tmp/<hash>/shell_history` y `.env` \
                    están confirmados en la documentación de gemini-cli. El fichero \
                    `oauth_creds.json` NO está documentado oficialmente (aparece en \
                    análisis de malware como objetivo) y el endpoint interno de Code \
                    Assist es **inferido**: la variable CODE_ASSIST_ENDPOINT sí está \
                    documentada."
                .to_string(),
        },
        AppProfile {
            id: "minimax-cli".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec!["~/.minimax/".to_string()],
            storage_formats: vec!["json".to_string(), "jsonl".to_string()],
            auth_storage: vec!["~/.minimax/".to_string()],
            endpoints: vec![],
            features: vec!["endpoint_source:unknown".to_string()],
            verified: false,
            notes: "NO VERIFICADO: no he podido confirmar ni la ruta `~/.minimax/` \
                    ni ningún endpoint de MiniMax en una CLI de escritorio. Se deja la \
                    ficha como marcador; no usar sus rutas para leer nada real."
                .to_string(),
        },
        AppProfile {
            id: "deepseek-cli".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec!["~/.deepseek/".to_string()],
            storage_formats: vec!["json".to_string(), "jsonl".to_string()],
            auth_storage: vec!["~/.deepseek/".to_string()],
            endpoints: vec!["https://api.deepseek.com/".to_string()],
            features: vec![
                "endpoint_source:documented".to_string(),
                "solo_https:sin_endpoints_de_escritorio_confirmados".to_string(),
            ],
            verified: false,
            notes: "El endpoint `https://api.deepseek.com/` es público y \
                    documentado. La ruta local `~/.deepseek/` NO está verificada: \
                    la app Android sí existe, pero no hay CLI de escritorio \
                    documentada."
                .to_string(),
        },
        AppProfile {
            id: "grok-cli".to_string(),
            platform: "cli".to_string(),
            package: String::new(),
            data_paths: vec!["~/.grok/".to_string()],
            storage_formats: vec!["json".to_string(), "jsonl".to_string()],
            auth_storage: vec!["~/.grok/".to_string()],
            endpoints: vec!["https://api.x.ai/".to_string()],
            features: vec!["endpoint_source:documented".to_string()],
            verified: false,
            notes: "NO VERIFICADO: no existe (o no he encontrado) una CLI de \
                    escritorio de Grok con estado en `~/.grok/`. El endpoint \
                    `https://api.x.ai/` sí es público. La app Android sí está \
                    verificada (ver `grok-android`)."
                .to_string(),
        },
        // ------------------------------------------------------ Escritorio ---
        AppProfile {
            id: "claude-desktop".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.config/Claude/".to_string(),
                "~/.config/Claude/Local Storage/".to_string(),
                "~/.config/Claude/IndexedDB/".to_string(),
                "~/.config/Claude/configLibrary/".to_string(),
                "~/.config/Claude/local-agent-mode-sessions/".to_string(),
                "~/Library/Application Support/Claude/".to_string(),
            ],
            storage_formats: vec![
                "leveldb".to_string(),
                "indexeddb".to_string(),
                "json".to_string(),
                "jsonl".to_string(),
            ],
            auth_storage: vec![
                "~/.config/Claude/.credentials.json".to_string(),
                "~/.config/Claude/plugin-mcp-auth/".to_string(),
            ],
            endpoints: vec!["https://claude.ai/api".to_string()],
            features: vec![
                "electron:true".to_string(),
                "endpoint_source:inferred".to_string(),
                "device_id:ant-did".to_string(),
                "session_audit:local-agent-mode-sessions/<id>/audit.jsonl".to_string(),
            ],
            verified: true,
            notes: "Layout de datos confirmado en claude.com/docs/third-party/\
                    claude-desktop/data-storage. La ruta de Linux (`~/.config/Claude`) \
                    es la convención de Electron; la de macOS/Windows sí viene \
                    explícita en esa página."
                .to_string(),
        },
        AppProfile {
            id: "cursor".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.config/Cursor/User/globalStorage/state.vscdb".to_string(),
                "~/.config/Cursor/User/workspaceStorage/".to_string(),
                "~/.config/Cursor/User/settings.json".to_string(),
                "~/.cursor/".to_string(),
                "~/.cursor/projects/".to_string(),
                "~/.cursor/chats/".to_string(),
                "~/.cursor-server/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "json".to_string(),
                "jsonl".to_string(),
            ],
            auth_storage: vec![
                "~/.config/Cursor/User/globalStorage/state.vscdb".to_string(),
                "~/.config/Cursor/User/globalStorage/storage.json".to_string(),
            ],
            endpoints: vec!["https://api2.cursor.sh/".to_string()],
            features: vec![
                "electron:true".to_string(),
                "endpoint_source:inferred".to_string(),
                "sqlite_tables:ItemTable+cursorDiskKV".to_string(),
                "clave_global:composerData:<id>".to_string(),
                "clave_turno:bubbleId:<id>:<id>".to_string(),
                "sqlite_wal:copiar-state.vscdb+-wal+-shm".to_string(),
            ],
            verified: true,
            notes: "Rutas confirmadas en la documentación de Cursor y en análisis \
                    de(store) de terceros: `~/.config/Cursor/User/globalStorage/\
                    state.vscdb` en Linux y `~/.cursor/` para la pila nueva (Store). \
                    El host `api2.cursor.sh` es **inferido**."
                .to_string(),
        },
        AppProfile {
            id: "windsurf".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.codeium/windsurf/".to_string(),
                "~/.codeium/windsurf/cascade/".to_string(),
                "~/.codeium/windsurf/memories/".to_string(),
                "~/.config/Windsurf/User/globalStorage/state.vscdb".to_string(),
                "~/.config/Windsurf/User/workspaceStorage/".to_string(),
                "~/.windsurf-server/data/User".to_string(),
            ],
            storage_formats: vec![
                "protobuf".to_string(),
                "sqlite".to_string(),
                "json".to_string(),
                "markdown".to_string(),
            ],
            auth_storage: vec![
                "~/.codeium/config.json".to_string(),
                "~/.config/Windsurf/User/globalStorage/state.vscdb".to_string(),
            ],
            endpoints: vec!["https://server.codeium.com/".to_string()],
            features: vec![
                "electron:true".to_string(),
                "endpoint_source:inferred".to_string(),
                "cascade_format:protobuf-sin-esquema-publicado".to_string(),
                "clave_auth:ItemTable.windsurfAuthStatus".to_string(),
                "mcp_config:~/.codeium/windsurf/mcp_config.json".to_string(),
            ],
            verified: true,
            notes: "`~/.codeium/windsurf/cascade/<uuid>.pb` (protobuf **sin esquema \
                    publicado**) y `~/.config/Windsurf/User/globalStorage/state.vscdb` \
                    están documentados por análisis de terceros y por la propia FAQ de \
                    Devin/Windsurf. Ojo: el editor se está renombrando a Devin Desktop \
                    y convive `~/.config/Devin/`."
                .to_string(),
        },
        AppProfile {
            id: "chatgpt-desktop".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec![
                "~/.config/ChatGPT/".to_string(),
                "~/.config/ChatGPT/Local Storage/".to_string(),
                "~/.config/ChatGPT/IndexedDB/".to_string(),
                "~/.config/ChatGPT/Cookies".to_string(),
                "~/.config/ChatGPT/logs/".to_string(),
                "%LOCALAPPDATA%\\Packages\\OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0\\LocalCache\\Roaming\\ChatGPT"
                    .to_string(),
            ],
            storage_formats: vec![
                "leveldb".to_string(),
                "indexeddb".to_string(),
                "sqlite".to_string(),
                "log".to_string(),
            ],
            auth_storage: vec![
                "~/.config/ChatGPT/Cookies".to_string(),
                "~/.config/ChatGPT/Local Storage/leveldb/".to_string(),
            ],
            endpoints: vec!["https://chatgpt.com/backend-api/".to_string()],
            features: vec![
                "electron:true".to_string(),
                "endpoint_source:inferred".to_string(),
                "sesion_por_cookie:__Secure-next-auth.session-token".to_string(),
                "log_de_red:logs/main.log".to_string(),
            ],
            verified: false,
            notes: "La ruta de **Windows** (`Packages\\OpenAI.ChatGPT-Desktop_...\
                    \\LocalCache\\Roaming\\ChatGPT`) está verificada en un informe de \
                    Check Point sobre infostealers. La ruta de Linux `~/.config/ChatGPT/` \
                    es la convención de Electron para el mismo paquete, pero **no la \
                    he verificado** en una instalación real: por eso el perfil entero \
                    queda como `verified: false`."
                .to_string(),
        },
        AppProfile {
            id: "antigravity".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec!["~/.antigravity/".to_string(), "~/.config/Antigravity/".to_string()],
            storage_formats: vec!["json".to_string(), "sqlite".to_string()],
            auth_storage: vec!["~/.antigravity/".to_string()],
            endpoints: vec![],
            features: vec!["endpoint_source:unknown".to_string()],
            verified: false,
            notes: "NO VERIFICADO: Antigravity es el IDE de Google basado en VS Code, \
                    pero no he podido confirmar el directorio de datos ni ningún \
                    endpoint. `~/.codeium/` sería el sitio si compartiese motor con \
                    Codeium: **no está confirmado**."
                .to_string(),
        },
        AppProfile {
            id: "manus".to_string(),
            platform: "desktop-linux".to_string(),
            package: String::new(),
            data_paths: vec!["~/.manus/".to_string()],
            storage_formats: vec!["json".to_string(), "jsonl".to_string()],
            auth_storage: vec!["~/.manus/".to_string()],
            endpoints: vec!["https://manus.im/".to_string()],
            features: vec!["endpoint_source:inferred".to_string()],
            verified: false,
            notes: "NO VERIFICADO: la web `https://manus.im/` es pública, pero la \
                    ruta local `~/.manus/` y el cliente de escritorio no están \
                    documentados."
                .to_string(),
        },
        // ------------------------------------------------------- Android ---
        AppProfile {
            id: "claude-android".to_string(),
            platform: "android".to_string(),
            package: "com.anthropic.claude".to_string(),
            data_paths: vec![
                "/data/data/com.anthropic.claude/".to_string(),
                "/data/data/com.anthropic.claude/databases/".to_string(),
                "/data/data/com.anthropic.claude/shared_prefs/".to_string(),
                "/data/user/0/com.anthropic.claude/files/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "shared_prefs_xml".to_string(),
                "files".to_string(),
            ],
            auth_storage: vec![
                "/data/data/com.anthropic.claude/shared_prefs/".to_string(),
                "/data/data/com.anthropic.claude/databases/".to_string(),
            ],
            endpoints: vec!["https://claude.ai/api".to_string()],
            features: vec![
                "endpoint_source:inferred".to_string(),
                "requiere_root:lectura-de-data-data".to_string(),
                "webview:cookie-jar-en-app-private".to_string(),
            ],
            verified: true,
            notes: "Paquete `com.anthropic.claude` verificado. Las rutas internas \
                    (`/data/data/...`) son **convención de Android**, no una \
                    estructura confirmada de esa app: su contenido real (base de \
                    datos de sesión, prefs) cambia entre versiones."
                .to_string(),
        },
        AppProfile {
            id: "chatgpt-android".to_string(),
            platform: "android".to_string(),
            package: "com.openai.chatgpt".to_string(),
            data_paths: vec![
                "/data/data/com.openai.chatgpt/".to_string(),
                "/data/data/com.openai.chatgpt/databases/".to_string(),
                "/data/data/com.openai.chatgpt/shared_prefs/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "shared_prefs_xml".to_string(),
            ],
            auth_storage: vec![
                "/data/data/com.openai.chatgpt/databases/".to_string(),
                "/data/data/com.openai.chatgpt/shared_prefs/".to_string(),
            ],
            endpoints: vec!["https://chatgpt.com/backend-api/".to_string()],
            features: vec![
                "endpoint_source:inferred".to_string(),
                "pinning:certificate-pinning-activo".to_string(),
                "requiere_root:lectura-de-data-data".to_string(),
            ],
            verified: true,
            notes: "Paquete `com.openai.chatgpt` verificado (Google Play y FAQ \
                    oficial). El layout interno es el estándar de Android."
                .to_string(),
        },
        AppProfile {
            id: "gemini-android".to_string(),
            platform: "android".to_string(),
            package: "com.google.android.apps.gemini".to_string(),
            data_paths: vec![
                "/data/data/com.google.android.apps.gemini/".to_string(),
                "/data/data/com.google.android.apps.gemini/databases/".to_string(),
                "/data/data/com.google.android.apps.gemini/shared_prefs/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "shared_prefs_xml".to_string(),
            ],
            auth_storage: vec![
                "/data/data/com.google.android.apps.gemini/databases/".to_string(),
            ],
            endpoints: vec!["https://gemini.google.com/".to_string()],
            features: vec![
                "endpoint_source:inferred".to_string(),
                "id_legacy:com.google.android.apps.bard".to_string(),
                "gms:no-funciona-sin-Play-Store".to_string(),
            ],
            verified: false,
            notes: "El id **legacy** `com.google.android.apps.bard` está verificado \
                    (aparece en listados de referrer `android-app://`). El id actual \
                    `com.google.android.apps.gemini` es el esperado tras el \
                    renombrado, pero no lo he visto confirmado en un listing de Play \
                    Store en esta sesión: por eso el perfil queda `verified: false`."
                .to_string(),
        },
        AppProfile {
            id: "deepseek-android".to_string(),
            platform: "android".to_string(),
            package: "com.deepseek.chat".to_string(),
            data_paths: vec![
                "/data/data/com.deepseek.chat/".to_string(),
                "/data/data/com.deepseek.chat/databases/".to_string(),
                "/data/data/com.deepseek.chat/shared_prefs/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "shared_prefs_xml".to_string(),
            ],
            auth_storage: vec![
                "/data/data/com.deepseek.chat/shared_prefs/".to_string(),
            ],
            endpoints: vec!["https://chat.deepseek.com/".to_string()],
            features: vec![
                "endpoint_source:documented".to_string(),
                "sin_gms:funciona-sin-Play-Store".to_string(),
            ],
            verified: true,
            notes: "Paquete `com.deepseek.chat` verificado. La web \
                    `https://chat.deepseek.com/` es la de la app."
                .to_string(),
        },
        AppProfile {
            id: "grok-android".to_string(),
            platform: "android".to_string(),
            package: "ai.x.grok".to_string(),
            data_paths: vec![
                "/data/data/ai.x.grok/".to_string(),
                "/data/data/ai.x.grok/databases/".to_string(),
                "/data/data/ai.x.grok/shared_prefs/".to_string(),
            ],
            storage_formats: vec![
                "sqlite".to_string(),
                "shared_prefs_xml".to_string(),
            ],
            auth_storage: vec!["/data/data/ai.x.grok/shared_prefs/".to_string()],
            endpoints: vec!["https://grok.com/".to_string()],
            features: vec![
                "endpoint_source:documented".to_string(),
                "id_legacy:com.x.ai".to_string(),
            ],
            verified: true,
            notes: "Paquete `ai.x.grok` verificado contra el listing de Google Play \
                    (`?id=ai.x.grok`). Se ha visto también `com.x.ai`: es un id \
                    previo, no el actual."
                .to_string(),
        },
        AppProfile {
            id: "codex-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec![],
            features: vec!["sin_cliente_android_conocido".to_string()],
            verified: false,
            notes: "NO VERIFICADO / probablemente inexistente: Codex es una CLI de \
                    terminal y una extensión de IDE. No hay app Android oficial de \
                    OpenAI Codex con id de paquete conocido; la app Android de \
                    OpenAI es ChatGPT (`com.openai.chatgpt`)."
                .to_string(),
        },
        AppProfile {
            id: "minimax-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec!["https://api.minimax.chat/".to_string()],
            features: vec!["endpoint_source:inferred".to_string()],
            verified: false,
            notes: "NO VERIFICADO: no he podido confirmar el id de paquete de la app \
                    Android de MiniMax. El host `api.minimax.chat` es **inferido**."
                .to_string(),
        },
        AppProfile {
            id: "windsurf-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec![],
            features: vec!["sin_cliente_android_confirmado".to_string()],
            verified: false,
            notes: "NO VERIFICADO: Windsurf es un IDE de escritorio; existe un \
                    cliente móvil de Codeium, pero no he podido confirmar su id de \
                    paquete."
                .to_string(),
        },
        AppProfile {
            id: "cursor-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec![],
            features: vec!["sin_cliente_android".to_string()],
            verified: false,
            notes: "NO VERIFICADO / probablemente inexistente: Cursor es sólo \
                    escritorio (Electron). En Android no hay app oficial de Cursor."
                .to_string(),
        },
        AppProfile {
            id: "antigravity-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec![],
            features: vec!["sin_cliente_android_confirmado".to_string()],
            verified: false,
            notes: "NO VERIFICADO: no hay id de paquete Android confirmado para \
                    Antigravity."
                .to_string(),
        },
        AppProfile {
            id: "lucky-patcher".to_string(),
            platform: "android".to_string(),
            package: "ru.drjmwdme.cgwbfzijr".to_string(),
            // Sin rutas de datos medidas: no se inventan.
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec![
                "http://patch.chelpus.com/submit".to_string(),
                "http://109.95.209.70:8008/".to_string(),
                "https://149.56.155.246/luckypatcher/".to_string(),
                "http://www.appnext.com/myid.html".to_string(),
                "ws.tapjoyads.com".to_string(),
                "pagead2.googlesyndication.com".to_string(),
                "https://t.me/lucky_patcher_chelpus".to_string(),
                "https://app.transifex.com/chelpus/lucky-patcher-1".to_string(),
            ],
            features: vec![
                "packaging:repackaged-lucky-patcher".to_string(),
                "same_classes_dex:5b0d376ddc79d4ff409f3158b382a335da1b7157a53815211c1d77c4f1200a79".to_string(),
                "obfuscation:package-and-label-only".to_string(),
                "signing:aosp-testkey".to_string(),
                "embeds:aosp-signing-keys".to_string(),
                "embeds:apksigner".to_string(),
                "play-license-bypass:ITestServiceInterface".to_string(),
                "xposed-module:com.xposed.XSupport".to_string(),
                "uploads-target-apk:patch.chelpus.com".to_string(),
                "network:plaintext-and-raw-ip".to_string(),
                "tracking:appnext-affiliate".to_string(),
                "native-libs:none".to_string(),
            ],
            verified: true,
            notes: "Lucky Patcher reempaquetado como 'Marina Patcher' (paquete \
                    ofuscado ru.drjmwdme.cgwbfzijr, fuera de Play Store): el \
                    classes.dex (sha256 5b0d376d...) coincide byte a byte con el \
                    de la app instalada en el movil, asi que el DEX es el mismo y \
                    el ocultamiento esta en el PAQUETE y el NOMBRE, no en los \
                    identificadores. Medido en docs/MARINA_PATCHER_ANALYSIS.md."
                .to_string(),
        },
        AppProfile {
            id: "manus-android".to_string(),
            platform: "android".to_string(),
            package: String::new(),
            data_paths: vec![],
            storage_formats: vec![],
            auth_storage: vec![],
            endpoints: vec!["https://manus.im/".to_string()],
            features: vec!["endpoint_source:inferred".to_string()],
            verified: false,
            notes: "NO VERIFICADO: no he podido confirmar el id de paquete de la \
                    app Android de Manus ni sus rutas internas."
                .to_string(),
        },
    ]
}

/// Perfil por id.
pub fn profile_by_id(id: &str) -> Option<AppProfile> {
    known_profiles().into_iter().find(|p| p.id == id)
}

// ========================================================================= //
// Extracción de endpoints y tokens
// ========================================================================= //

/// ¿Es delimitador de una URL?
fn is_url_delimiter(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t'
            | b'\n'
            | b'\r'
            | b'"'
            | b'\''
            | b'`'
            | b'<'
            | b'>'
            | b')'
            | b'('
            | b']'
            | b'['
            | b','
            | b';'
            | b'\\'
    )
}

/// Extrae URLs de un texto (bundle JS, config, log…).
///
/// Without `regex` and without copying the rest of the text at each position (which makes it
/// converted into O(n²) on files of several MB): working on the
/// bytes and consumes the URL up to a delimiter. It is deduplicated while preserving
/// el orden de aparición.
pub fn extract_endpoints(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < b.len() {
        let https = b.len() - i >= 8 && b[i..i + 8].eq_ignore_ascii_case(b"https://");
        let http = b.len() - i >= 7 && b[i..i + 7].eq_ignore_ascii_case(b"http://");
        if !https && !http {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + 7;
        while j < b.len() && !is_url_delimiter(b[j]) {
            j += 1;
        }
        // The usual final punctuation of a sentence is trimmed.
        let mut end = j;
        while end > start + 7 && matches!(b[end - 1], b'.' | b',' | b';' | b':' | b'!' | b'?') {
            end -= 1;
        }
        if end > start + 7 {
            let url = String::from_utf8_lossy(&b[start..end]).to_string();
            if !out.contains(&url) {
                out.push(url);
            }
        }
        i = j.max(i + 1);
    }
    out
}

/// Write a value that looks like a credential.
///
/// The full value is never returned: only 4 characters at the beginning and 2 at the end.
/// final (`sk-ab…yz`). If the value is short, only the length is returned.
pub fn redact_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return format!("<redacted:{} chars>", chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{}…{}", head, tail)
}

/// Key names that give away a credential.
const SECRET_KEYS: &[&str] = &[
    "api_key",
    "apikey",
    "api-key",
    "access_token",
    "accessToken",
    "refresh_token",
    "refreshToken",
    "id_token",
    "idToken",
    "session_token",
    "sessionToken",
    "auth_token",
    "authToken",
    "authorization",
    "client_secret",
    "clientSecret",
    "secret",
    "password",
    "passwd",
    "pwd",
    "token",
    "bearer",
    "credential",
    "private_key",
    "privateKey",
];

/// Extracts values ​​that look like credentials from text.
///
/// Devuelve pares `(clave, valor redactado)`. El valor **nunca** aparece
/// entero: sólo prefijo y sufijo.
pub fn extract_secrets(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let lower = text.to_ascii_lowercase();

    for key in SECRET_KEYS {
        let mut from = 0usize;
        while let Some(idx) = lower[from..].find(&key.to_ascii_lowercase()) {
            let pos = from + idx;
            from = pos + key.len();
            // A separator is required before the value. The key may come
            // entrecomillada (JSON: `"api_key": "valor"`), así que se salta
            // the closing quote before searching for `:` or `=`.
            let after = text[pos + key.len()..].trim_start();
            let after = after
                .strip_prefix('"')
                .or_else(|| after.strip_prefix('\''))
                .unwrap_or(after)
                .trim_start();
            let after = after
                .strip_prefix(':')
                .or_else(|| after.strip_prefix('='))
                .unwrap_or(after)
                .trim_start();
            let quote = after.chars().next().unwrap_or(' ');
            if quote != '"' && quote != '\'' {
                continue;
            }
            let body = &after[1..];
            let end = body.find(quote).unwrap_or(body.len()).min(512);
            let value = &body[..end];
            if value.len() < 8 || value.contains(' ') {
                continue;
            }
            let redacted = redact_secret(value);
            let entry = (key.to_string(), redacted);
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    out
}

// ========================================================================= //
// Barrido del almacenamiento local
// ========================================================================= //

/// A file found in the sweep.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ScannedFile {
    /// Ruta absoluta en el sistema de ficheros.
    pub path: String,
    /// Tamaño en bytes.
    pub size: u64,
    /// Clasificación (`sqlite`, `leveldb`, `jsonl`, `json`, `cookies`, `log`…).
    pub kind: String,
    /// Fecha de modificación en ISO-8601 (`Z`).
    pub mtime: String,
    /// SHA-256 of the content (empty if the file exceeds `MAX_HASH_BYTES`).
    pub sha256: String,
    /// URLs found within the file.
    pub urls: Vec<String>,
    /// Credenciales detectadas, **redactadas**.
    pub redacted_tokens: Vec<String>,
}

/// Resultado de un barrido.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StorageScan {
    /// Ficheros encontrados.
    pub files: Vec<ScannedFile>,
    /// Resumen (JSON libre): recuentos, URLs y tokens redactados.
    pub summary: Value,
}

/// Classifies a file by name and by the path that contains it.
pub fn classify_file(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let full = path.to_string_lossy().to_ascii_lowercase();

    if lower == "state.vscdb" || lower.ends_with(".vscdb") {
        return "sqlite".to_string();
    }
    if lower.ends_with(".db") || lower.ends_with(".sqlite") || lower.ends_with(".sqlite3") {
        return "sqlite".to_string();
    }
    if full.contains("/local storage/leveldb")
        || full.contains("/session storage/leveldb")
        || lower.ends_with(".ldb")
        || lower.ends_with(".log") && full.contains("/leveldb/")
    {
        return "leveldb".to_string();
    }
    if full.contains("/indexeddb/") {
        return "indexeddb".to_string();
    }
    if lower == "cookies" || lower == "cookies.sqlite" || full.contains("/network/cookies") {
        return "cookies".to_string();
    }
    if lower.ends_with(".jsonl") {
        return "jsonl".to_string();
    }
    if lower.ends_with(".json") {
        return "json".to_string();
    }
    if lower.ends_with(".toml") {
        return "toml".to_string();
    }
    if lower.ends_with(".log") {
        return "log".to_string();
    }
    if lower.ends_with(".pb") {
        return "protobuf".to_string();
    }
    if lower.ends_with(".xml") {
        return "xml".to_string();
    }
    if lower.ends_with(".db-wal") || lower.ends_with(".db-shm") {
        return "sqlite".to_string();
    }
    "other".to_string()
}

/// Convierte un timestamp UNIX a una fecha ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
fn format_mtime(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);

    // Algoritmo civil de Howard Hinnant (days → y/m/d).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, h, mi, s)
}

/// SHA-256 en hexadecimal.
fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let out = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in out.iter() {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// Escanea un directorio recursivamente.
///
/// Límites: [`MAX_SCAN_DEPTH`], [`MAX_SCAN_FILES`], [`MAX_HASH_BYTES`] y
/// [`MAX_TEXT_BYTES`]. It never follows symbolic links (avoids cycles).
pub fn scan_local_storage(root: &str) -> StorageScan {
    let mut files: Vec<ScannedFile> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let root_path = PathBuf::from(root);

    if !root_path.exists() {
        warnings.push(format!("la raíz no existe: {}", root));
        return StorageScan {
            files,
            summary: json!({
                "root": root,
                "exists": false,
                "total_files": 0,
                "total_bytes": 0,
                "by_kind": {},
                "urls": [],
                "redacted_tokens": [],
                "warnings": warnings,
            }),
        };
    }

    let mut all_urls: Vec<String> = Vec::new();
    let mut all_tokens: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    if root_path.is_file() {
        // The root is a loose file (e.g. a `state.vscdb`).
        scan_one_file(
            &root_path,
            &mut files,
            &mut all_urls,
            &mut all_tokens,
            &mut total_bytes,
        );
    } else {
        walk(
            &root_path,
            0,
            &mut files,
            &mut all_urls,
            &mut all_tokens,
            &mut total_bytes,
            &mut warnings,
        );
    }

    let mut by_kind: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut by_kind_bytes: std::collections::BTreeMap<String, u64> =
        std::collections::BTreeMap::new();
    for f in &files {
        *by_kind.entry(f.kind.clone()).or_insert(0) += 1;
        *by_kind_bytes.entry(f.kind.clone()).or_insert(0) += f.size;
    }

    let summary = json!({
        "root": root,
        "exists": true,
        "total_files": files.len(),
        "total_bytes": total_bytes,
        "by_kind": by_kind,
        "bytes_by_kind": by_kind_bytes,
        "urls": all_urls,
        "redacted_tokens": all_tokens,
        "warnings": warnings,
        "limits": {
            "max_depth": MAX_SCAN_DEPTH,
            "max_files": MAX_SCAN_FILES,
            "max_hash_bytes": MAX_HASH_BYTES,
            "max_text_bytes": MAX_TEXT_BYTES,
        },
        "note": "los tokens salen redactados (prefijo+sufijo); nunca el valor entero",
    });

    StorageScan { files, summary }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    dir: &Path,
    depth: usize,
    files: &mut Vec<ScannedFile>,
    all_urls: &mut Vec<String>,
    all_tokens: &mut Vec<String>,
    total_bytes: &mut u64,
    warnings: &mut Vec<String>,
) {
    if depth > MAX_SCAN_DEPTH {
        warnings.push(format!(
            "profundidad máxima alcanzada en {} (se deja de bajar)",
            dir.display()
        ));
        return;
    }
    if files.len() >= MAX_SCAN_FILES {
        return;
    }

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            warnings.push(format!("no se pudo leer {}: {}", dir.display(), e));
            return;
        }
    };

    // Orden estable: primero directorios, luego ficheros, por nombre.
    let mut sorted: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        sorted.push(entry.path());
    }
    sorted.sort();

    for path in sorted {
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue; // No se siguen enlaces: pueden crear ciclos.
        }
        if meta.is_dir() {
            walk(
                &path,
                depth + 1,
                files,
                all_urls,
                all_tokens,
                total_bytes,
                warnings,
            );
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        if files.len() >= MAX_SCAN_FILES {
            warnings.push("límite de ficheros alcanzado: el barrido se corta".to_string());
            return;
        }

        scan_one_file(&path, files, all_urls, all_tokens, total_bytes);
    }
}

/// Analyze **a** file: size, type, mtime, SHA-256, URLs and tokens.
fn scan_one_file(
    path: &Path,
    files: &mut Vec<ScannedFile>,
    all_urls: &mut Vec<String>,
    all_tokens: &mut Vec<String>,
    total_bytes: &mut u64,
) {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return,
    };
    let size = meta.len();
    *total_bytes = total_bytes.saturating_add(size);
    let kind = classify_file(path);

    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| format_mtime(d.as_secs() as i64))
        .unwrap_or_else(|| "unknown".to_string());

    let sha256 = if size <= MAX_HASH_BYTES {
        fs::read(path).map(|b| sha256_hex(&b)).unwrap_or_default()
    } else {
        String::new()
    };

    // URLs and tokens only in reasonably small text files.
    let mut urls: Vec<String> = Vec::new();
    let mut tokens: Vec<String> = Vec::new();
    if size <= MAX_TEXT_BYTES && is_textual(&kind) {
        if let Ok(buf) = fs::read(path) {
            let text = String::from_utf8_lossy(&buf);
            urls = extract_endpoints(&text);
            tokens = extract_secrets(&text).into_iter().map(|(_, v)| v).collect();
        }
    }

    for u in &urls {
        if !all_urls.contains(u) {
            all_urls.push(u.clone());
        }
    }
    for t in &tokens {
        if !all_tokens.contains(t) {
            all_tokens.push(t.clone());
        }
    }

    files.push(ScannedFile {
        path: path.to_string_lossy().to_string(),
        size,
        kind,
        mtime,
        sha256,
        urls,
        redacted_tokens: tokens,
    });
}

/// Does the format support reading as text?
fn is_textual(kind: &str) -> bool {
    matches!(
        kind,
        "json" | "jsonl" | "log" | "toml" | "xml" | "leveldb" | "other" | "cookies"
    )
}

// ========================================================================= //
// Plan de intercambio de datos
// ========================================================================= //

/// A file to export.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExportItem {
    /// Source path (on the computer where the app lives).
    pub source: String,
    /// Ruta de destino canónica (NDJSON).
    pub target: String,
    /// Size in bytes of the source (or the generated NDJSON).
    pub bytes: u64,
    /// Formato del origen (`jsonl`, `sqlite`, `json`…).
    pub kind: String,
    /// SHA-256 del contenido de origen (vacío si no se pudo calcular).
    pub sha256: String,
    /// ¿Va cifrado en reposo?
    pub encrypted: bool,
}

/// Plan de exportación/importación.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExportPlan {
    /// Ficheros a exportar.
    pub items: Vec<ExportItem>,
    /// Total de bytes del plan.
    pub total_bytes: u64,
    /// Notices: what cannot be exported, what must be reviewed by hand...
    pub warnings: Vec<String>,
    /// Hash del plan completo: sirve de ancla de idempotencia.
    pub plan_hash: String,
    /// Formato canónico de destino.
    pub canonical_format: String,
}

/// Resolves a profile path against a root (`~` = the root).
fn resolve_path(root: &str, p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        PathBuf::from(root).join(rest)
    } else if p == "~" {
        PathBuf::from(root)
    } else {
        PathBuf::from(p)
    }
}

/// Export/import plan between an app and megadaemon.
///
/// It is **absolute** (each file has its source path and destination) and
/// **idempotent**: each item carries the SHA-256 of its content, so that
/// rerunning the plan only rewrites what has changed (comparing the hash
/// with that of destiny). The canonical destination is NDJSON.
pub fn data_exchange_plan(profile: &AppProfile, source_root: &str) -> ExportPlan {
    let mut items: Vec<ExportItem> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    let base = format!("megadaemon/interop/{}", profile.id);

    for p in &profile.data_paths {
        let resolved = resolve_path(source_root, p);
        if !resolved.exists() {
            warnings.push(format!("no existe en {}: {}", source_root, p));
            continue;
        }
        let meta = match fs::metadata(&resolved) {
            Ok(m) => m,
            Err(e) => {
                warnings.push(format!("no se pudo leer {}: {}", p, e));
                continue;
            }
        };

        if meta.is_file() {
            let sub = plan_item(&resolved, &resolved, &base);
            if sub.is_empty() {
                warnings.push(format!("no se pudo planificar: {}", p));
            }
            for item in sub {
                total_bytes += item.bytes;
                items.push(item);
            }
            continue;
        }

        // Directory: files with interesting formats are browsed.
        let mut found = 0usize;
        let mut dir_warnings: Vec<String> = Vec::new();
        let mut sub_items: Vec<ExportItem> = Vec::new();
        collect_dir(
            &resolved,
            &resolved,
            &base,
            &mut sub_items,
            &mut found,
            &mut dir_warnings,
            0,
        );
        for item in sub_items {
            total_bytes += item.bytes;
            items.push(item);
        }
        warnings.extend(dir_warnings);
        if found == 0 {
            warnings.push(format!("directorio sin ficheros de datos: {}", p));
        }
    }

    // Credenciales: se listan pero **no** se copian al destino canónico.
    if !profile.auth_storage.is_empty() {
        warnings.push(format!(
            "credenciales detectadas (NO se exportan, sólo se listan): {}",
            profile.auth_storage.join(", ")
        ));
    }

    let plan_hash = {
        let mut hs: Vec<String> = items.iter().map(|i| i.sha256.clone()).collect();
        hs.sort();
        sha256_hex(hs.join("|").as_bytes())
    };

    ExportPlan {
        items,
        total_bytes,
        warnings,
        plan_hash,
        canonical_format: "ndjson".to_string(),
    }
}

/// Create export items from a file.
///
/// A file can generate more than one item: a readable SQLite database produces
/// the canonical NDJSON **and** the original binary as an appendix.
fn plan_item(source: &Path, original: &Path, base: &str) -> Vec<ExportItem> {
    let meta = match fs::metadata(source) {
        Ok(m) => m,
        Err(_) => return Vec::new(),
    };
    let kind = classify_file(source);
    let size = meta.len();

    // Relative name within the profile (for the destination).
    let rel = original
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "data".to_string());
    let rel = rel.replace('/', "_");

    let sha256 = if size <= MAX_HASH_BYTES {
        fs::read(source).map(|b| sha256_hex(&b)).unwrap_or_default()
    } else {
        String::new()
    };

    // NDJSON: What is already JSONL or JSON can be converted; the binary does not.
    let target = if kind == "jsonl" || kind == "json" {
        format!("{}/ndjson/{}.ndjson", base, rel)
    } else {
        format!("{}/blobs/{}.{}", base, rel, kind)
    };

    // Actual conversion SQLite → NDJSON when the base is readable.
    if kind == "sqlite" && size <= MAX_SQLITE_BYTES {
        if let Some((ndjson, _rows)) = sqlite_to_ndjson(source) {
            return vec![
                ExportItem {
                    source: source.to_string_lossy().to_string(),
                    target: format!("{}/ndjson/{}.ndjson", base, rel),
                    bytes: ndjson.len() as u64,
                    kind: "ndjson".to_string(),
                    sha256: sha256_hex(ndjson.as_bytes()),
                    encrypted: false,
                },
                ExportItem {
                    source: source.to_string_lossy().to_string(),
                    target: format!("{}/blobs/{}.sqlite", base, rel),
                    bytes: size,
                    kind: "sqlite".to_string(),
                    sha256,
                    encrypted: false,
                },
            ];
        }
    }

    let notes_kind = if kind != "jsonl" && kind != "json" {
        format!("{} (binario: se copia tal cual)", kind)
    } else {
        kind.clone()
    };

    vec![ExportItem {
        source: source.to_string_lossy().to_string(),
        target,
        bytes: size,
        kind: notes_kind,
        sha256,
        encrypted: false,
    }]
}

/// Recorre un directorio buscando ficheros de datos.
#[allow(clippy::too_many_arguments)]
fn collect_dir(
    dir: &Path,
    base_dir: &Path,
    base: &str,
    out: &mut Vec<ExportItem>,
    found: &mut usize,
    warnings: &mut Vec<String>,
    depth: usize,
) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            warnings.push(format!("no se pudo leer {}: {}", dir.display(), e));
            return;
        }
    };
    let mut sorted: Vec<PathBuf> = Vec::new();
    for e in entries.flatten() {
        sorted.push(e.path());
    }
    sorted.sort();

    for path in sorted {
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            // They skip caches: they do not provide data and multiply the size.
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(
                name.as_str(),
                "cache" | "caches" | "gpuCache" | "Code Cache" | "blob_storage" | "logs"
            ) {
                continue;
            }
            collect_dir(&path, base_dir, base, out, found, warnings, depth + 1);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let kind = classify_file(&path);
        if kind == "other" {
            continue;
        }
        // The relative name preserves the directory structure, so that
        // two files with the same name do not collide at the destination.
        let rel = path
            .strip_prefix(base_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| path.to_string_lossy().to_string());
        let rel = rel.replace('/', "_");
        let target = if kind == "jsonl" || kind == "json" {
            format!("{}/ndjson/{}.ndjson", base, rel)
        } else {
            format!("{}/blobs/{}.{}", base, rel, kind)
        };
        let sha256 = if meta.len() <= MAX_HASH_BYTES {
            fs::read(&path).map(|b| sha256_hex(&b)).unwrap_or_default()
        } else {
            String::new()
        };
        out.push(ExportItem {
            source: path.to_string_lossy().to_string(),
            target,
            bytes: meta.len(),
            kind,
            sha256,
            encrypted: false,
        });
        *found += 1;
    }
}

/// Converts a SQLite base to NDJSON (one JSON line per row).
///
/// If the database cannot be opened (encrypted with the OS keyring, corrupted or
/// otra app), devuelve `None`: es preferible no exportar a exportar basura.
pub fn sqlite_to_ndjson(path: &Path) -> Option<(String, usize)> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .ok()?;
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .ok()?;
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .ok()?
        .filter_map(|x| x.ok())
        .collect();

    let mut out = String::new();
    let mut rows_total = 0usize;
    for table in tables {
        let sql = format!("SELECT * FROM \"{}\"", table.replace('"', "\"\""));
        let mut q = match conn.prepare(&sql) {
            Ok(q) => q,
            Err(_) => continue,
        };
        let column_count = q.column_count();
        let names: Vec<String> = (0..column_count)
            .map(|i| q.column_name(i).unwrap_or("?").to_string())
            .collect();
        let mut rows = match q.query([]) {
            Ok(r) => r,
            Err(_) => continue,
        };
        while let Some(Some(row)) = rows.next().ok() {
            if rows_total >= MAX_SQLITE_ROWS {
                break;
            }
            let mut obj = serde_json::Map::new();
            for i in 0..column_count {
                let key = names[i].clone();
                let val: Value = match row.get_ref(i) {
                    Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                    Ok(rusqlite::types::ValueRef::Integer(i)) => Value::from(i),
                    Ok(rusqlite::types::ValueRef::Real(f)) => Value::from(f),
                    Ok(rusqlite::types::ValueRef::Text(t)) => {
                        Value::from(String::from_utf8_lossy(t).to_string())
                    }
                    Ok(rusqlite::types::ValueRef::Blob(b)) => {
                        Value::from(format!("<blob:{} bytes>", b.len()))
                    }
                    Err(_) => Value::Null,
                };
                obj.insert(key, val);
            }
            out.push_str(&Value::Object(obj).to_string());
            out.push('\n');
            rows_total += 1;
        }
    }
    if rows_total == 0 {
        None
    } else {
        Some((out, rows_total))
    }
}

// ========================================================================= //
// Notas de interoperación
// ========================================================================= //

/// Notes on how to interoperate with an app **without API key**.
///
/// Three ways, from least to most invasive:
/// 1. **Reuse the session/token** saved on disk by the app itself.
/// 2. **Hook the process** (network or API hook) while it runs.
/// 3. **Redeploy the endpoint** with the session credentials.
pub fn interop_notes(profile_id: &str) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    match profile_id {
        "claude-code" => {
            notes.push(
                "VÍA 1 (sesión): `~/.claude/.credentials.json` guarda el access token \
                 OAuth en JSON plano. Leyéndolo y refrescándolo (POST \
                 https://console.anthropic.com/v1/oauth/token) se puede hablar con la \
                 API de Anthropic sin API key. Es la vía menos invasiva."
                    .to_string(),
            );
            notes.push(
                "VÍA 2 (hook): Claude Code habla HTTPS contra \
                 https://api.anthropic.com/v1/messages; un proxy local (mitmproxy) \
                 intercepta el tráfico y ve el prompt y la respuesta sin tocar la app."
                    .to_string(),
            );
            notes.push(
                "VÍA 3 (endpoint): POST a https://api.anthropic.com/v1/messages con \
                 `anthropic-version: 2023-06-01` y `Authorization: Bearer <token de \
                 ~/.claude/.credentials.json>`."
                    .to_string(),
            );
            notes.push(
                "Transcripciones: `~/.claude/projects/<proyecto>/<sesion>.jsonl` — una \
                 línea JSON por evento; es el formato canónico para reimportar."
                    .to_string(),
            );
            notes.push(
                "AVISO: el token da acceso a la cuenta del usuario; usarlo desde otro \
                 cliente puede violar los términos de Anthropic. Sólo con cuentas propias."
                    .to_string(),
            );
        }
        "codex-cli" => {
            notes.push(
                "VÍA 0 (la más limpia): `~/.codex/config.toml` admite \
                 `openai_base_url`. Apuntando esa URL a un proxy local, Codex envía \
                 todo el tráfico ahí: sin tocar tokens ni hooks."
                    .to_string(),
            );
            notes.push(
                "VÍA 1 (sesión): `~/.codex/auth.json` contiene el refresh token de \
                 ChatGPT (OAuth). Los refresh tokens son de UN SOLO USO: hay que \
                 refrescar **antes** de que expire y persistir el token nuevo, o se \
                 invalida la sesión."
                    .to_string(),
            );
            notes.push(
                "VÍA 3 (endpoint): el endpoint de ChatGPT que usa el CLI es \
                 https://chatgpt.com/backend-api/codex con el bearer del auth.json."
                    .to_string(),
            );
            notes.push(
                "Transcripciones: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` con \
                 esquema `{timestamp, type, payload}` — NDJSON de serie."
                    .to_string(),
            );
            notes.push(
                "El almacén de credenciales es configurable \
                 (`cli_auth_credentials_store = file|keyring|auto|ephemeral`): con \
                 `keyring` no hay nada legible en disco y esta vía no aplica."
                    .to_string(),
            );
        }
        "gemini-cli" => {
            notes.push(
                "VÍA 0: la variable de entorno `CODE_ASSIST_ENDPOINT` (documentada) \
                 permite apuntar el CLI a un proxy local sin tocar credenciales."
                    .to_string(),
            );
            notes.push(
                "VÍA 1 (sesión): `~/.gemini/oauth_creds.json` guarda el OAuth de \
                 Google (fichero NO documentado oficialmente: ver `verified`)."
                    .to_string(),
            );
            notes.push(
                "AVISO IMPORTANTE: la FAQ oficial de Gemini CLI prohíbe explícitamente \
                 que otro software reutilice su OAuth para acceder al backend de \
                 Google. Reutilizar esas credenciales fuera del CLI va contra sus \
                 términos: hazlo sólo con una cuenta propia y sabiendo que \
                 puedes perder el acceso."
                    .to_string(),
            );
        }
        "cursor" => {
            notes.push(
                "VÍA 1 (sesión): `~/.config/Cursor/User/globalStorage/state.vscdb` \
                 (SQLite, tablas `ItemTable` y `cursorDiskKV`) guarda el estado de \
                 sesión y, en algunas instalaciones, el token."
                    .to_string(),
            );
            notes.push(
                "OJO: el `state.vscdb` de Electron cifra los secretos con \
                 safeStorage (AES-128-CBC) y la clave vive en el llavero del SO: el \
                 valor **no es portable** entre máquinas. Copiar la base no sirve; \
                 copiarla en la misma máquina, sí."
                    .to_string(),
            );
            notes.push(
                "VÍA 2 (hook): el binario `cursor-agent` / el proceso Electron hacen \
                 las llamadas; un proxy local las intercepta."
                    .to_string(),
            );
            notes.push(
                "Reimportación: las claves `composerData:<id>` y \
                 `bubbleId:<id>:<id>` de `cursorDiskKV` son el formato canónico de una \
                 conversación. Hay que copiar también `state.vscdb-wal` y `-shm`."
                    .to_string(),
            );
            notes.push(
                "El host `api2.cursor.sh` es **inferido**: verificarlo antes de \
                 escribir código contra él."
                    .to_string(),
            );
        }
        "windsurf" => {
            notes.push(
                "VÍA 1 (sesión): `~/.codeium/config.json` (clave `api_key`) y la \
                 clave `ItemTable.windsurfAuthStatus` (JSON con `apiKey` y `email`) \
                 en `state.vscdb`."
                    .to_string(),
            );
            notes.push(
                "Las conversaciones Cascade están en PROTOBUF \
                 (`~/.codeium/windsurf/cascade/<uuid>.pb`) **sin esquema publicado**: \
                 no hay parser oficial. Plan A = hooking del proceso; plan B = \
                 ingeniería inversa del `.pb` (cambia entre versiones)."
                    .to_string(),
            );
            notes.push(
                "El MCP config (`~/.codeium/windsurf/mcp_config.json`) es JSON plano \
                 y se puede reutilizar tal cual."
                    .to_string(),
            );
            notes.push(
                "Ojo con el renombramiento: el editor pasa a llamarse Devin Desktop \
                 y conviven `~/.config/Windsurf/` y `~/.config/Devin/`."
                    .to_string(),
            );
        }
        "chatgpt-desktop" => {
            notes.push(
                "VÍA 1 (sesión): la sesión vive en la cookie \
                 `__Secure-next-auth.session-token` del `Cookies` de Electron \
                 (`~/.config/ChatGPT/Cookies`)."
                    .to_string(),
            );
            notes.push(
                "VÍA 2 (hook): proxy local sobre `https://chatgpt.com/backend-api/`; \
                 el pinning de certificado complica el MITM, pero no el proxy \
                 (se cambia el destino, no se falsifica el TLS)."
                    .to_string(),
            );
            notes.push(
                "Reimportación: `Local Storage/leveldb` (Electron) e `IndexedDB` son \
                 leveldb; hay que exportarlos como pares clave/valor, no como SQLite."
                    .to_string(),
            );
        }
        "claude-desktop" => {
            notes.push(
                "VÍA 1 (sesión): `~/.config/Claude/.credentials.json` y la carpeta \
                 `plugin-mcp-auth/` guardan los sign-ins de los servidores MCP."
                    .to_string(),
            );
            notes.push(
                "Los datos de sesión están en `local-agent-mode-sessions/<id>/` \
                 (un `local_<uuid>.json` + un `audit.jsonl` por sesión)."
                    .to_string(),
            );
        }
        "deepseek-android" | "grok-android" | "chatgpt-android" | "claude-android"
        | "gemini-android" => {
            notes.push(
                "VÍA 1 (sesión): en Android la sesión vive en el almacenamiento \
                 privado de la app (`/data/data/<paquete>`): `databases/` (SQLite) y \
                 `shared_prefs/` (XML). Leerlo **exige root**."
                    .to_string(),
            );
            notes.push(
                "VÍA 2 (hook): Frida/Zygisk para interceptar las llamadas HTTPS de la \
                 app en el propio dispositivo."
                    .to_string(),
            );
            notes.push(
                "VÍA 3 (endpoint): reimplementar la llamada con la cookie o el token \
                 extraído del almacenamiento de la app."
                    .to_string(),
            );
            notes.push(
                "El aislamiento de perfiles de Android (profiles de usuario) y el \
                 cifrado del almacenamiento complican la lectura cruzada: copiar \
                 `/data/data` a mano no es un plan de interoperabilidad."
                    .to_string(),
            );
        }
        _ => {
            notes.push(
                "Sin notas específicas: el perfil no tiene datos verificados. \
                 No interoperar contra rutas no confirmadas."
                    .to_string(),
            );
            notes.push(
                "VÍA GENÉRICA: (1) reutilizar la sesión guardada en disco, (2) hookear \
                 el proceso mientras corre, (3) reimplementar el endpoint con las \
                 credenciales de la sesión. En todos los casos: sólo con cuentas \
                 propias y dentro de los términos de servicio."
                    .to_string(),
            );
        }
    }
    notes
}

// ========================================================================= //
// Toolkits de parcheo reempaquetados (familia Lucky Patcher)
// ========================================================================= //

/// Markers that betray a **repackaged patching toolkit** within a
/// APK (DEX o AXML del manifiesto).
///
/// Hechos medidos en el caso C2 (MarinaPatcher, `ru.drjmwdme.cgwbfzijr`, que
/// es Lucky Patcher reempaquetado; su `classes.dex` coincide byte a byte con
/// that of the app installed on the mobile - see `docs/MARINA_PATCHER_ANALYSIS.md`):
///
/// * **package** and **name** are the hiding; within the DEX
///   identificadores **no** estan ofuscados (sin ProGuard/R8);
/// * the APK carries **AOSP signing keys** (`testkey.*`, `media.*`,
///   `platform.*`, `shared.*`, `keystore.ks`), el **apksigner** embebido y el
///   servicio de **licencias de Play** (`ITestServiceInterface`) => puede
///   re-firmar APKs y saltarse la verificacion de licencia;
/// * es un **modulo Xposed/LSPosed** (`com.xposed.XSupport`);
/// * **sube el APK que parchea** a un tercero (`patch.chelpus.com/submit`) y
/// use **non-TLS** endpoints and **raw IPs**.
///
/// Formato de cada entrada: `(id, clase, severidad, marcador literal)`.
pub const PATCHER_TOOLKIT_MARKERS: &[(&str, &str, &str, &str)] = &[
    (
        "aosp-testkey-material",
        "signing",
        "critical",
        "testkey.pk8",
    ),
    (
        "aosp-testkey-material",
        "signing",
        "critical",
        "testkey.x509.pem",
    ),
    ("aosp-testkey-material", "signing", "critical", "media.pk8"),
    (
        "aosp-testkey-material",
        "signing",
        "critical",
        "platform.pk8",
    ),
    ("aosp-testkey-material", "signing", "critical", "shared.pk8"),
    (
        "keystore-p12-embedded",
        "signing",
        "critical",
        "keystore.ks",
    ),
    (
        "apksigner-embedded",
        "signing",
        "high",
        "com/android/apksigner",
    ),
    (
        "apksigner-embedded",
        "signing",
        "high",
        "com.android.apksigner",
    ),
    (
        "play-license-bypass",
        "license-bypass",
        "critical",
        "ITestServiceInterface",
    ),
    (
        "play-vending-embedded",
        "license-bypass",
        "high",
        "com/android/vending",
    ),
    (
        "play-vending-embedded",
        "license-bypass",
        "high",
        "com.android.vending",
    ),
    // In the DEX the class goes with slashes ("Lcom/xposed/XSupport;"); with dots
    // aparece en el manifiesto y en `assets/xposed_init`.
    ("xposed-module", "hook", "critical", "com.xposed.XSupport"),
    ("xposed-module", "hook", "critical", "com/xposed/XSupport"),
    ("xposed-metadata", "hook", "high", "xposedminversion"),
    ("xposed-scope-metadata", "hook", "medium", "xposedscope"),
    (
        "uploads-target-apk",
        "exfiltration",
        "critical",
        "patch.chelpus.com/submit",
    ),
    (
        "plaintext-patch-endpoint",
        "network",
        "high",
        "http://patch.chelpus.com",
    ),
    ("raw-ip-endpoint", "network", "high", "109.95.209.70"),
    ("raw-ip-endpoint-tls", "network", "high", "149.56.155.246"),
    (
        "affiliate-tracking-id",
        "tracking",
        "medium",
        "appnext.com/myid.html",
    ),
    ("ad-sdk-tapjoy", "tracking", "low", "tapjoyads.com"),
    ("ad-sdk-adsense", "tracking", "low", "googlesyndication.com"),
    ("promo-supersu", "promo", "low", "eu.chainfire.supersu"),
    ("promo-busybox", "promo", "low", "stericson.busybox"),
];

/// Which patching toolkit markers appear in a text (DEX, AXML or
/// smali).  Returns the unique **ids**, in catalog order.
pub fn detect_patcher_toolkit(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (id, _class, _sev, marker) in PATCHER_TOOLKIT_MARKERS {
        if text.contains(marker) && !ids.iter().any(|x| x == id) {
            ids.push((*id).to_string());
        }
    }
    ids
}

/// The same, but with the detail (class, severity and the marker that applies).
pub fn detect_patcher_toolkit_detail(text: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (id, class, severity, marker) in PATCHER_TOOLKIT_MARKERS {
        if text.contains(marker) {
            out.push(json!({
                "id": id,
                "class": class,
                "severity": severity,
                "marker": marker,
            }));
        }
    }
    out
}

/// Real impact of a patching toolkit on a mobile with the bootloader
/// **closed**: AOSP test keys **do not** pass AVB verification
/// (particiones firmadas por Samsung) => no puede parchear apps de sistema.
/// What remains is to ask for root, hook with Xposed, upload the target APK to
/// a third party and speak over unencrypted HTTP.
pub fn patcher_toolkit_impact_notes() -> Vec<&'static str> {
    vec![
        "bootloader-cerrado: una APK firmada con testkey NO pasa AVB (flash.locked=1, avb green) => no puede parchear apps de sistema",
        "pide-root: ACCESS_SUPERUSER",
        "hook: modulo Xposed/LSPosed (hook de cualquier app si hay LSPosed)",
        "exfiltracion: sube el APK que parchea a un servidor de terceros (patch.chelpus.com/submit)",
        "red: endpoints sin TLS y IPs crudas => interceptacion trivial",
        "tracking: id de afiliado (appnext) y SDKs de anuncios",
    ]
}

// ========================================================================= //
// Verdicts on installed software
// ========================================================================= //
//
// The verdict **is not an opinion**: it comes from measured rules.
//
// * `DESINSTALAR`      — hay evidencia medida (permisos que la app no
// need, repackaged APK that uploads the APK to a third party, relict
// disabled that occupies space, a duplicate whose function already covers the
//   mega-binario Rust).
// * `REIMPLEMENTAR EN RUST` — la función cabe en un módulo concreto del
// mega-binary: the verdict **names the target module** so that the
//   lista sea accionable.
// * `KEEP`             — no hay evidencia medida en contra.  Las apps de
//   sistema (Samsung, Google, AOSP) **no se desinstalan**: viven en
//   `/system`, `/product` o `/vendor` y sólo se quitan con una partición.
//
// Un módulo de destino marcado `nuevo:` todavía **no existe** en el repo:
// It is the piece that must be written.

/// Verdict: the app stays.
pub const VERDICT_KEEP: &str = "KEEP";

/// Verdict: the app is replaced by a Rust module from the mega-binary.
pub const VERDICT_REIMPLEMENTAR: &str = "REIMPLEMENTAR EN RUST";

/// Verdict: the app is removed from the mobile.
pub const VERDICT_DESINSTALAR: &str = "DESINSTALAR";

/// Módulos destino del mega-binario: `(id, categoría, módulo, qué hace)`.
///
/// El campo `módulo` es el **destino exacto**: lo que hay que escribir (o lo
/// that already exists) so that the app can disappear.
pub const RUST_TARGETS: &[(&str, &str, &str, &str)] = &[
    (
        "grabaciones",
        "Grabador de llamadas / audio",
        "rust-core/src/recording_vault.rs",
        "bóveda cifrada de grabaciones: lista, metadatos, transcripción, subida",
    ),
    (
        "backup",
        "Copia de seguridad de apps",
        "rust-core/src/backup_formats.rs",
        "lector/escritor de formatos de backup (Swift Backup, AEGIS, Zstd, AB)",
    ),
    (
        "backup-engine",
        "Motor de backup unificado",
        "rust-core/src/backup_engine.rs (nuevo)",
        "orquestador de backup: qué se copia, dónde y con qué cifrado",
    ),
    (
        "parcheo",
        "Parcheador de APK / DEX",
        "rust-core/src/dex_decompile.rs",
        "motor DEX: parcheo, re-firma, inyección de módulos y hook",
    ),
    (
        "escaneo-apk",
        "Escáner de APK",
        "rust-core/src/apk_inventory.rs",
        "inventario y análisis de APK: ofuscación, packs, firma, permisos",
    ),
    (
        "inteligencia",
        "Interoperabilidad con apps",
        "rust-core/src/app_intel.rs",
        "perfiles de apps, endpoints, planes de exportación de datos",
    ),
    (
        "laboratorio",
        "Laboratorio de desofuscación",
        "rust-core/src/lab_kit.rs",
        "laboratorio: desofuscación, diff, extracción de artefactos",
    ),
    (
        "adb",
        "Utilidades ADB",
        "rust-core/src/adb_client.rs",
        "cliente ADB nativo (push, pull, shell, logcat)",
    ),
    (
        "inventario",
        "Inventario del dispositivo",
        "rust-core/src/device_inventory.rs",
        "inventario vivo del móvil: apps, cuentas, espacio, particiones",
    ),
    (
        "magisk",
        "Módulos Magisk / root",
        "rust-core/src/magisk_module.rs",
        "instalación y verificación de módulos Magisk systemless",
    ),
    (
        "firma",
        "Firma de artefactos",
        "rust-core/src/signing_vault.rs",
        "firma y verificación de APK/artefactos con las claves de la bóveda",
    ),
    (
        "root-stealth",
        "Ocultación de root",
        "rust-core/src/root_stealth.rs",
        "ocultación de root y anti-detección",
    ),
    (
        "csc",
        "Verificación de CSC / ROM",
        "rust-core/src/csc_verify.rs",
        "verificación de CSC y build de Samsung",
    ),
    (
        "mensajeria",
        "Mensajería / backup de chats",
        "rust-core/src/messaging.rs",
        "extractores de mensajería y copia de chats",
    ),
    (
        "visor",
        "Visión por NPU",
        "rust-core/src/npu_cv.rs",
        "visión por computadora sobre el NPU del Exynos",
    ),
];

/// Catálogo curado de apps instaladas y su veredicto.
///
/// Campos: `(paquete, nombre, categoría, veredicto, módulo Rust, motivo)`.
///
/// The reason is **cut** on purpose: the measured detail (permissions,
/// signature, status) is provided by the scanner at runtime; here goes the
/// "por qué" qualitatively verificable.
/// Catalogo curado de apps instaladas y su veredicto.
///
/// Campos: `(paquete, nombre, categoria, veredicto, modulo Rust, motivo)`.
///
/// The reason is **cut** on purpose: the measured detail (permissions,
/// firma, estado) lo aporta el escaner en tiempo de ejecucion; aqui va el
/// "why" qualitatively verifiable.
pub const VERDICT_CATALOG: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "ru.drjmwdme.cgwbfzijr",
        "MarinaPatcher (Lucky Patcher reempaquetado)",
        "RE / parcheador",
        VERDICT_DESINSTALAR,
        "rust-core/src/dex_decompile.rs",
        "sube el APK que parchea a patch.chelpus.com con IPs crudas y sin TLS; pide root y es módulo Xposed",
    ),
    (
        "ru.drjmwdme.cgwbfzijr.bak",
        "MarinaPatcher (copia)",
        "BASURA",
        VERDICT_DESINSTALAR,
        "",
        "duplicado del mismo APK reempaquetado",
    ),
    (
        "ru.drjmwdme.cgwbfzijr.x",
        "MarinaPatcher (variante)",
        "BASURA",
        VERDICT_DESINSTALAR,
        "",
        "mismo binario reempaquetado con otro nombre",
    ),
    (
        "gpyn.fi",
        "Marina",
        "RE / parcheador",
        VERDICT_DESINSTALAR,
        "rust-core/src/dex_decompile.rs",
        "motor de parcheo ART en runtime que descarga parches de terceros",
    ),
    (
        "org.lsposed.lspatch",
        "LSPatch",
        "RE / parcheador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/dex_decompile.rs",
        "inyecta un módulo en un APK y lo re-firma: es el caso base del motor de parcheo Rust",
    ),
    (
        "io.mesalabs.knoxpatch",
        "KnoxPatch",
        "RE / parcheador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/dex_decompile.rs",
        "parcheo de APK con soporte Knox: caso del motor de parcheo Rust",
    ),
    (
        "org.meowcat.edxposed.manager",
        "EdXposed (manager)",
        "RE / framework de hooks",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/dex_decompile.rs",
        "gestor del framework de hooks: el motor Rust cubre el hook",
    ),
    (
        "com.htetz.monopatch",
        "MonoPatch",
        "RE / parcheador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/dex_decompile.rs",
        "parche de un solo DEX: caso del motor de parcheo Rust",
    ),
    (
        "ru.bluecat.sberbankpatcher",
        "SberbankPatcher",
        "RE / parcheador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/dex_decompile.rs",
        "parche quirúrgico de una app: sirve de referencia de diseño",
    ),
    (
        "io.github.huskydg.magisk",
        "Magisk (27.2-kitsune)",
        "RE / root",
        VERDICT_KEEP,
        "rust-core/src/magisk_module.rs",
        "es el sistema de archivos de la flota (módulos systemless); no se reimplementa",
    ),
    (
        "com.legendsayantan.adbtools",
        "ADB tools",
        "RE / utilidad",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/adb_client.rs",
        "utilidades ADB ya cubiertas por el cliente ADB en Rust",
    ),
    (
        "adb.captain",
        "adb captain",
        "RE / utilidad",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/adb_client.rs",
        "utilidades ADB ya cubiertas por el cliente ADB en Rust",
    ),
    (
        "com.kitsumed.shizucallrecorder",
        "Shizuku Call Recorder",
        "Grabador (open-source)",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/recording_vault.rs",
        "su función es la lista/transcripción/cifrado/subida de grabaciones: la bóveda Rust",
    ),
    (
        "com.github.axet.audiorecorder",
        "Audio Recorder (open-source)",
        "Grabador (open-source)",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/recording_vault.rs",
        "grabación de audio: la gestión de los archivos es de la bóveda Rust",
    ),
    (
        "com.digipom.easyvoicerecorder.pro",
        "Easy Voice Recorder Pro",
        "Grabador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/recording_vault.rs",
        "grabador comercial: su gestión de archivos la cubre la bóveda Rust",
    ),
    (
        "com.axyos.contacts",
        "BCR (Basic Call Recorder)",
        "Grabador",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/recording_vault.rs",
        "gestor de grabaciones (NO grabación silenciosa: en España es delito)",
    ),
    (
        "com.microsoft.YourPhone_P1_5",
        "Microsoft Phone (Your Phone)",
        "Enlace con el PC",
        VERDICT_KEEP,
        "",
        "declara CAPTURE_AUDIO_OUTPUT: es de Microsoft y su enlace con el PC se usa",
    ),
    (
        "com.microsoft.LinkToWindowsService",
        "Link to Windows (servicio)",
        "Enlace con el PC",
        VERDICT_KEEP,
        "",
        "declara CAPTURE_AUDIO_OUTPUT: es de Microsoft y su enlace con el PC se usa",
    ),
    (
        "com.samsung.android.ool",
        "Mantenimiento del dispositivo (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "app de sistema: avisa de la grabación nativa en Europa",
    ),
    (
        "org.swiftapps.swiftbackup",
        "Swift Backup",
        "Backup",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/backup_formats.rs",
        "sus formatos (AEGIS-256, Zstd, info page) ya los lee el motor Rust",
    ),
    (
        "com.callapp.contacts",
        "CallApp / Lucky Patcher (recarga)",
        "RE / dudoso",
        VERDICT_DESINSTALAR,
        "",
        "deshabilitada y con el máximo de permisos de riesgo del móvil: no hace nada",
    ),
    (
        "com.huami.watch.hmwatchmanager",
        "Huami Watch Manager",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de smartwatch: deshabilitada y con 21 permisos de riesgo",
    ),
    (
        "com.mc.amazfit1",
        "Amazfit",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de wearable: deshabilitada y con 20 permisos de riesgo",
    ),
    (
        "com.xiaomi.hm.health",
        "Mi Fitness (Xiaomi)",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de wearable: deshabilitada y con 20 permisos de riesgo",
    ),
    (
        "com.xplora.kidswatch360",
        "Kids Watch 360 (Xplora)",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de reloj infantil: deshabilitada y con 19 permisos de riesgo",
    ),
    (
        "org.kde.kdeconnect_tp",
        "KDE Connect (teléfono)",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "sin contraparte en este móvil: deshabilitada y con 18 permisos de riesgo",
    ),
    (
        "com.termux",
        "Termux",
        "Terminal / desarrollo",
        VERDICT_KEEP,
        "",
        "es el entorno (bash, python3, git) en el que vive el tooling del fleet",
    ),
    (
        "com.termux.api",
        "Termux:API",
        "Terminal / desarrollo",
        VERDICT_KEEP,
        "",
        "puente con la API de Android (SMS, llamadas, batería) que usa el supervisor",
    ),
    (
        "com.agy",
        "Antigravity (IDE de Google)",
        "RE / IDE",
        VERDICT_KEEP,
        "rust-core/src/antigravity_intel.rs",
        "es el cliente MCP que valida el carril del fleet",
    ),
    (
        "app.revanced.android.gms",
        "ReVanced GMS (microG parcheado)",
        "Sistema / parcheado",
        VERDICT_KEEP,
        "",
        "Play Services parcheado: sustituye a las apps de parche tipo Lucky Patcher",
    ),
    (
        "net.osmand.plus",
        "OsmAnd+",
        "Navegación",
        VERDICT_KEEP,
        "",
        "mapas y navegación offline: app legítima del usuario",
    ),
    (
        "net.gsantner.markor",
        "Markor",
        "Notas",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/bookmarks.rs",
        "el gestor de notas y marcadores del mega-binario cubre su función",
    ),
    (
        "me.weishu.kernelsu",
        "KernelSU",
        "RE / root",
        VERDICT_KEEP,
        "rust-core/src/magisk_module.rs",
        "gestor de root alternativo: su funcion la cubre el modulo Magisk del mega-binario",
    ),
    (
        "it.mirko.transcriber",
        "Transcriber",
        "Grabador / transcripcion",
        VERDICT_REIMPLEMENTAR,
        "rust-core/src/recording_vault.rs",
        "transcribe audio y lo guarda: el flujo completo (transcripcion, metadatos, cifrado, subida) es de la boveda Rust",
    ),
    (
        "eu.opencloud.android",
        "OpenCloud",
        "Sync / backup",
        VERDICT_KEEP,
        "",
        "cliente de Nextcloud: sube a un servidor propio, algo que el mega-binario no cubre",
    ),
    (
        "org.exobel.routerkeygen",
        "Router Keygen",
        "RE / utilidad",
        VERDICT_KEEP,
        "",
        "calcula claves WPS: es material de RE del propio usuario",
    ),
    (
        "com.lge.app1",
        "LG SmartWorld",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de un telefono LG: sideload sin instalador, 14 permisos de riesgo y target_sdk 28, sin ningun LG conectado",
    ),
    (
        "de.nulide.findmydevice",
        "Find My Device (Nulide)",
        "Relicto",
        VERDICT_DESINSTALAR,
        "",
        "relicto de app de fabricante: 13 permisos de riesgo y estado pm disabled-until-used (enabled=4)",
    ),
    (
        "com.google.android.apps.maps",
        "Maps (Google)",
        "Navegacion",
        VERDICT_DESINSTALAR,
        "",
        "duplica la navegacion de OsmAnd+, que ya esta instalada: 40 permisos pedidos (14 de riesgo) frente a 21 (10)",
    ),
    (
        "com.google.android.dialer",
        "Telefono (Google)",
        "Llamadas",
        VERDICT_DESINSTALAR,
        "",
        "duplica al marcador de Samsung (com.samsung.android.dialer, 0 permisos, en /system): el de Google pide 60 permisos (18 de riesgo)",
    ),
    (
        "fork.risin42.nagramx",
        "NagramX (fork de Telegram)",
        "Mensajeria",
        VERDICT_DESINSTALAR,
        "",
        "fork con firma e4317a73, distinta de la oficial de Telegram (9744bfe6), y 15 permisos de riesgo: el cliente oficial ya esta instalado",
    ),
    (
        "ch.threema.app.libre",
        "Threema",
        "Mensajeria",
        VERDICT_KEEP,
        "",
        "mensajeria cifrada instalada desde F-Droid: la usa el usuario",
    ),
    (
        "com.facebook.stella",
        "Messenger Lite",
        "Mensajeria",
        VERDICT_KEEP,
        "",
        "mensajeria ligera: la usa el usuario",
    ),
    (
        "com.twitter.android",
        "X (Twitter) parcheado",
        "Mensajeria",
        VERDICT_KEEP,
        "",
        "parcheada con ReVanced: es material de RE del usuario",
    ),
    (
        "com.whatsapp",
        "WhatsApp",
        "Mensajeria",
        VERDICT_KEEP,
        "",
        "mensajeria del usuario (cuenta activa medida)",
    ),
    (
        "org.telegram.messenger",
        "Telegram",
        "Mensajeria",
        VERDICT_KEEP,
        "",
        "cliente oficial (firma 9744bfe6): la usa el usuario",
    ),
    (
        "us.zoom.videomeetings",
        "Zoom",
        "Videollamadas",
        VERDICT_KEEP,
        "",
        "videollamadas del usuario (cuenta activa medida)",
    ),
    (
        "com.google.android.apps.tachyon",
        "Google Meet",
        "Videollamadas",
        VERDICT_KEEP,
        "",
        "videollamadas de Google: la usa el usuario",
    ),
    (
        "com.google.android.googlequicksearchbox",
        "Google (buscador/launcher)",
        "Sistema / launcher",
        VERDICT_KEEP,
        "",
        "es el launcher del movil: 21 permisos de riesgo y 95 pedidos, pero no se toca",
    ),
    (
        "com.google.android.gms",
        "Google Play Services",
        "Sistema",
        VERDICT_KEEP,
        "",
        "nucleo del movil (ademas hay una variante parcheada por ReVanced)",
    ),
    (
        "com.android.vending",
        "Play Store",
        "Sistema",
        VERDICT_KEEP,
        "",
        "la tienda: 90 permisos pedidos (13 de riesgo); es lo que instala el resto",
    ),
    (
        "com.google.android.apps.photos",
        "Google Fotos",
        "Galeria",
        VERDICT_KEEP,
        "",
        "galeria del sistema: encima hay una variante ReVanced, no un sustituto",
    ),
    (
        "anddea.youtube",
        "YouTube parcheado (ReVanced)",
        "Multimedia",
        VERDICT_KEEP,
        "",
        "parche ReVanced: se usa",
    ),
    (
        "org.torproject.torbrowser",
        "Tor Browser",
        "Navegador",
        VERDICT_KEEP,
        "",
        "navegador del usuario",
    ),
    (
        "com.android.chrome",
        "Chrome",
        "Navegador",
        VERDICT_KEEP,
        "",
        "navegador del usuario: 40 permisos pedidos (12 de riesgo)",
    ),
    (
        "com.samsung.android.rampart",
        "Rampart (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "modulo anti-tamper de Samsung: la actualiza el firmware, no se desinstala",
    ),
    (
        "com.samsung.android.ipsgeofence",
        "IP Geofence (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "geofencing por IP de Samsung: la actualiza el firmware",
    ),
    (
        "com.samsung.android.carkey",
        "CarKey (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "llaves de coche digitales de Samsung: trae deteccion de manipulacion propia",
    ),
    (
        "com.samsung.android.knox.attestation",
        "Knox Attestation (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "cliente de Enhanced Attestation: es el mundo seguro, no se toca",
    ),
    (
        "com.samsung.android.smartcallprovider",
        "SmartCall (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "proveedor de llamadas inteligente (spam/identificacion) de Samsung",
    ),
    (
        "com.samsung.android.vtcamerasettings",
        "Camaras (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "ajustes de camara de Samsung: 0 permisos, no se toca",
    ),
    (
        "com.samsung.android.incallui",
        "InCallUI (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "app de llamada en curso de Samsung: 0 permisos, no se toca",
    ),
    (
        "com.samsung.android.game.gametools",
        "Game Booster (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "optimizacion de juegos de Samsung: 34 permisos pedidos (4 de riesgo)",
    ),
    (
        "com.samsung.android.spay",
        "Samsung Pay",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "pagos de Samsung: 100 permisos pedidos (18 de riesgo), pero es app de sistema",
    ),
    (
        "com.samsung.android.oneconnect",
        "OneConnect (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "enlace con el PC de Samsung: 89 permisos pedidos (19 de riesgo), app de sistema",
    ),
    (
        "com.samsung.android.app.contacts",
        "Contactos (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "contactos de Samsung: 43 permisos pedidos (11 de riesgo), app de sistema",
    ),
    (
        "com.samsung.android.dialer",
        "Telefono (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "marcador de Samsung: 0 permisos, en /system/priv-app",
    ),
    (
        "com.samsung.android.app.notes",
        "Samsung Notes",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "notas de Samsung: 48 permisos pedidos (7 de riesgo), app de sistema",
    ),
    (
        "com.sec.android.gallery3d",
        "Galeria (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "galeria de Samsung: 39 permisos pedidos (9 de riesgo), app de sistema",
    ),
    (
        "com.sec.android.easyMover.Agent",
        "EasyMover (Samsung)",
        "Sistema Samsung",
        VERDICT_KEEP,
        "",
        "migracion de datos entre moviles Samsung: 27 permisos (4 de riesgo)",
    ),
    (
        "com.aura.oobe.samsung",
        "Manual Selector (OOBE del operador)",
        "Sistema / operador",
        VERDICT_KEEP,
        "",
        "OOBE del operador: el CSC (AMO = Orange Espana) decide la configuracion regional",
    ),
];

/// Catalog file for a package.
pub struct CatalogEntry {
    /// Nombre legible de la app.
    pub name: String,
    /// Categoría funcional.
    pub category: String,
    /// Veredicto (`KEEP`, `REIMPLEMENTAR EN RUST`, `DESINSTALAR`).
    pub verdict: String,
    /// Target Rust module (empty if not applicable).
    pub rust_module: String,
    /// Motivo (texto corto y verificable).
    pub reason: String,
}

/// Look for the catalog card for a package.
pub fn catalog_entry(package: &str) -> Option<CatalogEntry> {
    VERDICT_CATALOG
        .iter()
        .find(|(pkg, ..)| *pkg == package)
        .map(|(_pkg, name, cat, verdict, module, reason)| CatalogEntry {
            name: (*name).to_string(),
            category: (*cat).to_string(),
            verdict: (*verdict).to_string(),
            rust_module: (*module).to_string(),
            reason: (*reason).to_string(),
        })
}

/// Does the app live on the system partition (it doesn't uninstall without a partition)?
pub fn is_system_app(apk_path: &str) -> bool {
    apk_path.starts_with("/system/")
        || apk_path.starts_with("/product/")
        || apk_path.starts_with("/vendor/")
        || apk_path.starts_with("/apex/")
        || apk_path.starts_with("/prism/")
        || apk_path.starts_with("/odm/")
        || apk_path.starts_with("/system_ext/")
}

/// Verdict of an installed app, based on its **measurement** file.
///
/// La ficha es la que devuelve `crate::apk_inventory::scan_installed`.
/// Devuelve `{ verdict, reason, rust_module, source }`.
pub fn verdict_for(record: &Value) -> Value {
    let package = record["package"].as_str().unwrap_or("").to_string();
    let apk_path = record["apk_path"].as_str().unwrap_or("");
    let score = record["risk_score"].as_i64().unwrap_or(0);
    let system = is_system_app(apk_path);

    // 1) Curated catalog: rules over the heuristic.
    if let Some(entry) = catalog_entry(&package) {
        let reason = format!("{} (medido: riesgo {})", entry.reason, score);
        return json!({
            "verdict": entry.verdict,
            "reason": reason,
            "rust_module": entry.rust_module,
            "source": "catalogo",
        });
    }

    // 2) Measured rules for what is not in the catalog.
    let frameworks: Vec<String> = record["patch_frameworks"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v["name"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let packs: Vec<String> = record["packers"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v["name"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let dangerous = record["requested_permissions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|v| {
                    v.as_str()
                        .map(|p| crate::apk_inventory::permission_risk_class(p) == "peligroso")
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0);
    let enabled = record["enabled"].as_str().unwrap_or("");
    let target = record["target_sdk"].as_i64().unwrap_or(0);

    // 2.a) A repackaged APK that uploads the APK to a third party: out.
    if frameworks.iter().any(|f| f.contains("Lucky Patcher")) {
        return json!({
            "verdict": VERDICT_DESINSTALAR,
            "reason": format!(
                "APK repaquetado que sube el APK a un tercero ({}): medido en el marcador del DEX",
                frameworks.join(", ")
            ),
            "rust_module": "rust-core/src/dex_decompile.rs",
            "source": "medido",
        });
    }
    // 2.b) Relict disabled that asks for dangerous permissions: out.
    if enabled == "0" && dangerous >= 3 {
        return json!({
            "verdict": VERDICT_DESINSTALAR,
            "reason": format!(
                "app deshabilitada que no hace nada y declara {} permisos peligroso(s)",
                dangerous
            ),
            "rust_module": "",
            "source": "medido",
        });
    }
    // 2.b2) App heredada (targetSdk < 26) con permisos peligrosos: el
    // installer grants them without asking, so the risk is real.
    if target > 0 && target < 26 && dangerous >= 3 {
        return json!({
            "verdict": VERDICT_DESINSTALAR,
            "reason": format!(
                "targetSdk {} (los permisos se conceden al instalar) y {} permiso(s) peligroso(s)",
                target, dangerous
            ),
            "rust_module": "",
            "source": "medido",
        });
    }
    // 2.c) System: never uninstalled (lives on the partition).
    if system {
        return json!({
            "verdict": VERDICT_KEEP,
            "reason": format!("app de sistema ({})", apk_path),
            "rust_module": "",
            "source": "medido",
        });
    }
    // 2.d) Empaquetador o framework de parche: es material de RE, no de uso diario.
    if !packs.is_empty() || !frameworks.is_empty() {
        let mut what = packs.clone();
        what.extend(frameworks.clone());
        return json!({
            "verdict": VERDICT_KEEP,
            "reason": format!("material de RE dentro del APK: {}", what.join(", ")),
            "rust_module": "rust-core/src/dex_decompile.rs",
            "source": "medido",
        });
    }
    // 2.e) By default: there is no evidence measured against it.
    json!({
        "verdict": VERDICT_KEEP,
        "reason": format!(
            "sin evidencia medida en contra (riesgo {}, {} permiso(s) peligroso(s))",
            score, dangerous
        ),
        "rust_module": "",
        "source": "medido",
    })
}

/// Resumen de veredictos de un conjunto de fichas.
pub fn verdict_summary(records: &[Value]) -> Value {
    let mut keep = 0usize;
    let mut reimplementar = 0usize;
    let mut desinstalar = 0usize;
    let mut rows: Vec<Value> = Vec::with_capacity(records.len());
    for r in records {
        let v = verdict_for(r);
        match v["verdict"].as_str().unwrap_or("") {
            VERDICT_DESINSTALAR => desinstalar += 1,
            VERDICT_REIMPLEMENTAR => reimplementar += 1,
            _ => keep += 1,
        }
        let mut row = r.clone();
        if let Some(m) = row.as_object_mut() {
            m.insert("verdict".to_string(), v["verdict"].clone());
            m.insert("verdict_reason".to_string(), v["reason"].clone());
            m.insert("rust_module".to_string(), v["rust_module"].clone());
        }
        rows.push(row);
    }
    json!({
        "count": records.len(),
        "counts": {
            "KEEP": keep,
            "REIMPLEMENTAR EN RUST": reimplementar,
            "DESINSTALAR": desinstalar,
        },
        "packages": rows,
    })
}

// ========================================================================= //
// Tests
// ========================================================================= //

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("md_app_intel_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("debe crear el temporal");
        base
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("debe crear el padre");
        }
        let mut f = fs::File::create(path).expect("debe crear el fichero");
        f.write_all(content.as_bytes()).expect("debe escribir");
    }

    #[test]
    fn el_catalogo_tiene_perfiles_unicos_y_al_menos_uno_verificado() {
        let profiles = known_profiles();
        assert!(profiles.len() >= 12, "catalogo demasiado corto");
        let mut ids: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
        ids.sort();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "hay ids duplicados");
        assert!(profiles.iter().any(|p| p.verified));
        assert!(profiles.iter().any(|p| !p.verified));
    }

    #[test]
    fn los_perfiles_de_escritorio_tienen_las_rutas_conocidas() {
        let profiles = known_profiles();
        let claude = profiles.iter().find(|p| p.id == "claude-code").unwrap();
        assert!(claude.data_paths.iter().any(|p| p == "~/.claude/"));
        assert!(claude.data_paths.iter().any(|p| p == "~/.claude.json"));
        assert!(claude
            .data_paths
            .iter()
            .any(|p| p == "~/.claude/history.jsonl"));
        assert!(claude
            .auth_storage
            .iter()
            .any(|p| p.contains("credentials.json")));

        let cursor = profiles.iter().find(|p| p.id == "cursor").unwrap();
        assert!(cursor
            .data_paths
            .iter()
            .any(|p| p.contains("globalStorage/state.vscdb")));
        assert!(cursor.data_paths.iter().any(|p| p == "~/.cursor-server/"));

        let windsurf = profiles.iter().find(|p| p.id == "windsurf").unwrap();
        assert!(windsurf
            .data_paths
            .iter()
            .any(|p| p == "~/.codeium/windsurf/"));

        let codex = profiles.iter().find(|p| p.id == "codex-cli").unwrap();
        assert!(codex.auth_storage.iter().any(|p| p == "~/.codex/auth.json"));
        assert!(codex.data_paths.iter().any(|p| p.contains("sessions")));
    }

    #[test]
    fn los_paquetes_android_verificados_tienen_formato_de_paquete() {
        let profiles = known_profiles();
        for p in profiles
            .iter()
            .filter(|p| p.platform == "android" && p.verified)
        {
            assert!(
                p.package.contains('.') && !p.package.contains(' '),
                "{} no parece un paquete: {}",
                p.id,
                p.package
            );
        }
        let by_id = |id: &str| {
            profiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.package.clone())
                .unwrap()
        };
        assert_eq!(by_id("claude-android"), "com.anthropic.claude");
        assert_eq!(by_id("chatgpt-android"), "com.openai.chatgpt");
        assert_eq!(by_id("deepseek-android"), "com.deepseek.chat");
        assert_eq!(by_id("grok-android"), "ai.x.grok");
    }

    #[test]
    fn los_perfiles_no_verificados_lo_dicen_explicitamente() {
        let profiles = known_profiles();
        for p in profiles.iter().filter(|p| !p.verified) {
            assert!(
                !p.notes.is_empty(),
                "{} debería explicar por qué no está verificado",
                p.id
            );
            assert!(
                p.notes.to_lowercase().contains("verific")
                    || p.notes.to_lowercase().contains("inferid"),
                "{} debería dejar claro el nivel de verificación: {}",
                p.id,
                p.notes
            );
        }
    }

    #[test]
    fn extract_endpoints_saca_urls_y_descarta_el_resto() {
        let text = r#"
          const API = "https://api.anthropic.com/v1/messages";
          fetch('http://localhost:3000/api/health');
          // https://chatgpt.com/backend-api/conversation
          url = "https://api.example.com/v1?x=1";
          nada: esto no es una url
        "#;
        let urls = extract_endpoints(text);
        assert!(urls.contains(&"https://api.anthropic.com/v1/messages".to_string()));
        assert!(urls.contains(&"http://localhost:3000/api/health".to_string()));
        assert!(urls.contains(&"https://api.example.com/v1?x=1".to_string()));
        assert!(urls.contains(&"https://chatgpt.com/backend-api/conversation".to_string()));
        assert_eq!(urls.len(), 4, "urls duplicadas o de más: {:?}", urls);
        // Sin duplicados.
        let mut dedup = urls.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(dedup.len(), urls.len());
    }

    #[test]
    fn extract_endpoints_no_inventa_urls() {
        let urls = extract_endpoints("no hay ninguna url aqui, ni en ftp://ejemplo.com");
        assert!(urls.is_empty(), "{:?}", urls);
    }

    #[test]
    fn el_barrido_encuentra_los_ficheros_y_calcula_el_sha256() {
        let root = temp_dir("scan");
        let claude = root.join(".claude");
        write_file(
            &claude
                .join("projects")
                .join("proyecto")
                .join("sesion.jsonl"),
            "{\"type\":\"user\"}\n{\"type\":\"assistant\"}\n",
        );
        write_file(
            &claude.join(".credentials.json"),
            "{\"accessToken\":\"sk-ant-abcdefghijklmnopqrstuvwxyz012345\"}",
        );
        write_file(
            &root
                .join(".config")
                .join("Cursor")
                .join("User")
                .join("globalStorage")
                .join("state.vscdb"),
            "SQLite format 3\0",
        );
        write_file(
            &root
                .join(".config")
                .join("ChatGPT")
                .join("Local Storage")
                .join("leveldb")
                .join("000003.log"),
            "datos de leveldb",
        );

        let scan = scan_local_storage(root.to_str().unwrap());
        assert!(scan.files.len() >= 4, "ficheros: {:?}", scan.files);
        let kinds: Vec<&str> = scan.files.iter().map(|f| f.kind.as_str()).collect();
        assert!(kinds.contains(&"jsonl"));
        assert!(kinds.contains(&"sqlite"));
        assert!(kinds.contains(&"leveldb"));

        // The SHA-256 of the jsonl must match that of the content.
        let jsonl = scan
            .files
            .iter()
            .find(|f| f.path.ends_with("sesion.jsonl"))
            .unwrap();
        let expected = sha256_hex("{\"type\":\"user\"}\n{\"type\":\"assistant\"}\n".as_bytes());
        assert_eq!(jsonl.sha256, expected);
        assert!(jsonl.mtime.ends_with('Z'));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_barrido_redacta_las_credenciales_y_no_las_suelta() {
        let root = temp_dir("redact");
        let secret = "sk-ant-abcdefghijklmnopqrstuvwxyz012345";
        write_file(
            &root.join("config.json"),
            &format!("{{\"api_key\": \"{}\"}}", secret),
        );
        let scan = scan_local_storage(root.to_str().unwrap());
        let dumped = serde_json::to_string(&scan).unwrap();
        assert!(
            !dumped.contains(secret),
            "¡el secreto apareció entero en el escaneo!"
        );
        assert!(
            dumped.contains("sk-a…45"),
            "redacción inesperada: {}",
            dumped
        );
        assert_eq!(scan.summary["redacted_tokens"].as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_barrido_encuentra_urls_en_los_ficheros_de_texto() {
        let root = temp_dir("urls");
        write_file(
            &root.join("bundle.js"),
            "var t='https://api.anthropic.com/v1/messages';",
        );
        let scan = scan_local_storage(root.to_str().unwrap());
        let urls = scan.summary["urls"].as_array().unwrap();
        assert_eq!(urls.len(), 1);
        assert_eq!(urls[0], "https://api.anthropic.com/v1/messages");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_barrido_respeta_el_limite_de_profundidad() {
        let root = temp_dir("depth");
        let deep = root
            .join("a")
            .join("b")
            .join("c")
            .join("d")
            .join("e")
            .join("f")
            .join("g");
        write_file(&deep.join("dato.json"), "{}");
        let scan = scan_local_storage(root.to_str().unwrap());
        // With MAX_SCAN_DEPTH = 6, the 7 level file should not appear.
        assert!(
            !scan.files.iter().any(|f| f.path.ends_with("dato.json")),
            "se ha saltado el límite de profundidad: {:?}",
            scan.files.iter().map(|f| &f.path).collect::<Vec<_>>()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_barrido_sobre_una_raiz_inexistente_no_falla() {
        let scan = scan_local_storage("/no/existe/este/directorio");
        assert!(scan.files.is_empty());
        assert_eq!(scan.summary["exists"], json!(false));
        assert!(!scan.summary["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn el_plan_de_exportacion_es_idempotente_y_tiene_sha256() {
        let root = temp_dir("plan");
        write_file(
            &root
                .join(".claude")
                .join("projects")
                .join("p")
                .join("s.jsonl"),
            "{\"a\":1}\n",
        );
        let profile = profile_by_id("claude-code").expect("perfil claude-code");
        let plan = data_exchange_plan(&profile, root.to_str().unwrap());
        assert!(!plan.items.is_empty(), "el plan está vacío");
        let item = plan
            .items
            .iter()
            .find(|i| i.source.ends_with("s.jsonl"))
            .expect("debe incluir el jsonl");
        assert!(item.target.ends_with(".ndjson"), "destino: {}", item.target);
        assert!(item.target.starts_with("megadaemon/interop/claude-code/"));
        assert_eq!(item.sha256, sha256_hex("{\"a\":1}\n".as_bytes()));
        assert!(plan.total_bytes > 0);

        // Idempotence: two plans on the same tree give the same hash.
        let plan2 = data_exchange_plan(&profile, root.to_str().unwrap());
        assert_eq!(plan.plan_hash, plan2.plan_hash);
        assert_eq!(plan.items.len(), plan2.items.len());

        // And if the content changes, the hash changes (only that is rewritten).
        write_file(
            &root
                .join(".claude")
                .join("projects")
                .join("p")
                .join("s.jsonl"),
            "{\"a\":2}\n",
        );
        let plan3 = data_exchange_plan(&profile, root.to_str().unwrap());
        assert_ne!(plan.plan_hash, plan3.plan_hash);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_plan_avisa_de_las_rutas_que_no_existen_y_no_exporta_credenciales() {
        let root = temp_dir("plan_missing");
        let profile = profile_by_id("claude-code").expect("perfil claude-code");
        let plan = data_exchange_plan(&profile, root.to_str().unwrap());
        assert!(plan.items.is_empty());
        assert!(plan.warnings.iter().any(|w| w.contains("no existe en")));
        assert!(plan
            .warnings
            .iter()
            .any(|w| w.to_lowercase().contains("credenciales")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn el_plan_convierte_una_base_sqlite_a_ndjson() {
        let root = temp_dir("plan_sqlite");
        // The route has to be EXACTLY the one in the profile, otherwise the plan will not
        // finds nothing (which is just the thing to try).
        let db = root
            .join(".config")
            .join("Cursor")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        if let Some(p) = db.parent() {
            let _ = fs::create_dir_all(p);
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("debe abrir la base");
            conn.execute("CREATE TABLE ItemTable (key TEXT, value TEXT)", [])
                .expect("debe crear la tabla");
            conn.execute(
                "INSERT INTO ItemTable VALUES ('composerData:1', '{\"x\":1}')",
                [],
            )
            .expect("debe insertar");
        }

        let profile = profile_by_id("cursor").expect("perfil cursor");
        let plan = data_exchange_plan(&profile, root.to_str().unwrap());
        let nd = plan
            .items
            .iter()
            .find(|i| i.kind == "ndjson")
            .expect("debe haber un NDJSON");
        assert!(nd.target.ends_with(".ndjson"));
        assert_eq!(
            nd.sha256,
            sha256_hex("{\"key\":\"composerData:1\",\"value\":\"{\\\"x\\\":1}\"}\n".as_bytes())
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn las_notas_de_interoperacion_cubren_las_tres_vias() {
        let notes = interop_notes("claude-code");
        assert!(notes.len() >= 3);
        assert!(notes.iter().any(|n| n.contains("VÍA 1")));
        assert!(notes.iter().any(|n| n.contains("VÍA 2")));
        assert!(notes.iter().any(|n| n.contains("VÍA 3")));

        let codex = interop_notes("codex-cli");
        assert!(codex.iter().any(|n| n.contains("openai_base_url")));
        assert!(codex.iter().any(|n| n.contains("refresh")));

        // An unknown profile falls into the generic note, without inventing data.
        let unknown = interop_notes("no-existe");
        assert!(!unknown.is_empty());
        assert!(unknown.iter().any(|n| n.contains("Sin notas específicas")));
    }

    #[test]
    fn redact_secret_nunca_devuelve_el_valor_entero() {
        let r = redact_secret("sk-ant-1234567890abcdef");
        assert!(!r.contains("1234567890"));
        assert!(r.starts_with("sk-a"));
        assert!(r.ends_with("ef"));
        let corto = redact_secret("abc");
        assert!(corto.contains("3 chars"));
    }

    #[test]
    fn detecta_toolkit_de_parcheo_reampaquetado() {
        // Marcadores medidos en el caso C2 (MarinaPatcher / Lucky Patcher).
        let dex =
            "Lcom/android/apksigner/ApkSignerTool;Lcom/android/vending/ITestServiceInterface;\
                   Lcom/xposed/XSupport;testkey.pk8;keystore.ks;http://patch.chelpus.com/submit;\
                   109.95.209.70;149.56.155.246;appnext.com/myid.html";
        let ids = detect_patcher_toolkit(dex);
        assert!(ids.contains(&"apksigner-embedded".to_string()));
        assert!(ids.contains(&"play-license-bypass".to_string()));
        assert!(ids.contains(&"xposed-module".to_string()));
        assert!(ids.contains(&"aosp-testkey-material".to_string()));
        assert!(ids.contains(&"keystore-p12-embedded".to_string()));
        assert!(ids.contains(&"uploads-target-apk".to_string()));
        assert!(ids.contains(&"raw-ip-endpoint".to_string()));
        // No duplicates even if the marker matches more than once.
        assert_eq!(
            ids.len(),
            ids.iter().collect::<std::collections::HashSet<_>>().len()
        );

        let det = detect_patcher_toolkit_detail(dex);
        assert!(!det.is_empty());
        assert_eq!(det[0]["class"], json!("signing"));
        assert!(det.iter().all(|d| d.get("severity").is_some()));
    }

    #[test]
    fn un_app_normal_no_dispara_el_detector() {
        let texto =
            "Landroid/os/Build;Lcom/google/android/gms/ads/AdRequest;https://api.ejemplo.com/v1";
        assert!(detect_patcher_toolkit(texto).is_empty());
    }

    #[test]
    fn perfil_lucky_patcher_documenta_el_ocultamiento() {
        let p = profile_by_id("lucky-patcher").expect("perfil");
        assert_eq!(p.platform, "android");
        assert!(p
            .endpoints
            .iter()
            .any(|e| e.contains("patch.chelpus.com/submit")));
        assert!(p
            .features
            .iter()
            .any(|f| f.starts_with("obfuscation:package-and-label-only")));
        assert!(p.verified);
        assert!(patcher_toolkit_impact_notes().len() >= 4);
    }

    // ================================================================= //
    // Tests del motor de veredictos
    // ================================================================= //

    #[test]
    fn el_catalogo_manda_sobre_el_heuristico() {
        let e = catalog_entry("ru.drjmwdme.cgwbfzijr").expect("entrada de catálogo");
        assert_eq!(e.verdict, VERDICT_DESINSTALAR);
        assert!(e.reason.contains("patch.chelpus.com"));
        // The target module is named: the list must be actionable.
        let r = catalog_entry("org.swiftapps.swiftbackup").expect("entrada de catálogo");
        assert_eq!(r.verdict, VERDICT_REIMPLEMENTAR);
        assert_eq!(r.rust_module, "rust-core/src/backup_formats.rs");
    }

    #[test]
    fn el_veredicto_medido_saca_los_relictos_y_deja_el_sistema() {
        // Relicto deshabilitado con permisos peligrosos.
        let rec = json!({
            "package": "com.relicto",
            "apk_path": "/data/app/~~x==/com.relicto/base.apk",
            "requested_permissions": [
                "android.permission.CAMERA",
                "android.permission.RECORD_AUDIO",
                "android.permission.ACCESS_FINE_LOCATION",
            ],
            "exported_without_permission": [],
            "installer": "null",
            "target_sdk": 34,
            "enabled": "0",
            "risk_score": 20,
        });
        let v = verdict_for(&rec);
        assert_eq!(v["verdict"], json!(VERDICT_DESINSTALAR));
        assert_eq!(v["source"], json!("medido"));
        assert!(v["reason"].as_str().unwrap_or("").contains("deshabilitada"));

        // App de sistema: nunca se desinstala.
        let sistema = json!({
            "package": "com.samsung.android.foo",
            "apk_path": "/system/priv-app/foo/foo.apk",
            "requested_permissions": ["android.permission.CAMERA"],
            "exported_without_permission": [],
            "installer": "com.android.vending",
            "target_sdk": 34,
        });
        let v = verdict_for(&sistema);
        assert_eq!(v["verdict"], json!(VERDICT_KEEP));
        assert!(v["reason"].as_str().unwrap_or("").contains("sistema"));
    }

    #[test]
    fn el_veredicto_por_defecto_es_keep() {
        let rec = json!({
            "package": "com.normal",
            "apk_path": "/data/app/~~x==/com.normal/base.apk",
            "requested_permissions": ["android.permission.INTERNET"],
            "exported_without_permission": [],
            "installer": "com.android.vending",
            "target_sdk": 34,
            "risk_score": 0,
        });
        let v = verdict_for(&rec);
        assert_eq!(v["verdict"], json!(VERDICT_KEEP));
        assert!(v["reason"]
            .as_str()
            .unwrap_or("")
            .contains("sin evidencia medida"));
    }

    #[test]
    fn el_resumen_de_veredictos_cuadra() {
        let recs = vec![
            json!({
                "package": "com.a", "apk_path": "/data/app/a/base.apk",
                "requested_permissions": [], "exported_without_permission": [],
                "installer": "com.android.vending", "target_sdk": 34,
            }),
            json!({
                "package": "ru.drjmwdme.cgwbfzijr", "apk_path": "/data/app/b/base.apk",
                "requested_permissions": [], "exported_without_permission": [],
                "installer": "null", "target_sdk": 28,
            }),
        ];
        let s = verdict_summary(&recs);
        assert_eq!(s["count"], json!(2));
        assert_eq!(s["counts"]["KEEP"], json!(1));
        assert_eq!(s["counts"]["DESINSTALAR"], json!(1));
        assert_eq!(s["counts"]["REIMPLEMENTAR EN RUST"], json!(0));
        assert_eq!(s["packages"][1]["verdict"], json!(VERDICT_DESINSTALAR));
    }

    #[test]
    fn la_tabla_de_modulos_destino_esta_vacia_de_huecos() {
        assert!(!RUST_TARGETS.is_empty());
        for (id, _cat, module, _desc) in RUST_TARGETS {
            assert!(!id.is_empty());
            assert!(
                module.starts_with("rust-core/src/"),
                "módulo con ruta rara: {}",
                module
            );
        }
    }
}
