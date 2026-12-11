# The formal invariants: the proofs and the counterexamples

MEASURED (2026-12-11, the integration of the lane `agent/formal-2026-12-08`):
the lane delivered the invariants of the critical decision functions as five
banks of tests, and it delivered COUNTEREXAMPLES: invariants that the code
does NOT satisfy.  This report is the written form of that work (the rule of
the repository: a report never lives at the root; it lives in `docs/`).

## WHAT THE LANE BROUGHT

| Bank | Invariants |
|---|---|
| `crates/canal-guard/tests/formal_prop.rs` | the invariants of the guard of the channel (the signature ignores the timestamp and the order of the keys, the paste expires, the guard never publishes twice) |
| `crates/gates/tests/formal_prop.rs` | the invariants of the gates (the ceilings only go DOWN, the gates pass on the current tree) |
| `crates/rescate/tests/formal_prop.rs` | the invariants of the rescue (the checksum, the release assets, the installation) |
| `crates/tunnel-watchdog/tests/formal_prop.rs` | the invariants of the watchdog of the tunnel (the three states, the latch, the recycled pid) |
| `rust-core/tests/formal_prop.rs` | the invariants of the daemon |

The generator is hand-rolled (xorshift64*), seeded by the name of the target
and the index of the case: NO new dependency and every failure reproducible
with the same index.

## THE THREE COUNTEREXAMPLES (the findings of the lane)

These are the real results of the lane: the code breaks its own invariants.
They are NOT fixed in this merge (a merge batch does not change the runtime
behavior of the tunnel or of the guard); they are PINNED by the tests and
written down here.

### F-01. With no live URL there is still a paste to publish

* Where: `crates/canal-guard/src/lib.rs`, `necesita_paste()`.
* The desired invariant: with no live URL there is nothing to publish.
* MEASURED: `necesita_paste("", "", "", 0, 100)` returns `true`.  The first
  rule of the function is "there is no paste yet" and it is evaluated BEFORE
  the live URL, so the answer does not depend on the URL at all.
* Reproduction: `cargo test --manifest-path crates/canal-guard/Cargo.toml
  --test formal_prop sin_url_vivo_no_hay_pega_que_hacer`.
* Recommended fix: test the live URL BEFORE the paste.

### F-02. A latch that cannot be interpreted IS stolen

* Where: `crates/tunnel-watchdog/src/lib.rs`, `lock_toma()`.
* The desired invariant: the module states it ("a latch that cannot be
  interpreted is NEVER stolen", the golden rule of the repository: an
  inconclusive check never changes anything).
* MEASURED: a latch whose content is not a pid is REMOVED and TAKEN (the
  answer is `Toma::Tomado` and the file is re-created with the pid of the new
  owner).  The `None` arm of the match does not return `Toma::Desconocido`.
* Reproduction: `cargo test --manifest-path crates/tunnel-watchdog/Cargo.toml
  --test formal_prop un_cerrojo_que_no_se_puede_interpretar_nunca_se_roba`.
* Recommended fix: return `Toma::Desconocido` in the `None` arm.

### F-03. A RECYCLED pid is killed by the watchdog

* Where: `crates/tunnel-watchdog/src/lib.rs`, `stop_tunnel()`.
* The desired invariant: the watchdog only stops the cloudflared it
  diagnosed; a pid recycled by ANOTHER process is never killed.
* MEASURED: `stop_tunnel()` re-reads the argv of the pid right before the
  kill (good) but never compares its starttime with the one it saw when it
  enumerated the processes, so a pid recycled in between IS stopped.
* Reproduction: `cargo test --manifest-path crates/tunnel-watchdog/Cargo.toml
  --test formal_prop un_pid_reciclado_que_sigue_siendo_un_cloudflared_no_debe_matarse`.
* Recommended fix: compare the starttime right before the kill.

## WHAT THE INTEGRATION HAD TO FIX (and why)

The lane was written against a tree that is 134 commits behind `main`.  The
merge measured four real defects and three stale expectations; all of them
are mechanical and none of them changes the behavior of the daemon.

### Defects of the lane (the code did not even compile)

1. `crates/rescate/tests/formal_prop.rs`: `rng.ascii(1 + rng.below(80))` and
   `rng.ascii(1 + rng.below(120))` borrow `rng` mutably twice in the same
   expression (E0499).  The length is now computed in its own statement.
2. `crates/tunnel-watchdog/tests/formal_prop.rs`: `rng.bytes(1 +
   rng.below(200))`, the same double borrow (E0499).
3. `crates/rescate/tests/formal_prop.rs`: `verify_bytes(datos, "0".repeat(64))`
   passes a `String` where the crate asks for a `&str` (E0308).

### Stale expectations (the tree moved on)

4. The fake of the watchdog bank only searched the cloudflared processes in
   `procesos_con()`: the real scan of `/proc` looks at EVERY process (the
   legacy watchdog of the shell is not a cloudflared), so the retirement of
   the legacy watcher could never be observed.  The fake now scans all of them.
5. The message of the decision of the watchdog is in American English now
   ("the local origin does not answer"), so the assertion looks for
   "origin" and not for "origen".
6. The names of the assets of the release carry the target
   (`megadaemon-core-android-arm64-x86_64`, plus the same name with the
   short commit of the build): that is what the CI publishes and what the
   installer asks for.  The bank now uses that convention.

### The two ratchets (the history of the ceilings)

7. The banks asserted that the ceilings NEVER went up in the whole history of
   the repository.  MEASURED: they DID go up before the base of the lane (the
   owner re-baselined them when the measurement of the gate was wrong, and
   every one of those raises is documented in the file itself).  The invariant
   is now measured FROM the base of the lane (`bac1ee29`), where the values
   are provably unchanged: `idioma|2968`, `britanico|0` and
   `tools/megadaemon-movil.sh|1027`.

## HOW TO REPRODUCE

```
for c in canal-guard gates rescate tunnel-watchdog; do
  cargo test --offline --manifest-path crates/$c/Cargo.toml --test formal_prop
done
```

MEASURED (2026-12-11, this tree): canal-guard 10 passed, gates 7 passed,
rescate 7 passed, tunnel-watchdog 20 passed, 0 failed.

Co-Authored-By: Mavis <mavis@agy.internal>
