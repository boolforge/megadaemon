# The reverse-engineering material


> **What this is:** The reverse-engineering material: the sources catalogued, the campaign, the dossier format and the licensing rule.
> **Who should read it:** an engineer who turns a binary into navigable code, or who ports a contract.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The sources catalogued, the campaign, and the licensing rule (document yes,
> copy no).
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) and the agent memory topics.

---

## Index of this file

1. [What the campaign is](#1-what-the-campaign-is)
2. [The corpus](#2-the-corpus)
3. [The dossier format](#3-the-dossier-format)
4. [The licensing rule](#4-the-licensing-rule)
5. [The port directive](#5-the-port-directive)
6. [The applied ports](#6-the-applied-ports)
7. [The IP gate](#7-the-ip-gate)
8. [The Go regeneration](#8-the-go-regeneration)
9. [What is missing](#9-what-is-missing)

---

## 1. What the campaign is

A work campaign of **8 rounds** to analyze third-party repositories and
bring their best ideas into MegaDaemon. Its scope changed twice, and the
change is recorded in the artifacts themselves:

| Phase | Directive | Result |
|---|---|---|
| Rounds 1–2 | read, measure and **document** | the dossiers |
| Round 7 onward (2026-12-04) | "the dossiers are **port cards**, not essays": each one ends with the concrete ports | the `Puerto directo` blocks |
| 2026-12-04, later | "I do not want the dossiers to be merely informative: they must **take the relevant pieces of the code and transplant them** into MegaDaemon" | the code in `rust-core/src/` |

The memory topic `megadaemon-campana-re-dossiers` records the whole
history, including the per-round counts (42 repositories per round in rounds
5, 6 and 7) and the top ideas of each.

## 2. The corpus

| Item | Value | Evidence |
|---|---|---|
| Dossiers | **335** files | `ls artifacts/re/campaign/dossiers/` |
| Naming | `<owner>__<repo>.md` — the owner/repo slash becomes **two** underscores | memory topic |
| Metadata cache | `artifacts/re/campaign/_cache/<owner>__<repo>/` with `meta.json`, `tree.json`, `README.md` | memory topic |
| Flat metadata form | `_meta/<owner>_<repo>.{json,tree.json,README.md}` — **one** underscore | memory topic |
| Manifests | `REUSE-MANIFEST-TANDA{2,3,5,6,7,8}.md` | `ls artifacts/re/campaign/` |
| Tarballs | `tanda{1,2,3,5,6,8}-dossiers.tar.gz` and `tanda4-dossiers.zip` | `ls artifacts/re/campaign/` |
| Canonical destination list | `campaign/RUST-CORE-MODULOS.md` | commit `6df0c4ec`: regenerated from the real tree (326 modules of `rust-core/src`, 81 of its submodules and the 50 `.rs` of the 5 workspace crates) |
| The registry of applied ports | `campaign/PUERTOS-APLICADOS.md` | `ls` |
| The global port list | `campaign/PUERTOS-GLOBAL.md` | `ls` |
| The license decisions | `campaign/PERMISOS-COPY-PASTA.md` | `ls` |
| The IP gate limits | `campaign/GATE-PI-LIMITES.md` | `ls` |
| The synthesis | `campaign/SYNTHESIS.md`, `campaign/ideas.json` | `ls` |

### 2.1 How the data was obtained

From the memory topic: the GitHub API with the environment's
`GITHUB_TOKEN` — `/repos/<owner>/<repo>` for the metadata,
`raw.githubusercontent.com/<owner>/<repo>/HEAD/README.md` for the README,
`/git/trees/HEAD?recursive=1` for the tree, and the raw file for the key
sources. When something could not be read, the dossier says
`NOT REACHED` with the reason. Nothing is invented.

The tree of the API carries the **size of each blob**, which is what makes
the "where is it" citations verifiable instead of invented: the biggest
files are downloaded and the real function and type names are extracted with
a regex.

## 3. The dossier format

The mandatory section template (exact titles, so the index can be generated
automatically), from the memory topic:

```
# <owner>/<repo>
## Que es
## Stack
## Arquitectura
## Las tres mejores ideas
## Qué podría tomar MegaDaemon
## Riesgos
```

The canonical title **carries the accents** (`Qué podría tomar MegaDaemon`);
167 dossiers used the variant without accents and broke the automatic index
(memory topic).

A real header (`artifacts/re/campaign/dossiers/177911-juling__Juling-Router.md`):

```
# 177911-juling/Juling-Router

- URL: https://github.com/177911-juling/Juling-Router
- License: Apache-2.0 | Language: Rust (Tauri) + TypeScript/React | Stars: 0 | Last push: 2026-12-03
- Size: 1571 files (árbol HEAD; 506 en src/, 459 en src-tauri/, 210 en docs/)
```

## 4. The licensing rule

**Document yes, copy no.** The rule and its limits are written in
`artifacts/re/campaign/GATE-PI-LIMITES.md` (2026-12-04).

### 4.1 What the gate protects

That the text of a third party (source code) never ends up inside the
campaign's `.md` files, nor inside the daemon's repository, nor pasted into
a message or a transcript. The reason is concrete: the MegaDaemon repository
is public and redistributed; pasting foreign code changes the license of the
whole set and cannot be undone with a commit.

### 4.2 What it does **not** protect

Reading the upstream (the prior phase of everything), measuring it (lines,
file counts, dependencies, benchmarks, tree structure, the license header),
describing the algorithm in one's own words, citing file paths, function,
type and constant names, writing one's own Rust implementation, and porting
files when the license allows it, with the attribution in the daemon's
license notice (`docs/ACP_VENDOR_LICENSE.md`).

### 4.3 The one-line test

> If the text could be pasted verbatim into the `.md` and executed, it is
> code and it does not go in. If you have to understand it to read it, it is
> documentation and it goes in.

### 4.4 The per-level boundary (`GATE-PI-LIMITES.md`)

| Level | Allowed | Forbidden |
|---|---|---|
| Campaign document (`dossiers/`, manifests, reports) | path + symbol + the idea explained + metrics + minimal identifying fragments (a constant name, a license header) | any code block, a complete function, a transcription, a whole pasted README |
| Daemon code (`rust-core/src/`, `crates/`) | your own code; porting with a permissive license plus attribution; reimplementing the idea of a repository without a license | pasting third-party code without a clear license; linking strong copyleft without saying so in the daemon's license |
| Report to the owner and messages between sessions | the same as level 1, plus measured numbers | transcriptions of code, screenshots of code, diffs with foreign code |

### 4.5 The licenses of the corpus

`artifacts/re/campaign/PERMISOS-COPY-PASTA.md` resolves the **63** licenses
that the GitHub API returned as unknown / NOASSERTION / null. The document
states: "Total revisados: 63 de los 63 dudosos".

| Verdict | Count | Section |
|---|---|---|
| **No project license** (only vendored third-party licenses, or none) | **47** | `SIN LICENCIA DEL PROYECTO` |
| MIT | 3 | `MIT` |
| BSL-1.1 (source-available, no commercial use before the change) | 2 | `BSL-1.1` |
| FSL-1.1 (source-available, ALv2 after 2 years) | 2 | `FSL-1.1` |
| PolyForm (not OSI) | 2 | `PolyForm` |
| AGPL-3.0 | 1 | `AGPL-3.0` |
| GPL-3.0 | 1 | `GPL-3.0` |
| MIT + Commons Clause (may not sell the software) | 1 | `MIT + Commons Clause` |
| custom (read the file) | 1 | `custom` |
| custom (forbids copying) | 1 | `custom` |
| custom (free use, not commercializable) | 1 | `custom` |
| custom DanswerAI (MIT with exceptions) | 1 | `custom DanswerAI` |

Total: 63.

The memory topic `megadaemon-campana-re-dossiers` states the same
resolution with a different split: "11 permissive (8 MIT + 3 Apache-2.0), 4
strong copyleft (1 AGPL, 1 GPL), 6 source-available / not OSI (2 PolyForm, 2
FSL-1.1, 2 BSL-1.1), 5 custom (2 forbid copying), and **37 with no LICENSE
file**". The count of the no-license group differs between the memory (37)
and the document (47): **the document in the repository is the one that was
verified file by file**, and it is what this set cites.

Three traps the document records, each of which produced real false
positives:

1. **A vendored license is not the project's license.** Only the root
   LICENSE counts. Ten real false positives are listed (for example
   `better-dot-net` with `vendor/oauth-as/LICENSE-APACHE`,
   `chatgpt-cli` with `third_party/impit/LICENSE.md`,
   `ai-exit-guard` with `packaging/antigravity/`).
2. **Classify by the header** (the first 400 characters), never by the whole
   body: GPL-3.0 mentions GNU AFFERO in its paragraph 13, so a naive grep
   labels it AGPL.
3. **A license only declared in the README** is declared but unverified; it
   is annotated as such.

## 5. The port directive

Since 2026-12-04 each dossier ends with a **`Puerto directo`** block, one
line per top idea, in this exact shape:

```
- **Puerto directo:** `ruta/upstream/fichero.rs` (`simbolo`) -> `rust-core/src/modulo.rs`.
```

Rules:

- the destination must be a **real** module of `rust-core/src/` (the
  canonical list is `campaign/RUST-CORE-MODULOS.md`);
- for a repository with **no** LICENSE file there is no permission to copy,
  so the port is a **reimplementation** (200–400 lines per idea) and the line
  reads `... (reimplementar)` **after** the destination;
- the suffix goes **after** the destination, because the automatic extractor
  only accepts the exact label `**Puerto directo:**`;
- symbols with internal parentheses break the tuple extraction: write them
  with brackets;
- the destination and the symbol must **exist**: the port lines are
  verified against the downloaded upstream file.

The gate of intellectual property still applies **to the documents**: in the
`.md` only paths, symbols and the idea; **zero code fences**. The copy goes
from the upstream into `rust-core`, never into the document.

## 6. The applied ports

`artifacts/re/campaign/PUERTOS-APLICADOS.md` is the registry: "a port
enters here when (1) the code is in `rust-core/src/` (or `crates/`), (2) it
has its test, and (3) there is a commit with its SHA".

| Fact | Value |
|---|---|
| Data rows in the registry | **76** (rows starting with a date) |
| Table header | `Fecha | Repo upstream | Fichero upstream (simbolo) | Modulo destino | Commit | Test | Mecanica` |
| Every agent adds its own row | "the state of the repository is what rules: if a commit is reverted or redone, the row is updated" |

Sample rows (from the file):

| Date | Upstream | Destination | Commit | Mechanism |
|---|---|---|---|---|
| 2026-12-04 | `sahme209/distill` (`src/permissions.rs`) | `rust-core/src/veredicto_permisos.rs` (new) | `6ed8c0b` | copy + attribution (MIT) |
| 2026-12-04 | `Moodsterapp/orbit` | `rust-core/src/clase_consecuencia.rs` (new) | `6ed8c0b` | copy + attribution (MIT) |
| 2026-12-04 | `blueokanna/Crabforge` | `rust-core/src/route_groups.rs` (new) | `c6bc2cc9` | **reimplementation of the idea** (PolyForm Perimeter 1.0.0, not OSI) |
| 2026-12-04 | `XRSec/Aura` | `rust-core/src/shell_policy.rs` and `path_jail.rs` (new) | `b4452e4`, `a93d899` | **reimplementation** (no LICENSE at the root) |
| 2026-12-04 | `Caffrey-Li/ankou-app` | `rust-core/src/otorgamiento.rs` (new) | `08b25b9` | copy + attribution (Apache-2.0) |

The procedure for a port, from the memory topic:

1. download the upstream file cited in the `Puerto directo` block;
2. verify that the symbol exists in it;
3. if the destination is a **shared** module (`tool_policy.rs`,
   `delegate.rs`, `quota_guard.rs`, `gates.rs`, `api_key.rs`…), do **not**
   edit it in place: put the piece in a **new own module** and wire the
   `pub mod` in `lib.rs` **in the same commit**;
4. adapt to the conventions of the daemon (no panics, API in
   `serde_json::Value`, identifiers and doc comments in English — the
   repository's criterion is `crates/gates/src/lang.rs` `IDIOMA_PROYECTO =
   "en"`);
5. a test that **fails before and passes after** — proven by mutating a copy
   and watching the test fall.

## 7. The IP gate

`crates/gates/src/propietario.rs` implements the gate in the repository: it
distinguishes the **open-source code that may be reused** from the code that
must only be documented. Its `md-gates propietario` command runs in the
`test banks` step of the `sintaxis` job
(`.github/workflows/build.yml:81-96`).

Two related decisions in the git log:

- commit `57ef12fb`: "the **open source** code can be reused if it can be
  (the gate distinguishes it)";
- commit `83682f71`: "the **parked** ports are not versioned (third-party
  code)" — the ports that were parked (translated but not wired) live
  outside `rust-core/src/` so that they are not compiled by anybody
  (commits `9778e58d`, `998b93b8`).

## 8. The Go regeneration

A separate, larger piece of reverse engineering: turning the Antigravity
language server binary into navigable Go. The contract and the measured
corpus are in the memory topic `regeneracion-go-antigravity`.

| Magnitude | Measured value |
|---|---|
| Functions (export table) | **161,682** |
| Packages | **1,345** |
| `.c` pseudocode files / `.go` stubs | **5,383 / 5,383** |
| Go stubs emitted | **161,682** |
| Identifier collisions (resolved with a suffix) | **3,706** |
| Functions **with** pseudocode | **59,980** |
| Functions **without** pseudocode | **101,702** |
| Bytes of pseudocode / of the tree | 288,698,135 / **651,787,177** |
| Headers that do not match the deduced path | **9** of 4,372 |
| Coverage of the non-generated functions | 59,980 of 61,896 = **96.90 %** |
| Full run | **472.1 s** (1,527.7 s with the NAS saturated) |

The decisive engineering insight, measured: index the pseudocode **by path**,
not by header. A long-lived process that opens 11,000 small files to read
4 KiB of header runs at ~0.8 files/s ⇒ ~3.7 hours; a `scandir` over the
same tree takes **72 s**, and the header is verified for free when the file
is opened to extract the pseudocode.

The artifact was published to a **private** Drive folder (id
`15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0`): the summary, the list of
non-decompiled functions, and a 44 MB tarball with 16,337 entries. The
folder is private, so a public API key returns **0 files** — that is not
the same as "they are not there"; it has to be listed with the authorized
credential (memory topic).

## 9. What is missing

| Gap | Detail |
|---|---|
| **The Go module was never compiled** | there is no Go toolchain in the sandbox and compiling was forbidden; the syntax was validated with a parser of its own. The root should run `go vet ./...` and `go build ./...`. |
| **1,916 functions have no pseudocode** | the Ghidra workers died before finishing them; relaunching the workers and re-running (8 min) would cover them. |
| **The block↔function fidelity is verified by sample, not 100 %** | the sample was 60/60. |
| **The campaign scripts are untracked** | 278 of the 399 dirty entries are untracked files under `artifacts/re/campaign/` (the `_*.py` helpers). The **dossiers** and the manifests are versioned; the working scripts are not, and a `git clean` would delete them (commit `1ac3274a` re-included one of them). |
| **The corpus control is a moving target** | `_trap_corpus_v2.json` and the `_ports*.json` files are shared and edited by several agents at once (the memory topic warns explicitly: do not overwrite `campaign/_ports.json`, use your own name). |
| **The attribution notice is not complete for every port** | the ports marked "reimplementation" need no attribution; the "copy + attribution" ones are listed in `docs/ACP_VENDOR_LICENSE.md`. Whether every copied file is listed there is **NOT VERIFIED**. |
| **The dossier language is not English** | the dossiers are written in Spanish; this set quotes them as they are. |
