# mklab-se/pidge

- URL: https://github.com/mklab-se/pidge
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 205 files

## Que es

"El cliente de correo y calendario para tu agente de IA". pidge deja que Claude Code, Codex,
Copilot, Claude.ai o ChatGPT trabajen sobre el buzon y el calendario reales, de forma segura.
Soporta Microsoft 365, Outlook.com y Gmail.
Se ofrece como CLI y como servidor MCP. La palabra clave del producto es **"safe"**: el agente
opera sobre la bandeja real, asi que el control de lo que puede hacer es parte del diseno.

## Stack

- Workspace Cargo: `crates/pidge-core`, `crates/pidge-gmail`, `crates/pidge-mcp`,
  `crates/pidge` (CLI).
- Publicado en crates.io (`pidge`), con release en GitHub yformula de Homebrew.
- Backends de secretos, preferencias y actividad **inyectables**; motor de busqueda configurable
  (`markitdown_from_env`).
- Tests por modulo en los crates.

## Arquitectura

- **La costura del proveedor** (`crates/pidge-core/src/provider.rs`, `16 KB`):
  "la costura del proveedor: lo que pidge necesita de un servicio de correo y calendario".
  El trait `Provider` esta expresado en el **vocabulario del dominio**, no en el del
  servicio: `MailItem`, `MailSync`, `SearchQuery`, `MailChange`,
  `DraftKind`, `DraftSpec`, `Draft`, `FolderInfo`, `Folder`,
  `BulkHint`, `UnsubscribeHeaders`, `EventSpec`, `EventWhen`,
  `EventPatch`, `Rsvp`, `BusyBlock`, `PersonHint`, `ProviderError`,
  `ProviderKind`.
- **Configuracion** (`crates/pidge-core/src/config.rs`): `Config`, `GoogleClient`,
  `Defaults`, `ClassifyConfig`. Y la del proceso MCP
  (`crates/pidge-mcp/src/config.rs`): "configuracion del proceso, leida una sola vez desde
  el entorno al arrancar"; `SecretsBackend`, `PrefsBackend`, `ActivityBackend`,
  `LogFormat`, `log_format_from_env()`, `EngineConfig`,
  `DEFAULT_REDIRECT_HOSTS`, `markitdown_from_env()`.
- **Proveedor de Gmail** (`crates/pidge-gmail/src/provider.rs`, `44 KB`):
  `GMAIL_BASE`, `CALENDAR_BASE`, `FETCH_CONCURRENCY`, `SYNC_PAGE`,
  `BATCH_MODIFY_MAX`, `CURSOR_VERSION`, `GmailProvider`.
- **Sesion MCP** (`crates/pidge/src/commands/mcp_session.rs`, `24 KB`):
  "fontaneria compartida de busqueda de sesion y RPC para cada subcomando `pidge mcp`";
  `trait McpCalls`, `candidate_backends()`, `backend_name()`.

## Las tres mejores ideas

1. **La costura del proveedor habla el idioma del DOMINIO, no el del servicio.**
   `crates/pidge-core/src/provider.rs` declara `trait Provider` con `MailItem`,
   `MailSync`, `SearchQuery`, `MailChange`, `DraftSpec`, `EventSpec`,
   `EventPatch`, `Rsvp`, `BusyBlock`, `PersonHint`, `FolderInfo`,
   `UnsubscribeHeaders`, `BulkHint` y `ProviderError`. Ninguno de esos tipos
   es de Gmail o de Microsoft: son de pidge.
   Por que es buena: el nucleo no sabe quien es el proveedor, asi que anadir Microsoft 365 no
   toca el nucleo, y el nucleo se puede probar con un proveedor falso. Es la misma disciplina que
   hace que el catalogo de capacidades de MegaDaemon sea utilizable.
   Donde esta: `crates/pidge-core/src/provider.rs`.

2. **La configuracion se lee UNA vez al arrancar y los backends son inyectables.**
   `crates/pidge-mcp/src/config.rs` lo dice literalmente: "configuracion del proceso, leida
   una sola vez desde el entorno al arrancar", con `SecretsBackend`, `PrefsBackend` y
   `ActivityBackend` como enums que eligen implementacion, mas `LogFormat` y
   `markitdown_from_env()`.
   Por que es buena: leer la configuracion una vez elimina la clase de fallos en la que el
   estado cambia a mitad de una operacion y dos partes del sistema ven valores distintos. Y los
   backends como enum son la forma de tener una implementacion real y otra de pruebas sin
   cambiar el nucleo. Es justo lo que necesita un daemon que tiene que funcionar tanto en un
   movil real como en CI.
   Donde esta: `crates/pidge-mcp/src/config.rs` y `crates/pidge/src/commands/mcp_session.rs`
   (`candidate_backends()`, `backend_name()`).

3. **La sincronizacion incremental con cursor VERSIONADO y limites de lote.**
   `crates/pidge-gmail/src/provider.rs` declara `CURSOR_VERSION`, `SYNC_PAGE`,
   `FETCH_CONCURRENCY` y `BATCH_MODIFY_MAX`.
   Por que es buena: el cursor versionado permite detectar que el formato del cursor cambio (por
   ejemplo, tras una actualizacion del proveedor) y empezar de nuevo en vez de interpretar mal
   los datos. Y los limites de concurrencia y de lote evita que sincronizar un buzon grande
   agote la memoria o dispare el rate limit del proveedor.
   Donde esta: `crates/pidge-gmail/src/provider.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/delegate.rs` y
  `rust-core/src/providers.rs`.**
  La idea de la costura del proveedor en el vocabulario del dominio encaja directamente con el
  motor de delegacion: el `DelegationTask` y el `PlanStep` ya son el vocabulario, y
  `has_capabilities(account, task)` es el filtro. Concreto: que la pregunta al proveedor
  sea "puedes hacer esta clase de tarea" y no "¿eres este proveedor?".
  Ganancia: anadir un proveedor deja de tocar la logica de reparto.
- **Punto de integracion secundario: `rust-core/src/api_key.rs` y la configuracion global.**
  La idea de leer la configuracion una vez al arrancar, con backends inyectables, encaja con
  `ApiKeyConfig::load(state_dir)`. Concreto: que el daemon lea su configuracion y sus
  secretos una vez al inicio, y que las decisiones que dependen del entorno (por ejemplo si hay
  keyring, si hay root, si hay red) se resuelvan una vez y no en cada uso.
  Ganancia: comportamiento coherente dentro de un turno y menos lecturas del almacen.
- **Tercero: `rust-core/src/sync.rs` / `rust-core/src/sync_web.rs`.**
  La idea del cursor versionado para la sincronizacion entre instancias encaja con el motor de
  sync: si el formato del estado cambia, el cursor lo dice y se reinicia la sincronizacion en
  lugar de mezclar formatos. Concreto: version del cursor de sync, con deteccion de cambio de
  formato.
- **Tambien: la idea de "el agente opera sobre el buzon real" con un conjunto de operaciones
  estrecho y tipado** (`DraftKind`, `UnsubscribeHeaders`, `BulkHint`) es el
  modelo que MegaDaemon deberia aplicar a las acciones sensibles del movil: un conjunto cerrado
  de operaciones, tipadas, con sus propias evidencias.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/pidge-core/src/provider.rs` (`MailItem, SearchQuery`) -> `rust-core/src/provider_catalog.rs`
- `crates/pidge-mcp/src/config.rs` (`SecretsBackend, PrefsBackend, ActivityBackend`) -> `rust-core/src/api_key.rs`
- `crates/pidge-gmail/src/provider.rs` (`CURSOR_VERSION, SYNC_PAGE, BATCH_MODIFY_MAX`) -> `rust-core/src/sync.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 0 estrellas, 10 issues, creado el 2026-05-13. Proyecto en construccion.
- **Riesgo de privacidad y de seguridad muy alto por dominio:** la herramienta da a un agente
  acceso al correo y al calendario reales. Cualquer adaptacion en MegaDaemon tendria que ir
  por la boveda de secretos y por las vias auditadas, nunca por una lectura directa de las
  credenciales del sistema. La idea que se toma es la **costura del proveedor**, no el acceso a
  los servicios.
- **Limites del analisis:** se leyeron el README (6.3 KB) y la superficie publica de 22 ficheros
  Rust de 205. No se leyeron las implementaciones de `provider.rs` ni de
  `pidge-gmail/src/provider.rs` (`44 KB`), ni el resto de la CLI. El comportamiento
  exacto es NO VERIFICADO.
