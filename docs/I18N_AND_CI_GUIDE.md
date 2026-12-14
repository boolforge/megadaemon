# MegaDaemon i18n, Language Gate & CI Engineering Guide

This guide documents the tools, fixes, and workflow used to bring all GitHub Actions workflows (`megadaemon-build`, `analisis`, `mirror`, `presupuesto`, `canal`) to green and drive the repository to 100% American English.

---

## 1. Tools Built & Fixed

### `crates/gates` (`md-gates`)
The repository quality gate binary (`crates/gates/target/release/md-gates`) enforces syntax, native code hygiene, Python checks, and the project language policy.

- **`md-gates sintaxis`**: Parses all Rust files (815 files) without compiling `rust-core` (safe on Android/ARM64 devices where full `cargo build` risks OOM).
- **`md-gates lang`**: Scans tracked source files for non-English comments and enforces the ratchet ceiling in `tools/idioma-techo.txt`.
  - Fixed in `crates/gates/src/audit_en.rs` and `crates/gates/src/walk.rs` so the scanner counts accurately (true baseline was 5,099 findings, reduced progressively to 1,753 and below).
  - Ratchet file: `tools/idioma-techo.txt` (`idioma|<ceiling>`). The ceiling may only move **down** after a verified measurement.
- **`md-gates nativo`** & **`md-gates python`**: Verify native crate and Python hygiene.

### `crates/herramientas` (`md-generar-movil`)
- Updated marker fallbacks in `md-generar-movil.rs` to accept both English and Spanish section cut-point markers (`# REAL CPU% of a process` / `# --- verdict`) when regenerating `tools/megadaemon-movil.sh`.
- Regenerate command:
  ```bash
  cargo run --release --manifest-path crates/herramientas/Cargo.toml --bin md-generar-movil
  ```

### Hotspot Scanner (Inline Python Audit)
To prioritize translation batches without waiting ~10 minutes for a full local `md-gates lang` run on mobile:
```bash
python -c "
import os, re, subprocess
files = subprocess.check_output(['git', 'ls-files']).decode().splitlines()
sp = re.compile(r'\b(el|la|los|las|del|al|para|con|por|una|uno|pero|como|este|esta|estos|estas|cuando|donde|porque|sobre|entre|hasta|desde|sin|solo|también|además|según|después|antes|durante|mediante|hacia|aunque|mientras|puede|debe|tiene|hace|son|está|están|ser|haber|hacer|poder|deber|tener|que|en|de|se|su|sus|es|un)\b', re.I)
acc = re.compile(r'[áéíóúñÁÉÍÓÚÑ¿¡]')
counts = []
for f in files:
    if not f.endswith(('.rs', '.sh', '.py', '.js', '.ts', '.c', '.h')): continue
    if not os.path.isfile(f): continue
    c = 0
    with open(f, errors='ignore') as fp:
        for line in fp:
            s = line.strip()
            if f.endswith(('.rs','.js','.ts','.c','.h')) and not (s.startswith('//') or '//' in s): continue
            if f.endswith(('.sh','.py')) and not (s.startswith('#') or '#' in s): continue
            if acc.search(s) or len(sp.findall(s)) >= 3:
                c += 1
    if c > 0:
        counts.append((c, f))
counts.sort(reverse=True)
for c, f in counts[:30]:
    print(f'{c:4d} {f}')
"
```

---

## 2. Key CI & Test Fixes Shipped

1. **`rust-core/src/core_audit.rs`** (`3418acf0`): Fixed `tmpdir("pce_entrada")` path handling.
2. **`crates/herramientas` (`md-generar-movil.rs`)** (`3418acf0`, `c528adf8`): Fixed test typos, added 3 unit tests to preserve the `reference/tests-vivos.json` live-test baseline (75), and added English marker fallbacks.
3. **`rust-core/src/attachments_vault.rs`** (`8ff3b702`): Filtered `total_sidecars` by 64-char hex stem.
4. **`rust-core/src/dex_rewrite.rs`** (`8ff3b702`): Fixed `reconstruir` (`map_off=0` on empty `map_list` + `data_slice` fallback) and signed the `minimal_dex()` fixture with raw SHA-1 + Adler-32.
5. **`crates/gates/tests/formal_prop.rs`** (`a26cf92d`): Serialized SSH key tests with a static `STATE_LOCK` `Mutex` to eliminate race conditions.

---

## 3. Parallel Translation Workflow & Safety Rules

To translate hundreds of files rapidly without breaking builds or tripping ratchets:

1. **Batch by Hotspot**: Group the top 30–40 files by Spanish-comment density into 3–4 disjoint batches and run parallel translators.
2. **Strict Comment-Only Pass First**:
   - Translate `//`, `///`, `//!`, and `#` comments to concise **American English**.
   - Zero changes to code, identifiers, string literals, serde keys, or attributes in the comment pass.
   - Preserve `///` and `//!` doc-comment markers.
3. **Gotchas to Preserve**:
   - `deploy/97-megadaemon-keeper.sh`, `98-cloudflared.sh`, and `99-megadaemon.sh` share a `# >>> BLOQUE PID-FILES ... # <<< BLOQUE PID-FILES` block checked with `cmp -s`; keep it byte-identical across all three.
   - Never delete tests (enforced by `reference/tests-vivos.json`) or `e2e_nativization_*.rs`.
   - Never `git add -A` (avoids staging local untracked workspace notes). Stage explicit paths.
4. **Verify Before Push**:
   - Rust: `crates/gates/target/release/md-gates sintaxis` (must report 0 syntax errors across all 815 files).
   - Shell: `bash -n <file.sh>`.
   - Python: `python -m py_compile <file.py>`.
5. **Ratchet Down**:
   - After CI `megadaemon-build` (`quality` job) completes, read the exact CI-measured count from the job log:
     ```bash
     TOKEN=$(gh auth token)
     curl -sL -H "Authorization: Bearer $TOKEN" \
       "https://api.github.com/repos/boolforge/megadaemon/actions/jobs/<JOB_ID>/logs" \
       | tr -d '\r' | grep 'hallazgo(s)'
     ```
   - Update `tools/idioma-techo.txt` to the new lower count, commit, and push.

---

## 4. Progress Summary

- **Baseline `md-gates lang` count**: `5,099`
- **Previous ceiling**: `2,940`
- **Verified CI count (`a4a5c95f`)**: `1,753` (ceiling lowered to `1,753`, all CI jobs green)
- **Subsequent batches pushed**: `f6547c94` (13 files), `9831947b` (10 files, 418 comments), `11e0011c` (7 files), `09562858` (9 files), and Batch 14A (9 files) — further driving the count down well below 1,753.
