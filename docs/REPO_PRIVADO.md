
# The private repository and the constant mirrors - REPORT


> **What this is:** The private repository and the constant mirrors: the measured minutes per job, the cost, the private-ready updater and the owner.
> **Who should read it:** whoever works on the Exynos 2100, the NPU, the kernel or the backup formats.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

Lane: **PRIVATE REPOSITORY + MIRRORS**.  Date: 2026-12-04.
Repository: `boolforge/megadaemon` (public, account `boolforge`, free plan).
Nothing was pushed, nothing was committed in `/workspace/md-root` and the
visibility was NOT changed.

---

## 1. What was measured (and how)

Everything below comes from the **GitHub REST API** with the token of the
environment (`GITHUB_TOKEN`; it was never printed) and from the repository
at `4dd0038d`.

| Measurement | How | Sample |
|---|---|---|
| The billable minutes of every job | `GET /repos/boolforge/megadaemon/actions/runs/{id}/jobs` (the runtime of a job **rounded UP to the next whole minute**, which is what GitHub charges) | 38 last completed runs of `megadaemon-build`, 29 of them with all the 11 jobs |
| The rhythm | `GET .../actions/workflows/424384411/runs` (8 pages) | 800 runs, 2026-11-20 .. 2026-12-04 |
| The storage of the artifacts | `GET .../actions/artifacts` | 600 files |
| The visibility and the plan | `GET /repos/boolforge/megadaemon` | `private: false`, `visibility: public` |
| The allowance of the free plan | the GitHub docs (`actions-minute-multipliers`) | 2,000 min/month (private), 500 MB of artifacts, 20 concurrent jobs (public) / **2 (private)** |
| The download of an asset with the token | `GET /repos/.../releases/assets/{id}` with `Accept: application/octet-stream` | HTTP 200, **the same 521 bytes and the same sha256** as the public URL |

The reproduction commands are in `TESTS.md`.

## 2. The measured minutes per job

| Job | billable min/run (mean) | median | max | label |
|---|---|---|---|---|
| `build Linux (aarch64-unknown-linux-gnu)` | **12.07** | 12.40 | 27.8 | `ubuntu-latest` |
| `build Linux (x86_64-unknown-linux-gnu)` | **10.34** | 10.78 | 14.6 | `ubuntu-latest` |
| `build ARM64 (Android / NDK)` | **9.55** | 10.63 | 14.6 | `ubuntu-latest` |
| `calidad (fmt + clippy + tests)` | **8.55** | 9.40 | 11.5 | `ubuntu-latest` |
| `sintaxis (rustfmt, sin compilar)` | **5.93** | 5.63 | 6.3 | `ubuntu-latest` |
| `payload de hooks para GLIBC (aarch64)` | **2.03** | 1.25 | 2.8 | `ubuntu-latest` |
| `tests del payload (host)` | **1.83** | 1.15 | 2.2 | `ubuntu-latest` |
| `UI (Chromium contra el daemon real)` | **1.79** | 1.12 | 10.8 | `ubuntu-latest` |
| `forense nativo (crates/forense)` | **1.00** | 0.38 | 0.9 | `ubuntu-latest` |
| `release (auto-actualizacion de las instancias)` | **0.72** | 0.63 | 0.9 | `ubuntu-latest` |
| `OpenRouter (la key funciona en el build)` | **0.72** | 0.27 | 0.5 | `ubuntu-latest` |
| **a complete run** | **54.53** | 62.0 | 81.0 | |

Other measured magnitudes:

| Magnitude | Value |
|---|---|
| Runs a day | **53.33** (15-day mean); 36.00 in the last 7 days; 26.67 in the last 30 |
| Wall clock of a run | 13.71 min (mean), 14.90 (median), 30.57 (max) |
| Median gap between two pushes to `main` | **5.5 min** (p25 1.7, p75 15.8) |
| Runs **superseded** before they finish | **71.8 %** (573 of 798) |
| Runs that were canceled by the CI | 216 of 800 (only the PRs: the pushes are never canceled) |
| Conclusions | 417 failure, 216 canceled, 165 success |
| Artifact storage | **9,850,355,145 B = 9.17 GiB** in 600 files (none expired) = **18.3x** the 500 MB |
| The `canal` workflow | 1 job, 1.00 min/run, 22 runs in 9 days; its cron says every 20 min (72/day) but the scheduler delivered **2.4/day** |

## 3. The cost of a private repository, and the decision table

With the repository private, the minutes of the free plan (2,000/month) are
consumed instead of being free.

| # | Scenario | min/run | runs/day | min/month | vs the free plan | The allowance lasts |
|---|---|---|---|---|---|---|
| **S0** | today (public: the minutes are free) | 54.53 | 53.33 | 87,243 | **43.6x** | 16.5 hours |
| **S1** | + `MEGADAEMON_CANCELAR_PUSHES=true` (the 71.8 % superseded pushes are canceled) | 54.53 | 15.04 | 24,602 | **12.3x** | 2.4 days |
| **S2** | S1 + `MEGADAEMON_BUILDER` (the 3 heavy jobs on a self-hosted runner: 40.51 of the 54.53) | 14.02 | 15.04 | 6,325 | **3.2x** | 9.5 days |
| **S3** | S2 + a nightly build and the PRs (4 runs a day) | 14.02 | 4.00 | 1,682 | **0.8x** | it fits |
| **S4** | everything on a self-hosted runner | 0 | 53.33 | 0 | free | forever |

**Without a self-hosted runner the free plan affords 1.2 complete runs a
day** (37 a month).  With the heavy jobs moved it affords 4.8 runs a day.
The storage is the harder limit: 500 MB is **32 artifacts** (about 15.6 MiB
each) and the current rhythm produces about 107 artifacts a day.

The levers are **repository variables** (no change to the code, no change of
the visibility):

| Variable | Effect |
|---|---|
| `MEGADAEMON_CANCELAR_PUSHES=true` | cancels the superseded pushes (`concurrency.cancel-in-progress`) |
| `MEGADAEMON_BUILDER=["self-hosted","linux","x64"]` | the 3 heavy jobs (`quality`, `build-android`, `build-linux`) run on the runner of the owner: 0 billed minutes |
| `MEGADAEMON_ARTEFACTOS_DIAS=1` | the artifacts are only needed inside the run (the `release` job downloads them there) |

And the gate that watches it: **`.github/workflows/presupuesto.yml`** measures
the **real** cost every night (the API, not a constant) and **fails** when
the projection of 30 days is over the allowance or the storage is over
500 MB.  It builds nothing: 1 job of 1 minute a day.

## 4. What was built

### 4.1 The private-ready updater

The vault **already existed**: `credenciales::github_token()` plants and
verifies the GitHub token in `<state_dir>/.gh_token` (0600), and the
secrets document of Drive has a `github` slot.  What did not exist was the
**reader**: the token was write-only for the daemon.

| File | What |
|---|---|
| `rust-core/src/credenciales.rs` | **new** `github_token_valor()`: the token of the vault, trimmed (never printed, never logged) |
| `rust-core/src/self_update.rs` | the release is asked to the **API** when there is a token (the asset is fetched by id with `Authorization: Bearer` + `Accept: application/octet-stream`); **without a token the public URL is used exactly as before**; the fallback is in both directions |
| `deploy/megadaemon-oneliner.sh` | the downloads carry the `Authorization` header: the token of the vault goes to a 0600 file that `curl` reads with `-K` (and `wget` with `WGETRC`) ⇒ **never in the argv, never in a log**; `--location-trusted` because `curl` drops the header on the redirect to `api.github.com` |
| `tools/megadaemon-movil.sh` | the same for the classic installer (it downloads the one-liner from `raw.githubusercontent.com`, which also answers 404 in a private repository) |
| `.github/workflows/build.yml` | the job `release` detects the visibility and, when the repository is **private**, publishes **through the API** (`gh release create` / `upload`) instead of the action |

The change in `self_update.rs` also covers `bundle.rs` and
`hooks_bridge.rs` without touching them: `descargar_texto()` and
`descargar_bytes()` recognize a URL of the release channel and route it
through the API when the vault has a token.

### 4.2 The budget

| File | What |
|---|---|
| `.github/workflows/build.yml` | the 3 levers above (the `concurrency`, the `runs-on` of the heavy jobs and the `retention-days`) |
| `.github/workflows/presupuesto.yml` | **new**: the nightly gate that measures the real cost and fails when the free plan would not survive |
| `docs/CI.md` | the new sections 9 (the budget), 10 (a private repository) and 11 (the mirrors) |

### 4.3 The mirrors

| File | What |
|---|---|
| `tools/mirror.sh` | **new**: pushes `main` and every tag to the mirrors the owner declares, and says which one is **behind** (with the number of commits) or **diverged**; it exits 1 when a mirror is behind.  Never `--force` (the hard rule of the repository) |
| `.github/workflows/mirror.yml` | **new**: the job that pushes (on every push to `main`, on a tag and on a release) and checks (every day at 05:23).  The token of each mirror is a secret, it goes to a 0600 file and it is read by an askpass script |
| `tools/nativo-allowlist.txt` | the new shell file is declared there (the allowlist of the shell is **closed**: a `.sh` that is not declared fails the CI) |

### 4.4 The owner

The exact list (the accounts, the repositories and the tokens cannot be
created from here) is in **`docs/OPERATIVA.md`, section 11**: 10 steps, in
the order that protects the phone (the visibility is the **last** one).

## 5. What works and what does not

| Thing | State |
|---|---|
| The measured minutes, the rhythm and the storage | **MEASURED** against the live API (the commands are in `TESTS.md`) |
| The download of an asset with the token | **VERIFIED**: the API path returns the same 521 bytes and the same sha256 as the public URL |
| `self_update.rs` (the new module) | **COMPILES and its 4 new tests PASS** in the isolated crate (`TESTS.md`) |
| The shell of the installer and of the mirror | **`sh -n` and `bash -n` OK**; the mirror script was run (`--check` => "all the mirrors are up to date") |
| The two new workflows | **VALID YAML** (parsed with `yaml.safe_load`); the script of `presupuesto.yml` was extracted and **run against the live API** (the jq filters return the right numbers) |
| The gates of the repository | **RUN** on the clone: sintaxis (609 files, 0 errors), higiene, modulos, yaml (0 errors), nativo (0 avisos), lang and knobs.  The result is in `TESTS.md` |
| The mirrors, with a REAL mirror (a local bare repository) | **TESTED**: the push, the tags, the check and the detection of a mirror that is behind.  The test found **4 real bugs** of the script (all fixed): the filter that skipped every mirror, the case of the name of the mirror, the default of the `eval` that tripped `set -u` and a repository without commits that was a **silent pass** |
| The whole crate `rust-core` | **NOT COMPILED HERE**: it dies with OOM in this sandbox (it is the CI that compiles it).  The isolated crate compiles the module under test with the real file |
| The real `credenciales.rs` | **NOT COMPILED HERE** (it needs `oauth2`, `google_auth`, `providers`, ...): the change is 20 lines of pure `std`; the CI compiles it |
| The visibility of the repository | **NOT CHANGED** (and nothing was pushed) |

## 6. What is NOT done (and why)

* **The mirrors were not created**: an account cannot be created from here.
  `tools/mirror.sh` skips a mirror without a URL.
* **The repository variables were not set**: they are settings of the
  repository, not files of it.  The exact names and values are in
  `OPERATIVA.md`, section 11.
* **The old artifacts were not deleted**: they are 9.17 GiB and the free
  plan gives 500 MB, but deleting them is a destructive act on the
  repository of the owner: the command is in `OPERATIVA.md`, step 8.
* **`pkgmgr.rs` and `pc/instalar.rs`** download from the release too.  They
  were **not** changed in this lane (the lane named `self_update.rs` and the
  installer): `pkgmgr.rs` already goes through the API of GitHub and
  `pc/instalar.rs` is the installer of the PC, which is a separate path.
  They are listed in `PATCH.md` as the follow-up.
