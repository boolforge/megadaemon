# The SSH recovery server

> The native SSH server of MegaDaemon is the emergency door of the phone: it
> grants **root**. This document is the contract of that door: the channels it
> opens, the rules it applies, the audit it writes and the measured limits it
> refuses to cross.
>
> The code is in three new modules of `rust-core`:
> `sshd_policy.rs` (the rules), `sshd_channels.rs` (the channels)
> and `sshd_audit.rs` (the trail). The bank that proves them is
> `rust-core/tests/sshd_recovery_banco.rs`.

---

## 1. The summary

| What | How |
|---|---|
| The key that opens the door | an `ssh-ed25519` user key, and only that |
| The password | never accepted (the method is not even offered) |
| The keyboard-interactive | never accepted (the method is not even offered) |
| The root shell | only for the keys tagged `recovery` |
| Every other key | a read-only allowlist of commands |
| The forwarding | ports, agent and X11: never |
| The SFTP | off unless `MEGADAEMON_SSH_SFTP=1` |
| The unauthenticated connections | 3 at the same time |
| The failures | 5 per peer in 10 minutes and the peer is banned |
| The ban | 30 minutes, and twice as long for every repeat |
| The ban list | on the disk: it survives a restart |
| The sessions | 2 at the same time, 15 minutes of silence, 2 hours of life |
| The audit | one NDJSON line per attempt and per command |
| The key in the audit | the `sha16` (16 hex characters), never the material |
| The secrets in the audit | redacted before they are written |
| The kill switch | `MEGADAEMON_SSH=0` closes everything |
| The default posture | the loopback channel and nothing else |

---

## 2. The threat model

The server hands out a **root shell on a phone that is usually in the pocket
of somebody**. The adversary is anybody who can reach the port.

1. **The network.** The phone is behind a NAT most of the time, but the
   local network (a hotel, an office, a coffee shop) is not a trusted place,
   and the tunnel puts the port on the public internet.
2. **The credentials.** A password can be phished, typed in a wrong window
   and reused. A key cannot be typed by accident.
3. **The privilege.** The commands of the interpreter run as root: `exec`
   is a root shell. A mistake in the policy is a compromise of the device.
4. **The operator.** The person who recovers the phone needs a door that is
   easy to open once, and closed the rest of the time.
5. **The log.** The audit says who entered. A log full of secrets is a second
   leak: it is written to a file that anybody with root can read.

The posture is therefore: **closed by default, one key, no password, no
forwarding, no wildcard bind, a short leash on the sessions and a trail that
can be read**.

What is NOT in the model: the adversary with root on the device (nothing
protects against that), and the operator with the private key (the private
key is the credential).

---

## 3. The channels

Each channel is switchable on its own and each one has its own posture.

| Channel | Default | Knob | What it needs | What it binds |
|---|---|---|---|---|
| `loopback` | **ON** | (none) | nothing: it is the local emergency path (the one-liner and the daemon) | `127.0.0.1:2222` |
| `lan` | OFF | `MEGADAEMON_SSH_LAN=1` | the IPv4 of the device (or `MEGADAEMON_SSH_LAN_IP` pinned) | `<device-ip>:2222` |
| `tunnel` | OFF | `MEGADAEMON_SSH_TUNNEL=1` | a **named** tunnel with a TCP route **and** a one-time token generated on the device | `127.0.0.1:<local_port>` (2223 by default) |

The rules of the matrix:

* The **wildcard is never bound** unless the LAN channel is explicitly
  enabled, and even then the LAN channel binds the address of the device and
  not `0.0.0.0` (`sshd_channels::bind_is_allowed`).
* The **kill switch** (`MEGADAEMON_SSH=0`) closes every channel, including
  the loopback one.
* The **tunnel channel** needs two things at the same time: the knob and the
  one-time token, and the tunnel must be able to carry a raw TCP stream
  (section 8). If the tunnel cannot, the channel stays OFF and says why.
* The **local port of the tunnel** must not be the port of the loopback
  channel (they would fight for the same socket): the tunnel uses 2223 unless
  the descriptor says another one.

---

## 4. The knobs

| Variable | Default | Effect |
|---|---|---|
| `MEGADAEMON_SSH` | (on) | `0`/`off`/`false`/`no` closes everything |
| `MEGADAEMON_SSH_LAN` | (off) | `1` opens the LAN channel |
| `MEGADAEMON_SSH_TUNNEL` | (off) | `1` asks for the tunnel channel (it still needs the token and a TCP tunnel) |
| `MEGADAEMON_SSH_SFTP` | (off) | `1` enables the SFTP subsystem |
| `MEGADAEMON_SSH_PORT` | `2222` | the port of the loopback and LAN channels |
| `MEGADAEMON_SSH_LAN_IP` | (auto) | pins the IPv4 of the LAN channel |

The knobs of the LAN and the tunnel are read as "yes" only when they say
`1`/`on`/`true`/`yes`. Any other value (including a
typo) leaves the channel OFF: a mistyped knob must not open a root shell.

**The default posture with no configuration at all is the safe one**: the
loopback channel and nothing else.

---

## 5. The keys

### 5.1 The file

`authorized_keys` lives in the state directory of the daemon
(`state/authorized_keys`). The server REFUSES TO START when it is:

* **missing** (there is nobody to let in),
* a **symbolic link** (the real file could be anywhere),
* **readable by the group or by the others** (the mode must not have any bit
  of `077`; `0600` is the reference),
* **owned by somebody else** (it must belong to root).

The check is fail closed: the server does not start, it does not start "with a
warning".

The **host key** (`state/ssh_host_ed25519`) is generated on the first boot
in 0600 and it is never in an argument nor in a log. It does not have to exist
when the server starts (the first boot creates it), but when it exists it must
be private: a host key that the world can read is refused, exactly like the
authorized keys.

### 5.2 The types

Only `ssh-ed25519` is accepted. An RSA, an ECDSA or a DSA line is
REFUSED (and the reason is visible in the status of the server). The blob is
checked too: it must really be the wire form of an ed25519 public key (a
string `ssh-ed25519` and a string of 32 bytes), not a base64 blob of
the right size.

### 5.3 The options (the tag syntax)

The syntax is the one of OpenSSH, restricted to what this server understands:

```text
options := option ("," option)*
option  := "recovery" | "restrict"
         | "no-port-forwarding" | "no-agent-forwarding"
         | "no-X11-forwarding" | "no-sftp"
```

* `recovery`: the key opens the **root shell** (the whole grammar of
  the interpreter, including `exec`).
* `restrict`: the key is restricted (that is the default anyway).
* `no-port-forwarding`, `no-agent-forwarding`, `no-X11-forwarding`
  and `no-sftp`: the key may not use that feature. They are the default
  for **every** key; they are accepted so that a file written by another tool
  keeps working.

An option that this server does not understand makes the **whole line
refused**, not ignored: a silent ignore is how a key that believes it has a
restriction ends up without it.

A line looks like this:

```text
recovery,no-port-forwarding ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA... operator@pc
```

(the first field is the options only when it is not a key type; that is the
rule of OpenSSH and this server keeps it).

### 5.4 The allowlist of a restricted key

| Command | Restricted key |
|---|---|
| `help`, `status`, `health`, `metrics` | yes |
| `search <text>`, `list [service]` | yes |
| `apk list` | yes |
| `repos status` | yes |
| `tasks list`, `tasks stats` | yes |
| `alerts list`, `alerts status` | yes |
| `quit`, `exit` | yes |
| `exec`, `sync`, `overview` | **no** (they need the `recovery` tag) |
| `apk analyze`, `repos plan`, any other subcommand | **no** |

---

## 6. The rules and the test that proves each one

| Rule | The test of the bank |
|---|---|
| The password is refused | `the_password_is_always_refused` |
| The keyboard-interactive is refused | `the_keyboard_interactive_is_always_refused` |
| A valid ed25519 key enters | `a_valid_ed25519_key_is_accepted` |
| A key that is not authorized does not | `a_key_that_is_not_authorized_is_refused` |
| Only ed25519 | `only_ed25519_keys_are_accepted` |
| An unknown option refuses the line | `an_unknown_option_makes_the_line_refused` |
| The tag is the only way to the root | `the_recovery_tag_is_the_only_way_to_the_root_shell` |
| A readable keys file stops the server | `the_server_refuses_to_start_with_a_world_readable_authorized_keys` |
| A missing keys file stops the server | `the_server_refuses_to_start_without_the_authorized_keys` |
| A keys file of another user stops the server | `the_server_refuses_to_start_with_a_keys_file_of_another_user` |
| A readable host key stops the server | `the_server_refuses_to_start_with_a_readable_host_key` |
| Five failures ban the peer | `the_rate_limit_trips_after_five_failures` |
| A banned peer is refused | `a_banned_peer_is_refused` |
| The ban grows with the strikes | `the_ban_grows_with_the_strikes` |
| The ban survives a restart | `the_ban_list_survives_a_restart` |
| Three unauthenticated connections | `only_three_unauthenticated_connections_are_accepted` |
| Two sessions | `only_two_sessions_are_accepted` |
| A restricted key cannot run `exec` | `a_restricted_key_cannot_run_a_forbidden_command` |
| A restricted key can read | `a_restricted_key_can_run_the_read_only_commands` |
| The dangerous subcommands are refused | `a_restricted_key_cannot_run_the_dangerous_subcommands` |
| A recovery key can do everything | `a_recovery_key_can_run_the_whole_grammar` |
| The forwarding is refused | `the_forwarding_is_refused` |
| Every key carries the restrictions | `every_key_carries_the_restrictions` |
| A connection that disappears frees its slot | `a_connection_that_disappears_does_not_eat_the_slots` |
| The counters never wrap | `the_counters_never_wrap` |
| The audit carries the `sha16` and no secret | `the_audit_carries_the_sha16_and_no_secret` |
| The audit never writes key material | `the_audit_never_writes_key_material` |
| The audit file is private | `the_audit_file_is_private` |
| The redaction covers the obvious secrets | `the_redaction_covers_the_obvious_secrets` |
| The kill switch closes everything | `the_kill_switch_closes_everything` |
| The default is the loopback only | `the_default_posture_is_the_loopback_only` |
| The loopback is the only channel that is on | `the_loopback_channel_is_the_only_one_that_is_on_by_default` |
| The LAN needs its knob and an address | `the_lan_channel_needs_its_knob_and_an_address` |
| The wildcard is never bound | `the_wildcard_is_never_bound_without_the_lan_channel` |
| The quick tunnel is refused | `the_tunnel_channel_refuses_the_quick_tunnel` |
| The tunnel needs a named tunnel and a token | `the_tunnel_channel_needs_a_named_tunnel_and_its_token` |
| The token is used once | `the_one_time_token_of_the_tunnel_is_used_once` |
| An expired token is refused | `an_expired_token_is_refused` |

---

## 7. The audit

The file is `state/ssh-audit.ndjson` (mode 0600, one NDJSON line per
event). It is NOT the file of the general daemon (`state/ssh_audit.ndjson`):
the two never mix.

```json
{"ts":1796683000,"event":"connection","channel":"loopback","peer":"127.0.0.1:51000","result":"reject","reason":"password_not_allowed"}
{"ts":1796683010,"event":"connection","channel":"lan","peer":"192.168.1.20:51002","result":"accept","key_sha16":"145c99938ee89116","user":"root"}
{"ts":1796683020,"event":"command","channel":"lan","peer":"192.168.1.20:51002","result":"allow","key_sha16":"145c99938ee89116","command":"exec ls -la /data"}
```

* `key_sha16` is the **first 16 hexadecimal characters of the SHA-256 of
  the public key blob**. The material of the key never reaches the file (not
  the private key, not the public key line, not a signature).
* The `command` is **redacted before it is written**: an assignment with
  a secret name (`password=`, `token=`, `Authorization:`,
  `Bearer ...`), a private key block, a known shape of a token
  (`ghp_`, `sk-`, `ya29.`, `GOCSPX-`, ...) and any
  long opaque run become `[redacted]`. A path is not a secret and stays.

---

## 8. The tunnel: the measured constraint

**MEASURED (2026-12-07, `state/channel.json`): the public URL of the phone
is a cloudflared QUICK tunnel** (`https://mag-stage-incredible-marijuana.trycloudflare.com`).

A quick tunnel proxies HTTP and HTTPS. It **cannot carry a raw TCP stream**,
so it cannot carry SSH. There is no flag, no header and no trick that turns a
quick tunnel into an SSH transport.

Therefore the tunnel channel of this server **refuses to open** while the only
tunnel of the device is the quick one, and it says so:

> the public URL of the phone is a cloudflared QUICK tunnel (HTTP only) and a
> quick tunnel cannot carry a raw TCP stream, so it cannot carry SSH: a NAMED
> tunnel with a TCP route is required ...

A recovery path that cannot work is worse than no recovery path: the operator
would believe it is covered.

### What would be required

1. A **named** tunnel (not a quick one):
   `cloudflared tunnel create megadaemon-recovery`
2. A **TCP route** for it:
   `cloudflared tunnel route tcp megadaemon-recovery --hostname ssh.example.com`
3. An **ingress rule with a TCP service** in `~/.cloudflared/config.yml`:
   ```yaml
   tunnel: megadaemon-recovery
   ingress:
     - hostname: ssh.example.com
       service: ssh://localhost:2223
   ```
4. The **named tunnel running on the device** with its `credentials-file`.
5. The device describing the tunnel in `state/ssh-tunnel.json`:
   ```json
   {"kind":"cloudflared-named-tcp","endpoint":"ssh.example.com:22","local_port":2223,"expires_ts":1799999999}
   ```
   (the kinds that carry a TCP stream are `cloudflared-named-tcp`,
   `wireguard` and `direct-tcp`; the kinds `quick` and
   `cloudflared-quick` are refused by name.)
6. The **one-time recovery token** generated on the device
   (`state/ssh-recovery-token`, mode 0600, owned by root):
   ```text
   token=<40 hexadecimal characters>
   expires=<unix timestamp>
   ```
   The client presents it as the **user name**:
   `ssh -p 2223 recovery-<token>@ssh.example.com`.
   The token is **used once**: it is deleted when it is accepted.

---

## 9. The hook lines for `sshd.rs`

The new modules are in place, but `sshd.rs` has to call them. The lines
below are the ones to add (with the context of the current file). They are
NOT applied in this branch: another lane is upgrading @BT+russh` inside
that file.

```text
// (1) in the module ssh_impl: the modules of the policy
use crate::sshd_channels;
use crate::sshd_policy::{AuthMethod, AuthOutcome, CommandDecision, Guard, Role};

// (2) in SshHandler: the guard and the IP of the peer
pub struct SshHandler {
    peer: String,
    peer_ip: String,
    guard: std::sync::Arc<Guard>,
    role: Role,
    sha16: String,
    ...
}

// (3) in SshHandler::new: the peer IP and the guard
pub fn new(peer_addr: Option<SocketAddr>, guard: std::sync::Arc<Guard>) -> Self {
    let peer_ip = peer_addr.map(|p| p.ip().to_string()).unwrap_or_default();
    ...
}

// (4) in build_config: NEVER the password, and the idle timeout of 15 minutes
let methods = russh::MethodSet::PUBLICKEY;   // the password is gone
Config {
    methods,
    inactivity_timeout: Some(crate::sshd_policy::IDLE_TIMEOUT),
    ...
}

// (5) in auth_publickey: the policy decides (and it records the identity)
let line = public_key.to_openssh().unwrap_or_default();
match self.guard.authorize_key_line(&self.peer_ip, user, &line) {
    AuthOutcome::Accept { role, sha16 } => { self.role = role; self.sha16 = sha16; Ok(Auth::Accept) }
    AuthOutcome::Reject { reason } => { audit(reason); Ok(Auth::Reject { proceed_with_methods: None }) }
}

// (6) in auth_password and in auth_keyboard_interactive: always refuse
let _ = self.guard.method_decision(AuthMethod::Password);   // -> Err(PasswordNotAllowed)
Ok(Auth::Reject { proceed_with_methods: None })

// (7) in auth_succeeded: the session slot and the audit with the sha16
self.guard.auth_success()?;      // -> Err(TooManySessions) when the cap is reached
audit_event("connect", &self.peer, json!({"user": self.user, "key_sha16": self.sha16}));

// (8) in shell_request and in exec_request: the allowlist of the role
match self.guard.check_command(self.role, &line) {
    CommandDecision::Allow => { ... }
    CommandDecision::Deny { reason } => { deny(reason); }
}

// (9) in run: the channel plan (never 0.0.0.0), the kill switch and the guard
let policy = SshPolicy::from_env();
let plan = sshd_channels::plan(&policy, &state_dir, device_ip, now);
let guard = Arc::new(Guard::new(policy, &state_dir)?);   // it fails closed
for channel in plan.iter().filter(|c| c.enabled) { bind(channel.bind, channel.port) }

// (10) in run: the limits of the connections
guard.open_connection(&peer_ip)?;              // the bans and the 3 unauthenticated
// (the forwarding needs no code: russh refuses channel_open_direct_tcpip
//  with the default Ok(false) in every version)
```

The forwarding is refused by the engine itself
(`channel_open_direct_tcpip` returns `Ok(false)` by default in
@BT+russh` 0.49 and in 0.66), and the SFTP subsystem is only opened when
`MEGADAEMON_SSH_SFTP=1`.

---

## 10. The device checklist

The exact commands and their expected output (the phone runs as root):

```sh
# 1. the server is off by default (the loopback only)
MEGADAEMON_SSH=0 megadaemon-core sshd 2222
# expected: "the SSH server is disabled (MEGADAEMON_SSH=0)"

# 2. the keys file is private
install -m 600 -o root -g root /data/adb/megadaemon/state/authorized_keys
ls -l /data/adb/megadaemon/state/authorized_keys
# expected: -rw------- 1 root root ... authorized_keys

# 3. the host key is generated on the first boot, in 0600
ls -l /data/adb/megadaemon/state/ssh_host_ed25519
# expected: -rw------- 1 root root ... ssh_host_ed25519

# 4. the client verifies the fingerprint of the host
ssh-keygen -lf /data/adb/megadaemon/state/ssh_host_ed25519.pub
# expected: 256 SHA256:... root@phone (ED25519)

# 5. the loopback channel answers and the password does not
ssh -p 2222 -o PreferredAuthentications=password operator@127.0.0.1
# expected: "Permission denied (publickey)"
ssh -p 2222 operator@127.0.0.1
# expected: the banner of the interpreter and the prompt

# 6. the audit is written, with the sha16 and without secrets
tail -n 5 /data/adb/megadaemon/state/ssh-audit.ndjson
# expected: one line per event, "key_sha16":"...", no secret

# 7. the LAN channel is off until it is asked for
MEGADAEMON_SSH_LAN=1 megadaemon-core sshd 2222
# expected: it binds <device-ip>:2222 (never 0.0.0.0)

# 8. the tunnel channel refuses the quick tunnel
MEGADAEMON_SSH_TUNNEL=1 megadaemon-core sshd 2222
# expected: "the tunnel channel is off: the public URL of the phone is a
# cloudflared QUICK tunnel (HTTP only) ..."
```

---

## 11. What only the CI can verify

| Check | Why it needs the CI |
|---|---|
| `cargo check --lib` of `rust-core` | the crate does not fit in the memory of the sandbox (the OOM killer) |
| `cargo test --lib --tests` of `rust-core` | the same: the link of the library does not fit |
| The compile with `--features ssh` | the feature pulls @BT+russh` (the other lane) |
| The clippy of `--all-targets` | the whole crate is needed |
| The end-to-end of the SSH protocol | it needs a real `ssh` client against the real server |

The bank itself (`rust-core/tests/sshd_recovery_banco.rs`) only needs the
three modules, `sha2`, `serde_json` and `ring`: it runs in
seconds when it is compiled alone (that is how it was measured here).
