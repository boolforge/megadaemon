# daha1216/ClaudeGuard

- URL: https://github.com/daha1216/ClaudeGuard
- License: MIT | Language: Rust | Stars: 47 | Last push: 2026-11-28
- Size: 189 files, 9,5 MB

## Que es
Un **portón de salida de red** para las apps de IA en Windows: sólo se deja salir el tráfico de Claude, ChatGPT y compañía por la salida de proxy acordada, y en cuanto la salida se desvía, el sistema **funde el circuito y aísla la red** ("熔断并断网隔离"). La v5 se presenta como "Anti-Ban Fortress": puerta de salida a nivel de kernel (WFP), radar de riesgo de baneo, bóvedas soberanas multicuenta, hooks de CLI por debajo de 2 ms e interfaz GPUI nativa. El público: quien usa varias cuentas y quiere saber exactamente por dónde sale cada byte.

## Stack
Rust en workspace: `cg-core` (el motor), `cg-daemon`, `cg-platform` (lo específico de Windows: `wfp_win.rs`, `process_win.rs`, `update_check.rs`), `cg-gui` (GPUI). `installer/`, `make-release.ps1`, `claude-guard.iss` (Inno Setup), `SECURITY.md`, README en chino e inglés.

## Arquitectura
- `crates/cg-platform/src/wfp_win.rs` — la puerta de salida: `WfpRuntimePostureSpec`, `WfpFilterAttribution`, `WfpEventStore`, utilidades de IPv4/IPv6 (`ipv4_prefix_mask_host_u32`, `ipv6_and_prefix`).
- `crates/cg-core/src/engine.rs` — el estado y las decisiones: `EngineState`, `is_paused`, `LaunchDecision`, `PendingTransaction`, `PendingTxKind`, `CheckPurpose`, `RoundToken`.
- `crates/cg-daemon/src/engine_runtime.rs` — el enrutado en caliente: `resolve_access_and_route`, `monitored_hosts_for_slice`, `fallback_proxy_route`, `hydrate_local_updates`, `merge_slot`.
- `crates/cg-platform/src/process_win.rs` — la identidad de los procesos: `GuiAgentDef`, `agent_ids`, `ProcessIdentity`, `same_identity`, `is_uninstaller_exe`, `is_agent_scm_service_exe`.
- `crates/cg-gui/src/views/environment.rs` — `mask_windows_user_path`, con el test `masks_windows_username_in_install_paths`.
- `crates/cg-platform/src/update_check.rs` — versiones y semver (`normalize_version`, `compare_prerelease`, `is_version_newer`).

## Las tres mejores ideas
1. **Una puerta de salida con atribución: cada regla sabe quién la puso.** `wfp_win.rs` (`WfpFilterAttribution`, `WfpEventStore`) registra el origen de cada filtro y los eventos del kernel, de modo que un bloqueo siempre es explicable. La idea: **un cortafuegos que no puede explicar por qué bloqueó es un cortafuegos que nadie va a dejar activo**. Dónde vive: `crates/cg-platform/src/wfp_win.rs`.
2. **El desvío de la salida esperada dispara el aislamiento, no sólo una alarma.** `engine_runtime.rs` (`resolve_access_and_route`, `fallback_proxy_route`, `monitored_hosts_for_slice`) más `engine.rs` (`is_paused`, `LaunchDecision`, `PendingTransaction`): el sistema pasa a un estado "pausado" con una transacción pendiente, en vez de continuar y avisar después. La idea: **la respuesta a un desvío de red es cortar primero y explicar después**. Dónde vive: `crates/cg-core/src/engine.rs` + `crates/cg-daemon/src/engine_runtime.rs`.
3. **El nombre del usuario del sistema no aparece en las rutas que se muestran.** `mask_windows_user_path` y su test `masks_windows_username_in_install_paths`. La idea: **la redacción es una función con test, no una costumbre**. Dónde vive: `crates/cg-gui/src/views/environment.rs`.

## Qué podría tomar MegaDaemon
- **Vigilancia de la salida de red con corte automático.** MegaDaemon ya intercepta tráfico (`rust-core/src/antigravity_intercept.rs`, `sqlite_mitm.rs`) y enruta por proveedor (`llm_gateway.rs`): la regla "si el destino real no es el esperado, se corta la llamada y se registra" es la forma honesta de garantizar que el gateway no se desvía. Concreto: `rust-core/src/antigravity_intercept.rs` + `rust-core/src/llm_gateway.rs`.
- **Atribución de las reglas de bloqueo.** Cada regla que MegaDaemon impone (gates, cuotas, Tools) debería saber quién la puso y por qué, para que la Web UI (`rust-core/src/webui.rs`) pueda explicarla. Concreto: `rust-core/src/tool_policy.rs` + `rust-core/src/catalogo_vivo.rs`.
- **Enmascarar rutas con el nombre del usuario.** Concreto: `rust-core/src/redact_forma.rs` + `rust-core/src/secretos.rs`.
- **Identidad de proceso: ¿quién habla?** `ProcessIdentity`, `same_identity`: MegaDaemon habla con el móvil por ADB (`rust-core/src/adb_client.rs`) y con servicios locales (`daemon_socket.rs`); saber qué proceso es cuál evita ataques de suplantación local. Concreto: `rust-core/src/daemon_socket.rs`.


**Puerto directo:** `crates/cg-platform/src/wfp_win.rs` (`WfpFilterAttribution`, `WfpEventStore`, `WfpRuntimePostureSpec`) -> `rust-core/src/antigravity_intercept.rs` (cada regla de salida sabe quién la puso y hay registro de eventos).

**Puerto directo:** `crates/cg-core/src/engine.rs` (`EngineState`, `is_paused`, `LaunchDecision`, `PendingTransaction`, `RoundToken`) -> `rust-core/src/quota_guard.rs` (pausa del sistema con transacción pendiente cuando la salida se desvía).

**Puerto directo:** `crates/cg-daemon/src/engine_runtime.rs` (`resolve_access_and_route`, `monitored_hosts_for_slice`, `fallback_proxy_route`) -> `rust-core/src/llm_gateway.rs` (resolución de acceso y ruta con repliegue explícito).

**Puerto directo:** `crates/cg-platform/src/process_win.rs` (`ProcessIdentity`, `same_identity`, `is_uninstaller_exe`) -> `rust-core/src/daemon_socket.rs` (identidad del proceso que habla con el daemon).

**Puerto directo:** `crates/cg-gui/src/views/environment.rs` (`mask_windows_user_path`) -> `rust-core/src/redact_forma.rs` (enmascarar el nombre de usuario del sistema en las rutas).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). El objetivo de "anti-ban" no se porta, el control de salida sí.
- **Producto con doble filo y nombre problemático**: "Anti-Ban Fortress" y "riesgo de baneo" indican que parte del propósito es **evitar la detección de la plataforma por parte del proveedor**, es decir, eludir controles de ToS. MegaDaemon tiene una directriz de honestidad del gateway: **este tipo de función no debe adoptarse**; sí son aprovechables el control de salida, la atribución y la redacción.
- **Windows y kernel**: WFP es específico de Windows y requiere privilegios; MegaDaemon corre en Linux/Android y en el móvil, así que la idea es transportable sólo como principio.
- **Superficie de ataque**: una app que controla la salida de red de todo el sistema y guarda "bóvedas multicuenta" es un objetivo de alto valor; en MegaDaemon, cualquier control de red debe pasar por `crates/gates/src/propietario.rs` y `rust-core/src/secretos.rs`.
- **Madurez**: 47 estrellas, versión 5.0.0 con mucho churn; el marketing del README es agresivo y el código, todavía joven.
