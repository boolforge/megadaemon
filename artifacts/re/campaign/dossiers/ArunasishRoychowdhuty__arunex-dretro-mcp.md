# ArunasishRoychowdhuty/arunex-dretro-mcp

- URL: https://github.com/ArunasishRoychowdhuty/arunex-dretro-mcp
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 0 | Last push: 2026-12-02T03:33:12Z
- Size: 6 files

## Que es
Servidor MCP en un único binario Rust (`stdio` y `Streamable HTTP /mcp`) que conecta Codex o ChatGPT directamente con una instancia local de Antigravity. Expone herramientas para lanzar tareas, esperar conversaciones, listar y leer transcripciones y artefactos, listar plugins y sesiones, y además un conjunto de herramientas de fichero y de control del escritorio de Windows.

## Stack
Un solo crate: `Cargo.toml` + `src/main.rs` (~74 KB de Rust) y `.cargo/config.toml`. Sin framework visible, sin dependencias declaradas en el README; compilación con `cargo build --release` y salida `target\release\arunex-dretro-mcp.exe`. Sin frontend, sin tests visibles, sin CI.

## Arquitectura
Todo vive en `src/main.rs`. La superficie de herramientas está organizada en tres grupos: (1) Antigravity (agente y conversaciones), (2) espacio de trabajo de sólo lectura acotado a `--workspace` / `ANTIGRAVITY_WORKSPACE`, (3) acceso a fichero completo `fs_*` y control del escritorio `desktop_*`.

## Las tres mejores ideas
1. **Herramientas sensibles con `confirm: true` obligatorio.** `antigravity_update_conversation` / `antigravity_delete_conversation` exigen `confirm: true`; lo mismo para `fs_delete_path` y `fs_move_path`. Por qué es buena idea: la aprobación se pide en el *argumento de la herramienta*, no en un diálogo externo ni en una config; el LLM tiene que escribirla explícitamente, y el servidor puede rechazar la llamada sin ese campo. Es la forma más simple y más portable de un gate de destructividad. DÓNDE: `src/main.rs` (definición de las herramientas y validación de `confirm`).
2. **Alcance de workspace por defecto, y el acceso completo es una bandera explícita.** El README: "Scoped Workspace Tools (read-only, bounded to `--workspace` / `ANTIGRAVITY_WORKSPACE`)" y "Full File Access Tools (`fs_*`, **unlocked by default in stdio** unless `--workspace` is set, or pass `--allow-full-fs`)". Por qué es buena: el modo de transporte decide el perfil de permisos —stdio (local, de confianza) es más permisivo que HTTP; y aun así el acceso total se activa con una bandera, no por omisión. DÓNDE: `src/main.rs` (parsing de `--workspace`, `ANTIGRAVITY_WORKSPACE`, `--allow-full-fs`).
3. **Doble transporte en el mismo binario: `stdio` y `Streamable HTTP /mcp`.** Por qué es buena: un mismo binario sirve al cliente local (Codex/ChatGPT arrancándolo como proceso) y a un cliente remoto, sin mantener dos implementaciones. DÓNDE: `src/main.rs`.

## Qué podría tomar MegaDaemon
- **`confirm: true` como gate de destructividad en `rust-core/src/mcp_server.rs` y `mcp_control.rs`**: es la forma más barata y más portable de exigir confirmación explícita para borrar/mover, y encaja con la política de "el turno de confirmación no aprende" ya vista en el dosier de yori-chatgpt. La regla debe estar en el servidor (schema del tool), no en el prompt.
- **Perfil de permisos según el transporte**: `mcp_server.rs` puede aplicar un conjunto de herramientas distinto al abrirse en stdio (local) que al exponerse por HTTP (remoto). Es una decisión de seguridad que hoy probablemente no se toma por transporte.
- **`--workspace` como raíz acotada** para las tools de fichero: cualquier tool de filesystem debería refuseir cualquier ruta fuera de la raíz configurada, con normalización (symlinks, `..`) hecha en el servidor.
- **Un único binario que sirve a varios hosts** (Codex, ChatGPT, Claude Code) reduce el número de superficies de despliegue de MegaDaemon en el móvil.

- **Puerto directo:** `src/main.rs` (`antigravity_update_conversation / antigravity_delete_conversation [confirm: true]`) -> `rust-core/src/mcp_server.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/main.rs` (`fs_move_path / fs_delete_path [confirm: true]`) -> `rust-core/src/gates.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/main.rs` (`workspace_read_file / workspace_search [--workspace]`) -> `rust-core/src/tool_policy.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/main.rs` (`stdio + Streamable HTTP en el mismo binario`) -> `rust-core/src/mcp_server.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Muy poco código (6 ficheros)**: es un "atajo" funcional, no un proyecto con historia. La cobertura de casos es desconocida y el manejo de `confirm` no está verificado en el código.
- **Superficie de riesgo intrínseca**: control del escritorio + borrado de ficheros + lectura de artefactos, todo expuesto por MCP. En MegaDaemon esto debe pasar por `gates.rs`, no por un argumento opcional.
- **`--allow-full-fs` por defecto en stdio** es una decisión discutible: para un daemon de teléfono, lo razonable es lo contrario (acotado por defecto siempre).
