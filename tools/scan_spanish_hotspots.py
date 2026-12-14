#!/usr/bin/env python3
"""Scan tracked source files for remaining Spanish comments and rank hotspots."""

import os
import re
import subprocess
import sys

SPANISH_WORDS = re.compile(
    r"\b(el|la|los|las|del|al|para|con|por|una|uno|pero|como|este|esta|estos|estas|"
    r"cuando|donde|porque|sobre|entre|hasta|desde|sin|solo|también|además|según|"
    r"después|antes|durante|mediante|hacia|aunque|mientras|puede|debe|tiene|hace|"
    r"son|está|están|ser|haber|hacer|poder|deber|tener|que|en|de|se|su|sus|es|un)\b",
    re.I,
)
SPANISH_ACCENTS = re.compile(r"[áéíóúñÁÉÍÓÚÑ¿¡]")
CODE_EXTS = (".rs", ".sh", ".py", ".js", ".ts", ".c", ".h")
SLASH_COMMENT_EXTS = (".rs", ".js", ".ts", ".c", ".h")
HASH_COMMENT_EXTS = (".sh", ".py")


def main() -> int:
    limit = int(sys.argv[1]) if len(sys.argv) > 1 else 30
    files = subprocess.check_output(["git", "ls-files"]).decode().splitlines()
    counts = []
    for path in files:
        if not path.endswith(CODE_EXTS) or not os.path.isfile(path):
            continue
        hits = 0
        with open(path, errors="ignore") as handle:
            for line in handle:
                stripped = line.strip()
                if path.endswith(SLASH_COMMENT_EXTS) and "//" not in stripped:
                    continue
                if path.endswith(HASH_COMMENT_EXTS) and "#" not in stripped:
                    continue
                if SPANISH_ACCENTS.search(stripped) or len(SPANISH_WORDS.findall(stripped)) >= 3:
                    hits += 1
        if hits > 0:
            counts.append((hits, path))

    counts.sort(reverse=True)
    print(f"Total files: {len(counts)} | Total candidate lines: {sum(c for c, _ in counts)}")
    for hits, path in counts[:limit]:
        print(f"{hits:4d} {path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
