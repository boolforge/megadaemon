# ihorkatkov/G2-OpenAI-Dots

- URL: https://github.com/ihorkatkov/G2-OpenAI-Dots
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-25
- Size: 24 files

## Que es
"G2 Dot Link": pregunta a tu asistente personal de ChatGPT (Dot) a través de Even AI y lee la respuesta en tus gafas Even Realities G2, con el teléfono en el bolsillo. Si Dot tarda, la siguiente pregunta recoge todas las respuestas listas, en orden. Es un puente MCP Events autoalojado.

## Stack
Rust (1.92+, necesita un compilador C), un solo binario `g2-dot-link` para macOS arm64 y Linux arm64. Se conecta a un "inbox" de Even AI que reenvía la pregunta a Dot y devuelve la respuesta a las gafas. Distribución: se instala como **plugin de ChatGPT** importando un marketplace desde el repo (`.well-known/` + manifiesto). Docs de hosting en `docs/hosting.md`, de tests en `docs/testing.md`.

## Arquitectura
- El binario Rust habla con el endpoint de Even AI (token de gafas + código de emparejamiento) y con el inbox.
- El marketplace de ChatGPT (ficheros `.well-known/` del repo) es lo que instala el plugin en la cuenta personal de Dot.
- La app Even AI del teléfono ("Even AI → Agent Configuration") nombra al agente (`Dot`), pega endpoint y token, y activa.
- Modo `demo`: un Dot simulado, offline, sin gafas ni cuenta — para probar el flujo.
- Cada inbox sirve a un usuario; el operador da endpoint, token y código de emparejamiento.

## Las tres mejores ideas
1. **Acumulación de respuestas: si Dot responde tarde, la siguiente pregunta recoge todas las listas, en orden** (README). *Por qué es buena*: convierte un canal asíncrono (un asistente que no puede interrumpir) en uno que nunca pierde ni reordena respuestas. Es un patrón generalizable a cualquier integración con un agente remoto que responde por otro camino. *Dónde*: la lógica de recogida del cliente Rust.
2. **Un modo demo completamente offline, con Dot simulado** (`g2-dot-link demo`). *Por qué es buena*: permite probar el protocolo, la UI y el flujo sin cuentas, sin gafas y sin red. Para un daemon que integra muchos backends, un "modo simulado" por backend es una herramienta de desarrollo de primer orden. *Dónde*: el subcomando `demo` del CLI.
3. **Separar el "inbox" (operado por el usuario) del cliente (el repo)**: cada inbox sirve a un solo usuario y el operador te da las credenciales de forma privada; el repo sólo contiene el marketplace y el cliente. *Por qué es buena*: el componente distribuible (el marketplace del plugin) no contiene ningún secreto ni ningún servicio; la infraestructura es del usuario. Es un patrón de despliegue "bring your own backend" con la confianza bien delegada. *Dónde*: `.well-known/` del marketplace y `docs/hosting.md`.

## Qué podría tomar MegaDaemon
- **Modo demo/simulado por backend**: para cada tipo de subagente que MegaDaemon pueda lanzar (Claude Code, Codex, Antigravity), un backend simulado que devuelve eventos `AgentEvent` deterministas. Eso permite probar el motor de delegación y la Web UI sin gastar cuota ni depender de una API externa. Punto de integración: el registro de backends del motor de delegación en `rust-core/src/`.
- **Cola de respuestas pendientes con orden garantizado**: si un subagente responde asíncronamente (tarda, se reconecta), el daemon debe acumular las respuestas y entregarlas en orden, sin perder ni duplicar. Punto de integración: el gestor de eventos de `rust-core/src/`.
- **Marketplace/plugin autoalojado**: MegaDaemon podría distribuir sus "skills" como un marketplace/plugin importable, de modo que la integración no requiera que el usuario configure nada a mano. Punto de integración: el empaquetado de skills del motor de auto-mejora.

### Puerto directo

**Puerto directo:** `src/even.rs` (`answer`, `handle`, `question`) -> `rust-core/src/llm_gateway.rs`.
**Puerto directo:** `src/first_use.rs` (`ask`, `Reply`, `demo`) -> `rust-core/src/agent_loop.rs`.
**Puerto directo:** `src/mcp.rs` (`schema`, `subscription`) -> `rust-core/src/mcp_server.rs`.
**Puerto directo:** `src/auth.rs` (`pair`, `bearer`, `issue`) -> `rust-core/src/credenciales.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).