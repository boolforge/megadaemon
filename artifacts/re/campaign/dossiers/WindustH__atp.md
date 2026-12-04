# WindustH/atp

- URL: https://github.com/WindustH/atp
- License: MIT | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 1801 files

## Que es
"ATP (all-the-platforms)": una sola línea de comandos para 40+ plataformas (Zhihu, Xiaohongshu, Weibo, Bilibili, Douyin, WeChat, Telegram, Discord, YouTube, TikTok, Reddit, X…) con la misma semántica: `search`, `hot`, `feed`, `read`, `comments`, `user`, `post`, `download`, `chats`, `messages`, `send`, `listen`. Funciona para personas en la terminal y para agentes vía salida JSON/YAML estable y un servidor MCP.

## Stack
Rust, workspace con un crate por plataforma (`crates/atp-*`: `atp-bilibili`, `atp-xhs`, `atp-telegram`, `atp-amap`, `atp-alibaba`, `atp-51job`, `atp-1point3acres`…) y un núcleo `crates/atp-core/`. HTTP con *fingerprint* de Chrome (`atp-core/src/chrome.rs`), `atp-core/src/http.rs` con cookie jar, pacing y reintentos. `atp-core/src/mcp.rs` sirve todo por MCP. Docs de formato en `docs/output.md` y de arquitectura en `docs/architecture.md`.

## Arquitectura
- `crates/atp-core/src/platform.rs` — el trait `Platform` y `PlatformInfo` estático que cada plataforma implementa; `platforms.rs` el registro.
- `crates/atp-core/src/model.rs` — los modelos **normalizados**: posts, usuarios, comentarios, mensajes; iguales en todas las plataformas.
- `crates/atp-core/src/app.rs` + `cli.rs` — el conjunto de comandos compartido y el despacho; `output.rs` — el sobre de salida (tabla humana o JSON/YAML).
- `crates/atp-core/src/http.rs` + `chrome.rs` — HTTP con fingerprint de navegador, cookie jar, pacing educado y reintentos; `verify.rs`, `token.rs`, `qr.rs`, `oauth.rs` — autenticación por QR, token y OAuth.
- `crates/atp-core/src/paging.rs` — paginación con cursor; `tab.rs` — un tab de navegador real para plataformas que sólo un browser obtiene.
- `crates/atp-core/src/browser.rs` — automatización de navegador; `credentials.rs`, `store.rs` — sesiones guardadas localmente.
- `crates/atp-core/src/mcp.rs` — la exposición MCP.
- `crates/atp-core/src/error.rs` — `ErrorCode` estable: el código de error es parte del contrato.

## Las tres mejores ideas
1. **Un sobre de salida único con códigos de error estables para todas las plataformas** (`crates/atp-core/src/output.rs`, `crates/atp-core/src/error.rs`). El resultado de `search`, `post`, `messages` o `comments` tiene siempre los mismos campos, y el error es un código, no un string. *Por qué es buena*: un agente que consume esta salida puede ramificar sobre el código de error, no sobre un parseo de texto; y el JSON es estable como contrato versionado. *Dónde*: `crates/atp-core/src/output.rs`, `crates/atp-core/src/error.rs`.
2. **El mismo verbo significa lo mismo en todas las plataformas, y `atp platforms` declara el soporte** (`crates/atp-core/src/app.rs`, `platform.rs`, `platforms.rs`). El verbo es la abstracción; la plataforma es la implementación. *Por qué es buena*: permite que el agente y el usuario aprendan una vez; y la declaración explícita de soporte ("esto no está implementado aquí") evita la sorpresa. *Dónde*: `crates/atp-core/src/app.rs`, el catálogo en `platforms.rs`.
3. **Códigos de error como contrato, con reintentos y captcha "en tus manos"** (`error.rs` + `browser.rs` + `http.rs`). Cuando el sitio pide verificación humana, se abre en el navegador del usuario con su sesión y el comando continúa; y las peticiones "parecen ordinarias" por fingerprint, firmas por plataforma y pacing. *Por qué es buena*: distingue dos clases de error — "transitorio/reintentable" y "requiere humano" — y cada una tiene un tratamiento automático distinto. *Dónde*: `crates/atp-core/src/error.rs` (`ErrorCode`), `crates/atp-core/src/browser.rs`.

## Qué podría tomar MegaDaemon
- **Contrato de salida único para las herramientas del motor de delegación**: si MegaDaemon expone herramientas (a subagentes, a la UI, a MCP), el patrón "un sobre estable + código de error tipado" evita que cada herramienta invente su propio formato. Punto de integración: el tipo de retorno de las herramientas en `rust-core/src/` y el serializador de la API de la Web UI.
- **Verbos unificados y catálogo de capacidades**: el motor de delegación de MegaDaemon podría exponer un verbo canónico (`read`, `search`, `edit`, `run`) que mapee a backends distintos (Claude Code, Codex, filesystem, MCP servers), con un catálogo que declare qué soporte tiene cada backend. Punto de integración: el registro de backends/herramientas de `rust-core/src/`.
- **Captcha en manos del usuario como estado explícito**: un gate de MegaDaemon que se bloquea esperando a un humano debe poder expresar "esperando aprobación" como un estado de primera clase, no como un error.
- **Paginación con cursor**: para listados largos de tareas, el patrón `--cursor` que continúa exactamente donde paró.

### Puerto directo

**Puerto directo:** `crates/atp-core/src/error.rs` (`ErrorCode`, `Outcome`, `Error.with_outcome`) -> `rust-core/src/agent_loop.rs`.
**Puerto directo:** `crates/atp-core/src/output/mod.rs` (`Envelope`, `SCHEMA_VERSION`, `emit_error`, `Format.resolve`) -> `rust-core/src/webui.rs`.
**Puerto directo:** `crates/atp-core/src/paging.rs` (`split_cursor`, `join_cursor`, `collect_within`) -> `rust-core/src/job_queue.rs`.
**Puerto directo:** `crates/atp-core/src/mcp/mod.rs` (`serve`, `INSTRUCTIONS`, `VERSIONS`) -> `rust-core/src/mcp_server.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).