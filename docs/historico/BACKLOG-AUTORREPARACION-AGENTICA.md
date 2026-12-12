# Agentic self-repair — what is done and what is left

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the agentic self-repair backlog.
> **Who should read it:** someone looking for what was true on 2026-12-05 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-05; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [BACKLOG.md](../BACKLOG.md).
> **Nothing was deleted:** the full text is below, unchanged.

**MEASURED (2026-12-05).** The phone of the boss was committing to `main`
every minute, the daemon answered 502 for long stretches and the tunnel went
down. The deterministic engine of the self-repair (`rust-core/src/self_repair.rs`)
knew how to fix eleven symptoms, but it never checked whether the fix
WORKED, it had no memory and it could not answer a symptom it had never seen.
This document says what the agentic layer adds and what stays in the backlog.

## What is already in the tree

- `rust-core/src/agent_repair.rs` — the agentic layer:
  1. **DETECT**: the diagnostics of the engine become INCIDENTS with a stable
     FINGERPRINT (the symptom plus the SHAPE of its detail: the numbers
     change every cycle, the shape does not).
  2. **REMEMBER**: a ledger on disk (`<state>/agent/repair/ledger.json`):
     how many times, when it was first seen, the remedy that worked, the
     patch that was proposed.
  3. **REPAIR**: the remedy that worked is applied again without asking
     anybody (that is the learning).
  4. **ESCALATE**: if the symptom survives, the MODEL is asked (the local
     engine first — SEERE over llama.cpp — then the cloud providers) with a
     JSON schema.
  5. **VERIFY**: the diagnostics run again. What worked is remembered; what
     did not is undone (a knob goes back to its value) and is not tried again.
  6. **PATCH ITSELF**: if no allowed action can fix it, the model may propose
     a code patch. The daemon NEVER applies it to the running binary: the
     proposal is written WITH THE EVIDENCE to `<state>/agent/repair/patches/`.
- `megadaemon-core agent-repair` — the same cycle, on demand.
- The closed lists: six actions (`reiniciar_daemon`, `arrancar_tunel`,
  `limpiar_urls`, `limpiar_copias_service_d`, `parar_legacy`,
  `ajustar_knob`) and three knobs (`tunel.publicar_url`,
  `auto_update.intervalo_min`, `autorreparacion.ciclo_min`). The model can
  ask for nothing else.
- The budget (three actions per hour), the cooldown (thirty minutes per
  fingerprint) and the escalation threshold (two cycles): no loops.

## The backlog (nothing here is dropped, it is queued)

### A1 — The lane that closes the loop of the self-patch
The daemon proposes a patch and writes it to the state dir. Nobody picks it
up. The lane that owns the repo has to: read the proposals, validate them
with the gates (`md-gates sintaxis`, `md-gates higiene`, `md-gates lang`),
open a PR and let the CI publish the release. Until that exists, the
self-patch is a proposal, not a change.

### A2 — Drive as a channel of configuration
The phone already talks to Drive (the credentials are published in the
channel). If a small file in Drive carried the knobs that the daemon may
change, the sandbox could reconfigure the phone WITHOUT the tunnel: today
the tunnel is the only way in and it was down for hours. The mechanism is
there (`rust-core/src/drive_native.rs`); what is missing is the contract
(the file, its schema, who may write it, how the daemon detects a change and
how it rolls back).

### A3 — Halving the language ratchet
The gate of the language is a ratchet at 20.444 findings. The boss asked for
half. The debt is concentrated: the first thirty files hold 5.305 of them
(`cockpit_server.rs` alone has 476). The recipe is the one already used by
the nativization lane: translate a file, re-measure, lower the ceiling.

### A4 — The nativization lane, with zero slack
The ceilings of the shell and of Python are now the REAL measured values:
not one line can be added anywhere. What is left is to NATIVIZE the files
that are marked `pendiente` (72 files, 16.252 lines) and to lower the
ceiling of every one of them as it goes.

### A5 — The phone, when the tunnel is down
The daemon answers 502 when it is busy and the tunnel dies with it. The
keeper (`deploy/97-megadaemon-keeper.sh`) has to detect a HUNG daemon (not
only a dead one), kill it and start it again, and the tunnel has to be
watched by somebody that does not live in the daemon.

### A6 — The symptom that the engine does not know
Eleven symptoms are known. The ones measured today are not among them: the
spam of the channel (fixed with the `canal-guard`), the zombie flood
(fixed with the reaper), the thrashing of the swap (fixed with the guardian
of the pressure and the reserve of `mlock`) and the daemon that hangs
(A5). Each of them deserves its own symptom in the engine, with its own
remedy, so the agentic layer does not have to discover them with the model.
