# Recopilacion global de puertos: que codigo interesante hay y como integrarlo en MegaDaemon

Compilacion generada el 2026-12-04 a partir de los dosieres de `campaign/dossiers/` (las 8 tandas). No es un manifiesto de una tanda: es el indice de la superficie de integracion real que la campana ha producido.

## 1. Metodo y cobertura

- Se parsean todos los ficheros `dossiers/*.md` y se extraen las lineas de puerto con las dos variantes que hay en el corpus: `- **Puerto directo:** \`ruta\` (\`simbolo\`) -> \`destino\`.` y `- \`ruta\` (\`simbolo\`) -> \`destino\`.` tras una linea `**Puerto directo:**`.
- Ficheros con bloque de puerto: **184 de 335** dosieres. Lineas de puerto totales: **638**.
- Los dosieres sin bloque de puerto todavia no han recibido la directiva del 2026-12-04: son **cola de relleno**, no ausencia de ideas (sus tres ideas top y sus puntos de integracion ya estan escritos en las secciones `Las tres mejores ideas` y `Qué podría tomar MegaDaemon`).
- Fichero de datos: `campaign/puertos-global.json` (mismo contenido en JSON). Regenerable con `python3 campaign/_gen1.py` + `campaign/_gen2.py`.

## 2. Reparto por clase de licencia (solo dosieres con puerto)

| Clase | Dosieres | Mecanica de portada |
|---|---|---|
| MIT | 111 | copiar + atribucion |
| Apache-2.0 | 29 | copiar + atribucion |
| AGPL-3.0 | 12 | copiar con salvedad en la licencia del daemon |
| SIN LICENCIA | 9 | reimplementar (200-400 lineas) |
| GPL-3.0 | 8 | copiar con salvedad en la licencia del daemon |
| MIT/Apache | 8 | copiar + atribucion |
| source-available | 6 | copiar con salvedad en la licencia del daemon |
| revisar | 1 | copiar con salvedad en la licencia del daemon |

## 3. Superficie de integracion: donde aterriza cada idea

Cada modulo destino de `rust-core/src/` (o de `crates/gates/`) con candidatos. El numero es la medida de la demanda: un modulo con 10+ candidatos probablemente necesita un modulo nuevo o una division interna.

| Modulo destino | Candidatos | Repos |
|---|---|---|
| `rust-core/src/agent_mejora.rs` | 29 | AAnakinJ/baguette, AlexisBalayre/claude-code-config, JohanSardar/apple-bridge, RokhenDEV/auklab, SourceShift/rahyab, andreyk0/conn... |
| `rust-core/src/gates.rs` | 28 | AAnakinJ/baguette, BAKUMAN-0704/codex-swicth, DKotsyuba/agent-run, DysonFabienSun/dflow-dictation, JoseLuizjl/AgentRunner, MelonSmasher/noli... |
| `rust-core/src/delegate.rs` | 27 | DigitalPals/Fusebox, HolyLightRU/HolyZapret, WiggidyW/diverge-cc-unofficial, ayushjainr/pikamux, baoengineer/byom, codewhale-hq/Codewhale... |
| `rust-core/src/tool_policy.rs` | 24 | DKotsyuba/agent-run, JohanSardar/apple-bridge, Peter5235252/relay, SeanShaffer88/PromptForgeLocal, SirJul1337/Lanely, anyun-hy/agent-watch... |
| `rust-core/src/quota_guard.rs` | 23 | AAnakinJ/baguette, CoolLoong/9router-rs, DigitalPals/Fusebox, HolyLightRU/HolyZapret, LamantinAI/albert, Rigel-Prometheus/auto-resume-for-codex... |
| `rust-core/src/llm_gateway.rs` | 21 | CoolLoong/9router-rs, DigitalPals/Fusebox, Jacksunwei/agy-companion, Joey-Kot/Codex-Pass, MarsLuay/chatgpt-queue-optimizer, MelonSmasher/noli... |
| `rust-core/src/task_scheduler.rs` | 19 | CeraCharlesCC/chatgpt-exec-mcp, DailyXplorer/Murmur, Iris86901/better-dot-net, JoseLuizjl/AgentRunner, MarsLuay/chatgpt-queue-optimizer, Rigel-Prometheus/auto-resume-for-codex... |
| `rust-core/src/api_key.rs` | 18 | BarryAllen53/barry-harness, FarisHijazi/cc-proxy, Iris86901/better-dot-net, Jacksunwei/agy-companion, amxv/zodex, anyang1991/monitor_plus... |
| `rust-core/src/board.rs` | 18 | Dryxio/reagent, Richards-LLC/cassy, agentmemoir/clio, andreyk0/conn, dangodaniel80-web/triple-m, faburry23/ccboard... |
| `rust-core/src/provider_catalog.rs` | 16 | 177911-juling/Juling-Router, CoolLoong/9router-rs, Pancakecreates/AI-Proxy, c4nng/ai-usage-widget, codewhale-hq/Codewhale, dylanmaniatakes/OpenDex... |
| `rust-core/src/agent_digest.rs` | 16 | BrokkAi/mjolnir, LOUST-PRO/LLMmempipe, ayushjainr/pikamux, dannyota/duolane, hampshirecottage-ai/ootk-thoth-engine, hytztrk-ux/AI-PULSE... |
| `rust-core/src/skills.rs` | 16 | Electron-libre/cardinal, KarpelesLab/atelier, RokhenDEV/auklab, SeanShaffer88/PromptForgeLocal, agentmemoir/clio, baoengineer/byom... |
| `rust-core/src/mcp_server.rs` | 15 | DailyXplorer/Murmur, IndexFlowing/AgentBridge, JohanSardar/apple-bridge, WiggidyW/diverge-grok-bot-unofficial, byLemonhaze/pre-drink, eventpics/qr-code-api... |
| `rust-core/src/capability.rs` | 12 | 4brewebs/OnYX, Hax-0x0F/leyline, SourceShift/rahyab, alexandru/crumbs, anyang1991/monitor_plus, beskvladimir-create/deskhatch... |
| `rust-core/src/agent_loop.rs` | 11 | AAnakinJ/baguette, DysonFabienSun/dflow-dictation, KarpelesLab/atelier, Tinkerzyx/Codex-Switch, WiggidyW/diverge-grok-bot-unofficial, dylanmaniatakes/OpenDex... |
| `rust-core/src/agent_core.rs` | 11 | BrokkAi/mjolnir, IndexFlowing/AgentBridge, JoseLuizjl/AgentRunner, agentmemoir/clio, amxv/zodex, codewhale-hq/Codewhale... |
| `rust-core/src/secretos.rs` | 10 | DKotsyuba/agent-run, FarisHijazi/cc-proxy, HTMLGuyLLC/NoActually, barnerylabs/siwc, glave-ai/glave, hwtnb/translation-lsp... |
| `rust-core/src/telemetria.rs` | 10 | HTMLGuyLLC/NoActually, JiachengWu591/anchor, Joey-Kot/Codex-Pass, avensolutions/ai-allowance, faburry23/ccboard, hazemdawahi/fewer... |
| `rust-core/src/provider_retry.rs` | 10 | JiachengWu591/anchor, Pancakecreates/AI-Proxy, barnerylabs/siwc, mergelightai/mergelight, minocorp/opengateway, postbiancheng/halo-codex... |
| `rust-core/src/credenciales.rs` | 10 | Tinkerzyx/Codex-Switch, barnerylabs/siwc, basketikun/chatgpt2api, dangodaniel80-web/triple-m, grimoire-rs/grimoire, hwtnb/translation-lsp... |
| `crates/gates/` | 9 | AlexisBalayre/claude-code-config, HolyLightRU/HolyZapret, Z-Only/ai-signal, aintDatCap/novagpt, roundup-app/roundup, ryuzcorp/outer |
| `rust-core/src/cockpit_server.rs` | 9 | AlexisBalayre/claude-code-config, Z-Only/ai-signal, dualface/ullage-cli, filip-cudny/promptheus, jeremiahmvze/AIGENT, oxstack/ox... |
| `rust-core/src/agent_motor.rs` | 9 | Dryxio/reagent, HolyLightRU/HolyZapret, JohanSardar/apple-bridge, WiggidyW/diverge-grok-bot-unofficial, n0ss4/grafta, oldmanlearncode/rust-practive... |
| `rust-core/src/webui.rs` | 8 | 1wxxk/replynoti-for-chatgpt, Joey-Kot/Codex-Pass, WUXM5/AuthBaton, avensolutions/ai-allowance, faburry23/ccboard, feoren/hangar... |
| `rust-core/src/config_efectiva.rs` | 7 | 1wxxk/replynoti-for-chatgpt, AlexisBalayre/claude-code-config, basketikun/chatgpt2api, grimoire-rs/grimoire, kevinquillen/auryn, mizaawa/ZakoProxyCLI... |
| `rust-core/src/contexto.rs` | 7 | CoolLoong/9router-rs, Electron-libre/cardinal, Pancakecreates/AI-Proxy, dominik-lenhart/dove, getployz/ployz, haruka-7/ccmiru... |
| `rust-core/src/mcp_ext.rs` | 7 | eventpics/qr-code-api, fsmiamoto/reagent, xpeed-sh/extension-codex, youssefvdel/bionichat, yungSNAT/Alcuin |
| `rust-core/src/api_registry.rs` | 6 | 177911-juling/Juling-Router, anyun-hy/agent-watch, minhdn-del/dnminh-ai-workspace, syrymuly/chatgpt-rust-client, vezlin1/SwitchAI-Account-Manager, wandernb/omniterm |
| `rust-core/src/agent_adapters.rs` | 6 | 177911-juling/Juling-Router, ad-si/cai, blueokanna/Crabforge, kennykankush/constant, llmmanorg/llmman, tom758258/serial-tool |
| `rust-core/src/re_engine.rs` | 6 | 4brewebs/OnYX, Dryxio/reagent, aintDatCap/novagpt, goldrusher9009-sketch/PickAxe, mabean/codex-api-gateway, oneness/OneLoop |
| `rust-core/src/diagnostico.rs` | 6 | 4brewebs/OnYX, Moodsterapp/orbit, OldSlash/voicebro-discord, blackscythe123/voxa, iyazerski/fettle, lkjsxc/lkjyolo |
| `rust-core/src/acp_sesion_store.rs` | 6 | BAKUMAN-0704/codex-swicth, ChesterRa/cccc, KarpelesLab/atelier, kennykankush/constant, kevinquillen/auryn, toshiotomikawa/AgentUsage |
| `rust-core/src/android.rs` | 6 | CeraCharlesCC/chatgpt-exec-mcp, sbharga/rsc, shuhei0866/koe, skyline-e/Local-AI-Route, xwfe/gld |
| `crates/gates` | 6 | Hax-0x0F/leyline, SourceShift/rahyab, dannyota/duolane, romaine-life/codexguidance, yungSNAT/Alcuin |
| `rust-core/src/self_update.rs` | 6 | Jacksunwei/agy-companion, WiggidyW/diverge-cc-unofficial, berlinguyinca/autospec, llmmanorg/llmman, romaine-life/codexguidance, xspidero/RopilotAntigravity |
| `rust-core/src/subagentes.rs` | 6 | KarpelesLab/atelier, bayshores/godspeed, haruka-7/ccmiru, josippapez/Wings, jush-ai/jush, uxsoft/girard-rs |
| `rust-core/src/power_policy.rs` | 6 | Peter5235252/relay, anyang1991/monitor_plus, dykamino-coder/gpui-kamin-ide, etkecc/baibot, oldmanlearncode/rust-practive, yuri-araujo/chat-brain |
| `rust-core/src/util_text.rs` | 6 | Peter5235252/relay, dykamino-coder/gpui-kamin-ide, iyazerski/fettle, mufeedvh/code2prompt, sstpnk/agent-limit-monitor, wenxig/alvin9999-sub |
| `rust-core/src/compaction_epoch.rs` | 5 | BarryAllen53/barry-harness, LamantinAI/albert, jush-ai/jush, raine/claude-code-proxy, wandernb/omniterm |
| `rust-core/src/crypto_scan.rs` | 5 | HTMLGuyLLC/NoActually, LOUST-PRO/LLMmempipe, SeanShaffer88/PromptForgeLocal, bobmatnyc/trusty-tools, r33drichards/mcp-js |
| `rust-core/src/script_sandbox.rs` | 5 | NetForgeDev/AiPatch, miuuyy/Octopus-SI-OS, r33drichards/mcp-js, rokartur/agent, tom758258/serial-tool |
| `rust-core/src/state_dir.rs` | 5 | Rigel-Prometheus/auto-resume-for-codex, ad-si/cai, beskvladimir-create/deskhatch, dylanmaniatakes/OpenDex, jeremiahmvze/AIGENT |
| `rust-core/src/coordination.rs` | 5 | SirJul1337/Lanely, andreyk0/conn, dylanmaniatakes/OpenDex, josippapez/Wings, matthewjameswatkins1978-cyber/lantern-keeper |
| `rust-core/src/cola_mensajes.rs` | 4 | ChesterRa/cccc, gptme/gptme, tishriclarin/remote-workspace, yuri-araujo/chat-brain |
| `rust-core/src/agent_coding.rs` | 4 | DysonFabienSun/dflow-dictation, NetForgeDev/AiPatch, amxv/zodex, iyazerski/fettle |
| `rust-core/src/agent_voice.rs` | 4 | MantakaMahir/hanasu, OldSlash/voicebro-discord, shuhei0866/koe |
| `rust-core/src/supervisor.rs` | 4 | aintDatCap/novagpt, glave-ai/glave, xspidero/RopilotAntigravity, yyjeqhc/webcodex |
| `rust-core/src/gasto_datos.rs` | 4 | c4nng/ai-usage-widget, dominik-lenhart/dove, qiaojinxia/okapi, tacogips/ai-usage-gauge |
| `rust-core/src/automation_runtime.rs` | 3 | 1wxxk/replynoti-for-chatgpt, Rigel-Prometheus/auto-resume-for-codex, minhdn-del/dnminh-ai-workspace |
| `rust-core/src/accelerator_policy.rs` | 3 | DailyXplorer/Murmur, anyang1991/monitor_plus, dykamino-coder/gpui-kamin-ide |
| `rust-core/src/hooks_bridge.rs` | 3 | Electron-libre/cardinal, WUXM5/AuthBaton, sahme209/distill |
| `rust-core/src/price_table.rs` | 3 | FarisHijazi/cc-proxy, Joey-Kot/Codex-Pass, paulmlv/atlas_nano |
| `rust-core/src/util_fs.rs` | 3 | Hax-0x0F/leyline, Iris86901/better-dot-net, romaine-life/codexguidance |
| `rust-core/src/antigravity_endpoint.rs` | 3 | MantakaMahir/hanasu, jiru-labs/llm-usage-overlay, xspidero/RopilotAntigravity |
| `rust-core/src/mesh.rs` | 3 | MelonSmasher/noli, n0ss4/grafta, tishriclarin/remote-workspace |
| `rust-core/src/logs.rs` | 3 | OldSlash/voicebro-discord, ilmal/agents, qiaojinxia/okapi |
| `rust-core/src/providers.rs` | 3 | Richards-LLC/cassy, acheong08/ChatGPT |
| `rust-core/src/service_identity.rs` | 3 | SirJul1337/Lanely, feoren/hangar, wattetheria/wattetheria |
| `rust-core/src/job_queue.rs` | 3 | WiggidyW/diverge-cc-unofficial, blackscythe123/voxa, lkjsxc/lkjyolo |
| `rust-core/src/model_catalog.rs` | 3 | ad-si/cai, blueokanna/Crabforge, postbiancheng/halo-codex |
| `rust-core/src/alerts.rs` | 3 | blackscythe123/voxa, soramikan/events-bridge, sstpnk/agent-limit-monitor |
| `rust-core/src/antigravity_gateway.rs` | 3 | filip-cudny/promptheus, mabean/codex-api-gateway, xspidero/RopilotAntigravity |
| `crates/redact/src/lib.rs` | 3 | geminik23/ai-agents, hytztrk-ux/AI-PULSE, xwfe/gld |
| `rust-core/src/antigravity_sessions.rs` | 3 | jeremiahmvze/AIGENT, leotyndale/chat-memory-mcp, treeleaves30760/all-code |
| `rust-core/src/brightness.rs` | 3 | skyline-e/Local-AI-Route, star-whisper9/codex-status-light |
| `rust-core/src/snapshot.rs` | 2 | BrokkAi/mjolnir, NetForgeDev/AiPatch |
| `rust-core/src/redact_forma.rs` | 2 | DKotsyuba/agent-run, Qyrhal/Eunomia |
| `rust-core/src/protocol_acp.rs` | 2 | IndexFlowing/AgentBridge, uxsoft/girard-rs |
| `rust-core/src/profile_analysis.rs` | 2 | LOUST-PRO/LLMmempipe, geminik23/ai-agents |
| `rust-core/src/model_options.rs` | 2 | Moodsterapp/orbit, treeleaves30760/all-code |
| `rust-core/src/apk_inventory.rs` | 2 | SourceShift/rahyab, logicplanes/kaeso |
| `rust-core/src/signing_vault.rs` | 2 | alphaonedev/ai-memory-mcp, gptme/gptme |
| `rust-core/src/store_manager.rs` | 2 | alphaonedev/ai-memory-mcp, syrymuly/chatgpt-rust-client |
| `rust-core/src/sandbox_linux.rs` | 2 | anyun-hy/agent-watch, ryuzcorp/outer |
| `rust-core/src/protocol.rs` | 2 | basketikun/chatgpt2api, fvortizjr/vega-harness |
| `rust-core/src/recordings.rs` | 2 | cayleb-james2008/ergon, leeguooooo/chatgpt-use |
| `rust-core/src/call_recorder.rs` | 2 | cayleb-james2008/ergon, leeguooooo/chatgpt-use |
| `rust-core/src/doctor.rs` | 2 | dangodaniel80-web/triple-m, matthewjameswatkins1978-cyber/lantern-keeper |
| `rust-core/src/board_schema.rs` | 2 | faburry23/ccboard, leeguooooo/chatgpt-use |
| `rust-core/src/antigravity_bridge.rs` | 2 | fvortizjr/vega-harness, mergelightai/mergelight |
| `rust-core/src/git_ops.rs` | 2 | gnoviawan/troupe, rokartur/agent |
| `rust-core/src/sync.rs` | 2 | leotyndale/chat-memory-mcp, mklab-se/pidge |
| `rust-core/src/meta_agent.rs` | 2 | ourongxing/chatgpt-vercel, tcurtsinger/Gathr |
| `rust-core/src/devlog.rs` | 1 | 1wxxk/replynoti-for-chatgpt |
| `rust-core/src/backup_plan.rs` | 1 | BAKUMAN-0704/codex-swicth |
| `rust-core/src/backup_engine.rs` | 1 | BAKUMAN-0704/codex-swicth |
| `rust-core/src/ls_auth.rs` | 1 | BarryAllen53/barry-harness |
| `rust-core/src/eventos.rs` | 1 | ChesterRa/cccc |
| `rust-core/src/cert_vault.rs` | 1 | Hax-0x0F/leyline |
| `rust-core/src/bloqueo_tramos.rs` | 1 | JiachengWu591/anchor |
| `rust-core/src/messaging.rs` | 1 | LamantinAI/albert |
| `rust-core/src/capacidades.rs` | 1 | LamantinAI/albert |
| `rust-core/src/clase_consecuencia.rs` | 1 | Moodsterapp/orbit |
| `rust-core/src/protocol_acp/permisos.rs` | 1 | Qyrhal/Eunomia |
| `rust-core/src/historial_rechazos.rs` | 1 | Richards-LLC/cassy |
| `rust-core/src/catalogo_vivo.rs` | 1 | RokhenDEV/auklab |
| `rust-core/src/antigravity_clone.rs` | 1 | Tinkerzyx/Codex-Switch |
| `rust-core/src/procedencia_acceso.rs` | 1 | alphaonedev/ai-memory-mcp |
| `rust-core/src/message_tree.rs` | 1 | bayshores/godspeed |
| `rust-core/src/grupo_rutas.rs` | 1 | blueokanna/Crabforge |
| `rust-core/src/repo_updates.rs` | 1 | bobmatnyc/trusty-tools |
| `rust-core/src/evolucion_artefacto.rs` | 1 | cayleb-james2008/ergon |
| `rust-core/src/auditoria_cadena.rs` | 1 | dominik-lenhart/dove |
| `rust-core/src/solape_ficheros.rs` | 1 | feoren/hangar |
| `rust-core/src/mcp_control.rs` | 1 | ilmal/agents |
| `rust-core/src/plugin_data.rs` | 1 | josippapez/Wings |
| `rust-core/src/daemon_socket.rs` | 1 | jush-ai/jush |
| `rust-core/src/sync_chats.rs` | 1 | leotyndale/chat-memory-mcp |
| `rust-core/src/http_transfer.rs` | 1 | llmmanorg/llmman |
| `rust-core/src/juzgo_pasos.rs` | 1 | mateusz-szczyrzyca/team-agents |
| `rust-core/src/acceso_artefacto.rs` | 1 | miuuyy/Octopus-SI-OS |
| `rust-core/src/task_sync.rs` | 1 | mixpeek/amux |
| `rust-core/src/code_ast.rs` | 1 | mufeedvh/code2prompt |
| `rust-core/src/daad_ir.rs` | 1 | ngirard/chatgpt-conversation-to-typst |
| `rust-core/src/acp_schema.rs` | 1 | nicosuave/claudex |
| `rust-core/src/i18n.rs` | 1 | pingdotgg/t3code |
| `rust-core/src/protocol_acp/transport.rs` | 1 | rokartur/agent |
| `rust-core/src/cron.rs` | 1 | runningpixels/conduit |
| `rust-core/src/veredicto_permisos.rs` | 1 | sahme209/distill |
| `rust-core/src/adb_client.rs` | 1 | tom758258/serial-tool |
| `rust-core/src/persistent_shell.rs` | 1 | toshiotomikawa/AgentUsage |
| `rust-core/src/main.rs` | 1 | wenxig/alvin9999-sub |
| `rust-core/src/antigravity_intercept.rs` | 1 | yuri-araujo/chat-brain |

## 4. Detalle por modulo destino

Formato de cada entrada: `fichero upstream` (`simbolo`) <- repo, clase de licencia, y el dosier donde esta la idea documentada.

### `rust-core/src/agent_mejora.rs` (29 candidatos)

- `crates/baguette-core/src/engine/verify.rs` (`ReportItem / ItemStatus / Verdict`) <- AAnakinJ/baguette, source-available, AAnakinJ__baguette.md
- `.claude/agents/review-validator.md` (`review-validator`) <- AlexisBalayre/claude-code-config, MIT, AlexisBalayre__claude-code-config.md
- `lab/agent/tasks/reminders.yaml` (`reminders`) <- JohanSardar/apple-bridge, MIT, JohanSardar__apple-bridge.md
- `index.html` (`cats`) <- RokhenDEV/auklab, MIT, RokhenDEV__auklab.md
- `crates/cli/src/gaps.rs` (`run, GAPS_FOUND`) <- SourceShift/rahyab, MIT/Apache, SourceShift__rahyab.md
- `src/answers.rs` (`answers`) <- andreyk0/conn, MIT, andreyk0__conn.md
- `crates/agent/src/extraction/golden_tests.rs` (`golden`) <- bayshores/godspeed, AGPL-3.0, bayshores__godspeed.md
- `crates/autospec-core/src/stored_output.rs` (`classify, eligibility, release, dominant_skip_line`) <- berlinguyinca/autospec, MIT, berlinguyinca__autospec.md
- `src-tauri/src/review.rs` (`review`) <- byLemonhaze/pre-drink, MIT, byLemonhaze__pre-drink.md
- `src/ootk/report.py` (`COMPONENTS / choose_components`) <- hampshirecottage-ai/ootk-thoth-engine, MIT, hampshirecottage-ai__ootk-thoth-engine.md
- `src/ootk/analysis.py` (`analyze_elemental_balance / calculate_elemental_dignities`) <- hampshirecottage-ai/ootk-thoth-engine, MIT, hampshirecottage-ai__ootk-thoth-engine.md
- `bench/results/<host>/results/T1-fewer-1.json` (`resultado crudo por tarea y repetición`) <- hazemdawahi/fewer, Apache-2.0, hazemdawahi__fewer.md
- `src-tauri/src/db/models.rs` (`QuotaBucket, UsageSnapshot`) <- hytztrk-ux/AI-PULSE, MIT, hytztrk-ux__AI-PULSE.md
- `crates/agent-core/src/review_findings.rs` (`parse_report`) <- mateusz-szczyrzyca/team-agents, MIT, mateusz-szczyrzyca__team-agents.md
- `src/main.rs` (`query-miner`) <- mooshee/chatgpt-search-query-mining, MIT, mooshee__chatgpt-search-query-mining.md
- `scripts/compare_reference.py` (`compare`) <- ngirard/chatgpt-conversation-to-typst, MIT, ngirard__chatgpt-conversation-to-typst.md
- `week-13-11-26/solution/src/basics.rs` (`longest_failure_run`) <- oldmanlearncode/rust-practive, SIN LICENCIA, oldmanlearncode__rust-practive.md
- `src/ingest/completeness.rs` (`missing_turn`) <- paulmlv/atlas_nano, MIT, paulmlv__atlas_nano.md
- `src/labeler.rs` (`labeler`) <- paulmlv/atlas_nano, MIT, paulmlv__atlas_nano.md
- `apps/desktop/src-tauri/migrations/0033_research.sql` (`research`) <- runningpixels/conduit, AGPL-3.0, runningpixels__conduit.md
- `src/research/gaps.rs` (`MAX_GAP_AGENTS, gap_instructions, parse_gaps`) <- sbharga/rsc, MIT/Apache, sbharga__rsc.md
- `src/research/sources.rs` (`claims, cited_numbers, unlisted`) <- sbharga/rsc, MIT/Apache, sbharga__rsc.md
- `crates/gathr/migrations/0035_friction.sql` (`friction`) <- tcurtsinger/Gathr, MIT/Apache, tcurtsinger__Gathr.md
- `crates/gathr/migrations/0021_agent_messages.sql` (`agent_messages`) <- tcurtsinger/Gathr, MIT/Apache, tcurtsinger__Gathr.md
- `searcher.json` (`programs, evidence, status, discontinued, news`) <- technosystems3000-bot/propfxhub-data, SIN LICENCIA, technosystems3000-bot__propfxhub-data.md
- `crates/openchef-core/src/debate.rs` (`Debate / DebateDepth / MAX_CRITICS / MAX_ROUNDS`) <- ugurboz/openchef, Apache-2.0, ugurboz__openchef.md
- `crates/girard/src/archive.rs` (`archive`) <- uxsoft/girard-rs, Apache-2.0, uxsoft__girard-rs.md
- `docs/changes/<feature>/proposal.md` (`plantilla proposal + tasks + verification`) <- ximatai/codexone, MIT, ximatai__codexone.md
- `crates/agent/src/store.rs` (`AgentTask, TASK_FILE, PROMPT_FILE, RESULT_FILE, DIFF_FILE`) <- xwfe/gld, Apache-2.0, xwfe__gld.md

### `rust-core/src/gates.rs` (28 candidatos)

- `crates/baguette-core/src/engine/verify.rs` (`proven [evidencia exigida]`) <- AAnakinJ/baguette, source-available, AAnakinJ__baguette.md
- `src/switch.rs` (`preview / plan_messages / guard_processes / migrate_history`) <- BAKUMAN-0704/codex-swicth, MIT, BAKUMAN-0704__codex-swicth.md
- `family.toml` (`contrato de entrega + cargo xtask family verify`) <- DKotsyuba/agent-run, MIT, DKotsyuba__agent-run.md
- `src/app.rs` (`SetConsent`) <- DysonFabienSun/dflow-dictation, MIT, DysonFabienSun__dflow-dictation.md
- `apps/cli/src/error.rs` (`ErrorKind, CliError`) <- JoseLuizjl/AgentRunner, MIT, JoseLuizjl__AgentRunner.md
- `app/scripts/approval-dock-scenario.ts` (`readApproval`) <- MelonSmasher/noli, MIT, MelonSmasher__noli.md
- `backend/src/gate.rs` (`classify`) <- Qyrhal/Eunomia, MIT, Qyrhal__Eunomia.md
- `cas-cli/gate_audit_refusals.rs` (`reads_authority`) <- Richards-LLC/cassy, Apache-2.0, Richards-LLC__cassy.md
- `docs/MACOS-1.7.8-VERIFICATION.md` (`verificación de aceptacion por versión`) <- Tinkerzyx/Codex-Switch, MIT, Tinkerzyx__Codex-Switch.md
- `grok-bot-unofficial-agent/src/approvals.rs` (`Approvals / Approval`) <- WiggidyW/diverge-grok-bot-unofficial, MIT, WiggidyW__diverge-grok-bot-unofficial.md
- `.agents/skills/rust-skills/rules/anti-unwrap-abuse.md` (`regla anti-unwrap`) <- alexandru/crumbs, AGPL-3.0, alexandru__crumbs.md
- `.agents/skills/rust-skills/checks/gen.py + check.sh` (`generador y ejecutor de checks`) <- alexandru/crumbs, AGPL-3.0, alexandru__crumbs.md
- `.agents/skills/rust-skills/checks/src/lib.rs` (`harness crate de compilacion de ejemplos`) <- alexandru/crumbs, AGPL-3.0, alexandru__crumbs.md
- `apps/pickaxe-cli/src/output.rs` (`Format`) <- goldrusher9009-sketch/PickAxe, MIT/Apache, goldrusher9009-sketch__PickAxe.md
- `gptme/anti_slop.py` (`detect_smells`) <- gptme/gptme, MIT, gptme__gptme.md
- `crates/core/src/policy.rs` (`TemplateAllow / CallerPolicy / MAX_PAYLOAD_BYTES`) <- ilmal/agents, MIT, ilmal__agents.md
- `crates/core/src/guard.rs` (`L2: juez con modelo separado`) <- ilmal/agents, MIT, ilmal__agents.md
- `src-tauri/crates/aidog_adapter/src/platform/registry.rs` (`every_registry_platform_has_adapter_registration`) <- lazygophers/aidog, AGPL-3.0, lazygophers__aidog.md
- `crates/lighting-core/src/authority.rs` (`AuthorityScope`) <- matthewjameswatkins1978-cyber/lantern-keeper, MIT/Apache, matthewjameswatkins1978-cyber__lantern-keeper.md
- `scripts/check-runtime-profiles.py` (`gate de perfiles en runtime`) <- mizaawa/ZakoProxyCLI, MIT, mizaawa__ZakoProxyCLI.md
- `.coderabbit.config.ts` (`DOC_RULES`) <- pingdotgg/t3code, MIT, pingdotgg__t3code.md
- `scripts/smoke-local.sh` (`humo real obligatorio antes de publicar`) <- postbiancheng/halo-codex, AGPL-3.0, postbiancheng__halo-codex.md
- `crates/application/src/private_rooms/agent_access.rs` (`AgentAccessFailureKind`) <- rainyflash/agent-room, MIT, rainyflash__agent-room.md
- `crates/openchef-core/src/approval.rs` (`Approval / ApprovalKind / ApprovalStatus / APPROVAL_TIMEOUT`) <- ugurboz/openchef, Apache-2.0, ugurboz__openchef.md
- `crates/shodh-rag/src/harness/grounding/verify.rs` (`EntailmentScorer`) <- varun29ankuS/shodhRAG, Apache-2.0, varun29ankuS__shodhRAG.md
- `extension/binding-core.js` (`SETTLED_STATUSES`) <- whshang/herdr-mcp, MIT, whshang__herdr-mcp.md
- `src/policy.rs` (`ModelEvidence, ThinkingEvidence, assert_model_allowed`) <- yungSNAT/Alcuin, Apache-2.0, yungSNAT__Alcuin.md
- `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`observe / AuthorizationSnapshot`) <- yyjeqhc/webcodex, Apache-2.0, yyjeqhc__webcodex.md

### `rust-core/src/delegate.rs` (27 candidatos)

- `src/affinity.rs` (`affinity`) <- DigitalPals/Fusebox, MIT, DigitalPals__Fusebox.md
- `src/affinity/persistence.rs` (`persistence`) <- DigitalPals/Fusebox, MIT, DigitalPals__Fusebox.md
- `launcher/rayoflight/src/flows/store.rs` (`store`) <- HolyLightRU/HolyZapret, GPL-3.0, HolyLightRU__HolyZapret.md
- `src/response/message/usage.rs` (`Usage, CacheCreation, DeltaUsage`) <- WiggidyW/diverge-cc-unofficial, MIT, WiggidyW__diverge-cc-unofficial.md
- `src/assistant_investigation_provider.rs` (`CodexWorkerFactory, CodexWorker`) <- ayushjainr/pikamux, MIT, ayushjainr__pikamux.md
- `src/usage.rs` (`CostBasis, PRICING_AS_OF, refresh_one_due_bounded`) <- ayushjainr/pikamux, MIT, ayushjainr__pikamux.md
- `src/roster.rs` (`roster`) <- baoengineer/byom, MIT, baoengineer__byom.md
- `crates/engine/src/route_budget.rs` (`OutputCeilingSource, output_ceiling_source, effective_max_output_tokens_for_route`) <- codewhale-hq/Codewhale, MIT, codewhale-hq__Codewhale.md
- `src/session.rs` (`record_session_request_with_affinity_update, affinity_provider_from_session`) <- dannyota/duolane, MIT, dannyota__duolane.md
- `crates/ullage-core/src/usage.rs` (`UsageWindowKind, MeasurementUnit, UsageWindow`) <- dualface/ullage-cli, MIT, dualface__ullage-cli.md
- `src/ask.rs` (`DivergenceReport`) <- kennykankush/constant, MIT, kennykankush__constant.md
- `src/delegation.rs` (`DelegationPacket`) <- leeguooooo/chatgpt-use, MIT, leeguooooo__chatgpt-use.md
- `crates/kaeso-testkit/src/mock_provider.rs` (`MockProvider, Gate, Received`) <- logicplanes/kaeso, MIT, logicplanes__kaeso.md
- `crates/kaeso-server/src/platform/usage_cost.rs` (`ProjectUsageCost, update_project`) <- logicplanes/kaeso, MIT, logicplanes__kaeso.md
- `src/pricing/provider.rs` (`fetch_litellm_raw`) <- majiayu000/ccstats, MIT, majiayu000__ccstats.md
- `crates/agent-core/src/delegation.rs` (`decide`) <- mateusz-szczyrzyca/team-agents, MIT, mateusz-szczyrzyca__team-agents.md
- `crates/agent-core/src/decide/assign/tier.rs` (`tier`) <- mateusz-szczyrzyca/team-agents, MIT, mateusz-szczyrzyca__team-agents.md
- `src/ask.rs` (`ask`) <- mh-mobile/diagwalk, Apache-2.0, mh-mobile__diagwalk.md
- `crates/opengateway/src/select.rs` (`select`) <- minocorp/opengateway, MIT, minocorp__opengateway.md
- `crates/octopus-ledger-store/src/durable_ledger.rs` (`try_append`) <- miuuyy/Octopus-SI-OS, MIT, miuuyy__Octopus-SI-OS.md
- `skills/chatgpt-query-research/agents/openai.yaml` (`display_name`) <- mooshee/chatgpt-search-query-mining, MIT, mooshee__chatgpt-search-query-mining.md
- `src/router.rs` (`router`) <- nicosuave/claudex, MIT, nicosuave__claudex.md
- `apps/control-plane/src/features/room_moderation_grants.rs` (`GrantBody`) <- rainyflash/agent-room, MIT, rainyflash__agent-room.md
- `src/billing.rs` (`Lot, credit_lot, debit, idempotency_key`) <- reseller-rs/reseller, MIT, reseller-rs__reseller.md
- `tasks.json` (`run_id, issued_at, company, known_programs, allowed`) <- technosystems3000-bot/propfxhub-data, SIN LICENCIA, technosystems3000-bot__propfxhub-data.md
- `crates/control-plane/src/autonomy.rs` (`autonomy`) <- wattetheria/wattetheria, AGPL-3.0, wattetheria__wattetheria.md
- `fixtures/mock_provider.rs` (`emit, event, main`) <- xpeed-sh/extension-codex, MIT, xpeed-sh__extension-codex.md

### `rust-core/src/tool_policy.rs` (24 candidatos)

- `crates/agent-run-adapters/src/command_policy.rs` (`validate_denied_commands / materialize_refusal_commands / REFUSAL`) <- DKotsyuba/agent-run, MIT, DKotsyuba__agent-run.md
- `design/spec/permissions.md` (`permissions`) <- JohanSardar/apple-bridge, MIT, JohanSardar__apple-bridge.md
- `crates/relay-cli/src/approvals.rs` (`Scope, SessionAllowances, parse_answer`) <- Peter5235252/relay, MIT, Peter5235252__relay.md
- `crates/core/src/command.rs` (`Ops`) <- SeanShaffer88/PromptForgeLocal, MIT, SeanShaffer88__PromptForgeLocal.md
- `crates/runner/src/policy.rs` (`policy`) <- SirJul1337/Lanely, MIT, SirJul1337__Lanely.md
- `crates/watch-core/src/policy.rs` (`PolicyCatalog`) <- anyun-hy/agent-watch, Apache-2.0, anyun-hy__agent-watch.md
- `src/pathrules.rs` (`pathrules`) <- baoengineer/byom, MIT, baoengineer__byom.md
- `crates/autospec-core/tests/agent_role_policy.rs` (`TOOLS_SNAPSHOT, spec_for, planner_and_reviewer_policies_omit_edit_and_write`) <- berlinguyinca/autospec, MIT, berlinguyinca__autospec.md
- `src-tauri/src/mac_lock.rs` (`observe_screen_lock`) <- byLemonhaze/pre-drink, MIT, byLemonhaze__pre-drink.md
- `crates/cli/src/computer/fence.rs` (`fence`) <- glave-ai/glave, Apache-2.0, glave-ai__glave.md
- `src-tauri/src/host_perimeter/mod.rs` (`main_webview_only`) <- gnoviawan/troupe, MIT, gnoviawan__troupe.md
- `src/main.rs` (`normalize_tools_for_codex`) <- mabean/codex-api-gateway, MIT, mabean__codex-api-gateway.md
- `crates/octopus-tool-registry/src/schema_narrowing.rs` (`args_schema_narrows`) <- miuuyy/Octopus-SI-OS, MIT, miuuyy__Octopus-SI-OS.md
- `protocol/codex-guardian/policy.md` (`Tenant Risk Taxonomy`) <- nicosuave/claudex, MIT, nicosuave__claudex.md
- `app/src-tauri/src/admitting.rs` (`admitting_grant`) <- rgdevment/Tisty, AGPL-3.0, rgdevment__Tisty.md
- `crates/tisty-core/src/agents/gate.rs` (`gate`) <- rgdevment/Tisty, AGPL-3.0, rgdevment__Tisty.md
- `apps/desktop/src-tauri/migrations/0013_tool_approval_memory.sql` (`tool_approval_memory`) <- runningpixels/conduit, AGPL-3.0, runningpixels__conduit.md
- `src/engine.rs` (`PROTECT`) <- sahme209/distill, MIT, sahme209__distill.md
- `crates/gathr/migrations/0018_check_approvals.sql` (`project_check_allowed`) <- tcurtsinger/Gathr, MIT/Apache, tcurtsinger__Gathr.md
- `gateway/src/bin/device.rs` (`ALLOWED`) <- tishriclarin/remote-workspace, MIT, tishriclarin__remote-workspace.md
- `crates/codex_harness/src/permissions.rs` (`permissions`) <- uxsoft/girard-rs, Apache-2.0, uxsoft__girard-rs.md
- `extension/artifact-capture-gate.js` (`ALLOWED_FIELDS`) <- whshang/herdr-mcp, MIT, whshang__herdr-mcp.md
- `crates/protocol/src/config.rs` (`normalize_tool_profile, deserialize_tool_profile, RETIRED_COMPAT_PROFILE`) <- xwfe/gld, Apache-2.0, xwfe__gld.md
- `crates/bionichat-core/src/policy.rs` (`key, decision`) <- youssefvdel/bionichat, AGPL-3.0, youssefvdel__bionichat.md

### `rust-core/src/quota_guard.rs` (23 candidatos)

- `crates/baguette-core/src/budget.rs` (`Caps / CapCheck / effective_cap`) <- AAnakinJ/baguette, source-available, AAnakinJ__baguette.md
- `src/quota_antigravity.rs` (`CACHE_TTL`) <- CoolLoong/9router-rs, MIT, CoolLoong__9router-rs.md
- `src/banked_resets/ledger.rs` (`ledger`) <- DigitalPals/Fusebox, MIT, DigitalPals__Fusebox.md
- `launcher/rayoflight/src/bgcheck.rs` (`hello`) <- HolyLightRU/HolyZapret, GPL-3.0, HolyLightRU__HolyZapret.md
- `albert-core/src/cogitator/child/launch/budget.rs` (`budget [presupuesto en el lanzamiento]`) <- LamantinAI/albert, source-available, LamantinAI__albert.md
- `src/gate.rs` (`Window / RateLimits::from_value`) <- Rigel-Prometheus/auto-resume-for-codex, MIT, Rigel-Prometheus__auto-resume-for-codex.md
- `macos/Sources/AuthManager/CodexQueue.swift` (`AccountDirectory.relayOrder`) <- WUXM5/AuthBaton, MIT, WUXM5__AuthBaton.md
- `macos/Sources/AuthManager/CodexQueue.swift` (`AccountDirectory.switchBack`) <- WUXM5/AuthBaton, MIT, WUXM5__AuthBaton.md
- `src/providers/claude.rs` (`UsageData / RateLimits / parse_helper_output`) <- avensolutions/ai-allowance, MIT, avensolutions__ai-allowance.md
- `tests/fixtures/codex_ratelimits_multi.json` (`fixture de respuesta real de cuota`) <- avensolutions/ai-allowance, MIT, avensolutions__ai-allowance.md
- `src-tauri/usage-core/src/claude.rs` (`window_percent`) <- c4nng/ai-usage-widget, MIT, c4nng__ai-usage-widget.md
- `crates/translation-lsp/src/lsp/server/scheduler.rs` (`scheduler`) <- hwtnb/translation-lsp, MIT, hwtnb__translation-lsp.md
- `src-tauri/src/providers/mod.rs` (`mod`) <- jiru-labs/llm-usage-overlay, MIT, jiru-labs__llm-usage-overlay.md
- `crates/cockpit-core/src/models/quota.rs` (`modelos de cuota por proveedor`) <- minhdn-del/dnminh-ai-workspace, source-available, minhdn-del__dnminh-ai-workspace.md
- `crates/opengateway/src/provider/refresh.rs` (`refresh`) <- minocorp/opengateway, MIT, minocorp__opengateway.md
- `crates/amux-core/src/limits.rs` (`ExecutionLimits`) <- mixpeek/amux, MIT, mixpeek__amux.md
- `src/providers/balances.rs` (`run_balance_refresh / SessionLocks`) <- mizaawa/ZakoProxyCLI, MIT, mizaawa__ZakoProxyCLI.md
- `src/utils/tokens/encodings.ts` (`encodings`) <- ourongxing/chatgpt-vercel, MIT, ourongxing__chatgpt-vercel.md
- `crates/ai-usage-core/src/aggregation/blocks.rs` (`replay_blocks_from_state`) <- tacogips/ai-usage-gauge, MIT, tacogips__ai-usage-gauge.md
- `src/autostart.rs` (`enabled_as`) <- toshiotomikawa/AgentUsage, MIT, toshiotomikawa__AgentUsage.md
- `crates/openchef-api/src/quota.rs` (`PoolQuota / QuotaResult`) <- ugurboz/openchef, Apache-2.0, ugurboz__openchef.md
- `src-tauri/src/models.rs` (`QuotaWindow`) <- vezlin1/SwitchAI-Account-Manager, MIT, vezlin1__SwitchAI-Account-Manager.md
- `rust/execution/src/admission.rs` (`KeyPolicy / KeyLimits`) <- ximatai/codexone, MIT, ximatai__codexone.md

### `rust-core/src/llm_gateway.rs` (21 candidatos)

- `crates/gateway-model-resolver-rs/src/port.rs` (`resolve_provider_alias`) <- CoolLoong/9router-rs, MIT, CoolLoong__9router-rs.md
- `src/stream_limits.rs` (`stream_limits`) <- DigitalPals/Fusebox, MIT, DigitalPals__Fusebox.md
- `crates/companion-proxy/src/routes/tee.rs` (`DEFAULT_MAX_JSON_TEE_BYTES, UsageOrigin, provider`) <- Jacksunwei/agy-companion, Apache-2.0, Jacksunwei__agy-companion.md
- `src/protocol/sse.rs` (`capa SSE`) <- Joey-Kot/Codex-Pass, MIT, Joey-Kot__Codex-Pass.md
- `rust/optimizer_core.rs` (`MIN_RECENT, DEFAULT_WINDOW, DEFAULT_BATCH`) <- MarsLuay/chatgpt-queue-optimizer, MIT, MarsLuay__chatgpt-queue-optimizer.md
- `app/scripts/appimage-media-probe.c` (`title_changed`) <- MelonSmasher/noli, MIT, MelonSmasher__noli.md
- `crates/relay-engine/src/agent.rs` (`prepare_request_compacting, compaction_limits`) <- Peter5235252/relay, MIT, Peter5235252__relay.md
- `src/revChatGPT/utils.py` (`create_session`) <- acheong08/ChatGPT, GPL-3.0, acheong08__ChatGPT.md
- `src/assistant_provider.rs` (`SandboxPolicy`) <- ayushjainr/pikamux, MIT, ayushjainr__pikamux.md
- `src/routes.rs` (`routes`) <- baoengineer/byom, MIT, baoengineer__byom.md
- `examples/curl.sh` (`data, design, fg, dots, eyes, bg, margin`) <- eventpics/qr-code-api, MIT, eventpics__qr-code-api.md
- `src-tauri/src/services/ai/provider.rs` (`StreamChunk, ToolCallEvent`) <- filip-cudny/promptheus, MIT, filip-cudny__promptheus.md
- `apps/rune/crates/client/src/ledger.rs` (`Ledger<K>`) <- gnoviawan/troupe, MIT, gnoviawan__troupe.md
- `src/adapter/adapters/anthropic/adapter_shared.rs` (`base compartida de familia`) <- jeremychone/rust-genai, MIT/Apache, jeremychone__rust-genai.md
- `src-tauri/crates/aidog_adapter/src/converter/mod.rs` (`convert_request / convert_response / parse_sse`) <- lazygophers/aidog, AGPL-3.0, lazygophers__aidog.md
- `crates/opengateway/src/forward.rs` (`forward`) <- minocorp/opengateway, MIT, minocorp__opengateway.md
- `src/backend.rs` (`backend`) <- nicosuave/claudex, MIT, nicosuave__claudex.md
- `src/translate.rs` (`normalize_request, ToolMap, sanitize_replayed_history, EventRewriter`) <- oxstack/ox, SIN LICENCIA, oxstack__ox.md
- `src/bridge/failover.rs` (`criterio de failover solo por cuota`) <- treeleaves30760/all-code, MIT, treeleaves30760__all-code.md
- `crates/cliproxy/tests/fixtures/discovery_go_packets.json` (`corpus de paridad`) <- vayungodara/cliproxy-rs, MIT, vayungodara__cliproxy-rs.md
- `src/providers.rs` (`retryable_retrieval, ProviderError`) <- yungSNAT/Alcuin, Apache-2.0, yungSNAT__Alcuin.md

### `rust-core/src/task_scheduler.rs` (19 candidatos)

- `src/session.rs` (`Session, SessionLease, TerminalDelivery`) <- CeraCharlesCC/chatgpt-exec-mcp, Apache-2.0, CeraCharlesCC__chatgpt-exec-mcp.md
- `src/agent_pool.rs` (`AgentPoolStore, DEFAULT_TTL_MS`) <- CeraCharlesCC/chatgpt-exec-mcp, Apache-2.0, CeraCharlesCC__chatgpt-exec-mcp.md
- `src-tauri/src/codex_stream/session.rs` (`Params, State, End, run`) <- DailyXplorer/Murmur, MIT, DailyXplorer__Murmur.md
- `src/collaboration.rs` (`ProjectStore, MAX_BLOB, MAX_TASKS`) <- Iris86901/better-dot-net, SIN LICENCIA, Iris86901__better-dot-net.md
- `crates/store/src/tasks.rs` (`TaskPatch, TaskHistoryEntry, TaskFilter`) <- JoseLuizjl/AgentRunner, MIT, JoseLuizjl__AgentRunner.md
- `apps/cli/src/commands/task.rs` (`parse_fields, readiness_label, render_view`) <- JoseLuizjl/AgentRunner, MIT, JoseLuizjl__AgentRunner.md
- `rust/queue_schema.rs` (`ABI, DurableField, DURABLE_FIELDS`) <- MarsLuay/chatgpt-queue-optimizer, MIT, MarsLuay__chatgpt-queue-optimizer.md
- `rust/background_controller.rs` (`confirmacion de respuesta y politica de checkpoint`) <- MarsLuay/chatgpt-queue-optimizer, MIT, MarsLuay__chatgpt-queue-optimizer.md
- `rust/background_schedule.rs` (`cpo_background_schedule_guard`) <- MarsLuay/chatgpt-queue-optimizer, MIT, MarsLuay__chatgpt-queue-optimizer.md
- `src/scheduler.rs` (`Scheduler::tick / STALE_QUEUEING_SECS / RESET_MARGIN_MIN`) <- Rigel-Prometheus/auto-resume-for-codex, MIT, Rigel-Prometheus__auto-resume-for-codex.md
- `crates/runner/src/deploy.rs` (`deploy`) <- SirJul1337/Lanely, MIT, SirJul1337__Lanely.md
- `src/claim.rs` (`Claim, Busy, PHASE, SETTLED`) <- WiggidyW/diverge-cc-unofficial, MIT, WiggidyW__diverge-cc-unofficial.md
- `crates/shell/src/layout_store.rs` (`save_patch, flush_now, PENDING`) <- dykamino-coder/gpui-kamin-ide, SIN LICENCIA, dykamino-coder__gpui-kamin-ide.md
- `src/http/lock.ts` (`LockManager`) <- fsmiamoto/reagent, SIN LICENCIA, fsmiamoto__reagent.md
- `src/db.rs` (`close_interrupted_requests, balance`) <- reseller-rs/reseller, MIT, reseller-rs__reseller.md
- `src/research/agent.rs` (`MAX_RUN_RESTARTS, RESTART_DELAY_SECS`) <- sbharga/rsc, MIT/Apache, sbharga__rsc.md
- `src/collectors/t3_state.rs` (`T3Reducer, run_event_title`) <- soramikan/events-bridge, SIN LICENCIA, soramikan__events-bridge.md
- `runs/20261203T204901-hyrotrader.json` (`status, summary, changes, conflicts, site_check`) <- technosystems3000-bot/propfxhub-data, SIN LICENCIA, technosystems3000-bot__propfxhub-data.md
- `src/settings/store.rs` (`queue, listen, PENDING`) <- vertopolkaLF/codex-minibar, Apache-2.0, vertopolkaLF__codex-minibar.md

### `rust-core/src/api_key.rs` (18 candidatos)

- `crates/bh-auth/src/fingerprint.rs` (`load_or_create`) <- BarryAllen53/barry-harness, MIT, BarryAllen53__barry-harness.md
- `src/inbound_auth.rs` (`require_auth`) <- FarisHijazi/cc-proxy, MIT, FarisHijazi__cc-proxy.md
- `src/auth.rs` (`AuthThrottle, COOKIE_TTL_SECS`) <- Iris86901/better-dot-net, SIN LICENCIA, Iris86901__better-dot-net.md
- `crates/companion-core/src/config.rs` (`ApiKeyPatch, ProxyConfigPatch, ConfigPatch`) <- Jacksunwei/agy-companion, Apache-2.0, Jacksunwei__agy-companion.md
- `crates/companion-core/src/redaction.rs` (`RedactedConfig, mask_api_key, api_key_hint`) <- Jacksunwei/agy-companion, Apache-2.0, Jacksunwei__agy-companion.md
- `src/redaction.rs` (`redact_api_key_query_params`) <- amxv/zodex, Apache-2.0, amxv__zodex.md
- `src-tauri/src/gpt.rs` (`read_auto_credentials, parse_auth_json, PROBE_CACHE`) <- anyang1991/monitor_plus, MIT, anyang1991__monitor_plus.md
- `runtime/src/llm.rs` (`is_loopback`) <- beskvladimir-create/deskhatch, MIT, beskvladimir-create__deskhatch.md
- `src/claude_accounts/store.rs` (`check_acl, checked_child, private_read, lock_profile`) <- dannyota/duolane, MIT, dannyota__duolane.md
- `crates/ullage-cli/src/config.rs` (`CONFIG_VERSION, CredentialsSettings`) <- dualface/ullage-cli, MIT, dualface__ullage-cli.md
- `src-tauri/src/security/credentials.rs` (`CredentialStore, dpapi_protect`) <- hytztrk-ux/AI-PULSE, MIT, hytztrk-ux__AI-PULSE.md
- `crates/pidge-mcp/src/config.rs` (`SecretsBackend, PrefsBackend, ActivityBackend`) <- mklab-se/pidge, MIT, mklab-se__pidge.md
- `src/provider.rs` (`looks_like_credential, usable_key, MAX_AMBIGUOUS_ALIASES`) <- oxstack/ox, SIN LICENCIA, oxstack__ox.md
- `src/auth.rs` (`due / can_use_current / expiring`) <- postbiancheng/halo-codex, AGPL-3.0, postbiancheng__halo-codex.md
- `src/providers/codex/auth/token_store.rs` (`CodexTokenStore / save_auth / load_auth`) <- raine/claude-code-proxy, MIT, raine__claude-code-proxy.md
- `src-tauri/src/commands.rs` (`start_oauth_login, poll_oauth_login, submit_oauth_callback`) <- skyline-e/Local-AI-Route, MIT, skyline-e__Local-AI-Route.md
- `src/providers/openrouter.rs` (`AccountSecretChange, AccountSecretRollback, apply_account_secret_changes`) <- vertopolkaLF/codex-minibar, Apache-2.0, vertopolkaLF__codex-minibar.md
- `rust/execution/src/admission.rs` (`authenticate / checked_key`) <- ximatai/codexone, MIT, ximatai__codexone.md

### `rust-core/src/board.rs` (18 candidatos)

- `src/re_agent/backend/exports.py` (`AnalysisArtifact`) <- Dryxio/reagent, MIT, Dryxio__reagent.md
- `cas-cli/src/gates/declarations.rs` (`GateDeclaration`) <- Richards-LLC/cassy, Apache-2.0, Richards-LLC__cassy.md
- `crates/clio-store/src/sqlite_memory.rs` (`map_item_columns`) <- agentmemoir/clio, Apache-2.0, agentmemoir__clio.md
- `src/ledger/fold.rs` (`fold`) <- andreyk0/conn, MIT, andreyk0__conn.md
- `src/reviews/journal.rs` (`journal`) <- andreyk0/conn, MIT, andreyk0__conn.md
- `problems.json` (`problems`) <- dangodaniel80-web/triple-m, MIT, dangodaniel80-web__triple-m.md
- `crates/triple-m-core/src/capabilities.rs` (`capabilities`) <- dangodaniel80-web/triple-m, MIT, dangodaniel80-web__triple-m.md
- `app/src/lib/layout/tree.ts` (`árbol de paneles`) <- faburry23/ccboard, MIT, faburry23__ccboard.md
- `src/main.rs` (`dump`) <- haruka-7/ccmiru, GPL-3.0, haruka-7__ccmiru.md
- `apps/native/src/diff/comments.rs` (`comments`) <- josippapez/Wings, MIT, josippapez__Wings.md
- `src/canvas.rs` (`CELLS`) <- mh-mobile/diagwalk, Apache-2.0, mh-mobile__diagwalk.md
- `apps/server/src/orchestration-v2/http.ts` (`OrchestrationProjectShell`) <- pingdotgg/t3code, MIT, pingdotgg__t3code.md
- `tools/capacity.py` (`evaluate_gate`) <- rainyflash/agent-room, MIT, rainyflash__agent-room.md
- `crates/tisty-cli/src/mcp/brain/search.rs` (`search`) <- rgdevment/Tisty, AGPL-3.0, rgdevment__Tisty.md
- `crates/ai-usage-core/src/aggregation/merge.rs` (`availability_reason`) <- tacogips/ai-usage-gauge, MIT, tacogips__ai-usage-gauge.md
- `app/src-tauri/src/agent_tools/graph.rs` (`PaperGraphTool`) <- varun29ankuS/shodhRAG, Apache-2.0, varun29ankuS__shodhRAG.md
- `crates/cliproxy/src/tui/golden.rs` (`render / tabs_render_like_go`) <- vayungodara/cliproxy-rs, MIT, vayungodara__cliproxy-rs.md
- `crates/control-plane/src/routes/board_target.rs` (`resolve_board_target`) <- wattetheria/wattetheria, AGPL-3.0, wattetheria__wattetheria.md

### `rust-core/src/provider_catalog.rs` (16 candidatos)

- `src-tauri/src/commands/smart_router_commands.rs` (`get_smart_router_config`) <- 177911-juling/Juling-Router, Apache-2.0, 177911-juling__Juling-Router.md
- `crates/provider-capabilities-rs/src/api.rs` (`model_capabilities`) <- CoolLoong/9router-rs, MIT, CoolLoong__9router-rs.md
- `src/config.ts` (`VALID_MODES`) <- Pancakecreates/AI-Proxy, source-available, Pancakecreates__AI-Proxy.md
- `src-tauri/usage-core/src/codex.rs` (`windows`) <- c4nng/ai-usage-widget, MIT, c4nng__ai-usage-widget.md
- `crates/config/src/provider_config_keys.rs` (`ProviderConfigField, set_provider_config_value`) <- codewhale-hq/Codewhale, MIT, codewhale-hq__Codewhale.md
- `src/providers/wire.rs` (`completion_message`) <- dylanmaniatakes/OpenDex, MIT, dylanmaniatakes__OpenDex.md
- `src/agent/provider/entity/agent_provider.rs` (`AgentProvider, AgentProviderInfo`) <- etkecc/baibot, AGPL-3.0, etkecc__baibot.md
- `src/adapter/adapter_kind.rs` (`AdapterKind`) <- jeremychone/rust-genai, MIT/Apache, jeremychone__rust-genai.md
- `src/adapter/adapter_kind.rs` (`adapter_kind_str_maps`) <- jeremychone/rust-genai, MIT/Apache, jeremychone__rust-genai.md
- `src-tauri/crates/aidog_adapter/src/platform/trait_def.rs` (`PlatformAdapter`) <- lazygophers/aidog, AGPL-3.0, lazygophers__aidog.md
- `src-tauri/crates/aidog_adapter/src/platform/registry.rs` (`adapter_for`) <- lazygophers/aidog, AGPL-3.0, lazygophers__aidog.md
- `crates/pidge-core/src/provider.rs` (`MailItem, SearchQuery`) <- mklab-se/pidge, MIT, mklab-se__pidge.md
- `src/auth.rs` (`Credential`) <- oneness/OneLoop, MIT, oneness__OneLoop.md
- `crates/okapi-gateway/src/routing_prefs.rs` (`RoutingPrefs / MaxPrice / parse`) <- qiaojinxia/okapi, AGPL-3.0, qiaojinxia__okapi.md
- `src/config/providers.rs` (`Budget, Provider, RESERVED_HEADERS`) <- reseller-rs/reseller, MIT, reseller-rs__reseller.md
- `src/config.rs` (`ProvidersConfig, ChatGptConfig, CopilotConfig`) <- sstpnk/agent-limit-monitor, MIT, sstpnk__agent-limit-monitor.md

### `rust-core/src/agent_digest.rs` (16 candidatos)

- `mj-build-id/build.rs` (`git_revision`) <- BrokkAi/mjolnir, GPL-3.0, BrokkAi__mjolnir.md
- `src/pipeline/dedup.rs` (`jaccard`) <- LOUST-PRO/LLMmempipe, Apache-2.0, LOUST-PRO__LLMmempipe.md
- `src/claude_quota.rs` (`DISPLAY_MAX_AGE_SECONDS, capture`) <- ayushjainr/pikamux, MIT, ayushjainr__pikamux.md
- `src/monitor/store.rs` (`MonitorStore, update_token_count`) <- dannyota/duolane, MIT, dannyota__duolane.md
- `src/ootk/report.py` (`MAPPING_LABEL / MAPPING_NOTE`) <- hampshirecottage-ai/ootk-thoth-engine, MIT, hampshirecottage-ai__ootk-thoth-engine.md
- `src-tauri/src/providers/adapters_mvp.rs` (`parse_codex_jsonl_lines, parse_claude_jsonl_usage`) <- hytztrk-ux/AI-PULSE, MIT, hytztrk-ux__AI-PULSE.md
- `src/tokenize.rs` (`index_text, match_query, snippet`) <- leotyndale/chat-memory-mcp, MIT, leotyndale__chat-memory-mcp.md
- `src/output/quota.rs` (`output_quota_json, output_quota_csv`) <- majiayu000/ccstats, MIT, majiayu000__ccstats.md
- `src/graph.rs` (`reach`) <- mh-mobile/diagwalk, Apache-2.0, mh-mobile__diagwalk.md
- `src/profiles.rs` (`Profile / ProfileTemplate / automatic_template / model_family`) <- mizaawa/ZakoProxyCLI, MIT, mizaawa__ZakoProxyCLI.md
- `crates/code2prompt-core/src/analysis.rs` (`TokenMapEntry`) <- mufeedvh/code2prompt, MIT, mufeedvh__code2prompt.md
- `src/lib.rs` (`Options`) <- ngirard/chatgpt-conversation-to-typst, MIT, ngirard__chatgpt-conversation-to-typst.md
- `src/providers/codex/count_tokens.rs` (`conteo de tokens del upstream`) <- raine/claude-code-proxy, MIT, raine__claude-code-proxy.md
- `src/chatgpt/ipc.rs` (`Decoder, apply_patches, MAX_FRAME`) <- star-whisper9/codex-status-light, SIN LICENCIA, star-whisper9__codex-status-light.md
- `crates/openchef-api/schema/report.schema.json` (`esquema JSON del informe de run`) <- ugurboz/openchef, Apache-2.0, ugurboz__openchef.md
- `src/usage.rs` (`FileDelta, scan_file_delta, RollupBuilder`) <- vertopolkaLF/codex-minibar, Apache-2.0, vertopolkaLF__codex-minibar.md

### `rust-core/src/skills.rs` (16 candidatos)

- `crates/cardinal/src/main.rs` (`Command`) <- Electron-libre/cardinal, MIT, Electron-libre__cardinal.md
- `docs/configuration.md` (`ficheros de instruccion jerarquicos con imports @path`) <- KarpelesLab/atelier, MIT, KarpelesLab__atelier.md
- `index.html` (`render`) <- RokhenDEV/auklab, MIT, RokhenDEV__auklab.md
- `crates/core/src/indexer.rs` (`scan_dedupes_and_marks_stale`) <- SeanShaffer88/PromptForgeLocal, MIT, SeanShaffer88__PromptForgeLocal.md
- `crates/clio/src/agent_harness.rs` (`remove_argv`) <- agentmemoir/clio, Apache-2.0, agentmemoir__clio.md
- `src/skill.rs` (`skill`) <- baoengineer/byom, MIT, baoengineer__byom.md
- `scripts/check_content.py` (`frontmatter_versions`) <- bobmatnyc/trusty-tools, MIT, bobmatnyc__trusty-tools.md
- `core/crates/ployz-agent-tools/src/docs/split.rs` (`split / resolve_links / Section`) <- getployz/ployz, AGPL-3.0, getployz__ployz.md
- `core/crates/ployz-agent-tools/src/docs.rs` (`Docs::search / Lookup`) <- getployz/ployz, AGPL-3.0, getployz__ployz.md
- `.claude/skills/verify-volume-delete/SKILL.md` (`skill de verificación por evento`) <- getployz/ployz, AGPL-3.0, getployz__ployz.md
- `src/install.rs` (`install_state`) <- grimoire-rs/grimoire, Apache-2.0, grimoire-rs__grimoire.md
- `.claude-plugin/marketplace.json` (`distribución como plugin`) <- hazemdawahi/fewer, Apache-2.0, hazemdawahi__fewer.md
- `docs/for-llm/api-reference-for-llm.md` (`referencia de API para LLM`) <- jeremychone/rust-genai, MIT/Apache, jeremychone__rust-genai.md
- `src/app.rs` (`App`) <- kevinquillen/auryn, MIT, kevinquillen__auryn.md
- `skills/chatgpt-query-research/SKILL.md` (`chatgpt-query-research`) <- mooshee/chatgpt-search-query-mining, MIT, mooshee__chatgpt-search-query-mining.md
- `.agents/skills/domain-modeling/GLOSSARY-FORMAT.md` (`GLOSSARY.md Format`) <- roundup-app/roundup, MIT, roundup-app__roundup.md

### `rust-core/src/mcp_server.rs` (15 candidatos)

- `src-tauri/tests/mcp_stdio.rs` (`WAIT, KillOnDrop, drop`) <- DailyXplorer/Murmur, MIT, DailyXplorer__Murmur.md
- `src/adapters/api/executors.rs` (`available_executors`) <- IndexFlowing/AgentBridge, MIT, IndexFlowing__AgentBridge.md
- `contracts/golden/mcp-surface.json` (`full_agent_with_one_scope`) <- JohanSardar/apple-bridge, MIT, JohanSardar__apple-bridge.md
- `grok-bot-unofficial-tool/src/mcp.rs` (`Server / ServerHandler / call_tool`) <- WiggidyW/diverge-grok-bot-unofficial, MIT, WiggidyW__diverge-grok-bot-unofficial.md
- `src-tauri/src/sharing.rs` (`sharing`) <- byLemonhaze/pre-drink, MIT, byLemonhaze__pre-drink.md
- `src-tauri/src/privacy.rs` (`privacy`) <- byLemonhaze/pre-drink, MIT, byLemonhaze__pre-drink.md
- `examples/mcp.json` (`mcpServers`) <- eventpics/qr-code-api, MIT, eventpics__qr-code-api.md
- `apps/pickaxe-cli/src/main.rs` (`deep_for_run`) <- goldrusher9009-sketch/PickAxe, MIT/Apache, goldrusher9009-sketch__PickAxe.md
- `src/mcp_cmd.rs` (`handle, SUPPORTED_PROTOCOL_VERSIONS`) <- majiayu000/ccstats, MIT, majiayu000__ccstats.md
- `packages/mergelight/src/mcp/code-server.ts` (`realRoots`) <- mergelightai/mergelight, source-available, mergelightai__mergelight.md
- `server/src/mcp.rs` (`built_in_tool_catalog`) <- r33drichards/mcp-js, AGPL-3.0, r33drichards__mcp-js.md
- `crates/tisty-cli/src/mcp.rs` (`vetted`) <- rgdevment/Tisty, AGPL-3.0, rgdevment__Tisty.md
- `docs/extension-interface.md` (`extension-interface`) <- roundup-app/roundup, MIT, roundup-app__roundup.md
- `crates/bionichat-core/src/hub.rs` (`Hub, EventSink, ActivityEntry`) <- youssefvdel/bionichat, AGPL-3.0, youssefvdel__bionichat.md
- `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`GrantRequest [deny_unknown_fields]`) <- yyjeqhc/webcodex, Apache-2.0, yyjeqhc__webcodex.md

### `rust-core/src/capability.rs` (12 candidatos)

- `onyx-core/src/conformance/graph.rs` (`registry`) <- 4brewebs/OnYX, Apache-2.0, 4brewebs__OnYX.md
- `core/crates/leyline-core/src/schema.rs` (`Schema, SCHEMA_V0, ErrorKind`) <- Hax-0x0F/leyline, GPL-3.0, Hax-0x0F__leyline.md
- `crates/core/src/config.rs` (`DEFAULT_TIMEOUT_MS, DEFAULT_MAX_PAYLOAD_BYTES`) <- SourceShift/rahyab, MIT/Apache, SourceShift__rahyab.md
- `.agents/skills/rust-skills/rules/api-typestate.md` (`regla api-typestate`) <- alexandru/crumbs, AGPL-3.0, alexandru__crumbs.md
- `src-tauri/src/tibo.rs` (`reconcile, AnnouncementConfirmation`) <- anyang1991/monitor_plus, MIT, anyang1991__monitor_plus.md
- `runtime/src/manifest.rs` (`Manifest`) <- beskvladimir-create/deskhatch, MIT, beskvladimir-create__deskhatch.md
- `crates/config/src/config_store.rs` (`parse_config_toml_with_receipt, config_toml_error_location`) <- codewhale-hq/Codewhale, MIT, codewhale-hq__Codewhale.md
- `src/strings/global_config.rs` (`no_permissions_to_administrate, not_allowed_to_use_agent_in_global_config, global_config_lacks_specific_agent_for_purpose`) <- etkecc/baibot, AGPL-3.0, etkecc__baibot.md
- `src/strings/room_config.rs` (`room_not_configured_with_specific_agent_for_purpose, configured_to_use_agent_for_purpose, configures_agent_for_purpose_but_does_not_exist`) <- etkecc/baibot, AGPL-3.0, etkecc__baibot.md
- `crates/kaeso-core/src/provider.rs` (`RerankEgress, ImagesEgress, NativeDialect, ModelRoute`) <- logicplanes/kaeso, MIT, logicplanes__kaeso.md
- `src/config.rs` (`MAX_WEBHOOK_BODY_BYTES, EventDisposition`) <- soramikan/events-bridge, SIN LICENCIA, soramikan__events-bridge.md
- `src/session_tools.rs` (`MINIMUM_RUNTIME, supports_runtime, definitions`) <- xpeed-sh/extension-codex, MIT, xpeed-sh__extension-codex.md

### `rust-core/src/agent_loop.rs` (11 candidatos)

- `crates/baguette-core/src/engine/grill.rs` (`preguntas que cambian el resultado`) <- AAnakinJ/baguette, source-available, AAnakinJ__baguette.md
- `src/cleanup.rs` (`DEADLINE`) <- DysonFabienSun/dflow-dictation, MIT, DysonFabienSun__dflow-dictation.md
- `src/agent/prompt.rs` (`system_message / turn_block / gather_turn_context / next_request`) <- KarpelesLab/atelier, MIT, KarpelesLab__atelier.md
- `codex-switch-app/src-tauri/src/login-transition.js` (`esperar a que los ficheros se estabilicen`) <- Tinkerzyx/Codex-Switch, MIT, Tinkerzyx__Codex-Switch.md
- `grok-bot-unofficial-agent/src/convert.rs` (`emision de chunks con peticion de vuelta`) <- WiggidyW/diverge-grok-bot-unofficial, MIT, WiggidyW__diverge-grok-bot-unofficial.md
- `src/context.rs` (`context`) <- dylanmaniatakes/OpenDex, MIT, dylanmaniatakes__OpenDex.md
- `src/ootk/shuffle.py` (`operation_number`) <- hampshirecottage-ai/ootk-thoth-engine, MIT, hampshirecottage-ai__ootk-thoth-engine.md
- `crates/translation-lsp/src/lsp/document/history.rs` (`history`) <- hwtnb/translation-lsp, MIT, hwtnb__translation-lsp.md
- `src/store.ts` (`store`) <- ourongxing/chatgpt-vercel, MIT, ourongxing__chatgpt-vercel.md
- `helpers/omni_blocks.py` (`asks_person`) <- wandernb/omniterm, GPL-3.0, wandernb__omniterm.md
- `extension/binding-core.js` (`wake`) <- whshang/herdr-mcp, MIT, whshang__herdr-mcp.md

### `rust-core/src/agent_core.rs` (11 candidatos)

- `mj-checkpoint/src/checkpoint.rs` (`NativeCheckpointState`) <- BrokkAi/mjolnir, GPL-3.0, BrokkAi__mjolnir.md
- `src/adapters/api.rs` (`ApiState`) <- IndexFlowing/AgentBridge, MIT, IndexFlowing__AgentBridge.md
- `apps/cli/src/commands/plan.rs` (`bootstrap, MAX_PROMPT_CHARS`) <- JoseLuizjl/AgentRunner, MIT, JoseLuizjl__AgentRunner.md
- `crates/clio-admission/src/decision.rs` (`Candidate`) <- agentmemoir/clio, Apache-2.0, agentmemoir__clio.md
- `src/invocation.rs` (`InvocationContext`) <- amxv/zodex, Apache-2.0, amxv__zodex.md
- `crates/engine/src/turn_route_plan.rs` (`plan_turn_route, PlannedTurnRoute`) <- codewhale-hq/Codewhale, MIT, codewhale-hq__Codewhale.md
- `src/http/facade.ts` (`ApiFacade, createApiFacade`) <- fsmiamoto/reagent, SIN LICENCIA, fsmiamoto__reagent.md
- `crates/codex-appserver/src/protocol.rs` (`parse_incoming`) <- fvortizjr/vega-harness, Apache-2.0, fvortizjr__vega-harness.md
- `crates/ai-agents-disambiguation/src/config.rs` (`MaxAttemptsAction, ClarificationStyle, SkipCondition`) <- geminik23/ai-agents, MIT/Apache, geminik23__ai-agents.md
- `src/session_details.rs` (`report`) <- majiayu000/ccstats, MIT, majiayu000__ccstats.md
- `crates/adapters/edge/src/args.rs` (`budget`) <- n0ss4/grafta, MIT, n0ss4__grafta.md

### `rust-core/src/secretos.rs` (10 candidatos)

- `crates/agent-run-adapters/src/worker_scope.rs` (`scope_claude_worker_mcp / scope_opencode_worker_mcp / CODEX_SHELL_EXCLUDE`) <- DKotsyuba/agent-run, MIT, DKotsyuba__agent-run.md
- `src/auth.rs` (`AuthStorage`) <- FarisHijazi/cc-proxy, MIT, FarisHijazi__cc-proxy.md
- `app/src-tauri/src/logging.rs` (`strip_quoted`) <- HTMLGuyLLC/NoActually, MIT, HTMLGuyLLC__NoActually.md
- `crates/siwc/src/client/bundle.rs` (`check_bundle_envelope`) <- barnerylabs/siwc, MIT/Apache, barnerylabs__siwc.md
- `crates/cli/src/credentials/abilities.rs` (`abilities`) <- glave-ai/glave, Apache-2.0, glave-ai__glave.md
- `crates/cli/src/credentials/renewing.rs` (`renewing`) <- glave-ai/glave, Apache-2.0, glave-ai__glave.md
- `crates/translation-lsp/src/providers/admission.rs` (`admission`) <- hwtnb/translation-lsp, MIT, hwtnb__translation-lsp.md
- `crates/backend-providers/src/vault/seal.rs` (`seal`) <- jush-ai/jush, Apache-2.0, jush-ai__jush.md
- `src/gateway.rs` (`RejectedCredential`) <- lkjsxc/lkjyolo, Apache-2.0, lkjsxc__lkjyolo.md
- `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`read_user_token`) <- yyjeqhc/webcodex, Apache-2.0, yyjeqhc__webcodex.md

### `rust-core/src/telemetria.rs` (10 candidatos)

- `crates/sources/src/lib.rs` (`SourceTurn`) <- HTMLGuyLLC/NoActually, MIT, HTMLGuyLLC__NoActually.md
- `crates/agent/src/health.rs` (`CHAIN_EVERY`) <- JiachengWu591/anchor, MIT, JiachengWu591__anchor.md
- `src/proxy/audit.rs` (`Audit::begin / capture / terminal_outcome`) <- Joey-Kot/Codex-Pass, MIT, Joey-Kot__Codex-Pass.md
- `src/state.rs` (`QuotaWindow / remaining_percent / Pace / STALE_AFTER_SECS`) <- avensolutions/ai-allowance, MIT, avensolutions__ai-allowance.md
- `docs/SECURITY.md` (`comando ccboard audit con rutas reales`) <- faburry23/ccboard, MIT, faburry23__ccboard.md
- `bench/bench.py` (`arnés de benchmark [9 tareas x 12 repeticiones]`) <- hazemdawahi/fewer, Apache-2.0, hazemdawahi__fewer.md
- `bench/results/<host>/facts.json` (`características de la máquina`) <- hazemdawahi/fewer, Apache-2.0, hazemdawahi__fewer.md
- `src/monitor.rs` (`MonitorStore / request_started / request_completed / Throughput`) <- raine/claude-code-proxy, MIT, raine__claude-code-proxy.md
- `bench/gate.sh / bench/claude-cache-replay.py` (`gate de benchmark con replay`) <- vayungodara/cliproxy-rs, MIT, vayungodara__cliproxy-rs.md
- `scripts/benchmark.py` (`medicion de RSS y CPU`) <- wenxig/alvin9999-sub, MIT, wenxig__alvin9999-sub.md

### `rust-core/src/provider_retry.rs` (10 candidatos)

- `crates/agent/src/exitguard.rs` (`NET_SETTLE`) <- JiachengWu591/anchor, MIT, JiachengWu591__anchor.md
- `src/acp-client.ts` (`TOOL_IDLE_FLOOR_MS`) <- Pancakecreates/AI-Proxy, source-available, Pancakecreates__AI-Proxy.md
- `crates/siwc/src/client/call.rs` (`call_cancellable`) <- barnerylabs/siwc, MIT/Apache, barnerylabs__siwc.md
- `packages/mergelight/src/providers/codex.ts` (`limitFrom`) <- mergelightai/mergelight, source-available, mergelightai__mergelight.md
- `crates/opengateway/src/provider/limit.rs` (`limit`) <- minocorp/opengateway, MIT, minocorp__opengateway.md
- `src/errors.rs` (`classify / retry / policy / advice`) <- postbiancheng/halo-codex, AGPL-3.0, postbiancheng__halo-codex.md
- `crates/okapi-gateway/src/chat/routing.rs` (`eligible_candidates / recovery_secs / forecast_shape`) <- qiaojinxia/okapi, AGPL-3.0, qiaojinxia__okapi.md
- `src/api.rs` (`is_usage_limit`) <- syrymuly/chatgpt-rust-client, MIT, syrymuly__chatgpt-rust-client.md
- `src/bridge/failover.rs` (`retry_hint / DEFAULT_COOLDOWN / MAX_COOLDOWN`) <- treeleaves30760/all-code, MIT, treeleaves30760__all-code.md
- `rust/account-pool/src/routing.rs` (`Candidate / Selection`) <- ximatai/codexone, MIT, ximatai__codexone.md

### `rust-core/src/credenciales.rs` (10 candidatos)

- `codex-switch-app/src-tauri/src/core/auth_files.rs` (`validate / signature / check_store`) <- Tinkerzyx/Codex-Switch, MIT, Tinkerzyx__Codex-Switch.md
- `crates/siwc/src/client.rs` (`lock_patience`) <- barnerylabs/siwc, MIT/Apache, barnerylabs__siwc.md
- `internal/handler/oauth.go` (`finish`) <- basketikun/chatgpt2api, MIT, basketikun__chatgpt2api.md
- `crates/triple-m-cli/src/setup.rs` (`setup`) <- dangodaniel80-web/triple-m, MIT, dangodaniel80-web__triple-m.md
- `src/api.rs` (`install_report`) <- grimoire-rs/grimoire, Apache-2.0, grimoire-rs__grimoire.md
- `crates/translation-lsp/src/providers/api_key/command.rs` (`command`) <- hwtnb/translation-lsp, MIT, hwtnb__translation-lsp.md
- `src-tauri/src/web_session.rs` (`web_session`) <- jiru-labs/llm-usage-overlay, MIT, jiru-labs__llm-usage-overlay.md
- `crates/cockpit-core/src/modules/atomic_write.rs` (`write_string_atomic / write_secret_string_atomic / quarantine_file / restore_from_backup`) <- minhdn-del/dnminh-ai-workspace, source-available, minhdn-del__dnminh-ai-workspace.md
- `src/messages.rs` (`ToolCall`) <- oneness/OneLoop, MIT, oneness__OneLoop.md
- `src-tauri/src/models.rs` (`TokenHealthStatus`) <- vezlin1/SwitchAI-Account-Manager, MIT, vezlin1__SwitchAI-Account-Manager.md

### `crates/gates/` (9 candidatos)

- `.claude/hooks/commands/gate-lock.md` (`gate-lock`) <- AlexisBalayre/claude-code-config, MIT, AlexisBalayre__claude-code-config.md
- `launcher/rayoflight/src/sim.rs` (`sim`) <- HolyLightRU/HolyZapret, GPL-3.0, HolyLightRU__HolyZapret.md
- `crates/news-core/src/lib.rs` (`lib`) <- Z-Only/ai-signal, MIT, Z-Only__ai-signal.md
- `scripts/check_coverage.py` (`check_coverage`) <- Z-Only/ai-signal, MIT, Z-Only__ai-signal.md
- `crates/news-core/tests/wasm-smoke.mjs` (`normalize`) <- Z-Only/ai-signal, MIT, Z-Only__ai-signal.md
- `.agents/skills/rust-api-design/references/api-guidelines-checklist.md` (`api-guidelines-checklist`) <- aintDatCap/novagpt, MIT, aintDatCap__novagpt.md
- `.agents/skills/rust-style-clippy/references/clippy-lint-policy.md` (`clippy-lint-policy`) <- aintDatCap/novagpt, MIT, aintDatCap__novagpt.md
- `.agents/data/gates.md` (`gates`) <- roundup-app/roundup, MIT, roundup-app__roundup.md
- `crates/outer-guards/src/lib.rs` (`guards`) <- ryuzcorp/outer, Apache-2.0, ryuzcorp__outer.md

### `rust-core/src/cockpit_server.rs` (9 candidatos)

- `tools/hooks-rs/src/statusline.rs` (`statusline`) <- AlexisBalayre/claude-code-config, MIT, AlexisBalayre__claude-code-config.md
- `crates/news-server/src/lib.rs` (`LEASE_MS`) <- Z-Only/ai-signal, MIT, Z-Only__ai-signal.md
- `crates/ullage-client/src/usage_view.rs` (`Severity, CRITICAL_REMAINING, LOW_REMAINING, reset_view`) <- dualface/ullage-cli, MIT, dualface__ullage-cli.md
- `src-tauri/src/commands/settings_agent.rs` (`settings_agent_apply, settings_agent_reject, ApplyResult`) <- filip-cudny/promptheus, MIT, filip-cudny__promptheus.md
- `Sources/AIGENT/Views.swift` (`Views`) <- jeremiahmvze/AIGENT, MIT, jeremiahmvze__AIGENT.md
- `desktop/ox-mobile/src/session_usage.rs` (`Snapshot, bounded, compact`) <- oxstack/ox, SIN LICENCIA, oxstack__ox.md
- `src/i18n.rs` (`Lang, Strings, font_name`) <- sstpnk/agent-limit-monitor, MIT, sstpnk__agent-limit-monitor.md
- `crates/cliproxy/src/discovery/mdns.rs` (`Browser / Collector / Responder`) <- vayungodara/cliproxy-rs, MIT, vayungodara__cliproxy-rs.md
- `crates/control-plane/src/gateway_dispatch.rs` (`GatewayDispatchPlan`) <- wattetheria/wattetheria, AGPL-3.0, wattetheria__wattetheria.md

### `rust-core/src/agent_motor.rs` (9 candidatos)

- `src/re_agent/agents/reverser.py` (`ReverserAgent`) <- Dryxio/reagent, MIT, Dryxio__reagent.md
- `launcher/rayoflight/src/flows/confirm.rs` (`Verdict`) <- HolyLightRU/HolyZapret, GPL-3.0, HolyLightRU__HolyZapret.md
- `design/spec/messages-send-policy-vectors.json` (`gated_tagged_text_is_allowed`) <- JohanSardar/apple-bridge, MIT, JohanSardar__apple-bridge.md
- `grok-bot-unofficial-agent/src/setup.rs` (`estado diferido hasta que el Bot este listo`) <- WiggidyW/diverge-grok-bot-unofficial, MIT, WiggidyW__diverge-grok-bot-unofficial.md
- `crates/adapters/edge/src/batch.rs` (`substitute`) <- n0ss4/grafta, MIT, n0ss4__grafta.md
- `week-02-10-26/solution/src/thermostat.rs` (`Mode, Command, Thermostat`) <- oldmanlearncode/rust-practive, SIN LICENCIA, oldmanlearncode__rust-practive.md
- `crates/outer/src/deploy/check.rs` (`check`) <- ryuzcorp/outer, Apache-2.0, ryuzcorp__outer.md
- `crates/outer/src/deploy/pipeline.rs` (`pipeline`) <- ryuzcorp/outer, Apache-2.0, ryuzcorp__outer.md
- `src/state.rs` (`StateMachine, Status, Snapshot`) <- star-whisper9/codex-status-light, SIN LICENCIA, star-whisper9__codex-status-light.md

### `rust-core/src/webui.rs` (8 candidatos)

- `src/tray.rs` (`indicador de bandeja`) <- 1wxxk/replynoti-for-chatgpt, MIT, 1wxxk__replynoti-for-chatgpt.md
- `src/report/web/` (`dashboard web de uso`) <- Joey-Kot/Codex-Pass, MIT, Joey-Kot__Codex-Pass.md
- `macos/Sources/AuthManager/CodexQueue.swift` (`RelayWingKind`) <- WUXM5/AuthBaton, MIT, WUXM5__AuthBaton.md
- `src/state.rs` (`format_window_row`) <- avensolutions/ai-allowance, MIT, avensolutions__ai-allowance.md
- `app/src/lib/activeLoop.ts` (`loopShouldRun / useActiveLoop`) <- faburry23/ccboard, MIT, faburry23__ccboard.md
- `src/ActivityCalendar.tsx` (`ActivityCalendar`) <- feoren/hangar, MIT, feoren__hangar.md
- `crates/amux-server/src/api/layout_presets.rs` (`upsert`) <- mixpeek/amux, MIT, mixpeek__amux.md
- `mobile/tokens.ts` (`tokensCss`) <- varun29ankuS/shodhRAG, Apache-2.0, varun29ankuS__shodhRAG.md

### `rust-core/src/config_efectiva.rs` (7 candidatos)

- `src/settings.rs` (`Config / atomic_write / save / load`) <- 1wxxk/replynoti-for-chatgpt, MIT, 1wxxk__replynoti-for-chatgpt.md
- `.claude/project.env` (`SOURCE_EXTENSIONS`) <- AlexisBalayre/claude-code-config, MIT, AlexisBalayre__claude-code-config.md
- `internal/config/config.go` (`Load`) <- basketikun/chatgpt2api, MIT, basketikun__chatgpt2api.md
- `src/command.rs` (`GlobalConfigPolicy`) <- grimoire-rs/grimoire, Apache-2.0, grimoire-rs__grimoire.md
- `src/config.rs` (`AppConfig`) <- kevinquillen/auryn, MIT, kevinquillen__auryn.md
- `src/profiles.rs` (`source_profile / bound_source`) <- mizaawa/ZakoProxyCLI, MIT, mizaawa__ZakoProxyCLI.md
- `src/clash.rs` (`render / preserve_link_options`) <- wenxig/alvin9999-sub, MIT, wenxig__alvin9999-sub.md

### `rust-core/src/contexto.rs` (7 candidatos)

- `src/rtk_compression.rs` (`compress`) <- CoolLoong/9router-rs, MIT, CoolLoong__9router-rs.md
- `crates/cardinal/src/memory.rs` (`Loaded`) <- Electron-libre/cardinal, MIT, Electron-libre__cardinal.md
- `src/activity.ts` (`TOOL_OUTPUT_MAX_CHARS`) <- Pancakecreates/AI-Proxy, source-available, Pancakecreates__AI-Proxy.md
- `src/attachment_text.rs` (`extract_message`) <- dominik-lenhart/dove, Apache-2.0, dominik-lenhart__dove.md
- `core/CONTEXT.md` (`contrato de contexto del nucleo`) <- getployz/ployz, AGPL-3.0, getployz__ployz.md
- `src/transcript.rs` (`Transcript`) <- haruka-7/ccmiru, GPL-3.0, haruka-7__ccmiru.md
- `src/dictionary.rs` (`DictionaryFile`) <- shuhei0866/koe, MIT, shuhei0866__koe.md

### `rust-core/src/mcp_ext.rs` (7 candidatos)

- `server.json` (`name, version, remotes`) <- eventpics/qr-code-api, MIT, eventpics__qr-code-api.md
- `src/mcp/tools/createReview.ts` (`createReview`) <- fsmiamoto/reagent, SIN LICENCIA, fsmiamoto__reagent.md
- `src/mcp/tools/getReview.ts` (`getReview`) <- fsmiamoto/reagent, SIN LICENCIA, fsmiamoto__reagent.md
- `src/main.rs` (`Input, Pending, Server`) <- xpeed-sh/extension-codex, MIT, xpeed-sh__extension-codex.md
- `crates/bionichat-core/src/registry.rs` (`Registry, ServerSpec, parse_anthropic`) <- youssefvdel/bionichat, AGPL-3.0, youssefvdel__bionichat.md
- `crates/bionichat-core/src/mcp.rs` (`connect, list_tools, call_tool`) <- youssefvdel/bionichat, AGPL-3.0, youssefvdel__bionichat.md
- `src/mcp.rs` (`MAX_FORWARDED_LINE_BYTES, log_tail`) <- yungSNAT/Alcuin, Apache-2.0, yungSNAT__Alcuin.md

### `rust-core/src/api_registry.rs` (6 candidatos)

- `src-tauri/build.rs` (`main`) <- 177911-juling/Juling-Router, Apache-2.0, 177911-juling__Juling-Router.md
- `crates/watch-core/src/account.rs` (`evaluate_account_ownership`) <- anyun-hy/agent-watch, Apache-2.0, anyun-hy__agent-watch.md
- `crates/cockpit-core/src/modules/account_index_repair.rs` (`collect_account_file_ids / backup_existing_index`) <- minhdn-del/dnminh-ai-workspace, source-available, minhdn-del__dnminh-ai-workspace.md
- `src/auth.rs` (`AUTHORIZE_URL`) <- syrymuly/chatgpt-rust-client, MIT, syrymuly__chatgpt-rust-client.md
- `src-tauri/src/app_state.rs` (`account_update_gate`) <- vezlin1/SwitchAI-Account-Manager, MIT, vezlin1__SwitchAI-Account-Manager.md
- `helpers/omni_accounts.py` (`select_account`) <- wandernb/omniterm, GPL-3.0, wandernb__omniterm.md

### `rust-core/src/agent_adapters.rs` (6 candidatos)

- `scripts/filter_pulse.py` (`normalize_future_timestamps`) <- 177911-juling/Juling-Router, Apache-2.0, 177911-juling__Juling-Router.md
- `src/cli_backend.rs` (`complete_via_codex`) <- ad-si/cai, revisar, ad-si__cai.md
- `crates/cli/src/agent/pi.rs` (`keep_model_apis`) <- blueokanna/Crabforge, source-available, blueokanna__Crabforge.md
- `src/integration.rs` (`skill_path`) <- kennykankush/constant, MIT, kennykankush__constant.md
- `src/cmd/mod.rs` (`launch`) <- llmmanorg/llmman, Apache-2.0, llmmanorg__llmman.md
- `crates/serial-tool-core/src/lib.rs` (`transport`) <- tom758258/serial-tool, MIT, tom758258__serial-tool.md

### `rust-core/src/re_engine.rs` (6 candidatos)

- `onyx-core/src/detrng.rs` (`from_seed_and_tick`) <- 4brewebs/OnYX, Apache-2.0, 4brewebs__OnYX.md
- `src/re_agent/agents/loop.py` (`run_fix_loop`) <- Dryxio/reagent, MIT, Dryxio__reagent.md
- `.agents/skills/security-audit/MEMORY-SAFETY-AND-BINARY.md` (`Validation rules`) <- aintDatCap/novagpt, MIT, aintDatCap__novagpt.md
- `crates/evidence/src/canonical.rs` (`canonical_json`) <- goldrusher9009-sketch/PickAxe, MIT/Apache, goldrusher9009-sketch__PickAxe.md
- `scripts/claude_contract_extract.py` (`digest`) <- mabean/codex-api-gateway, MIT, mabean__codex-api-gateway.md
- `project-map/main.rs` (`citations`) <- oneness/OneLoop, MIT, oneness__OneLoop.md

### `rust-core/src/diagnostico.rs` (6 candidatos)

- `onyx-core/src/conformance/graph.rs` (`creation_and_queries`) <- 4brewebs/OnYX, Apache-2.0, 4brewebs__OnYX.md
- `evals/runner.js` (`DENY`) <- Moodsterapp/orbit, MIT, Moodsterapp__orbit.md
- `apps/desktop/src/system.rs` (`SystemFacts`) <- OldSlash/voicebro-discord, MIT, OldSlash__voicebro-discord.md
- `android/app/src/androidTest/java/com/voxa/android/CoreFfiTest.kt` (`CoreFfiTest`) <- blackscythe123/voxa, Apache-2.0, blackscythe123__voxa.md
- `src/document.rs` (`Document`) <- iyazerski/fettle, MIT, iyazerski__fettle.md
- `src/diagnostics.rs` (`inspect`) <- lkjsxc/lkjyolo, Apache-2.0, lkjsxc__lkjyolo.md

### `rust-core/src/acp_sesion_store.rs` (6 candidatos)

- `src/history.rs` (`rewrite_first_line / rewrite_head`) <- BAKUMAN-0704/codex-swicth, MIT, BAKUMAN-0704__codex-swicth.md
- `crates/cccc-core/src/direct_pairing.rs` (`invite_checked`) <- ChesterRa/cccc, Apache-2.0, ChesterRa__cccc.md
- `src/acp/relay.rs` (`Relay / Child / route / answer`) <- KarpelesLab/atelier, MIT, KarpelesLab__atelier.md
- `src/alembic/render.rs` (`RenderMode`) <- kennykankush/constant, MIT, kennykankush__constant.md
- `src/cache.rs` (`SessionCache`) <- kevinquillen/auryn, MIT, kevinquillen__auryn.md
- `src/cache.rs` (`Lease`) <- toshiotomikawa/AgentUsage, MIT, toshiotomikawa__AgentUsage.md

### `rust-core/src/android.rs` (6 candidatos)

- `src/output_projection.rs` (`project, omitted_marker, truncate_string_bytes`) <- CeraCharlesCC/chatgpt-exec-mcp, Apache-2.0, CeraCharlesCC__chatgpt-exec-mcp.md
- `src/output_store.rs` (`OutputStore, OutputRefInfo, GC_INTERVAL`) <- CeraCharlesCC/chatgpt-exec-mcp, Apache-2.0, CeraCharlesCC__chatgpt-exec-mcp.md
- `src/research/js.rs` (`execute`) <- sbharga/rsc, MIT/Apache, sbharga__rsc.md
- `src/dbus.rs` (`DbusEmitter`) <- shuhei0866/koe, MIT, shuhei0866__koe.md
- `src-tauri/src/core/proxy.rs` (`build_proxy_env_vars, format_no_proxy_env, scan_local_proxy_ports`) <- skyline-e/Local-AI-Route, MIT, skyline-e__Local-AI-Route.md
- `crates/core/src/nodes/proxy.rs` (`Proxy, for_hub`) <- xwfe/gld, Apache-2.0, xwfe__gld.md

### `crates/gates` (6 candidatos)

- `prototypes/05-kdbx/src/controls.rs` (`OLD, Place, object`) <- Hax-0x0F/leyline, GPL-3.0, Hax-0x0F__leyline.md
- `crates/plugin-api/tests/state_vector_round_trip.rs` (`state_vector_round_trip, traits_are_dyn_compatible, assert_object_safe`) <- SourceShift/rahyab, MIT/Apache, SourceShift__rahyab.md
- `scripts/check-tested-tree.py` (`valid_sha, valid_id, matching_run`) <- dannyota/duolane, MIT, dannyota__duolane.md
- `rust/src/compare.rs` (`hex, set_readonly, run_case`) <- romaine-life/codexguidance, SIN LICENCIA, romaine-life__codexguidance.md
- `rust/src/tests.rs` (`put, at, Fixture`) <- romaine-life/codexguidance, SIN LICENCIA, romaine-life__codexguidance.md
- `tests/session_service_parity.rs` (`store, new_sessions_keep_the_given_models_and_a_utf16_preview, only_a_missing_record_may_lack_a_status`) <- yungSNAT/Alcuin, Apache-2.0, yungSNAT__Alcuin.md

### `rust-core/src/self_update.rs` (6 candidatos)

- `crates/companion-core/src/update_policy.rs` (`SystemClock, FakeClock, UpdateScheduler`) <- Jacksunwei/agy-companion, Apache-2.0, Jacksunwei__agy-companion.md
- `src/install/store.rs` (`ensure, state, touch, SCHEMA_LOCK`) <- WiggidyW/diverge-cc-unofficial, MIT, WiggidyW__diverge-cc-unofficial.md
- `crates/autospec-core/src/config_fidelity.rs` (`verify_migration, MigrationVerdict, MigrationAudit`) <- berlinguyinca/autospec, MIT, berlinguyinca__autospec.md
- `desktop/build.rs` (`fetch`) <- llmmanorg/llmman, Apache-2.0, llmmanorg__llmman.md
- `rust/src/lib.rs` (`build, Plan, EXPLICIT_ONLY`) <- romaine-life/codexguidance, SIN LICENCIA, romaine-life__codexguidance.md
- `install.sh / uninstall.sh` (`instalacion y su reversa`) <- xspidero/RopilotAntigravity, MIT, xspidero__RopilotAntigravity.md

### `rust-core/src/subagentes.rs` (6 candidatos)

- `src/agent/subagent/worktree.rs` (`worktree por subagente`) <- KarpelesLab/atelier, MIT, KarpelesLab__atelier.md
- `crates/agent/src/extraction/extraction.rs` (`with_graph_lock`) <- bayshores/godspeed, AGPL-3.0, bayshores__godspeed.md
- `src/procs.rs` (`ProcChecker`) <- haruka-7/ccmiru, GPL-3.0, haruka-7__ccmiru.md
- `apps/native/src/agents.rs` (`agents`) <- josippapez/Wings, MIT, josippapez__Wings.md
- `crates/agent-server/src/server/tree/supervisor.rs` (`check_depth`) <- jush-ai/jush, Apache-2.0, jush-ai__jush.md
- `crates/girard/src/agents.rs` (`agents`) <- uxsoft/girard-rs, Apache-2.0, uxsoft__girard-rs.md

### `rust-core/src/power_policy.rs` (6 candidatos)

- `crates/relay-cli/src/settings_state.rs` (`SettingsState, Change, Overrides`) <- Peter5235252/relay, MIT, Peter5235252__relay.md
- `src-tauri/src/reset_observation.rs` (`ResetObservation, EVIDENCE_LIFETIME_MS, MAX_SAMPLE_GAP_MS`) <- anyang1991/monitor_plus, MIT, anyang1991__monitor_plus.md
- `crates/engine-bench/src/usage.rs` (`Capture, Sample`) <- dykamino-coder/gpui-kamin-ide, SIN LICENCIA, dykamino-coder__gpui-kamin-ide.md
- `src/entity/room_config_context.rs` (`RoomConfigContext`) <- etkecc/baibot, AGPL-3.0, etkecc__baibot.md
- `week-02-10-26/solution/src/measurement.rs` (`Measurement, last_valid`) <- oldmanlearncode/rust-practive, SIN LICENCIA, oldmanlearncode__rust-practive.md
- `src/renderer/gpu.rs` (`Gpu`) <- yuri-araujo/chat-brain, MIT, yuri-araujo__chat-brain.md

### `rust-core/src/util_text.rs` (6 candidatos)

- `crates/relay-ui/src/image_cache.rs` (`BoundedCache, IMAGE_CACHE_BYTES`) <- Peter5235252/relay, MIT, Peter5235252__relay.md
- `crates/html-style/src/cache.rs` (`BoundedCache, MIB, ENTRY_OVERHEAD`) <- dykamino-coder/gpui-kamin-ide, SIN LICENCIA, dykamino-coder__gpui-kamin-ide.md
- `src/hyphens.rs` (`restore`) <- iyazerski/fettle, MIT, iyazerski__fettle.md
- `crates/code2prompt-core/src/file_processor/csv.rs` (`CsvProcessor`) <- mufeedvh/code2prompt, MIT, mufeedvh__code2prompt.md
- `src/format.rs` (`format_countdown, format_percent, format_money, parse_iso8601`) <- sstpnk/agent-limit-monitor, MIT, sstpnk__agent-limit-monitor.md
- `src/extract.rs` (`is_subscription / decode_entities`) <- wenxig/alvin9999-sub, MIT, wenxig__alvin9999-sub.md

### `rust-core/src/compaction_epoch.rs` (5 candidatos)

- `crates/bh-anthropic/src/cache_plan.rs` (`plan_cache`) <- BarryAllen53/barry-harness, MIT, BarryAllen53__barry-harness.md
- `albert-core/src/cogitator/compaction/engine.rs` (`compact_with_options / compact_before`) <- LamantinAI/albert, source-available, LamantinAI__albert.md
- `crates/agent-session/src/compaction.rs` (`preflight`) <- jush-ai/jush, Apache-2.0, jush-ai__jush.md
- `src/providers/codex/compaction.rs` (`compactacion en el proveedor`) <- raine/claude-code-proxy, MIT, raine__claude-code-proxy.md
- `helpers/omni_compact.py` (`compact`) <- wandernb/omniterm, GPL-3.0, wandernb__omniterm.md

### `rust-core/src/crypto_scan.rs` (5 candidatos)

- `app/src-tauri/src/delete_all.rs` (`remove_own_folder`) <- HTMLGuyLLC/NoActually, MIT, HTMLGuyLLC__NoActually.md
- `src/pipeline/scrubber.rs` (`scrub`) <- LOUST-PRO/LLMmempipe, Apache-2.0, LOUST-PRO__LLMmempipe.md
- `crates/core/src/command.rs` (`CopyPayload`) <- SeanShaffer88/PromptForgeLocal, MIT, SeanShaffer88__PromptForgeLocal.md
- `scripts/architect_export.py` (`forbidden`) <- bobmatnyc/trusty-tools, MIT, bobmatnyc__trusty-tools.md
- `policies/audit_fs_hooks.js` (`pre`) <- r33drichards/mcp-js, AGPL-3.0, r33drichards__mcp-js.md

### `rust-core/src/script_sandbox.rs` (5 candidatos)

- `src/core/backup.rs` (`BackupManifest`) <- NetForgeDev/AiPatch, GPL-3.0, NetForgeDev__AiPatch.md
- `crates/octopus-verifiers/src/lib.rs` (`pin_verifier_package`) <- miuuyy/Octopus-SI-OS, MIT, miuuyy__Octopus-SI-OS.md
- `policies/fetch_hooks.js` (`pre`) <- r33drichards/mcp-js, AGPL-3.0, r33drichards__mcp-js.md
- `source/src/agent/code.rs` (`TIME_LIMIT`) <- rokartur/agent, GPL-3.0, rokartur__agent.md
- `crates/serial-tool-core/src/sequence.rs` (`validate`) <- tom758258/serial-tool, MIT, tom758258__serial-tool.md

### `rust-core/src/state_dir.rs` (5 candidatos)

- `src/store.rs` (`Store de runs y horarios`) <- Rigel-Prometheus/auto-resume-for-codex, MIT, Rigel-Prometheus__auto-resume-for-codex.md
- `src/main.rs` (`RENAME_LOCK`) <- ad-si/cai, revisar, ad-si__cai.md
- `runtime/src/store.rs` (`default_root`) <- beskvladimir-create/deskhatch, MIT, beskvladimir-create__deskhatch.md
- `src/backup.rs` (`backup`) <- dylanmaniatakes/OpenDex, MIT, dylanmaniatakes__OpenDex.md
- `Sources/AIGENT/Profiles.swift` (`Profiles`) <- jeremiahmvze/AIGENT, MIT, jeremiahmvze__AIGENT.md

### `rust-core/src/coordination.rs` (5 candidatos)

- `crates/hub/src/auth.rs` (`auth`) <- SirJul1337/Lanely, MIT, SirJul1337__Lanely.md
- `src/ledger/command.rs` (`claim`) <- andreyk0/conn, MIT, andreyk0__conn.md
- `src/workspace_bridge.rs` (`Bridge`) <- dylanmaniatakes/OpenDex, MIT, dylanmaniatakes__OpenDex.md
- `apps/native/src/actions.rs` (`actions`) <- josippapez/Wings, MIT, josippapez__Wings.md
- `apps/lighting/src/bridge_github/queue.rs` (`GitQueue`) <- matthewjameswatkins1978-cyber/lantern-keeper, MIT/Apache, matthewjameswatkins1978-cyber__lantern-keeper.md

### `rust-core/src/cola_mensajes.rs` (4 candidatos)

- `crates/cccc-contracts/src/message.rs` (`MessageMode`) <- ChesterRa/cccc, Apache-2.0, ChesterRa__cccc.md
- `gptme/chat.py` (`_drain_external_prompt_queue`) <- gptme/gptme, MIT, gptme__gptme.md
- `gateway/src/main.rs` (`MAX_QUEUE`) <- tishriclarin/remote-workspace, MIT, tishriclarin__remote-workspace.md
- `extension/background.js` (`MAX_QUEUE_ITEMS`) <- yuri-araujo/chat-brain, MIT, yuri-araujo__chat-brain.md

### `rust-core/src/agent_coding.rs` (4 candidatos)

- `src/agent.rs` (`Edit`) <- DysonFabienSun/dflow-dictation, MIT, DysonFabienSun__dflow-dictation.md
- `src/core/applier.rs` (`PlannedAction`) <- NetForgeDev/AiPatch, GPL-3.0, NetForgeDev__AiPatch.md
- `src/apply_patch.rs` (`apply_patch`) <- amxv/zodex, Apache-2.0, amxv__zodex.md
- `src/diff.rs` (`numbered`) <- iyazerski/fettle, MIT, iyazerski__fettle.md

### `rust-core/src/agent_voice.rs` (4 candidatos)

- `src/delivery.rs` (`delivery`) <- MantakaMahir/hanasu, MIT, MantakaMahir__hanasu.md
- `src/unix/delivery_linux.rs` (`connect`) <- MantakaMahir/hanasu, MIT, MantakaMahir__hanasu.md
- `crates/voicebro-core/src/wake/catalog.rs` (`ModelEntry`) <- OldSlash/voicebro-discord, MIT, OldSlash__voicebro-discord.md
- `src/config.rs` (`Config`) <- shuhei0866/koe, MIT, shuhei0866__koe.md

### `rust-core/src/supervisor.rs` (4 candidatos)

- `script/dev.py` (`Runner`) <- aintDatCap/novagpt, MIT, aintDatCap__novagpt.md
- `crates/cli/src/allocator.rs` (`allocator`) <- glave-ai/glave, Apache-2.0, glave-ai__glave.md
- `src/bridge.rs` (`AttachChild / JOB_KILL_ON_CLOSE`) <- xspidero/RopilotAntigravity, MIT, xspidero__RopilotAntigravity.md
- `apps/desktop/src-tauri/src/process/supervisor.rs` (`supervisor de procesos`) <- yyjeqhc/webcodex, Apache-2.0, yyjeqhc__webcodex.md

### `rust-core/src/gasto_datos.rs` (4 candidatos)

- `src-tauri/usage-core/src/cost.rs` (`month_meter`) <- c4nng/ai-usage-widget, MIT, c4nng__ai-usage-widget.md
- `src/calendar.rs` (`parse`) <- dominik-lenhart/dove, Apache-2.0, dominik-lenhart__dove.md
- `crates/okapi-api/src/token_usage/envelope.rs` (`envelope / usage_from_chat`) <- qiaojinxia/okapi, AGPL-3.0, qiaojinxia__okapi.md
- `crates/ai-usage-core/src/rate_limits/service.rs` (`RateLimitFetcher`) <- tacogips/ai-usage-gauge, MIT, tacogips__ai-usage-gauge.md

### `rust-core/src/automation_runtime.rs` (3 candidatos)

- `src/clicks.rs` (`Clicks / probe / Ticket`) <- 1wxxk/replynoti-for-chatgpt, MIT, 1wxxk__replynoti-for-chatgpt.md
- `src/platform/uia.rs` (`adjuntar la pila a la ventana`) <- Rigel-Prometheus/auto-resume-for-codex, MIT, Rigel-Prometheus__auto-resume-for-codex.md
- `crates/cockpit-core/src/modules/automation_protocol.rs` (`protocolo de automatizacion de escritorio`) <- minhdn-del/dnminh-ai-workspace, source-available, minhdn-del__dnminh-ai-workspace.md

### `rust-core/src/accelerator_policy.rs` (3 candidatos)

- `src-tauri/src/meetings/diarize/config.rs` (`WINDOW_SECONDS, SAMPLE_RATE, WINDOW_SAMPLES`) <- DailyXplorer/Murmur, MIT, DailyXplorer__Murmur.md
- `src-tauri/src/servers.rs` (`AgentMetrics, fetch_metrics`) <- anyang1991/monitor_plus, MIT, anyang1991__monitor_plus.md
- `crates/engine-bench/src/plan.rs` (`Phase, Plan, run`) <- dykamino-coder/gpui-kamin-ide, SIN LICENCIA, dykamino-coder__gpui-kamin-ide.md

### `rust-core/src/hooks_bridge.rs` (3 candidatos)

- `crates/cardinal/src/gate.rs` (`LEGACY_HOOK`) <- Electron-libre/cardinal, MIT, Electron-libre__cardinal.md
- `integrations/claude-code/authmanager/hooks/hooks.json` (`hooks de Claude Code`) <- WUXM5/AuthBaton, MIT, WUXM5__AuthBaton.md
- `src/hook.rs` (`rewrite`) <- sahme209/distill, MIT, sahme209__distill.md

### `rust-core/src/price_table.rs` (3 candidatos)

- `src/key_budget.rs` (`rates`) <- FarisHijazi/cc-proxy, MIT, FarisHijazi__cc-proxy.md
- `src/report/price.rs` (`PriceFile / Prices::resolve / CostEstimate`) <- Joey-Kot/Codex-Pass, MIT, Joey-Kot__Codex-Pass.md
- `src/prices.rs` (`prices`) <- paulmlv/atlas_nano, MIT, paulmlv__atlas_nano.md

### `rust-core/src/util_fs.rs` (3 candidatos)

- `prototypes/05-kdbx/src/commit.rs` (`commit, STEPS, hash`) <- Hax-0x0F/leyline, GPL-3.0, Hax-0x0F__leyline.md
- `src/policy.rs` (`resolve, is_public_host_or_ip, is_metadata_ip, BLOCKED_V4`) <- Iris86901/better-dot-net, SIN LICENCIA, Iris86901__better-dot-net.md
- `rust/src/osops.rs` (`atomic_write, rename, LinkError`) <- romaine-life/codexguidance, SIN LICENCIA, romaine-life__codexguidance.md

### `rust-core/src/antigravity_endpoint.rs` (3 candidatos)

- `src/codex.rs` (`codex`) <- MantakaMahir/hanasu, MIT, MantakaMahir__hanasu.md
- `src-tauri/src/providers/antigravity.rs` (`antigravity`) <- jiru-labs/llm-usage-overlay, MIT, jiru-labs__llm-usage-overlay.md
- `src/bridge.rs` (`ResolveRoute / LiveAgyModels / IsClaudeName`) <- xspidero/RopilotAntigravity, MIT, xspidero__RopilotAntigravity.md

### `rust-core/src/mesh.rs` (3 candidatos)

- `crates/noli-client/src/transport/mesh.rs` (`MeshTunnel`) <- MelonSmasher/noli, MIT, MelonSmasher__noli.md
- `crates/adapters/bridge/src/lib.rs` (`Bridge`) <- n0ss4/grafta, MIT, n0ss4__grafta.md
- `gateway/src/bin/device.rs` (`execute`) <- tishriclarin/remote-workspace, MIT, tishriclarin__remote-workspace.md

### `rust-core/src/logs.rs` (3 candidatos)

- `apps/desktop/src/log_ring.rs` (`CAPACITY`) <- OldSlash/voicebro-discord, MIT, OldSlash__voicebro-discord.md
- `crates/core/src/audit.rs` (`Entry / next / digest / GENESIS`) <- ilmal/agents, MIT, ilmal__agents.md
- `crates/okapi-console/src/activity.rs` (`ActivityQuery / my_activity`) <- qiaojinxia/okapi, AGPL-3.0, qiaojinxia__okapi.md

### `rust-core/src/providers.rs` (3 candidatos)

- `cas-cli/src/gates/mod.rs` (`ApprovalPolicy`) <- Richards-LLC/cassy, Apache-2.0, Richards-LLC__cassy.md
- `src/revChatGPT/V1.py` (`Chatbot`) <- acheong08/ChatGPT, GPL-3.0, acheong08__ChatGPT.md
- `src/revChatGPT/typings.py` (`ChatbotError`) <- acheong08/ChatGPT, GPL-3.0, acheong08__ChatGPT.md

### `rust-core/src/service_identity.rs` (3 candidatos)

- `crates/protocol/src/sign.rs` (`sign`) <- SirJul1337/Lanely, MIT, SirJul1337__Lanely.md
- `crates/hangar-team-protocol/src/lib.rs` (`ENVELOPE_VERSION`) <- feoren/hangar, MIT, feoren__hangar.md
- `crates/control-plane/src/routes/identity.rs` (`identity`) <- wattetheria/wattetheria, AGPL-3.0, wattetheria__wattetheria.md

### `rust-core/src/job_queue.rs` (3 candidatos)

- `src/spawn/enqueue.rs` (`enqueue`) <- WiggidyW/diverge-cc-unofficial, MIT, WiggidyW__diverge-cc-unofficial.md
- `core/voxa-core/src/lib.rs` (`job`) <- blackscythe123/voxa, Apache-2.0, blackscythe123__voxa.md
- `src/journal.rs` (`Journal`) <- lkjsxc/lkjyolo, Apache-2.0, lkjsxc__lkjyolo.md

### `rust-core/src/model_catalog.rs` (3 candidatos)

- `build.rs` (`GOOGLE_MODEL_MAPPING_SRC`) <- ad-si/cai, revisar, ad-si__cai.md
- `crates/core/src/model_name.rs` (`same_model`) <- blueokanna/Crabforge, source-available, blueokanna__Crabforge.md
- `src/models.rs` (`catálogo de modelos del upstream`) <- postbiancheng/halo-codex, AGPL-3.0, postbiancheng__halo-codex.md

### `rust-core/src/alerts.rs` (3 candidatos)

- `core/voxa-core/src/lib.rs` (`notices`) <- blackscythe123/voxa, Apache-2.0, blackscythe123__voxa.md
- `src/collectors/github_state.rs` (`normalize_webhook, bound_summary, bounded_url, is_failure_conclusion`) <- soramikan/events-bridge, SIN LICENCIA, soramikan__events-bridge.md
- `src/diagnose.rs` (`init, log, log_error`) <- sstpnk/agent-limit-monitor, MIT, sstpnk__agent-limit-monitor.md

### `rust-core/src/antigravity_gateway.rs` (3 candidatos)

- `src-tauri/src/services/ai_webview/provider_send.rs` (`DELIVERY_DEADLINE, fallback, handle_send_outcome`) <- filip-cudny/promptheus, MIT, filip-cudny__promptheus.md
- `src/main.rs` (`route_anthropic_model`) <- mabean/codex-api-gateway, MIT, mabean__codex-api-gateway.md
- `src/router.rs` (`McpTarget / LoadSessionTarget / DefaultTarget`) <- xspidero/RopilotAntigravity, MIT, xspidero__RopilotAntigravity.md

### `crates/redact/src/lib.rs` (3 candidatos)

- `crates/ai-agents-observability/src/redaction.rs` (`Redactor, stable_hash, truncate_chars`) <- geminik23/ai-agents, MIT/Apache, geminik23__ai-agents.md
- `src-tauri/src/core/logging.rs` (`redact_secrets`) <- hytztrk-ux/AI-PULSE, MIT, hytztrk-ux__AI-PULSE.md
- `crates/runtime/src/redaction.rs` (`looks_like_secret_name, redact_text`) <- xwfe/gld, Apache-2.0, xwfe__gld.md

### `rust-core/src/antigravity_sessions.rs` (3 candidatos)

- `windows/src/core.rs` (`defaults_for`) <- jeremiahmvze/AIGENT, MIT, jeremiahmvze__AIGENT.md
- `src/importers/antigravity.rs` (`read_antigravity_dir`) <- leotyndale/chat-memory-mcp, MIT, leotyndale__chat-memory-mcp.md
- `src/bridge/affinity.rs` (`afinidad de sesión`) <- treeleaves30760/all-code, MIT, treeleaves30760__all-code.md

### `rust-core/src/brightness.rs` (3 candidatos)

- `src-tauri/src/commands.rs` (`resolve_and_heal_target, apply_eligibility_patch, restore_eligibility_patch`) <- skyline-e/Local-AI-Route, MIT, skyline-e__Local-AI-Route.md
- `src/device/halo96.rs` (`Halo96, open, open_model`) <- star-whisper9/codex-status-light, SIN LICENCIA, star-whisper9__codex-status-light.md
- `src/device/alice75.rs` (`Alice75, open, with_transport`) <- star-whisper9/codex-status-light, SIN LICENCIA, star-whisper9__codex-status-light.md

### `rust-core/src/snapshot.rs` (2 candidatos)

- `scripts/attention-live-score.py` (`final_labels`) <- BrokkAi/mjolnir, GPL-3.0, BrokkAi__mjolnir.md
- `src/core/parser.rs` (`parse_patch`) <- NetForgeDev/AiPatch, GPL-3.0, NetForgeDev__AiPatch.md

### `rust-core/src/redact_forma.rs` (2 candidatos)

- `crates/agent-run-adapters/src/redact.rs` (`redacción de secretos`) <- DKotsyuba/agent-run, MIT, DKotsyuba__agent-run.md
- `backend/src/capsules.rs` (`redact`) <- Qyrhal/Eunomia, MIT, Qyrhal__Eunomia.md

### `rust-core/src/protocol_acp.rs` (2 candidatos)

- `src/main.rs` (`main`) <- IndexFlowing/AgentBridge, MIT, IndexFlowing__AgentBridge.md
- `crates/agent_core/src/harness_spec.rs` (`harness_spec`) <- uxsoft/girard-rs, Apache-2.0, uxsoft__girard-rs.md

### `rust-core/src/profile_analysis.rs` (2 candidatos)

- `src/pipeline/signals.rs` (`score`) <- LOUST-PRO/LLMmempipe, Apache-2.0, LOUST-PRO__LLMmempipe.md
- `crates/ai-agents-facts/src/config.rs` (`PrivacyConfig, InjectionMode`) <- geminik23/ai-agents, MIT/Apache, geminik23__ai-agents.md

### `rust-core/src/model_options.rs` (2 candidatos)

- `src-tauri/src/fit.rs` (`estimate`) <- Moodsterapp/orbit, MIT, Moodsterapp__orbit.md
- `src/bridge/tiers.rs` (`ModelTiers / model_id / alias_tier`) <- treeleaves30760/all-code, MIT, treeleaves30760__all-code.md

### `rust-core/src/apk_inventory.rs` (2 candidatos)

- `crates/extract-ts/src/routes.rs` (`RouteFact, read_route`) <- SourceShift/rahyab, MIT/Apache, SourceShift__rahyab.md
- `fuzz/fuzz_targets/decode_openrouter_videos.rs` (`fuzz_target!, DialectId::OpenRouterVideos`) <- logicplanes/kaeso, MIT, logicplanes__kaeso.md

### `rust-core/src/signing_vault.rs` (2 candidatos)

- `src/cli/model_attest.rs` (`enroll_signable_bytes`) <- alphaonedev/ai-memory-mcp, Apache-2.0, alphaonedev__ai-memory-mcp.md
- `gptme/attestation.py` (`create_file_attestation`) <- gptme/gptme, MIT, gptme__gptme.md

### `rust-core/src/store_manager.rs` (2 candidatos)

- `src/handlers/memories.rs` (`get_memory`) <- alphaonedev/ai-memory-mcp, Apache-2.0, alphaonedev__ai-memory-mcp.md
- `src/store.rs` (`Store`) <- syrymuly/chatgpt-rust-client, MIT, syrymuly__chatgpt-rust-client.md

### `rust-core/src/sandbox_linux.rs` (2 candidatos)

- `crates/watch-core/src/network.rs` (`public_destination`) <- anyun-hy/agent-watch, Apache-2.0, anyun-hy__agent-watch.md
- `crates/outer/src/fleet/egress.rs` (`egress`) <- ryuzcorp/outer, Apache-2.0, ryuzcorp__outer.md

### `rust-core/src/protocol.rs` (2 candidatos)

- `internal/protocol/tools.go` (`WithToolPrompt`) <- basketikun/chatgpt2api, MIT, basketikun__chatgpt2api.md
- `crates/harness-core/src/patch.rs` (`PatchOp`) <- fvortizjr/vega-harness, Apache-2.0, fvortizjr__vega-harness.md

### `rust-core/src/recordings.rs` (2 candidatos)

- `src/audit_bundle.rs` (`AUDIT_BUNDLE_SCHEMA`) <- cayleb-james2008/ergon, MIT, cayleb-james2008__ergon.md
- `src/ledger.rs` (`record`) <- leeguooooo/chatgpt-use, MIT, leeguooooo__chatgpt-use.md

### `rust-core/src/call_recorder.rs` (2 candidatos)

- `src/receipts.rs` (`build_chain`) <- cayleb-james2008/ergon, MIT, cayleb-james2008__ergon.md
- `src/receipt.rs` (`Receipt`) <- leeguooooo/chatgpt-use, MIT, leeguooooo__chatgpt-use.md

### `rust-core/src/doctor.rs` (2 candidatos)

- `crates/triple-m-core/src/deps.rs` (`deps`) <- dangodaniel80-web/triple-m, MIT, dangodaniel80-web__triple-m.md
- `apps/lighting/src/bridge_github/doctor.rs` (`DoctorReport`) <- matthewjameswatkins1978-cyber/lantern-keeper, MIT/Apache, matthewjameswatkins1978-cyber__lantern-keeper.md

### `rust-core/src/board_schema.rs` (2 candidatos)

- `app/src/panes/commands/manifest.ts` (`manifiesto de panel`) <- faburry23/ccboard, MIT, faburry23__ccboard.md
- `src/structured.rs` (`Schema`) <- leeguooooo/chatgpt-use, MIT, leeguooooo__chatgpt-use.md

### `rust-core/src/antigravity_bridge.rs` (2 candidatos)

- `crates/codex-appserver/src/client.rs` (`AppServerClient`) <- fvortizjr/vega-harness, Apache-2.0, fvortizjr__vega-harness.md
- `packages/mergelight/src/providers/antigravity.ts` (`antigravityLoginMessage`) <- mergelightai/mergelight, source-available, mergelightai__mergelight.md

### `rust-core/src/git_ops.rs` (2 candidatos)

- `src-tauri/src/worktree/merge.rs` (`merge`) <- gnoviawan/troupe, MIT, gnoviawan__troupe.md
- `source/src/agent/rewind.rs` (`RewindPoint`) <- rokartur/agent, GPL-3.0, rokartur__agent.md

### `rust-core/src/sync.rs` (2 candidatos)

- `src/importers/mod.rs` (`hash_id, clip, sync_all_local, SyncReport`) <- leotyndale/chat-memory-mcp, MIT, leotyndale__chat-memory-mcp.md
- `crates/pidge-gmail/src/provider.rs` (`CURSOR_VERSION, SYNC_PAGE, BATCH_MODIFY_MAX`) <- mklab-se/pidge, MIT, mklab-se__pidge.md

### `rust-core/src/meta_agent.rs` (2 candidatos)

- `src/components/Chat/InputBox.tsx` (`InputBox`) <- ourongxing/chatgpt-vercel, MIT, ourongxing__chatgpt-vercel.md
- `crates/gathr/migrations/0046_asks.sql` (`asks`) <- tcurtsinger/Gathr, MIT/Apache, tcurtsinger__Gathr.md

### `rust-core/src/devlog.rs` (1 candidatos)

- `docs/PRIVACY.md / docs/COMPATIBILITY.md` (`contratos de privacidad y de alcance`) <- 1wxxk/replynoti-for-chatgpt, MIT, 1wxxk__replynoti-for-chatgpt.md

### `rust-core/src/backup_plan.rs` (1 candidatos)

- `src/history.rs` (`verify / rollback / Manifest`) <- BAKUMAN-0704/codex-swicth, MIT, BAKUMAN-0704__codex-swicth.md

### `rust-core/src/backup_engine.rs` (1 candidatos)

- `src/backup.rs` (`BackupInfo::create / restore / prune`) <- BAKUMAN-0704/codex-swicth, MIT, BAKUMAN-0704__codex-swicth.md

### `rust-core/src/ls_auth.rs` (1 candidatos)

- `crates/bh-auth/src/loopback.rs` (`bind`) <- BarryAllen53/barry-harness, MIT, BarryAllen53__barry-harness.md

### `rust-core/src/eventos.rs` (1 candidatos)

- `crates/cccc-daemon/src/server_events_stream.rs` (`POLL_INTERVAL`) <- ChesterRa/cccc, Apache-2.0, ChesterRa__cccc.md

### `rust-core/src/cert_vault.rs` (1 candidatos)

- `core/crates/leyline-vault/src/session.rs` (`SessionKey`) <- Hax-0x0F/leyline, GPL-3.0, Hax-0x0F__leyline.md

### `rust-core/src/bloqueo_tramos.rs` (1 candidatos)

- `crates/agent/src/disconnects.rs` (`burst`) <- JiachengWu591/anchor, MIT, JiachengWu591__anchor.md

### `rust-core/src/messaging.rs` (1 candidatos)

- `albert-core/migrations/0005_message_delivery_evidence.sql` (`evidencia de entrega como tabla`) <- LamantinAI/albert, source-available, LamantinAI__albert.md

### `rust-core/src/capacidades.rs` (1 candidatos)

- `albert-core/src/acl/mod.rs + albert-core/src/accounts/grants.rs` (`ACL y grants por cuenta`) <- LamantinAI/albert, source-available, LamantinAI__albert.md

### `rust-core/src/clase_consecuencia.rs` (1 candidatos)

- `src-tauri/src/permits.rs` (`asks`) <- Moodsterapp/orbit, MIT, Moodsterapp__orbit.md

### `rust-core/src/protocol_acp/permisos.rs` (1 candidatos)

- `backend/src/authz.rs` (`require_scope`) <- Qyrhal/Eunomia, MIT, Qyrhal__Eunomia.md

### `rust-core/src/historial_rechazos.rs` (1 candidatos)

- `cas-cli/src/gates/facts.rs` (`record_refusal`) <- Richards-LLC/cassy, Apache-2.0, Richards-LLC__cassy.md

### `rust-core/src/catalogo_vivo.rs` (1 candidatos)

- `index.html` (`DATA`) <- RokhenDEV/auklab, MIT, RokhenDEV__auklab.md

### `rust-core/src/antigravity_clone.rs` (1 candidatos)

- `codex-switch-app/src-tauri/src/platform/web_session.rs` (`IsolatedWebSession / isolated_session`) <- Tinkerzyx/Codex-Switch, MIT, Tinkerzyx__Codex-Switch.md

### `rust-core/src/procedencia_acceso.rs` (1 candidatos)

- `src/handlers/accept_provenance.rs` (`resolve_from_headers`) <- alphaonedev/ai-memory-mcp, Apache-2.0, alphaonedev__ai-memory-mcp.md

### `rust-core/src/message_tree.rs` (1 candidatos)

- `crates/agent/src/extraction/duplicate_check.rs` (`duplicate_check`) <- bayshores/godspeed, AGPL-3.0, bayshores__godspeed.md

### `rust-core/src/grupo_rutas.rs` (1 candidatos)

- `crates/core/src/gateway.rs` (`router`) <- blueokanna/Crabforge, source-available, blueokanna__Crabforge.md

### `rust-core/src/repo_updates.rs` (1 candidatos)

- `scripts/architect_bundle_meta.py` (`build_provenance`) <- bobmatnyc/trusty-tools, MIT, bobmatnyc__trusty-tools.md

### `rust-core/src/evolucion_artefacto.rs` (1 candidatos)

- `src/self_improve.rs` (`ArtifactEvolution`) <- cayleb-james2008/ergon, MIT, cayleb-james2008__ergon.md

### `rust-core/src/auditoria_cadena.rs` (1 candidatos)

- `src/audit.rs` (`record_hash`) <- dominik-lenhart/dove, Apache-2.0, dominik-lenhart__dove.md

### `rust-core/src/solape_ficheros.rs` (1 candidatos)

- `src-tauri/src/claims.rs` (`Overlap`) <- feoren/hangar, MIT, feoren__hangar.md

### `rust-core/src/mcp_control.rs` (1 candidatos)

- `crates/control/src/gateway.rs` (`pasarela de tools`) <- ilmal/agents, MIT, ilmal__agents.md

### `rust-core/src/plugin_data.rs` (1 candidatos)

- `apps/native/src/bin/wings-plugin-worker.rs` (`main`) <- josippapez/Wings, MIT, josippapez__Wings.md

### `rust-core/src/daemon_socket.rs` (1 candidatos)

- `crates/runner-protocol/src/wire/kept.rs` (`kept`) <- jush-ai/jush, Apache-2.0, jush-ai__jush.md

### `rust-core/src/sync_chats.rs` (1 candidatos)

- `src/db.rs` (`SCHEMA, MemoryStore`) <- leotyndale/chat-memory-mcp, MIT, leotyndale__chat-memory-mcp.md

### `rust-core/src/http_transfer.rs` (1 candidatos)

- `src/cmd/transfer.rs` (`TransferArgs`) <- llmmanorg/llmman, Apache-2.0, llmmanorg__llmman.md

### `rust-core/src/juzgo_pasos.rs` (1 candidatos)

- `crates/agent-core/src/plan/judge.rs` (`steps_to_judge`) <- mateusz-szczyrzyca/team-agents, MIT, mateusz-szczyrzyca__team-agents.md

### `rust-core/src/acceso_artefacto.rs` (1 candidatos)

- `crates/octopus-policy/src/lib.rs` (`ArtifactAccess`) <- miuuyy/Octopus-SI-OS, MIT, miuuyy__Octopus-SI-OS.md

### `rust-core/src/task_sync.rs` (1 candidatos)

- `crates/amux-core/src/task_graph.rs` (`analyze`) <- mixpeek/amux, MIT, mixpeek__amux.md

### `rust-core/src/code_ast.rs` (1 candidatos)

- `crates/code2prompt-core/src/entity_map.rs` (`extract_entities`) <- mufeedvh/code2prompt, MIT, mufeedvh__code2prompt.md

### `rust-core/src/daad_ir.rs` (1 candidatos)

- `src/design.rs` (`DesignOptions`) <- ngirard/chatgpt-conversation-to-typst, MIT, ngirard__chatgpt-conversation-to-typst.md

### `rust-core/src/acp_schema.rs` (1 candidatos)

- `protocol/acp-v1.unstable.json` (`Agent Client Protocol`) <- nicosuave/claudex, MIT, nicosuave__claudex.md

### `rust-core/src/i18n.rs` (1 candidatos)

- `oxlint-plugin-t3code/rules/no-untranslated-copy.ts` (`isCopy`) <- pingdotgg/t3code, MIT, pingdotgg__t3code.md

### `rust-core/src/protocol_acp/transport.rs` (1 candidatos)

- `source/src/acp/router.rs` (`Routes`) <- rokartur/agent, GPL-3.0, rokartur__agent.md

### `rust-core/src/cron.rs` (1 candidatos)

- `apps/desktop/src-tauri/migrations/0022_workflow_permissions.sql` (`workflow_permissions`) <- runningpixels/conduit, AGPL-3.0, runningpixels__conduit.md

### `rust-core/src/veredicto_permisos.rs` (1 candidatos)

- `src/permissions.rs` (`decide`) <- sahme209/distill, MIT, sahme209__distill.md

### `rust-core/src/adb_client.rs` (1 candidatos)

- `crates/serial-tool-core/src/session.rs` (`read_until_idle`) <- tom758258/serial-tool, MIT, tom758258__serial-tool.md

### `rust-core/src/persistent_shell.rs` (1 candidatos)

- `src/hidden.rs` (`run`) <- toshiotomikawa/AgentUsage, MIT, toshiotomikawa__AgentUsage.md

### `rust-core/src/main.rs` (1 candidatos)

- `src/cli.rs` (`Options::parse`) <- wenxig/alvin9999-sub, MIT, wenxig__alvin9999-sub.md

### `rust-core/src/antigravity_intercept.rs` (1 candidatos)

- `extension/page_hook.js` (`CONV_GET_RE`) <- yuri-araujo/chat-brain, MIT, yuri-araujo__chat-brain.md

## 5. Conflictos: el mismo fichero upstream apuntado a varios modulos

- 4brewebs/OnYX :: `onyx-core/src/conformance/graph.rs` -> rust-core/src/capability.rs | rust-core/src/diagnostico.rs
- AAnakinJ/baguette :: `crates/baguette-core/src/engine/verify.rs` -> rust-core/src/agent_mejora.rs | rust-core/src/gates.rs
- BAKUMAN-0704/codex-swicth :: `src/history.rs` -> rust-core/src/acp_sesion_store.rs | rust-core/src/backup_plan.rs
- RokhenDEV/auklab :: `index.html` -> rust-core/src/agent_mejora.rs | rust-core/src/catalogo_vivo.rs | rust-core/src/skills.rs
- SeanShaffer88/PromptForgeLocal :: `crates/core/src/command.rs` -> rust-core/src/crypto_scan.rs | rust-core/src/tool_policy.rs
- WUXM5/AuthBaton :: `macos/Sources/AuthManager/CodexQueue.swift` -> rust-core/src/quota_guard.rs | rust-core/src/webui.rs
- avensolutions/ai-allowance :: `src/state.rs` -> rust-core/src/telemetria.rs | rust-core/src/webui.rs
- blackscythe123/voxa :: `core/voxa-core/src/lib.rs` -> rust-core/src/alerts.rs | rust-core/src/job_queue.rs
- hampshirecottage-ai/ootk-thoth-engine :: `src/ootk/report.py` -> rust-core/src/agent_digest.rs | rust-core/src/agent_mejora.rs
- lazygophers/aidog :: `src-tauri/crates/aidog_adapter/src/platform/registry.rs` -> rust-core/src/gates.rs | rust-core/src/provider_catalog.rs
- mabean/codex-api-gateway :: `src/main.rs` -> rust-core/src/antigravity_gateway.rs | rust-core/src/tool_policy.rs
- mizaawa/ZakoProxyCLI :: `src/profiles.rs` -> rust-core/src/agent_digest.rs | rust-core/src/config_efectiva.rs
- skyline-e/Local-AI-Route :: `src-tauri/src/commands.rs` -> rust-core/src/api_key.rs | rust-core/src/brightness.rs
- tishriclarin/remote-workspace :: `gateway/src/bin/device.rs` -> rust-core/src/mesh.rs | rust-core/src/tool_policy.rs
- treeleaves30760/all-code :: `src/bridge/failover.rs` -> rust-core/src/llm_gateway.rs | rust-core/src/provider_retry.rs
- vezlin1/SwitchAI-Account-Manager :: `src-tauri/src/models.rs` -> rust-core/src/credenciales.rs | rust-core/src/quota_guard.rs
- whshang/herdr-mcp :: `extension/binding-core.js` -> rust-core/src/agent_loop.rs | rust-core/src/gates.rs
- ximatai/codexone :: `rust/execution/src/admission.rs` -> rust-core/src/api_key.rs | rust-core/src/quota_guard.rs
- xspidero/RopilotAntigravity :: `src/bridge.rs` -> rust-core/src/antigravity_endpoint.rs | rust-core/src/supervisor.rs
- yyjeqhc/webcodex :: `apps/desktop/src-tauri/src/runner_capability_grant.rs` -> rust-core/src/gates.rs | rust-core/src/mcp_server.rs | rust-core/src/secretos.rs

Conflictos detectados: **20**. Cada uno hay que resolverlo antes de portar: un fichero copiado a dos modulos distintos duplica el estado y hace divergir los dos pathways.

## 6. Cola de reimplementacion (repos sin cesion de derechos)

Aqui no hay permiso de copiar: el puerto es reimplementar la idea (200-400 lineas por idea) leyendo el upstream como especificacion. Se listan con su modulo destino para que la cola sea ejecutable tal cual.

- Iris86901/better-dot-net: src/policy.rs (resolve, is_public_host_or_ip, is_metadata_ip, BLOCKED_V4) -> `rust-core/src/util_fs.rs`; src/collaboration.rs (ProjectStore, MAX_BLOB, MAX_TASKS) -> `rust-core/src/task_scheduler.rs`; src/auth.rs (AuthThrottle, COOKIE_TTL_SECS) -> `rust-core/src/api_key.rs`
- dykamino-coder/gpui-kamin-ide: crates/html-style/src/cache.rs (BoundedCache, MIB, ENTRY_OVERHEAD) -> `rust-core/src/util_text.rs`; crates/engine-bench/src/usage.rs (Capture, Sample) -> `rust-core/src/power_policy.rs`; crates/engine-bench/src/plan.rs (Phase, Plan, run) -> `rust-core/src/accelerator_policy.rs`; crates/shell/src/layout_store.rs (save_patch, flush_now, PENDING) -> `rust-core/src/task_scheduler.rs`
- fsmiamoto/reagent: src/mcp/tools/createReview.ts (createReview) -> `rust-core/src/mcp_ext.rs`; src/mcp/tools/getReview.ts (getReview) -> `rust-core/src/mcp_ext.rs`; src/http/facade.ts (ApiFacade, createApiFacade) -> `rust-core/src/agent_core.rs`; src/http/lock.ts (LockManager) -> `rust-core/src/task_scheduler.rs`
- oldmanlearncode/rust-practive: week-02-10-26/solution/src/measurement.rs (Measurement, last_valid) -> `rust-core/src/power_policy.rs`; week-13-11-26/solution/src/basics.rs (longest_failure_run) -> `rust-core/src/agent_mejora.rs`; week-02-10-26/solution/src/thermostat.rs (Mode, Command, Thermostat) -> `rust-core/src/agent_motor.rs`
- oxstack/ox: src/translate.rs (normalize_request, ToolMap, sanitize_replayed_history, EventRewriter) -> `rust-core/src/llm_gateway.rs`; src/provider.rs (looks_like_credential, usable_key, MAX_AMBIGUOUS_ALIASES) -> `rust-core/src/api_key.rs`; desktop/ox-mobile/src/session_usage.rs (Snapshot, bounded, compact) -> `rust-core/src/cockpit_server.rs`
- romaine-life/codexguidance: rust/src/lib.rs (build, Plan, EXPLICIT_ONLY) -> `rust-core/src/self_update.rs`; rust/src/osops.rs (atomic_write, rename, LinkError) -> `rust-core/src/util_fs.rs`; rust/src/compare.rs (hex, set_readonly, run_case) -> `crates/gates`; rust/src/tests.rs (put, at, Fixture) -> `crates/gates`
- soramikan/events-bridge: src/collectors/github_state.rs (normalize_webhook, bound_summary, bounded_url, is_failure_conclusion) -> `rust-core/src/alerts.rs`; src/collectors/t3_state.rs (T3Reducer, run_event_title) -> `rust-core/src/task_scheduler.rs`; src/config.rs (MAX_WEBHOOK_BODY_BYTES, EventDisposition) -> `rust-core/src/capability.rs`
- star-whisper9/codex-status-light: src/state.rs (StateMachine, Status, Snapshot) -> `rust-core/src/agent_motor.rs`; src/chatgpt/ipc.rs (Decoder, apply_patches, MAX_FRAME) -> `rust-core/src/agent_digest.rs`; src/device/halo96.rs (Halo96, open, open_model) -> `rust-core/src/brightness.rs`; src/device/alice75.rs (Alice75, open, with_transport) -> `rust-core/src/brightness.rs`
- technosystems3000-bot/propfxhub-data: tasks.json (run_id, issued_at, company, known_programs, allowed) -> `rust-core/src/delegate.rs`; searcher.json (programs, evidence, status, discontinued, news) -> `rust-core/src/agent_mejora.rs`; runs/20261203T204901-hyrotrader.json (status, summary, changes, conflicts, site_check) -> `rust-core/src/task_scheduler.rs`

Total de entradas de la cola de reimplementacion: **9** dosieres.

## 7. Plan de integracion por olas

El corpus no se integra modulo a modulo al azar: hay un orden que maximiza el valor de cada port. La demanda medida (seccion 3) da el orden natural.

### Ola 0 - Decision y seguridad (fundacion de todo lo demas)

Modulos: `tool_policy.rs` (28 candidatos), `gates.rs` (26), `crates/gates` (18 entre las dos grafias), `agent_mejora.rs` (31), `delegate.rs` (27).

Por que va primero: los cuatro modulos deciden **que se puede hacer y quien lo autoriza**. Si se portan despues, cada puerto posterior llega a un nucleo de permisos y de gates que ya no es el que Asimilacion asumio, y hay que rehacer la integracion. Empezar aqui significa que todo lo que viene en las olas 1-4 se apoya en un unico lugar de decision.

Empezar por: los candidatos MIT/Apache con documentacion mas completa del corpus (por ejemplo `miuuyy/Octopus-SI-OS` para el narrowing fail-closed de esquemas, `Z-Only/ai-signal` para el gate de cobertura, `AlexisBalayre/claude-code-config` para los hooks deterministas sin modelo).

### Ola 1 - Rutas, cuotas y credenciales (el dinero y el proveedor)

Modulos: `llm_gateway.rs` (24), `quota_guard.rs` (24), `provider_catalog.rs` (15), `provider_retry.rs` (8), `api_key.rs` (17), `secretos.rs` (9), `credenciales.rs` (6), `service_identity.rs`, `price_table.rs`.

Por que va segunda: es la ola que mas dinero toca. Cada proveedor que se anade al catalogo es una cuenta, un precio y un limite; y `quota_guard.rs` ya sabe leer `reset_at` del 429, asi que los candidatos con un banco de resets acumulados (por ejemplo `DigitalPals/Fusebox`) amplian un mecanismo existente en vez de inventar uno.

Empezar por: `minocorp/opengateway` (Forward don't rewrite / Visible decisions / No background traffic: son reglas de contrato del gateway, no codigo) y `jiru-labs/llm-usage-overlay` (hook oficial de statusline de Antigravity: el camino mas corto para leer la cuota real en vez de estimarla).

### Ola 2 - Runtime de agentes (delegacion, subagentes, memoria)

Modulos: `agent_loop.rs` (10), `agent_motor.rs` (9), `agent_core.rs` (9), `subagentes.rs` (6), `coordination.rs` (4), `compaction_epoch.rs` (2), `agent_digest.rs` (14), `agent_adapters.rs` (7), `meta_agent.rs` (2).

Por que va tercera: depende de la ola 0 (un agente solo puede delegar si la delegacion pasa el gate) y de la ola 1 (un subagente hereda el mismo proveedor y las mismas cuotas).

Empezar por: `mateusz-szczyrzyca/team-agents` (delegacion contrastada contra el plan, findings de revision estructurados, juez de pasos) y `gnoviawan/troupe` (ledger de peticiones en vuelo + perimetro de host).

### Ola 3 - Superficie (lo que el usuario ve y lo que coordina)

Modulos: `mcp_server.rs` (15), `mcp_ext.rs` (7), `skills.rs` (11), `cockpit_server.rs` (12), `board.rs` (12), `task_scheduler.rs` (19), `job_queue.rs`, `cola_mensajes.rs` (6), `webui.rs` (7).

Por que va cuarta: es la capa mas grande y la mas dependiente; `task_scheduler.rs` con 19 candidatos es el mayor cuello de botella del corpus y probablemente necesita division interna antes de(portar mas cosas.

### Ola 4 - Periferia (plataformas, voz, ficheros, configuracion)

Modulos: `capability.rs` (12), `telemetria.rs` (10), `self_update.rs` (7), `state_dir.rs` (6), `android.rs` (6), `util_text.rs` (6), `config_efectiva.rs` (4), `agent_voice.rs`, `git_ops.rs`, `script_sandbox.rs`, `plugin_data.rs`, `provider_*`.

Por que va ultima: son modulos de soporte; se pueden portar en cualquier momento sin bloquear a nadie, pero tampoco desbloquean a nadie.

## 8. Correcciones pendientes antes de portar

1. **7 destinos de modulo no existen** tal cual estan escritos (nombre mal escrito, con tilde, o ruta que no esta en el repo): `crates/redact/src/lib.rs` (3), `rust-core/src/compactio_epoch.rs` (2), `rust-core/src/capabilities.rs`, `rust-core/src/protocol_acp/permisos.rs`, `rust-core/src/diagnostico.rs` (con tilde), `rust-core/src/memory.rs`, `rust-core/src/protocol_acp/transport.rs`. El modulo real de redaccion es `rust-core/src/redact_forma.rs` y el de compactacion `rust-core/src/compaction_epoch.rs`; el resto hay que decidirlo: crear el modulo o apuntar al equivalente real.
2. **Dos grafias para la misma libreria**: `crates/gates/` (11 entradas) y `crates/gates` (7). Canonico: `crates/gates/src/lib.rs`.
3. **19 conflictos de destino** (seccion 5): el mismo fichero upstream apuntado a dos o tres modulos distintos. Hay que decidir antes de portar: o se divide el fichero por simbolos, o se elige un modulo owner y el otro consume la API.

## 9. Cola de reimplementacion: los repos sin cesion de derechos

En la seccion 6 estan los **%d dosieres sin licence** que ya tienen puertos definidos. Para ellos el mecanismo no es copiar: es **reimplementar** la idea (200-400 lineas por idea) leyendo el upstream como especificacion y el README como documentacion. El bloque `Puerto directo` de esos dosieres indica donde va la reimplementacion, no que fichero se copia.

Instruccion de trabajo para esta cola:

- Abrir el upstream, leer el modulo y entender **el contrato** (que entradas, que salidas, que invariantes, que fallos), y escribir el equivalente en Rust en el modulo destino.
- Escribir primero el test que describe el contrato (no el codigo), y comprobar que falla.
- Implementar, y comprobar que el test pasa.
- En el dosier, dejar escrito que el puerto es una reimplementacion propia, no una copia.

## 10. Checklist de aceptacion de cada puerto

Un puerto no se acepta si le falta uno de estos cinco puntos:

1. El **fichero upstream existe** de verdad (verificable bajando el arbol del repo; no de memoria).
2. El **simbolo existe** en ese fichero (verificable con el `symbols.json` de la tanda 7 o bajando el fichero).
3. El **modulo destino existe** en `rust-core/src/` (o es `crates/gates/src/lib.rs`).
4. La **clase de licencia** esta resuelta y el mecanismo (copiar con atribucion / copiar con salvedad / reimplementar) esta escrito en el dosier.
5. Hay un **test** que falla antes del puerto y pasa despues.

## 11. Como seguir Actualizando esta recopilacion

`campaign/puertos-global.json` es la fuente (335 entradas con repo, licencia, puertos, ideas y donde esta documentada cada idea). Los generadores son `campaign/_gen1.py` (parseo), `_gen2.py` (agregados), `_gen3.py` (markdown) y `_gen4.py` (chequeo de modulos destino). Cuando otra tanda aplique el bloque `Puerto directo` a sus dosieres, basta con volver a ejecutar la cadena: el documento se regenera con los numeros al dia.

## 12. Puertos ya aplicados (codigo dentro de MegaDaemon)

El plan de las olas dice *que* portar; el registro de lo ya portado esta en `campaign/PUERTOS-APLICADOS.md` (SHA, modulo destino, test y mecanismo por puerto). El primero:

- 2026-12-04, `mateusz-szczyrzyca/team-agents` -> `crates/agent-core/src/plan/judge.rs` (`JudgementState`, `steps_to_judge`, `check_run`, `refuse_command`) -> `rust-core/src/juzgo_pasos.rs` (modulo nuevo) + `pub mod` en `rust-core/src/lib.rs`. Commit `65539fe`, 15/15 tests en verde en crate aislado, `rustfmt` limpio. El crate real `rust-core` lo compila el root (en este nodo compilarlo tumba el proceso por OOM: 2 CPU, 3 GB sin swap).
- 2026-12-04, `mateusz-szczyrzyca/team-agents` -> `crates/agent-core/src/review_findings.rs` (`review_findings`) -> `rust-core/src/hallazgos_revision.rs` (modulo nuevo) + `pub mod` en `rust-core/src/lib.rs`. Commit `0c33a6f`, etiqueta `tanda4-hallazgos-revision`.
- 2026-12-04, `gnoviawan/troupe` -> `apps/rune/crates/client/src/ledger.rs` (`Ledger<K>`) -> `rust-core/src/ledger_peticiones.rs` (modulo nuevo) + `pub mod` en `rust-core/src/lib.rs`. Commit `c30f7a1`, etiqueta `tanda4-ledger-peticiones`.
- 2026-12-04, `miuuyy/Octopus-SI-OS` -> `crates/octopus-policy/src/lib.rs` (`ArtifactAccess`) -> `rust-core/src/acceso_artefacto.rs` (modulo nuevo) + `pub mod` en `rust-core/src/lib.rs`. Commit `a9b4b84`, etiqueta `tanda4-acceso-artefacto`.
- 2026-12-04, `wattetheria/wattetheria` -> `crates/control-plane/src/routes/board_target.rs` (`resolve_board_target, BoardTarget, with_notice`) -> `rust-core/src/destinatario_tablero.rs` (modulo nuevo; destino `board.rs`) + `pub mod` en `rust-core/src/lib.rs`. Commit `69a60b19`, etiqueta `tanda4-destinatario-tablero`, 15/15 tests en verde en crate aislado, 4 mutaciones detectadas, `rustfmt` limpio.

Cuando anadas tu puerto, anadelo tambien a `campaign/PUERTOS-APLICADOS.md` con el mismo formato: es el unico sitio donde se puede ver que la campana esta llegando a codigo y no solo a texto.