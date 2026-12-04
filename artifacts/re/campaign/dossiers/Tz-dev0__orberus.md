# Tz-dev0/orberus

- URL: https://github.com/Tz-dev0/orberus
- License: MIT | Language: Rust (+ TypeScript para la app macOS) | Stars: 5 | Last push: 2026-12-01
- Size: 101 files (47 `.rs`, 11 `.md`), 3,7 MB

## Que es
Elige **la cuenta correcta de Claude Code o Codex según la carpeta en la que estás**: en un repositorio de la empresa arranca con la cuenta de la empresa, en un proyecto personal con la personal, y una regla bloqueada **rechaza** la cuenta equivocada. Es una CLI más una app de barra de menú de macOS. El README es unusually honesto sobre el propósito y sobre los límites: "It is meant for people who hold several legitimate, paid accounts. It does not switch accounts to get around usage limits", y "Not affiliated with Anthropic, OpenAI, Apple or Microsoft".

## Stack
Rust en tres piezas: `core/src/` (25 ficheros, la lógica), `cli/` (con `commands/` y 15 comandos) y `app/` (Tauri, macOS) con `app/src-tauri/` (iconos, capabilities) y `app/src/` (TypeScript, con `i18n.ts`). `docs/` con 8 documentos y 7 imágenes; `scripts/` (4) para builds. Sólo macOS (Apple Silicon e Intel) por ahora; Codex CLI y Windows "en desarrollo, sin fecha".

## Arquitectura
- `core/src/` — el modelo de perfiles y reglas: qué carpeta mapea a qué cuenta, cómo se evalúa una regla y cómo se bloquea una combinación inválida. `core/src/desktop.rs` — el cambio de cuenta de Claude Desktop (cerrar y abrir con los datos del perfil).
- `cli/` — la interfaz de línea de comandos (`cli/src/commands/`, 15 comandos) y `cli/tests/`.
- `app/` — la barra de menú de macOS, con `app/src-tauri/src/data.rs` para los datos y `app/src/main.ts`/`i18n.ts` para la interfaz.

## Las tres mejores ideas
1. **La carpeta determina la identidad, y hay reglas que impiden el uso indebido.** El producto no "cambia de cuenta": **resuelve** la cuenta a partir del directorio de trabajo y, cuando una regla no se cumple, **rechaza** en lugar de caer al valor por defecto. La idea: **la política se aplica por contexto, y el fallo de la política es un refusal explícito**. Dónde vive: `core/src/` (el evaluador de reglas) y la CLI de `cli/src/commands/`.
2. **Avisar de lo que aún no funciona, con honestidad.** El README dibuja una matriz donde las casillas "en desarrollo" están en trazo discontinuo y **sin fecha**, y distingue Claude Code (que ya funciona) de Codex CLI (en desarrollo). La idea: **el estado real de la compatibilidad es parte de la página principal**. Dónde vive: el propio `README.md` y la sección "Where it runs".
3. **Delimitar el propósito para no parecerse a lo que no es.** "It does not switch accounts to get around usage limits", "Not affiliated with Anthropic, OpenAI, Apple or Microsoft" y la nota de que los logotipos de terceros "sólo dicen con qué funciona Orberus". La idea: **elREADME declara el límite ethical y de marca del producto**, de modo que nadie pueda inferir un uso distinto. Dónde vive: el `README.md`.

## Qué podría tomar MegaDaemon
- **Elegir cuenta/proveedor por contexto de proyecto, con rechazo explícito.** `rust-core/src/delegate.rs` (`DelegationTask`, `ProviderAccount`, `AccountStats`) y `rust-core/src/api_registry.rs` podrían resolver la cuenta a partir del proyecto/directorio de la tarea y **rechazar** cuando la política no se cumple, en vez de elegir la más barata. Concreto: `rust-core/src/delegate.rs`.
- **La matriz de soporte real, publicada.** MegaDaemon integra muchos arneses (`agent_adapters.rs`, `protocol_acp/`); publicar qué funciona y qué no, con el estado visible en la UI, encaja con la cultura de honestidad del proyecto y con `crates/gates/src/`. Concreto: `rust-core/src/webui.rs` + `docs/`.
- **Perfiles de cuenta por proyecto, con cambio de sesión al estilo "abrir con los datos del perfil".** Concreto: `rust-core/src/credenciales.rs` + `rust-core/src/provider_catalog.rs`.


**Puerto directo:** `core/src/` (evaluador de reglas que resuelve la cuenta desde el directorio de trabajo) -> `rust-core/src/delegate.rs` (la cuenta se resuelve por contexto y el incumplimiento de la regla es un rechazo explícito).

**Puerto directo:** `cli/src/commands/` (comandos de la CLI de perfiles) -> `rust-core/src/credenciales.rs` (perfiles de cuenta por proyecto).

**Puerto directo:** `app/src-tauri/src/data.rs` (`ProfileView`, `RuleView`, `TerminalTool`, `installed_shim`) -> `rust-core/src/webui.rs` (la misma matriz de estado en la Web UI de MegaDaemon).

**Puerto directo:** `app/src/i18n.ts` (`pick`, `known`, `forced`, `found`) -> `rust-core/src/i18n.rs` (selección de idioma con catálogo y valor forzado).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Producto tiny y macOS-only**: 5 estrellas, 101 ficheros, sin Windows y sin Codex todavía. Como referencia de arquitectura, el valor está en el *modelo* (carpeta → cuenta → regla → refusal), no en la implementación.
- **Riesgo de uso indebido**: aunque el README sea explícito, la mecánica (elegir cuenta por carpeta) puede usarse para eludir límites. MegaDaemon tiene una directriz de honestidad del gateway: cualquier función de este tipo debe llevar la limitación escrita en la propia interfaz, no sólo en el README.
- **Tocar la configuración de herramientas de terceros**: el cambio de cuenta de Claude Desktop implica abrir y cerrar la app con otro directorio de datos; eso puede corromper el estado del usuario si no se hace con cuidado. Concreto en MegaDaemon: `rust-core/src/credenciales.rs` y `secretos.rs`.
- **Madurez mínima**: repo de un mes, sin issues públicos relevantes; conviene leerlo como prototipo con buenas intenciones.
