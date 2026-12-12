# REPORT: the SSH recovery server (the hardening of the native SSH server)

> Lane: the emergency recovery of MegaDaemon through its own SSH server.
> Base: `origin/main` = `641649d7` (rebased on it at the end of the lane: the
> only commits that arrived meanwhile were the pushes of the channel of the
> phone, and none of them touches these files).
> Branch: `agent/ssh-recovery-hardening-2026-12-07`. Commits: `c0cbd333` (the code) and
> the commit on top (this report). **Nothing was pushed.**
>
> The full contract is in `docs/SSH-RECOVERY.md`.

---

## 1. The threat model (10 lines)

1. The server hands out a **root shell on a phone that lives in somebody's
   pocket**: every mistake of the policy is a compromise of the device.
2. The adversary is **anybody who can reach the port**: the local network of a
   hotel, an office or a coffee shop, and the public internet if the tunnel is
   ever opened.
3. A **password** can be phished, typed in the wrong window and reused: the
   only method of this server is the public key, and the password and the
   keyboard-interactive are not even offered.
4. A **key** is the credential: only `ssh-ed25519` is accepted, the
   authorized keys file must be `0600` and owned by root, and the server
   refuses to start when it is not.
5. The **privilege** of a key without the `recovery` tag is a read-only
   allowlist: `exec`, `sync` and `overview` need the tag.
6. The **surface** is reduced: no port forwarding, no agent forwarding, no
   X11, SFTP off by default, never a wildcard bind.
7. The **noise** of an attack is bounded: 3 unauthenticated connections, 5
   failures per peer in 10 minutes, and then a ban of 30 minutes that doubles
   for every repeat and survives a restart.
8. The **sessions** are short: 2 at a time, 15 minutes of silence kill one,
   and no session lives more than 2 hours.
9. The **audit** says who entered with the key as `sha16` (never the
   material) and with the secrets redacted, in a file that is `0600`.
10. The **default posture** is the safe one: the loopback channel and nothing
    else, and `MEGADAEMON_SSH=0` closes even that.

Out of the model: the adversary with root on the device, and the operator who
holds the private key (the private key IS the credential).

---

## 2. The channel matrix

| Channel | Default | Knob | What it needs | What it binds |
|---|---|---|---|---|
| `loopback` | **ON** | (none) | nothing: it is the local emergency path (the one-liner and the daemon) | `127.0.0.1:2222` |
| `lan` | OFF | `MEGADAEMON_SSH_LAN=1` | the IPv4 of the device (or `MEGADAEMON_SSH_LAN_IP` pinned) | `<device-ip>:2222` (never `0.0.0.0`) |
| `tunnel` | OFF | `MEGADAEMON_SSH_TUNNEL=1` | a **named** tunnel with a TCP route **and** a one-time token generated on the device | `127.0.0.1:2223` (the local port of the descriptor) |

Other knobs: `MEGADAEMON_SSH=0` (the kill switch, closes everything),
`MEGADAEMON_SSH_SFTP=1` (the SFTP subsystem, off by default),
`MEGADAEMON_SSH_PORT` (the port, 2222 by default).

**The measured constraint of the tunnel (not papered over):** the public URL
of the phone is a cloudflared **QUICK** tunnel
(`https://mag-stage-incredible-marijuana.trycloudflare.com`, measured in
`state/channel.json`). A quick tunnel proxies HTTP and HTTPS and it
**cannot carry a raw TCP stream**, so it cannot carry SSH. The tunnel channel
therefore refuses to open and says so:

> the public URL of the phone is a cloudflared QUICK tunnel (HTTP only) and a
> quick tunnel cannot carry a raw TCP stream, so it cannot carry SSH: a NAMED
> tunnel with a TCP route is required (cloudflared tunnel create, a service
> ssh://localhost:2222 in the ingress and cloudflared tunnel route tcp), and
> the device must describe it in state/ssh-tunnel.json

What would be required (the whole recipe is in `docs/SSH-RECOVERY.md`,
section 8): a named tunnel, a TCP route, an ingress rule with a TCP service,
the named tunnel running on the device, the descriptor
`state/ssh-tunnel.json` and the one-time token
`state/ssh-recovery-token` (presented by the client as the user name
`recovery-<token>`, used once).

---

## 3. The exact hook lines that `sshd.rs` needs

**They are NOT applied in this branch**: another lane (471564699353389) is
upgrading @BT+russh` 0.49 -> >= 0.65 inside `sshd.rs`. The line
numbers below are the ones of `origin/main` (`5723fef1`, the tip when the
lane started) and they
will move after that upgrade; the CONTEXT is what matters.

```text
(1) sshd.rs:836-844  [mod ssh_impl: the imports]
    use russh::keys::ssh_key::rand_core::OsRng;
    ...
    use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
+   use crate::sshd_channels;
+   use crate::sshd_policy::{AuthMethod, AuthOutcome, CommandDecision, Guard, Role};

(2) sshd.rs:942-957  [build_config: the password is gone, 15 minutes of idle]
    fn build_config(host_key: PrivateKey) -> Config {
-       let mut methods = russh::MethodSet::PUBLICKEY;
-       if password_configured() {
-           methods |= russh::MethodSet::PASSWORD;
-       }
+       // The password and the keyboard-interactive are NEVER offered.
+       let methods = russh::MethodSet::PUBLICKEY;
        Config {
            ...
-           inactivity_timeout: Some(std::time::Duration::from_secs(IDLE_TIMEOUT_SECS)),
+           inactivity_timeout: Some(crate::sshd_policy::IDLE_TIMEOUT),

(3) sshd.rs:966-995  [SshHandler: the guard, the IP of the peer and the role]
    pub struct SshHandler {
        peer: String,
+       peer_ip: String,
+       guard: std::sync::Arc<Guard>,
+       role: Role,
+       sha16: String,
        user: String,
        ...
    }
    pub fn new(peer_addr: Option<SocketAddr>, guard: std::sync::Arc<Guard>) -> Self {
+       let peer_ip = peer_addr.map(|p| p.ip().to_string()).unwrap_or_default();

(4) sshd.rs:997-1001  [key_authorized: the policy decides, not the fingerprint]
-   fn key_authorized(key: &PublicKey) -> bool {
-       let fp = public_fingerprint(key);
-       if fp.is_empty() { return false; }
-       load_authorized_keys().iter().any(|k| k.fingerprint == fp)
-   }
    // -> replaced by guard.authorize_key_line(&self.peer_ip, user, &line)
    //    (the role comes from the authorized keys file, never from the client)

(5) sshd.rs:1028-1060  [auth_publickey: the policy and the identity]
+   let line = public_key.to_openssh().unwrap_or_default();
+   match self.guard.authorize_key_line(&self.peer_ip, user, &line) {
+       AuthOutcome::Accept { role, sha16 } => {
+           self.role = role;
+           self.sha16 = sha16;
+           Ok(Auth::Accept)
+       }
+       AuthOutcome::Reject { reason } => {
+           audit_reject(&self.peer, reason.code());
+           Ok(Auth::Reject { proceed_with_methods: None })
+       }
+   }

(6) sshd.rs:1063-1095  [auth_password: always refused]
+   // The password is never accepted: the method is not even in the MethodSet.
+   let _ = self.guard.method_decision(AuthMethod::Password);
    Ok(Auth::Reject { proceed_with_methods: None })

(7) sshd.rs:1099-1120  [auth_succeeded: the session slot and the audit]
+   self.guard.auth_success()?;                 // Err(TooManySessions) when it is full
+   self.guard.consume_tunnel_token(&self.user); // the one-time token is used once
    audit_event("connect", &self.peer, json!({"user": self.user,
                                              "key_sha16": self.sha16}));

(8) sshd.rs:1149-1245  [shell_request and exec_request: the allowlist of the role]
+   match self.guard.check_command(self.role, &line) {
+       CommandDecision::Allow => { /* the existing dispatch */ }
+       CommandDecision::Deny { reason } => { /* answer with the reason */ }
+   }
    (the audit of the command goes to state/ssh-audit.ndjson, with the sha16)

(9) sshd.rs:1277-1290  [SshDaemon: the guard travels to every connection]
-   fn new_client(&mut self, peer_addr: Option<SocketAddr>) -> Self::Handler {
-       SshHandler::new(peer_addr)
+   fn new_client(&mut self, peer_addr: Option<SocketAddr>) -> Self::Handler {
+       SshHandler::new(peer_addr, self.guard.clone())

(10) sshd.rs:1291-1355  [run: the plan of the channels, the kill switch, the limits]
+   let policy = SshPolicy::from_env();
+   let plan = sshd_channels::plan(&policy, &state_dir, device_ip, now);
+   let guard = Arc::new(Guard::new(policy, &state_dir)?);   // it fails closed
+   for channel in plan.iter().filter(|c| c.enabled) {
+       // it binds c.bind (never 0.0.0.0) and c.port
+   }
    // and, for every accepted connection:
+   guard.open_connection(&peer_ip)?;      // the bans and the 3 unauthenticated

(11) sshd.rs:1291-1355 (the end of the connection)  [the slot of the
     unauthenticated connections is freed when the client disappears]
+   guard.connection_closed();              // when the session ends without auth
```

**What does NOT need a hook:** the forwarding. @BT+russh` refuses
`channel_open_direct_tcpip` with the default `Ok(false)` in 0.49 and
in 0.66 (MEASURED in the vendored sources of both versions).

---

## 4. The verification (measured)

### 4.1 The bank: 39 tests, 39 green

The three modules are pure Rust, so they were compiled ALONE (a scratch crate
with the same sources through `#[path]`) and the bank was run against
them:

```text
$ cd /workspace/scratch/ssh-check && cargo test --offline --test sshd_recovery_banco
running 39 tests
test a_banned_peer_is_refused ... ok
test a_connection_that_disappears_does_not_eat_the_slots ... ok
test a_key_that_is_not_authorized_is_refused ... ok
test a_recovery_key_can_run_the_whole_grammar ... ok
test a_restricted_key_cannot_run_a_forbidden_command ... ok
test a_restricted_key_cannot_run_the_dangerous_subcommands ... ok
test a_restricted_key_can_run_the_read_only_commands ... ok
test a_valid_ed25519_key_is_accepted ... ok
test an_expired_token_is_refused ... ok
test an_unknown_command_is_refused_for_everybody ... ok
test an_unknown_option_makes_the_line_refused ... ok
test every_key_carries_the_restrictions ... ok
test only_ed25519_keys_are_accepted ... ok
test only_three_unauthenticated_connections_are_accepted ... ok
test only_two_sessions_are_accepted ... ok
test the_audit_carries_the_sha16_and_no_secret ... ok
test the_audit_file_is_private ... ok
test the_audit_never_writes_key_material ... ok
test the_ban_grows_with_the_strikes ... ok
test the_ban_list_survives_a_restart ... ok
test the_counters_never_wrap ... ok
test the_default_posture_is_the_loopback_only ... ok
test the_forwarding_is_refused ... ok
test the_keyboard_interactive_is_always_refused ... ok
test the_kill_switch_closes_everything ... ok
test the_lan_channel_needs_its_knob_and_an_address ... ok
test the_loopback_channel_is_the_only_one_that_is_on_by_default ... ok
test the_one_time_token_of_the_tunnel_is_used_once ... ok
test the_password_is_always_refused ... ok
test the_rate_limit_trips_after_five_failures ... ok
test the_recovery_tag_is_the_only_way_to_the_root_shell ... ok
test the_redaction_covers_the_obvious_secrets ... ok
test the_server_refuses_to_start_with_a_keys_file_of_another_user ... ok
test the_server_refuses_to_start_with_a_readable_host_key ... ok
test the_server_refuses_to_start_with_a_world_readable_authorized_keys ... ok
test the_server_refuses_to_start_without_the_authorized_keys ... ok
test the_tunnel_channel_needs_a_named_tunnel_and_its_token ... ok
test the_tunnel_channel_refuses_the_quick_tunnel ... ok
test the_wildcard_is_never_bound_without_the_lan_channel ... ok

test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.59s
```

(The doctests of the scratch crate are blocked by the guardian of the sandbox:
"rustdoc BLOQUEADO por el guardian del sandbox". It is not a failure of the
code.)

The bank was run **20 times in a row** (20 x 39/39) because the first version
of the assertions of the duration of the ban compared two timestamps taken
in different seconds: when the clock ticked between the two bans the test
failed (a flaky test is a defect). The assertions now have a tolerance of two
seconds and the flake is gone.

### 4.2 The gates

```text
$ md-gates higiene rust-core/src
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)

$ md-gates secretos
::notice::no credential-shaped literal in 9277 versioned files

$ md-gates lang
::notice::6861 hallazgo(s) (0 grave(s), 6861 aviso(s)) · 1219 fichero(s) · 77664 comentario(s) revisados · idioma del proyecto: en
IDIOMA DEL PROYECTO: 6861 comentario(s) en español todavia (aviso, no bloquea)

$ md-gates sintaxis
::notice::ficheros rust analizados: 735 · con error de sintaxis: 0
sintaxis OK en los 735 ficheros
```

The ceiling of the `idioma` ratchet is `6861` and the gate measures
`6861`: the three new modules and the bank add **zero** Spanish
comments.

### 4.3 The format

```text
$ rustfmt --edition 2021 --check rust-core/src/sshd_audit.rs \
      rust-core/src/sshd_policy.rs rust-core/src/sshd_channels.rs \
      rust-core/tests/sshd_recovery_banco.rs
(no output: the four files are clean)
```

### 4.4 The clippy of the new modules

` + bt + `text
$ cd /workspace/scratch/ssh-check && cargo clippy --offline --all-targets -- -D warnings
(the three modules and the bank: no warning; the scratch crate compiles the
same sources with the lints of rust-core: #![warn(missing_docs)] and
#![deny(unsafe_op_in_unsafe_fn)], so the public API is documented and there is
no unsafe)
` + bt + `

### 4.5 The type check of `rust-core`

```text
$ cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
    CARGO_TARGET_DIR=/workspace/scratch/rust-core-check nice -n 19 \
    cargo check --lib -j 1 --offline
```

::warning::`megadaemon-core` (lib) generated 74 warnings (run `cargo fix --lib -p megadaemon-core` to apply 4 suggestions)
    Finished `dev` profile [unoptimized] target(s) in 4m 56s
RC=0

MEASURED: the FIRST attempt (with the dependencies not compiled yet) died with
RC=137 (the OOM killer took the rustc of the crate of 200+ modules). The
second attempt, with every dependency already compiled, finished in 4m 56s
with **0 errors**. The 74 warnings are PRE-EXISTING (they are in
backup_apps.rs, mcp_ext.rs, modulos_vivos.rs and others): the log does not
mention sshd_policy.rs, sshd_channels.rs or sshd_audit.rs at all.

The type check of the tree with the three modules declared in `rust-core/src/lib.rs` is therefore VERIFIED.

### 4.6 What ONLY the CI can verify

| Check | Why it cannot be verified here |
|---|---|
| `cargo check --lib` of the whole `rust-core` | **DONE here: rc=0** (the first attempt died with rc=137; the second one, with the dependencies compiled, finished in 4m 56s) |
| `cargo test --lib --tests` of `rust-core` | the link of the library does not fit in the memory of the sandbox (the same harness compiled the bank alone: 39/39) |
| The compile with `--features ssh` | the feature pulls `russh` (the lane of the upgrade) |
| The clippy of `--all-targets` of the WHOLE crate | the whole crate is needed (the three modules alone are clean with `-D warnings`) |
| The end-to-end of the SSH protocol | it needs a real `ssh` client against the real server |
| The bank inside `rust-core/tests/` | it needs the link of the library (the same harness compiled it alone) |

---

## 5. What I deliberately did NOT do, and why

1. **I did not touch `sshd.rs`.** The ownership boundary: another lane is
   upgrading @BT+russh` 0.49 -> >= 0.65 inside that file. Every hook line
   is written down (section 3) with its context, so it can be applied after
   that upgrade lands. The modules of this lane are therefore **not called by
   anybody yet**: the hardened server only exists once the hooks are applied.
   That is the price of the boundary and it is paid on purpose (a merge
   conflict in the middle of a @BT+russh` upgrade is worse).
2. **I did not touch any workflow.** The other lane adds the CI job that
   compiles `--features ssh`. This lane adds no job: the bank runs in
   the existing blocking step (`cargo test --lib --tests` of
   `rust-core`) with no change in `crates/quality/src/steps.rs`.
3. **I did not add a dependency.** The modules use `sha2` and
   `serde_json` (already in the crate) and `std` only. The bank
   uses `ring` (already in the crate) to generate a real ed25519 key.
4. **I did not use `libc` (nor any `unsafe`) to enumerate the
   interfaces of the device.** The IPv4 of the device is resolved with the
   route table (a UDP socket that connects without sending a packet) and it
   can be pinned with `MEGADAEMON_SSH_LAN_IP`. The `unsafe`
   ratchet of the repository (`tools/unsafe-ceiling.tsv`) only goes
   DOWN, and a `getifaddrs` in a module that grants root is not worth
   the debt.
5. **I did not add a new audit file to the general daemon.** The trail of the
   recovery server is `state/ssh-audit.ndjson` (with the `sha16`
   and the redaction) and it never mixes with the general
   `state/ssh_audit.ndjson` of `sshd.rs`.
6. **I did not implement the tunnel itself.** The phone has no named tunnel
   with a TCP route and the quick tunnel cannot carry SSH. The channel
   REFUSES and documents the recipe instead of pretending (a recovery path
   that cannot work is worse than no recovery path).
7. **I did not delete the password support of `sshd.rs`.** The knob
   `MEGADAEMON_SSH_PASSWORD` and the method are still there until the
   hooks of section 3 are applied; the policy of this lane already refuses
   them, and the hook (2) removes the method from the `MethodSet`.
8. **I did not write the one-time token generator as a tool.** The token is
   generated on the device by the operator (a file in 0600 with a token and an
   expiry). A generator would be another binary in the bundle and the format
   is documented and trivial. What the hook must do: generate it when the
   tunnel channel is asked for, and never log it.
9. **I did not change the CLI of `sshd`** (the subcommand of the
   daemon). The knobs are the environment, like the rest of the daemon.

---

## 6. The files of this lane

| File | Lines | What |
|---|---|---|
| `rust-core/src/sshd_policy.rs` | 1,558 | the rules: the keys, the options, the allowlist, the bans, the sessions, the kill switch |
| `rust-core/src/sshd_channels.rs` | 399 | the channels: the plan, the IPv4 of the device, the tunnel and the refusal of the quick tunnel |
| `rust-core/src/sshd_audit.rs` | 400 | the trail: the NDJSON, the `sha16` and the redaction |
| `rust-core/tests/sshd_recovery_banco.rs` | 1,010 | the bank: 39 tests |
| `docs/SSH-RECOVERY.md` | 440 | the contract (the threat model, the matrix, the tag syntax, the recipe of the tunnel, the checklist) |
| `rust-core/src/lib.rs` | +8 | the declaration of the three modules (the `higiene` gate needs it) |

The patch: `git diff 641649d7 HEAD` (4,217 lines added, 7 files).
