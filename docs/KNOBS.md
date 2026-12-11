# The knob system


> **What this is:** The knob system: declarative authorship, the gate that proves the code reads it, the memoized configuration and the self-tuning loop.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> How a knob is declared once, how the gate proves that the code really reads
> it, how the configuration is memoized, how the agent tunes itself, and what
> state the uncommitted sweep is in.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) unless a line says otherwise.

---

## Index of this file

1. [The problem](#1-the-problem)
2. [Declarative authorship: seccion_knobs!](#2-declarative-authorship-seccion_knobs)
3. [The registry and the catalog](#3-the-registry-and-the-catalog)
4. [The gate: md-gates knobs](#4-the-gate-md-gates-knobs)
5. [The candidate meter](#5-the-candidate-meter)
6. [The memoized configuration](#6-the-memoized-configuration)
7. [The self-tuning loop](#7-the-self-tuning-loop)
8. [The uncommitted sweep](#8-the-uncommitted-sweep)
9. [What is missing](#9-what-is-missing)

---

## 1. The problem

Before the declarative form, a knob was written **three times**: the value
in the section, the range in the table of `validar()` and the default in
every read. The gate verified that the three agreed, but nothing derived
them. `rust-core/src/knobs.rs:1-30` states the rule as the boss phrased it:

> "declare every knob once (type, value, range, description, who can write
> it) and derive the section, the typed accessor, the validation and the
> catalog from it".

A knob that nobody reads is a promise the system does not keep: the measured
finding was that 70 knobs were documented in `effective_config.rs` and only
28 were read by the code — 52 were decoration, shown in the UI but changing
nothing (`crates/gates/src/knobs.rs:1-12`).

## 2. Declarative authorship: seccion_knobs!

`rust-core/src/knobs.rs:183-215` defines the macro. Its canonical shape
(`:13-21`):

```
seccion_knobs! {
    seccion_proveedores, mod proveedores {
        /// Timeout of ONE call to a provider, in seconds.
        timeout_s: u64 = 45, rango 5..=600, motor;
        /// Retries per provider (only 429/5xx/transport/timeout).
        reintentos: u64 = 2, rango 0..=10, motor;
    }
}
```

From **one** declaration the macro generates:

| Generated | What it is |
|---|---|
| `fn seccion_proveedores() -> Value` | the section function with the factory values |
| `pub mod proveedores` | a module with the **typed accessors** (`proveedores::timeout_s() -> u64`) |
| `proveedores::KNOBS` | the metadata table (type, default, min, max, description, author) |

Supporting pieces in the same file:

| Item | Location | Role |
|---|---|---|
| `enum Tipo` (U64, F64, Bool, Str, Lista, Mapa) | `:33-60` | the type of a knob |
| `enum Autor` (Usuario, Motor, Ambos) | `:65-90` | who may write it |
| `knob_tipo!`, `knob_autor!`, `knob_minimo!`, `knob_maximo!`, `knob_retorno!`, `knob_leer!` | `:122-180` | the type-level helpers |
| `Knob::ruta()`, `Knob::dentro_del_rango()` | `:103-116` | the dotted path and the range check |

The default author is the **owner of the instance** (`Usuario`); `motor` is
the self-tuning engine with its guards; `ambos` is both
(`rust-core/src/knobs.rs:122-141`).

## 3. The registry and the catalog

`knobs::todas()` (`rust-core/src/knobs.rs:218-228`) is the registry of every
declared knob:

```
v.extend(crate::effective_config::proveedores::KNOBS.iter());
v.extend(crate::effective_config::tuning::KNOBS.iter());
```

A declared section that is not in this list would be neither validated nor
shown in the catalog — the gate checks the list has every declared section
(`:218-224`).

Two consumers:

| Function | Location | Job |
|---|---|---|
| `catalogo()` | `rust-core/src/knobs.rs:230-256` | the catalog for the API and the UI: `{ruta, seccion, clave, tipo, por_defecto, min, max, descripcion, autor}` per knob |
| `validar_cambios()` | `rust-core/src/knobs.rs:258-286` | rejects a change that falls outside the declared range |

`validar_cambios()` is called from the configuration write path. **In the
committed tree it is called** (see section 8 for what the uncommitted sweep
does to it).

## 4. The gate: md-gates knobs

`crates/gates/src/knobs.rs` is the gate. Its header (`:1-25`) states the
intent: how many of the documented knobs the code **really** reads, whether
the **type** of the getter matches the value, and whether the **default** of
the code is the default of the factory.

It is a **ratchet**: the number of knobs that nobody reads may not grow.

### 4.1 The four ceilings

| Ceiling | Constant | Value | What it counts |
|---|---|---|---|
| orphan knobs | `TECHO_HUERFANOS` (`:37`) | **0** | documented knobs nobody reads |
| type mismatches | `TECHO_TIPOS` (`:40`) | **0** | reads whose getter type differs from the value type |
| default mismatches | `TECHO_DEFECTOS` (`:43`) | **0** | reads whose literal default is not the factory default |
| unregistered sections | `TECHO_SIN_REGISTRAR` (`:46`) | **0** | declared sections missing from `knobs::todas()` |

The history of the ceilings is in the git log: `85ba26ee` "the ceiling of
the orphan knobs goes DOWN to 37", `55ecc041` "DOWN to 46", `7c6494e5` "the 36
orphan knobs are wired, the ratchet of orphans goes to 0".

### 4.2 What it measures

`cmd()` (`crates/gates/src/knobs.rs:597-670`):

| Measurement | How |
|---|---|
| documented | the leaves of the `json!` sections of `effective_config.rs` (parsed per `fn seccion_<name>()`) |
| declared | the knobs written in `seccion_knobs!` blocks |
| read | the calls to the getters `u64_de`, `f64_de`, `bool_de`, `string_de`, `vector_de`, `pares_de`, `valor` (`:48-56`) |
| type check | the getter name implies the type; compared with the type of the factory value |
| default check | the literal default at the call site compared with the factory value |
| unregistered | every declared section must appear as `effective_config::<seccion>::KNOBS` in `rust-core/src/knobs.rs` (`:629-638`) |

### 4.3 The output

Without `--catalogo` the gate prints one line
(`crates/gates/src/knobs.rs:656-670`):

```
knobs: <documented> documentados (<declared> declarados) · <read> leidos ·
  <unread> sin leer (techo <ceiling>) · <n> con el tipo distinto (techo <c>) ·
  <n> con el default distinto (techo <c>) · <n> secciones sin registrar
  (techo <c>) · <n> candidatos a knob (medidor, no bloquea)
```

`--catalogo` writes the audit catalog instead (`:672+`).

## 5. The candidate meter

`--candidatos` (`crates/gates/src/knobs.rs:600-611`) is the meter: it lists
the **constants in the code that are not yet knobs**.

```
candidatos a knob: <N> constantes del codigo que todavia no son un knob
  <file>:<line>  <name>: <type> = <value>
```

It prints at most 400 entries. The count also appears in the normal output
line, marked "(medidor, no bloquea)" — the meter **measures, it never
blocks**.

Commit `53b90477` (2026-12-04) is the one that put it inside the daemon:
"the generator of candidates is a meter of the gate and **runs inside
MegaDaemon**". The gate's own `candidatos_con()` and the in-daemon generator
are two implementations of the same idea.

## 6. The memoized configuration

`rust-core/src/effective_config.rs` is the canonical configuration engine.
Its header (`:1-30`) explains the original problem: 91 environment variables
spread over 194 modules and about 40 loose state files, so nothing was
editable at runtime and the Web UI was a mirror of a third of the daemon.

| Piece | Location | Behavior |
|---|---|---|
| factory values | `fabrica()`, one function per section | the documented defaults; the UI shows them as "factory" versus "edited" |
| effective configuration | `leer()` | factory + file + environment variables (the environment wins, so an already-deployed instance does not break) |
| write | `escribir()` | atomic write with validation |
| dotted accessors | `u64_de`, `f64_de`, `bool_de`, `string_de`, `vector_de`, `pares_de`, `valor` | read a leaf by dotted path |
| hot reload | the file cache key | the file is re-read when its (mtime, bytes) change, so an edit from the UI takes effect on the next call |

### 6.1 The memoization

Three caches in `effective_config.rs:47-58`:

| Cache | Type | Key |
|---|---|---|
| `FABRICA` | `OnceLock<Value>` | built once, ever |
| `CACHE` | `Mutex<Option<((u64, u64), Value)>>` | (mtime, bytes) of the file |
| `EFECTIVA` | `Mutex<Option<((mtime, bytes), Arc<Value>)>>` | the effective configuration, shared by reference |

`FABRICAS_CONSTRUIDAS: AtomicUsize` (`:55-58`) counts how many times the
factory was built; the tests prove it is one.

Commit `c8331415` (2026-12-04) records the effect: "the factory is built
once and the effective configuration is cached (**41x faster** per knob
read)". Commit `82a0cd99` fixed "four reads [that] had a default that was not
the factory default".

### 6.2 The sections

25 sections, one function each (`rust-core/src/effective_config.rs:119-1900`):
`red`, `protocolos`, `modelos`, `forense`, `movil`, `sistema`, `datos`,
`backups`, `general`, `seguridad`, `instrumentacion_agy`, `auto_update`,
`energia`, `proveedores`, `cuota`, `agente`, `delegacion`, `auto_mejora`,
`cola`, `conversations`, `drive`, `re`, `tunel`, `ui`, `tuning`.

Commit `875456b6` (2026-12-04) is the refactor that created them: "one
function per section and a knobs gate that reads them (the base for
thousands of knobs)". The reason is in the code: a single giant `json!` with
thousands of keys would blow the compiler's recursion limit.

Commit `0a3d2d68` (2026-12-04): "125 knobs of the agent, the queue and the
delegation are wired (**214 documented, 214 read, 0 orphans**)".

## 7. The self-tuning loop

Two modules, with different jobs:

| Module | Job |
|---|---|
| `rust-core/src/agent_mejora.rs` | **learns**: reads the planner journal and the queue, groups by kind, finds the error that repeats, and writes a learning note on disk (markdown 0600 + NDJSON index + pointer to the latest) |
| `rust-core/src/agent_ajustes.rs` | **applies**: proposes, applies, records and reverts knob changes |

`agent_mejora.rs:1-22` states the contract: the note is a measured fact, not
an opinion — if there are no failures it says so, and if there is nothing to
learn it invents nothing.

`agent_ajustes.rs:1-25` states the loop:

1. **Read** the queue: which tasks failed and with which error.
2. **Classify** every error into a pattern (timeout, network, quota,
   permission, missing, other).
3. **Propose** a knob change **only** for the patterns a knob can really
   fix: a timeout is fixed with more time; a permission is **not** fixed with
   a knob, and the engine says so.
4. **Apply** at most `auto_mejora.max_cambios` changes, each validated, with
   a cooldown per knob, never on a key the user edited by hand and never on
   a vetoed key.
5. **Write down** every change (from, to, why, when) so it can be reverted,
   and **roll back** the last batch by itself when the failure rate gets
   worse.

The state file is `<state_dir>/<auto_mejora.directorio>/tuning.json`
(`agent_ajustes.rs:45-55`), written atomically with mode 0600
(`:67-70`).

The public API of the module:

| Function | Line | Job |
|---|---|---|
| `pattern_of(error)` | `:169` | the pattern of an error message |
| `knob_can_fix(pattern)` | `:211` | whether a knob can fix that pattern |
| `retry_is_useless(pattern)` | `:218` | whether retrying is pointless |
| `evidence()` | `:236` | the measured evidence per pattern |
| `step_up(current, max, pct)` / `step_down(current, floor, pct)` | `:302`, `:316` | the multiplicative step |
| `limits()` | `:157` | the limits, read from the knobs |

The tuning knobs are declared in the `tuning` section
(`rust-core/src/effective_config.rs:1243+` in HEAD):

| Knob | Default | Meaning |
|---|---|---|
| `auto_apply` | true | whether the agent applies its own adjustments |
| `min_failures` | 3 | minimum failures of a pattern to act |
| `step_pct` | 25 | the step of the multiplicative adjustments (percent) |
| `cooldown_min` | 30 | minimum minutes between two adjustments of the same knob |
| `veto_min` | 240 | the minutes a reverted knob is not touched again |
| `timeout_max_s` | 180 | the ceiling of the provider timeout |
| `retries_max` | 5 | the ceiling of the provider retries |
| `rollback_if_worse` | true | whether the engine rolls back a batch that made things worse |
| `worse_margin_pct` | 10 | how much worse the failure rate must get to roll back |
| `window_min` | 60 | the window of failures the engine looks at (minutes) |
| `min_samples` | 5 | minimum number of finished tasks to evaluate a batch |
| `history_max` | 100 | how many entries of the history are kept |

Commit `0f2752a9` (2026-12-04): "the improvement adjustments are applied by
the agent itself, **bounded and reversible**". Commit `cdb2f34f` added the
UI panel: "the self-tuning panel: what the agent would adjust, what it did,
revert and veto".

## 8. The uncommitted sweep

**In the tree, not committed.** The working tree of
`rust-core/src/effective_config.rs` differs from HEAD by **+654 / -52**
lines. What it does:

| Change | Detail |
|---|---|
| Fills empty sections | ~20 sections that were `json!({})` in HEAD now carry documented knobs with MEASURED notes (for example `seccion_red` gains 26 knobs: peer probe timeouts, mesh lease, daemon socket frame size, supervisor backoff and log rotation) |
| **Removes the two `seccion_knobs!` blocks** | the `proveedores` block (2 knobs: `timeout_s`, `reintentos`) and the `tuning` block (12 knobs) are deleted and replaced by plain `fn seccion_proveedores()` / `fn seccion_tuning()` |
| **Removes the `validar_cambios()` call** | the line `crate::knobs::validar_cambios(&cfg)?;` is deleted from the write path |

The consequence, read statically:

- `rust-core/src/knobs.rs` is **clean** (not modified) and still calls
  `crate::effective_config::proveedores::KNOBS` and
  `crate::effective_config::tuning::KNOBS` (`knobs.rs:220-227`).
- The tree's `effective_config.rs` no longer defines those two modules.
- Therefore, **as the tree stands, those two paths do not resolve**.

This is a static reading of two files; it was **not compiled** (cargo is
forbidden for this task, and it OOMs on this node — see
[`CI.md`](CI.md#6-sandbox-limits)). Whether the sweep is finished, or
whether the sub-agent that wrote it was interrupted mid-way, is
**NOT VERIFIED**.

The committed state (HEAD) is coherent on this point: the declarative form
is used for `proveedores` and `tuning`, and everything else is a plain
`json!` section.

## 9. What is missing

| Gap | Detail |
|---|---|
| **The declarative form is used for 2 of 25 sections** | 14 knobs of 25 sections are declared with `seccion_knobs!`; the other 23 sections are plain `json!` blocks with no type, range or author. The gate counts them as "documented" but they have no metadata. |
| **The sweep is not finished** | see section 8. Until it is resolved, the tree does not match HEAD and the registry is inconsistent. |
| **No test proves the two match** | the tests in `knobs.rs` assert the registry is not empty and that one knob carries its metadata; nothing asserts that every `seccion_knobs!` section is in the registry in both directions at run time. |
| **The candidate meter has two implementations** | the gate's `candidatos_con()` and the in-daemon generator (commit `53b90477`) may drift; no test compares them. |
| **No ceiling on the number of knobs** | only the *unread* count is ratcheted. A knob that is read once in dead code counts as read. |
| **The self-tuning history is not bounded on disk** | `history_max` bounds the entries, but the file is rewritten whole; the growth of `tuning.json` over months is **NOT VERIFIED**. |
| **The candidate meter never reaches the CI as a blocker** | it is explicitly "medidor, no bloquea". |
