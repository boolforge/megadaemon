# revincolabs/kilat-code

- URL: https://github.com/revincolabs/kilat-code
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 0 | Last push: 2026-12-02T00:26:55Z
- Size: 214 files

## Que es
Kilat Code: aplicación de escritorio (Tauri + Rust + Svelte) que ejecuta los terminales reales de Claude Code y Codex uno al lado del otro, con tantas cuentas como quieras. Cuando una cuenta agota su límite, ofrece tres salidas sobre el terminal: esperar al reset y continuar, cambiar a otra cuenta de Claude (misma sesión) o cambiar a una cuenta de ChatGPT (la conversación se entrega como contexto). Además, control remoto desde el móvil emparejado por QR.

## Stack
Tauri v2 con backend Rust en `src-tauri/src/` (~325 KB) y frontend Svelte/TS. App móvil aparte en `remote/` (Tauri + Android con `MainActivity.kt`, Svelte) y su propio `remote/PROTOCOL.md`. Empaquetado Windows con winget (`packaging/winget/`). Sitio de documentación en Astro/MDX. ~3 MB en Windows, sin nube propia ("Light and local. No Kilat...").

## Arquitectura
- `src-tauri/src/accounts.rs`: las cuentas y su cuota.
- `src-tauri/src/agents/`: `codex.rs`, `hook.rs`, `launch.rs`, `transcript.rs`, `mod.rs`.
- `src-tauri/src/gitctx.rs`, `gitops.rs`, `fsops.rs`: el contexto Git y las operaciones de ficheros.
- `src-tauri/src/i18n.rs`: internacionalización.
- `remote/src-tauri/` + `remote/src/components/`: la app del móvil (`PairScreen.tsx`, `ThreadScreen.tsx`, `TermView.tsx`, `LimitSheet.tsx`, `SwitchSheet.tsx`), con `remote/src/lib/pairing.ts`, `crypto.ts`, `transport.ts`, `twotap.svelte.ts`.
- `remote/test/crypto.test.ts`, `remote/test/protocol.test.ts`: tests del emparejamiento y del protocolo.

## Las tres mejores ideas
1. **Traspasar la conversación como contexto al cambiar de identidad.** El README: "move to another Claude account (same session), or move to a ChatGPT account (**the conversation is handed over as context**)". Por qué es buena idea: cambiar de proveedor sin perder el hilo es el problema difícil de los gateways multi-cuenta; hacerlo en el nivel de "contexto" (no de fichero de sesión) es lo que permite cambiar de familia de modelo. DÓNDE: `src-tauri/src/agents/` y la lógica de switch de `src-tauri/src/accounts.rs`.
2. **Emparejamiento por QR con control remoto completo, incluido aprobar permisos.** "Pair a phone with a QR code to watch the terminals, send prompts, **approve permissions**, and handle limits away from your desk", con `remote/src/lib/pairing.ts`, `crypto.ts` y un transport propio (`twotap.svelte.ts`). Por qué es buena: convierte el teléfono en el segundo plano de seguridad del daemon: si el daemon pide una aprobación, el móvil es donde se resuelve. DÓNDE: `remote/` (`PairScreen.tsx`, `lib/pairing.ts`, `lib/transport.ts`), protocolo en `remote/PROTOCOL.md`.
3. **La configuración del usuario sobrevive al cambio de cuenta.** "Skills, plugins, MCP servers, and hooks you installed in Claude Code and Codex **apply to every account**." Por qué es buena: separa el *setup* (una sola vez, del usuario) del *perfil de identidad* (muchos,ephemeral), que es la arquitectura correcta para un gestor multi-cuenta. DÓNDE: `src-tauri/src/agents/hook.rs` y `src-tauri/src/agents/launch.rs`.

## Qué podría tomar MegaDaemon
- **El móvil como plano de aprobación del daemon**: MegaDaemon ya tiene `rust-core/src/android.rs`, `adb_client.rs` y la GUI de Antigravity; el patrón de Kilat (emparejamiento por QR, canal cifrado propio, el móvil aprueba permisos y resuelve límites) es el diseño exacto que necesita el gate de `gates.rs` cuando la acción requiere presencia humana. El `remote/PROTOCOL.md` es la referencia a documentar.
- **Traspaso de conversación entre proveedores** para `rust-core/src/antigravity_gateway.rs` y `llm_gateway.rs`: una función que tome el historial de una sesión y lo traduzca al formato de otro proveedor, conservando el hilo.
- **Un worktree Git por agente** ("optionally each in its own git worktree"): MegaDaemon tiene `rust-core/src/delegate.rs`; el aislamiento por worktree es la forma barata de que varios subagentes no se pisen en el repo.
- **Perfil de identidad vs. setup del usuario** para `api_registry.rs` / `skills.rs` / `mcp_control.rs`: las skills, plugins, MCP y hooks se configuran una vez; las credenciales, por consumidor.

- **Puerto directo:** `src-tauri/src/agents/launch.rs` (`Plan / claude / codex / SCRUB_ENV`) -> `rust-core/src/agent_adapters.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `remote/src/lib/pairing.ts` (`emparejamiento por QR [hosts, KEY]`) -> `rust-core/src/android.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `remote/src/lib/crypto.ts` (`cifrado del canal con el móvil`) -> `rust-core/src/secretos.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `remote/PROTOCOL.md` (`protocolo del control remoto`) -> `rust-core/src/protocol_acp.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Producto comercial con sitio y app móvil**: el código del cliente móvil (Svelte + Kotlin) es una carga grande; el puerto se limita al patrón de emparejamiento por QR y al traspaso de conversación como contexto.
- **Suplantación de identidad multi-cuenta**: el producto existe paraIdentifier cómo rotar cuentas de suscripción; los ToS de OpenAI/Anthropic son el riesgo real. Para MegaDaemon: el patrón de traspaso de contexto y el de emparejamiento móvil, no la rotación.
- **Windows-first**: `packaging/winget` y el tamaño "3 MB en Windows" no aplican a Android.
