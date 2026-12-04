#!/usr/bin/env bash
# The test suite of the repository is now RUST: crates/calidad, the binary
# `md-calidad`.  This file is a THIN WRAPPER: it builds the binary if it is
# not there and it calls it.
#
# WHAT CHANGED (2026-12-04, the quality lane)
# ------------------------------------------
# The suite was a script of 183 lines with a `sed`, an `awk` and a `grep`:
# the parsing of the log of cargo lived in the shell, where it could not be
# tested and where it rotted.  MEASURED (2026-11-22): the ANSI escapes of
# the log made the `grep '^error'` and the `awk '/^test result: FAILED/'`
# match NOTHING => the job said "the suite failed but the binary could not
# be identified" even when the tests had run and failed.  Now the parsing
# lives in Rust (crates/calidad/src/cargo_log.rs and
# crates/calidad/src/suite.rs), with tests, and this script only calls it.
#
# USE
# ---
#   tools/ci-suite.sh [directory-of-cargo]
#
# VARIABLES
# ---------
#   CI_KNOWN_RED          another file with the list of the known reds
#   CI_RELEASE=0          the debug profile (the release one is the default)
#   MEGADAEMON_CALIDAD_BIN  the binary of the quality check
#                          (default: crates/calidad/target/release/md-calidad)
#
# The exit code is the one of the suite: 0 when the only reds are the known
# ones, 1 when there is an unexpected red or a failure without an
# identifiable binary.

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${MEGADAEMON_CALIDAD_BIN:-$REPO_ROOT/crates/calidad/target/release/md-calidad}"

if [ ! -x "$BIN" ]; then
    echo "::group::build the quality binary (Rust, no dependencies)"
    if ! cargo build --release --offline --manifest-path "$REPO_ROOT/crates/calidad/Cargo.toml"; then
        echo "::error::the quality binary could not be built"
        exit 2
    fi
    echo "::endgroup::"
fi

if [ ! -x "$BIN" ]; then
    echo "::error::the quality binary is not here: $BIN"
    echo "::error::build it with: cargo build --release --offline --manifest-path crates/calidad/Cargo.toml"
    exit 2
fi

exec "$BIN" suite "$@"
