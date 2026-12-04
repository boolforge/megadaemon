# ugurboz/openchef

- URL: https://github.com/ugurboz/openchef
- License: Apache-2.0 | Language: Rust | Stars: 3 | Last push: 2026-12-03T23:28:19Z
- Size: 478 files

## Que es
OpenChef: orquestador local de los agentes de codificación que ya pagas (Claude Code, Codex y Antigravity). Planifica el trabajo, te pide que apruebes el plan, reparte cada paso al mejor agente que todavía tenga cuota, **comprueba el resultado con comandos reales** y hace que un agente de *otro* proveedor lo revise y lo corrija. Cuando una suscripción se agota, el trabajo pasa a otra; cuando todas se agotan, espera al reset y continúa.

## Stack
Workspace Rust: `crates/openchef-api/` (contratos: `approvals.rs`, `chat.rs`, `chef.rs`, `client.rs`, `mcp.rs`, `plans.rs`, `projects.rs`, `quota.rs`, `report.rs`, `settings.rs`, `tasks.rs`, `transport.rs`, más `schema/report.schema.json`), `crates/openchef-cli/` (comandos + TUI, con tests de PTY y ConPTY: `tests/conpty.rs`, `tests/pty.rs`), `crates/openchef-config/` (config, defaults, doctor, modelos) y `crates/openchef-core/` (`approval.rs`, `debate.rs`, `machine.rs`, `macros.rs`, `status.rs`). Rust 1.100, `cargo nextest`, `clippy.toml`, TUI propia.

## Arquitectura
- `crates/openchef-core/src/debate.rs`: el mecanismo de revisión cruzada entre proveedores.
- `crates/openchef-core/src/approval.rs`: la aprobación del plan.
- `crates/openchef-api/src/quota.rs`: el estado de cuota por agente; `crates/openchef-api/src/report.rs` + `schema/report.schema.json`: el informe final con esquema declarado.
- `crates/openchef-cli/src/commands/`: un comando por capacidad (`approvals.rs`, `chef.rs`, `daemon.rs`, `doctor.rs`, `init.rs`, `mcp.rs`, `plans.rs`, `projects.rs`, `quota.rs`, `report.rs`, `tasks.rs`, `version.rs`).
- `crates/openchef-config/src/doctor.rs`: el diagnóstico de configuración.

## Las tres mejores ideas
1. **Revisión cruzada obligatoria entre proveedores distintos.** El README: "checks the result with real commands, and has an agent from a **different provider** review and fix it"; la captura de pantalla muestra "Codex implements a step while Claude (Opus) reviews it". Por qué es buena idea: el revisor no puede estar correlacionado con el implementador (mismo modelo, mismo sesgo, mismo caché de prompt), así que la revisión tiene valor real; y el capítulo está aislado en `debate.rs`. DÓNDE: `crates/openchef-core/src/debate.rs`, `crates/openchef-api/src/chef.rs`.
2. **La cuota decide a quién le toca el paso, no sólo si se puede seguir.** "hands each step to **the best agent that still has quota**" y "When one subscription runs out, the work moves to another; when all of them are out, it waits for the reset and carries on." Por qué es buena: combina calidad (el "mejor" agente) con disponibilidad (el que tiene cuota), y el caso "todas agotadas ⇒ esperar al reset" es explícito y no un cuelgue silencioso. DÓNDE: `crates/openchef-api/src/quota.rs`, `crates/openchef-core/src/status.rs`.
3. **Informe final con JSON Schema declarado, como contrato de integración.** `crates/openchef-api/schema/report.schema.json` con `crates/openchef-api/tests/fixtures/report.json` y `tests/report.rs`. Por qué es buena: el informe de un run es un artefacto verificable por máquina, no un texto; el esquema permite validar y evolucionar el contrato. DÓNDE: `crates/openchef-api/src/report.rs`, `schema/report.schema.json`.

## Qué podría tomar MegaDaemon
- **Revisión cruzada entre proveedores distintos** para `rust-core/src/agent_motor.rs` y `agent_mejora.rs`: una auto-mejora o una tarea delegada debería ser revisada por un modelo de otro proveedor (Antigravity/Gemini revisando a OpenAI, o al revés). Es la forma más directa de evitar que el motor se auto-confirme. Requiere el módulo de "debate"/revisión con roles, como `debate.rs`.
- **Selección de agente por calidad × cuota disponible** para `llm_gateway.rs` y `quota_guard.rs`: cuando la cuota del proveedor preferido se agota, el plan se enruta al siguiente que pueda, sin que el usuario tenga que intervenir (encaja con la política de failover por cuota de all-code).
- **Esquema JSON para los informes del daemon** en `rust-core/src/agent_digest.rs`: un `digest.schema.json` versionado, validado en CI, para que la Web UI y el móvil consuman un contrato estable.
- **`doctor.rs` y `commands/doctor.rs`** para `rust-core/src/cockpit_doctor.rs`: ya existe el nombre en MegaDaemon; la idea concreta a adoptar es el criterio "un comando por capacidad" en el CLI.

- **Puerto directo:** `crates/openchef-core/src/debate.rs` (`Debate / DebateDepth / MAX_CRITICS / MAX_ROUNDS`) -> `rust-core/src/agent_mejora.rs`.
- **Puerto directo:** `crates/openchef-core/src/approval.rs` (`Approval / ApprovalKind / ApprovalStatus / APPROVAL_TIMEOUT`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `crates/openchef-api/src/quota.rs` (`PoolQuota / QuotaResult`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `crates/openchef-api/schema/report.schema.json` (`esquema JSON del informe de run`) -> `rust-core/src/agent_digest.rs`.

- **Puerto directo:** `crates/openchef-quota/src/health.rs` (`Health` / `health_of`) -> `rust-core/src/quota_pool.rs`.

## Riesgos

- **Apache-2.0:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **WIP sin release** ("under active development and has not been released yet", "expect rough edges"): verificar cada idea contra el código real.
- **Producto ligado a CLIs de terceros** (Claude Code, Codex): el orquestador de MegaDaemon habla ACP, así que las ideas se trasladan pero el andamiaje no.
- **478 ficheros**: hay que entrar por `core/` y `api/`; el resto es CLI y TUI.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/quota_pool.rs` | `salud_de / InformeCuota / EstadoSonda` | `la_salud_se_calcula_de_la_peor_ventana / sin_ventanas_no_se_inventa_que_esta_bien` | ugurboz/openchef: crates/openchef-quota/src/health.rs + crates/openchef-api/src/quota.rs | `ad16f78` |
| `rust-core/src/agent_debate.rs` | `Debate / ProfundidadDebate / Importancia` | `la_tabla_depende_de_la_importancia / la_profundidad_se_valida_y_se_avisa` | ugurboz/openchef: crates/openchef-core/src/debate.rs | `ad16f78` |
| `crates/gates/src/aprobacion_estado.rs` | `TipoAprobacion / EstadoAprobacion / Decision` | `una_pregunta_se_responde_y_un_comando_se_aprueba / la_peticion_caduca_a_los_quince_minutos` | ugurboz/openchef: crates/openchef-core/src/approval.rs | `ce483c8` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).
