# The quality check of MegaDaemon (`md-calidad`)

The quality job of the CI was a SHELL orchestration: a `cargo fmt`, a
`cargo clippy`, two test banks, a shell script that ran the whole suite
(`tools/ci-suite.sh`) and four gates of the repository.  A shell
orchestration is invisible to the editor, cannot be called by a tool and
rots.

This crate is that orchestration, in Rust, with ONE verdict and ONE exit
code.

# # What it runs

| # | Check | Command | Blocks? |
|---|---|---|---|
| 1 | the format | `cargo fmt --check` (in `rust-core/`) | no |
| 2 | the clippy | `cargo clippy --release --all-targets -- -D warnings` (in `rust-core/`) | no |
| 3 | the tests of the redaction crate | `cargo test --manifest-path crates/redact/Cargo.toml --lib` | yes |
| 4 | the tests of the CDP client | `cargo test --manifest-path crates/webcdp/Cargo.toml --lib --tests` | yes |
| 5 | the tests of the native tools of the flow | `cargo test --manifest-path crates/herramientas/Cargo.toml` | yes |
| 6 | the whole suite | `cargo test --release --lib --tests --no-fail-fast` (in `rust-core/`) | yes (the known reds do not) |
| 7 | the gate of the access | `cargo test --release --lib api_key::` (clean environment) | yes |
| 8 | the policy of the harness | `cargo test --release --test harness_policy` (clean environment) | yes |
| 9 | the gate of hygiene | `md-gates higiene rust-core/src` | yes |
| 10 | the gate of YAML | `md-gates yaml .github/workflows/*.yml` | yes |
| 11 | the gate of language | `md-gates lang --catalogo` | yes |
| 12 | the inventory of `state/` | `md-gates estado state` | yes |
| 13 | the inventory of `reference/` | `md-gates estado reference` | yes |

# # Use

```
cargo build --release --offline --manifest-path crates/calidad/Cargo.toml
crates/calidad/target/release/md-calidad all      # the whole check
crates/calidad/target/release/md-calidad suite    # only the suite
crates/calidad/target/release/md-calidad steps    # the steps, without running them
```

Options: `--repo <dir>`, `--fail-fast` (the default), `--no-fail-fast`,
`--release` (the default), `--debug`.
Environment: `MEGADAEMON_REPO`, `CI_RELEASE=0`, `CI_KNOWN_RED`,
`MEGADAEMON_GATES_BIN`.

## Properties

* **No dependencies and no network**: the crate builds in seconds and it
  works on a checkout where `rust-core` has never been compiled.
* **The gates are not copied**: the binary `md-gates` is invoked exactly as
  the CI invokes it today.
* **The log of cargo is parsed in Rust**: the ANSI escapes are removed, the
  red binaries are found and the known reds are told apart from the
  unexpected ones (with tests for every case).
