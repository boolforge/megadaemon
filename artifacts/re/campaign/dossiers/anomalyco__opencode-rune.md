# anomalyco/opencode-rune

- URL: https://github.com/anomalyco/opencode-rune
- License: MIT | Language: Rust | Stars: 2206 | Last push: 2026-12-03 (rama `dev`)
- Size: 3439 files (1603 `.rs`, 1220 `.json`), 131 MB

## Que es
El cliente de escritorio de OpenCode, **reescrito desde cero en Rust** sobre un motor propio llamado Rune. El objetivo declarado es 10–100× más rápido y ligero que la versión anterior: nada de Electron, nada de DOM, nada de Chromium al arrancar. Nativo en macOS, Windows y Linux (Metal, DX12, Vulkan) y la misma aplicación en el navegador vía WebGPU. Además, el repo publica crates de sesión "embebibles" para que otras aplicaciones monten su propio agente. El público son los usuarios de OpenCode y los que quieren incrustar un agente en su producto.

## Stack
Rust en un workspace grande: `apps/desktop` (la app), `apps/desktop-library` y `apps/desktop-thin` (dos envolturas alternativas), `apps/installer`, `apps/web`, `apps/browser-engine`, `apps/office-engine`. Crates: `browser-pane`, `browser-policy`, `browser-extensions`, `session-view`, `opencode-kit`, `harness-log`, `hex-client`, `authenticode`. Features por crate (`features/annotations`, `composer-input`, `connect`, `dictation`, `history`, `inbox`, `mcp`, `mentions`, `narrow`, `notifications`…). Render GPU con Metal/DX12/Vulkan/WebGPU. Distribución por DMG, setup de Windows, AppImage, DEB y RPM, con canales de release y firma.

## Arquitectura
- `apps/desktop/` — la aplicación: `session/` (`inbox/model.rs`, `workspace/lifecycle/launch/boot.rs`), `plugin_host/ui/surfaces.rs`, `shell/view/home.rs`, `shell/view/inbox.rs`.
- `crates/session-view/` — **la vista de sesión como librería**: `timeline/`, `turns/`, `pickers/`. Es la pieza clave: la UI no vive en la app, vive en un crate que otras superficies pueden usar.
- `crates/browser-pane/` — un panel de navegador embebido: `client/`, `transport.rs`, `prefetch.rs`, `extensions.rs`, `installer.rs`, `protocol.rs`.
- `crates/browser-policy/` — la política de lo que el navegador puede hacer.
- `crates/opencode-kit/` — el kit de cliente (`client/worker.rs`).
- `crates/harness-log/` — el registro del arnés.
- `crates/authenticode/` — verificación de firma en Windows.
- `apps/desktop/pgo/` — perfilesguided y `apps/desktop/scripts/` (56 scripts) para builds.

## Las tres mejores ideas
1. **La vista de sesión es una librería, no una aplicación.** `crates/session-view/` (`timeline`, `turns`, `pickers`) se puede montar en la app de escritorio, en la web o en otro producto. La idea: **la lógica de presentar una sesión es un producto reusable**, y así la app es sólo el*cascarón*. Dónde vive: `crates/session-view/`, consumido por `apps/desktop/src/session/` y `apps/desktop/src/shell/view/`.
2. **Tres envoltorios, un solo núcleo: app, "thin" y "library".** `apps/desktop`, `apps/desktop-thin`, `apps/desktop-library` comparten el motor y sólo cambian el grosor del shell. Es exactamente el mismo problema que MegaDaemon resolvió con "UNA SOLA BASE DE CODIGO, dos builds (binario y MegaDaemon)": la idea es separar el *núcleo* del *cascarón* y poder publicar varios. Dónde vive: raíz del workspace `Cargo.toml` (los tres miembros) y `apps/desktop-library/src`.
3. **El navegador del agente es un panel de primera clase con su propia política.** `crates/browser-pane/` (protocolo, transporte, prefetch, extensiones, instalador) más `crates/browser-policy/` separan *poder* y *permiso*: el agente puede tener un navegador real, y la política decide qué se le permite hacer. Dónde vive: `crates/browser-pane/` y `crates/browser-policy/`.

## Qué podría tomar MegaDaemon
- **Extraer la vista de sesión a un crate compartido.** MegaDaemon tiene `rust-core/src/webui.rs` y `web/` (`cockpit_v2.html`, `webui_v2.css`): si el render de sesiones viviera en un crate (`crates/session-view`) y la Web UI fuera un shell más, la misma vista serviría para el cockpit web, para el móvil y para una CLI. Concreto: `rust-core/src/webui.rs` → nuevo `crates/session-view`.
- **Navegador del agente como panel con política separada.** MegaDaemon ya tiene `rust-core/src/automation.rs`, `automation_bridge.rs`, `automation_runtime.rs` y `comms_automation.rs`. La idea de `browser-policy` (permitidos explícitos,negados explícitos) encaja con `rust-core/src/tool_policy.rs` y `crates/gates/src/`. Concreto: `rust-core/src/automation.rs` + `rust-core/src/tool_policy.rs`.
- **Verificación Authenticode reutilizable.** `crates/authenticode/` como crate independiente resuelve el mismo problema que el verificador de firma de `zktww/chatgpt-installer` (`verify.rs`). MegaDaemon instala APK en el móvil (`rust-core/src/signing.rs`, `cert_android.rs`) y binarios en el host: una capa de verificación de firma por plataforma, en su propio crate, sería reutilizable por todos. Concreto: `rust-core/src/signing.rs`.
- **Un log del arnés separado del log de la aplicación.** `crates/harness-log/`: el registro de lo que hizo el arnés (Claude Code, Codex) es un stream distinto del log propio. MegaDaemon tiene `rust-core/src/logs.rs` y `hooks_bridge.rs`; separar "lo que dijo el arnés" de "lo que decidió el daemon" es justo lo que hace auditable un sistema con varios agentes. Concreto: `rust-core/src/logs.rs`.


**Puerto directo:** `crates/session-view/src/timeline/mod.rs` (`projection`, `RowSpec`, `turn_cache`) -> `rust-core/src/webui.rs` (la vista de sesión como librería reutilizable).

**Puerto directo:** `crates/browser-pane/src/protocol.rs` (`HostMsg`, `TabSnapshot`, `PreviewSpec`, `PointerBtn`) -> `rust-core/src/automation.rs` (protocolo del panel de navegador controlado por el agente).

**Puerto directo:** `crates/browser-pane/src/installer.rs` (`EngineStatus`, `Failure`, `is_hung`, `is_not_published`) -> `rust-core/src/movil/bootstrap.rs` (estado del motor remoto y detección de cuelgue).

**Puerto directo:** `apps/browser-engine/src/frame_authority.rs` (`Access`, `ArmState`, `Frame`, `WebTarget`) -> `rust-core/src/tool_policy.rs` (autoridad por frame y por origen).

**Ya está en código:** `rust-core/src/autorizacion_frame.rs` (commit `10fa21e`), 9 tests propios en verde (crate aislado); destino `rust-core/src/tool_policy.rs`. Autorizacion por frame: sin armar no se ejecuta nada (fallo cerrado), un frame pertenece a su sesion y una sesion no verificada por el motor no se acepta.

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). El motor GPU propio no se porta, sólo la estructura de crates y la política del navegador.
- **Reescritura desde cero en un dominio visual**: un motor GPU propio con Metal/DX12/Vulkan/WebGPU es un proyecto de años. MegaDaemon no debe entrar en esa carrera; lo aprovechable es la *estructura* (núcleo vs shell, vista como librería), no el render.
- **Rama `dev` y builds experimentales**: el README ofrece builds `dev`; la API de las crates cambia sin aviso. No se puede construir sobre eso sin un periodo de observación.
- **Volumen**: 131 MB, 3.439 ficheros, 1.220 `.json` (datos, snapshots, fixtures). Cargar ese corpus en el repo de MegaDaemon es inviable; el dosier sustituye al corpus.
- **Riesgo de propiedad intelectual**: parte de la app deriva de OpenCode (proyecto de anomalyco). Cualquier reuso de código o assets debe pasar por `crates/gates/src/propietario.rs`.
