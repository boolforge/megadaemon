# Historical records

> **What this is:** the folder of the dated records of MegaDaemon: the audits, the session
> notes, the plans that were executed and the measurements of a specific day. They stay
> because they are the evidence of what was done and when.
> **Who should read it:** someone looking for what was true on a given date, or looking for
> the reasoning behind a decision that is already in the code.
> **Measured vs claimed:** every file here was measured when it was written. None of it was
> re-measured, and none of it describes the current tree.
> **Status:** CURRENT (as a folder). Each file inside carries its own header with the date,
> the successor and the reason it was moved.

---

## The rule of this folder

1. **Nothing here is the truth about today.** If a file in this folder disagrees with a
   document outside it, the document outside it is right.
2. **Nothing was deleted.** A document that was merged into its successor was moved here
   with its full text intact; the successor says which facts were carried over and where.
3. **Every file states its successor.** The header of each file names the document that
   replaced it and the reason.
4. **The date is the key.** The name or the header of the file carries the date of the
   measurement. A file without a date is not a record: it belongs outside.

## How to use it

- You want the **current** state of something: start at [`../README.md`](../README.md).
- You want the **reasoning** behind a decision that is already implemented: search here by
  the name of the module or of the decision.
- You want to **know whether something was true on a date**: the file with that date is the
  answer, and its own header says how far it can be trusted.

## The index of this folder

| File | What it records | Successor |
|---|---|---|
| [`ADJUNTOS.md`](ADJUNTOS.md) | REPORT — the lane A19 (every attachment of every conversation, extracted and saved) | [CONVERSACIONES.md](../CONVERSACIONES.md) |
| [`AGENTE_EXTERNO_TAREAS.md`](AGENTE_EXTERNO_TAREAS.md) | Task prompt for an EXTERNAL AGENT connecting to the MASTER instance (Samsung) | [CONNECT_PRIMARY_SAMSUNG.md](../CONNECT_PRIMARY_SAMSUNG.md) |
| [`ANTIGRAVITY_EN_EL_MOVIL.md`](ANTIGRAVITY_EN_EL_MOVIL.md) | ANTIGRAVITY: what's inside (measured on mobile, 2026-11-21/22) | [ANTIGRAVITY_INTEL.md](../ANTIGRAVITY_INTEL.md) |
| [`ANTIGRAVITY_ERRORES_20261127.md`](ANTIGRAVITY_ERRORES_20261127.md) | Antigravity: the 4 errors from the capture of 2026-11-27 (MEASURED) | [ANTIGRAVITY_HOOKING.md](../ANTIGRAVITY_HOOKING.md) |
| [`ANTIGRAVITY_PENDIENTE_20261127.md`](ANTIGRAVITY_PENDIENTE_20261127.md) | Antigravity: what's left to do (2026-11-27, RE agent closing) | [BACKLOG.md](../BACKLOG.md) |
| [`ANTIGRAVITY_WORKSPACE_README.md`](ANTIGRAVITY_WORKSPACE_README.md) | Antigravity — workspace único | [RE.md](../RE.md) |
| [`AUDIT_DELEGACION_V14.md`](AUDIT_DELEGACION_V14.md) | Auditoría P1.3 — Delegación parasitaria (`src/delegate.rs`) | [AGENTE.md](../AGENTE.md) |
| [`AUDIT_ENJAMBRE_V14.md`](AUDIT_ENJAMBRE_V14.md) | Swarm audit v14 — why it is "not moving" and what to do now | [OPERATIVA.md](../OPERATIVA.md) |
| [`AUDIT_HARNESS_V13_4.md`](AUDIT_HARNESS_V13_4.md) | Auditoría de la capa harness/MCP — v13.4 | [AGENTE.md](../AGENTE.md) |
| [`AUDIT_ROUND2_VOICE.md`](AUDIT_ROUND2_VOICE.md) | AUDITORÍA ADVERSARIAL · ROUND 2 (voz, índice, instalador, causa del 502) | [AGENTE.md](../AGENTE.md) |
| [`AUDIT_V13_2.md`](AUDIT_V13_2.md) | MegaDaemon v13.2 — Auditoría adversarial (hardware/servidor + harness SEERE) | [AGENTE.md](../AGENTE.md) |
| [`BACKLOG-AUTORREPARACION-AGENTICA.md`](BACKLOG-AUTORREPARACION-AGENTICA.md) | Agentic self-repair — what is done and what is left | [BACKLOG.md](../BACKLOG.md) |
| [`BACKLOG-MEGADAEMON-INTEGRACION.md`](BACKLOG-MEGADAEMON-INTEGRACION.md) | AGENT BACKLOG (MITM + proxy) — what the user requested | [BACKLOG.md](../BACKLOG.md) |
| [`CALL_RECORDING_PRECONFIG.md`](CALL_RECORDING_PRECONFIG.md) |  | [GRABACIONES_INDICE_Y_BACKUP.md](../GRABACIONES_INDICE_Y_BACKUP.md) |
| [`CONNECT_EXTERNAL_AGENT.md`](CONNECT_EXTERNAL_AGENT.md) | Connection prompt for an agent external to your MegaDaemon instance | [CONNECT_PRIMARY_SAMSUNG.md](../CONNECT_PRIMARY_SAMSUNG.md) |
| [`CONNECT_EXTERNAL_AGENT_ANDROID_RE.md`](CONNECT_EXTERNAL_AGENT_ANDROID_RE.md) | Agente externo de Reverse Android → instancia MAESTRA de MegaDaemon (Samsung) | [CONNECT_PRIMARY_SAMSUNG.md](../CONNECT_PRIMARY_SAMSUNG.md) |
| [`CONNECT_EXTERNAL_AGENT_SAMSUNG.md`](CONNECT_EXTERNAL_AGENT_SAMSUNG.md) | Connecting an external agent to the MASTER instance (Samsung) | [CONNECT_PRIMARY_SAMSUNG.md](../CONNECT_PRIMARY_SAMSUNG.md) |
| [`CONTINUIDAD_CALIDAD_2026-12-06.md`](CONTINUIDAD_CALIDAD_2026-12-06.md) | CONTINUIDAD - calidad del repo (2026-12-06) | [CI.md](../CI.md) |
| [`CUENTAS.md`](CUENTAS.md) | REPORT — the lane A17/A18 (the accounts of the services) | [CONVERSACIONES.md](../CONVERSACIONES.md) |
| [`DNS_DIAG_20261120.md`](DNS_DIAG_20261120.md) | Broken DNS on mobile (blocks downloads, apt, NetHunter and ADB by IP) | [MOVIL.md](../MOVIL.md) |
| [`DOMINIO_ANTIGRAVITY.md`](DOMINIO_ANTIGRAVITY.md) | How MegaDaemon dominates the Antigravity environment (without erasing it) | [ANTIGRAVITY_ASIMILACION.md](../ANTIGRAVITY_ASIMILACION.md) |
| [`ESTADO_20261122.md`](ESTADO_20261122.md) | Actual status — 2026-11-22 (quota session sold out) | [PLAN.md](../PLAN.md) |
| [`EXTERNAL_AGENT_BACKLOG.md`](EXTERNAL_AGENT_BACKLOG.md) | CONCRETE BACKLOG for the EXTERNAL agent (external RE node) | [BACKLOG.md](../BACKLOG.md) |
| [`EXTERNAL_AGENT_EXYNOS_PRIORITY.md`](EXTERNAL_AGENT_EXYNOS_PRIORITY.md) | Prompt for an external agent: swarm priority RE node (Samsung/Exynos 2100) | [CONNECT_PRIMARY_SAMSUNG.md](../CONNECT_PRIMARY_SAMSUNG.md) |
| [`EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md`](EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md) | PROMPT FOR EXTERNAL AGENT — ChatGPT Forensic Archiver within MegaDaemon | [CHATGPT_FORENSE.md](../CHATGPT_FORENSE.md) |
| [`EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md`](EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md) | PROMPT DE CONTINUACIÓN — Archivador forense de ChatGPT en MegaDaemon | [CHATGPT_FORENSE.md](../CHATGPT_FORENSE.md) |
| [`GMAIL.md`](GMAIL.md) | REPORT — the lane of GMAIL (MegaDaemon) | [CONVERSACIONES.md](../CONVERSACIONES.md) |
| [`GO_RE_ANTIGRAVITY_Y_CI_20261122.md`](GO_RE_ANTIGRAVITY_Y_CI_20261122.md) | GO RE + Antigravity + the red IQ: what was measured on 2026-11-22 | [RE.md](../RE.md) |
| [`HARNESS_V13.md`](HARNESS_V13.md) | MegaDaemon v13.3 — Harness nativo + Motor de sincronización de conversaciones | [AGENTE.md](../AGENTE.md) |
| [`HOJA_DE_RUTA_10_PUNTOS.md`](HOJA_DE_RUTA_10_PUNTOS.md) | Roadmap: the 10 points of improvement requested by the user | [BACKLOG.md](../BACKLOG.md) |
| [`INDICE.md`](INDICE.md) | MegaDaemon — documentation index | [README.md](../README.md) |
| [`KALI_NETHUNTER_KERNEL_PLAN.md`](KALI_NETHUNTER_KERNEL_PLAN.md) | Kali NetHunter + modern kernel + UN1CA for the S21 Ultra (Exynos 2100) | [KERNEL_NETHUNTER_PLAN.md](../KERNEL_NETHUNTER_PLAN.md) |
| [`LLM_MODELO.md`](LLM_MODELO.md) | REPORT — the lane of the MODEL of the local LLM (MegaDaemon) | [AGENTE.md](../AGENTE.md) |
| [`LOGIN_COMANDOS.md`](LOGIN_COMANDOS.md) | COMANDOS: what would run on the phone | [LOGIN.md](../LOGIN.md) |
| [`LOGIN_NO_VERIFICADO.md`](LOGIN_NO_VERIFICADO.md) | NO VERIFICADO: what is NOT verified, and what is blocked | [LOGIN.md](../LOGIN.md) |
| [`LOGIN_RECETAS.md`](LOGIN_RECETAS.md) | RECETAS: one per app, and what is verified | [LOGIN.md](../LOGIN.md) |
| [`MASTER_PLAN_V16.md`](MASTER_PLAN_V16.md) | MASTER PLAN v16 — MegaDaemon como sistema computacional distribuido y agéntico | [PLAN.md](../PLAN.md) |
| [`MEGADAEMON_CLEANUP_PLAN.md`](MEGADAEMON_CLEANUP_PLAN.md) | Plan de higiene del repo MegaDaemon: ramas, duplicación y "mega store manager" | [OPERATIVA.md](../OPERATIVA.md) |
| [`MEGA_BACKUP_2026-12-03.md`](MEGA_BACKUP_2026-12-03.md) | Respaldo integral y consolidación (2026-12-03) | [MOVIL.md](../MOVIL.md) |
| [`N3-MAGISK.md`](N3-MAGISK.md) | N3 — the Magisk stack (lane report) | [MOVIL.md](../MOVIL.md) |
| [`PLAN_OPTIMIZACION_BINARIO.md`](PLAN_OPTIMIZACION_BINARIO.md) | Plan de optimización extrema del binario de MegaDaemon | [ARQUITECTURA.md](../ARQUITECTURA.md) |
| [`PLAN_RESTAURACION_OPTIMIZADA.md`](PLAN_RESTAURACION_OPTIMIZADA.md) | The total optimized restoration -- the plan and the panel | [PLAN.md](../PLAN.md) |
| [`PLAN_S21_ULTRA_V15.md`](PLAN_S21_ULTRA_V15.md) | PLAN MAESTRO v15 — S21 Ultra (Exynos 2100) + Enjambre MegaDaemon | [PLAN.md](../PLAN.md) |
| [`RECUPERAR-MOVIL-2026-11-23.md`](RECUPERAR-MOVIL-2026-11-23.md) | RECOVER YOUR MOBILE — 2026-11-23 | [MOVIL.md](../MOVIL.md) |
| [`RESCATE_20261122.md`](RESCATE_20261122.md) | RESCATE 2026-11-22 — Runbook de recuperación de MegaDaemon | [MOVIL.md](../MOVIL.md) |
| [`RESCATE_AUDITORIA_PR_BRANCHES_20261203.md`](RESCATE_AUDITORIA_PR_BRANCHES_20261203.md) | Continuidad: auditoría de PR y ramas (2026-12-03) | [OPERATIVA.md](../OPERATIVA.md) |
| [`RESILIENCE.md`](RESILIENCE.md) | MegaDaemon resilience: how to find your mobile again | [RESILIENCIA.md](../RESILIENCIA.md) |
| [`ROADMAP_V14.md`](ROADMAP_V14.md) | MegaDaemon v13.4 — Hoja de ruta de capacidades (petición → estado) | [BACKLOG.md](../BACKLOG.md) |
| [`SESION_20261122_MOVIL_ANTIGRAVITY.md`](SESION_20261122_MOVIL_ANTIGRAVITY.md) | Session 2026-11-22 — Mobile updated, Unified Antigravity, backlog unlocked | [MOVIL.md](../MOVIL.md) |
| [`SWIFT_BACKUP_DEEP_DIVE.md`](SWIFT_BACKUP_DEEP_DIVE.md) | Swift Backup: deep inspection (measured on 2026-11-21) | [SWIFT_BACKUP_FORMAT.md](../SWIFT_BACKUP_FORMAT.md) |
| [`TOKENS.md`](TOKENS.md) | REPORT — The tokens of MegaDaemon are never lost | [AGENTE.md](../AGENTE.md) |
| [`TRANSCRIPCION.md`](TRANSCRIPCION.md) | REPORT.md - lane A21 (the automatic transcription of the audio) | [AGENTE.md](../AGENTE.md) |
| [`WEB_CDP.md`](WEB_CDP.md) | REPORT — the web versions of the services (a Puppeteer for MegaDaemon) | [CONVERSACIONES.md](../CONVERSACIONES.md) |
| [`WEB_UPTIME_2026-11-19.md`](WEB_UPTIME_2026-11-19.md) | Mobile website: why it "didn't work" and what was fixed (2026-11-19) | [MOVIL.md](../MOVIL.md) |
