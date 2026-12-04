# xspidero/RopilotAntigravity

- URL: https://github.com/xspidero/RopilotAntigravity
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01T17:45:45Z
- Size: 16 files

## Que es
Extensión que añade Google Antigravity (`agy`) como proveedor de IA nativo e independiente dentro de Ropilot Studio, junto a ChatGPT Codex, Claude y los créditos de Ropilot — conservando intactas las herramientas MCP nativas de Roblox Studio, los diffs de script, las capturas del viewport, el playtesting y las Ropilot Actions.

## Stack
Repo diminuto: `src/bridge.rs` y `src/router.rs` en Rust (~76 KB), `package.json`, `install.sh`, `uninstall.sh`, CI con releases para Windows/macOS/Linux. Es un parche que se inyecta en la app anfitriona (Electron).

## Arquitectura
- `src/bridge.rs`: el puente con Antigravity; `src/router.rs`: el enrutado interno.
- `install.sh` / `uninstall.sh`: la instalación y su reversa.
- `src/router.rs`: el punto donde se enrutan las peticiones al proveedor elegido.

## Las tres mejores ideas
1. **Añadir un proveedor sin tocar los demás: renombrar el proveedor existente para blindarlo.** El README: "**Claude** (redirected to `claude-real` so Ropilot's Claude updater never overwrites the bridge)". Por qué es buena idea: cuando parcheas una app de terceros, el actualizador de la app va a sobrescribir tu bridge; redirigir el proveedor original a un alias propio y dejar el nombre "oficial" a tu bridge es la forma de que ambos convivan y el actualizador no rompa nada. DÓNDE: `src/router.rs` / `src/bridge.rs`.
2. **Cuota en vivo con actualización automática tras cada turno.** "Live Antigravity quota pill & popover (`agy -p /usage --output-format json`) with **automatic post-turn refresh**", y descubrimiento dinámico de modelos y de esfuerzo de razonamiento desde `agy models`. Por qué es buena: elDiscover el modelo desde el propio binario del proveedor, en vez de mantener una tabla que se queda vieja, y refrescar la cuota justo cuando cambia. DÓNDE: `src/bridge.rs`.
3. **Preservar el passthrough MCP nativo con un router que no pierde capacidades.** "Native Roblox Studio MCP pass-through via `ropilot-mcp-router` to `ropilot-infra-helper` — keeping inline script diffs, Studio viewport screenshots, Blender renders, Playtest panels, and `Thought for Ns` / `Worked for Ns` folding intact." Por qué es buena: al interponer un proveedor nuevo, el riesgo real es perder funciones de la app anfitriona; la lista explícita de lo que debe seguir funcionando es un checklist de aceptación. DÓNDE: `src/router.rs`.

## Qué podría tomar MegaDaemon
- **Blindaje contra el actualizador de la app anfitriona**: MegaDaemon se conecta a Antigravity (GUI y endpoint). La misma técnica —usar un alias propio para el proveedor original y dejar el nombre "oficial" al bridge— aplica a `rust-core/src/antigravity_endpoint.rs` y `antigravity_gateway.rs`: si Antigravity actualiza, el daemon no debe quedarse apuntando a un target viejo.
- **Descubrimiento de modelos desde el propio binario del proveedor** (`agy models`) para `rust-core/src/model_catalog.rs`: en vez de codificar la lista de modelos y de niveles de razonamiento, leerla del proveedor en cada arranque; MegaDaemon ya tiene `antigravity_intel.rs` para algo parecido, así que la idea es convertirlo en un mecanismo genérico de "catalog refresh".
- **Cuota refrescada post-turno** para `quota_guard.rs` / la Web UI: el dato de cuota caduca rápido; refrescarlo tras cada turno es más barato y más fiable que un sondeo periódico.
- **Checklist de aceptación de "no perder nada de lo que ya funcionaba"** al añadir un proveedor nuevo: la lista del README (diffs, capturas, playtest, plegado de tiempos) es un buen formato para el gate de `rust-core/src/gates.rs`.

- **Puerto directo:** `src/bridge.rs` (`ResolveRoute / LiveAgyModels / IsClaudeName`) -> `rust-core/src/antigravity_endpoint.rs`.
- **Puerto directo:** `src/router.rs` (`McpTarget / LoadSessionTarget / DefaultTarget`) -> `rust-core/src/antigravity_gateway.rs`.
- **Puerto directo:** `src/bridge.rs` (`AttachChild / JOB_KILL_ON_CLOSE`) -> `rust-core/src/supervisor.rs`.
- **Puerto directo:** `install.sh` (`instalacion`) -> `rust-core/src/self_update.rs`.
- **Puerto directo:** `uninstall.sh` (`desinstalacion`) -> `rust-core/src/self_update.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **16 ficheros, parche de una app de terceros**: muy frágil, atado a la versión de Ropilot Studio; no es base de código para nada.
- **Zona gris de ToS**: redirigir el proveedor "oficial" para que el actualizador no pise el bridge es una manipulación de la app anfitriona; en MegaDaemon el equivalente honesto es<Point>: hablar con el endpoint documentado de Antigravity (`antigravity_endpoint.rs`), no parchear la GUI.
- **0 estrellas**: sin historial.
