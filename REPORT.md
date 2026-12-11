# Documentation reorganization - REPORT

> **What this is:** the report of the reorganization of the documentation of
> `boolforge/megadaemon`: the inventory of every markdown file, its classification, the
> merges that were performed, the files that were moved and the things that were
> deliberately left alone.
> **Who should read it:** the owner, and whoever integrates this patch.
> **Measured vs claimed:** every number in this report is measured with the command that
> is printed next to it. Where a statement comes from the code, the `file:line` is
> given. Where something could not be measured, it says **NOT MEASURED** and gives the
> exact command to measure it.
> **Status:** CURRENT - 2026-12-11.
>
> **Where this patch lives:** branch `docs/reorg-2026-12-11`, rebased onto `origin/main`
> (`5294c798`). It is **not pushed**.

---

## 1. What was asked and what was done

The request was: *"reorder 100 % of the documentation and clarify it and consolidate
it"*. The mess was measured first: `docs/` held **338** markdown files with no index, no
rule about which one was the truth, several `ANTIGRAVITY_*.md` files covering the same
ground, `AUDITORIA-*` files from different dates, `*_BACKLOG.md` files that overlapped,
and documents describing features that had since been removed or renamed.

What was done, in this order:

1. **Inventory.** Every `.md` under `docs/` and at the repository root was listed with its
   size, its last meaningful change and a one-line summary of what it actually says,
   and classified as CURRENT, DUPLICATE, HISTORICAL or OBSOLETE. The full table is
   section 7.
2. **Reference audit.** Before anything was moved, every path was checked against every
   script, workflow, test, source file and state file of the repository. **94** of the
   338 documents are referenced from outside `docs/`; those were never moved. The check
   was rebuilt after every move and the broken links were repaired (section 2).
3. **Consolidation.** 11 documents were merged into 8 successors. The facts that are
   still true were carried into the successor, with a *Merged into this document*
   section that says which document they came from. The original was moved to
   `docs/historico/` with its full text intact. Section 4.
4. **Structure.** `docs/README.md` was rewritten as the single index: the reading order,
   one line per document and the rule that says which document is the truth. The per-area
   entry points are `ARQUITECTURA.md`, `AGENTE.md`, `KNOBS.md`, `CONVERSACIONES.md`,
   `MOVIL.md`, `CI.md`, `SECURITY.md` (new), `RE.md`, `BACKLOG.md`, `PLAN.md`,
   `OPERATIVA.md` and `HISTORIA.md`. Section 5.
5. **Clarity.** All **250** documents that are not corpus transcripts now open with a
   header that says what the document is for, who should read it, what is MEASURED and
   what is a CLAIM, and its status. The **169** that are still in Spanish (151 at the top
   level, 18 in `medidas/`, `research/` and `aosp_ref/`) carry **PENDING TRANSLATION** in
   that header: they are not silently kept.

## 2. The measured state, before and after

| Measurement | Before | After | How it was measured |
|---|---|---|---|
| Markdown files under `docs/` | 338 | 344 | `find docs -name '*.md' \| wc -l` |
| Of them, at the top level | 225 | 176 | `find docs -maxdepth 1 -name '*.md' \| wc -l` |
| Dated records in `docs/historico/` | 0 (the folder did not exist) | 54 + its own README | `ls docs/historico` |
| Documents with a status header | 0 | 250 of 250 (the 94 corpus transcripts are data, not documents) | `grep -rlE '^> \*\*(What this is\|Status):\*\*' docs --include='*.md'` |
| Documents marked PENDING TRANSLATION | 0 | 151 at the top level of `docs/`, 169 in all of `docs/` (the corpus excluded) | `grep -l 'PENDING TRANSLATION' docs/*.md \| wc -l` |
| Relative links checked in `docs/` | 226 | 636 | the link checker of section 8 |
| Broken relative links in `docs/` | 48 | 33 | the link checker of section 8 |
| Spanish lines in `docs/` | 21,400 | 21,387 | `MEGADAEMON_REPO=docs md-gates ingles` |
| Share of `docs/` not in English | 7.78 % | 7.70 % | same |
| British spellings in the repository | 0 | 0 | `md-gates lang` |
| Credential-shaped literals in the tree | 0 | 0 | `md-gates secretos` |

The three rows that matter most:

- **The broken links went down, not up**: 48 broken links before, 33 after. Measured as the
  *set of broken targets* (so that a relocated file is not counted as new): **45 distinct
  targets before, 30 after, and 0 new**. The 30 that remain were already broken before the
  reorganization (they point to files that never existed, such as `docs/LS_AUTH_ANALYSIS.md`
  and `docs/VERIFICATION_LEDGER.md`, or to the external Antigravity workspace, which is not
  in this repository), plus the links **inside the corpus transcripts**, which are a verbatim
  record and were deliberately left untouched (section 6). **No link was broken by this
  work.**
- **The English debt went down**: 21,400 -> 21,387 Spanish lines in `docs/`, while the
  share of the folder that is not English fell from 7.78 % to 7.70 %.
- **The CI gates are still green**: `md-gates lang` reports 0 severe findings and 0
  British spellings; `md-gates secretos` reports no credential-shaped literal in the
  9,314 versioned files.

## 3. The contradictions that were settled, and with what evidence

Where two documents disagreed, the code or the git history settled it. These are the
ones that were found and resolved; the rest are listed in section 9.

| The contradiction | The current truth | The evidence |
|---|---|---|
| `AUDIT_HARNESS_V13_4.md` (2026-11-19) says *"`apk_inventory` no existe"* | the module exists | `rust-core/src/apk_inventory.rs` exists and is declared at `rust-core/src/lib.rs:169` |
| `PACKAGE_MANAGEMENT.md` says *"Cabling pendiente: falta `pub mod pkgmgr;`"* | it is wired | `rust-core/src/lib.rs:449` declares `pub mod pkgmgr;` |
| `ENV_INTROSPECT.md` says *"Cableado (pendiente, 3 lineas)"* | it is wired | `rust-core/src/lib.rs:329` declares `pub mod env_introspect;` |
| the version: `README.md` says *v13.0 Zenith*, the old `docs/README.md` said *v13.2* | **13.4.0** | `rust-core/Cargo.toml:3` |
| the trunk: the old `docs/INDICE.md` described the tree at `integracion/nativa-v2` (`b2d2857a`, 2026-12-04) | the trunk is `main` | `git log --oneline -1 origin/main`; the tree this patch was made on is `2be0e93c` (2026-12-10) |
| the panic strategy: `AUDIT_ROUND2_VOICE.md` (F-06) flags `panic="abort"` | `unwind`, on purpose | `rust-core/Cargo.toml:184` - *"v15: SIN `panic=abort` a proposito"* |
| two indexes: `docs/README.md` and `docs/INDICE.md` | one index | `docs/README.md` now; the old one is `docs/historico/INDICE.md` |
| two spellings of the same subject: `RESILIENCE.md` and `RESILIENCIA.md` | one document | merged into `docs/RESILIENCIA.md` |
| a dangling reference in the CI: `.github/workflows/build.yml:1090` points to `docs/INJECTION-HOOKS.md`, which never existed | the document is `docs/INYECCION-HOOKS.md` | a pointer file `docs/INJECTION-HOOKS.md` was added instead of touching the workflow |

## 4. The merges

Eleven documents were folded into eight successors. In every case the facts that are
still true were carried into the successor, and the original was moved to
`docs/historico/` with its full text unchanged and a header that names the successor.

| Merged document | Into | What was carried over |
|---|---|---|
| `LOGIN_COMANDOS.md` | `LOGIN.md` | the closed vocabulary of the driver, the exact shell of each command, the MCP calls and the cockpit routes |
| `LOGIN_NO_VERIFICADO.md` | `LOGIN.md` | the nine items that are NOT verified, with the reason of each |
| `LOGIN_RECETAS.md` | `LOGIN.md` | the per-app table (package, what is verified, what is not) and the shape of the recipe |
| `RESILIENCE.md` | `RESILIENCIA.md` | the four channels and the degradation rule, the LAN beacon with its port and payload, the three self-repairing components and the one-command recovery |
| `SWIFT_BACKUP_DEEP_DIVE.md` | `SWIFT_BACKUP_FORMAT.md` | the data tree on the phone, the 718 MB database, the cloud (64,143 files, 1.04 TB) and the two ways of bringing the files in |
| `KALI_NETHUNTER_KERNEL_PLAN.md` | `KERNEL_NETHUNTER_PLAN.md` | what "the latest kernel" really means here, NetHunter vs UN1CA vs what the phone has, the NFC finding and the Magisk module viability |
| `ANTIGRAVITY_EN_EL_MOVIL.md` | `ANTIGRAVITY_INTEL.md` | how the client runs on the phone (the process line, the 430 MB RSS, the port, the SPA config), the 26-vs-52 tool discovery and the plugin inventory |
| `DOMINIO_ANTIGRAVITY.md` | `ANTIGRAVITY_ASIMILACION.md` | the five checkpoints that keep Antigravity dependent and the Magisk watchdog that guarantees them |
| `BACKLOG-MEGADAEMON-INTEGRACION.md` | `BACKLOG.md` | the four items M-P0 to M-P3, with their identifiers |
| `BACKLOG-AUTORREPARACION-AGENTICA.md` | `BACKLOG.md` | the six items A1 to A6, with their identifiers |
| `INDICE.md` | `README.md` | the reading order and the list of documents, rebuilt against the current trunk |

## 5. The files moved

**54** files were moved to `docs/historico/`, each with a header that says what it
records, who should read it, that it is not the current state, and what replaced it.
The folder has its own rule in `docs/historico/README.md` and an index of all 54.

| From | To | Successor |
|---|---|---|
| `docs/ESTADO_20261122.md` | `docs/historico/ESTADO_20261122.md` | `PLAN.md` |
| `docs/SESION_20261122_MOVIL_ANTIGRAVITY.md` | `docs/historico/SESION_20261122_MOVIL_ANTIGRAVITY.md` | `MOVIL.md` |
| `docs/GO_RE_ANTIGRAVITY_Y_CI_20261122.md` | `docs/historico/GO_RE_ANTIGRAVITY_Y_CI_20261122.md` | `RE.md` |
| `docs/RESCATE_20261122.md` | `docs/historico/RESCATE_20261122.md` | `MOVIL.md` |
| `docs/RECUPERAR-MOVIL-2026-11-23.md` | `docs/historico/RECUPERAR-MOVIL-2026-11-23.md` | `MOVIL.md` |
| `docs/RESCATE_AUDITORIA_PR_BRANCHES_20261203.md` | `docs/historico/RESCATE_AUDITORIA_PR_BRANCHES_20261203.md` | `OPERATIVA.md` |
| `docs/MEGA_BACKUP_2026-12-03.md` | `docs/historico/MEGA_BACKUP_2026-12-03.md` | `MOVIL.md` |
| `docs/CONTINUIDAD_CALIDAD_2026-12-06.md` | `docs/historico/CONTINUIDAD_CALIDAD_2026-12-06.md` | `CI.md` |
| `docs/WEB_UPTIME_2026-11-19.md` | `docs/historico/WEB_UPTIME_2026-11-19.md` | `MOVIL.md` |
| `docs/DNS_DIAG_20261120.md` | `docs/historico/DNS_DIAG_20261120.md` | `MOVIL.md` |
| `docs/ADJUNTOS.md` | `docs/historico/ADJUNTOS.md` | `CONVERSACIONES.md` |
| `docs/CUENTAS.md` | `docs/historico/CUENTAS.md` | `CONVERSACIONES.md` |
| `docs/GMAIL.md` | `docs/historico/GMAIL.md` | `CONVERSACIONES.md` |
| `docs/WEB_CDP.md` | `docs/historico/WEB_CDP.md` | `CONVERSACIONES.md` |
| `docs/LLM_MODELO.md` | `docs/historico/LLM_MODELO.md` | `AGENTE.md` |
| `docs/TOKENS.md` | `docs/historico/TOKENS.md` | `AGENTE.md` |
| `docs/TRANSCRIPCION.md` | `docs/historico/TRANSCRIPCION.md` | `AGENTE.md` |
| `docs/N3-MAGISK.md` | `docs/historico/N3-MAGISK.md` | `MOVIL.md` |
| `docs/AUDIT_DELEGACION_V14.md` | `docs/historico/AUDIT_DELEGACION_V14.md` | `AGENTE.md` |
| `docs/AUDIT_ENJAMBRE_V14.md` | `docs/historico/AUDIT_ENJAMBRE_V14.md` | `OPERATIVA.md` |
| `docs/AUDIT_HARNESS_V13_4.md` | `docs/historico/AUDIT_HARNESS_V13_4.md` | `AGENTE.md` |
| `docs/AUDIT_ROUND2_VOICE.md` | `docs/historico/AUDIT_ROUND2_VOICE.md` | `AGENTE.md` |
| `docs/AUDIT_V13_2.md` | `docs/historico/AUDIT_V13_2.md` | `AGENTE.md` |
| `docs/MASTER_PLAN_V16.md` | `docs/historico/MASTER_PLAN_V16.md` | `PLAN.md` |
| `docs/PLAN_S21_ULTRA_V15.md` | `docs/historico/PLAN_S21_ULTRA_V15.md` | `PLAN.md` |
| `docs/ROADMAP_V14.md` | `docs/historico/ROADMAP_V14.md` | `BACKLOG.md` |
| `docs/HOJA_DE_RUTA_10_PUNTOS.md` | `docs/historico/HOJA_DE_RUTA_10_PUNTOS.md` | `BACKLOG.md` |
| `docs/MEGADAEMON_CLEANUP_PLAN.md` | `docs/historico/MEGADAEMON_CLEANUP_PLAN.md` | `OPERATIVA.md` |
| `docs/PLAN_OPTIMIZACION_BINARIO.md` | `docs/historico/PLAN_OPTIMIZACION_BINARIO.md` | `ARQUITECTURA.md` |
| `docs/PLAN_RESTAURACION_OPTIMIZADA.md` | `docs/historico/PLAN_RESTAURACION_OPTIMIZADA.md` | `PLAN.md` |
| `docs/HARNESS_V13.md` | `docs/historico/HARNESS_V13.md` | `AGENTE.md` |
| `docs/CONNECT_EXTERNAL_AGENT.md` | `docs/historico/CONNECT_EXTERNAL_AGENT.md` | `CONNECT_PRIMARY_SAMSUNG.md` |
| `docs/CONNECT_EXTERNAL_AGENT_SAMSUNG.md` | `docs/historico/CONNECT_EXTERNAL_AGENT_SAMSUNG.md` | `CONNECT_PRIMARY_SAMSUNG.md` |
| `docs/CONNECT_EXTERNAL_AGENT_ANDROID_RE.md` | `docs/historico/CONNECT_EXTERNAL_AGENT_ANDROID_RE.md` | `CONNECT_PRIMARY_SAMSUNG.md` |
| `docs/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` | `docs/historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` | `CHATGPT_FORENSE.md` |
| `docs/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md` | `docs/historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md` | `CHATGPT_FORENSE.md` |
| `docs/EXTERNAL_AGENT_BACKLOG.md` | `docs/historico/EXTERNAL_AGENT_BACKLOG.md` | `BACKLOG.md` |
| `docs/EXTERNAL_AGENT_EXYNOS_PRIORITY.md` | `docs/historico/EXTERNAL_AGENT_EXYNOS_PRIORITY.md` | `CONNECT_PRIMARY_SAMSUNG.md` |
| `docs/AGENTE_EXTERNO_TAREAS.md` | `docs/historico/AGENTE_EXTERNO_TAREAS.md` | `CONNECT_PRIMARY_SAMSUNG.md` |
| `docs/BACKLOG-MEGADAEMON-INTEGRACION.md` | `docs/historico/BACKLOG-MEGADAEMON-INTEGRACION.md` | `BACKLOG.md` |
| `docs/BACKLOG-AUTORREPARACION-AGENTICA.md` | `docs/historico/BACKLOG-AUTORREPARACION-AGENTICA.md` | `BACKLOG.md` |
| `docs/ANTIGRAVITY_EN_EL_MOVIL.md` | `docs/historico/ANTIGRAVITY_EN_EL_MOVIL.md` | `ANTIGRAVITY_INTEL.md` |
| `docs/ANTIGRAVITY_ERRORES_20261127.md` | `docs/historico/ANTIGRAVITY_ERRORES_20261127.md` | `ANTIGRAVITY_HOOKING.md` |
| `docs/ANTIGRAVITY_PENDIENTE_20261127.md` | `docs/historico/ANTIGRAVITY_PENDIENTE_20261127.md` | `BACKLOG.md` |
| `docs/ANTIGRAVITY_WORKSPACE_README.md` | `docs/historico/ANTIGRAVITY_WORKSPACE_README.md` | `RE.md` |
| `docs/DOMINIO_ANTIGRAVITY.md` | `docs/historico/DOMINIO_ANTIGRAVITY.md` | `ANTIGRAVITY_ASIMILACION.md` |
| `docs/SWIFT_BACKUP_DEEP_DIVE.md` | `docs/historico/SWIFT_BACKUP_DEEP_DIVE.md` | `SWIFT_BACKUP_FORMAT.md` |
| `docs/KALI_NETHUNTER_KERNEL_PLAN.md` | `docs/historico/KALI_NETHUNTER_KERNEL_PLAN.md` | `KERNEL_NETHUNTER_PLAN.md` |
| `docs/INDICE.md` (archived; a pointer stays at the old path) | `docs/historico/INDICE.md` | `README.md` |
| `docs/RESILIENCE.md` (archived; a pointer stays at the old path) | `docs/historico/RESILIENCE.md` | `RESILIENCIA.md` |
| `docs/CALL_RECORDING_PRECONFIG.md` | `docs/historico/CALL_RECORDING_PRECONFIG.md` | `GRABACIONES_INDICE_Y_BACKUP.md` |

**Pointers left behind.** Two documents stayed at their old path with a pointer to their
successor, because a pointer keeps every external reference working:

| At the old path | Points to |
|---|---|
| `docs/INDICE.md` | `docs/README.md` |
| `docs/RESILIENCE.md` | `docs/RESILIENCIA.md` |
| `docs/INJECTION-HOOKS.md` | `docs/INYECCION-HOOKS.md` (new: it repairs the dangling reference of `.github/workflows/build.yml:1090`) |

**Created.** `docs/SECURITY.md` (the security entry point), `docs/historico/README.md`
(the rule and the index of the folder) and the `docs/INJECTION-HOOKS.md` pointer.

## 6. What was deliberately NOT touched, and why

| What | Why |
|---|---|
| **Any source code** (`rust-core/`, `crates/`, `tools/`, `deploy/`, `web/`) | the task says no code changes. The consequence: a document cited by a source comment cannot be moved without breaking the citation, so those documents stayed in place and were merged or marked in place instead. |
| **94 documents cited from outside `docs/`** | they are referenced by a script, a workflow, a test, a source file or a state file. Moving them would break a reference that this task cannot repair. They were classified, marked and, where they were duplicates, merged in place. |
| **9 documents in `crates/gates/cjk-allowlist.txt`** | that allowlist names the files that may legitimately contain CJK or Cyrillic. Moving one of them would leave a stale exception and make the gate red on a file that is no longer listed. They stayed in place with their header: `CATALOGO_AGENTES_CODIGO.md`, `COORDINATION.md`, `BENCHMARK_AGENTICO_59_PROYECTOS.md`, `medidas/cursor/08_licencia_precios.md`, `RE_GASTO_DATOS_JAZZTEL.md`, `RE_DEEPSEEK_CONTRATOS.md`, `PENDIENTES_FLOTA.md`, `MASTER_PLAN.md`, `ECOSYSTEM_PROJECTS.md`. |
| **`docs/ROTACION-CREDENCIALES.md`** | `tools/secretos-allowlist.txt` expects exactly 2 credential-shaped literals in it. It was not moved and not rewritten. |
| **`tools/idioma-techo.txt`** (the language ratchet) | it lives outside `docs/`. The gate now measures 2,961 Spanish comments against a ceiling of 2,968 and asks for the ceiling to be lowered; that file is outside the scope of this task, so the request was left pending. The command to do it: `md-gates lang` prints the number. |
| **`tools/ingles-techo.txt`** | it does not exist, so the English gate has no ceiling and cannot go red. |
| **The 94 corpus transcripts** (`docs/corpus/sessions/`) | they are a searchable data set of the conversations of the fleet, not documentation. They are listed in the index as one entry, and the `docs/corpus/README.md` of the corpus explains them. The `md-gates lang` gate also excludes `docs/corpus/` from its scan. **Their links were deliberately not rewritten**: a transcript is a verbatim record of what an agent said, and a link that points at the path a document had on that day is historically correct. 41 files were changed by the automated link repair and were reverted for this reason. |
| **The 2,961 Spanish comments of the source code** | they are code, not documentation, and this task changes no code. |
| **The body of the 169 documents that are still in Spanish** | translating 169 technical documents is a separate job. They were not silently kept: each one now says **PENDING TRANSLATION** in its header, and the number is in the index. |
| **The content of the dated records** | the full text of every moved document is preserved unchanged. Only a header was added at the top, which says what it is and what replaced it. |
| **`.github/workflows/build.yml:1090`** | it points to `docs/INJECTION-HOOKS.md`. The workflow is outside the scope, so the reference was repaired with a pointer file instead of by editing the workflow. |

## 7. The inventory

Every markdown file of `docs/`, with its size in bytes, the date of its last meaningful
change, its classification and its successor. The dates come from `git log -1` on the
tree this patch was made on (`origin/main` @ `2be0e93c`).

> **Note on the history.** The git history of this repository starts at 2026-12-04 (the
> first commit is `55264aae`, 2026-12-04 01:09 UTC). For every file that was not touched
> after that date, the last meaningful change is therefore *2026-12-04 or earlier* - the
> history does not reach further back. The date column is what git can prove, not a guess.

| Path | Bytes | Last change | Classification | Successor |
|---|---|---|---|---|
| `docs/ACP_VENDOR.md` | 5261 | 2026-12-07 | CURRENT | - |
| `docs/ACP_VENDOR_LICENSE.md` | 16142 | 2026-12-07 | CURRENT | - |
| `docs/ADB_HANDSHAKE_DIAG.md` | 7791 | 2026-12-07 | CURRENT | - |
| `docs/AGENTE.md` | 17195 | 2026-12-07 | CURRENT | - |
| `docs/AGENTIC_ARCHITECTURE.md` | 19191 | 2026-12-07 | CURRENT | - |
| `docs/ANDROID_EXYNOS2100_FINDINGS.md` | 42054 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_APROVECHABLE.md` | 22435 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_ASIMILACION.md` | 25238 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_BACKLOG.md` | 23657 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_BINARIES.md` | 24433 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_BINARIO_LEGIBLE.md` | 12245 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_DESOBFUSCACION.md` | 10223 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_DOCTRINA_Y_CONTINUIDAD.md` | 13071 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_HARNESS.md` | 7377 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_HOOKING.md` | 7294 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_INTEL.md` | 30812 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_LINEAGE.md` | 11845 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_PRODUCTS.md` | 11511 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_REPACK.md` | 7456 | 2026-12-07 | CURRENT | - |
| `docs/ANTIGRAVITY_TEST_SUITE.md` | 13671 | 2026-12-07 | CURRENT | - |
| `docs/API_V2.md` | 42684 | 2026-12-07 | CURRENT | - |
| `docs/APK_ANALYZER_SPEC.md` | 22624 | 2026-12-07 | CURRENT | - |
| `docs/APK_OBFUSCATION_PLAYBOOK.md` | 13211 | 2026-12-07 | CURRENT | - |
| `docs/APP_INTEL_PATCHER_TOOLKITS.md` | 4895 | 2026-12-07 | CURRENT | - |
| `docs/ARQUITECTURA.md` | 14137 | 2026-12-07 | CURRENT | - |
| `docs/AUDITORIA-CALIDAD-2026-11-23.md` | 25982 | 2026-12-07 | HISTORICAL | docs/CI.md |
| `docs/AUDITORIA-RAMAS-2026-11-23.md` | 52494 | 2026-12-07 | HISTORICAL | docs/OPERATIVA.md |
| `docs/AUDIT_ADVERSARIAL_V15.md` | 104787 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/AUDIT_LLM_V16.md` | 26732 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/AUDIT_UNSAFE_FRONTERA.md` | 13225 | 2026-12-07 | CURRENT | - |
| `docs/AUDIT_V13_1.md` | 22075 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/AUDIT_V14_UI_HTTP.md` | 23410 | 2026-12-07 | HISTORICAL | docs/SECURITY.md |
| `docs/AUTORREPARACION.md` | 5151 | 2026-12-07 | CURRENT | - |
| `docs/BACKLOG.md` | 32875 | 2026-12-07 | CURRENT | - |
| `docs/BACKLOG_AGENTE_EN_MEGADAEMON.md` | 12943 | 2026-12-07 | CURRENT | - |
| `docs/BACKLOG_AGENTE_EN_MEGADAEMON_ANTIGRAVITY.md` | 9395 | 2026-12-07 | CURRENT | - |
| `docs/BACKUP_100_STREAM.md` | 9330 | 2026-12-07 | CURRENT | - |
| `docs/BACKUP_FORMATS_CATALOG.md` | 12203 | 2026-12-07 | CURRENT | - |
| `docs/BACKUP_NATIVO_PRUEBA.md` | 14857 | 2026-12-07 | CURRENT | - |
| `docs/BACKUP_PERFIL_Y_RAW.md` | 12723 | 2026-12-07 | CURRENT | - |
| `docs/BANCO_INSTALADOR.md` | 5688 | 2026-12-07 | CURRENT | - |
| `docs/BENCHMARK_AGENTICO_59_PROYECTOS.md` | 25899 | 2026-12-07 | CURRENT | - |
| `docs/BOARD_V1_DESIGN.md` | 6797 | 2026-12-07 | CURRENT | - |
| `docs/CATALOGO_AGENTES_CODIGO.md` | 39391 | 2026-12-07 | CURRENT | - |
| `docs/CERTIFICADOS_Y_SEDES_ELECTRONICAS.md` | 43492 | 2026-12-07 | CURRENT | - |
| `docs/CERT_SYNC_EN_NODOS.md` | 20926 | 2026-12-07 | CURRENT | - |
| `docs/CHATGPT_FORENSE.md` | 9827 | 2026-12-07 | CURRENT | - |
| `docs/CI.md` | 26479 | 2026-12-07 | CURRENT | - |
| `docs/CLIPBOARD.md` | 13218 | 2026-12-07 | CURRENT | - |
| `docs/CODIGO-GO-REGENERADO.md` | 13999 | 2026-12-07 | CURRENT | - |
| `docs/CONCURRENCY_PLAN_V15.md` | 202904 | 2026-12-07 | CURRENT | - |
| `docs/CONNECT_PRIMARY_SAMSUNG.md` | 30978 | 2026-12-07 | CURRENT | - |
| `docs/CONTINUO.md` | 4946 | 2026-12-07 | CURRENT | - |
| `docs/CONVERSACIONES.md` | 17203 | 2026-12-07 | CURRENT | - |
| `docs/COORDINATION.md` | 210848 | 2026-12-07 | CURRENT | - |
| `docs/CUOTA.md` | 2545 | 2026-12-07 | CURRENT | - |
| `docs/DECISION_ACP.md` | 5679 | 2026-12-07 | CURRENT | - |
| `docs/DECISION_PANIC_UNWIND.md` | 3701 | 2026-12-07 | CURRENT | - |
| `docs/DEPLOY_RUNBOOK_SAMSUNG.md` | 10589 | 2026-12-07 | CURRENT | - |
| `docs/DEVICE_DEPLOY.md` | 9807 | 2026-12-07 | CURRENT | - |
| `docs/DICCIONARIOS.md` | 5384 | 2026-12-07 | CURRENT | - |
| `docs/DISENO_PATRONES_CLI_RUST.md` | 9300 | 2026-12-07 | CURRENT | - |
| `docs/ECOSYSTEM_PROJECTS.md` | 20785 | 2026-12-07 | CURRENT | - |
| `docs/ENTREGA_MODULO_GO.md` | 5857 | 2026-12-07 | CURRENT | - |
| `docs/ENV_INTROSPECT.md` | 4367 | 2026-12-07 | CURRENT | - |
| `docs/EXTENSIONES_PROPIETARIAS.md` | 6871 | 2026-12-07 | CURRENT | - |
| `docs/EXTERNAL_AGENT_PROMPT_FINAL.md` | 23238 | 2026-12-07 | CURRENT | - |
| `docs/F1_DRIVE_STREAMING.md` | 3943 | 2026-12-07 | CURRENT | - |
| `docs/F3_AGENTE_RECURSIVO.md` | 4959 | 2026-12-07 | CURRENT | - |
| `docs/F3_PRECIOS.md` | 13863 | 2026-12-07 | CURRENT | - |
| `docs/FORENSE_ONLINE.md` | 4834 | 2026-12-07 | CURRENT | - |
| `docs/GHIDRA_SUPPORT.md` | 8399 | 2026-12-07 | CURRENT | - |
| `docs/GO_REVERSE_ENGINEERING.md` | 148018 | 2026-12-07 | CURRENT | - |
| `docs/GRABACIONES_INDICE_Y_BACKUP.md` | 18266 | 2026-12-07 | CURRENT | - |
| `docs/HISTORIA.md` | 29518 | 2026-12-07 | CURRENT | - |
| `docs/IDEAS_BACKLOG.md` | 32672 | 2026-12-07 | DUPLICATE | docs/BACKLOG.md |
| `docs/INDICE.md` | 533 | 2026-12-07 | CURRENT | - |
| `docs/INJECTION-HOOKS.md` | 581 | ? | CURRENT | - |
| `docs/INTEGRATION_STATUS.md` | 9640 | 2026-12-07 | CURRENT | - |
| `docs/INVENTARIO_DEPLOY.md` | 13392 | 2026-12-07 | CURRENT | - |
| `docs/INVENTARIO_DRIVE_Y_WORKTREES.md` | 8565 | 2026-12-07 | CURRENT | - |
| `docs/INVENTARIO_EXHAUSTIVO.md` | 7523 | 2026-12-07 | CURRENT | - |
| `docs/INVENTARIO_UI_CONFIG.md` | 25679 | 2026-12-07 | CURRENT | - |
| `docs/INYECCION-HOOKS-PTRACE.md` | 17615 | 2026-12-07 | CURRENT | - |
| `docs/INYECCION-HOOKS.md` | 18803 | 2026-12-07 | CURRENT | - |
| `docs/KDE_CONNECT_Y_SIN_PC.md` | 37024 | 2026-12-07 | CURRENT | - |
| `docs/KERNEL_NETHUNTER_PLAN.md` | 26428 | 2026-12-07 | CURRENT | - |
| `docs/KERNEL_NETHUNTER_RESEARCH.md` | 18085 | 2026-12-07 | CURRENT | - |
| `docs/KNOBS.md` | 16223 | 2026-12-07 | CURRENT | - |
| `docs/LLM_SWITCH_PLAN.md` | 29026 | 2026-12-07 | CURRENT | - |
| `docs/LOGIN.md` | 13717 | 2026-12-07 | CURRENT | - |
| `docs/LS_AUTH_RUST.md` | 9139 | 2026-12-07 | CURRENT | - |
| `docs/MARINA_PATCHER_ANALYSIS.md` | 6358 | 2026-12-07 | CURRENT | - |
| `docs/MASTER_PLAN.md` | 17369 | 2026-12-07 | OBSOLETE | docs/PLAN.md |
| `docs/MITM-SQLITE-Y-PROXY.md` | 17982 | 2026-12-07 | CURRENT | - |
| `docs/MOVIL.md` | 17765 | 2026-12-07 | CURRENT | - |
| `docs/NPU_REAL.md` | 21852 | 2026-12-07 | CURRENT | - |
| `docs/NPU_RE_EXYNOS2100.md` | 5056 | 2026-12-07 | CURRENT | - |
| `docs/OPERACIONES_WEB.md` | 7780 | 2026-12-07 | CURRENT | - |
| `docs/OPERATIVA.md` | 22367 | 2026-12-07 | CURRENT | - |
| `docs/ORDEN_IMPERATIVA_GLOBAL.md` | 13079 | 2026-12-07 | CURRENT | - |
| `docs/PACKAGE_MANAGEMENT.md` | 26619 | 2026-12-07 | CURRENT | - |
| `docs/PATRONES_CLI_RUST_DEFINICION.md` | 30527 | 2026-12-07 | CURRENT | - |
| `docs/PENDIENTES_FLOTA.md` | 29645 | 2026-12-07 | CURRENT | - |
| `docs/PHONE_BACKUP_PLAN.md` | 17986 | 2026-12-07 | CURRENT | - |
| `docs/PHONE_INVENTORY.md` | 33877 | 2026-12-07 | CURRENT | - |
| `docs/PLAN.md` | 4087 | 2026-12-07 | CURRENT | - |
| `docs/PLAN_MITM_V2.md` | 8363 | 2026-12-07 | CURRENT | - |
| `docs/PLAN_NATIVO_MOVIL.md` | 22676 | 2026-12-07 | CURRENT | - |
| `docs/PORTES-TANDA6-LICENCIAS.md` | 26046 | 2026-12-07 | CURRENT | - |
| `docs/PROTO-REGENERADO.md` | 16020 | 2026-12-07 | CURRENT | - |
| `docs/PROTOCOLO_FLOCKA.md` | 3594 | 2026-12-07 | CURRENT | - |
| `docs/QA_SECURITY_HARNESS_SPEC.md` | 82004 | 2026-12-07 | CURRENT | - |
| `docs/RE-MASIVO.md` | 7221 | 2026-12-07 | CURRENT | - |
| `docs/RE.md` | 15909 | 2026-12-07 | CURRENT | - |
| `docs/README.md` | 39410 | 2026-12-11 | CURRENT | - |
| `docs/RECONSTRUCCION_MULTI_METODO.md` | 8653 | 2026-12-07 | CURRENT | - |
| `docs/REPORT_INTEL_WIRING.md` | 10669 | ? | CURRENT | - |
| `docs/REPO_PRIVADO.md` | 11683 | 2026-12-07 | CURRENT | - |
| `docs/REPO_TRIAGE.md` | 41141 | 2026-12-07 | CURRENT | - |
| `docs/RESCATE-TERMUX.md` | 22042 | 2026-12-07 | CURRENT | - |
| `docs/RESILIENCE.md` | 540 | 2026-12-07 | CURRENT | - |
| `docs/RESILIENCIA.md` | 19372 | 2026-12-07 | CURRENT | - |
| `docs/RESILIENCIA_P2P.md` | 76351 | 2026-12-07 | CURRENT | - |
| `docs/REVIEW_FIX_MOVIL.md` | 11327 | 2026-12-07 | CURRENT | - |
| `docs/RE_ACP.md` | 23555 | 2026-12-07 | CURRENT | - |
| `docs/RE_ACP_COMPARADO.md` | 21375 | 2026-12-07 | CURRENT | - |
| `docs/RE_CARGADOR_MULTIECOSISTEMA.md` | 13178 | 2026-12-07 | CURRENT | - |
| `docs/RE_CLAUDE_CODE_231_DECOMPILADO.md` | 6695 | 2026-12-07 | CURRENT | - |
| `docs/RE_CLAUDE_CODE_2_1_331.md` | 8871 | 2026-12-07 | CURRENT | - |
| `docs/RE_CLAUDE_CODE_CONTRATOS.md` | 10646 | 2026-12-07 | CURRENT | - |
| `docs/RE_CODEX_CONTRATOS.md` | 7246 | 2026-12-07 | CURRENT | - |
| `docs/RE_CODEX_SIMBOLADO.md` | 14098 | 2026-12-07 | CURRENT | - |
| `docs/RE_CURSOR_CONTRATOS.md` | 46198 | 2026-12-07 | CURRENT | - |
| `docs/RE_DEEPSEEK_CONTRATOS.md` | 8513 | 2026-12-07 | CURRENT | - |
| `docs/RE_DEVIN_CLI_RUST.md` | 23969 | 2026-12-07 | CURRENT | - |
| `docs/RE_DEVIN_DESKTOP_CONTRATOS.md` | 45681 | 2026-12-07 | CURRENT | - |
| `docs/RE_EXYNOS2100_LIVE_DEVICE.md` | 7990 | 2026-12-07 | CURRENT | - |
| `docs/RE_EXYNOS2100_ROMASTERS.md` | 9047 | 2026-12-07 | CURRENT | - |
| `docs/RE_FUNCIONES_IRRECONSTRUIBLES.md` | 45930 | 2026-12-07 | CURRENT | - |
| `docs/RE_GASTO_DATOS_JAZZTEL.md` | 120235 | 2026-12-07 | CURRENT | - |
| `docs/RE_LUCKY_PATCHER.md` | 17021 | 2026-12-07 | CURRENT | - |
| `docs/RE_MEJORAR_PROGRESIVO.md` | 9200 | 2026-12-07 | CURRENT | - |
| `docs/RE_METODOS_Y_HERRAMIENTAS.md` | 13696 | 2026-12-07 | CURRENT | - |
| `docs/RE_MINIMAX_CODE_CONTRATOS.md` | 10637 | 2026-12-07 | CURRENT | - |
| `docs/RE_MINIMAX_SPEC_NORMATIVO.md` | 17247 | 2026-12-07 | CURRENT | - |
| `docs/RE_PATRONES_RUST.md` | 27329 | 2026-12-07 | CURRENT | - |
| `docs/RE_SECURE_WORLD_INVENTORY.md` | 5791 | 2026-12-07 | CURRENT | - |
| `docs/ROOT_OCCLUSION_MAGISK.md` | 18327 | 2026-12-07 | CURRENT | - |
| `docs/ROTACION-CREDENCIALES.md` | 21094 | 2026-12-07 | CURRENT | - |
| `docs/RUNBOOK_PRODUCCION.md` | 14656 | 2026-12-07 | CURRENT | - |
| `docs/SAMSUNG_APK_DEOBFUSCATION.md` | 11073 | 2026-12-07 | CURRENT | - |
| `docs/SECURITY.md` | 8868 | ? | CURRENT | - |
| `docs/SEERE_V11.md` | 37294 | 2026-12-07 | CURRENT | - |
| `docs/SIGNING_VERIFICATION.md` | 10612 | 2026-12-07 | CURRENT | - |
| `docs/SOFTWARE_INSTALLED.md` | 32415 | 2026-12-07 | CURRENT | - |
| `docs/SOFTWARE_INVENTORY_VERDICT.md` | 40999 | 2026-12-07 | CURRENT | - |
| `docs/SWIFT_BACKUP_CRYPTO.md` | 16206 | 2026-12-07 | CURRENT | - |
| `docs/SWIFT_BACKUP_FORMAT.md` | 27450 | 2026-12-07 | CURRENT | - |
| `docs/SWIFT_KOTLIN_MARSHALLING.md` | 12640 | 2026-12-07 | CURRENT | - |
| `docs/SWIFT_SBA1_HEADER_ARM64.md` | 16984 | 2026-12-07 | CURRENT | - |
| `docs/SYNC_CHATS_POR_SERVICIO.md` | 17606 | 2026-12-07 | CURRENT | - |
| `docs/TELECOM_SMS_OTP_ANTISPAM.md` | 22142 | 2026-12-07 | CURRENT | - |
| `docs/TELEMETRIA_DRIVE.md` | 12600 | 2026-12-07 | CURRENT | - |
| `docs/UI_V2_SPEC.md` | 25074 | 2026-12-07 | CURRENT | - |
| `docs/VAULT-RUST-AUDIT.md` | 11429 | 2026-12-07 | CURRENT | - |
| `docs/VERIFICACION_AGENTES.md` | 8368 | 2026-12-07 | CURRENT | - |
| `docs/VERIFICACION_MOVIL_ONE_LINER.md` | 52885 | 2026-12-07 | CURRENT | - |
| `docs/W3_BACKUP_HANDOFF.md` | 6922 | 2026-12-07 | CURRENT | - |
| `docs/W3_BROWSERS.md` | 10567 | 2026-12-07 | CURRENT | - |
| `docs/W3_W4_BACKUP_ROM.md` | 8842 | 2026-12-07 | CURRENT | - |
| `docs/WORKSPACE_NORM.md` | 7826 | 2026-12-07 | CURRENT | - |
| `docs/antigravity-ecosystem-catalog.md` | 14970 | 2026-12-07 | CURRENT | - |
| `docs/aosp_ref/README.md` | 4865 | 2026-12-07 | CURRENT | - |
| `docs/aosp_ref/packages_modules_adb_17/protocol.md` | 12702 | 2026-12-04 | CURRENT | - |
| `docs/corpus/FACTS.md` | 221999 | 2026-12-07 | CURRENT | - |
| `docs/corpus/INDEX.md` | 15979 | 2026-12-07 | CURRENT | - |
| `docs/corpus/README.md` | 4113 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Adversarial_narrativ__e5164d80.md` | 5592 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Agente_dedicado_CI_r__eba88e7a.md` | 107595 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Antigravity_instrume__865ba76b.md` | 46437 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Asimilar_Antigravity__aac50031.md` | 216516 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Auditar_hardware_y_s__46e23911.md` | 197259 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Auditar_harness_SEER__cc01d5d7.md` | 222708 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Auditar_ramas_y_rota__7ee40e68.md` | 205360 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Auditoría_adversaria__7593c4fd.md` | 237261 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Auditoría_adversaria__d41a8f14.md` | 219895 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Backup_configs_certs__93e011f6.md` | 150098 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Backup_nativoApps_y__805fb487.md` | 168491 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Backup_nativo_v2__73194783.md` | 42994 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Backup_nativo_v2_rec__db28f9cf.md` | 116312 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Batería_avanzada_y_m__7ac6d702.md` | 241377 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Bus_de_coordinación__9cb64913.md` | 217524 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Cazador_de_bugs_y_ca__34f74ed7.md` | 257072 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Certificados_y_sedes__371c8b0a.md` | 210736 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Continuar_Antigravit__6d0c5d7f.md` | 111935 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Continuar_RE_Go_comp__b025ccbe.md` | 120596 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Continuar_Titanium_y__1f302ff8.md` | 183418 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Continuar_backup_nat__951f01dd.md` | 107349 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Continuar_root_y_Mag__ba124624.md` | 113843 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Critico_adversarial_de_la_carta__45850878.md` | 143366 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Datasheet_specs_Sams__80cc6ed8.md` | 2190 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Decompilador_DEX_en__659db26c.md` | 885456 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Delegación_parasitar__8b154d6a.md` | 175598 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Distributor_sweep_DR__d8d9899c.md` | 3179 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__EU_customs_tax_and_F__adf77617.md` | 3612 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Firma_Rust_sin_Java__141d9576.md` | 170343 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Fix_s14_y_bins_rojos__f6790cf7.md` | 233099 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Generador_de_código__3dd807e4.md` | 286091 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Gestor_de_paquetes_y__5e7637a4.md` | 125430 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Ghidra_headless_sobr__74c9d0a0.md` | 114095 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Go_decompiler__Anti__2c1ce376.md` | 242589 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Grabaciones_backup__b5801407.md` | 164867 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Grabador_llamadas_y__79abadea.md` | 135236 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Implementar_actualiz__acaf89cb.md` | 193358 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Implementar_analizad__27a19f3a.md` | 153019 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Implementar_extracto__6cb64e00.md` | 227734 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Implementar_inventar__6d7ffc8f.md` | 171957 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Implementar_servidor__23c1e5eb.md` | 165397 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Instrumentar_Antigra__f9b2d59e.md` | 148414 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Intel_de_apps_y_ocul__275a2232.md` | 247797 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Inventario_exhaustiv__d7a4161e.md` | 135031 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Inventario_masivo_de__14f5b117.md` | 189084 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Inyección_Frida_nati__058e2183.md` | 143400 | ? | CURRENT | - |
| `docs/corpus/sessions/General__KDE_Connect_y_arquit__da352c1f.md` | 483428 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Kernel_y_NetHunter__3bf90992.md` | 156292 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Kernel_y_NetHunter__bace2e54.md` | 150261 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__MITM_SQLite_y_proxy__58caace9.md` | 258304 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Marketplace_broker_s__1a98914e.md` | 2479 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Motor_backup_nativo__80f1e15d.md` | 137706 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Motor_de_backup_Android_nativo__criptografía_de___46562016.md` | 250792 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Ocultacion_root_y_Ma__4508dd68.md` | 188184 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Ocultacion_root_y_Ma__50cc62d8.md` | 115546 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Payload_Frida_con_fr__96fcd216.md` | 382849 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Planificación_conjun__45e035b9.md` | 278496 | ? | CURRENT | - |
| `docs/corpus/sessions/General__RE_Go_completa__cb36d262.md` | 10703 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__RE_Go_deofuscacion_c__320fe958.md` | 58656 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__RE_agresivo_sin_comp__c43310af.md` | 181034 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__RE_agresivo_unificad__a183be48.md` | 217419 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__RE_tools_Go_sobre_el__ec355f10.md` | 180988 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Recuperar_flujo_y_ba__7e718073.md` | 85625 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Rediseño_web_y_API_d__e81fade1.md` | 175460 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Regenerar_protobuf_d__90e7913a.md` | 289504 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Rescate_generador_Go__c075e921.md` | 157672 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Rescate_payload_frid__0737c26c.md` | 237718 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Rescate_regenerador__093a48ff.md` | 243214 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Sistema_agentico_del__f44fc010.md` | 191869 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Software_instalado_y__cf791e13.md` | 52939 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Switch_OLED_8GB_mod__1b6223e9.md` | 196060 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Sync_chats_WhatsApp__c4418b5a.md` | 267815 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Telefonía_SMS_OTP_an__c5a5d49e.md` | 191130 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Testing_profundo_LLM__30dcdadf.md` | 95561 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Testing_profundo_LLM__60c4eee7.md` | 183926 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Testing_profundo_LLM__e1f54302.md` | 44246 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Titanium_Backup_y_mi__7d361b44.md` | 125239 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Titanium_Backup_y_mi__e783de3c.md` | 18345 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/General__Trazar_decisión_de_l__9132b984.md` | 30869 | ? | CURRENT | - |
| `docs/corpus/sessions/General__Triaje_manual_QA_y_r__def6d115.md` | 170568 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/General__Índice_consultable_d__1f969aa6.md` | 254885 | ? | CURRENT | - |
| `docs/corpus/sessions/Mavis__Full_file__46480247.md` | 231995 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/Mavis__ROL_Actúa_como_un_Ingeniero__42765510.md` | 1186 | ? | CURRENT | - |
| `docs/corpus/sessions/Mavis__Reescritura_crítica_de_carta__45850757.md` | 198714 | ? | CURRENT | - |
| `docs/corpus/sessions/Mavis__deep-research_Please_improve__43147106.md` | 1644 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/Mavis__team_deep-research_Https__43195273.md` | 4554 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/Mavis__team_deep-research_Https__43195344.md` | 4554 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/MegaDaemon-APK__Escáner_de_APK__veredicto_de_software_instalado__46561994.md` | 218448 | ? | CURRENT | - |
| `docs/corpus/sessions/MegaDaemon-NPU__Fix_ioctl_portable_LinuxAndroid_P0_CI__46562376.md` | 185787 | 2026-12-04 | CURRENT | - |
| `docs/corpus/sessions/MegaDaemon-RE__RE_profunda_Swift_Backup__Lucky_Patcher__otros__46561994.md` | 160290 | 2026-12-07 | CURRENT | - |
| `docs/corpus/sessions/Verifier__Mechanical_prose_aud__29d9e560.md` | 196907 | 2026-12-07 | CURRENT | - |
| `docs/driver_port_matrix.md` | 9313 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/01_manifiesto_extensiones.md` | 13909 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/02_rules_skills_modes.md` | 13051 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/03_hooks.md` | 9696 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/04_mcp.md` | 9547 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/05_tools.md` | 10433 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/06_endpoints_contexto.md` | 13200 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/08_licencia_precios.md` | 8917 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/09_daemon_protocolo.md` | 12230 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/10_protocolo_mcp_stateless.md` | 14610 | 2026-12-07 | CURRENT | - |
| `docs/medidas/cursor/README.md` | 2838 | 2026-12-07 | CURRENT | - |
| `docs/npu-research.md` | 10101 | 2026-12-07 | CURRENT | - |
| `docs/npu_eden_vs4l_stack.md` | 42011 | 2026-12-07 | CURRENT | - |
| `docs/research/README.md` | 9190 | 2026-12-10 | CURRENT | - |
| `docs/research/android/SM-G998B_PHASE_A_INVENTORY.md` | 8920 | 2026-12-10 | CURRENT | - |
| `docs/research/automation/SHELLY_CLOSEPAW_ANTIGRAVITY.md` | 6666 | 2026-12-10 | CURRENT | - |
| `docs/research/automation/closepaw-antigravity-native-patch.md` | 4851 | 2026-12-10 | CURRENT | - |
| `docs/research/megadaemon/MONOLITH_RESURRECTION_ROADMAP.md` | 6123 | 2026-12-10 | CURRENT | - |
| `docs/research/roms/S21_ULTRA_ROM_RECOVERY_GPU_MATRIX.md` | 6054 | 2026-12-10 | CURRENT | - |
| `docs/research/root/MIGRATION_KITSUNE_LSPOSED.md` | 9480 | 2026-12-10 | CURRENT | - |
| `docs/historico/ADJUNTOS.md` | 18222 | 2026-12-07 | HISTORICAL | docs/CONVERSACIONES.md |
| `docs/historico/AGENTE_EXTERNO_TAREAS.md` | 9769 | 2026-12-07 | HISTORICAL | docs/CONNECT_PRIMARY_SAMSUNG.md |
| `docs/historico/ANTIGRAVITY_EN_EL_MOVIL.md` | 4896 | 2026-12-07 | HISTORICAL | docs/ANTIGRAVITY_INTEL.md |
| `docs/historico/ANTIGRAVITY_ERRORES_20261127.md` | 12004 | 2026-12-07 | HISTORICAL | docs/ANTIGRAVITY_HOOKING.md |
| `docs/historico/ANTIGRAVITY_PENDIENTE_20261127.md` | 8514 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/ANTIGRAVITY_WORKSPACE_README.md` | 10363 | 2026-12-07 | HISTORICAL | docs/RE.md |
| `docs/historico/AUDIT_DELEGACION_V14.md` | 9362 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/AUDIT_ENJAMBRE_V14.md` | 10940 | 2026-12-07 | HISTORICAL | docs/OPERATIVA.md |
| `docs/historico/AUDIT_HARNESS_V13_4.md` | 11391 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/AUDIT_ROUND2_VOICE.md` | 17456 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/AUDIT_V13_2.md` | 17141 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/BACKLOG-AUTORREPARACION-AGENTICA.md` | 5164 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/BACKLOG-MEGADAEMON-INTEGRACION.md` | 7776 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/CALL_RECORDING_PRECONFIG.md` | 665 | 2026-12-04 | HISTORICAL | docs/GRABACIONES_INDICE_Y_BACKUP.md |
| `docs/historico/CONNECT_EXTERNAL_AGENT.md` | 11105 | 2026-12-07 | HISTORICAL | docs/CONNECT_PRIMARY_SAMSUNG.md |
| `docs/historico/CONNECT_EXTERNAL_AGENT_ANDROID_RE.md` | 28008 | 2026-12-07 | HISTORICAL | docs/CONNECT_PRIMARY_SAMSUNG.md |
| `docs/historico/CONNECT_EXTERNAL_AGENT_SAMSUNG.md` | 11267 | 2026-12-07 | HISTORICAL | docs/CONNECT_PRIMARY_SAMSUNG.md |
| `docs/historico/CONTINUIDAD_CALIDAD_2026-12-06.md` | 10456 | 2026-12-07 | HISTORICAL | docs/CI.md |
| `docs/historico/CUENTAS.md` | 14333 | 2026-12-07 | HISTORICAL | docs/CONVERSACIONES.md |
| `docs/historico/DNS_DIAG_20261120.md` | 4084 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/DOMINIO_ANTIGRAVITY.md` | 6311 | 2026-12-07 | HISTORICAL | docs/ANTIGRAVITY_ASIMILACION.md |
| `docs/historico/ESTADO_20261122.md` | 11471 | 2026-12-07 | HISTORICAL | docs/PLAN.md |
| `docs/historico/EXTERNAL_AGENT_BACKLOG.md` | 7685 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/EXTERNAL_AGENT_EXYNOS_PRIORITY.md` | 12807 | 2026-12-07 | HISTORICAL | docs/CONNECT_PRIMARY_SAMSUNG.md |
| `docs/historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` | 32134 | 2026-12-07 | HISTORICAL | docs/CHATGPT_FORENSE.md |
| `docs/historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md` | 9367 | 2026-12-07 | HISTORICAL | docs/CHATGPT_FORENSE.md |
| `docs/historico/GMAIL.md` | 16629 | 2026-12-07 | HISTORICAL | docs/CONVERSACIONES.md |
| `docs/historico/GO_RE_ANTIGRAVITY_Y_CI_20261122.md` | 9942 | 2026-12-07 | HISTORICAL | docs/RE.md |
| `docs/historico/HARNESS_V13.md` | 10641 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/HOJA_DE_RUTA_10_PUNTOS.md` | 7978 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/INDICE.md` | 8117 | 2026-12-07 | HISTORICAL | docs/README.md |
| `docs/historico/KALI_NETHUNTER_KERNEL_PLAN.md` | 13719 | 2026-12-07 | HISTORICAL | docs/KERNEL_NETHUNTER_PLAN.md |
| `docs/historico/LLM_MODELO.md` | 10819 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/LOGIN_COMANDOS.md` | 4907 | 2026-12-07 | HISTORICAL | docs/LOGIN.md |
| `docs/historico/LOGIN_NO_VERIFICADO.md` | 6041 | 2026-12-07 | HISTORICAL | docs/LOGIN.md |
| `docs/historico/LOGIN_RECETAS.md` | 6554 | 2026-12-07 | HISTORICAL | docs/LOGIN.md |
| `docs/historico/MASTER_PLAN_V16.md` | 14220 | 2026-12-07 | HISTORICAL | docs/PLAN.md |
| `docs/historico/MEGADAEMON_CLEANUP_PLAN.md` | 9014 | 2026-12-07 | HISTORICAL | docs/OPERATIVA.md |
| `docs/historico/MEGA_BACKUP_2026-12-03.md` | 3106 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/N3-MAGISK.md` | 20214 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/PLAN_OPTIMIZACION_BINARIO.md` | 9382 | 2026-12-07 | HISTORICAL | docs/ARQUITECTURA.md |
| `docs/historico/PLAN_RESTAURACION_OPTIMIZADA.md` | 7592 | 2026-12-07 | HISTORICAL | docs/PLAN.md |
| `docs/historico/PLAN_S21_ULTRA_V15.md` | 22168 | 2026-12-07 | HISTORICAL | docs/PLAN.md |
| `docs/historico/README.md` | 10295 | 2026-12-10 | HISTORICAL | docs/- |
| `docs/historico/RECUPERAR-MOVIL-2026-11-23.md` | 10367 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/RESCATE_20261122.md` | 7104 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/RESCATE_AUDITORIA_PR_BRANCHES_20261203.md` | 15189 | 2026-12-07 | HISTORICAL | docs/OPERATIVA.md |
| `docs/historico/RESILIENCE.md` | 10054 | 2026-12-07 | HISTORICAL | docs/RESILIENCIA.md |
| `docs/historico/ROADMAP_V14.md` | 10195 | 2026-12-07 | HISTORICAL | docs/BACKLOG.md |
| `docs/historico/SESION_20261122_MOVIL_ANTIGRAVITY.md` | 8121 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |
| `docs/historico/SWIFT_BACKUP_DEEP_DIVE.md` | 16785 | 2026-12-07 | HISTORICAL | docs/SWIFT_BACKUP_FORMAT.md |
| `docs/historico/TOKENS.md` | 16543 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/TRANSCRIPCION.md` | 20718 | 2026-12-07 | HISTORICAL | docs/AGENTE.md |
| `docs/historico/WEB_CDP.md` | 17665 | 2026-12-07 | HISTORICAL | docs/CONVERSACIONES.md |
| `docs/historico/WEB_UPTIME_2026-11-19.md` | 6066 | 2026-12-07 | HISTORICAL | docs/MOVIL.md |

## 8. How to verify

```bash
# the index and the rule
head -40 docs/README.md

# every document opens with its status header (250 of the 250 non-corpus documents)
grep -rlE '^> \*\*(What this is|Status):\*\*' docs --include='*.md' | grep -v '^docs/corpus/' | wc -l

# the documents that are still in Spanish are marked as pending translation
grep -rl 'PENDING TRANSLATION' docs --include='*.md' | wc -l

# the historical records (54) and their own rule
ls docs/historico | wc -l; head -30 docs/historico/README.md

# the English debt of docs/ (the number the gate prints)
cd crates/gates && cargo build --release
MEGADAEMON_REPO=$PWD/../../docs ./target/release/md-gates ingles

# the CI gates are still green
./target/release/md-gates lang        # 0 severe, 0 British spellings
./target/release/md-gates secretos    # no credential-shaped literal
```

The relative links can be checked with any link checker; the one used here walks every
markdown of `docs/`, resolves every `](target)` against the file that contains it and
reports the ones that do not exist. It found 48 broken links before the reorganization and
33 after; measured as the set of broken *targets* (so that a relocated file is not counted
as new) it is 45 before, 30 after and **0 new**. The 30 that remain are the ones that were
already broken (targets that never existed, such as `docs/LS_AUTH_ANALYSIS.md` and
`docs/VERIFICATION_LEDGER.md`, and the links to the external Antigravity workspace, which
is not in this repository) plus the links inside the corpus transcripts, which were left
untouched on purpose.

## 9. What is still open

1. **The translation of 169 documents.** The headers say PENDING TRANSLATION; the
   standing order of the owner (2026-12-07) is 100 % American English. The command that
   measures the debt of `docs/` is in section 8.
2. **The language ratchet of the source code.** `md-gates lang` asks for the ceiling to
   be lowered from 2,968 to 2,961 in `tools/idioma-techo.txt`. That file is outside
   `docs/` and was not touched.
3. **The 30 broken links** that point to files that never existed. They are listed in
   the output of the link checker; fixing them needs either the missing files or the
   removal of the references.
4. **The dated audits that stay at the top level** (6 of them: `AUDIT_ADVERSARIAL_V15.md`,
   `AUDIT_LLM_V16.md`, `AUDIT_V14_UI_HTTP.md`, `AUDIT_V13_1.md`,
   `AUDITORIA-CALIDAD-2026-11-23.md`, `AUDITORIA-RAMAS-2026-11-23.md`). They are marked
   HISTORICAL and they stay because the code and the tests cite them.
5. **The trunk moved while this work was running.** The patch was made on `origin/main`
   @ `2be0e93c` (2026-12-10); the trunk reached `5294c798` during the work. The only
   document that arrived was `docs/REPORT_INTEL_WIRING.md`, which was folded into the
   inventory, the index and the header. **The branch was rebased onto `5294c798`**, so it
   applies to the current `main` without a conflict.