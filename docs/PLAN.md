# MegaDaemon: the master plan


> **What this is:** The master plan: the order of the work and the rules that decide it.
> **Who should read it:** whoever picks up work, and whoever decides what the next work is.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** English

MEASURED (2026-12-04, the boss): "backlog, always backlog, and plan
everything".  `docs/BACKLOG.md` is the list of everything that is open (one
line per item, with its state and its next action).  This file is the ORDER:
what comes first, what depends on what, and what proves that each step is
done.  MegaDaemon plans too (lane M): every task that is not trivial is
planned by the daemon before it is executed, and the harness uses its plans.

## The order

| # | Phase | Lane | What it delivers | Proof | Depends on |
|---|-------|------|------------------|-------|------------|
| 1 | The conversations | A | One section per service, a thread like the original app and the search (done: `b3ac7b7d`); the attachments, the audio with its transcription, and Telegram with the clients that are really installed | the UI job of the CI and Playwright against the phone | — |
| 2 | The planner | M, C | The planner asks the free providers and returns a structured plan (done: `acf8d377`); the `plan` tool and route; the harness plans with the daemon | tests with a fake provider | 1 |
| 3 | The local LLM | N | An engine that answers (the fix), `Qwen3-0.6B-Instruct` with KleidiAI, the `json_schema` of the planner, and the scheduler by battery, temperature and RAM | `llama-bench` on the phone | 2 |
| 4 | The fronts of the dead sweep | B | The 981 knobs declared and read, in five batches (batches 1 to 3 done: `d148f62a`, `bb9346bd`, `7baab360`) | the gates and the CI | — |
| 5 | The code of the projects | L | The ports of the campaign in `main`, each one with its test | the isolated tests and the gates | — |
| 6 | One database | I | The engine, the migration, the reads, the lossless ingestion, the attachments, the chunks with FTS5, the memory, the reminders and the Drive backup (11 phases of the design) | the tests of every phase | 1 |
| 7 | MegaDaemon as the worker | K | Tasks assigned with a full specification, executed on free accounts, with the results given back | tests with a fake provider | 2, 6 |
| 8 | The harness inside | C | Sessions, memory, tools, subagents, skills, hooks, scheduled tasks and secrets inside MegaDaemon (13 phases) | the gates and the tests of every phase | 7 |
| 9 | The hardware | O | The NPU reverse engineered and used from Rust; the GPU, the DSP and the rest | the evidence of the phone and the tests | 3 |
| 10 | Learning without stopping | J | The loops on free accounts, the strategies for the context limits and the massive memory | the research and the tests of the loop | 6, 7 |

## The rules of the order

* A phase starts when its dependencies are green, not before.
* Every phase is a set of commits of ONE scope each, and every commit passes
  the gates (`md-gates`) and the CI before the next one starts.
* The CI is the only oracle for what compiles: the sandbox cannot compile the
  crate.  Locally, the pieces are proven in an isolated crate and with the
  gates.
* Nothing is lost: an item that is not done stays in the backlog with its next
  action.

## Where the detail lives

* `docs/BACKLOG.md` — every open item, by lane, with its next action.
* `historico/INDICE.md` — the documentation set (architecture, conversations,
  knobs, agent, phone, CI, reverse engineering, operations, history).
* The designs of the phases that are not started are in the workspace
  (`/workspace/scratch/research/`): the database (`datos/PLAN.md`), the
  harness (`harness/PLAN.md`), the free accounts
  (`cuentas-gratuitas/PROPUESTA.md`), the local LLM (`local-llm/`), the NPU
  (`npu/`), the native interfaces (`nativo/`) and Telegram (`telegram/`).
  They move into `docs/` when their first phase lands.
