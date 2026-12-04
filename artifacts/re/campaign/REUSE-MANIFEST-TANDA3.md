# Manifiesto de reutilizacion - tanda 3 (42 repos)

Veredicto de puerto por repositorio. **directo** = el fichero upstream se copia a `rust-core/src/` tal cual y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`). **copyleft fuerte** = el fichero se copia pero el conjunto enlazado queda copyleft. **condicionado** = uso con condiciones: hay que leer el fichero antes de portar. **reimplementar** = no hay cesion de derechos, no hay permiso de copiar; el puerto practico es reimplementar (200-400 lineas por idea).

| repo | licencia | veredicto | puertos | ficheros upstream candidatos |
|---|---|---|---|---|
| [facebookresearch/Pearl](../dossiers/facebookresearch__Pearl.md) | MIT | directo | 4 | `pearl/policy_learners/sequential_decision_making/actor_critic_base.py`<br>`pearl/policy_learners/sequential_decision_making/actor_critic_base.py`<br>`pearl/policy_learners/contextual_bandits/neural_linear_bandit.py`<br>`pearl/replay_buffers/tensor_based_replay_buffer.py` |
| [x-dr/chatgptProxyAPI](../dossiers/x-dr__chatgptProxyAPI.md) | MIT | directo | 3 | `functions/v1/[[path]].js`<br>`cf_worker.js`<br>`cf_worker.js` |
| [vtsalamanca/gestor-de-skills](../dossiers/vtsalamanca__gestor-de-skills.md) | sin fichero LICENSE | reimplementar | 4 | `skills/ingenieria-fiable/tools/auditoria_cambios.py`<br>`skills/ingenieria-fiable/tools/auditoria_cambios.py`<br>`scripts/package_plugin.py`<br>`skills/control-laboratorio/tools/evaluacion_operativa.py` |
| [nanocodexyz/nanocode](../dossiers/nanocodexyz__nanocode.md) | MIT o Apache-2.0 | directo | 4 | `crates/runtime/code-mode/src/code_mode/mod.rs`<br>`crates/core/turnlog/src/fold.rs`<br>`crates/core/turnlog/src/writer.rs`<br>`crates/runtime/durability/src/session.rs` |
| [Sinity/polylogue](../dossiers/Sinity__polylogue.md) | MIT | directo | 4 | `crates/store/src/writer.rs`<br>`crates/polylogue/src/brief.rs`<br>`crates/polylogue/src/hook/tests.rs`<br>`crates/store/src/read.rs` |
| [asale-ai/asale](../dossiers/asale-ai__asale.md) | Apache-2.0 | directo | 4 | `core/src/pool.rs`<br>`core/src/discovery.rs`<br>`daemon/src/proxy.rs`<br>`src-tauri/src/updater.rs` |
| [zktww/chatgpt-installer](../dossiers/zktww__chatgpt-installer.md) | MIT | directo | 4 | `src-tauri/src/verify.rs`<br>`src-tauri/src/download.rs`<br>`src-tauri/src/ps.rs`<br>`src-tauri/src/sys.rs` |
| [Victor-Tau/cpr-jzjc](../dossiers/Victor-Tau__cpr-jzjc.md) | MIT | directo | 4 | `backend/src/lmfpd/ranker.rs`<br>`backend/src/domain.rs`<br>`backend/src/banks.rs`<br>`backend/src/host.rs` |
| [husniadil/proxenos](../dossiers/husniadil__proxenos.md) | Apache-2.0 | directo | 4 | `crates/core/src/translate/response.rs`<br>`crates/core/tests/request_translation.rs`<br>`crates/proxy/src/catalog.rs`<br>`crates/proxy/src/probe.rs` |
| [agent-of-empires/agent-of-empires](../dossiers/agent-of-empires__agent-of-empires.md) | MIT | directo | 4 | `src/tmux/vt.rs`<br>`src/session/deletion.rs`<br>`src/session/config/container_config.rs`<br>`src/session/storage.rs` |
| [smg-project/smg](../dossiers/smg-project__smg.md) | Apache-2.0 | directo | 4 | `crates/worker/src/load/monitor.rs`<br>`model_gateway/src/routers/grpc/common/stages/request_execution.rs`<br>`crates/symphony/src/grammar.rs`<br>`model_gateway/src/server.rs` |
| [jackie-cqz/HarnessMesh](../dossiers/jackie-cqz__HarnessMesh.md) | Apache-2.0 | directo | 4 | `crates/hmesh-store/src/native_delegation.rs`<br>`crates/hmesh-transport/src/client.rs`<br>`crates/hmesh-transport/src/relay.rs`<br>`crates/hmesh-mcp/src/lib.rs` |
| [anomalyco/opencode-rune](../dossiers/anomalyco__opencode-rune.md) | MIT | directo | 4 | `crates/session-view/src/timeline/mod.rs`<br>`crates/browser-pane/src/protocol.rs`<br>`crates/browser-pane/src/installer.rs`<br>`apps/browser-engine/src/frame_authority.rs` |
| [Rubilax84/codeglance](../dossiers/Rubilax84__codeglance.md) | MIT | directo | 4 | `src/outline/rust.rs`<br>`src/hook/read_guard.rs`<br>`src/hook/grep_guard/pattern.rs`<br>`src/recall/mod.rs` |
| [saeedkolivand/ai-job-hunter-app](../dossiers/saeedkolivand__ai-job-hunter-app.md) | Apache-2.0 | directo | 5 | `apps/desktop/src-tauri/src/validate/content/language.rs`<br>`apps/desktop/src-tauri/src/prompt_fence.rs`<br>`packages/prompts/src/generate/emphasis/emphasis.ts`<br>`apps/desktop/src-tauri/tests/egress.rs`<br>`packages/shared/src/ipc/extension-protocol-constants.ts` |
| [ShageeshanT/plumo](../dossiers/ShageeshanT__plumo.md) | MIT | directo | 5 | `src-tauri/src/smallplan/menu.rs`<br>`src-tauri/src/smallplan/build.rs`<br>`src-tauri/src/spec.rs`<br>`src-tauri/src/generate.rs`<br>`src/mock.ts` |
| [dirtydishes/gh-forgejo-shim](../dossiers/dirtydishes__gh-forgejo-shim.md) | MIT | directo | 5 | `crates/gh-forgejo-shim/src/routing.rs`<br>`crates/gh-forgejo-shim/src/normalize.rs`<br>`crates/gh-forgejo-shim/src/trace.rs`<br>`crates/gh-forgejo-shim/src/bootstrap.rs`<br>`crates/fga-core/src/map/tests.rs` |
| [roviix/nexus](../dossiers/roviix__nexus.md) | MIT | directo | 5 | `crates/nexus-gateway/src/provider/wire.rs`<br>`crates/nexus-accounts/src/usage.rs`<br>`crates/nexus-antigravity/src/protocol.rs`<br>`crates/nexus-gateway/src/server.rs`<br>`crates/nexus-mesh/src/lib.rs` |
| [po4yka/ratatoskr-chatgpt](../dossiers/po4yka__ratatoskr-chatgpt.md) | BSD-3-Clause | directo | 5 | `crates/chatgpt-archive/src/contract_projection.rs`<br>`crates/chatgpt-archive/src/privacy_deletion/rows.rs`<br>`crates/chatgpt-archive/src/contract_projection/reannounce.rs`<br>`crates/chatgpt-archive/src/blob_store.rs`<br>`crates/chatgpt-archive/src/portable_export.rs` |
| [keros68/metrik](../dossiers/keros68__metrik.md) | AGPL-3.0 | copyleft fuerte | 4 | `src-tauri/src/adapters/codex.rs`<br>`src-tauri/src/claude_hook.rs`<br>`src-tauri/src/pricing.rs`<br>`src-tauri/src/storage.rs` |
| [dhkts1/tcr](../dossiers/dhkts1__tcr.md) | PolyForm Noncommercial | condicionado | 5 | `src/proxy/mod.rs`<br>`src/manager/freshness/refresh.rs`<br>`src/manager/sessions/bound_tokens.rs`<br>`src/peer/noise.rs`<br>`src/base/config/tokens.rs` |
| [ranjanj1/ai-bugs-by-language](../dossiers/ranjanj1__ai-bugs-by-language.md) | MIT | directo | 4 | `analysis/results.py`<br>`analysis/results.py`<br>`analysis/audit.py`<br>`tools/mkqueue.py` |
| [DavidSiegl/octoflow-ai](../dossiers/DavidSiegl__octoflow-ai.md) | MIT o Apache-2.0 | directo | 4 | `engine/src/workflow.rs`<br>`engine/src/host/fake.rs`<br>`engine/src/state.rs`<br>`engine/src/acp/tests.rs` |
| [chnlich/charlie-bot](../dossiers/chnlich__charlie-bot.md) | MIT | directo | 4 | `rust/crates/runtime/tasks/src/execution.rs`<br>`rust/crates/runtime/tasks/src/recovery.rs`<br>`rust/crates/runtime/store/src/task_tree.rs`<br>`rust/crates/features/web_reply/src/status.rs` |
| [hugrverk/riggverk](../dossiers/hugrverk__riggverk.md) | MIT | directo | 4 | `src-tauri/src/setup_transaction.rs`<br>`src-tauri/src/managed_state.rs`<br>`src-tauri/src/commands/setup.rs`<br>`src-tauri/src/commands/skill_import.rs` |
| [leepokai/Codync](../dossiers/leepokai__Codync.md) | Apache-2.0 | directo | 4 | `host/src/workflows/script_parse.rs`<br>`host/src/chat/work/worktree.rs`<br>`host/src/chat/work/tasks.rs`<br>`host/src/agent/bot/turn.rs` |
| [gotempsh/temps](../dossiers/gotempsh__temps.md) | MIT o Apache-2.0 | directo | 4 | `crates/temps-ai-agent-cli/src/service.rs`<br>`crates/temps-backup/src/services/restore.rs`<br>`crates/temps-nodes/src/services/node_service.rs`<br>`packages/api/src/types.gen.ts` |
| [Tz-dev0/orberus](../dossiers/Tz-dev0__orberus.md) | MIT | directo | 4 | `core/src/rules.rs`<br>`cli/src/commands/profiles.rs`<br>`app/src-tauri/src/data.rs`<br>`app/src/i18n.ts` |
| [Conner2003/SpecEditor](../dossiers/Conner2003__SpecEditor.md) | MIT | directo | 5 | `src/analysis.rs`<br>`src/analysis.rs`<br>`src/export_ai.rs`<br>`src/io.rs`<br>`src/prompt_export.rs` |
| [planetaryescape/chatgpt-cli](../dossiers/planetaryescape__chatgpt-cli.md) | sin fichero LICENSE | reimplementar | 5 | `crates/daemon/src/search/indexer.rs`<br>`crates/daemon/src/classify/pipeline.rs`<br>`crates/daemon/src/sync/mod.rs`<br>`crates/fake-chatgpt/src/lib.rs`<br>`crates/daemon/src/policy/mod.rs` |
| [MockingbirdQuay/chatgpt-6-pro-client](../dossiers/MockingbirdQuay__chatgpt-6-pro-client.md) | sin cesion verificable | reimplementar | 3 | `src/controller_48.rs`<br>`utils.py`<br>`utils.py` |
| [Juaigles/Xplainer](../dossiers/Juaigles__Xplainer.md) | MIT | directo | 4 | `src-tauri/src/screen_context.rs`<br>`src-tauri/src/screen_context/linux.rs`<br>`src-tauri/src/lib.rs`<br>`src-tauri/src/linux.rs` |
| [djbird2046/chatgpt-shell](../dossiers/djbird2046__chatgpt-shell.md) | MIT | directo | 3 | `src-vitul/src/navigation.rs`<br>`src-vitul/src/external.rs`<br>`src-vitul/src/titlebar.rs` |
| [codealong/codealong](../dossiers/codealong__codealong.md) | Apache-2.0 | directo | 5 | `src-tauri/crates/engine/src/acp/steer.rs`<br>`src-tauri/crates/engine/src/acp/handover.rs`<br>`src-tauri/crates/engine/src/autoreview.rs`<br>`src-tauri/crates/engine/src/send.rs`<br>`src-tauri/crates/engine/src/board/overlays.rs` |
| [DennisRom001/QuotaPulse](../dossiers/DennisRom001__QuotaPulse.md) | MIT | directo | 5 | `src-tauri/src/pricing.rs`<br>`src-tauri/src/providers/antigravity/mod.rs`<br>`src-tauri/src/providers/claude/mod.rs`<br>`src-tauri/src/usage/store.rs`<br>`src-tauri/src/exporter.rs` |
| [slhaf/AgenticGPT](../dossiers/slhaf__AgenticGPT.md) | MIT | directo | 4 | `crates/agentic-gpt/src/process/managed.rs`<br>`crates/agentic-gpt/src/ingress/stdio_server.rs`<br>`crates/agentic-gpt/src/files/file_ops.rs`<br>`crates/agentic-gpt/src/config/config.rs` |
| [vstaln/gray-codex-sub](../dossiers/vstaln__gray-codex-sub.md) | MIT | directo | 5 | `src/session.rs`<br>`src/chat.rs`<br>`src/relay.rs`<br>`src/plan/oauth.rs`<br>`src/plan/store.rs` |
| [mocki-toki/exetrouter](../dossiers/mocki-toki__exetrouter.md) | MIT | directo | 5 | `src/affinity.rs`<br>`src/reset/automatic.rs`<br>`src/platform/routing_tests.rs`<br>`src/server/transport.rs`<br>`src/usage.rs` |
| [daha1216/ClaudeGuard](../dossiers/daha1216__ClaudeGuard.md) | MIT | directo | 5 | `crates/cg-platform/src/wfp_win.rs`<br>`crates/cg-core/src/engine.rs`<br>`crates/cg-daemon/src/engine_runtime.rs`<br>`crates/cg-platform/src/process_win.rs`<br>`crates/cg-gui/src/views/environment.rs` |
| [GabrieleLozupone/kokon](../dossiers/GabrieleLozupone__kokon.md) | AGPL-3.0 | copyleft fuerte | 5 | `crates/qls-core/src/planner.rs`<br>`crates/qls-core/src/engine.rs`<br>`crates/qls-core/src/pipeline.rs`<br>`crates/qls-core/src/config.rs`<br>`crates/qls-core/src/catalog.rs` |
| [nosliwhtes/ozark-wayfinder-mcp](../dossiers/nosliwhtes__ozark-wayfinder-mcp.md) | sin fichero LICENSE | reimplementar | 5 | `src/tools.rs`<br>`src/checkpoint.rs`<br>`src/librarian.rs`<br>`src/settings.rs`<br>`src/setup.rs` |
| [Exslayder/synapse](../dossiers/Exslayder__synapse.md) | MIT | directo | 4 | `src-tauri/src/proxy.rs`<br>`src-tauri/src/doh.rs`<br>`src-tauri/src/tunnel.rs`<br>`src-tauri/src/main.rs` |

## Recuento por categoria de licencia

| categoria | repos |
|---|---|
| MIT (directo) | 24 |
| Apache-2.0 (directo) | 7 |
| BSD-3-Clause (directo) | 1 |
| MIT o Apache-2.0 (directo) | 3 |
| AGPL-3.0 (copyleft fuerte) | 2 |
| PolyForm Noncommercial (condicionado) | 1 |
| sin fichero LICENSE (reimplementar) | 3 |
| sin cesion verificable (reimplementar) | 1 |
| **total** | **42** |

## Los 4 destinos mas usados (para validarlos en el manifiesto del daemon)

- rust-core/src/llm_gateway.rs (10 lineas de puerto)
- rust-core/src/subagentes.rs (9 lineas de puerto)
- rust-core/src/delegate.rs (8 lineas de puerto)
- rust-core/src/state_dir.rs (7 lineas de puerto)

## Verificacion

- 42 dosieres, 6 secciones cada uno, **0 fences** (markdown pelado).
- 180 lineas de Puerto directo (media 4.3 por dosier); las 180 citan ficheros y simbolos **verificados contra el upstream**: ruta presente en el arbol (`/git/trees/HEAD?recursive=1`) y simbolo presente en el fichero fuente descargado.
- Destinos: los 79 destinos citados existen en la lista canonica `campaign/RUST-CORE-MODULOS.md` o son `.rs` reales de `crates/*/src/` (0 invalidos).
- Licencias clasificadas por la **cabecera** (400 chars) del fichero LICENSE de la **raiz** del repo, no por el cuerpo ni por ficheros vendorizados de terceros.

## Discrepancia con PERMISOS-COPY-PASTA.md (resuelta con evidencia)

- `planetaryescape/chatgpt-cli`: el documento del jefe lo lista como Apache-2.0, pero el repo **no tiene LICENSE en la raiz**: la API de GitHub devuelve 404 en `/repos/planetaryescape/chatgpt-cli/license` y el unico fichero de licencia del arbol es `third_party/impit/LICENSE.md` (Apache-2.0), que pertenece a una dependencia vendorizada de terceros. Aplicada la regla del propio jefe (licencia de la RAIZ): **no hay permiso de copiar** y el puerto es reimplementar.
- `MockingbirdQuay/chatgpt-6-pro-client`: el `license.md` es un banner de marketing que afirma "Distributed under the MIT License" y enlaza a un `LICENSE` **que no existe en el arbol**; no hay cesion de derechos verificable. Veredicto: reimplementar (ademas el repo no aporta codigo portable: son DLL y cargas cifradas).

## Puertos de la tanda 3 que YA SON CODIGO

| upstream | fichero (simbolo) | modulo nuevo | destino | commit | tests |
|---|---|---|---|---|---|
| roviix/nexus | `crates/nexus-gateway/src/provider/wire.rs` (`dialect_of`, `is_passthrough`, `sanitize_anthropic_thinking_blocks`) | `rust-core/src/dialecto_proveedor.rs` | `llm_gateway.rs` | `ed5cc41` | 8 |
| roviix/nexus | `crates/nexus-accounts/src/usage.rs` (`AccountUsage`, `PlanRegime`, `plan_regime`, `includes_third_party_models`) | `rust-core/src/regimen_cuenta.rs` | `quota_guard.rs` | `ed5cc41` | 7 |
| vstaln/gray-codex-sub | `src/session.rs` (`Claim`, `take`, `give_back`, `ParkedCall`) | `rust-core/src/sesiones_aparcadas.rs` | `subagentes.rs` | `ed5cc41` | 6 |
| agent-of-empires/agent-of-empires | `src/session/deletion.rs` (`PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) | `rust-core/src/borrado_transaccional.rs` | `subagentes.rs` | `ed5cc41` | 6 |
| dhkts1/tcr | `src/proxy/mod.rs` (`is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `classify_transient_429`) | `rust-core/src/cuota_reintento.rs` | `delegate.rs` | `ed5cc41` | 6 |
| nosliwhtes/ozark-wayfinder-mcp | `src/tools.rs` (`open_passage`, `digest_of`, `references`) | `rust-core/src/citas_digest.rs` | `agent_mejora.rs` | `ed5cc41` | 8 |
| Rubilax84/codeglance | `src/hook/read_guard.rs` (`ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) | `rust-core/src/lectura_guardada.rs` | `hooks_bridge.rs` | `ed5cc41` | 11 |
| anomalyco/opencode-rune | `apps/browser-engine/src/frame_authority.rs` (`ArmState`, `Frame`, `WebTarget`, `Access`, `check_frame`, `verify_typed_call`) | `rust-core/src/autorizacion_frame.rs` | `tool_policy.rs` | `10fa21e` | 9 |
| ranjanj1/ai-bugs-by-language | `analysis/results.py` (`share`, `_agg`, `_q`, `ci`, `diff_ci`) | `crates/gates/src/incertidumbre.rs` | `crates/gates/src/medir.rs` | `10fa21e` | 7 |

**9 puertos = codigo, 67 tests en verde** en crate aislado (`/workspace/t3_scratch/aisla`), `rustfmt` y `clippy` limpios. El crate real `rust-core` **no** se ha compilado en el nodo (2 CPU / 3 GB sin swap): lo tiene que compilar el root.
