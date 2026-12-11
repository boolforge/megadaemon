# The agentic system


> **What this is:** The agentic system: the loop, the effects, SEERE, the providers and the LLM gateway, the scheduler, the digest and the voice.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The loop, effects and profiles, SEERE, providers and the LLM gateway, the
> task scheduler and the job queue, the digest, the voice runtime, and what
> is stubbed.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) unless a line says otherwise.

---

## Index of this file

1. [The loop](#1-the-loop)
2. [Events, effects and the pure reducer](#2-events-effects-and-the-pure-reducer)
3. [Profiles](#3-profiles)
4. [What the loop guarantees](#4-what-the-loop-guarantees)
5. [SEERE](#5-seere)
6. [Providers and the LLM gateway](#6-providers-and-the-llm-gateway)
7. [The task scheduler and the job queue](#7-the-task-scheduler-and-the-job-queue)
8. [The digest](#8-the-digest)
9. [The voice runtime](#9-the-voice-runtime)
10. [Self-improvement](#10-self-improvement)
11. [What is stubbed](#11-what-is-stubbed)

---

## 1. The loop

The agent is **not** one call to a model. `rust-core/src/agent_loop.rs:1-45`
states the goal as a loop: decide, call a tool, **evaluate**, correct
itself.

The code is split in two, deliberately:

| Part | File | Role |
|---|---|---|
| the shell | `rust-core/src/agent_loop.rs` | builds the pure state, calls the core, returns the report. **It does not call the model and does not call the tools.** (`agent_loop.rs:34-40`) |
| the core | `rust-core/src/efectos.rs` | the reducer, the inference handler, the tools handler, the tasks handler and the loop itself |

`agent_loop.rs:44-52` names the pattern this follows ("Pattern 1 — the loop
as an effect handler", also in `docs/PATRONES_CLI_RUST_DEFINICION.md`):
the same loop serves the interactive agent, the programmatic agent and the
subagent; the only thing that changes is the `Perfil`.

Commit `db973a5a` (2026-12-04) records the merge of the two views: "the
hybrid mode is chosen by model + **chat and agent are ONE view**".

## 2. Events, effects and the pure reducer

`rust-core/src/efectos.rs`:

| Item | Line | Role |
|---|---|---|
| `enum Evento` | `:165` | the input: `UserInput`, `ToolResult`, `TaskDone`, `Tick` |
| `enum Efecto` | `:242` | the output: the things to do |
| `struct Informe` | `:417` | the report of one loop |
| `struct Deps<'a>` | `:450` | the injected dependencies (the model backend, the tool executor, the router) |
| `reducir(estado, evento) -> (Estado, Vec<Efecto>)` | `:476` | **pure**: no model call, no tool call, no I/O |
| `manejar_inferencia()` | `:994` | the only place that calls the model |
| `manejar_herramientas()` | `:1017` | the only place that calls the tools |
| `manejar_tareas()` | `:1045` | the only place that starts asynchronous work |
| `bucle()` | `:1115` | the recursion, as an explicit stack (no process stack overflow) with a hard cap on events |

The contract, quoted from `efectos.rs:11-30`:

```
bucle(state, evento):
    (state, efectos) = reducir(state, evento)
    for e in efectos:
        evento' = manejar(e)      # inferencia | herramientas | tareas
        state = bucle(state, evento')
```

The I/O of the failure journal is done by the **driver** (`bucle`) through
the `Diario`, never by the reducer (`efectos.rs:32-36`).

`agent_loop.rs:14-22` adds that the chat backend is **injected**
(`ChatBackend`) and that the module does **not** touch `providers.rs`.

## 3. Profiles

`rust-core/src/efectos.rs:96-160` defines `Perfil` — the per-mode limits and
permissions:

| Field | Interactivo | Programatico | Subagente |
|---|---|---|---|
| `max_calls_per_tick` | 3 | 3 | (see the source) |
| `max_eventos` | 64 | 48 | (see the source) |
| `max_shell_spawns_per_tick` | 4 | 4 | (see the source) |
| `ventana_fallos_ticks` | 5 | 5 | (see the source) |
| `permite_delegar` | true | true | (see the source) |
| `permite_hablar` | true | false | (see the source) |
| `persiste_fallos` | true | true | (see the source) |

(`rust-core/src/efectos.rs:119-160`; the Subagente arm is at the end of that
range — read it in the file.)

The shell spawn cap exists because of the phone: `agent_loop.rs:22-27`
records a measured restriction of **load 17.65, 128 % IRQ, 876 processes** —
every tool call creates 2+ processes (`su -mm -c sh -c …`), so a closed loop
without a cap takes the phone down. The executor is expected to reuse **one
persistent root shell over a unix socket** instead of a `su` per call.

The profile is built at `agent_loop.rs:969`:
`efectos::Perfil::for_modo(self.modo).con_cfg(&self.cfg)` — the profile is
the code default **overlaid** with the configuration.

## 4. What the loop guarantees

From `agent_loop.rs:5-20`:

1. **Memory of failures** (`failures.ndjson`): the action, the error and
   what worked. The same error is not repeated in the next cycle: before
   executing, the loop consults the memory and marks the action as "avoid",
   and the model prompt **includes** the summary of what failed.
2. **Hourly budget, not per-action**, with real cost: tokens and latency
   measured, and the price **with its source**. Without a source the cost is
   `NO VERIFICADO`, never invented (`agent_loop.rs:57-60`).
3. **Honest degradation**: if the model returns garbage, the loop does not
   invent an action; it applies a **fixed criterion** (the same as the
   voice's `RuleBrain`: reclaim > ask > say > stay silent).
4. **The prompt never carries the API key or the session token**: it is built
   from the task, the failure memory and the list of providers (endpoints
   without credentials).
5. **Meta-agent**: the request is routed to the right node/service (`service_bus`
   plus the board).
6. **A three-state circuit breaker** (closed / open / half-open) with
   exponential backoff and a measured recovery window: if the cheap provider
   falls, it falls to the next, and **local SEERE is the last resort**, so
   the swarm is never voiceless.

## 5. SEERE

`rust-core/src/seere_v11.rs` is the **local** engine: it answers without a
network, which is what makes the fallback chain end in something usable.

| Item | Value | Evidence |
|---|---|---|
| Version | `v11.0-rust-apex` | `seere_v11.rs:13` |
| State directory | knob `re.seere_state_dir` (default: the app state directory) | `seere_v11.rs:17-24` |
| Shared memory (VLA) | knob `re.seere_shm_path` | `seere_v11.rs:26-32` |
| Action-turn tokens | knob `re.seere_action_max_tok` (default 256) | `seere_v11.rs:34-39` |
| Grammars | `build_act_grammar`, `build_final_grammar`, `build_plan_grammar`, `build_bin_grammar`, `build_opcode_only_grammar` | `seere_v11.rs:306-352` |
| Prompt | `sys_prompt(mode, lang)`, `sys_prompt_with(mode, lang, re_opcodes)` | `seere_v11.rs:380-384` |
| Grammar files shipped | `state/seere.gbnf` (763 B), `state/seere_bin.gbnf` (60 B), `state/seere_final.gbnf` (42 B) | `ls state/` |

Other public helpers: `detect_lang`, `host_fingerprint`, `strip_control`,
`compact`, `safe_math`, `map_opcode`, `normalize_action`,
`opcode_arg_valid`, `final_tool_accepts_empty` (`seere_v11.rs:454-860`).

`export_shared_ssot_files()` (`:429`) writes the shared grammar files so
every instance uses the same ones.

## 6. Providers and the LLM gateway

### 6.1 The router

`rust-core/src/providers.rs:1-40`: the router lives in its **own file**
(`providers/smart_router.rs`) and is re-exported (`providers.rs:36-40`) with
this set: `choose_for_task`, `resolve_for_task`, `BudgetView`, `CostClass`,
`ModelResolution`, `ProviderCapacities`, `ProviderChoice`, `RoutingContext`,
`SelectionPlan`, `TaskComplexity`, `TaskRequirements`, `ToolProtocol`.

The comment at `providers.rs:22-35` explains why the router is a separate
file with a `#[path]` declaration instead of a child module: `providers.rs`
is also compiled by the `md-backup-core` crate with a `#[path]`, and a child
module declared inside it would be looked for in a different directory in
that crate.

Providers named in the header (`providers.rs:1-6`): **MiniMax** (M2.7 /
M2.5 and their highspeed variants), **GitHub Models** (via the `gh` CLI),
**Pollinations** (zero key), **OpenRouter `:free`**, **Groq**, **Cerebras**,
**Google AI Studio**, **Mistral**, **Hybrid** (Rust RE tools + cloud) and
**local SEERE v12**.

The keys live in `providers.json` inside the state directory
(`providers.rs:47-66`), with a historical fallback path
(`/data/user/0/com.agy/files/megadaemon/state/providers.json`, `:44`). The
file was moved out of the app's private directory because that directory is
**not** in the phone's backup zone, so the user's BYOK keys were not being
backed up (`providers.rs:47-58`).

The router's rule: the local engine first, then the verified free tier, and
the paid one only when the wallet allows it (`providers.rs:19-23`).

### 6.2 The OpenAI-compatible gateway

`rust-core/src/llm_gateway.rs:1-30` states the idea, decided by the owner on
2026-11-22: the client (Antigravity or another) always speaks to **one**
model, `megadaemon`, and MegaDaemon routes, falls back and returns the
traceability (which provider answered, whether there was a fallback, the
latency, the tokens).

| Rule | Detail |
|---|---|
| Endpoint | `http://127.0.0.1:9090/v1/chat/completions` |
| Response shape | exactly OpenAI (`id`, `object`, `created`, `model`, `choices`, `usage`) (`llm_gateway.rs:38-45`) |
| Trace | only when the client asks (`"include_trace": true`) |
| Reasoning | only when the client asks (`"include_reasoning": true`) — before the hardening, the model's chain of thought leaked into the message |
| Bad input | empty or invalid `messages` ⇒ **400**, not a 200 with an error body |
| `model: "megadaemon"` | full routing: the vault's default model and its cascade |
| Testability | all routing is injectable (`chat_completions_with`) so the suite is deterministic and network-free |

The measured result recorded in the header (`llm_gateway.rs:25-31`):
`megadaemon-core chat minimax-m3.1-flash "..."` returned
`{"vendor":"MiniMax","latency_ms":1232,"fallback_used":false,"reply":"MINIMAX_OK"}`
on the phone, and the Antigravity language server cannot call an external
provider directly because its model catalog is closed and its ids are
obfuscated (`MODEL_PLACEHOLDER_*`), so a BYOM pointing at this gateway is
the clean route.

## 7. The task scheduler and the job queue

Two different queues, for two different jobs.

### 7.1 The task scheduler (`rust-core/src/task_scheduler.rs`)

The shared queue of the fleet. Public API:

| Function | Line | Job |
|---|---|---|
| `submit` / `submit_now` | `:180`, `:225` | enqueue a task (with a priority) |
| `list` / `get` / `cancel` / `retry` | `:234`, `:239`, `:249`, `:265` | inspect and control |
| `run_due(max)` | `:332` | run the tasks that are due |
| `run_task(id)` | `:457` | run one task |
| `persist` / `restore` | `:500`, `:551` | survive a restart |
| `export_tasks` / `export_all_tasks` / `merge_tasks` / `import_tasks` | `:642`-`:798` | move work between instances |
| `stats` / `list_json` / `task_json` / `journal_json` | `:850`-`:917` | reporting |
| `pausar_por_cuota` | `:1047` | pause by quota exhaustion, with the reset time and the reason |
| `migrar_tareas` | `:1068` | move a task to another node |
| `expirar_leases` / `renovar_lease` | `:1090`, `:1135` | reclaim the work of a dead worker |
| `repartir_por_nodo` | `:1150` | hand out work |
| `redistribute_ignored` | `:1309` | the tasks that were ignored come back (commit `61d88e8d`) |

### 7.2 The job queue (`rust-core/src/job_queue.rs`)

A SQLite queue with leases:

| Function | Line | Job |
|---|---|---|
| `open(db_path)` | `:72` | open the database |
| `enqueue` | `:108` | add a job |
| `claim_next(lease_seconds)` | `:135` | atomically claim the next job with a lease |
| `complete(id, result)` | `:180` | finish it |
| `fail_or_retry(id, err)` | `:192` | fail it or retry it |
| `cancel(id)` | `:209` | cancel it |
| `list(limit)` | `:221` | list |

Commit `c287701a` (2026-12-04) added the tests: "the guard of the routes
checks the METHOD and that somebody serves them; **the attempts of the queue
are tested**".

## 8. The digest

`rust-core/src/agent_digest.rs`:

| Function | Line | Job |
|---|---|---|
| `fecha(epoch)` | `:86` | the readable date |
| `procesar(...)` | `:143` | process one batch |
| `guardar(kind, md, resumen)` | `:248` | store the result |
| `digest(modelo, max_conversaciones)` | `:365` | build the digest |
| `ultimo_digest()` | `:425` | the last one |
| `indice()` | `:438` | the index |

The digest reads the **`conversations.digest`** store — the one that was
empty until the conversation hub filled it (commit `9d469204`, 2026-12-04:
"the conversation hub imports EVERY source and **the digest finally reads
them**").

## 9. The voice runtime

`rust-core/src/voice_runtime.rs` is the part of the agent that acts without
being asked (the "voice" of the node on the bus).

| Item | Line | Job |
|---|---|---|
| `voice_enabled`, `voice_interval_secs`, `voice_cooldown_secs`, `voice_budget_per_hour`, `voice_peer_ttl_secs`, `voice_lease_secs` | `:51`-`:76` | the knobs |
| `state_dir`, `board_path`, `voice_state_path`, `journal_path`, `sync_dir` | `:85`-`:107` | the files |
| `load_voice_state` / `save_voice_state` | `:116`, `:124` | the state |
| `budget_available` | `:159` | the budget check |
| `profile()` | `:191` | the voice profile of this node |
| `owner_id()` | `:225` | the owner of the node |
| `build_context()` | `:234` | the context the brain decides with |
| `default_brain() -> Box<dyn Brain>` | `:320` | the default brain |
| `allowed_tools` / `vetoed_tools` / `special_tools` | `:392`-`:402` | the tool policy |
| `is_vetoed` / `is_allowed` | `:407`, `:416` | the checks |

The brain implementations are named in `voice_runtime.rs:33`: `LlmBrain`,
`PeerView`, `RuleBrain`, `TaskView`. The fixed criterion of the RuleBrain
(reclaim > ask > say > stay silent) is the same one the agent loop uses when
the model returns garbage (`agent_loop.rs:15-18`).

`despachar_tool` is the dispatcher the cockpit uses for
`POST /api/tool/<name>`; it asks the three registries in order
(`rust-core/src/cockpit_server.rs:3717-3735`).

## 10. Self-improvement

Two modules with different jobs, documented in full in
[`KNOBS.md`](KNOBS.md#7-the-self-tuning-loop):

| Module | Job |
|---|---|
| `rust-core/src/agent_mejora.rs` | **learns** — reads the planner journal and the queue, finds the error that repeats, writes the learning note (markdown 0600 + NDJSON index + pointer to the latest) |
| `rust-core/src/agent_ajustes.rs` | **applies** — proposes, applies within bounds, records and reverts knob changes |

`agent_mejora.rs:1-22` is explicit that the note is a measured fact: with
no failures it says "no failed tasks"; with nothing to learn it invents
nothing. Its public API: `analizar` (`:67`), `activo` (`:203`),
`aprender` (`:208`), `ultima_nota` (`:300`), `indice` (`:315`).

## 11. What is stubbed

| Area | State | Evidence |
|---|---|---|
| **The Go regeneration module** | the regenerated Go module was **never compiled**: there is no Go toolchain in the sandbox and compiling was forbidden, so the syntax was validated with a parser of its own. The root should run `go vet ./...` / `go build ./...`. 1,916 functions remain without pseudocode. | memory topic `regeneracion-go-antigravity` |
| **Signal conversations** | deliberately not decrypted (the key is device-bound) | `rust-core/src/sync_chats.rs:371` |
| **The Antigravity endpoint patch** | the patch and the capture were **NOT VERIFIED** because the phone was down at the time | memory topic `antigravity-asimilacion-movil` |
| **The MITM work** | everything that touches the device was **NOT VERIFIED** (ADB unreachable, tunnel 502) | memory topic `mitm-proxy-2026-11-23` |
| **The persistent root shell** | the executor "must" reuse one persistent root shell over a unix socket instead of a `su` per call; whether the executor does that today is **NOT VERIFIED** statically | `agent_loop.rs:22-27` |
| **The `ReglaBrain` / LLM brain choice** | `default_brain()` exists; which brain is active under which conditions is **NOT VERIFIED** here | `voice_runtime.rs:320` |
| **The model catalog** | `model_catalog.rs` and `model_options.rs` exist and are wired to the configuration, but the list of models verified as reachable is **NOT VERIFIED** | `rust-core/src/model_catalog.rs` |
| **The agent as an MCP tool** | the owner's request (2026-11-23) to be callable *through* MegaDaemon's own API is recorded but **nothing was implemented** at that date | memory topic `integracion-agente-en-megadaemon` |
| **No `todo!()` or `unimplemented!()` in the agent modules** | a grep of `agent_loop.rs`, `efectos.rs`, `agent_motor.rs`, `seere_v11.rs`, `voice_runtime.rs` and `agent_digest.rs` found **none** | grep over those six files |
