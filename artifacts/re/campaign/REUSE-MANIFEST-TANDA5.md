# Manifiesto de reutilizacion - tanda 5 (42 repos)

Veredicto de puerto por repositorio. **Puerto directo** = el fichero upstream se copia a `rust-core/src/` tal cual; la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).

Los repos **sin fichero LICENSE en el arbol** no tienen cesion de derechos: no hay permiso de copiar. Su puerto es reimplementacion (200-400 lineas por idea) y las rutas de la ultima columna son el mapa de que reproducir y donde, no ficheros a copiar.

| repo | licencia | puerto | ficheros upstream candidatos |
|---|---|---|---|
| [fsmiamoto/reagent](../dossiers/fsmiamoto__reagent.md) | ninguna (sin fichero LICENSE en el arbol) | 4 | `src/mcp/tools/createReview.ts`<br>`src/mcp/tools/getReview.ts`<br>`src/http/facade.ts`<br>`src/http/lock.ts` |
| [technosystems3000-bot/propfxhub-data](../dossiers/technosystems3000-bot__propfxhub-data.md) | ninguna (sin fichero LICENSE en el arbol) | 3 | `tasks.json`<br>`searcher.json`<br>`runs/20261203T204901-hyrotrader.json` |
| [eventpics/qr-code-api](../dossiers/eventpics__qr-code-api.md) | MIT | 3 | `server.json`<br>`examples/mcp.json`<br>`examples/curl.sh` |
| [Jacksunwei/agy-companion](../dossiers/Jacksunwei__agy-companion.md) | Apache-2.0 | 4 | `crates/companion-core/src/config.rs`<br>`crates/companion-core/src/update_policy.rs`<br>`crates/companion-core/src/redaction.rs`<br>`crates/companion-proxy/src/routes/tee.rs` |
| [dannyota/duolane](../dossiers/dannyota__duolane.md) | MIT | 4 | `src/session.rs`<br>`src/claude_accounts/store.rs`<br>`src/monitor/store.rs`<br>`scripts/check-tested-tree.py` |
| [yungSNAT/Alcuin](../dossiers/yungSNAT__Alcuin.md) | Apache-2.0 | 4 | `src/providers.rs`<br>`src/policy.rs`<br>`tests/session_service_parity.rs`<br>`src/mcp.rs` |
| [sbharga/rsc](../dossiers/sbharga__rsc.md) | MIT/Apache-2.0 (dual) | 4 | `src/research/agent.rs`<br>`src/research/gaps.rs`<br>`src/research/sources.rs`<br>`src/research/js.rs` |
| [hytztrk-ux/AI-PULSE](../dossiers/hytztrk-ux__AI-PULSE.md) | MIT | 4 | `src-tauri/src/providers/adapters_mvp.rs`<br>`src-tauri/src/security/credentials.rs`<br>`src-tauri/src/core/logging.rs`<br>`src-tauri/src/db/models.rs` |
| [vertopolkaLF/codex-minibar](../dossiers/vertopolkaLF__codex-minibar.md) | Apache-2.0 | 3 | `src/usage.rs`<br>`src/settings/store.rs`<br>`src/providers/openrouter.rs` |
| [Peter5235252/relay](../dossiers/Peter5235252__relay.md) | MIT | 4 | `crates/relay-engine/src/agent.rs`<br>`crates/relay-cli/src/approvals.rs`<br>`crates/relay-cli/src/settings_state.rs`<br>`crates/relay-ui/src/image_cache.rs` |
| [logicplanes/kaeso](../dossiers/logicplanes__kaeso.md) | MIT | 4 | `crates/kaeso-core/src/provider.rs`<br>`crates/kaeso-testkit/src/mock_provider.rs`<br>`crates/kaeso-server/src/platform/usage_cost.rs`<br>`fuzz/fuzz_targets/decode_openrouter_videos.rs` |
| [codewhale-hq/Codewhale](../dossiers/codewhale-hq__Codewhale.md) | MIT | 4 | `crates/engine/src/route_budget.rs`<br>`crates/engine/src/turn_route_plan.rs`<br>`crates/config/src/config_store.rs`<br>`crates/config/src/provider_config_keys.rs` |
| [SourceShift/rahyab](../dossiers/SourceShift__rahyab.md) | MIT/Apache-2.0 (dual) | 4 | `crates/extract-ts/src/routes.rs`<br>`crates/cli/src/gaps.rs`<br>`crates/plugin-api/tests/state_vector_round_trip.rs`<br>`crates/core/src/config.rs` |
| [ayushjainr/pikamux](../dossiers/ayushjainr__pikamux.md) | MIT | 4 | `src/assistant_investigation_provider.rs`<br>`src/usage.rs`<br>`src/claude_quota.rs`<br>`src/assistant_provider.rs` |
| [CeraCharlesCC/chatgpt-exec-mcp](../dossiers/CeraCharlesCC__chatgpt-exec-mcp.md) | Apache-2.0 | 4 | `src/output_projection.rs`<br>`src/output_store.rs`<br>`src/session.rs`<br>`src/agent_pool.rs` |
| [MarsLuay/chatgpt-queue-optimizer](../dossiers/MarsLuay__chatgpt-queue-optimizer.md) | MIT | 4 | `rust/queue_schema.rs`<br>`rust/background_controller.rs`<br>`rust/background_schedule.rs`<br>`rust/optimizer_core.rs` |
| [anyang1991/monitor_plus](../dossiers/anyang1991__monitor_plus.md) | MIT | 4 | `src-tauri/src/reset_observation.rs`<br>`src-tauri/src/tibo.rs`<br>`src-tauri/src/gpt.rs`<br>`src-tauri/src/servers.rs` |
| [youssefvdel/bionichat](../dossiers/youssefvdel__bionichat.md) | AGPL-3.0 | 4 | `crates/bionichat-core/src/policy.rs`<br>`crates/bionichat-core/src/hub.rs`<br>`crates/bionichat-core/src/registry.rs`<br>`crates/bionichat-core/src/mcp.rs` |
| [reseller-rs/reseller](../dossiers/reseller-rs__reseller.md) | MIT | 3 | `src/billing.rs`<br>`src/db.rs`<br>`src/config/providers.rs` |
| [etkecc/baibot](../dossiers/etkecc__baibot.md) | AGPL-3.0 | 4 | `src/strings/global_config.rs`<br>`src/strings/room_config.rs`<br>`src/entity/room_config_context.rs`<br>`src/agent/provider/entity/agent_provider.rs` |
| [soramikan/events-bridge](../dossiers/soramikan__events-bridge.md) | ninguna (sin fichero LICENSE en el arbol) | 3 | `src/collectors/github_state.rs`<br>`src/collectors/t3_state.rs`<br>`src/config.rs` |
| [WiggidyW/diverge-cc-unofficial](../dossiers/WiggidyW__diverge-cc-unofficial.md) | MIT | 4 | `src/install/store.rs`<br>`src/claim.rs`<br>`src/spawn/enqueue.rs`<br>`src/response/message/usage.rs` |
| [oxstack/ox](../dossiers/oxstack__ox.md) | ninguna (sin fichero LICENSE en el arbol) | 3 | `src/translate.rs`<br>`src/provider.rs`<br>`desktop/ox-mobile/src/session_usage.rs` |
| [JoseLuizjl/AgentRunner](../dossiers/JoseLuizjl__AgentRunner.md) | MIT | 4 | `crates/store/src/tasks.rs`<br>`apps/cli/src/commands/task.rs`<br>`apps/cli/src/commands/plan.rs`<br>`apps/cli/src/error.rs` |
| [romaine-life/codexguidance](../dossiers/romaine-life__codexguidance.md) | ninguna (sin fichero LICENSE en el arbol) | 4 | `rust/src/lib.rs`<br>`rust/src/osops.rs`<br>`rust/src/compare.rs`<br>`rust/src/tests.rs` |
| [dykamino-coder/gpui-kamin-ide](../dossiers/dykamino-coder__gpui-kamin-ide.md) | ninguna (sin fichero LICENSE en el arbol) | 4 | `crates/html-style/src/cache.rs`<br>`crates/engine-bench/src/usage.rs`<br>`crates/engine-bench/src/plan.rs`<br>`crates/shell/src/layout_store.rs` |
| [berlinguyinca/autospec](../dossiers/berlinguyinca__autospec.md) | MIT | 3 | `crates/autospec-core/src/stored_output.rs`<br>`crates/autospec-core/src/config_fidelity.rs`<br>`crates/autospec-core/tests/agent_role_policy.rs` |
| [mklab-se/pidge](../dossiers/mklab-se__pidge.md) | MIT | 3 | `crates/pidge-core/src/provider.rs`<br>`crates/pidge-mcp/src/config.rs`<br>`crates/pidge-gmail/src/provider.rs` |
| [star-whisper9/codex-status-light](../dossiers/star-whisper9__codex-status-light.md) | ninguna (sin fichero LICENSE en el arbol) | 4 | `src/state.rs`<br>`src/chatgpt/ipc.rs`<br>`src/device/halo96.rs`<br>`src/device/alice75.rs` |
| [xwfe/gld](../dossiers/xwfe__gld.md) | Apache-2.0 | 4 | `crates/runtime/src/redaction.rs`<br>`crates/protocol/src/config.rs`<br>`crates/agent/src/store.rs`<br>`crates/core/src/nodes/proxy.rs` |
| [majiayu000/ccstats](../dossiers/majiayu000__ccstats.md) | MIT | 4 | `src/mcp_cmd.rs`<br>`src/session_details.rs`<br>`src/pricing/provider.rs`<br>`src/output/quota.rs` |
| [skyline-e/Local-AI-Route](../dossiers/skyline-e__Local-AI-Route.md) | MIT | 3 | `src-tauri/src/core/proxy.rs`<br>`src-tauri/src/commands.rs` |
| [Iris86901/better-dot-net](../dossiers/Iris86901__better-dot-net.md) | ninguna (sin fichero LICENSE en el arbol) | 3 | `src/policy.rs`<br>`src/collaboration.rs`<br>`src/auth.rs` |
| [Hax-0x0F/leyline](../dossiers/Hax-0x0F__leyline.md) | GPL-3.0 | 4 | `core/crates/leyline-core/src/schema.rs`<br>`prototypes/05-kdbx/src/commit.rs`<br>`prototypes/05-kdbx/src/controls.rs`<br>`core/crates/leyline-vault/src/session.rs` |
| [DailyXplorer/Murmur](../dossiers/DailyXplorer__Murmur.md) | MIT | 3 | `src-tauri/src/meetings/diarize/config.rs`<br>`src-tauri/src/codex_stream/session.rs`<br>`src-tauri/tests/mcp_stdio.rs` |
| [oldmanlearncode/rust-practive](../dossiers/oldmanlearncode__rust-practive.md) | ninguna (sin fichero LICENSE en el arbol) | 3 | `week-02-10-26/solution/src/measurement.rs`<br>`week-13-11-26/solution/src/basics.rs`<br>`week-02-10-26/solution/src/thermostat.rs` |
| [geminik23/ai-agents](../dossiers/geminik23__ai-agents.md) | MIT/Apache-2.0 (dual) | 3 | `crates/ai-agents-disambiguation/src/config.rs`<br>`crates/ai-agents-observability/src/redaction.rs`<br>`crates/ai-agents-facts/src/config.rs` |
| [filip-cudny/promptheus](../dossiers/filip-cudny__promptheus.md) | MIT | 3 | `src-tauri/src/commands/settings_agent.rs`<br>`src-tauri/src/services/ai/provider.rs`<br>`src-tauri/src/services/ai_webview/provider_send.rs` |
| [xpeed-sh/extension-codex](../dossiers/xpeed-sh__extension-codex.md) | MIT | 3 | `src/session_tools.rs`<br>`src/main.rs`<br>`fixtures/mock_provider.rs` |
| [sstpnk/agent-limit-monitor](../dossiers/sstpnk__agent-limit-monitor.md) | MIT | 4 | `src/format.rs`<br>`src/config.rs`<br>`src/diagnose.rs`<br>`src/i18n.rs` |
| [dualface/ullage-cli](../dossiers/dualface__ullage-cli.md) | MIT | 3 | `crates/ullage-core/src/usage.rs`<br>`crates/ullage-client/src/usage_view.rs`<br>`crates/ullage-cli/src/config.rs` |
| [leotyndale/chat-memory-mcp](../dossiers/leotyndale__chat-memory-mcp.md) | MIT | 4 | `src/tokenize.rs`<br>`src/importers/mod.rs`<br>`src/importers/antigravity.rs`<br>`src/db.rs` |

## Recuento por licencia

| licencia | repos |
|---|---|
| MIT | 22 |
| ninguna (sin fichero LICENSE en el arbol) | 9 |
| Apache-2.0 | 5 |
| MIT/Apache-2.0 (dual) | 3 |
| AGPL-3.0 | 2 |
| GPL-3.0 | 1 |

Total: 42 repos, 152 lineas de puerto, 151 ficheros upstream candidatos unicos; todo verificado contra el arbol real de cada repo.

## Puertos aplicados (codigo en el daemon)

Once ideas de esta tanda ya estan **transplantadas al daemon** (commits 182d837, 1903c25 y a7e3efe). Cada una es un modulo NUEVO propio, porque los modulos destino del bloque de puerto son compartidos y no se editan a bruto; el `pub mod` va en el mismo commit, asi que el crate compila para todos. Validado en un crate AISLADO (no se compila rust-core en el nodo): 59 tests en verde; con el codigo mutado caen 13 tests (11/11 modulos con al menos un test que detecta la regresion).

| repo | upstream | modulo nuevo del daemon | destino | commit | tests |
|---|---|---|---|---|---|
| sbharga/rsc | `src/research/gaps.rs` | `rust-core/src/huecos_agente.rs` | `rust-core/src/agent_mejora.rs` | `182d837` | 5 |
| reseller-rs/reseller | `src/billing.rs` | `rust-core/src/lotes_credito.rs` | `rust-core/src/delegate.rs` | `182d837` | 7 |
| MarsLuay/chatgpt-queue-optimizer | `rust/queue_schema.rs` | `rust-core/src/esquema_durable.rs` | `rust-core/src/task_scheduler.rs` | `182d837` | 6 |
| codewhale-hq/Codewhale | `crates/engine/src/route_budget.rs` | `rust-core/src/techo_salida.rs` | `rust-core/src/delegate.rs` | `182d837` | 6 |
| CeraCharlesCC/chatgpt-exec-mcp | `src/session.rs` | `rust-core/src/lease_tarea.rs` | `rust-core/src/task_scheduler.rs` | `1903c25` | 4 |
| Jacksunwei/agy-companion | `crates/companion-core/src/redaction.rs` | `rust-core/src/clave_enmascarada.rs` | `rust-core/src/api_key.rs` | `1903c25` | 5 |
| reseller-rs/reseller | `src/db.rs` | `rust-core/src/cierre_interrumpido.rs` | `rust-core/src/task_scheduler.rs` | `1903c25` | 3 |
| romaine-life/codexguidance | `rust/src/compare.rs` | `rust-core/src/comparacion_diferencial.rs` | `rust-core/src/gates.rs` | `1903c25` | 6 |
| Jacksunwei/agy-companion | `crates/companion-core/src/update_policy.rs` | `rust-core/src/reloj_inyectable.rs` | `rust-core/src/self_update.rs` | `a7e3efe` | 7 |
| codewhale-hq/Codewhale | `crates/engine/src/turn_route_plan.rs` | `rust-core/src/origen_ruta.rs` | `rust-core/src/agent_core.rs` | `a7e3efe` | 4 |
| youssefvdel/bionichat | `crates/bionichat-core/src/registry.rs` | `rust-core/src/registro_mcp.rs` | `rust-core/src/mcp_ext.rs` | `a7e3efe` | 6 |

Lo que queda de esta tanda (141 lineas de puerto) sigue en cola: son fichas, no codigo. Destinos que la flota ya tiene cogidos: `llm_gateway.rs`, `mcp_server.rs`, `skills.rs`, `quota_guard.rs`, `crates/gates/`, `tool_policy.rs`, `capability.rs`, `hooks_bridge.rs`, `store_manager.rs` y `agent_digest.rs`. Libres: `board.rs` y los modulos de apoyo (`mcp_ext.rs`, `provider_catalog.rs`, `android.rs`, `power_policy.rs`).

