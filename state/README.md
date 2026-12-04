# `state/`: what is in here, who writes it and what has to be true

MEASURED 2026-12-01 (`integracion/nativa-v2` @ `bc08583`).  The inventory is
not a guess: `md-gates estado state` walks the tree and prints it.

## 0) The one thing to know

**`state/` in the repository is the RUNTIME OUTPUT of the daemon, committed
to git.**  It is NOT the state dir of the daemon.

The real state dir is, in this order of precedence:

1. `$MEGADAEMON_STATE_DIR` (the CI and the tests set it to a temporary
   directory);
2. `/data/user/0/com.agy/files/megadaemon/state` (the phone);
3. `.local/share/megadaemon/state` (any other host).

The one place that decides is `rust-core/src/state_dir.rs` (a single source
of truth: the daemon, the provider vault, the Drive client and the backup
engine all go through it).

Why the copies in the repo are output and not source: MEASURED, the daemon
writes them itself on every boot — `rust-core/src/seere_v11.rs` does
`fs::write("{STATE_DIR}/seere.gbnf", build_act_grammar())` (and the same
with `seere_bin.gbnf`, `seere_final.gbnf`, `seere_prompt_en.txt` and
`seere_prompt_es.txt`).  The grammar and the prompt live in the Rust source;
the copies here are what a local run left behind.

## 1) The map of the tree (23 files)

| file | bytes | class | who writes it | in git? |
|---|---|---|---|---|
| `board.sqlite` | 73.728 | runtime | the daemon (the task board) | yes |
| `mesh_journal.ndjson` | 86.824 | runtime | the bus (one line per event) | yes |
| `sync/re_cloud-sandbox.ndjson` | 91.070 | corpus | the swarm (the published RE findings) | yes |
| `sync/re_inventory-agent.ndjson` | 1 | corpus | the swarm | yes |
| `mesh_board.json` | 29.936 | runtime | the swarm (the board of the swarm) | yes (versioned: `megadaemon.mesh.board/v1`) |
| `devlog.json` | 5.297 | runtime | the daemon (its own log) | yes |
| `delegated_tasks.json` | 3.145 | runtime | the swarm (the tasks it delegates) | yes |
| `drive_handoff.json` | 2.430 | runtime | the Drive client | yes |
| `drive_handoff_2026-11-24.json` | 1.186 | runtime | an old handoff (it should go) | yes |
| `roadmap.json` | 4.769 | runtime | the swarm (the roadmap) | yes |
| `instance.json` | 1.361 | runtime | the instance (where the credentials live) | yes |
| `agents/agent-general.json` | 1.393 | registry | `tools/registrar-agente-general.py` | yes |
| `agents/antigravity-general.json` | 932 | registry | the same | yes |
| `agents/cloud-sandbox.json` | 1.141 | registry | the same | yes |
| `agents/inventory-agent.json` | 1.343 | registry | the same | yes |
| `agents/phone-inventory.json` | 1.473 | registry | the same | yes |
| `seere.gbnf` | 763 | runtime | `seere_v11.rs` on every boot | yes |
| `seere_bin.gbnf` | 60 | runtime | the same | yes |
| `seere_final.gbnf` | 42 | runtime | the same | yes |
| `seere_prompt_en.txt` | 556 | runtime | the same | yes |
| `seere_prompt_es.txt` | 578 | runtime | the same | yes |
| `channel.json` | 535 | runtime | the control channel | yes |
| `backup_target.json` | 616 | runtime | the backup engine | yes |

## 2) The rules (what has to be true)

1. **A credential NEVER enters this tree.**  `instance.json` may say WHERE
   the credential is (`api_key_file`: a path) — that is fine; a file with the
   credential ITSELF is not, and it would be in the history forever.
   `md-gates estado` fails the build if it finds one.
2. **Every JSON says what version it is.**  The pattern already exists:
   `mesh_board.json` carries `"schema": "megadaemon.mesh.board/v1"`.  A
   format that changes without a version is a break, not a migration: the
   reader has to know what it is reading.  The gate warns about the JSON
   that does not declare a version yet (today: 12 of them).
3. **The output of the daemon is not source.**  The files the daemon writes
   on every boot (the grammars, the prompts, the journal, the board) are
   covered by `.gitignore`, so a local run does not leave a diff.
4. **The corpus (`sync/`) stays tracked**: it is the published RE material
   and the swarm reads it (`antigravity_intel.rs`).
5. **The registries (`agents/`) stay tracked**: they are how the agents of
   the swarm find each other; they are small and they are the coordination
   surface (`docs/COORDINATION.md` is the human one).

## 3) The migration (when the format changes)

```
v1 (today)  ->  v2 (new field)  ->  v3 (field removed)
```

The rule is the one the repo already uses for the rest of the state: the
reader accepts the versions it knows and ignores the ones it does not, and
the writer moves to the newest.  Concretely:

* the version travels in a top-level field (`"schema"` or `"version"`);
* the reader does NOT crash on an unknown version: it says "I do not know
  this format" and keeps the previous value (the daemon must not die for a
  file it did not write);
* the writer is the only one that upgrades, and it upgrades once.

## 4) The commands

```bash
# the inventory of the tree (what is there, what class, what version)
cargo run --release --manifest-path crates/gates/Cargo.toml -- estado state

# the same for the reference material
cargo run --release --manifest-path crates/gates/Cargo.toml -- estado reference

# the rules (a credential is a grave; the rest are warnings)
cargo run --release --manifest-path crates/gates/Cargo.toml -- estado state
```

## 5) What is NOT here (and must not be added)

* credentials, tokens, private keys (rule 1);
* build artifacts (`target/`);
* a copy of the corpus (the corpus is in `daad/` and in `state/sync/`);
* a log that grows without a rotation (`devlog.json` is rotated by the
  daemon; the journal too).
