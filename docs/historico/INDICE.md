# MegaDaemon — documentation index

> **HISTORICAL RECORD - this is not the current state of the repository.**
>
> **What this is:** the documentation index written on 2026-12-04 for the tree at `integracion/nativa-v2` (`b2d2857a`).
> **Who should read it:** someone looking for what was true when it was written - not for what is true now.
> **Measured vs claimed:** what it says was measured when it was written; it was not re-measured afterwards.
> **Status:** HISTORICAL - merged into [README.md](../README.md) and moved to `docs/historico/` on 2026-12-11 by the documentation reorganization.
> **Why:** That tree is not the trunk any more. The trunk is `main`, and the set of documents this index described has been reorganized against it (the tree the reorganization was made on was `origin/main` @ `2be0e93c`, 2026-12-10; `main` keeps moving).
> **Nothing was deleted:** the full text is below, unchanged.

> This set documents what MegaDaemon **is today**, measured against the
> repository at branch `integracion/nativa-v2` (HEAD `b2d2857a`, 2026-12-04)
> and against the agent memory topics listed in section 3.
> Every claim carries its evidence: a file path (with line numbers where it
> matters) or the name of a memory topic. Anything that could not be
> verified is marked **NOT VERIFIED**.

---

## Index of this file

1. [What this set is](#1-what-this-set-is)
2. [The documents](#2-the-documents)
3. [Sources and how to read the citations](#3-sources-and-how-to-read-the-citations)
4. [The state of the tree these documents describe](#4-the-state-of-the-tree-these-documents-describe)
5. [What is missing](#5-what-is-missing)

---

## 1. What this set is

The repository already carries more than 200 documents in `docs/` (see
`ls docs/`; the inventory includes audits, plans, per-device inventories and
reverse-engineering reports). This set is different in purpose: it is the
**navigable, current** description of the running system — the parts a new
engineer needs in order to change the code without breaking it.

The documents are written to be read in this order the first time, and then
consulted one at a time.

## 2. The documents

| Document | What it answers |
|---|---|
| [`INDICE.md`](INDICE.md) | What this set is, which sources back it, and what is still missing. |
| [`ARQUITECTURA.md`](../ARQUITECTURA.md) | What MegaDaemon is, which crates and modules exist, how the daemon, the Web UI, the MCP surface and the phone deployment fit together, and how data flows between them. |
| [`CONVERSACIONES.md`](../CONVERSACIONES.md) | The conversation hub: every source, the store, the tools and routes, the UI view, what each service contributes today, and what is missing (WhatsApp, Telegram and its clients, ChatGPT, Claude, Gemini, DeepSeek, Grok, MiniMax, Kimi, Antigravity). |
| [`KNOBS.md`](../KNOBS.md) | The knob system: declarative authorship (`seccion_knobs!`), the `md-gates knobs` gate and its candidate meter, the memoized configuration, the self-tuning loop (`agent_ajustes`), and the state of the uncommitted sweep. |
| [`AGENTE.md`](../AGENTE.md) | The agentic system: the loop, effects and profiles, SEERE, providers and the LLM gateway, the task scheduler and job queue, the digest, the voice runtime, and what is stubbed. |
| [`MOVIL.md`](../MOVIL.md) | The phone: the one-liner installer, the tunnel and the relay, updating, restarting, verifying, the tools available on the device, and the measured timings. |
| [`CI.md`](../CI.md) | The workflows and jobs, what each gate does, the known flakes, the sandbox limits (OOM on `cargo check`), and how a change is verified. |
| [`RE.md`](../RE.md) | The reverse-engineering material: the sources catalogued, the campaign, and the licensing rule (document yes, copy no). |
| [`OPERATIVA.md`](../OPERATIVA.md) | How to work in this repository: the shared-repo rules, secrets handling, pushing and reading the CI verdict, and the language rule. |
| [`HISTORIA.md`](../HISTORIA.md) | The chronology of the work: what was measured and fixed, with dates and commit hashes where they can be verified. |

## 3. Sources and how to read the citations

Two sources of truth, in this order of authority:

1. **The repository** at `/workspace/md-root`, branch `integracion/nativa-v2`.
   Citations look like `rust-core/src/knobs.rs:183` (file and line) or
   `deploy/megadaemon-oneliner.sh` (file only).
2. **The agent memory topics.** The ten topics named in the original task
   brief (`megadaemon-audit`, `megadaemon-ci-verde-tamano`,
   `megadaemon-drive-renovacion`, `megadaemon-movil-ahogo`,
   `megadaemon-movil-mecanismo`, `megadaemon-movil-reparacion`,
   `megadaemon-rojos-calidad-dic2026`, `megadaemon-stack-autocontenido`,
   `megadaemon-tercera-pasada`, `megadaemon-web-ui`) **do not exist**;
   reading each one returns `topic not found`. The topics that do exist and
   are used here are:

   | Topic | What it contributes |
   |---|---|
   | `megadaemon-fleet-collab` | Shared-repo working rules, secret handling, the channel to the phone, the three-part commit rule. |
   | `megadaemon-estado-2026-11-22` | Measured state of the repo on 2026-11-21/22, the CI OOM, the phone stack saturation. |
   | `megadaemon-main-trunk-y-push-protection` | `main` is the trunk, push protection (GH013), the installer test bank. |
   | `megadaemon-directiva-unsafe-calidad` | The `unsafe` directive, the measured census, the crate-isolated validation recipe, the OOM limit. |
   | `megadaemon-campana-re-dossiers` | The 8-round RE campaign, the dossier convention, the IP rule, the port directives, license resolution, applied ports. |
   | `md-mcp-phone-measurement` | How to measure the phone over MCP: the 1024-char cap, the ~30 s timeout, the background-sweep pattern. |
   | `mitm-proxy-2026-11-23` | The 502-vs-530 rule, the supervisor self-kill root cause, that branch's commit list. |
   | `antigravity-asimilacion-movil` | The Antigravity upstream project, the endpoint patch, the GUI gate. |
   | `integracion-agente-en-megadaemon` | The owner's request to live inside MegaDaemon through its own API. |
   | `regeneracion-go-antigravity` | The Go regeneration contract and its measured corpus. |

Citation conventions used in this set:

- `file.rs:123` — a specific line in the file at the current HEAD.
- `memory topic: <name>` — a fact that only exists in the agent memory.
- **NOT VERIFIED** — the claim could not be checked against the repository or
  the memory in this session. It is stated so that it is not mistaken for a
  measurement.
- **in the tree, not committed** — the code exists in the working tree of
  `/workspace/md-root` but is not in any commit. It is not shipped.

## 4. The state of the tree these documents describe

Two facts change how every document in this set must be read:

1. **The working tree is dirty.** `git status --porcelain` reports **399**
   entries: 278 untracked files (mostly under `artifacts/re/campaign/` and
   `rust-core/tests/`) and 121 modified files (116 under `rust-core/src/`,
   one under `tools/`, two under `state/`). The uncommitted work belongs to
   sub-agents that died; it is described as *in the tree, not committed*
   wherever it matters.
2. **The branch history was rewritten.** `git log` on
   `integracion/nativa-v2` contains **150 commits, all dated 2026-12-04**.
   The work of 2026-11 is therefore reconstructed from the dated
   `MEASURED (...)` notes inside the code and documents, and from the
   memory topics — not from `git log`. See [`HISTORIA.md`](../HISTORIA.md).

## 5. What is missing

- The **phone is not reachable from this session**. Every phone measurement
  in [`MOVIL.md`](../MOVIL.md) is a historical measurement from the memory
  topics and the dated code comments; none of it was re-measured here.
- **Nothing was compiled.** `cargo` was not run (it is forbidden for this
  task, and it OOMs on a 2-CPU/3-GB node anyway — see
  [`CI.md`](../CI.md)). Claims about what compiles are static readings of the
  source.
- **The ten requested memory topics do not exist** (section 3). Where their
  subject matter was needed, it was taken from the repository instead and the
  gap is named in the relevant document.
