# MegaDaemon - the documentation index

> **What this is:** the index of `docs/`. It says what each document is for, who should read
> it, and - above all - which document is the current truth and which ones are dated records.
> **Who should read it:** anyone who arrives in this repository. Start here, then follow the
> reading order below. It replaces the two indexes that used to exist (`docs/README.md` and
> `docs/INDICE.md`), which described two different trees at two different moments.
> **Measured vs claimed:** the *classification* of each document (CURRENT, DUPLICATE,
> HISTORICAL, OBSOLETE) is the classification made by the reorganization of 2026-12-11 and
> is the current truth about the documentation. The *content* of each document is whatever
> that document says; each one states in its own header whether it carries measurements or
> claims.
> **Status:** CURRENT - written on 2026-12-11 by the documentation reorganization.

---

## The rule of this directory

1. **One document per subject, one index.** If two documents cover the same ground, the
   older one is merged into the newer one and moved to `docs/historico/`, with a pointer
   left behind. Nothing is deleted.
2. **Every current document states its own status** in its header: what it is for, who
   should read it, and what it MEASURES versus what it CLAIMS.
3. **A dated record is not the truth.** Everything in `docs/historico/` is a record of what
   was true on a given date. If it disagrees with a document outside, the document outside
   wins.
4. **The language is American English.** The standing order of the owner (2026-12-07) is
   100 % American English. A document that is still in Spanish carries
   **PENDING TRANSLATION** in its header; it is not silently kept.
5. **A document that the repository references stays at its path.** Before anything was
   moved, the paths were checked against every script, workflow, test and source file. A
   referenced document is never moved; it is merged in place or marked.

## The reading order

Read these twelve, in this order, the first time. Everything else is a detail you open
when you need it.

| # | Document | What it gives you |
|---|---|---|
| 1 | [`README.md`](README.md) | the index you are reading: the reading order, one line per document and the rule that says which one is the truth. |
| 2 | [`OPERATIVA.md`](OPERATIVA.md) | how to work in this shared repository: the commit rule, the secrets, the push and how to read the CI verdict. Read it before you commit. |
| 3 | [`ARQUITECTURA.md`](ARQUITECTURA.md) | what MegaDaemon is, which crates and modules exist, and how the daemon, the Web UI, the MCP surface and the phone fit together. |
| 4 | [`AGENTE.md`](AGENTE.md) | the agentic system: the loop, the effects, SEERE, the providers and the LLM gateway, the scheduler, the digest and the voice. |
| 5 | [`KNOBS.md`](KNOBS.md) | the knob system: how a knob is declared once, how the gate proves the code reads it, and how the agent tunes itself. |
| 6 | [`CONVERSACIONES.md`](CONVERSACIONES.md) | the conversation hub: every source, the stores, the tools and routes, the UI view and what each service contributes today. |
| 7 | [`MOVIL.md`](MOVIL.md) | the phone: the one-liner installer, the tunnel and the relay, updating, restarting, verifying and the measured timings. |
| 8 | [`SECURITY.md`](SECURITY.md) | the security surface: the fail-closed cockpit, the credentials, the vault, the unsafe frontier, the IP rule and the gates that enforce them. |
| 9 | [`CI.md`](CI.md) | the CI: the workflows, the jobs, the gates, the known reds and flakes and how a change is verified. |
| 10 | [`RE.md`](RE.md) | the reverse-engineering material: the sources catalogued, the campaign, the dossier format and the licensing rule. |
| 11 | [`BACKLOG.md`](BACKLOG.md) and [`PLAN.md`](PLAN.md) | what is open, with its acceptance gate, and in what order the work goes. |
| 12 | [`HISTORIA.md`](HISTORIA.md) | the chronology of the work: what was measured and fixed, with dates and commit hashes where they can be verified. |

---

## The documents

Every `.md` of `docs/` is listed. The **area** is the subject; the **status** is the
classification of this index.

### Architecture

- [`API_V2.md`](API_V2.md) - The API v2 of the cockpit: why it exists, the authentication policy, the table of routes and the JSON contract of each one.
- [`ARQUITECTURA.md`](ARQUITECTURA.md) - What MegaDaemon is, which crates and modules exist, and how the daemon, the Web UI, the MCP surface and the phone fit together.
- [`BOARD_V1_DESIGN.md`](BOARD_V1_DESIGN.md) - Board v1: one board, one format, one state machine and one blocking model, with the migration of the three old boards.
- [`CONCURRENCY_PLAN_V15.md`](CONCURRENCY_PLAN_V15.md) - The v15 concurrency contract: the API v2 contract, the error envelope, the pagination and the auth semantics.
- [`DECISION_ACP.md`](DECISION_ACP.md) - The decision that our protocol dialect is canonical ACP v1 plus the mdaemon/ extensions, with the measurements behind it.
- [`DECISION_PANIC_UNWIND.md`](DECISION_PANIC_UNWIND.md) - The decision to keep panic = unwind in release, what it changes in the diagnosis and the stale comments it leaves behind.
- [`INVENTARIO_DEPLOY.md`](INVENTARIO_DEPLOY.md) - The inventory of deploy/, dist/, re_pipeline/, plugins/ and lto-decomp/, with every number counted.
- [`INVENTARIO_UI_CONFIG.md`](INVENTARIO_UI_CONFIG.md) - What is configurable and what is observable in MegaDaemon, counted from the code, and the 85 orphaned endpoints.
- [`PACKAGE_MANAGEMENT.md`](PACKAGE_MANAGEMENT.md) - The integrated package management: the single manifest standard, the sources, the update flow and the migration.
- [`PLAN_MITM_V2.md`](PLAN_MITM_V2.md) - The plan to recreate the MITM of md-mitm in the new iteration: what exists, the nine measured defects and the phases.
- [`PLAN_NATIVO_MOVIL.md`](PLAN_NATIVO_MOVIL.md) - The plan for native, optimized and reusable software: the five phases, the reuse map and the robustness requirements.
- [`REPORT_INTEL_WIRING.md`](REPORT_INTEL_WIRING.md) - The wiring of the shared intelligence crate: what is wired now, how it was measured and what was left out on purpose.
- [`UI_V2_SPEC.md`](UI_V2_SPEC.md) - The design of the cockpit UI v2 and the flow of the data it shows.

### Agent

- [`AGENTE.md`](AGENTE.md) - The agentic system: the loop, the effects, SEERE, the providers and the LLM gateway, the scheduler, the digest and the voice.
- [`AGENTIC_ARCHITECTURE.md`](AGENTIC_ARCHITECTURE.md) - The agentic architecture of MegaDaemon: the six gaps against the reference implementations and the roadmap with acceptance gates.
- [`CHATGPT_FORENSE.md`](CHATGPT_FORENSE.md) - The ChatGPT forensic archiver: the real file schema, the manifest, the commands, the knobs and the integrity and resume rules.
- [`CLIPBOARD.md`](CLIPBOARD.md) - The distributed clipboard (md-clipboard): the four capture routes, the model with expiration, deduplication, classification and encryption at rest.
- [`CONVERSACIONES.md`](CONVERSACIONES.md) - The conversation hub: the sources, the stores, the tools and routes, the UI view and what each service contributes today.
- [`CUOTA.md`](CUOTA.md) - The quota of the fleet: what the number is, how it is measured, the dump of the fleet and what the tool never does.
- [`DICCIONARIOS.md`](DICCIONARIOS.md) - The user dictionaries and the correction of errata: the module, the measurement on the phone, the corrector and the CLI.
- [`ENV_INTROSPECT.md`](ENV_INTROSPECT.md) - The env_introspect tool: how to ask the phone instead of guessing, the contract of the answer and the actions.
- [`F3_AGENTE_RECURSIVO.md`](F3_AGENTE_RECURSIVO.md) - F3, the recursive agentic LLM (the meta-agent): what it is, the constraints it respects, the tests and what is pending.
- [`F3_PRECIOS.md`](F3_PRECIOS.md) - F3, the price table of the fleet: the only one, with the source of every price and the models without a citable price.
- [`GRABACIONES_INDICE_Y_BACKUP.md`](GRABACIONES_INDICE_Y_BACKUP.md) - The recordings: the unified index, the reconciliation of each recorder, the routes on the phone and the safety backup.
- [`KNOBS.md`](KNOBS.md) - The knob system: declarative authorship, the gate that proves the code reads it, the memoized configuration and the self-tuning loop.
- [`LLM_SWITCH_PLAN.md`](LLM_SWITCH_PLAN.md) - Changing the LLM of SEERE: the measured results, the four candidates, the thresholds, the risks and the rollback.
- [`LOGIN.md`](LOGIN.md) - The login of the native apps: the design, the shape, the commands that would run on the phone, the recipes and what is not verified.
- [`SEERE_V11.md`](SEERE_V11.md) - SEERE from v10 to v11: the audit of 24 reproduced defects, the six design decisions and the end-to-end validation with a real 0.5B model.
- [`SYNC_CHATS_POR_SERVICIO.md`](SYNC_CHATS_POR_SERVICIO.md) - Where the data of each chat service lives and how far the synchronization goes, service by service.

### Phone

- [`ADB_HANDSHAKE_DIAG.md`](ADB_HANDSHAKE_DIAG.md) - ADB over TCP against Samsung: the exact diagnosis on the device and the proposed patch of the Rust client.
- [`AUTORREPARACION.md`](AUTORREPARACION.md) - The self-repair and the total update of the phone: the self-contained stack, the meta-build and the automatic diagnosis.
- [`BANCO_INSTALADOR.md`](BANCO_INSTALADOR.md) - The test bank of the mobile installer (tools/test-oneliner.sh): how it runs and the eight real bugs it uncovered.
- [`CONTINUO.md`](CONTINUO.md) - The continuous copy of the media and the notice of what was deleted: what it does, the knobs and the rules.
- [`DEPLOY_RUNBOOK_SAMSUNG.md`](DEPLOY_RUNBOOK_SAMSUNG.md) - The deployment runbook on the Samsung master instance: the order, the four traps that cost the deployment and the verification.
- [`DEVICE_DEPLOY.md`](DEVICE_DEPLOY.md) - The deployment on the device: from installed to persistent daemon, the remote API key, the deduplication and the state of each phase.
- [`FORENSE_ONLINE.md`](FORENSE_ONLINE.md) - Online forensics: diagnose and recover the mobile as root with a 43 KB C binary that installs from the release.
- [`INVENTARIO_EXHAUSTIVO.md`](INVENTARIO_EXHAUSTIVO.md) - What the backup collects from the phone, in priority P0 to P5, and what it does not collect and why.
- [`KDE_CONNECT_Y_SIN_PC.md`](KDE_CONNECT_Y_SIN_PC.md) - KDE Connect and the no-PC problem: the ladder of channels and how KDE Connect fits without duplicating the API.
- [`MOVIL.md`](MOVIL.md) - The phone: the one-liner installer, the tunnel and the relay, updating, restarting, verifying and the measured timings.
- [`PHONE_BACKUP_PLAN.md`](PHONE_BACKUP_PLAN.md) - The backup of the S21 Ultra by phases, with the measured weight of each phase and the space and time budget.
- [`PHONE_INVENTORY.md`](PHONE_INVENTORY.md) - The massive inventory of the S21 Ultra taken with root: the apps, the real weight of the data and the exact commands.
- [`RESCATE-TERMUX.md`](RESCATE-TERMUX.md) - The rescue of a phone with a damaged Termux: the command, the eight measured defects and what the coroner looked at wrongly.
- [`RESILIENCIA.md`](RESILIENCIA.md) - The resilience of the phone: the memory pressure and the tunnel, the five tactics, the knobs and what is broken right now.
- [`RESILIENCIA_P2P.md`](RESILIENCIA_P2P.md) - The P2P resilience design: the identity, the bus and the reconnection subsystem, with the state of the art it compares against.
- [`ROOT_OCCLUSION_MAGISK.md`](ROOT_OCCLUSION_MAGISK.md) - Root hiding and Magisk modules: what is hidden, what is not, the app-by-app verdict and the repeatable test bench.
- [`RUNBOOK_PRODUCCION.md`](RUNBOOK_PRODUCCION.md) - The production runbook of the local instance (the Samsung S21 Ultra is the master): the chain, the steps and the verification.
- [`SOFTWARE_INSTALLED.md`](SOFTWARE_INSTALLED.md) - The software installed on the phone, audited with the exact commands, and the absorption plan for each item.
- [`SOFTWARE_INVENTORY_VERDICT.md`](SOFTWARE_INVENTORY_VERDICT.md) - The verdict by app of the software inventory: KEEP, REIMPLEMENT IN RUST or UNINSTALL, produced by an executable tool.
- [`TELECOM_SMS_OTP_ANTISPAM.md`](TELECOM_SMS_OTP_ANTISPAM.md) - Telecom, SMS, OTP and antispam: what really works on the phone and what the law and the operator forbid.
- [`TELEMETRIA_DRIVE.md`](TELEMETRIA_DRIVE.md) - The telemetry to Drive and the auto-detection of ready: the module, the knobs and the measured answer of the phone.
- [`VERIFICACION_MOVIL_ONE_LINER.md`](VERIFICACION_MOVIL_ONE_LINER.md) - The verification of the one-liner on the phone: the checklist for the owner and what each check proves.

### Hardware

- [`ANDROID_EXYNOS2100_FINDINGS.md`](ANDROID_EXYNOS2100_FINDINGS.md) - The verified findings of the Exynos 2100: the VS4L ioctls of the vertex10 driver, the NPU, the TEE and the boot chain.
- [`BACKUP_100_STREAM.md`](BACKUP_100_STREAM.md) - The master plan for a 100 percent streaming backup to Google Drive, by level, without a local copy.
- [`BACKUP_FORMATS_CATALOG.md`](BACKUP_FORMATS_CATALOG.md) - The catalog of backup formats and what to reimplement in MegaDaemon, with the golden rule of reimplementing ideas and never code.
- [`BACKUP_NATIVO_PRUEBA.md`](BACKUP_NATIVO_PRUEBA.md) - The native backup v2 tested on the phone: what was backed up, the real bottleneck and the eight bugs the test found.
- [`BACKUP_PERFIL_Y_RAW.md`](BACKUP_PERFIL_Y_RAW.md) - The profile and raw pieces of the massive backup: the profiles P0 to P3, the upload that starts before the backup ends and the raw partitions.
- [`F1_DRIVE_STREAMING.md`](F1_DRIVE_STREAMING.md) - F1, the absolute backup to Drive in streaming, without local copies: the pieces and the acceptance criteria.
- [`KERNEL_NETHUNTER_PLAN.md`](KERNEL_NETHUNTER_PLAN.md) - The plan for an updated kernel and Kali NetHunter on the S21 Ultra: the measured state, the rollback point and the phases that do not touch the bootloader.
- [`KERNEL_NETHUNTER_RESEARCH.md`](KERNEL_NETHUNTER_RESEARCH.md) - The research on the kernels for the Exynos 2100 and NetHunter in 2026, with every source verified on the day.
- [`NPU_REAL.md`](NPU_REAL.md) - The real NPU of the Exynos 2100: what runs on it, what cannot, the ABI verified against AOSP and the verification protocol.
- [`NPU_RE_EXYNOS2100.md`](NPU_RE_EXYNOS2100.md) - The reverse-engineering findings of the NPU of the Exynos 2100 on the ROM: the execution path, the ENNC container and the ioctls.
- [`REPO_PRIVADO.md`](REPO_PRIVADO.md) - The private repository and the constant mirrors: the measured minutes per job, the cost, the private-ready updater and the owner.
- [`SWIFT_BACKUP_CRYPTO.md`](SWIFT_BACKUP_CRYPTO.md) - The cryptography of Swift Backup: the Argon2id ranges, the AEAD and exactly what is confirmed and what is not.
- [`SWIFT_BACKUP_FORMAT.md`](SWIFT_BACKUP_FORMAT.md) - The real measured format of Swift Backup: the algorithms, the AEAD, the byte-by-byte header layout and what is still missing.
- [`SWIFT_KOTLIN_MARSHALLING.md`](SWIFT_KOTLIN_MARSHALLING.md) - The real marshalling of the SBA1 header in Kotlin, measured against the ARM64 writer.
- [`SWIFT_SBA1_HEADER_ARM64.md`](SWIFT_SBA1_HEADER_ARM64.md) - The layout of the SBA1 header, measured in the ARM64 writer, with the offsets and the widths of the fields.
- [`W3_BACKUP_HANDOFF.md`](W3_BACKUP_HANDOFF.md) - The handoff of the W3 transfer for the S21 Ultra backup, entering through the W2 inventory.
- [`W3_BROWSERS.md`](W3_BROWSERS.md) - W3, the browsers: the real inventory, the copy and the synchronization of the browser data.
- [`W3_W4_BACKUP_ROM.md`](W3_W4_BACKUP_ROM.md) - W3 and W4: the ultra-complete backup and the ROM migration, with the anti-brick criteria.
- [`driver_port_matrix.md`](driver_port_matrix.md) - The portability matrix of the proprietary drivers (Samsung 5.4 to newer kernels) and what each port costs.
- [`npu-research.md`](npu-research.md) - The research on whether the NPU of this device can really be used, and what the answer changes.
- [`npu_eden_vs4l_stack.md`](npu_eden_vs4l_stack.md) - The Exynos 2100 NPU user stack: EDEN, VS4L on /dev/vertex10 and the authentication path, measured on the device.

### Security

- [`ACP_VENDOR.md`](ACP_VENDOR.md) - Why the canonical ACP schema is vendored inside the repository: the problem, the decision and how to check it.
- [`ACP_VENDOR_LICENSE.md`](ACP_VENDOR_LICENSE.md) - The license and the attribution notice of the vendored ACP schema, with the modifications.
- [`AUDIT_UNSAFE_FRONTERA.md`](AUDIT_UNSAFE_FRONTERA.md) - The unsafe frontier of the Rust crate: the rule, the measured census before and after and the recipes for what is left.
- [`CERTIFICADOS_Y_SEDES_ELECTRONICAS.md`](CERTIFICADOS_Y_SEDES_ELECTRONICAS.md) - Certificates and electronic offices: what can be automated, what cannot, and the official URL that verifies each claim.
- [`CERT_SYNC_EN_NODOS.md`](CERT_SYNC_EN_NODOS.md) - The synchronization of certificates between nodes: the flow, the audit trail, the consent matrix and the legal frontier.
- [`EXTENSIONES_PROPIETARIAS.md`](EXTENSIONES_PROPIETARIAS.md) - Proprietary material: the index and the rule (document yes, copy no), the AST-to-Rust conversion and the gate that enforces it.
- [`OPERACIONES_WEB.md`](OPERACIONES_WEB.md) - The operations from the Web UI: the credentials, the rescue and the maintenance, with the control-plane routes and how it is verified.
- [`PORTES-TANDA6-LICENCIAS.md`](PORTES-TANDA6-LICENCIAS.md) - The licenses and the attribution notices of the batch 6 ports, per file.
- [`QA_SECURITY_HARNESS_SPEC.md`](QA_SECURITY_HARNESS_SPEC.md) - The specification of the QA and security harness: what exists today, the manual-to-daemon matrix and the design of the three audit modules.
- [`ROTACION-CREDENCIALES.md`](ROTACION-CREDENCIALES.md) - The rotation of the exposed credentials: the inventory, the exact procedure per credential and the check that proves the revocation.
- [`SECURITY.md`](SECURITY.md) - The security entry point: the cockpit fail-closed model, the credentials, the vault, the unsafe frontier, the IP rule and the secret gates.
- [`SIGNING_VERIFICATION.md`](SIGNING_VERIFICATION.md) - The electronic signature verification on a real Samsung artifact: the three signatures, what is still unimplemented and the vault reclassification.
- [`VAULT-RUST-AUDIT.md`](VAULT-RUST-AUDIT.md) - The audit of the Rust port of the credential vault and its guard: what the code guarantees and what it does not.

### CI and quality

- [`CI.md`](CI.md) - The workflows and jobs, what each gate does, the known reds and flakes, the sandbox limits and how a change is verified.

### Reverse engineering

- [`APK_ANALYZER_SPEC.md`](APK_ANALYZER_SPEC.md) - The specification of the APK scanner (apk_inventory): the public contract, the blocks it returns, the risk model and the verdict engine.
- [`APK_OBFUSCATION_PLAYBOOK.md`](APK_OBFUSCATION_PLAYBOOK.md) - The playbook of Android obfuscation, packing and patching: every signature, what it looks for, where and how it anchors.
- [`APP_INTEL_PATCHER_TOOLKITS.md`](APP_INTEL_PATCHER_TOOLKITS.md) - The detectors of repackaged patching toolkits (the Lucky Patcher family) and the API that exposes them.
- [`BENCHMARK_AGENTICO_59_PROYECTOS.md`](BENCHMARK_AGENTICO_59_PROYECTOS.md) - The agentic benchmark of 59 projects and 7 RE products: the measured table, the licenses and what to take from each one.
- [`CATALOGO_AGENTES_CODIGO.md`](CATALOGO_AGENTES_CODIGO.md) - The measured catalog of the coding agents, with the method, the figures and the raw data.
- [`CODIGO-GO-REGENERADO.md`](CODIGO-GO-REGENERADO.md) - How the Antigravity Go binary becomes navigable regenerated code: the pipeline, the commands and the measured coverage.
- [`DISENO_PATRONES_CLI_RUST.md`](DISENO_PATRONES_CLI_RUST.md) - The design of the agent-CLI patterns for MegaDaemon: where each pattern goes and what is already done that way.
- [`ENTREGA_MODULO_GO.md`](ENTREGA_MODULO_GO.md) - The delivery of the regenerated Go module: the artifact, the hashes and the three verification steps.
- [`GHIDRA_SUPPORT.md`](GHIDRA_SUPPORT.md) - The support of headless Ghidra in MegaDaemon: what it resolves, the hard module rules, the JDK trap and what is not proven.
- [`GO_REVERSE_ENGINEERING.md`](GO_REVERSE_ENGINEERING.md) - Reverse engineering of Go binaries: the adversarial audit, the final architecture and the tools of the repository.
- [`INTEGRATION_STATUS.md`](INTEGRATION_STATUS.md) - The traceability from the discovery to the code: where each finding lives and who closes it.
- [`INYECCION-HOOKS-PTRACE.md`](INYECCION-HOOKS-PTRACE.md) - The live instrumentation of the Antigravity process with ptrace: the three pieces, the GOT patch, the NDJSON and the install.
- [`INYECCION-HOOKS.md`](INYECCION-HOOKS.md) - The hook injection engine in Rust with frida-gum: the payload, the tools, the build requirements and the measured state.
- [`LS_AUTH_RUST.md`](LS_AUTH_RUST.md) - The authentication semantics of the Antigravity language server, in Rust: the contract and the test that checks it against the Go.
- [`MARINA_PATCHER_ANALYSIS.md`](MARINA_PATCHER_ANALYSIS.md) - The static analysis of Marina Patcher: what it really is, its 22 hardcoded URLs, the AOSP test keys and its 20 permissions.
- [`PATRONES_CLI_RUST_DEFINICION.md`](PATRONES_CLI_RUST_DEFINICION.md) - The definition of the ten agent-CLI patterns in Rust, with the file of MegaDaemon each one lands in.
- [`PROTO-REGENERADO.md`](PROTO-REGENERADO.md) - The .proto files and the Go code recovered from the Antigravity binary, with the measured figures and the reproduction.
- [`RE-MASIVO.md`](RE-MASIVO.md) - Massive per-app RE: the prioritization heuristic, the budget, the log and the digest that goes to the model.
- [`RE.md`](RE.md) - The reverse-engineering material: the sources catalogued, the campaign, the dossier format and the licensing rule.
- [`RECONSTRUCCION_MULTI_METODO.md`](RECONSTRUCCION_MULTI_METODO.md) - The multi-method reconstruction of the Antigravity binary: Ghidra, Rizin, DiE and Binwalk compared, and how they are fused.
- [`REPO_TRIAGE.md`](REPO_TRIAGE.md) - The triage of 67 reference repositories: the URL, the verified license, the language, the relevance and the destination in the daemon.
- [`REVIEW_FIX_MOVIL.md`](REVIEW_FIX_MOVIL.md) - The adversarial review of deploy/fix-movil.sh and deploy/fix-entorno.sh, with the blockers that make the script fail.
- [`RE_ACP.md`](RE_ACP.md) - The reference contract of ACP (Agent Client Protocol): the negotiation, the methods, the content blocks and the session lifecycle.
- [`RE_ACP_COMPARADO.md`](RE_ACP_COMPARADO.md) - ACP compared: Devin, acpira and MiniMax Code against the canonical, method by method and across the 42 agents of the registry.
- [`RE_CARGADOR_MULTIECOSISTEMA.md`](RE_CARGADOR_MULTIECOSISTEMA.md) - The multi-ecosystem loader of rules, skills and MCP: the two measured lists, the unified rule format and the precedence rules.
- [`RE_CLAUDE_CODE_231_DECOMPILADO.md`](RE_CLAUDE_CODE_231_DECOMPILADO.md) - Claude Code 2.1.331 decompiled and deobfuscated: the method, the 28 SDK tools, the system prompt and the slash commands.
- [`RE_CLAUDE_CODE_2_1_331.md`](RE_CLAUDE_CODE_2_1_331.md) - The reverse engineering of the Claude Code 2.1.331 binary and what MegaDaemon takes from it.
- [`RE_CLAUDE_CODE_CONTRATOS.md`](RE_CLAUDE_CODE_CONTRATOS.md) - The measured contracts of Claude Code 2.1.332: the tools, the hook events, the permission model and the 1,098 environment variables.
- [`RE_CODEX_CONTRATOS.md`](RE_CODEX_CONTRATOS.md) - The measured contracts of Codex 0.172.0: the subcommands, the hooks, the sandbox, the tools and the environment variables.
- [`RE_CODEX_SIMBOLADO.md`](RE_CODEX_SIMBOLADO.md) - The symbolized reverse engineering of Codex 0.172.0: from a stripped binary to 356,133 named functions and a source-file map.
- [`RE_CURSOR_CONTRATOS.md`](RE_CURSOR_CONTRATOS.md) - The contracts of Cursor 3.32.4: the extension manifest, the rules, the skills, the hooks and the protocol.
- [`RE_DEEPSEEK_CONTRATOS.md`](RE_DEEPSEEK_CONTRATOS.md) - The measured contracts of DeepSeek-Reasonix: the tools, the eight safety subsystems, the permission model and the internal contract.
- [`RE_DEVIN_CLI_RUST.md`](RE_DEVIN_CLI_RUST.md) - The architecture of the Devin CLI in Rust (262 MB inside the package): the crates, the agent core and the provider layer.
- [`RE_DEVIN_DESKTOP_CONTRATOS.md`](RE_DEVIN_DESKTOP_CONTRATOS.md) - The contracts of Devin Desktop 3.15.14 (ex-Windsurf): the rename, the asar, the extensions, the rules, the MCP and the hooks.
- [`RE_EXYNOS2100_LIVE_DEVICE.md`](RE_EXYNOS2100_LIVE_DEVICE.md) - The real artifacts of the Exynos 2100 taken from the live S21 Ultra: the TEE, the boot chain and the NPU.
- [`RE_EXYNOS2100_ROMASTERS.md`](RE_EXYNOS2100_ROMASTERS.md) - The reverse engineering of the Exynos 2100 and why ensure_live_shm() panics, with the proposed diff and the test that demonstrates it.
- [`RE_FUNCIONES_IRRECONSTRUIBLES.md`](RE_FUNCIONES_IRRECONSTRUIBLES.md) - The 103 functions that no engine can decompile, why each one fails, and the hypotheses that were measured and disproved.
- [`RE_GASTO_DATOS_JAZZTEL.md`](RE_GASTO_DATOS_JAZZTEL.md) - The reverse engineering and the design of the Jazztel data-spend control: the Android subsystem, the operator and the ten findings that change the design.
- [`RE_LUCKY_PATCHER.md`](RE_LUCKY_PATCHER.md) - The reverse engineering of Lucky Patcher and the patching frameworks, with the evidence: the signing SDK, the endpoints and the embedded keys.
- [`RE_MEJORAR_PROGRESIVO.md`](RE_MEJORAR_PROGRESIVO.md) - How to improve the RE code progressively: the measured state by engine, where each piece lives and the worklist.
- [`RE_METODOS_Y_HERRAMIENTAS.md`](RE_METODOS_Y_HERRAMIENTAS.md) - The RE methods and tools: the sanctioned engine of MegaDaemon, the second engine for verification, and the measured environment.
- [`RE_MINIMAX_CODE_CONTRATOS.md`](RE_MINIMAX_CODE_CONTRATOS.md) - The measured contracts of MiniMax Code 0.8.0: the ACP launcher dialect, the built-in agents, the skills and the computer use.
- [`RE_MINIMAX_SPEC_NORMATIVO.md`](RE_MINIMAX_SPEC_NORMATIVO.md) - The normative specification of the queue, the delegation and the goal, taken from the source of MiniMax Code.
- [`RE_PATRONES_RUST.md`](RE_PATRONES_RUST.md) - Three patterns of the Devin Rust CLI, concreted: the effects manager, the cache keepalive and the session as a forest.
- [`RE_SECURE_WORLD_INVENTORY.md`](RE_SECURE_WORLD_INVENTORY.md) - The secure-world inventory of the S21 Ultra: the seven partitions, the EFS routes, the hashes and no key material.
- [`SAMSUNG_APK_DEOBFUSCATION.md`](SAMSUNG_APK_DEOBFUSCATION.md) - The deobfuscation of the Samsung apps on the real device: the measured constant-to-name mapping and the tools already installed.
- [`VERIFICACION_AGENTES.md`](VERIFICACION_AGENTES.md) - The verification of the agents of MegaDaemon: what each engine covers and the modules that no agent covers.

### Antigravity

- [`ANTIGRAVITY_APROVECHABLE.md`](ANTIGRAVITY_APROVECHABLE.md) - Antigravity as a fleet engine: the real API, the authentication, the obfuscated model ids and the recipe for the superloop.
- [`ANTIGRAVITY_ASIMILACION.md`](ANTIGRAVITY_ASIMILACION.md) - How MegaDaemon absorbs Antigravity: the duplication inventory, the canonical module per capability and the five checkpoints that keep the IDE dependent.
- [`ANTIGRAVITY_BACKLOG.md`](ANTIGRAVITY_BACKLOG.md) - The Antigravity backlog recovered from the phone by root on 2026-11-22, with the diagnosis of how it was cut.
- [`ANTIGRAVITY_BINARIES.md`](ANTIGRAVITY_BINARIES.md) - The exhaustive catalog of the Antigravity binaries and of the 14 language-server versions, with hashes and chronology.
- [`ANTIGRAVITY_BINARIO_LEGIBLE.md`](ANTIGRAVITY_BINARIO_LEGIBLE.md) - The Antigravity binary at 100 percent readability: the packages that matter, the model catalog location and the RPCs the daemon uses.
- [`ANTIGRAVITY_DESOBFUSCACION.md`](ANTIGRAVITY_DESOBFUSCACION.md) - The deobfuscation of the Antigravity shared object: what is binary, the truth of the addresses, the code map, the recovered protobuf and what is left.
- [`ANTIGRAVITY_DOCTRINA_Y_CONTINUIDAD.md`](ANTIGRAVITY_DOCTRINA_Y_CONTINUIDAD.md) - The continuity doctrine: the non-negotiable rules, where the backlog lives and how any agent continues in any session.
- [`ANTIGRAVITY_HARNESS.md`](ANTIGRAVITY_HARNESS.md) - The local capture harness for the real language server: the network isolation, the state files it writes and the measured auth gate.
- [`ANTIGRAVITY_HOOKING.md`](ANTIGRAVITY_HOOKING.md) - Hooking Antigravity: what hooking is, the ports, how to switch it on and off, and the catalog of errors with their cause.
- [`ANTIGRAVITY_INTEL.md`](ANTIGRAVITY_INTEL.md) - The Antigravity client com.agy on the phone: the inventory, the protocol it speaks, the credential structure and the MCP bridge.
- [`ANTIGRAVITY_LINEAGE.md`](ANTIGRAVITY_LINEAGE.md) - The name genealogy of Antigravity: what the binary really says about Jetski and about Google.
- [`ANTIGRAVITY_PRODUCTS.md`](ANTIGRAVITY_PRODUCTS.md) - The catalog of Antigravity products, surfaces and components, with what was measured for each one.
- [`ANTIGRAVITY_REPACK.md`](ANTIGRAVITY_REPACK.md) - How to repackage the Antigravity app so that the engine is ours: the build pipeline, the three injection points and the signature.
- [`ANTIGRAVITY_TEST_SUITE.md`](ANTIGRAVITY_TEST_SUITE.md) - The automated test suite of the language server: the measured RPC contract, the state of the suite and the online mode.
- [`ECOSYSTEM_PROJECTS.md`](ECOSYSTEM_PROJECTS.md) - The measured catalog of the Antigravity ecosystem (forges, patches, proxies, deobfuscators) and the cross-validation of our patch.
- [`MITM-SQLITE-Y-PROXY.md`](MITM-SQLITE-Y-PROXY.md) - The MITM of SQLite and the real proxy of Antigravity: the bind mount, agyshim as a proxy and the fake .so.
- [`antigravity-ecosystem-catalog.md`](antigravity-ecosystem-catalog.md) - The technical catalog of the Antigravity ecosystem: the forks, the patches, the proxies and the deobfuscators that were cloned and measured.

### Backlog

- [`BACKLOG.md`](BACKLOG.md) - The living backlog: every lane, every open item, with its state and its acceptance gate.
- [`BACKLOG_AGENTE_EN_MEGADAEMON.md`](BACKLOG_AGENTE_EN_MEGADAEMON.md) - The backlog of the agent inside MegaDaemon: what exists, what is missing and the items with their acceptance gate.
- [`BACKLOG_AGENTE_EN_MEGADAEMON_ANTIGRAVITY.md`](BACKLOG_AGENTE_EN_MEGADAEMON_ANTIGRAVITY.md) - The addendum to the backlog of the agent inside MegaDaemon, for the Antigravity mobile engine.
- [`IDEAS_BACKLOG.md`](IDEAS_BACKLOG.md) - **DUPLICATE** of [`BACKLOG.md`](BACKLOG.md) - The index of ideas of 2026-11-20; superseded by the living backlog, and read by tools/estado.sh so it stays.
- [`MASTER_PLAN.md`](MASTER_PLAN.md) - **OBSOLETE** of [`PLAN.md`](PLAN.md) - The consolidated strategic plan of v14; superseded by the v15 and v16 master plans and now by docs/PLAN.md.
- [`PENDIENTES_FLOTA.md`](PENDIENTES_FLOTA.md) - The pendings of the fleet: the measured census of the sessions and the branches, what is already integrated and the shell left to migrate to Rust.
- [`PLAN.md`](PLAN.md) - The master plan: the order of the work and the rules that decide it.

### Operating the repository

- [`CONNECT_PRIMARY_SAMSUNG.md`](CONNECT_PRIMARY_SAMSUNG.md) - How an external agent connects to the master instance: the six facts, the three paths and the rules of coexistence.
- [`COORDINATION.md`](COORDINATION.md) - The coordination board: the single shared point of truth between sessions and agents, with one line per agent.
- [`EXTERNAL_AGENT_PROMPT_FINAL.md`](EXTERNAL_AGENT_PROMPT_FINAL.md) - The prompt for the external Android reverse-engineering agent: the copy-and-paste block and the verified state of the instance.
- [`INVENTARIO_DRIVE_Y_WORKTREES.md`](INVENTARIO_DRIVE_Y_WORKTREES.md) - The inventory of the private Drive, the worktrees and the RE corpus, with what was uploaded and what was not reviewed.
- [`OPERATIVA.md`](OPERATIVA.md) - How to work in this shared repository: the commit rule, the secrets, the push and how to read the CI verdict.
- [`ORDEN_IMPERATIVA_GLOBAL.md`](ORDEN_IMPERATIVA_GLOBAL.md) - The standing imperative order of the owner: no phantoms, token efficiency, no saturation of the environment, coordination and secrets.
- [`PROTOCOLO_FLOCKA.md`](PROTOCOLO_FLOCKA.md) - The protocol of the fleet: the six rules that stop the agents from stepping on each other, and what an agent earns.
- [`WORKSPACE_NORM.md`](WORKSPACE_NORM.md) - The work norm of the single Antigravity workspace: where everything lives and how the agents work in it.

### History

- [`HISTORIA.md`](HISTORIA.md) - The chronology of the work: what was measured and fixed, with dates and commit hashes where they can be verified.
- [`historico/README.md`](historico/README.md) - What this folder is: the dated records that must stay but are not the current state, and the rule for reading them.

### Audits (dated)

- [`AUDITORIA-CALIDAD-2026-11-23.md`](AUDITORIA-CALIDAD-2026-11-23.md) - **HISTORICAL** of [`CI.md`](CI.md) - The quality audit of the rust-core crate of 2026-11-23: the table of findings and the 32 commits, one per bug.
- [`AUDITORIA-RAMAS-2026-11-23.md`](AUDITORIA-RAMAS-2026-11-23.md) - **HISTORICAL** of [`OPERATIVA.md`](OPERATIVA.md) - The branch audit of 2026-11-23: 81 branches classified by whether they merge cleanly.
- [`AUDIT_ADVERSARIAL_V15.md`](AUDIT_ADVERSARIAL_V15.md) - **HISTORICAL** of [`AGENTE.md`](AGENTE.md) - The exhaustive adversarial audit of v15: the three discoveries that changed the plan, the counts by class and the P0, all closed.
- [`AUDIT_LLM_V16.md`](AUDIT_LLM_V16.md) - **HISTORICAL** of [`AGENTE.md`](AGENTE.md) - The adversarial audit of the chat and LLM part of v16: the six questions answered and the defects one by one.
- [`AUDIT_V13_1.md`](AUDIT_V13_1.md) - **HISTORICAL** of [`AGENTE.md`](AGENTE.md) - The adversarial audit of v13.0 to v13.1: 20 findings with the executable evidence and the fixes.
- [`AUDIT_V14_UI_HTTP.md`](AUDIT_V14_UI_HTTP.md) - **HISTORICAL** of [`SECURITY.md`](SECURITY.md) - The third audit round, on the UI, HTTP, MCP and the suppliers: the findings with their reproduction.

### Measurements

- [`medidas/cursor/01_manifiesto_extensiones.md`](medidas/cursor/01_manifiesto_extensiones.md) - The measured extension manifest and entry points of Cursor.
- [`medidas/cursor/02_rules_skills_modes.md`](medidas/cursor/02_rules_skills_modes.md) - The measured rules, skills and custom modes of Cursor.
- [`medidas/cursor/03_hooks.md`](medidas/cursor/03_hooks.md) - The measured hooks of Cursor: where they live and their exact format.
- [`medidas/cursor/04_mcp.md`](medidas/cursor/04_mcp.md) - The measured MCP configuration of Cursor: the placement, the schema and the protocol.
- [`medidas/cursor/05_tools.md`](medidas/cursor/05_tools.md) - The measured tools of Cursor and their declarations.
- [`medidas/cursor/06_endpoints_contexto.md`](medidas/cursor/06_endpoints_contexto.md) - The measured endpoints and context of Cursor.
- [`medidas/cursor/08_licencia_precios.md`](medidas/cursor/08_licencia_precios.md) - The measured license and the prices of Cursor, with the original names preserved.
- [`medidas/cursor/09_daemon_protocolo.md`](medidas/cursor/09_daemon_protocolo.md) - The measured daemon protocol of Cursor.
- [`medidas/cursor/10_protocolo_mcp_stateless.md`](medidas/cursor/10_protocolo_mcp_stateless.md) - The measured stateless MCP protocol of Cursor.
- [`medidas/cursor/README.md`](medidas/cursor/README.md) - The index of the measured dossier of Cursor: what each file measured, with the date and the source.

### Research

- [`research/README.md`](research/README.md) - The index of the research dossiers: the master SM-G998B dossier, the root migration, the ROM matrix and the automation bridge.
- [`research/android/SM-G998B_PHASE_A_INVENTORY.md`](research/android/SM-G998B_PHASE_A_INVENTORY.md) - The Phase A inventory of the SM-G998B, measured live on the device.
- [`research/automation/SHELLY_CLOSEPAW_ANTIGRAVITY.md`](research/automation/SHELLY_CLOSEPAW_ANTIGRAVITY.md) - The installation of SPIC, Shelly and ClosePaw and the integration with Antigravity.
- [`research/automation/closepaw-antigravity-native-patch.md`](research/automation/closepaw-antigravity-native-patch.md) - The native patch of ClosePaw for Antigravity.
- [`research/megadaemon/MONOLITH_RESURRECTION_ROADMAP.md`](research/megadaemon/MONOLITH_RESURRECTION_ROADMAP.md) - The roadmap to bring the monolith back under 20 MB, with the measured state.
- [`research/roms/S21_ULTRA_ROM_RECOVERY_GPU_MATRIX.md`](research/roms/S21_ULTRA_ROM_RECOVERY_GPU_MATRIX.md) - The zero-trust matrix of the ROMs, the recovery and the GPU of the S21 Ultra.
- [`research/root/MIGRATION_KITSUNE_LSPOSED.md`](research/root/MIGRATION_KITSUNE_LSPOSED.md) - The migration from Kitsune Mask to Magisk and from LSPosed to Vector, step by step.

### Reference material

- [`aosp_ref/README.md`](aosp_ref/README.md) - The AOSP reference material vendored for the ADB client, and why.
- [`aosp_ref/packages_modules_adb_17/protocol.md`](aosp_ref/packages_modules_adb_17/protocol.md) - The protocol of the AOSP ADB client, quoted from the AOSP source, as the reference of our own client.

### Pointers left behind

These three files stay at their old path with a pointer to their successor, so that every
external reference keeps working.

- [`INDICE.md`](INDICE.md) - **POINTER** to [`README.md`](README.md) - the old index; its content is in `historico/INDICE.md`.
- [`RESILIENCE.md`](RESILIENCE.md) - **POINTER** to [`RESILIENCIA.md`](RESILIENCIA.md) - the channel ladder was merged into the resilience document.
- [`INJECTION-HOOKS.md`](INJECTION-HOOKS.md) - **POINTER** to [`INYECCION-HOOKS.md`](INYECCION-HOOKS.md) - it repairs the dangling reference of `.github/workflows/build.yml`.

### Folders that carry data, not prose

- [`corpus/`](corpus/) - the searchable corpus of the conversations of the fleet (94 session
  transcripts, the index, the facts and the keyword tables). It is a data set, not
  documentation, so it is listed as one entry: see [`corpus/README.md`](corpus/README.md),
  [`corpus/FACTS.md`](corpus/FACTS.md) and [`corpus/INDEX.md`](corpus/INDEX.md).
- [`medidas/cursor/`](medidas/cursor/) - the measured dossier of Cursor, one file per
  surface: see [`medidas/cursor/README.md`](medidas/cursor/README.md).
- [`research/`](research/) - the research dossiers of the last cycle (the SM-G998B master
  dossier, the root migration, the ROM matrix, the automation bridge): see
  [`research/README.md`](research/README.md).
- [`aosp_ref/`](aosp_ref/) - the AOSP reference quoted for the ADB client: see
  [`aosp_ref/README.md`](aosp_ref/README.md).
- [`historico/`](historico/) - the dated records: **not** the current state. The rule of
  that folder is in [`historico/README.md`](historico/README.md).
- [`assets/`](assets/), [`patches/`](patches/) - images and patch files, not documents.

---

## What was reorganized on 2026-12-11

| | Count |
|---|---|
| Documents in `docs/` before | 338 |
| Dated records moved to `docs/historico/` | 54 |
| Duplicates merged into their successor | 11 documents into 8 successors |
| Pointers left behind at the old path | 2 |
| Entry points created | 3 (`SECURITY.md`, `historico/README.md`, `INJECTION-HOOKS.md`) |
| Index | this file (it replaces `INDICE.md`, whose content is in `historico/`) |

The full inventory (path, size, last change, classification and successor) is in
[`../REPORT.md`](../REPORT.md).

## The principle that governs all of this

> Promising in the telemetry what the code does not do is a **bug**.
> Every claim in these documents is backed by an executable test, by a measurement with
> its source, or it is marked as not verified.
