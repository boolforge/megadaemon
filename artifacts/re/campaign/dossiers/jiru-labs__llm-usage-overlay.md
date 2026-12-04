# jiru-labs/llm-usage-overlay

- URL: https://github.com/jiru-labs/llm-usage-overlay
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-29
- Size: 43 files

## Que es

Un overlay de Windows, siempre encima, para quien programa con CLIs de IA: muestra de un vistazo cuanto has gastado de los limites de tu plan en **Claude Code, Codex CLI, OpenCode y Antigravity CLI**, mas la app de Gemini y el gasto de API de Anthropic y OpenAI. Local-first, sin telemetria, sin cuenta propia. La idea de fondo es que **los limites pertenecen al plan, no a la herramienta**: Claude Code comparte los suyos con claude.ai, Codex CLI con el resto de Codex de tu plan de ChatGPT. Por eso cada fila de la tabla es un plan, y la CLI que lo usa.

## Stack

- **Tauri 2** (Rust + WebView2), unos 40 MB de RAM.
- **Rust** (9 .rs) en src-tauri/src/: config.rs, lib.rs, main.rs, web_session.rs y providers/{anthropic,antigravity,openai,mod}.rs.
- **Front sin build**: ui/index.html, ui/main.js, ui/style.css, ui/i18n.js.
- **Permisos**: src-tauri/capabilities/default.json y capabilities/web-sessions.json (la ventana de inicio de sesion).
- **Secretos**: claves de administrador en el Windows Credential Manager; los signins de plan en un perfil de navegador privado por cuenta, que se borra al quitar la cuenta.
- **Docs**: SECURITY.md (que es lo no oficial y por que).

## Arquitectura

- src-tauri/src/
-   providers/anthropic.rs     la API de gasto de la organizacion (clave admin)
-   providers/openai.rs        idem para OpenAI
-   providers/antigravity.rs   la cuota de Antigravity via su hook de statusline
-   providers/mod.rs
-   web_session.rs             la ventana de inicio de sesion (perfil privado)
-   config.rs                  la configuracion
- ui/                         el overlay

## Las tres mejores ideas

### 1. La cuota de Antigravity llega por su hook OFICIAL de statusline: el propio agente entrega el dato

**La idea.** "Antigravity has no web page or API for its quota. It does have an official **status-line hook**: whenever the agent changes state, agy runs a command and hands it a JSON report that includes your quota." La app solo tiene que escribir un comando en la configuracion de Antigravity (statusLine, type command, stack_with_default) y leer el JSON que el agente deja en un fichero.

**Por que es buena.** Es la forma correcta de obtener un dato que no tiene API: **usar el gancho que el propio sistema ofrece, en vez de raspar la interfaz o inventar un endpoint**. No hay scraping, no hay ingenieria inversa, no hay fragility. Y el dato llega en el momento en que el agente cambia de estado, que es cuando hace falta.

**Donde esta.**
- src-tauri/src/providers/antigravity.rs (el lector del JSON de cuota)
- La seccion "Antigravity CLI" del README (el JSON de configuracion del statusLine, con el fichero de salida)
- El enlace a la documentacion oficial del statusline hook, citado en el README

### 2. Los limites pertenecen al PLAN, no a la herramienta

**La idea.** "The limits belong to your plan, not to the tool: Claude Code shares them with claude.ai, Codex CLI with the rest of Codex in your ChatGPT plan. So each row below is a plan, and the CLI that uses it." La tabla se organiza por plan (Claude Pro/Max, ChatGPT Plus/Pro, OpenCode Go/Zen, Google AI Pro/Ultra, gasto de API) y en cada fila se indica que CLI lo consume.

**Por que es buena.** Es el modelo de datos correcto. Si la unidad de la cuota es la app, cada app reimprime los limites y se cuenta mal (con varias CLIs usando el mismo plan, cada una cree que tiene la cuota entera). Si la unidad es el plan, el reparto es correcto por construccion y la cuenta se hace una vez.

**Donde esta.**
- src-tauri/src/providers/mod.rs (la estructura por plan)
- La tabla "What it shows" del README (plan, que se ve, como se añade)
- src-tauri/src/providers/{anthropic,openai}.rs (el gasto de API se cuenta por organizacion, no por CLI)

### 3. No suplantar: los signins van en un perfil de navegador privado por cuenta, y las claves en el Credential Manager

**La idea.** Los principios del repo son explicitos: "**No impersonation.** We never pretend to be Claude Code, Codex, Chrome or anyone else, and **never read your browser cookies**." Y: "Your secrets stay yours. Admin keys live in Windows Credential Manager. Plan sign-ins live in a **private browser profile per account**, deleted when you remove the account."

**Por que es buena.** El problema tecnico de leer la cuota de un plan es que hay que autenticarse, y la via perezosa es robar las cookies del navegador del usuario. Este repo elige la via correcta: **un perfil de navegador aislado y desechable por cuenta**, que se borra al quitar la cuenta. Y las claves de organizacion en el almacen del sistema, no en un fichero de configuracion.

**Donde esta.**
- src-tauri/src/web_session.rs (la ventana de inicio de sesion con su perfil)
- src-tauri/capabilities/web-sessions.json (los permisos de esa ventana, separados)
- La seccion "Principles" del README y el SECURITY.md

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/antigravity_endpoint.rs + rust-core/src/quota_guard.rs + rust-core/src/secretos.rs + rust-core/src/provider_catalog.rs.**

1. **La cuota de Antigravity via el hook de statusline, en vez de un endpoint no oficial.** Este es el hallazgo mas directamente accionable de toda la tanda para MegaDaemon. El proyecto ya tiene antigravity_endpoint.rs, que habla con un endpoint no documentado y por tanto fragile, y ya integra Antigravity. La idea: configurar el statusline de Antigravity para que el agente volque un JSON con su cuota, y leerlo desde ahi. Con eso, quota_guard.rs obtiene la cuota de Antigravity de forma oficial, sin depender del endpoint no documentado y sin scrapear. Es un cambio pequeno (un fichero de configuracion y un lector) que elimina una fragilidad concreta.
2. **La cuota como recurso del PLAN, no de la cuenta.** quota_guard.rs ya conoce las cuentas (api_registry.rs) y los proveedores (provider_catalog.rs). La idea de llm-usage-overlay: **la entidad de cuota es el plan**, y las cuentas de un mismo plan comparten esa cuota. Con esa modelacion, el motor de delegacion (delegate.rs) puede enrutar sin desperdiciar: si la cuenta A y la B son del mismo plan, la cuota restante es la misma, y decide la calidad por cuenta (EWMA), no el saldo aparente.
3. **Las credenciales en el almacen del sistema y los signins en un perfil aislado y desechable.** Para MegaDaemon, que tiene credenciales.rs, secretos.rs, api_key.rs y el problema del push protection por secretos, la regla es doble: **las claves de organizacion no se guardan como texto en un fichero de configuracion**, y **cualquier credencial que venga de una sesion web se guarda en un perfil aislado que se borra al revocarla**. El segundo punto es el modelo de credencial con dueno y renovacion de glave.

**Extra reutilizable:** los principios escritos ("No impersonation", "KISS: one way to do each thing, few providers done properly") son un recordatorio util: el KISS de este repo (pocos proveedores, bien hechos) contrasta con los repos de la tanda que enumeran 16 proveedores de cuota (CodexUsageBar). Para MegaDaemon, la regla de pocos proveedores y hechos bien es la correcta.

**Puerto directo:**

- `src-tauri/src/providers/antigravity.rs` (`antigravity`) -> `rust-core/src/antigravity_endpoint.rs`.
- `src-tauri/src/providers/mod.rs` (`mod`) -> `rust-core/src/quota_guard.rs`.
- `src-tauri/src/web_session.rs` (`web_session`) -> `rust-core/src/credenciales.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **1 star, sin topics, solo Windows**: sin validacion externa y con la limitacion de plataforma de la Tauri (WebView2) y del Credential Manager.
- **El hook de statusline de Antigravity es una API que puede cambiar**: es oficial, pero joven. La lectura del JSON es un contrato que hay que versionar y comprobar (el README lo documenta con el ejemplo exacto, lo cual es buena pratica).
- **El perfil de navegador privado por cuenta es una solucion con coste**: cada cuenta abre un navegador con su perfil. Para un daemon en un movil el equivalente no existe, asi que la idea se transfiere al patron (perfil aislado y desechable) y no al mecanismo.
- **Gasto de organizacion via clave admin**: leer el gasto de la organizacion con una clave admin es un privilegio alto. El repo lo declara, pero conviene recordar que una clave admin puede hacer mucho mas que leer.
