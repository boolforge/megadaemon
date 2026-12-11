# Operating this repository


> **What this is:** How to work in this shared repository: the commit rule, the secrets, the push and how to read the CI verdict.
> **Who should read it:** an agent or a human who commits, pushes or coordinates in this shared tree.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The repository is shared by several sessions at once. This document is the
> set of rules that keep that from destroying work: how to commit, how to
> handle secrets, how to push and read the verdict, and the language rule.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) and the agent memory topics.

---

## Index of this file

1. [The repository is shared](#1-the-repository-is-shared)
2. [The three-part commit rule](#2-the-three-part-commit-rule)
3. [The lib.rs asymmetry](#3-the-librs-asymmetry)
4. [The patch-against-HEAD technique](#4-the-patch-against-head-technique)
5. [Never touch another session's files](#5-never-touch-another-sessions-files)
6. [Secrets](#6-secrets)
7. [Pushing and the CI verdict](#7-pushing-and-the-ci-verdict)
8. [The language rule](#8-the-language-rule)
9. [Coordination](#9-coordination)
10. [What is missing](#10-what-is-missing)
11. [Going private: what the owner has to do](#11-going-private-what-the-owner-has-to-do)
12. [The mirrors](#12-the-mirrors)

---

## 1. The repository is shared

The working tree at `/workspace/md-root` is edited by **several agents at
the same time** over a shared filesystem. The local `main` **is** the shared
repository: there is no need to `git pull` to see the other's work (memory
topic `megadaemon-fleet-collab`).

That single fact generates every rule below. The measured incidents that
produced them:

| Incident | Cost | Rule it produced |
|---|---|---|
| `git commit` without paths took another agent's staged files | three dossiers and a module went into the wrong commit | always commit with **exact paths** |
| a merge declared `pub mod peers` twice and left `store_manager` undeclared | the crate did not compile for anyone; four CI jobs red; **no ARM64 published for 10 hours** | module hygiene gate (`CI.md`) |
| `git reset --hard origin/main` before committing | a commit that had not been pushed **disappeared from the history** | commit **first**, then rebase |
| another agent's `git reset --hard` + `git clean -fd` on the shared worktree | the uncommitted work of another agent **disappeared entirely** (6 files, 45 KB) | commit early, commit often |
| a concurrent commit consumed another agent's commit (`d3238289`, `4c0bc6a1`) | two commits were eaten silently | the tree and the parent must come from the **same tip** |
| the index was stale | a foreign commit **deleted** three of my dossiers | measure the index, not just the tree |

### 1.1 The rules that work (all measured)

- **Never `git commit` bare.** The shared index holds other agents' staged
  files. Use `git commit -m "..." -- <exact paths>` (the `-m` **before** the
  `--`, otherwise git reads it as a pathspec), or
  `--pathspec-from-file=<list>` for long lists.
- **A new module ⇒ the `pub mod` and the file in the SAME commit**, or the
  crate does not compile for anybody.
- **No file walls.** Whoever touches a file announces it and commits it in
  the same turn; if someone else touched it first, integrate it, do not
  revert it.
- **A declared module with an untracked file is a bomb.** Before touching
  `lib.rs`, check that the `.rs` of every `pub mod` exists.
- **`git add -A` is forbidden.** The shared tree is dirty and moving.

### 1.2 Who pushes

The rule changed twice, and the current one is the owner's literal order
(2026-11-24, memory topic `megadaemon-fleet-collab`):

> "that you and all the agents and subagents commit **and** push to the main
> remote GitHub once and for all. Everything, everything, everything."

This **overrides** the earlier rule of `docs/PROTOCOLO_FOCKA.md` (the agents
did not push to `main`, only the root did). The CI is still the door: if
your commit breaks the build, you fix it or you declare it in
`tools/ci-known-red.txt`.

## 2. The three-part commit rule

Adopted by the whole fleet (rounds 6, 7 and 8) and recorded in the memory
topic as the "final rule" for the shared branch `integracion/nativa-v2`.

### 2.1 BEFORE: measure the index, not just the tree

```
git diff --cached --name-status HEAD | grep ^D
git diff --cached --stat HEAD
```

| What you see | What it means | What to do |
|---|---|---|
| a file staged as deleted, but the tree still has it | accidental deletion | `git restore --staged` or `git update-index --add` |
| a file staged as deleted, and it was another agent's intent | intentional | leave it, and build your temporary tree **from HEAD**, so its staged state never enters your commit |

### 2.2 DURING: one attempt, one tip

For each attempt:

1. **re-read the tip** (never reuse a stale value);
2. rebuild the temporary tree **from that tip** (`GIT_INDEX_FILE=<tmp>
   read-tree <tip>`);
3. check that your own lines are still in the `lib.rs` of the **tree**
   (abort if they are not);
4. use **that same tip** as the parent (`commit-tree -p <tip>`) and as the
   old value of the compare-and-swap (`update-ref <branch> <new> <tip>`).

> **Invariant: the tree and the parent must come from the SAME tip.** If the
> `read-tree` and the `-p HEAD` are resolved at different moments, the
> `commit-tree` swallows another agent's commit without any failure. That
> is exactly how `d3238289` and `4c0bc6a1` were eaten; they were repaired
> with `1ac3274a`.

A retry re-reads the tip and re-checks your declarations.

### 2.3 AFTER: refresh your own entries

```
git update-index --add   (or --cacheinfo with the blob of HEAD)
```

for your own paths. The shared index goes stale, and a stale index makes a
foreign commit **delete** your files (measured: three dossiers with the
section staged as deleted, 0 added and 14 deleted).

### 2.4 The two assertions that make a commit safe

1. every `pub mod` of the new tree has its `.rs` in the tree (0 declared
   without a file);
2. the diff against HEAD touches **only** your paths (0 carry).

## 3. The lib.rs asymmetry

- A module **declared** without its file **breaks the crate for everybody**.
- A `.rs` file without a declaration is **dead code**: it does not break
  the compilation.

If the tree's `lib.rs` declares files that are not in HEAD, there are only
two safe moves:

| Move | When | Who did it |
|---|---|---|
| commit those `.rs` files too | the files are unversioned and a `git clean` would lose them | round 8, in `1248b6f3` |
| leave those declarations out of your patch | you only own part of the file | `9db0aa41` |

**Never one without the other.**

The `lib.rs` patch always goes over `git show HEAD:rust-core/src/lib.rs`
**plus your lines**, never over the working tree.

Two more measured traps around `lib.rs`:

- a **duplicate** `pub mod` (E0428) breaks the crate for everybody — check
  `grep '^pub mod ' lib.rs | sort | uniq -d`;
- a `pub mod` can be in HEAD and **not** in the working tree, and the other
  way round: always check the **tree**, not only `git show HEAD:...` (the
  "10 second check").

## 4. The patch-against-HEAD technique

For a **hub file** — `lib.rs`, `mcp_ext.rs`, `cockpit_server.rs`,
`movil.rs`, `pc.rs` — edited by several agents:

1. `git show HEAD:<file> > <tmp>` gives you the committed version.
2. Apply **your** delta to that copy, not to the working tree.
3. Stage it with a **temporary index** so the shared index is never touched:
   ```
   GIT_INDEX_FILE=tmp git read-tree HEAD
   git update-index --add --cacheinfo 100644,<blob>,<path>
   TREE=$(git write-tree)
   COMMIT=$(git commit-tree $TREE -p HEAD -m "msg")
   git update-ref refs/heads/<branch> $COMMIT <old-tip>
   ```
4. For `lib.rs`, stage **only your line**:
   `git show HEAD:rust-core/src/lib.rs` → patch with one line →
   `git apply --cached <patch>`.
5. `git checkout <other-branch> -- <exact-path>` is the clean way to apply
   another front's delta.

The memory topic warns about the failure mode: if the root commits the
index without re-`git add`-ing, **ten `pub mod` declarations disappear** and
the other fronts' files stay on disk unreferenced — a silent death with no
compilation error.

## 5. Never touch another session's files

**Never** run `git reset --hard`, `git checkout -- <path>` or
`git stash` on a path that is not yours, in a shared worktree. The
measured cost of a foreign `git reset --hard` + `git clean -fd` was the
complete loss of another agent's uncommitted work.

If you need your own history, use a **worktree**:

```
git worktree add --detach <dir> origin/main
CARGO_TARGET_DIR=<own dir>
```

and keep the worktree inside the workspace, not in `/run`.

Also, from the memory topic:

- check `git log --format="%h | %an | %s" -3` before committing: if the
  author is not you, somebody else signed in that worktree; commit with
  `git -c user.name=... -c user.email=... commit` (per-command config, never
  the shared worktree's config);
- `git diff --cached --name-only` before committing: another agent's
  `git add` may have left their files in **your** index;
- if `git status` says "You have unmerged paths", **do not commit**: a
  partial commit is refused during a merge — use `commit-tree` or a new
  worktree;
- if `.git/index.lock` exists, **another agent is committing**: wait, do
  not delete the lock.

## 6. Secrets

The repository is **public**. The rules, all from the memory topics:

| Rule | Detail |
|---|---|
| **Never in the repository** | no key, token, cookie or password in any tracked file |
| **Never in argv** | a secret passed on the command line stays in `/proc/*/cmdline`; read it from a file instead (`deploy/99-megadaemon.sh:12-14`) |
| **Never in the logs** | `tools/ci-suite.sh` runs with a clean environment for the same reason: an exported key on the runner makes the authentication tests fail **for the environment**, not for the code |
| **0600** | the secret files are mode 0600 and are written atomically (`rust-core/src/util_fs.rs::write_atomic` with the mode as argument) |
| **Only the path and the kind** | the catalog, the board and the journal expose `auth_kind` plus the **path** of the secret file — never the credential, not even its prefix, not even its hash |
| **Only sha16 in reports** | when a report has to identify a key, it uses the **first 16 characters of its SHA-256** (`rust-core/src/credenciales.rs`, `secretos_sha_chars`) |
| **The session token rotates** | the session token rotates on every daemon restart, so no client hardcodes it; it is exchanged for the API key (`POST /api/session/exchange`, key **in the body**) on the device itself |
| **`POST /mcp` needs the header** | `X-Seere-Auth-Token`, always, even for `tools/list`; and the daemon validates the API key even when a valid session token is presented |

The secrets live outside the repository, for example under
`/workspace/md-secrets/` and `/workspace/.secrets/` (the canonical API key
file is `/workspace/.secrets/s21_api.key`). The environment's
`MEGADAEMON_API_KEY` **may be stale** (rotated): compare its sha16 with the
canonical file's and use the file. With the old key the exchange returns 403
and the phone looks broken when it is not.

The token of the Drive credential, the `csrf_token` visible in the process
list and the phone's `master_api.key` must never enter the repository
(memory topic `md-mcp-phone-measurement`).

## 7. Pushing and the CI verdict

### 7.1 Push protection (GH013)

GitHub's push protection **blocks the push**, not the code. The triggers
measured in this repository:

| Secret | Where it was |
|---|---|
| four real Google `AIzaSy...` keys | `docs/corpus/sessions/*.md` (documented as pending rotation in `docs/ROTACION-CREDENCIALES.md` H-2/H-3) |
| a complete Highnote `mdaemon_sk_live_...` key | `docs/CONNECT_PRIMARY_SAMSUNG.md` (commit `93e0503`); in `main` it appears only elided |
| a well-formed test `ghp_...` token | a transcript |

Two consequences:

- `git push --all` can be **rejected in full** if any branch in the push
  carries a secret in its history — it blocks the whole push, not just that
  branch;
- the only thing that really de-exposes a leaked key is **rotating it**:
  redacting the file does not touch the history.

The repair, measured: `git filter-repo --force --replace-text <file>
--refs <range>` over the affected range only (about 15 s), then rotate the
credential on the device and re-synchronize it
(`tools/sincronizar-key.sh`, run **on the phone**). The note in the memory
topic is explicit: do **not** "unblock" through the URL — that would publish
real keys in a public repository.

Before pushing `main`, check that the offending commit is not an ancestor:
`git merge-base --is-ancestor <commit-with-secret> HEAD` — if it is, GitHub
will reject the push of `main`.

### 7.2 Reading the verdict

Push, then read the jobs (see [`CI.md`](CI.md#71-reading-the-ci-verdict) for
the full table). Two rules of interpretation:

- the gates publish their numbers in the job summary, so the trend is
  visible without opening the logs;
- a green `quality` job with clippy warnings is **expected**: clippy and
  `cargo fmt` do not block.

## 8. The language rule

The repository's criterion is written in code: `crates/gates/src/lang.rs`
defines `IDIOMA_PROYECTO = "en"`. The rule:

| Item | Language |
|---|---|
| New identifiers | American English |
| New comments and doc comments | American English |
| New user-visible text (API messages, UI strings, error reasons) | American English |
| **Existing** comments | **never translate them** — they are the record of what was measured when |
| **The content of conversations** | **never translate it** — a WhatsApp message, a chat transcript or a dossier quotation is quoted as it is |
| Dossiers and legacy documents | they are in Spanish; they stay in Spanish |

The gates that enforce it:

| Gate | What it blocks |
|---|---|
| `md-gates lang --catalogo` | CJK characters, mojibake, the i18n catalogs, the keys the code uses |
| `md-gates ui-textos` | the texts the user reads must be English (it also blocks the `motivo`/`hint`/`detail`/`reason`/`nota`/`summary` keys of the API) |
| the `idioma` ratchet (`tools/idioma-techo.txt`) | the count of Spanish comments may only go **down**: `idioma|20507`, `britanico|8` at the time of writing |

The ratchet is a ratchet, not a gate of "zero": the repository is mid
migration, and the file records each adjustment with the measured value it
was set to. Two measured lessons are recorded there:

- the comment extractor of the gate had an **undercount** (it counted 102
  comment lines in `cockpit_server.rs` where the file has 816), so the
  ceiling was set from a wrong number and the migration looked finished when
  it was not;
- the ceiling is set from the **real measured value** of the published tree,
  so that the CI does not fall because of somebody else's work, and from
  there it only goes down.

The commits of 2026-12-04 show the migration in progress:
`27079a32` ("3,045 comment lines to American English, 8 files"),
`e937d5dc` ("68 Britishisms to American English"), `f1773f6f` ("138
Britishisms"), `cb8fa7f7` ("three Spanish comment lines of the knobs batch").

## 9. Coordination

The bus is `docs/COORDINATION.md`: **one line** at the end, per turn, with
the file and the lines announced. Rows belonging to other agents are never
edited.

Announcing in `COORDINATION.md` does **not** replace the commit: the
announcement tells the other agent not to touch your paths; the **commit**
is what survives a `git clean`.

The session directory used to hold this work has a specific cleanup
hazard: `/workspace/scratch-*` directories have been deleted while an agent
was editing in them (the memory topic `megadaemon-fleet-collab` records
losing 500 lines that way). Edit directly inside the worktree, and keep a
backup **inside** the worktree (`cp file file.bak`), deleting it before
committing.

## 10. What is missing

| Gap | Detail |
|---|---|
| **No automated check that the index is fresh** | the three-part rule is a human procedure; the CI cannot see a stale index. |
| **The three-part rule is not scripted** | the temporary-index recipe appears in the memory, not in `tools/`. `tools/git-commit-retry.sh` and `tools/stage-hunks.py` exist but do not implement it. |
| **The push-protection incident is not prevented** | a secret in a new commit still blocks the push; there is no pre-push hook scanning for the patterns. |
| **`docs/ROTACION-CREDENCIALES.md` still lists the Google keys as pending** | the memory topic records that as "ROTATE NOW, still PENDING". Whether they have been rotated since is **NOT VERIFIED**. |
| **Two rules contradict each other in the documents** | `docs/PROTOCOLO_FOCKA.md` says the agents do not push to `main`; the owner's order of 2026-11-24 says they all do. `OPERATIVA.md` states the current one; `PROTOCOLO_FOCKA.md` was **not** modified (this task writes only new files). |
| **The secret file locations are not in one place** | they are spread over `/workspace/md-secrets/`, `/workspace/.secrets/` and the device. |

## 11. Going private: what the owner has to do

MEASURED (2026-12-04, the private-repository lane).  **None of this can be
done from an agent**: the accounts, the repositories and the tokens belong to
the owner.  This is the exact list, in the order it has to be done.

| # | What | Where | Why |
|---|---|---|---|
| 1 | Create the mirror repositories (empty is fine) | GitLab, Codeberg, Gitea | a public copy of the code and of the releases |
| 2 | Create a token of each mirror with the permission to push | the three forges | the push of the mirror |
| 3 | Save the tokens as secrets of the repository | Settings -> Secrets -> Actions: `MIRROR_GITLAB_TOKEN`, `MIRROR_CODEBERG_TOKEN`, `MIRROR_GITEA_TOKEN` | the token never goes in the code nor in a log |
| 4 | Save the URLs as variables | Settings -> Secrets and variables -> Actions -> Variables: `MIRROR_GITLAB_URL`, `MIRROR_CODEBERG_URL`, `MIRROR_GITEA_URL` | the URL has **no** credential in it |
| 5 | Set the budget variables | the same page (Variables): `MEGADAEMON_CANCELAR_PUSHES=true`, `MEGADAEMON_BUILDER=["self-hosted","linux","x64"]`, `MEGADAEMON_ARTEFACTOS_DIAS=1` | the free plan has 2,000 minutes a month and the current rhythm needs 87,243 (see `CI.md`, section 9) |
| 6 | Plant the GitHub token in the vault of the phone | the cockpit (the panel of credentials, `POST /api/credenciales`) or by hand: `printf %s ghp_... > /data/local/tmp/megadaemon/state/.gh_token` and `chmod 600` it | the phone downloads the manifest and the assets **without** a token today: with a private repository it would never update itself |
| 7 | Register a self-hosted runner (optional but the one that saves the minutes) | the machine of the owner, with the label `self-hosted,linux,x64` | the 3 heavy jobs are 40.51 of the 54.53 minutes a run |
| 8 | Delete the old artifacts | the API: `gh api repos/boolforge/megadaemon/actions/artifacts?per_page=100` and delete them one by one | there are 9.17 GiB and the free plan gives 500 MB |
| 9 | Run the budget gate by hand | Actions -> `presupuesto` -> Run workflow | it measures the real cost and says if the plan survives |
| 10 | **Change the visibility** (the LAST step) | Settings -> General -> Danger zone -> Change repository visibility -> Private | until this moment the public URL keeps working: the order protects the phone |

### 11.1 The two things that break and how they are covered

| What breaks | How it is covered |
|---|---|
| the phone downloads `latest.json` and the assets from the public URL | `self_update.rs` reads the token of the vault and downloads through the API (`Authorization`); with no token it falls back to the public URL |
| the installer downloads the bundle from the release | `deploy/megadaemon-oneliner.sh` and `tools/megadaemon-movil.sh` send the `Authorization` header (the token in a 0600 file, never in the argv) |
| the CI publishes the release | the job `release` publishes through the API when the repository is private |
| the boot of the installer (it is downloaded with a `curl` of the user) | the self-contained installer (`megadaemon-movil-autocontenido.sh`) can be fetched with the token: `curl -fsSL -H "Authorization: Bearer <token>" https://github.com/boolforge/megadaemon/releases/latest/download/megadaemon-movil-autocontenido.sh -o md.sh` |

### 11.2 The token of the repository in the CI

The job `release` publishes with `GITHUB_TOKEN` (the one of the workflow):
it is enough to write in the repository, but **it cannot read a private
repository from another machine**.  If the owner wants the CI to push to a
private mirror, the token of the mirror is a separate secret (step 3).

## 12. The mirrors

The mirrors are the constant public copies of the repository.  They are
pushed by `.github/workflows/mirror.yml` and checked by
`md-mirror` (the binary of `crates/herramientas`).

| When | What |
|---|---|
| every push to `main`, every tag `v*`, every published release | `main` and every tag are pushed to the mirrors |
| every day at 05:23 | the check: which mirror is **behind** (and by how many commits) or **diverged** |

The check **fails** the job when a mirror is behind: a mirror that is behind
is worse than no mirror, because whoever downloads from it gets an old
binary believing it is the new one.

To run the check by hand (on a machine with the repository):

```sh
MD_MIRROR_GITLAB_URL=https://gitlab.com/<owner>/<repo>.git MD_MIRROR_NAMES=gitlab   crates/herramientas/target/release/md-mirror --check
```

The rules of the mirrors:

* the push is **never** `--force`: the hard rule of the repository (never
  rewrite `main`) applies to the mirrors too; if a mirror diverges, the
  push fails and the check says so;
* the token of a mirror is a **secret**: it goes to a 0600 file and it is
  read by an askpass script, so it is never in the argv of a process nor in
  a log;
* a mirror without a token is skipped: a public mirror does not need one.
