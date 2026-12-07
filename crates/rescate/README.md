# megadaemon-rescate (\`md-rescate\`)

The NATIVE rescue of MegaDaemon, in Rust.  It replaces the shell script
\`deploy/md-rescate.sh\` for the part that matters most: **the new binary is
downloaded, verified AND PROVED before it replaces the one in service.**

# # The rule

> The binary in service is NEVER touched until the downloaded one has proven
> that it works.

If the checksum does not match, nothing is installed.  If the test fails,
the binary in service is left alone.  When something is not clear, nothing
is touched (the rule of the repo: *inconclusive => nothing is touched*).

# # The steps

| # | Step       | What it does                                                              |
|---|------------|---------------------------------------------------------------------------|
| 1 | diagnose   | Reads the phone: state dir, binary in service, live daemon, tunnel, free space.  It writes NOTHING. |
| 2 | download   | The latest release of the repository, the binary and its \`.sha256\`, into \`<state>/tmp\`, with retries. |
| 3 | verify     | The SHA-256 of the download must match the published one.  If it does not: **nothing is installed** and the exit code is not zero. |
| 4 | test       | The DOWNLOADED binary is started in a sandbox (its own state dir, a free port) and must answer \`/health\` with 200 and with the SHA-256 of the file.  If it does not: **rollback** (the binary in service is not touched) and the exit code is not zero. |
| 5 | install    | Only when 3 and 4 passed: the binary in service is copied to \`megadaemon-core.prev\` and the new one is written to \`megadaemon-core.new\` and renamed (atomic), with the permissions 755. |
| 6 | restart    | Only with \`--restart\`.  By default the daemon is NOT restarted (the boss asks for a confirmation for everything that restarts the phone). |
| 7 | journal    | One JSON line per operation in \`<state>/rescate.log\`. |

## Usage

\`\`\`text
md-rescate [options]

  --state-dir <dir>     state directory (default /data/adb/megadaemon/state)
  --install-dir <dir>   installation directory (default /data/adb/megadaemon)
  --repo <owner/name>   repository of the releases (default boolforge/megadaemon)
  --port <port>         port of the daemon for the diagnostics (default 9090)
  --timeout <seconds>   budget of each step (default 60)
  --check               diagnostics only: nothing is downloaded, nothing is touched
  --rollback            go back to megadaemon-core.prev and stop
  --restart             restart the daemon after the installation
  --json                print the verdict as JSON
  --help                this text

  exit codes: 0 ok · 1 ok with warnings · 2 the rescue failed · 3 wrong usage
\`\`\`

Examples:

\`\`\`sh
# the diagnosis, without touching anything
md-rescate --check

# the full rescue (the daemon is NOT restarted)
md-rescate --state-dir /data/adb/megadaemon/state

# the rescue and the restart of the daemon
md-rescate --restart

# go back to the previous binary
md-rescate --rollback

# the verdict for another program
md-rescate --json
\`\`\`

# # The credentials

The releases of \`boolforge/megadaemon\` are PUBLIC, so the rescue works
without any credential.  When the phone has a GitHub token, it is used to
download the assets through the API (the only way that works with a private
repository):

* the environment variable \`GITHUB_TOKEN\`, or
* the file \`<state>/.gh_token\` (0600 on the phone).

The token NEVER travels in the URL and is never written to the journal.

# # The build and the tests

\`\`\`sh
cd /workspace/scratch/wt-main
CARGO_TARGET_DIR=/workspace/scratch/rescate-target cargo test --manifest-path crates/rescate/Cargo.toml
\`\`\`

The tests are pure: no network, no daemon, no phone.  The HTTP client is
behind a trait (\`probe::Probe\`), so the tests inject a fake one.

# # The limits

* The test of the binary needs an ARM64 machine (the released binary is
  \`megadaemon-core-android-arm64\`).  On another architecture the binary
  cannot be started and the rescue rolls back: that is the safe answer, but
  the CI that wants to prove the whole flow needs an ARM64 runner (or
  \`qemu-user-static\` with \`binfmt\`).
* The restart sends \`SIGTERM\` to the daemon and waits for the supervisor of
  Magisk to start it again.
* The free space is asked to \`df\`; when it is not there, the space is
  reported as unknown.
