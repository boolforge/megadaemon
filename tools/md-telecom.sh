#!/usr/bin/env bash
# md-telecom — telephony CLI launcher for the user's PC.
#
# What it does: compiles (if necessary) and runs the `md-telecom` binary of the
# MegaDaemon crate ⇒ **single source of truth**: CLI delegates to
# `telecom`/`otp`/`antispam` modules from the crate, there is no reimplementation in
# shell.
#
# Uso:
#   ./tools/md-telecom.sh --help
#   ./tools/md-telecom.sh otp --file inbox.txt
#   ./tools/md-telecom.sh antispam --file inbox.txt --json
#
# Where to get the mailbox (on MOBILE, Termux):
#   su -mm -c 'content query --uri content://sms/inbox --projection _id:address:body:date' > inbox.txt
#
# ⚠️ OTP codes are printed ONLY at this local terminal: they are not sent to
# no shared channel, neither to the board, nor to a chat.

set -euo pipefail

RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATE="$RAIZ/rust-core"
BIN="$CRATE/target/release/md-telecom"

if [[ ! -x "$BIN" ]]; then
  echo "[md-telecom] compilando (la primera vez tarda; -j 1 para no morir de OOM)..." >&2
  # Target local dir: Shared gets corrupted with concurrent builds.
  export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$CRATE/target-local-md-telecom}"
  (cd "$CRATE" && cargo build --release --bin md-telecom -j 1 >&2)
  BIN="$CARGO_TARGET_DIR/release/md-telecom"
fi

exec "$BIN" "$@"
