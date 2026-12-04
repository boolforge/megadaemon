# raine/claude-code-proxy

- URL: https://github.com/raine/claude-code-proxy
- License: MIT | Language: Rust | Stars: 733 | Last push: 2026-11-28T11:19:48Z
- Size: 191 files

## Que es
claude-code-proxy: mantiene la experiencia de Claude Code (herramientas, skills, hooks, subagentes, integración con el editor) y traduce su tráfico Anthropic hacia proveedores con suscripción (ChatGPT/Codex, Kimi, Grok, OpenCode Go, Cursor Agent). Un único proceso local gestiona la autenticación de proveedor, el routing por modelo, la traducción de protocolo, el streaming y el diagnóstico; el monitor integrado muestra sesiones, peticiones activas y recientes, errores, tokens y throughput.

## Stack
Rust (~3,16 MB) con `src/anthropic/` (`schema.rs`, `sse.rs`, `error.rs`), `src/openai_compat/` (`request.rs`, `response.rs`, `stream.rs`), `src/providers/codex/` (auth: `browser_login.rs`, `device.rs`, `jwt.rs`, `pkce.rs`, `token_store.rs`; más `chat_completions/`, `client.rs`, `compaction.rs`, `continuation.rs`, `count_tokens.rs`, `events.rs`, `images.rs`), `src/monitor.rs` (+ `mock.rs`, `remote.rs`, `snapshot.rs`), `src/auth.rs`, `src/config.rs`, `src/project.rs`, `src/provider.rs`. Docs en Astro con contenido MDX y un `llms.txt` para LLMs. Instaladores `scripts/install.sh`, `Justfile`, Nix.

## Arquitectura
- `src/anthropic/`: la forma del cliente (schema + SSE + errores).
- `src/openai_compat/`: la traducción hacia OpenAI.
- `src/providers/codex/`: el proveedor concreto, con su auth (device, browser login, PKCE, JWT, almacén de tokens) y sus extras (`count_tokens.rs`, `compaction.rs`, `continuation.rs`).
- `src/monitor.rs`: el monitor en vivo, con `mock.rs` para pruebas y `snapshot.rs`/`remote.rs` para el acceso remoto.
- `docs/src/content/docs/reference/compatibility-and-limitations.md`: la matriz de compatibilities y límites, como documento de primera clase.

## Las tres mejores ideas
1. **Documentación para modelos en `llms.txt`, además de la humans.** El README enlaza `https://claude-code-proxy.raine.dev/llms.txt`. Por qué es buena: un agente que llega al repo (o a la web del producto) recibe un índice legible por máquina; es la versión "web" de la idea de `.agents/skills/writing-for-agents/` de otra tanda, y encaja con el `skills.rs` de MegaDaemon y con su Web UI. DÓNDE: `docs/` (configuración de la web) y el `llms.txt` publicado.
2. **Los límites de compatibilidad como documento de referencia de primera clase.** `docs/src/content/docs/reference/compatibility-and-limitations.md`, junto a `providers/*.md` (uno por proveedor) y `using/switching-models-and-backends.md`. Por qué es buena: cuando el producto traduce entre protocolos, el conjunto de "esto no funciona" es tan importante como el "esto sí"; y un documento por proveedor permite citar la limitación concreta. DÓNDE: `docs/src/content/docs/reference/` y `docs/src/content/docs/providers/`.
3. **El monitor como parte del producto, no como extra, y con modo mock para poder probarlo.** `src/monitor.rs` muestra "sesiones, peticiones activas y recientes, errores, uso de tokens y throughput", y `src/monitor/mock.rs` permite ejercitarlo sin red. Por qué es buena: un gateway sin visibilidad es una caja negra; y el mock es lo que permite testear el monitor en CI. DÓNDE: `src/monitor.rs`, `src/monitor/mock.rs`, `src/monitor/snapshot.rs`.

## Qué podría tomar MegaDaemon
- **`llms.txt` para la documentación del daemon**: el daemon expone MCP, ACP y una Web UI; un `llms.txt` (o `docs/for-llm/`, como en rust-genai) que le diga a un agente qué es MegaDaemon, qué comandos tiene y cuándo usarlos es de un costeridículo y un rendimiento alto. Directamente aplicable a `rust-core/src/skills.rs` y `mcp_server.rs`.
- **Documento de límites de compatibilidad** para `rust-core/src/provider_catalog.rs` y `antigravity_endpoint.rs`: "qué parte del protocolo de cada proveedor no está soportada" es información que un agente necesita para no perder tiempo.
- **Monitor de gateway con modo mock** para `telemetria.rs` y la Web UI: poder ver sesiones, peticiones, errores, tokens y throughput del daemon, y poder probarlo sin tocar la red.
- **`count_tokens.rs` / `compaction.rs` / `continuation.rs`** como módulos explícitos: contar tokens, compactar contexto y continuar una sesión son operaciones de primer nivel; MegaDaemon las tiene dispersas en `agent_digest.rs` y `acp_sesion_store.rs` y merece la pena separarlas.

- **Puerto directo:** `src/monitor.rs` (`MonitorStore / request_started / request_completed / Throughput`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `src/providers/codex/auth/token_store.rs` (`CodexTokenStore / save_auth / load_auth`) -> `rust-core/src/api_key.rs`.
- **Puerto directo:** `src/providers/codex/count_tokens.rs` (`conteo de tokens del upstream`) -> `rust-core/src/agent_digest.rs`.
- **Puerto directo:** `src/providers/codex/compaction.rs` (`compactacion en el proveedor`) -> `rust-core/src/compaction_epoch.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto de relay de suscripción**: el caso de uso (usar Claude Code con un ChatGPT Pro) roza los términos de ambos servicios. Para MegaDaemon se toman los patrones de documentación, monitor y módulos, no el producto.
- **Translated-anything**: la traducción entre protocolos es donde aparecen los bugs silenciosos; la lección para MegaDaemon es *más* verificación (fixtures, paridad), no menos.
- **733 estrellas pero 191 ficheros**: es el repo más popular de la tanda, y aun así es un producto de una función; conviene no sobreestimar su Generalidad.
