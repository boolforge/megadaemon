# Puertos ya aplicados (codigo dentro de MegaDaemon)

Registro de los puertos de la campana que ya estan **trasplantados, adaptados y testados** en el repo. Un puerto entra aqui cuando: (1) el codigo esta en `rust-core/src/` (o `crates/`), (2) tiene su test, y (3) hay un commit con SHA.

Cada agente anade su fila. El estado del repo es lo que manda: si un commit se revierte o se rehace, se actualiza la fila.

## Tabla de puertos aplicados

| Fecha | Repo upstream | Fichero upstream (simbolo) | Modulo destino | Commit | Test | Mecanica |
|---|---|---|---|---|---|---|
| 2026-12-04 | sahme209/distill | `src/permissions.rs` (`Verdict`, `Rules::verdict`, `same_verdict`, `decide`, `glob`) | `rust-core/src/veredicto_permisos.rs` (nuevo; destino `gates.rs`) | `6ed8c0b` | 8 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | Moodsterapp/orbit | `src-tauri/src/permits.rs` (`Need`, `Trust`, `asks`, `named_in`, `app`) | `rust-core/src/clase_consecuencia.rs` (nuevo; destino `tool_policy.rs`) | `6ed8c0b` | 7 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | dominik-lenhart/dove | `src/audit.rs` (`AuditRecord`, `record_hash`, `verify`, `prune`) | `rust-core/src/auditoria_cadena.rs` (nuevo; destino `recordings.rs`) | `6ed8c0b` | 6 tests (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | Richards-LLC/cassy | `cas-cli/src/gates/facts.rs` (`record_refusal`, `record_override`, `last_refused_codes`, `summarize`) | `rust-core/src/historial_rechazos.rs` (nuevo; destino `gates.rs`) | `6ed8c0b` | 10 tests (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | feoren/hangar | `src-tauri/src/claims.rs` (`Claim`, `Overlap`, `OverlapLevel`, `LineRange::near`) | `rust-core/src/solape_ficheros.rs` (nuevo; destino `delegate.rs`) | `3d5076b` | 6 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | JiachengWu591/anchor | `crates/agent/src/disconnects.rs` (`BURST_EVERY`, `settle`, `burst`) | `rust-core/src/bloqueo_tramos.rs` (nuevo; destino `quota_guard.rs`) | `3d5076b` | 7 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | alphaonedev/ai-memory-mcp | `src/handlers/accept_provenance.rs` (`ProvenanceShape`, `resolve_from_headers`, `parse_value`) | `rust-core/src/procedencia_acceso.rs` (nuevo; destino `api_key.rs`) | `3d5076b` | 8 tests (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | cayleb-james2008/ergon | `src/self_improve.rs` + `src/quality_bar.rs` (`ArtifactVersionEntry`, `ArtifactEvolution`, `QualityBar`, `QualityRunRecord`, `task_family_key`) | `rust-core/src/evolucion_artefacto.rs` (nuevo; destino `agent_mejora.rs`) | `dbf27551` | 8 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | blueokanna/Crabforge | `crates/core/src/gateway.rs` (`router`, `Gateway`, `Target`) | `rust-core/src/grupo_rutas.rs` (nuevo; destino `llm_gateway.rs`) | `dbf27551` | 8 tests (crate aislado) + mutacion | reimplementacion de la idea (PolyForm Perimeter 1.0.0, no OSI) |
| 2026-12-04 | mateusz-szczyrzyca/team-agents | `crates/agent-core/src/plan/judge.rs` (`JudgementState`, `steps_to_judge`, `check_run`, `refuse_command`) | `rust-core/src/juzgo_pasos.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `65539fe` | 15 tests en verde (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | gnoviawan/troupe | `apps/rune/crates/client/src/ledger.rs` (`Ledger`, `CallState`, `refuse`/`down`, `is_in_progress_receipt`) | `rust-core/src/ledger_peticiones.rs` (nuevo; destino `delegate.rs`) | `c30f7a1` | 15 tests en verde (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | mateusz-szczyrzyca/team-agents | `crates/agent-core/src/review_findings.rs` (`Severity`, `Finding`, `blocks`, veredicto coherente con los hallazgos) | `rust-core/src/hallazgos_revision.rs` (nuevo; destino `agent_mejora.rs`) | `0c33a6f` | 9 tests en verde (crate aislado) | copia + atribucion (MIT); el lexer de texto del reporte no se porta (el daemon recibe los hallazgos ya estructurados) |
| 2026-12-04 | miuuyy/Octopus-SI-OS | `crates/octopus-policy/src/lib.rs` (`ArtifactVerb`, `ArtifactAccess::intersect`, `ArtifactAccess::masked_by_verbs`, `CapSet`) | `rust-core/src/acceso_artefacto.rs` (nuevo; destino `tool_policy.rs`) | `a9b4b84` | 10 tests en verde (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | sbharga/rsc | `src/research/gaps.rs` (`parseo de la ronda de huecos + reparto del presupuesto de entrada`) | `rust-core/src/huecos_agente.rs` (nuevo; destino `agent_mejora.rs`) | `182d837` | 5 tests (crate aislado) + mutacion | copia + atribucion (MIT/Apache-2.0 dual) |
| 2026-12-04 | reseller-rs/reseller | `src/billing.rs` (`credito en lotes, primero el que caduca; lo que no alcanza es deuda`) | `rust-core/src/lotes_credito.rs` (nuevo; destino `delegate.rs`) | `182d837` | 7 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | MarsLuay/chatgpt-queue-optimizer | `rust/queue_schema.rs` (`contrato del esquema durable y plan de restauracion`) | `rust-core/src/esquema_durable.rs` (nuevo; destino `task_scheduler.rs`) | `182d837` | 6 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | codewhale-hq/Codewhale | `crates/engine/src/route_budget.rs` (`techo de salida con procedencia; la ausencia en el catalogo no es permiso`) | `rust-core/src/techo_salida.rs` (nuevo; destino `delegate.rs`) | `182d837` | 6 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | XRSec/Aura | `src-tauri/src/security.rs` (`validate_shell_policy`, `has_restricted_shell_syntax`) | `rust-core/src/shell_policy.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `b4452e4` (etiqueta `tanda7-shell-policy`) | 8 tests en verde (crate aislado) + mutation check | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | XRSec/Aura | `src-tauri/src/security.rs` (`canonical_root`, `ensure_inside`, `resolve_existing_path`, `resolve_write_path`, `normalize_pi_path_input`) | `rust-core/src/path_jail.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `a93d899` (etiqueta `tanda7-path-jail`) | 12 tests en verde (crate aislado) + mutation check | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | Caffrey-Li/ankou-app | `crates/core/src/guard.rs` (`Capability`, `Grant`, `PathScope`, `ConfirmToken`, `is_write`) | `rust-core/src/authorization_grants.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `6a77f3ed` + `bfadeb5d` (etiquetas `tanda7-otorgamiento`, `tanda7-en`) | 12 tests en verde (crate aislado) + mutation check | copia + atribucion (Apache-2.0) |
| 2026-12-04 | MorseWayne/aisub2api | `crates/aisub2api-providers/src/http.rs` (`should_retry_result`, `should_retry_status`, `is_non_retryable_rate_limit_headers`) | `rust-core/src/retry_policy.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `f1ae0424` + `bfadeb5d` (etiquetas `tanda7-politica-reintento`, `tanda7-en`) | 11 tests en verde (crate aislado) + mutation check | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | roviix/nexus | `crates/nexus-gateway/src/provider/wire.rs` (dialect_of`, `is_passthrough`, `sanitize_anthropic_thinking_blocks) | `rust-core/src/dialecto_proveedor.rs` (nuevo; destino `llm_gateway.rs`) | `ed5cc41` | 8 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | roviix/nexus | `crates/nexus-accounts/src/usage.rs` (AccountUsage`, `PlanRegime`, `plan_regime`, `includes_third_party_models) | `rust-core/src/regimen_cuenta.rs` (nuevo; destino `quota_guard.rs`) | `ed5cc41` | 7 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | anomalyco/opencode-rune | `apps/browser-engine/src/frame_authority.rs` (`ArmState`, `Frame`, `WebTarget`, `Access`, `check_frame`, `verify_typed_call`) | `rust-core/src/autorizacion_frame.rs` (nuevo; destino `tool_policy.rs`) | `10fa21e` | 9 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | ranjanj1/ai-bugs-by-language | `analysis/results.py` (`share`, `_agg`, `_q`, `ci`, `diff_ci`) | `crates/gates/src/incertidumbre.rs` (nuevo; destino `crates/gates/src/medir.rs`) | `10fa21e` | 7 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | vstaln/gray-codex-sub | `src/session.rs` (Claim`, `take`, `give_back`, `ParkedCall`) | `rust-core/src/sesiones_aparcadas.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | agent-of-empires/agent-of-empires | `src/session/deletion.rs` (PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) | `rust-core/src/borrado_transaccional.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | dhkts1/tcr | `src/proxy/mod.rs` (is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `classify_transient_429`) | `rust-core/src/cuota_reintento.rs` (nuevo; destino `delegate.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | nosliwhtes/ozark-wayfinder-mcp | `src/tools.rs` (open_passage`, `digest_of`, `references`) | `rust-core/src/citas_digest.rs` (nuevo; destino `agent_mejora.rs`) | `ed5cc41` | 8 tests (crate aislado) | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | Rubilax84/codeglance | `src/hook/read_guard.rs` (ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) | `rust-core/src/lectura_guardada.rs` (nuevo; destino `hooks_bridge.rs`) | `ed5cc41` | 11 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | mtj5576-tech/TRS | `crates/trs-ir/src/sap.rs` (`parse_contract_sap`, `SapParseReport`, `normalize_contract_aliases`) | `rust-core/src/reparacion_json.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `aac94c9` (etiqueta `tanda2-reparacion-json`) | 6 tests en verde (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | vvooki-sys/loomem | `loomem-core/src/search/fusion.rs` (`fuse`, `renormalize`, `RRF_K`) + `signals/recency.rs` + `query_taxonomy.rs` | `rust-core/src/fusion_rrf.rs` (nuevo; destino `contexto.rs`) | `b51c4b6` (etiqueta `tanda2-fusion-rrf`) | 16 tests en verde (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | x0c/subswap | `crates/core/src/quota_schedule.rs` (`ScheduleConfig`, `next_due_at_with_deadline`, `jittered_interval`) + `model.rs` (`Account`, `Quota`, `QuotaPoolSemantics`) | `rust-core/src/politica_cuota.rs` (nuevo; destino `quota_guard.rs`) | `9590e43` (etiqueta `tanda2-politica-cuota`) | 16 tests en verde (crate aislado) | copia + atribucion (MIT) |

| 2026-12-04 | ugurboz/openchef | `crates/openchef-quota/src/health.rs` (`Health`, `health_of`) + `crates/openchef-api/src/quota.rs` (`PoolQuota`, `QuotaResult`, `ProbeStatus`) | `rust-core/src/quota_pool.rs` (nuevo; destino `quota_guard.rs`) | `ad16f78` | 5 tests (crate aislado) + mutation check | copia + atribucion (Apache-2.0) |
| 2026-12-04 | ugurboz/openchef | `crates/openchef-core/src/debate.rs` (`Debate`, `DebateDepth`, `MAX_CRITICS`, `MAX_ROUNDS`) | `rust-core/src/agent_debate.rs` (nuevo; destino `agent_mejora.rs`) | `ad16f78` | 5 tests (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | mizaawa/ZakoProxyCLI | `src/providers/balances.rs` (`SessionLocks`, `run_balance_refresh`, `balance_timer`) | `rust-core/src/quota_saldos.rs` (nuevo; destino `quota_guard.rs`) | `ad16f78` | 3 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | WiggidyW/diverge-grok-bot-unofficial | `grok-bot-unofficial-agent/src/approvals.rs` (`Approval`, `Approvals`, `text`) | `crates/gates/src/aprobaciones.rs` (nuevo; destino `gates.rs`) | `ad16f78` | 6 tests (crate aislado) + mutation check | copia + atribucion (MIT) |

| 2026-12-04 | ugubroz/openchef | `crates/openchef-core/src/approval.rs` (`ApprovalKind`, `ApprovalStatus`, `Approval`, `Decision`, `APPROVAL_TIMEOUT`) | `crates/gates/src/aprobacion_estado.rs` (nuevo; destino `gates.rs`) | `ce483c8` | 7 tests (crate aislado) | copia + atribucion (Apache-2.0) |
| 2026-12-04 | ximatai/codexone | `rust/execution/src/admission.rs` (`Key`, `KeyPolicy`, `KeyLimits`, `checked_key`) + `rust/execution/src/model.rs` (`valid_id`, `check_time`) | `rust-core/src/admision_clave.rs` (nuevo; destino `api_key.rs`) | `ce483c8` | 5 tests (crate aislado) | copia + atribucion (MIT) |

| 2026-12-04 | treeleaves30760/all-code | `src/bridge/failover.rs` (`is_quota_refusal`, `retry_hint`, `FallbackPlan`) | `rust-core/src/failover_cuota.rs` (nuevo; destino `llm_gateway.rs`) | `8784311` | 4 tests (crate aislado) + mutation check | copia + atribucion (MIT) |
| 2026-12-04 | yyjeqhc/webcodex | `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`GrantRequest`, `AuthorizationSnapshot`, `observe`, `read_user_token`) | `rust-core/src/concesion_mcp.rs` (nuevo; destino `mcp_server.rs`) | `8784311` | 5 tests (crate aislado) + mutation check | copia + atribucion (Apache-2.0) |
| 2026-12-04 | getployz/ployz | `core/crates/ployz-agent-tools/src/docs/split.rs` (`Section`, `split`, `front`, `slug`, `plain`, `resolve_links`) | `rust-core/src/secciones_doc.rs` (nuevo; destino `skills.rs`) | `8784311` | 6 tests (crate aislado) + mutation check | copia + atribucion (Apache-2.0) |
| 2026-12-04 | Joey-Kot/Codex-Pass | `src/proxy/audit.rs` (`Audit`, `terminal_outcome`, `observe_usage`, `accumulate_usage`) | `rust-core/src/telemetria_cierre.rs` (nuevo; destino `telemetria.rs`) | `9db0aa41` (etiqueta `tanda6-ola4`) | 4 tests (crate aislado) + mutation check | copia + atribucion (MIT) |
| 2026-12-04 | avensolutions/ai-allowance | `src/state.rs` (`QuotaWindow`, `remaining_percent`, `Pace`, `STALE_AFTER_SECS`) | `rust-core/src/ventana_cuota.rs` (nuevo; destino `telemetria.rs`) | `9db0aa41` (etiqueta `tanda6-ola4`) | 8 tests (crate aislado) + mutation check | copia + atribucion (MIT) |
| 2026-12-04 | jeremychone/rust-genai | `src/adapter/adapter_kind.rs` (`AdapterKind`, `adapter_kind_str_maps`, `from_model`, `from_model_namespace`) | `rust-core/src/kind_proveedor.rs` (nuevo; destino `provider_catalog.rs`) | `9db0aa41` (etiqueta `tanda6-ola4`) | 6 tests (crate aislado) + mutation check | copia + atribucion (MIT OR Apache-2.0; se aplica la MIT) |

## Que se trasplanto en el puerto `9db0aa41` (tanda 6, ola 4)

Los tres destinos que quedaban sin dueño en el mapa corregido: `telemetria.rs` (9 líneas de puerto en el corpus) y `provider_catalog.rs` (6 líneas).

- **`rust-core/src/telemetria_cierre.rs`** (de `Joey-Kot/Codex-Pass`, MIT): el final de una petición tiene TRES veredictos (éxito, cancelado, fallo) y el fallo tiene su MOTIVO, que no es el mismo: lo canceló el upstream, lo canceló el cliente, la respuesta no era un objeto, o llegó un evento terminal que no es el de completitud. Un uso que NO viene no es un uso de cero: se distinguen ausente, nulo, inválido y con valor. Observar SUSTITUYE el uso anterior y acumular lo SUMA (un evento convertido puede producir varios trozos y el uso del upstream hay que conservarlo). Destino: `rust-core/src/telemetria.rs`.
  *Adaptación*: sin axum, sin sqlite y sin chrono (aquí solo el veredicto, el uso y el reloj); los nombres van en español.
- **`rust-core/src/ventana_cuota.rs`** (de `avensolutions/ai-allowance`, MIT): nunca se inventa un porcentaje sin denominador válido (un dato que no llega NO es un 0 %); el ritmo se proyecta al reinicio (semáforo) ignorando la muestra minuscule del principio de la ventana; lo viejo se marca viejo, pero un fallo de refresco de un dato RECIENTE es un fallo, no "dato viejo"; un fallo de un proveedor no borra los datos de otro y un problema de sesión o de configuración SÍ invalida los datos de ESA cuenta (son de otra cuenta). Destino: `rust-core/src/telemetria.rs`.
  *Adaptación*: `chrono::DateTime<Utc>` -> epoch en segundos (`i64`); la app de bandeja del upstream se queda fuera; el proveedor se identifica por su clave (`&str`), no por un enum propio.
- **`rust-core/src/kind_proveedor.rs`** (de `jeremychone/rust-genai`, MIT OR Apache-2.0; se aplica la MIT): el enum es la fuente ÚNICA del catálogo (el texto, la clave y la vuelta salen de la misma tabla, así que no pueden desincronizarse); el namespace MANDA sobre el nombre del modelo (`anthropic::gpt-4o-mini` es Anthropic); lo que no se reconoce cae en el proveedor local (el único que siempre puede responder) y los endpoints propios se numeran (`genai_1`, `genai_2`…). Destino: `rust-core/src/provider_catalog.rs`.
  *Adaptación*: sin `derive_more` ni macro de enum (el mapa es una tabla `const` escrita a mano); `ModelName::split_as_namespace_and_name` -> un `split_once` propio.

**Validación**: crate AISLADO con `flock /tmp/cargo.lock cargo test --offline --lib`: **64/64 en verde** (46 de las olas 1-3 + 18 de esta). `rustfmt --edition 2021 --check` limpio. **El crate real `rust-core` NO se ha compilado en este nodo** (2 CPU / 3 GB sin swap => OOM): lo tiene que compilar el root.

### PRUEBA DE MUTACION (ola 4)

| modulo | mutacion | tests que caen |
|---|---|---|
| `ventana_cuota` | la muestra minuscule del principio de la ventana pasa a ser alarma | 1 |
| `ventana_cuota` | un problema de sesión no invalida la cuenta | 1 |
| `kind_proveedor` | el namespace deja de mandar sobre el nombre del modelo | 1 |
| `kind_proveedor` | los endpoints propios (`genai_n`) no se reconocen | 1 |
| `telemetria_cierre` | un uso nulo se convierte en un uso de cero | 1 |

**5/5 mutaciones detectadas**: cada una hace caer su test concreto. Las cinco COMPILABEN (mutación que rompe la compilación daría un falso OK de 0 caídos).

**Nombres de módulo**: `telemetria_cierre`, `ventana_cuota`, `kind_proveedor`. No chocan con los anunciados por la flota.


## Que se trasplanto en el puerto 65539fe

- Origen: `crates/agent-core/src/plan/judge.rs` (149 lineas, MIT) -> `rust-core/src/juzgo_pasos.rs` (391 lineas con tests).
- Se conserva: los tres veredictos (`Confirmado` / `Declarado` / `Discrepancia`), la seleccion de pasos a juzgar (nuevo, no terminado antes, sin veredicto, discrepancia previa o contenido cambiado) y la comparacion de comando rechazado **por palabras completas** (`git push` rechaza `git push --force` pero no `git pushx`).
- Se adapta: el upstream ata su logica a los tipos `Plan`/`Step`/`ItemId`/`Check` de su repo; aqui se define el trait `Paso` (`id`, `estado`, `huella`, `chequeo`) para que lo alimente cualquier plan de MegaDaemon (delegacion, tareas, skills). Los nombres y los comentarios van en castellano, como el resto de `rust-core/src/`.
- Se anade lo que MegaDaemon necesita y el upstream no tenia: `ejecucion_chequeo` decide que se hace con la comprobacion (en linea / rechazada / desactivada / ejecutar con limite), que es exactamente lo que el motor de delegacion (`delegate.rs`) necesita para no inflar la EWMA de calidad con pasos nunca comprobados.
- Validacion: `rustfmt --edition 2021 --check` limpio y 15/15 tests en verde en crate aislado (`/workspace/.iso-juzgo`, `flock /workspace/.cargo.lock`, `cargo test --offline --lib`). **El crate real `rust-core` no se ha compilado aqui**: el nodo tiene 2 CPU y 3 GB sin swap y compilarlo tumba el nodo por OOM; lo tiene que compilar el root.

## Que se trasplanto en el puerto `ad16f78` (tanda 6, ola 1)

Cuatro piezas, cuatro modulos NUEVOS (los destinos son compartidos: `quota_guard.rs`,
`agent_mejora.rs`, `gates.rs`; no se edita ninguno a lo bruto). Solo mi linea de
`lib.rs` entra en el commit (parche sobre `git show HEAD:rust-core/src/lib.rs`).

- **`rust-core/src/quota_pool.rs`** (de `ugurboz/openchef`, Apache-2.0): la salud de un
  pool se CALCULA de sus ventanas (verde < 60 %, amarillo < 85 %, rojo < 99 %, agotado
  >= 99 %); un dato VIEJO (> 15 min) degrada la salud un nivel y nunca mas alla de
  rojo; sin ventanas el estado es `desconocido` (no se inventa que esta bien). Ademas
  el informe de cuotas por pool y el estado de cada sonda (por que no puede correr).
  *Adaptacion*: epoch en segundos en vez de `time::OffsetDateTime` (el daemon no depende
  de `time`); los tipos `State`/`Health` del crate propio del upstream son tipos nuevos
  y autocontenidos (el modulo no depende de ningun otro modulo del daemon).
- **`rust-core/src/agent_debate.rs`** (de `ugurboz/openchef`, Apache-2.0): la tabla de
  profundidad de debate por importancia (baja 0/0/0, normal 1 ronda de revision, alta
  1 critico + 2 rondas + auditoria, critica 2 criticos + 3 rondas + auditoria), el techo
  (3 criticos, 5 rondas), la validacion (criticos y rondas van juntos) y el presupuesto
  por tarea (2 x pasos + 4). Con poca cuota la profundidad BAJA un nivel.
  *Adaptacion*: `Importance` pasa a `Importancia` propia; los problemas se devuelven
  como lista (ni `unwrap` ni `panic`).
- **`rust-core/src/quota_saldos.rs`** (de `mizaawa/ZakoProxyCLI`, MIT): un candado POR
  PROVEEDOR para las credenciales de un solo uso (no un candado global: los
  proveedores que no se estorban no se serializan), que se olvida solo si nadie lo
  tiene (`Weak`), y el reloj del refresco: una pasada inmediata y luego una cada 5
  minutos, con los ticks PERDIDOS saltados (sin rafaga de recuperacion).
  *Adaptacion*: `tokio::sync::Mutex` -> `std::sync::Mutex` con API de cierre
  (`con_candado`): el candado nunca sale del daemon cogido; el intervalo de tokio con
  `MissedTickBehavior::Skip` -> `RelojRefresco`, que hace el mismo calculo con
  aritmetica.
- **`crates/gates/src/aprobaciones.rs`** (de `WiggidyW/diverge-grok-bot-unofficial`, MIT):
  las cuatro reglas de la aprobacion, que son el valor del upstream: (1) se pide una
  vez y no se repite; (2) si el estado deja de ser `pending`, la peticion se retira;
  (3) si alguien respondio se repite a los 3 s, y si se perdio a los 30 s; (4) al soltar
  el conjunto se retiran todas las peticiones de pie.
  *Adaptacion*: el upstream es async (tokio + `Notify`) y `crates/gates` es SIN
  DEPENDENCIAS: aqui se decide QUE ACCION toca y la hace el llamante; las cuatro reglas
  son las mismas.

**Prueba de que los tests detectan la regresion** (lo que pide el metodo): con el codigo
mutado (se ignora que el dato sea viejo; se pide una aprobacion ya pedida) CAEN 2
tests (`un_dato_viejo_degrada_un_nivel_y_nunca_mas_alla_de_rojo` y
`se_pide_una_vez_y_no_se_repite`). Con el codigo correcto, 19/19.

**Validacion**: crate AISLADO (`#[path]` al fichero real) con
`flock /tmp/cargo.lock cargo test --offline --lib`: 19/19 en verde;
`rustfmt --edition 2021 --check` limpio. **El crate real `rust-core` NO se ha compilado
en este nodo** (2 CPU / 3 GB sin swap => OOM): lo tiene que compilar el root.

**Nombres de modulo**: `quota_pool`, `quota_saldos`, `agent_debate`, `aprobaciones`.
No chocan con los anunciados por la flota (`shell_policy`, `path_jail`, `authorization_grants`,
`dialecto_proveedor`, `sesiones_aparcadas`, `borrado_transaccional`, `regimen_cuenta`,
`cuota_reintento`, `citas_digest`, `lectura_guardada`).


## Que se trasplanto en el puerto `ce483c8` (tanda 6, ola 2)

- **`rust-core/src/admision_clave.rs`** (de `ximatai/codexone`, MIT): la clave se
  COMPRUEBA antes de valer y se distinguen TRES fallos que no son lo mismo:
  registro corrupto (`AlmacenNoDisponible`: id/principal con forma, revision en
  1..=1.000.000, instantes validos y limites en 1..=1.000.000.000.000), clave
  deshabilitada o archivada (`NoAutorizada`) y clave caducada (`Caducada`). La
  politica se traduce al ambito concedido (modelos, vision, generacion de
  imagenes, imagenes por modelo, esfuerzos de razonamiento). Destino:
  `rust-core/src/api_key.rs` (hueco que la tanda 3 dejo libre).
  *Adaptacion*: SQLite fuera (el almacen es del llamante); `ExecutionError` ->
  `ErrorClave` con tres casos; `Nullable<T>` se conserva como `Anulable<T>`.
- **`crates/gates/src/aprobacion_estado.rs`** (de `ugurboz/openchef`, Apache-2.0):
  el estado de una peticion de permiso: que se pide (comando, cambio de fichero,
  herramienta, cambio de modo o PREGUNTA), como queda y quien lo zanja. Se
  distinguen las PERMISIONES (permitida/denegada/aplazada/rechazada) de las
  PREGUNTAS (respondida) y mezclar ambos se rechaza; `pendiente` no es una
  decision; una peticion caduca a los 15 minutos. Destino:
  `rust-core/src/gates.rs`.
  *Adaptacion*: epoch en segundos en vez de `time::OffsetDateTime`; el macro
  `string_enum!` del upstream se reimplementa con `as_str` / `from_str`.

**Validacion**: crate AISLADO con `flock /tmp/cargo.lock cargo test --offline --lib`:
31/31 en verde (19 de la ola 1 + 12 de esta). `rustfmt --edition 2021 --check`
limpio. **El crate real `rust-core` NO se ha compilado en este nodo** (2 CPU /
3 GB sin swap => OOM): lo tiene que compilar el root.

**Nombres de modulo**: `admision_clave` (destino `api_key.rs`) y
`aprobacion_estado` (en `crates/gates/`). No chocan con los anunciados por la
flota.


## Nota de trazabilidad de la tanda 6 (2026-12-04)

El HISTORIAL COMPARTIDO se reescribio durante la campana: al crear un commit con
indice temporal (`GIT_INDEX_FILE` + `read-tree` + `commit-tree` + `update-ref`), si otro
agente hace lo mismo a la vez, la rama puede quedar con commits que llevan el CONTENIDO
(los ficheros estan en el arbol) pero SIN el commit que los introdujo en la historia.
A la tanda 6 le paso: sus commits `ad16f78` (ola 1), `ce483c8` (ola 2) y `9308411`
(registro + tarball) dejaron de estar en la rama local aunque sus ficheros ESTAN en el
arbol de HEAD.

Por eso sus commits estan **anclados con etiquetas**, que no se mueven:

| etiqueta | commit | que contiene |
|---|---|---|
| `tanda6-ola1` | `ad16f78` | los 4 modulos de la ola 1 + los 42 dosieres + el manifiesto |
| `tanda6-ola2` | `ce483c8` | los 2 modulos de la ola 2 + el aviso de licencias |
| `tanda6-registro` | `9308411` | las filas del registro + el tarball de los 42 .md |

Comprobacion: `git show tanda6-ola1 --stat` y `git log --all --oneline -- rust-core/src/quota_pool.rs`.
La fila de cada puerto sigue citando su SHA; si un dia aparece huerfano, la etiqueta
lo conserva.


## Que se trasplanto en el puerto `8784311` (tanda 6, ola 3)

Los tres destinos que quedaban libres, anunciados por la flota:

- **`rust-core/src/failover_cuota.rs`** (de `treeleaves30760/all-code`, MIT):
  SOLO un rechazo de CUOTA muda la sesion a otro proveedor. Un 400/401/403 es
  del usuario (una peticion o una clave mala: mudarla solo esconderia el error
  detras de un proveedor que funciona) y un 5xx es un fallo pasajero (mudar la
  sesion cobraria a otra cuenta algo que se resuelve en un minuto). La espera la
  dice el proveedor (reset del cuerpo, `retry-after`, cabeceras de ventana) y
  se acota a 5 s .. 1 h, para no preguntar cada vez a un plan que se reinicia
  en seis dias. Destino: `rust-core/src/llm_gateway.rs`.
- **`rust-core/src/concesion_mcp.rs`** (de `yyjeqhc/webcodex`, Apache-2.0):
  la peticion de concesion no admite campos de mas (`deny_unknown_fields`: si
  el formato acepta campos-sobra, un cliente puede colar permisos que el
  servidor no pidio), la respuesta esta acotada a 4 KB (con `content-length` y
  contando los trozos), el token sale del fichero del usuario con tope duro
  (16 KB) y se suelta al usarlo, y el servidor tiene que ser local
  (`127.0.0.1` o `[::1]`, con puerto, sin credenciales en la URL, sin ruta, sin
  consulta, sin fragmento y sin redirecciones). Destino:
  `rust-core/src/mcp_server.rs`.
- **`rust-core/src/secciones_doc.rs`** (de `getployz/ployz` `core/`,
  Apache-2.0): un documento de skill se trocea en sus `##` y `###` y cada
  seccion lleva su encabezado y su ANCLA de GitHub (un titulo repetido no pisa
  al anterior: `faq`, `faq-1`); los bloques de codigo no se trocean; las filas
  de separacion de tabla no se copian; el texto plano es el que VE un lector
  (el enlace se queda con su texto, las imagenes se van, los asteriscos se
  van); y los enlaces relativos se reescriben desde la raiz de la
  documentacion. Destino: `rust-core/src/skills.rs`.

**Validacion**: crate AISLADO con `flock /tmp/cargo.lock cargo test --offline
--lib`: **46/46 en verde** (31 de las olas 1-2 + 15 de esta).
**MUTATION**: 3 mutaciones (el rechazo de cuota deja de ser cuota; se acepta
cualquier URL; las filas de tabla se copian) hacen caer **6 tests**.
`rustfmt --edition 2021 --check` limpio. **El crate real `rust-core` NO se ha
compilado en este nodo** (2 CPU / 3 GB sin swap => OOM): lo tiene que compilar
el root.


## Reglas para anadir una fila

- Rutas exactas: `git add <fichero>` y `git commit -- <rutas exactas>`. Nada de `git add -A`.
- Modulo nuevo => el `pub mod` y el fichero van en el **mismo commit**, o el crate no compila para nadie.
- Si `lib.rs` lo estan editando otros agentes, stages **solo tu linea** sobre la version de HEAD (`git show HEAD:rust-core/src/lib.rs` + parche + `git hash-object` + `git update-index --cacheinfo`) y comprueba `git diff --cached --name-only` antes de commitear.
- Si el modulo destino es compartido, mete la pieza en un **modulo nuevo propio** y conectalo desde el compartido: no edites a lo bruto el fichero de otro.
- Test obligatorio: uno que falle antes del puerto y pase despues.

## Que se trasplanto en los puertos ed5cc41 (tanda 3)

Siete puertos de la tanda 3 que ya son codigo dentro de MegaDaemon. Criterio: el fichero upstream se lee, el simbolo se verifica en el, y la pieza se escribe como modulo NUEVO propio (no se edita ningun modulo compartido), con sus tests.
- **Origen**: 7 ficheros upstream, descargados y leidos; el simbolo citado se compruebo en el fichero ANTES de escribir una linea.
- **Destino**: 7 modulos NUEVOS en `rust-core/src/`; los modulos compartidos (`llm_gateway.rs`, `subagentes.rs`, `quota_guard.rs`, `delegate.rs`, `agent_mejora.rs`, `hooks_bridge.rs`) NO se tocan: el `pub mod` va en `lib.rs` en el mismo commit `ed5cc41`.
- **Adaptacion**: nombres y doc comments en castellano, sin panics, con `#[cfg(test)]` y tests propios; `rustfmt --edition 2021 --check` limpio y `cargo clippy` sin avisos.
- **Validacion**: **52/52 tests en verde** en crate aislado (`/workspace/t3_scratch/aisla`, `flock /tmp/cargo.lock`, `cargo test --offline --lib`). El crate real `rust-core` NO se ha compilado en el nodo (2 CPU / 3 GB sin swap: compilarlo tumba el nodo por OOM); lo tiene que compilar el root.

| repo upstream | fichero upstream (simbolo) | modulo nuevo | destino | tests |
|---|---|---|---|---|
| 2026-12-04 | roviix/nexus | `crates/nexus-gateway/src/provider/wire.rs` (dialect_of`, `is_passthrough`, `sanitize_anthropic_thinking_blocks) | `rust-core/src/dialecto_proveedor.rs` (nuevo; destino `llm_gateway.rs`) | `ed5cc41` | 8 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | roviix/nexus | `crates/nexus-accounts/src/usage.rs` (AccountUsage`, `PlanRegime`, `plan_regime`, `includes_third_party_models) | `rust-core/src/regimen_cuenta.rs` (nuevo; destino `quota_guard.rs`) | `ed5cc41` | 7 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | vstaln/gray-codex-sub | `src/session.rs` (Claim`, `take`, `give_back`, `ParkedCall`) | `rust-core/src/sesiones_aparcadas.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | agent-of-empires/agent-of-empires | `src/session/deletion.rs` (PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) | `rust-core/src/borrado_transaccional.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | dhkts1/tcr | `src/proxy/mod.rs` (is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `classify_transient_429`) | `rust-core/src/cuota_reintento.rs` (nuevo; destino `delegate.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | nosliwhtes/ozark-wayfinder-mcp | `src/tools.rs` (open_passage`, `digest_of`, `references`) | `rust-core/src/citas_digest.rs` (nuevo; destino `agent_mejora.rs`) | `ed5cc41` | 8 tests (crate aislado) | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | Rubilax84/codeglance | `src/hook/read_guard.rs` (ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) | `rust-core/src/lectura_guardada.rs` (nuevo; destino `hooks_bridge.rs`) | `ed5cc41` | 11 tests (crate aislado) | copia + atribucion |

## Que se trasplanto en los puertos 10fa21e (tanda 3, los dos modulos mas demandados)

- `autorizacion_frame.rs` (destino `tool_policy.rs`): el agente solo puede tocar un frame que el motor ha ARMADO y que pertenece a la sesion de la llamada; sin armar se rechaza (fallo cerrado), un frame de extension tiene su propio motivo y una sesion no verificada por el motor no se acepta.
- `incertidumbre.rs` (destino `crates/gates/src/medir.rs`): el gate da el INTERVALO, no un numero seco. Bootstrap por clusters (se re-muestrea la tarea, no la fila), cuantiles 2,5 % y 97,5 %, y la diferencia entre dos grupos usa las MISMAS tareas re-muestreadas para que el intervalo no se infle. Generador SplitMix64 con semilla explicita: el mismo corpus da el mismo intervalo.
- Validacion: 67/67 tests en verde en crate aislado (`/workspace/t3_scratch/aisla`), `rustfmt --edition 2021 --check` limpio y `cargo clippy` sin avisos. **El crate real `rust-core` no se ha compilado en el nodo** (2 CPU / 3 GB sin swap: lo tiene que compilar el root).
- `lib.rs`: el `pub mod` se ha stageado SOLO sobre `git show HEAD:...` + parche, para no pisar las lineas de los demas agentes.

| repo upstream | fichero upstream (simbolo) | modulo nuevo | destino | tests |
|---|---|---|---|---|
| 2026-12-04 | anomalyco/opencode-rune | `apps/browser-engine/src/frame_authority.rs` (`ArmState`, `Frame`, `WebTarget`, `Access`, `check_frame`, `verify_typed_call`) | `rust-core/src/autorizacion_frame.rs` (nuevo; destino `tool_policy.rs`) | `10fa21e` | 9 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | ranjanj1/ai-bugs-by-language | `analysis/results.py` (`share`, `_agg`, `_q`, `ci`, `diff_ci`) | `crates/gates/src/incertidumbre.rs` (nuevo; destino `crates/gates/src/medir.rs`) | `10fa21e` | 7 tests (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | rdmontgomery/eigenform | `crates/daemon/src/plan_gate.rs` (`PlanGate`, `decide`, `DEFAULT_HOLD`, `plan_text`, `response_body`) | `crates/gates/src/plan_gate.rs` (nuevo; destino `gates.rs`) | `dcb51655` (etiqueta `tanda2-plan-gate`) | 14 tests en verde (crate aislado) + mutation check | copia + atribucion |
| 2026-12-04 | Eden-Sun/agents-manager | `crates/am-base/src/hook_inbox.rs` (`dedupe_key`, `Accepted.accept`, `Pending.pending`) | `rust-core/src/buzon_hooks.rs` (nuevo; destino `hooks_bridge.rs`) | `55264aae` (etiqueta `tanda2-buzon-hooks`) | 12 tests en verde (crate aislado) | copia + atribucion |
| 2026-12-04 | CeraCharlesCC/chatgpt-exec-mcp | `src/session.rs` (`Session, SessionLease, TerminalDelivery`) | `rust-core/src/lease_tarea.rs` (nuevo; destino `task_scheduler.rs`) | `1903c25` | 4 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | Jacksunwei/agy-companion | `crates/companion-core/src/redaction.rs` (`RedactedConfig, mask_api_key, api_key_hint`) | `rust-core/src/clave_enmascarada.rs` (nuevo; destino `api_key.rs`) | `1903c25` | 5 tests (crate aislado) + mutacion | copia + atribucion (Apache-2.0) |
| 2026-12-04 | reseller-rs/reseller | `src/db.rs` (`close_interrupted_requests, balance`) | `rust-core/src/cierre_interrumpido.rs` (nuevo; destino `task_scheduler.rs`) | `1903c25` | 3 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | romaine-life/codexguidance | `rust/src/compare.rs` (`hex, set_readonly, run_case`) | `rust-core/src/comparacion_diferencial.rs` (nuevo; destino `rust-core/src/gates.rs`) | `1903c25` | 6 tests (crate aislado) + mutacion | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | kennykankush/constant | `src/ask.rs` (DivergenceReport) | `rust-core/src/divergencia.rs` (nuevo; destino delegate.rs) | e7a6e81 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | rainyflash/agent-room | `apps/control-plane/src/features/room_moderation_grants.rs` (GrantBody) | `rust-core/src/permiso_agente.rs` (nuevo; destino delegate.rs) | e7a6e81 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | matthewjameswatkins1978-cyber/lantern-keeper | `crates/lighting-core/src/authority.rs` (AuthorityScope) | `rust-core/src/memoria_no_autoridad.rs` (nuevo; destino gates.rs) | e7a6e81 | 4 tests | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | tacogips/ai-usage-gauge | `crates/ai-usage-core/src/aggregation/blocks.rs` (replay_blocks_from_state) | `rust-core/src/cuota_bloques.rs` (nuevo; destino quota_guard.rs) | e7a6e81 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | BarryAllen53/barry-harness | `crates/bh-anthropic/src/cache_plan.rs` (plan_cache) | `rust-core/src/cache_prompt.rs` (nuevo; destino compaction_epoch.rs) | e7a6e81 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | varun29ankuS/shodhRAG | `crates/shodh-rag/src/harness/grounding/verify.rs` (EntailmentScorer) | `rust-core/src/verifica_citas.rs` (nuevo; destino gates.rs) | e7a6e81 | 5 tests | reimplementacion de la parte mecanica (Apache-2.0) |
| 2026-12-04 | goldrusher9009-sketch/PickAxe | `crates/evidence/src/canonical.rs` (canonical_json, sha256_hex) | `rust-core/src/evidencia_canonica.rs` (nuevo; destino board.rs) | 3fa36e2 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | shuhei0866/koe | `src/dictionary.rs` (Dictionary::load, apply_terms, format_for_prompt) | `rust-core/src/diccionario_limitado.rs` (nuevo; destino contexto.rs) | 3fa36e2 | 5 tests | copia + atribucion (MIT) |
| 2026-12-04 | agentmemoir/clio | `crates/clio-admission/src/decision.rs` (Candidate, EXACT_DUPLICATE_REASON, FactorBreakdown) | `rust-core/src/admision_memoria.rs` (nuevo; destino agent_core.rs) | 3fa36e2 | 6 tests | copia + atribucion (Apache-2.0) |
| 2026-12-04 | BarryAllen53/barry-harness | `crates/bh-auth/src/fingerprint.rs` (FingerprintSalt, load_or_create, account_fingerprint) | `rust-core/src/huella_credencial.rs` (nuevo; destino api_key.rs) | 3fa36e2 | 6 tests | copia + atribucion (MIT) |
| 2026-12-04 | Eden-Sun/agents-manager | `crates/am-base/src/db/schema_guard.rs` (`check_drift_with`, `constraint_defs`, `normalize_sql`, `fingerprint`, `check_pinned`) | `rust-core/src/deriva_schema.rs` (nuevo; destino `store_manager.rs`) | `6d67aeb2` (etiqueta `tanda2-deriva-schema`) | 16 tests en verde (crate aislado) | copia + atribucion |
| 2026-12-04 | rdmontgomery/eigenform | `crates/surgery/src/lib.rs` (`rewrite_session_id`, `rewrite_session_fields`, `RewriteError::StrayOccurrence`) | `rust-core/src/cirugia_sesion.rs` (nuevo; destino `agent_mejora.rs`) | `6e91be81` (etiqueta `tanda2-cirugia-sesion`) | 8 tests en verde (crate aislado) | copia + atribucion |
| 2026-12-04 | Jacksunwei/agy-companion | `crates/companion-core/src/update_policy.rs` (`Clock, SystemClock, FakeClock`) | `rust-core/src/reloj_inyectable.rs` (nuevo; destino `self_update.rs`) | `a7e3efe` | 7 tests (crate aislado) + mutacion | copia + atribucion (Apache-2.0) |
| 2026-12-04 | codewhale-hq/Codewhale | `crates/engine/src/turn_route_plan.rs` (`plan_turn_route, PlannedTurnRoute, TurnRoutingSource`) | `rust-core/src/origen_ruta.rs` (nuevo; destino `agent_core.rs`) | `a7e3efe` | 4 tests (crate aislado) + mutacion | copia + atribucion (MIT) |
| 2026-12-04 | youssefvdel/bionichat | `crates/bionichat-core/src/registry.rs` (`Registry, ServerSpec, parse_anthropic`) | `rust-core/src/registro_mcp.rs` (nuevo; destino `mcp_ext.rs`) | `a7e3efe` | 6 tests (crate aislado) + mutacion | reimplementacion (AGPL-3.0: el conjunto enlazado no puede quedar copyleft) |
| 2026-12-04 | wattetheria/wattetheria | `crates/control-plane/src/routes/board_target.rs` (`resolve_board_target, BoardTarget, with_notice`) | `rust-core/src/destinatario_tablero.rs` (nuevo; destino `board.rs`) | `69a60b19` (etiqueta `tanda4-destinatario-tablero`) | 15 tests en verde (crate aislado) + 4 mutaciones | copia + atribucion (doble licencia AGPL-3.0 + Apache-2.0: se toma la opcion Apache) |

## PRUEBA DE MUTACION de los puertos de la tanda 3 (10fa21e + ed5cc41)

Un test que no cae cuando el codigo se rompe es decorativo. Se ha medido: se muta el codigo de cada modulo y se ve que test cae.

| modulo | mutacion | tests que caen |
|---|---|---|
| `dialecto_proveedor` | el passthrough deja de mirar `messages`/`input` | 1 |
| `sesiones_aparcadas` | deja de comprobar la cuenta de la sesion | 1 |
| `borrado_transaccional` | deja de comprobar la generacion de la reserva | 1 |
| `regimen_cuenta` | deja de reconocer los planes `x_` | 1 |
| `cuota_reintento` | el 429 se trata siempre como de peticion | 1 |
| `citas_digest` | la revision esperada se acepta siempre | 2 |
| `lectura_guardada` | cualquier fichero cuenta como largo | 1 |
| `autorizacion_frame` | se acepta actuar sin armar | 2 |
| `incertidumbre` | se re-muestrea la fila en vez de la tarea | 5 |

**9/9 modulos: la mutacion hace caer al menos un test.** Reparto: 15 tests caidos en total.

## Que se trasplanto en los puertos de la tanda 5 (182d837 + 1903c25)

Ocho modulos nuevos del daemon, todos con su test y con el `pub mod` en el mismo commit. Destinos: `task_scheduler.rs` (dos piezas), `delegate.rs` (dos), `agent_mejora.rs`, `api_key.rs` y `rust-core/src/gates.rs`.

| modulo | que hace | tests |
|---|---|---|
| `huecos_agente` | la ronda de huecos: propuestas tolerantes, con tope y con el presupuesto repartido | 5 |
| `lotes_credito` | el credito se gasta en lotes, primero el que caduca; lo que no alcanza es deuda | 7 |
| `esquema_durable` | contrato del esquema durable: ABI, campos y de donde se restaura cada uno | 6 |
| `techo_salida` | el techo de salida lleva su procedencia; la ausencia de un dato no es permiso | 6 |
| `lease_tarea` | un lease por operacion en vuelo: mientras existe, la tarea no es reciclable | 4 |
| `clave_enmascarada` | la clave nunca se ensena: 4+4, o **** | 5 |
| `cierre_interrumpido` | lo que quedo en vuelo se cierra con error y NO se cobra; el saldo puede ser negativo | 3 |
| `comparacion_diferencial` | comparacion caso a caso: cada diferencia con su ruta, y un caso ausente tambien cuenta | 6 |

### PRUEBA DE MUTACION (el test no es decorativo)

| modulo | mutacion | tests caidos |
|---|---|---|
| `lease_tarea` | el lease no libera la operacion | 2 |
| `clave_enmascarada` | el tope de la pista baja a 4 caracteres | 1 |
| `cierre_interrumpido` | lo interrumpido se cobra | 1 |
| `comparacion_diferencial` | un caso que solo corre en un lado deja de notarse | 1 |
| `huecos_agente` | sin tope de propuestas | 1 |
| `lotes_credito` | el orden de lotes se invierte | 1 |
| `esquema_durable` | el lease se restaura en vez de recalcularse | 1 |
| `techo_salida` | la ausencia en el catalogo se trata como permiso | 2 |

**8/8 modulos: la mutacion hace caer al menos un test.** Con el codigo correcto, 42/42 en verde en el crate aislado (los 8 modulos).

### Ola 3 (a7e3efe)

| modulo | que hace | tests |
|---|---|---|
| `reloj_inyectable` | el reloj de muro y el monotono no son lo mismo: el reloj es inyectable y un plazo en el futuro se reancla | 7 |
| `origen_ruta` | la ruta de un turno lleva su procedencia; el enrutado automatico nunca inspecciona el texto | 4 |
| `registro_mcp` | un namespace por servidor MCP, decision por herramienta explicita y el parser nombra la ruta del fallo | 6 |

| modulo | mutacion | tests caidos |
|---|---|---|
| `reloj_inyectable` | el reloj monotono tambien avanza con el proceso dormido | 1 |
| `origen_ruta` | sin senal del clasificador se usa la ruta fija | 2 |
| `registro_mcp` | la decision por defecto pasa a permitir | 1 |

**11/11 modulos: la mutacion hace caer al menos un test.** Con el codigo correcto, 59/59 en verde en el crate aislado (los 11 modulos).

