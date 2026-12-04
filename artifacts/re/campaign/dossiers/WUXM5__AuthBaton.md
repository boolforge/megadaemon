# WUXM5/AuthBaton

- URL: https://github.com/WUXM5/AuthBaton
- License: MIT | Language: Rust | Stars: 6 | Last push: 2026-12-03T09:09:36Z
- Size: 198 files

## Que es
AuthBaton: app de barra de menú en macOS que gestiona varias cuentas de suscripción de Codex (ChatGPT) y Claude Code. No es un proxy: deja usar los clientes oficiales y sólo gestiona cuentas, credenciales, renovación de token y cuota. Cuando una cuenta se agota, hace "reset" o pasa el baton a otra cuenta para que el trabajo no se corte.

## Stack
Híbrido: núcleo Rust (2,1 MB de Rust: daemon y lógica de cuentas) + app macOS nativa en SwiftUI (`macos/Sources/AuthManager/`, ~1,2 MB de Swift) + un "cloud" en TypeScript sobre Cloudflare Workers (`cloud/src/worker.ts`, `access.ts`, `issuer.ts`, `admin.ts`). Integraciones como plugins de Claude Code con hooks en TypeScript (`integrations/claude-code/authmanager/hooks/register.ts`), extensión Chrome (`integrations/chrome-sync/`) y cliente para pi (`integrations/pi/`). Tests de TS con node:test (`cloud/test/`).

## Arquitectura
- `macos/Sources/AuthManager/CodexQueue.swift`: la UI del relay (cuenta en uso, "wing" con la siguiente, cola arrastrable).
- `macos/Sources/AuthManager/AccountParts.swift`, `AccountsView.swift`, `LoginView.swift`: altas, dirs aislados y login.
- `macos/Sources/AuthManager/NetworkModels.swift`, `CloudView.swift`, `DesktopConnectionView.swift`, `IPCClient.swift`: red, cloud y conexión al escritorio.
- `cloud/src/worker.ts` + `access.ts` + `issuer.ts` + `admin.ts`: el backend que emite y valida tokens de acceso.
- `integrations/claude-code/authmanager/hooks/hooks.json` + `register.ts`: la integración con el CLI oficial vía hooks (no mediante proxy).
- `integrations/pi/`: otro cliente, mismo núcleo de cuentas.

## Las tres mejores ideas
1. **Relé de cuentas como cola con "línea baja" y cuatro modos de orden.** El README describe una cola ordenable arrastrando donde cada cuenta tiene una *línea* (umbral de cuota) y un *modo de orden*: "reset first, switch first, reset only, switch only"; una marca ▶ señala a cuál se.switchará después, y se puede adelantar a mano. Por qué es buena: convierte "gestión de cuentas" en una política de scheduling declarativa y observable, en vez de un if/else de reintentos. DÓNDE: `macos/Sources/AuthManager/CodexQueue.swift` (vista `CodexStage`, `RelayWingKind`) y las reglas en `AccountDirectory`.
2. **Auto-ordenación por "reset antes de que se agote" y vuelta atrás.** El README lo formula así: "Claude's queue orders itself by default... an account whose weekly quota resets before it could be used up goes first, and with the relay on AuthBaton may switch back to such an account before the one in use runs low. Dragging the queue, or switching by hand, keeps your order for 10 hours." Por qué es buena: la política usa el horizonte de cuota (semana/5 horas) como reloj de planificación, y respeta la intervención manual con una ventana de decaimiento (10 h) en lugar de sobrescribir al usuario. DÓNDE: `CodexQueue.swift` (`switchBack`) y `AccountDirectory.relayOrder`.
3. **Renovación de token que reconcilia en vez de reenviar credenciales viejas.** El README: "For the current Claude account, renewal follows the official lock protocol together with the CLI. **If a renewal response is lost, AuthBaton reconciles automatically and never resends old credentials.**" Además el sondeo de cuota es adaptativo: "every 5 minutes, a read-only query of the 5-hour and weekly windows... **Queries come faster when an account is close to empty.**" Por qué es buena: ante una respuesta perdida, reconciliar (leer el estado) es la única opción segura; y adaptar la frecuencia de sondeo al estado de la cuota reduce carga sin perder precisión justo cuando importa. DÓNDE: lógica de renovación en el core Rust y `cloud/src/`; sondeo de cuota en el core.

## Qué podría tomar MegaDaemon
- **Cola de relé con umbral y modo para `rust-core/src/quota_guard.rs` y `llm_gateway.rs`**: cuando varios upstreams (Antigravity, OpenAI, Claude) tengan cuotas distintas, un modelo de "cuenta en uso + cola ordenada por urgencia + marca de la siguiente" evita el salto heurístico. La columna vertebral: cada proveedor expone {cuota 5h, cuota semanal, reset_at}; la cola ordena por "reset antes de agotarse" y respeta la intervención manual con decaimiento.
- **Reconciliación en vez de reintento ciego** en `rust-core/src/api_key.rs` y `credenciales.rs`: si una renovación o un refresh falla, el daemon debe leer el estado real del proveedor antes de reintentar, y nunca reenviar un token yainvalidado. Patrón: idem-opotencia por `request_id` + lectura de estado.
- **Sondeo adaptativo de cuota**: `quota_guard.rs` puede pasar de "consulta cada 5 min" a "consulta cada 30 s" cuando el proveedor está por debajo del umbral, y devolver a la cadencia base al reponer.
- **Integración por hooks en vez de proxy**: `integrations/claude-code/authmanager/hooks/hooks.json` muestra cómo"<span>administrar credenciales sin interceptar el tráfico</span>", que es exactamente lo que MegaDaemon podría hacer con `hooks_bridge.rs` y `mcp_control.rs` (preservar la auditoría del cliente oficial en lugar de reescribirla).

- **Puerto directo:** `macos/Sources/AuthManager/CodexQueue.swift` (`AccountDirectory.relayOrder`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `macos/Sources/AuthManager/CodexQueue.swift` (`AccountDirectory.switchBack`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `macos/Sources/AuthManager/CodexQueue.swift` (`RelayWingKind`) -> `rust-core/src/webui.rs`.
- **Puerto directo:** `integrations/claude-code/authmanager/hooks/hooks.json` (`hooks de Claude Code`) -> `rust-core/src/hooks_bridge.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto no oficial y en zona gris**: el README lo dice ("not affiliated with OpenAI or Anthropic... relies on the official clients' local storage formats and undocumented interfaces"). El caso de uso (rotar cuentas para no agotar cuota) puede violar los términos de los servicios. Para MegaDaemon: ideas de scheduling y de reconciliación, no la rotación de cuentas.
- **Arquitectura multi-lenguaje y multi-plataforma**: Rust + Swift + TypeScript-Workers + extensión Chrome; el coste de mantenerlo es alto y no es transferible a un daemon en Rust.
- **Datos sensibles**: el producto gestiona tokens de acceso y tiene un backend cloud que emite tokens; cualquier lectura de este repo exige extremar el cuidado con `secretos.rs` de MegaDaemon.
