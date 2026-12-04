# treeleaves30760/all-code

- URL: https://github.com/treeleaves30760/all-code
- License: MIT | Language: Rust | Stars: 11 | Last push: 2026-12-02T15:35:56Z
- Size: 350 files

## Que es
all-code (CLI `alc`): configura los proveedores de LLM una vez y lanza Claude Code, Codex CLI, OpenCode, Goose, Kimi, Qwen, Copilot o agy con el proveedor que quieras —incluido Claude Code usando tu login de Codex/ChatGPT—. Además refleja la sesión en una página web para manejarla desde el móvil, y muestra uso, TPS y coste por login.

## Stack
Rust puro (~3,7 MB) con un puente HTTP local. `src/agents/`: un módulo por agente (`claude.rs`, `codex.rs`, `copilot.rs`, `opencode.rs`, `goose.rs`, `kimi.rs`, `qwen.rs`, `agy.rs`, `pi.rs`) más `claude_settings.rs` y `metrics.rs`. `src/bridge/`: el núcleo del puente (`api.rs`, `chat.rs`, `responses.rs`, `upstream.rs`, `failover.rs`, `affinity.rs`, `tiers.rs`, `models.rs`, `messages/` con request/response/translate/tokens/turn). `src/launch/`: el lanzamiento de agentes (`spec.rs`, `session.rs`, `process.rs`, `preview.rs`). `src/dashboard/`: informes de uso (`usage.rs`, `tps.rs`). Catálogos en JSON (`models/codex.json`, `models/antigravity.json`).

## Arquitectura
- `src/bridge/`: el proxy que traduce entre el protocolo del cliente y el del upstream, con `messages/translate.rs` para el formato Messages, `responses.rs` para Responses, `upstream.rs` para el stream del upstream y `exhausted_quota`.
- `src/bridge/failover.rs`: la política de failover (`src/bridge/failover/tests.rs` con sus tests).
- `src/bridge/tiers.rs`: mapeo de alias de modelo por nivel.
- `src/bridge/affinity.rs`: afinidad de sesión; `src/bridge_host/`: el host del bridge (`files.rs`, `serve.rs`, `observer_auth.rs`).
- `src/agents/`: cómo configurar cada cliente; `src/launch/`: cómo lanzarlos.
- `src/model_catalog.rs`, `src/config.rs`, `src/file_lock.rs`, `src/doctor.rs`.

## Las tres mejores ideas
1. **Failover sólo por cuota, nunca por error ni por stream ya empezado.** El doc de `src/bridge/failover.rs` lo razona con precisión: sólo se mueve la sesión ante un rechazo *antes de que haya salido un solo byte* y sólo por cuota — HTTP 429, HTTP 402 (el "sin créditos" de OpenRouter/DeepSeek) y el frame de plan agotado de Codex (`UpstreamStream::exhausted_quota`). Explícitamente **no** se failover ante 400/401/403 ("son del usuario: una petición mala, una key mala"), **no** ante 5xx o fallo de conexión ("suelen ser un blip que el reintento del propio agente supera"), y **nunca** un stream que ya empezó ("el agente ya mostró parte de la respuesta"). Por qué es buena: un failover mal definido quema cuentas ajenas y esconde errores reales. DÓNDE: `src/bridge/failover.rs` (doc de módulo y `tests.rs`).
2. **Cooldown con el reloj del proveedor y techo duro, con reintento periódico para no perder créditos.** El mismo módulo: la espera es la que dice el upstream (`retry_hint`: `resets_in_seconds`, `retry-after`, cabeceras de ventana de Codex, cabeceras de reset de OpenAI y Anthropic), si no `DEFAULT_COOLDOWN`, y "nunca más de `MAX_COOLDOWN`" — con el argumento explícito: "a plan that resets in six days is asked again hourly, so credits bought in the meantime are noticed". Por qué es buena: respeta la señal del proveedor sin letargo indefinido. DÓNDE: `src/bridge/failover.rs` (`retry_hint`, `DEFAULT_COOLDOWN`, `MAX_COOLDOWN`).
3. **Mapeo de alias por nivel que sólo toca lo reconocible y deja pasar todo lo demás.** En `src/bridge/tiers.rs`, `ModelTiers` mapea `strongest`/`default`/`cheapest`; `model_id()` quita el sufijo `[1m` (que pide ventana de contexto, no modelo) y `alias_tier()` sólo reconoce ids de Claude. El doc: "Anything else - a GPT id, or a model alc has never heard of - **passes through untouched**, which is what keeps a new Codex model usable on the day it ships." Por qué es buena: el filtro estricto evita romper modelos futuros y evita recursiones. DÓNDE: `src/bridge/tiers.rs` (`model_id`, `alias_tier`).

## Qué podría tomar MegaDaemon
- **Política de failover explícita y testeada en `rust-core/src/llm_gateway.rs` y `antigravity_gateway.rs`**: escribir el módulo con el mismo contrato (sólo 429/402/cuota agotada; nunca 4xx de credencial; nunca 5xx; nunca stream empezado) y sus tests. Es una decisión de diseño que evita inadvertidas fugas de cuota entre cuentas.
- **`retry_hint` como campo del proveedor**: `provider_catalog.rs` debería poder declarar "mi cuota se reinicia en X segundos" y "mi window es de 5 horas / semanal", y el gateway leerlo en vez de adivinar. Encaja con `quota_guard.rs` y con la cola de relé de AuthBaton.
- **Alias por nivel para `model_catalog.rs`**: un catálogo con `strongest`/`default`/`cheapest` por familia de proveedor, con el mismo criterio de "sólo tocar lo reconocible" para no romper modelos nuevos.
- **`doctor.rs`** (un "doctor" que diagnostica la configuración) es un módulo que MegaDaemon podría tener en `rust-core/src/cockpit_doctor.rs` — ya existe un nombre equivalente, así que la idea es "ofrecer un comando de diagnóstico accionable", no inventar una nueva función.

- **Puerto directo:** `src/bridge/failover.rs` (`retry_hint / DEFAULT_COOLDOWN / MAX_COOLDOWN`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `src/bridge/failover.rs` (`criterio de failover solo por cuota`) -> `rust-core/src/llm_gateway.rs`.
- **Puerto directo:** `src/bridge/tiers.rs` (`ModelTiers / model_id / alias_tier`) -> `rust-core/src/model_options.rs`.
- **Puerto directo:** `src/bridge/affinity.rs` (`afinidad de sesión`) -> `rust-core/src/antigravity_sessions.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto multi-agente muy amplio** (350 ficheros, 9 agentes soportados): la parte que interesa a MegaDaemon es el puente (`src/bridge/`), no el lanzador.
- **Dependencia de credenciales ajenas** (el `auth.json` de `codex login`): el mismo tema de ToS que en otros de la tanda; para MegaDaemon el aprendizaje es la política de failover, no el producto.
- **Riesgo de "documentar para copiar"**: la regla del proyecto obliga a citar idea y fichero, no código; estos ficheros describen la política en prosa, lo cual facilita documentarlo sin transcribir.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/failover_cuota.rs` | `Motivo / clasifica / es_rechazo_de_cuota / espera_de_rechazo / Enfriamiento` | `solo_el_rechazo_de_cuota_mueve_la_sesion / la_espera_la_dice_el_proveedor_y_se_acota` | treeleaves30760/all-code: src/bridge/failover.rs | `8784311` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

