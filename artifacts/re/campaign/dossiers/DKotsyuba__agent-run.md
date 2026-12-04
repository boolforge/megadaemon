# DKotsyuba/agent-run

- URL: https://github.com/DKotsyuba/agent-run
- License: MIT | Language: Rust | Stars: 6 | Last push: 2026-12-03T22:12:19Z
- Size: 801 files

## Que es
agent-run: supervisor local en Rust para agentes de código (Codex, Claude Code, GLM, OpenCode). Lanza los hijos como trabajos asíncronos duraderos, registra **resultados verificados** en SQLite, controla la capacidad de los proveedores y expone la misma superficie de herramientas por CLI, por servidor MCP en stdio y por una API JSON-RPC sobre socket Unix.

## Stack
Workspace Rust con crates separados: `crates/agent-run-adapters/` (auth, codex, claude, glm, opencode, mcp_catalog, plugins, provider, redact, worker_scope, command_policy, managed_role, native_owner), `crates/agent-run-config/` (config, policy, profiles, provider_config, provider_migration, role_plan, services, snapshot) y el dominio. Tests de contrato por adaptador (`crates/agent-run-adapters/tests/adapter_contract.rs`, `codex_session.rs`, `codex_trust.rs`, `ownership_gate.rs`, `redaction.rs`, …). `cargo xtask` para la verificación (`cargo xtask family verify` dentro de `cargo xtask check`), `cargo nextest`, `family.toml` como declaración de estándar.

## Arquitectura
- `crates/agent-run-adapters/src/`: un adaptador por motor (`claude.rs`, `codex.rs` + `codex/` con limits, models, session, `glm.rs`, `opencode.rs`) y las piezas transversales (`auth.rs`, `authorized_request.rs`, `command_policy.rs`, `worker_scope.rs`, `materialize.rs`, `redact.rs`, `mcp_catalog.rs`, `plugins.rs`, `managed_role.rs`, `native_owner.rs`).
- `crates/agent-run-config/src/`: configuración y perfiles (`config.rs`, `policy.rs`, `profiles.rs`, `provider_config.rs`, `provider_migration.rs`, `role_plan.rs`, `snapshot.rs`).
- `.family/`: manifiesto y línea base del estándar (`.family/manifest.json`, `.family/baseline/scaffold-family.toml`); `docs/family-standard.md`.
- Tres superficies (CLI, MCP stdio, socket JSON-RPC) sobre un único dispatcher.

## Las tres mejores ideas
1. **Aislar las capacidades del worker del entorno que heredan los hijos.** En `crates/agent-run-adapters/src/worker_scope.rs`: la capability `AGENT_RUN_WORKER_*` pertenece sólo al hijo MCP del worker, y los sockets del sistema `AGENT_RUN_SYSTEM_*` sólo al supervisor; "ninguno debe llegar a un shell, test o CLI hijo que el agente lance, donde podría actuar por accidente sobre el Run vivo". Y lo resuelve **por motor**: en Codex quita cada `AGENT_RUN_*` del shell vía `shell_environment_policy.exclude` (`CODEX_SHELL_EXCLUDE`); en Claude hace una **copia privada por intento** del `--mcp-config` sellado y mete la capability sólo ahí (porque Claude Code pasa todo su entorno a Bash); en OpenCode quita los nombres privados del entorno de `serve` y los deja en un `context-file` privado por intento. Por qué es buena idea: cada motor tiene una forma distinta de filtrar el entorno, y el patrón "sellar por intento, nunca en un fichero compartido" evita que dos runs se pisen. DÓNDE: `crates/agent-run-adapters/src/worker_scope.rs` (`scope_claude_worker_mcp`, `scope_opencode_worker_mcp`, `CODEX_SHELL_EXCLUDE`).
2. **Política de comandos negados materializada como shims refractarios, sin pisar lo que el usuario tocó.** En `command_policy.rs`: `validate_denied_commands` exige nombres desnudos (alfanuméricos, `_`, `.`, `+`, `-`) y deduplica de forma determinista; `materialize_refusal_commands` escribe un shim `#!/bin/sh` que imprime "agent-run: command denied by owner policy" y sale con 126, en un directorio con un marcador `.agent-run-command-policy.json`, y refresca **sin reemplazar entradas modificadas por el usuario**. Por qué es buena:implementa "deny" sin tocar la configuración del usuario ni el PATH global, y es idempotente. DÓNDE: `crates/agent-run-adapters/src/command_policy.rs`.
3. **Declarar un estándar familiar y verificarlo, declarando honestamente qué es declaración y qué es cumplimiento.** `family.toml` declara la adopción de un estándar (perfil residente+local, un dispatcher tras la CLI, MCP stdio, API por socket Unix, baseline de compilador/SDK, contrato de entrega sellada) y `.family/manifest.json` + `cargo xtask family verify` lo verifican dentro de `cargo xtask check`; el README es explícito: "it is a declaration, not a compliance certificate" y `docs/family-standard.md` registra qué se adopta, qué sólo se observa y qué queda abierto. Por qué es buena: un gate que valida un *contrato de forma de entrega* (binarios nativos firmados/sellados, toolchain fijado) y que admite sus límites. DÓNDE: `family.toml`, `.family/`, `docs/family-standard.md`, `cargo xtask`.

## Qué podría tomar MegaDaemon
- **Scoping de secretos por intento en `rust-core/src/secretos.rs`, `api_key.rs` y `hooks_bridge.rs`**: si MegaDaemon lanza procesos hijos (Claude Code, Codex CLI, agentes Antigravity), las claves del daemon no deben estar en su entorno. El enfoque de agent-run (excluir por nombre en Codex; copia privada por intento en Claude; fichero de contexto en OpenCode) es un catálogo de soluciones ya resueltas por motor. Es la lección más directamente aplicable de toda la tanda.
- **Política de comandos negados con shims en `rust-core/src/tool_policy.rs`**: un "deny" que se materializa como shim en un directorio privado, con marcador de propiedad y sin sobrescribir lo modificado, con `exit 126` como código canónico.
- **Un dispatcher y tres superficies** para `rust-core/src/mcp_server.rs`, `mcp_control.rs` y el CLI: la misma semántica expuesta por CLI, MCP stdio y socket JSON-RPC, para que la Web UI, el móvil y los agentes hablen con el mismo núcleo.
- **Resultados verificados en SQLite** en `rust-core/src/acp_sesion_store.rs`: no "el hijo terminó con 0", sino "el resultado fue verificado contra X", que es la diferencia entre un log y una prueba.

- **Puerto directo:** `crates/agent-run-adapters/src/worker_scope.rs` (`scope_claude_worker_mcp / scope_opencode_worker_mcp / CODEX_SHELL_EXCLUDE`) -> `rust-core/src/secretos.rs`.
- **Puerto directo:** `crates/agent-run-adapters/src/command_policy.rs` (`validate_denied_commands / materialize_refusal_commands / REFUSAL`) -> `rust-core/src/tool_policy.rs`.
- **Puerto directo:** `crates/agent-run-adapters/src/redact.rs` (`redacción de secretos`) -> `rust-core/src/redact_forma.rs`.
- **Puerto directo:** `family.toml` (`contrato de entrega + cargo xtask family verify`) -> `rust-core/src/gates.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Scope grande** (801 ficheros, 11 MB de Rust): hay que leer por partes; el valor real está en `worker_scope.rs` y `command_policy.rs`.
- **El proyecto declara su propio estándar**: `family.toml` describe un estándar de la "familia Agent MCP" del propio autor; no es un estándar externo, así que no hay que adoptarlo, sólo la idea de verificar un contrato de entrega.
- **Dependencia de CLIs externos**: los motores (Codex, Claude) son dependencias externas y sus formatos cambian; en MegaDaemon las credenciales y formatos son propios (ACP), lo que reduce el riesgo.
