#!/usr/bin/env python3
"""check_lang.py - the language gate, in Rust.

The logic is NOT in this file: it lives in `crates/gates` (zero
dependencies), so the gate is fast, it cannot rot and the Python of the
repo goes DOWN instead of up.  This file is only the entry point that the CI
calls.

WHAT IT CHECKS (see `crates/gates/src/lang.rs`)
------------------------------------------------
1. CJK / Hangul / Cyrillic in the sources: they have no place in a Latin
   interface (MEASURED 2026-11-27: the UI of the boss showed Chinese
   characters inside a Spanish sentence).
2. Mojibake: UTF-8 read as Latin-1 ("Ã¡", "â€™"): broken text.
3. The language of the comments: they go to the language of the project.
   The detection is a PROFILE, so a new language is a new profile and not
   another "if it is Spanish" in the code.
4. The i18n catalogs: the same keys and the same `{...}` placeholders.
5. The keys that the code uses exist in `i18n/en.json`.

USAGE
-----
    python3 tools/check_lang.py                  # the whole repository
    python3 tools/check_lang.py --catalogo       # + the i18n catalogs
    python3 tools/check_lang.py --informa        # it reports and does not block
    python3 tools/check_lang.py --fichero X      # one file

EXIT CODE
---------
0 when everything is clean; 1 when there is a grave finding; 2 on a bad
usage.
"""

import os
import subprocess
import sys

RAIZ = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CARGO_TOML = os.path.join(RAIZ, "crates", "gates", "Cargo.toml")
BINARIO = os.path.join(RAIZ, "crates", "gates", "target", "release", "md-gates")


def binario() -> str:
    """The Rust gate, built on demand (the CI builds it once and reuses it)."""
    if os.path.isfile(BINARIO) and os.access(BINARIO, os.X_OK):
        return BINARIO
    print("::notice::building the Rust gate (md-gates)...", flush=True)
    subprocess.run(
        [
            "cargo",
            "build",
            "--release",
            "--offline",
            "--manifest-path",
            CARGO_TOML,
        ],
        check=True,
    )
    return BINARIO


def main(argv: list[str]) -> int:
    cmd = [binario(), "lang"] + argv[1:]
    return subprocess.run(cmd).returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv))
