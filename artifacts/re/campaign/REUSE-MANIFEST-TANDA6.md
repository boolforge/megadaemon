# Manifiesto de reutilizacion - tanda 6 (42 repos)

Veredicto de puerto por repositorio. **Puerto directo** = el fichero upstream se copia a `rust-core/src/` tal cual; la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).

Las licencias se han leido del **LICENSE de cada repo, por la cabecera** (primeros 400 caracteres), no del cuerpo: GPL-3.0 menciona GNU AFFERO en su parrafo 13 y un grep ingenuo lo etiqueta AGPL.

| repo | licencia | categoria | puerto | ficheros upstream candidatos |
|---|---|---|---|---|
| [lencx/ChatGPT](../dossiers/lencx__ChatGPT.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `src-tauri/scripts/ask.js`<br>`src-tauri/src/core/setup.rs`<br>`src-tauri/src/core/template.rs` |
| [hampshirecottage-ai/ootk-thoth-engine](../dossiers/hampshirecottage-ai__ootk-thoth-engine.md) | MIT | PERMISIVA | 4 | `src/ootk/report.py`<br>`src/ootk/analysis.py`<br>`src/ootk/shuffle.py` |
| [deepakbr14/yori-chatgpt](../dossiers/deepakbr14__yori-chatgpt.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `plugins/yori/skills/yori-core/SKILL.md`<br>`plugins/yori/skills/yori-core/references/selective-deletion.md`<br>`plugins/yori/skills/yori-core/references/shared-cortex.md` |
| [CryAdmin/CryGUARD](../dossiers/CryAdmin__CryGUARD.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `windows/src/dns.rs`<br>`windows/src/ai.rs`<br>`windows/src/clients.rs`<br>`windows/src/state.rs` |
| [doit9816/codex-account-switcher](../dossiers/doit9816__codex-account-switcher.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `src-tauri/src/codex_sessions.rs`<br>`src-tauri/src/routing.rs` |
| [lazygophers/aidog](../dossiers/lazygophers__aidog.md) | AGPL-3.0 | COPYLEFT | 4 | `src-tauri/crates/aidog_adapter/src/platform/trait_def.rs`<br>`src-tauri/crates/aidog_adapter/src/platform/registry.rs`<br>`src-tauri/crates/aidog_adapter/src/converter/mod.rs` |
| [ximatai/codexone](../dossiers/ximatai__codexone.md) | MIT | PERMISIVA | 4 | `rust/execution/src/admission.rs`<br>`rust/account-pool/src/routing.rs`<br>`docs/changes/<feature>/proposal.md` |
| [yyjeqhc/webcodex](../dossiers/yyjeqhc__webcodex.md) | Apache-2.0 | PERMISIVA | 4 | `apps/desktop/src-tauri/src/runner_capability_grant.rs`<br>`apps/desktop/src-tauri/src/process/supervisor.rs` |
| [WUXM5/AuthBaton](../dossiers/WUXM5__AuthBaton.md) | MIT | PERMISIVA | 4 | `macos/Sources/AuthManager/CodexQueue.swift`<br>`integrations/claude-code/authmanager/hooks/hooks.json` |
| [vayungodara/cliproxy-rs](../dossiers/vayungodara__cliproxy-rs.md) | MIT | PERMISIVA | 4 | `crates/cliproxy/src/discovery/mdns.rs`<br>`crates/cliproxy/src/tui/golden.rs`<br>`crates/cliproxy/tests/fixtures/discovery_go_packets.json`<br>`bench/gate.sh / bench/claude-cache-replay.py` |
| [WiggidyW/diverge-grok-bot-unofficial](../dossiers/WiggidyW__diverge-grok-bot-unofficial.md) | MIT | PERMISIVA | 4 | `grok-bot-unofficial-agent/src/approvals.rs`<br>`grok-bot-unofficial-agent/src/convert.rs`<br>`grok-bot-unofficial-tool/src/mcp.rs`<br>`grok-bot-unofficial-agent/src/setup.rs` |
| [jeremychone/rust-genai](../dossiers/jeremychone__rust-genai.md) | MIT OR Apache-2.0 | PERMISIVA | 4 | `src/adapter/adapter_kind.rs`<br>`src/adapter/adapters/anthropic/adapter_shared.rs`<br>`docs/for-llm/api-reference-for-llm.md` |
| [faburry23/ccboard](../dossiers/faburry23__ccboard.md) | MIT | PERMISIVA | 4 | `app/src/lib/activeLoop.ts`<br>`app/src/lib/layout/tree.ts`<br>`app/src/panes/commands/manifest.ts`<br>`docs/SECURITY.md` |
| [AAnakinJ/baguette](../dossiers/AAnakinJ__baguette.md) | FSL-1.1-ALv2 | SOURCE | 4 | `crates/baguette-core/src/budget.rs`<br>`crates/baguette-core/src/engine/verify.rs`<br>`crates/baguette-core/src/engine/grill.rs` |
| [Rigel-Prometheus/auto-resume-for-codex](../dossiers/Rigel-Prometheus__auto-resume-for-codex.md) | MIT | PERMISIVA | 4 | `src/gate.rs`<br>`src/scheduler.rs`<br>`src/store.rs`<br>`src/platform/uia.rs` |
| [wenxig/alvin9999-sub](../dossiers/wenxig__alvin9999-sub.md) | MIT | PERMISIVA | 4 | `src/extract.rs`<br>`src/clash.rs`<br>`src/cli.rs`<br>`scripts/benchmark.py` |
| [treeleaves30760/all-code](../dossiers/treeleaves30760__all-code.md) | MIT | PERMISIVA | 4 | `src/bridge/failover.rs`<br>`src/bridge/tiers.rs`<br>`src/bridge/affinity.rs` |
| [Joey-Kot/Codex-Pass](../dossiers/Joey-Kot__Codex-Pass.md) | MIT | PERMISIVA | 4 | `src/proxy/audit.rs`<br>`src/report/price.rs`<br>`src/protocol/sse.rs`<br>`src/report/web/` |
| [ArunasishRoychowdhuty/arunex-dretro-mcp](../dossiers/ArunasishRoychowdhuty__arunex-dretro-mcp.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `src/main.rs` |
| [Tinkerzyx/Codex-Switch](../dossiers/Tinkerzyx__Codex-Switch.md) | MIT | PERMISIVA | 4 | `codex-switch-app/src-tauri/src/core/auth_files.rs`<br>`codex-switch-app/src-tauri/src/platform/web_session.rs`<br>`codex-switch-app/src-tauri/src/login-transition.js`<br>`docs/MACOS-1.7.8-VERIFICATION.md` |
| [BAKUMAN-0704/codex-swicth](../dossiers/BAKUMAN-0704__codex-swicth.md) | MIT | PERMISIVA | 4 | `src/history.rs`<br>`src/switch.rs`<br>`src/backup.rs` |
| [hazemdawahi/fewer](../dossiers/hazemdawahi__fewer.md) | Apache-2.0 | PERMISIVA | 4 | `bench/bench.py`<br>`bench/results/<host>/results/T1-fewer-1.json`<br>`bench/results/<host>/facts.json`<br>`.claude-plugin/marketplace.json` |
| [DKotsyuba/agent-run](../dossiers/DKotsyuba__agent-run.md) | MIT | PERMISIVA | 4 | `crates/agent-run-adapters/src/worker_scope.rs`<br>`crates/agent-run-adapters/src/command_policy.rs`<br>`crates/agent-run-adapters/src/redact.rs`<br>`family.toml` |
| [getployz/ployz](../dossiers/getployz__ployz.md) | Apache-2.0 (core/) + AGPL-3.0-only (dashboard/) | PERMISIVA | 4 | `core/crates/ployz-agent-tools/src/docs/split.rs`<br>`core/crates/ployz-agent-tools/src/docs.rs`<br>`.claude/skills/verify-volume-delete/SKILL.md`<br>`core/CONTEXT.md` |
| [ilmal/agents](../dossiers/ilmal__agents.md) | MIT | PERMISIVA | 4 | `crates/core/src/policy.rs`<br>`crates/core/src/audit.rs`<br>`crates/core/src/guard.rs`<br>`crates/control/src/gateway.rs` |
| [isene/fleet](../dossiers/isene__fleet.md) | none (no LICENSE file in the tree; el README muestra un badge Unlicense) | SIN-LICENCE | 4 | `src/inbox.rs`<br>`src/sessions.rs`<br>`src/winmap.rs`<br>`server/fleet-mcp.py` |
| [xspidero/RopilotAntigravity](../dossiers/xspidero__RopilotAntigravity.md) | MIT | PERMISIVA | 4 | `src/bridge.rs`<br>`src/router.rs`<br>`install.sh / uninstall.sh` |
| [KarpelesLab/atelier](../dossiers/KarpelesLab__atelier.md) | MIT | PERMISIVA | 4 | `src/agent/prompt.rs`<br>`src/acp/relay.rs`<br>`src/agent/subagent/worktree.rs`<br>`docs/configuration.md` |
| [revincolabs/kilat-code](../dossiers/revincolabs__kilat-code.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `src-tauri/src/agents/launch.rs`<br>`remote/src/lib/pairing.ts`<br>`remote/src/lib/crypto.ts`<br>`remote/PROTOCOL.md` |
| [gasher1985/CrissCross](../dossiers/gasher1985__CrissCross.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `hub-rs/src/autopilot.rs`<br>`hub-rs/src/hub.rs`<br>`hub-rs/src/server/stdio.rs`<br>`hub-rs/testdata/cli_differential.py` |
| [minhdn-del/dnminh-ai-workspace](../dossiers/minhdn-del__dnminh-ai-workspace.md) | CC-BY-NC-SA-4.0 | SOURCE | 4 | `crates/cockpit-core/src/modules/atomic_write.rs`<br>`crates/cockpit-core/src/modules/account_index_repair.rs`<br>`crates/cockpit-core/src/modules/automation_protocol.rs`<br>`crates/cockpit-core/src/models/quota.rs` |
| [1wxxk/replynoti-for-chatgpt](../dossiers/1wxxk__replynoti-for-chatgpt.md) | MIT | PERMISIVA | 4 | `src/settings.rs`<br>`src/clicks.rs`<br>`src/tray.rs`<br>`docs/PRIVACY.md / docs/COMPATIBILITY.md` |
| [LamantinAI/albert](../dossiers/LamantinAI__albert.md) | BSL-1.1 | SOURCE | 4 | `albert-core/src/cogitator/child/launch/budget.rs`<br>`albert-core/src/cogitator/compaction/engine.rs`<br>`albert-core/migrations/0005_message_delivery_evidence.sql`<br>`albert-core/src/acl/mod.rs + albert-core/src/accounts/grants.rs` |
| [ugurboz/openchef](../dossiers/ugurboz__openchef.md) | Apache-2.0 | PERMISIVA | 4 | `crates/openchef-core/src/debate.rs`<br>`crates/openchef-core/src/approval.rs`<br>`crates/openchef-api/src/quota.rs`<br>`crates/openchef-api/schema/report.schema.json` |
| [alexandru/crumbs](../dossiers/alexandru__crumbs.md) | AGPL-3.0 | COPYLEFT | 4 | `.agents/skills/rust-skills/rules/anti-unwrap-abuse.md`<br>`.agents/skills/rust-skills/rules/api-typestate.md`<br>`.agents/skills/rust-skills/checks/gen.py + check.sh`<br>`.agents/skills/rust-skills/checks/src/lib.rs` |
| [postbiancheng/halo-codex](../dossiers/postbiancheng__halo-codex.md) | AGPL-3.0 | COPYLEFT | 4 | `src/errors.rs`<br>`src/auth.rs`<br>`src/models.rs`<br>`scripts/smoke-local.sh` |
| [mizaawa/ZakoProxyCLI](../dossiers/mizaawa__ZakoProxyCLI.md) | MIT | PERMISIVA | 4 | `src/profiles.rs`<br>`scripts/check-runtime-profiles.py`<br>`src/providers/balances.rs` |
| [avensolutions/ai-allowance](../dossiers/avensolutions__ai-allowance.md) | MIT | PERMISIVA | 4 | `src/providers/claude.rs`<br>`src/state.rs`<br>`tests/fixtures/codex_ratelimits_multi.json` |
| [raine/claude-code-proxy](../dossiers/raine__claude-code-proxy.md) | MIT | PERMISIVA | 4 | `src/monitor.rs`<br>`src/providers/codex/auth/token_store.rs`<br>`src/providers/codex/count_tokens.rs`<br>`src/providers/codex/compaction.rs` |
| [cobhc95/LitePilot](../dossiers/cobhc95__LitePilot.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `src/core/update.rs`<br>`src/core/memory.rs`<br>`src/windows/backup_crypt.rs`<br>`src/core/resident.rs` |
| [jemraider21/space-tether-chatgpt](../dossiers/jemraider21__space-tether-chatgpt.md) | none (no LICENSE file in the tree) | SIN-LICENCE | 4 | `crates/space-tether-common/src/crash.rs`<br>`crates/space-tether-crash/src/main.rs`<br>`crates/space-tether-applet/src/focus.rs`<br>`crates/space-tether-common/src/usage.rs` |
| [qiaojinxia/okapi](../dossiers/qiaojinxia__okapi.md) | AGPL-3.0 | COPYLEFT | 4 | `crates/okapi-gateway/src/chat/routing.rs`<br>`crates/okapi-gateway/src/routing_prefs.rs`<br>`crates/okapi-console/src/activity.rs`<br>`crates/okapi-api/src/token_usage/envelope.rs` |

## Recuento

- **PERMISIVA**: 25 repos
- **COPYLEFT**: 4 repos
- **SOURCE**: 3 repos
- **CUSTOM**: 0 repos
- **SIN-LICENCE**: 10 repos
- Total: **42 dosiers, 168 lineas de puerto directo**.

## Copyleft fuerte (el fichero se copia, el conjunto enlazado queda copyleft)

- lazygophers/aidog: hay que decirlo en la licencia del daemon.
- alexandru/crumbs: hay que decirlo en la licencia del daemon.
- postbiancheng/halo-codex: hay que decirlo en la licencia del daemon.
- qiaojinxia/okapi: hay que decirlo en la licencia del daemon.
- getployz/ployz: licencia **por directorio** (`core/LICENSE` = Apache-2.0, `dashboard/LICENSE` = AGPL-3.0-only); lo que viene de dashboard/ deja el conjunto enlazado copyleft.

## Source-available / no OSI (uso con condiciones: hay que leer el fichero antes de portar)

- AAnakinJ/baguette: FSL-1.1-ALv2 (vuelve a Apache-2.0 a los dos anos).
- LamantinAI/albert: BSL-1.1 (el cambio de licencia va con el uso).
- minhdn-del/dnminh-ai-workspace: CC-BY-NC-SA-4.0 (no admite uso comercial y exige compartir igual).

## Custom (hay que leer el fichero)

- (ninguno en esta tanda)

## Sin fichero LICENSE: NO hay permiso de copiar

Sin fichero LICENSE no hay cesion de derechos, asi que **no hay permiso de copiar** y el puerto practico es **reimplementar** (200-400 lineas por idea) usando las rutas y simbolos citados como especificacion. Las lineas `Puerto directo` de estos dosieres son el mapa (fichero upstream :: simbolo -> modulo destino), no una orden de copia: cada linea lleva el sufijo `(reimplementar: no hay permiso de copiar)`.

**Formato de la linea de puerto (para el extractor):** la etiqueta es exactamente `**Puerto directo:**` y el sufijo va DETRAS del destino, nunca dentro de la etiqueta: el extractor de `.raw/regen2.py` solo acepta esa etiqueta y perderia la linea entera. Los simbolos con parentesis internos (`(confirm: true)`) se escriben con corchetes para que la tupla (ruta, simbolo, destino) se extraiga completa.

- lencx/ChatGPT
- deepakbr14/yori-chatgpt
- CryAdmin/CryGUARD
- doit9816/codex-account-switcher
- ArunasishRoychowdhuty/arunex-dretro-mcp
- isene/fleet
- revincolabs/kilat-code
- gasher1985/CrissCross
- cobhc95/LitePilot
- jemraider21/space-tether-chatgpt
