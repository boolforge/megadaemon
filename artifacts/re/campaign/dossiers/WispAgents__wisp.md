# WispAgents/wisp

- URL: https://github.com/WispAgents/wisp
- License: MIT | Language: Rust | Stars: 20 | Last push: 2026-12-03
- Size: 7568 files

## Que es
"Wisp Agents: tus agentes de código, como código". Declares en el repo los agentes que quieres, los ejecuta en paralelo (Claude Code, Codex, Cursor, opencode…), y rastrea **cada línea que escriben**. Incluye worktrees de git, un harness propio (`wisp-harness-kit`), un kernel, una API y una UI tipo Electron.

## Stack
Rust, workspace grande: `crates/wisp-api`, `crates/wisp-kernel`, `crates/wisp-harness-kit`, `crates/wisp-envmask`, más `apps/grid/` (el servidor con SSO SAML/SCIM, teams, tunnels, mail, etc.) y una app Electron. Server-side rendering propio (`wisp-api/src/statics/html.rs`, `pack.rs`). SQL (`wisp-api/src/v2_store.rs`).

## Arquitectura
- `crates/wisp-kernel/src/` — el núcleo: `activate.rs`, `activation.rs`, `call.rs`, `caps.rs` (capacidades), `decl.rs` (declaración de agentes), más `wisp-kernel` como kernel del harness.
- `crates/wisp-harness-kit/src/` — el kit del harness: `detect.rs` (detectar el harness del repo), `drive.rs` (conducirlo), `parser.rs`, `protocol.rs`, `event.rs`, `tracker.rs` (rastreo de líneas escritas), `wip.rs` (trabajo en curso), `probe.rs`, `golden.rs` (golden tests), `commands/` (`argv.rs`, `files.rs`, `heredoc.rs`, `shell.rs`, `system.rs`, `tools.rs`, `url.rs`, `vcs.rs`), `lines.rs`, `re.rs`, `js.rs`.
- `crates/wisp-envmask/src/` — **enmascarado de entorno y escaneo de secretos**: `lib.rs`, `secret_scan.rs`.
- `crates/wisp-api/src/` — la API: `router.rs`, `v2.rs`, `v2_actor.rs`, `v2_store.rs`, `auth.rs`, `guard.rs`, `idem.rs` (idempotencia), `trust.rs`, `edge.rs`, `egress.rs`, `preview.rs`, `sync.rs`, `sse_enc.rs`.
- `apps/grid/src/` — multi-tenancy: `saml/`, `scim*.rs`, `teams*.rs`, `secrets/` (con `master.rs`), `tunnels.rs`, `mail/`, `sandboxes.rs`.

## Las tres mejores ideas
1. **El agente se declara en el repo, y "detect" lo reconoce** (`crates/wisp-harness-kit/src/detect.rs`, `decl.rs`, `caps.rs`). Un agente es un artefacto declarativo versionado junto al código, con capacidades declaradas. *Por qué es buena*: hace que la configuración del equipo de agentes viaje con el proyecto y sea revisable en un PR — la misma razón por la que un CI pipeline es un fichero. *Dónde*: `crates/wisp-harness-kit/src/detect.rs`, `crates/wisp-kernel/src/decl.rs`.
2. **El harness kit con "golden tests" y un tracker de líneas escritas** (`crates/wisp-harness-kit/src/golden.rs`, `tracker.rs`, `lines.rs`, `wip.rs`). El kit sabe qué output del harness es esperado (golden) y rastrea exactamente qué líneas cambió cada agente. *Por qué es buena*: convierte "el agente dijo que lo hizo" en "estas 37 líneas cambiaron", verificable por diff. Es la pieza que hace auditable un agente. *Dónde*: `crates/wisp-harness-kit/src/tracker.rs`, `golden.rs`.
3. **Enmascarado de entorno + escaneo de secretos antes de persistir** (`crates/wisp-envmask/src/secret_scan.rs`, `crates/wisp-envmask/src/lib.rs`). Una lista de 13 patrones (private keys, tokens de GitHub/Anthropic/OpenAI/AWS/Google/Slack/Discord/Stripe/npm, JWT, password en URL, y un patrón genérico "clave = valor de 16+ chars") se comprueba contra **cada string** del comando o URL de un conector y contra cada string de las specs de una fórmula — porque un token pegado ahí acabaría en el almacén, no en el fichero de secretos. *Por qué es buena*: el escaneo no está donde se guarda el secreto, sino donde se *usa*, que es donde se fuga. *Dónde*: `crates/wisp-envmask/src/secret_scan.rs`, función `generic_value`.

## Qué podría tomar MegaDaemon
- **Agentes declarativos versionados en el repo**: si MegaDaemon delega a subagentes, que la definición del subagente (rol, modelo, herramientas permitidas, presupuesto) sea un fichero declarativo en el repositorio, con capacidades declaradas. Punto de integración: el registro de agentes del motor de delegación en `rust-core/src/`.
- **Tracker de líneas escritas**: para que la Web UI pueda mostrar "qué cambió este agente", MegaDaemon necesita diffs por turno, no sólo texto. Punto de integración: el módulo de *changes* de `rust-core/src/` (si no existe, crear uno) y su visualización en la UI.
- **Escaneo de secretos en el punto de uso**: el motor de delegación de MegaDaemon pasa URLs, comandos y ficheros a los agentes; todos esos strings deberían pasar por un escáner de secretos antes de grabarse en el transcript o en la base. Punto de integración: el módulo de redacción/telemetría de `rust-core/src/` (complementa al de `askcodex`).
- **Idempotencia en la API** (`wisp-api/src/idem.rs`): si la UI web reintenta una mutación, debe ser segura. Aplicable al bus de la Web UI de MegaDaemon.
- **Enmascarado de entorno** (`wisp-envmask/src/lib.rs`): los subagentes no deberían heredar todas las variables de entorno del daemon (especialmente las que llevan tokens).

### Puerto directo

**Puerto directo:** `crates/wisp-harness-kit/src/detect.rs` (`version_triple`, `efforts_from_help`, `patterns_compile`) -> `rust-core/src/agent_adapters.rs`.
**Puerto directo:** `crates/wisp-harness-kit/src/tracker.rs` (`Tracker`, `changed`, `wants_snapshot`) -> `rust-core/src/agent_digest.rs`.
**Puerto directo:** `crates/wisp-envmask/src/secret_scan.rs` (`scan_secrets`, `mask_secrets`, `PATTERNS`) -> `rust-core/src/crypto_scan.rs`.
**Puerto directo:** `crates/wisp-api/src/idem.rs` (`Idempotency`, `forget_oldest`) -> `rust-core/src/webui.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).