# filip-cudny/promptheus

- URL: https://github.com/filip-cudny/promptheus
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 698 files

## Que es

Un lanzador de prompts de IA residente en la bandeja del sistema para Linux y macOS: una tecla
global abre un menu de prompts sobre el texto seleccionado, junto a un chat con LLM en streaming,
dictado por voz con una "pastilla" de grabacion, herramientas MCP, las web de ChatGPT y Claude
en pestanas, y un historico buscable.
La caracteristica interesante para un daemon es la capa de webview: el producto habla con las
**aplicaciones web** de los proveedores (ChatGPT, Claude) a traves de pestanas, no solo con sus
APIs.

## Stack

- Rust con Tauri 2 (backend en `src-tauri/src/`) y Svelte (frontend).
- Dependencias del sistema: portapapeles, atajo global, bandeja, webviews.
- MCP como cliente (`mcp-client`) y Whisper para el dictado.
- Linux (GNOME) y macOS.

## Arquitectura

- **Proveedor de IA (nucleo propio)** (`src-tauri/src/services/ai/provider.rs`):
  `trait AiProvider` con `CompletionRequest`, `StreamChunk`,
  `ToolCallEvent`, `TokenUsage`. El streaming y las llamadas a herramienta son
  **eventos tipados**, no texto.
- **Envio a la webview del proveedor** (`src-tauri/src/services/ai_webview/provider_send.rs`):
  `DELIVERY_DEADLINE`, `CONTEXT_FILE`, `ContextFile`, `NEXT_RUN`,
  `send_to_provider_chat()`, `handle_send_outcome()`, `read_context()`,
  `fallback()`.
- **Cambio de pestanas** (`src-tauri/src/services/ai_webview/provider_swap.rs`,
  `19 KB`): `ROUTER_SENTINEL`, `get_tabs()`, `emit_tabs_changed()`.
- **Agente de ajustes** (`src-tauri/src/commands/settings_agent.rs`): un ciclo completo de
  edicion asistida: `settings_agent_send()`, `settings_agent_cancel()`,
  `settings_agent_reset()`, `settings_agent_apply()`, `settings_agent_reject()`,
  `settings_agent_refresh()`, `settings_agent_test_row()`, `settings_agent_panel()`,
  con el enum `ApplyResult`.
- **Estado de UI** (`src-tauri/src/commands/ui_state.rs`): `get_ui_state()`,
  `set_ui_state()`.
- **Menu de proveedor** (`src-tauri/src/commands/provider_menu.rs`): `show_provider_menu()`,
  `hide_provider_menu()`, `size_provider_menu()`, `provider_menu_select()`.

## Las tres mejores ideas

1. **Un ciclo de edicion asistida con aplicar / rechazar / cancelar / reiniciar explicitos.**
   `src-tauri/src/commands/settings_agent.rs` no tiene "el agente escribe en la
   configuracion": tiene un ciclo con `settings_agent_send()` (proponer),
   `settings_agent_apply()` (aceptar, devolviendo un `ApplyResult`),
   `settings_agent_reject()` (rechazar), `settings_agent_cancel()` (abandonar),
   `settings_agent_reset()` (volver al estado inicial) y `settings_agent_refresh()`
   (releer), mas `settings_agent_test_row()` para probar **una fila** concreta.
   Por que es buena: es la forma de que un agente modifique la configuracion de un producto sin
   que el usuario tenga que fiarse. Y la granularidad de "probar una fila" permite validar el
   cambio antes de aplicarlo, que es el unico modo de que "aplicar" sea una accion segura.
   Es la misma forma del gate humano de revision que se ha visto en otros repos de esta tanda,
   pero en el terreno de la configuracion.
   Donde esta: `src-tauri/src/commands/settings_agent.rs`.

2. **El envio a un proveedor tiene un PLAZO y un camino de respaldo.**
   `src-tauri/src/services/ai_webview/provider_send.rs` declara `DELIVERY_DEADLINE`
   y una funcion `fallback()`, con `handle_send_outcome()` que decide segun el
   resultado, `read_context()` y `ContextFile` para el contexto, y `NEXT_RUN`
   para la planificacion.
   Por que es buena: enviar a una webview es una operacion incierta (la pestana puede no
   responder, puede haber una ventana de confirmacion, la web puede haber cambiado). Con un
   plazo declarado y un camino de respaldo explicito, el fallo no se propaga como "la IA no
   responde", sino como "el envio no llego y se hizo X".
   Donde esta: `src-tauri/src/services/ai_webview/provider_send.rs`.

3. **El streaming y las herramientas son TIPOS, no texto: `StreamChunk` y
   `ToolCallEvent`.**
   `src-tauri/src/services/ai/provider.rs` define el contrato del proveedor con
   `CompletionRequest` de entrada y una salida que es una secuencia de eventos tipados
   (`StreamChunk`, `ToolCallEvent`) mas el consumo (`TokenUsage`).
   Por que es buena: con el streaming como texto plano, el consumidor tiene que parsear para
   distinguir contenido de una llamada a herramienta, y cualquier ambiguedad se traduce en un
   bug silencioso. Con eventos tipados, el consumidor puede distinguir "ha dicho esto", "ha
   pedido esta herramienta" y "ha terminado" sin parsear nada.
   Donde esta: `src-tauri/src/services/ai/provider.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/mcp_ext.rs` y
  `rust-core/src/cockpit_server.rs`.**
  La idea del ciclo aplicar/rechazar/cancelar/reiniciar. Concreto: que las acciones del daemon
  que modifican el sistema (cambiar una configuracion, aplicar un parche, instalar un APK)
  tengan ese ciclo explicito en el cockpit: el agente propone, el usuario aplica o rechaza, y
  queda registrado. Concreto: un `ApplyResult` con el detalle de lo aplicado.
  Ganancia: control real sobre las acciones del agente, sin dejar al agente decidir solo.
- **Punto de integracion secundario: `rust-core/src/llm_gateway.rs`.**
  La idea de los eventos tipados. Concreto: que el stream del gateway emita una secuencia de
  eventos discriminados (fragmento de texto, llamada a herramienta, uso, fin) en lugar de texto
  con marcas. Ganancia: el MCP y el cockpit podrian consumir el stream sin parsear, y las
  llamadas a herramienta dejarian de ambiguas.
- **Tercero: `rust-core/src/antigravity_gateway.rs`.**
  La idea del plazo de entrega y del camino de respaldo. Concreto: cuando el daemon reenvia una
  peticion al endpoint de Antigravity, un plazo declarado y un plan B (por ejemplo, la ruta
  alternativa del gateway, o un resultado parcial con aviso). Ganancia: un cuelgue del endpoint
  no se convierte en un turno colgado.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src-tauri/src/commands/settings_agent.rs` (`settings_agent_apply, settings_agent_reject, ApplyResult`) -> `rust-core/src/cockpit_server.rs`
- `src-tauri/src/services/ai/provider.rs` (`StreamChunk, ToolCallEvent`) -> `rust-core/src/llm_gateway.rs`
- `src-tauri/src/services/ai_webview/provider_send.rs` (`DELIVERY_DEADLINE, fallback, handle_send_outcome`) -> `rust-core/src/antigravity_gateway.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-03-27. Proyecto joven sin uso verificable.
- **Riesgo de la capa de webview:** depender de la interfaz web de un proveedor es frágil por
  definicion y roza los terminos de servicio. Para MegaDaemon, que ya habla con el endpoint de
  Antigravity de forma nativa, la idea a tomar es la disciplina de entrega (plazo, respaldo,
  resultado tipado), no el mecanismo de webview.
- **Limites del analisis:** se leyeron el README (10.7 KB) y la superficie publica de 22 ficheros
  Rust de 698. No se leyeron las implementaciones ni el frontend Svelte. El comportamiento
  exacto es NO VERIFICADO.
