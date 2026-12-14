//! The bank of the SSH recovery server: the rules that guard a server that
//! grants ROOT.
//!
//! MEASURED 2026-12-07: the SSH server of the daemon accepted a password
//! (`MEGADAEMON_SSH_PASSWORD`), it took up to 8 sessions, it had no
//! limit of unauthenticated connections, it did not ban anybody and its
//! `authorized_keys` was read without checking its permissions. This bank
//! is what says that the hardened server does what it says.
//!
//! It uses no network and no device: the keys are generated in memory with
//! `ring` and the state directory is a temporary one.

use megadaemon_core::sshd_audit::{redact, sha16, Audit, Event};
use megadaemon_core::sshd_channels::{self, Channel};
use megadaemon_core::sshd_policy::{
    authorized_key_line, check_command, check_key_file, ed25519_blob, AuthMethod, AuthOutcome,
    CommandDecision, Guard, KeyLine, Role, SshPolicy, BANS_FILE,
};
use std::path::{Path, PathBuf};

/// A temporary state directory (one per test).
struct Lab {
    root: PathBuf,
    state: PathBuf,
}

impl Lab {
    /// A lab with an empty state directory.
    fn new(name: &str) -> Lab {
        let root =
            std::env::temp_dir().join(format!("md-ssh-banco-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&root);
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("the state directory must be creatable");
        Lab { root, state }
    }

    /// Writes the authorized keys file with a mode.
    fn write_keys(&self, lines: &[&str], mode: u32) {
        let path = self.state.join("authorized_keys");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }
        let mut file = opts.open(&path).expect("the keys file must be writable");
        use std::io::Write;
        for line in lines {
            writeln!(file, "{}", line).expect("the keys file must be writable");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
        }
    }

    /// Writes a file with a mode.
    fn write_file(&self, name: &str, text: &str, mode: u32) {
        let path = self.state.join(name);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }
        let mut file = opts.open(&path).expect("the file must be writable");
        use std::io::Write;
        write!(file, "{}", text).expect("the file must be writable");
    }

    /// The guard of the lab (the owner of the keys file is the process, which
    /// is root in the phone and in this sandbox, and the runner of the CI in
    /// the hosted runners).
    fn guard(&self) -> Guard {
        self.guard_with(SshPolicy::default())
    }

    /// The guard of the lab with a policy.
    fn guard_with(&self, policy: SshPolicy) -> Guard {
        let uid = current_uid();
        let built = if uid == 0 {
            Guard::new(policy, &self.state)
        } else {
            Guard::with_owner_uid(policy, &self.state, uid)
        };
        built.expect("the guard must be built")
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The uid of the process (root in the sandbox and in the phone).
fn current_uid() -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata("/proc/self") {
            return meta.uid();
        }
    }
    0
}

/// A new ed25519 key: the raw public key and its wire blob.
fn new_ed25519() -> (Vec<u8>, Vec<u8>) {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 =
        ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("the key must be generated");
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .expect("the key must be readable");
    use ring::signature::KeyPair;
    let public = pair.public_key().as_ref().to_vec();
    let blob = ed25519_blob(&public).expect("the blob must be built");
    (public, blob)
}

/// A lab with one authorized key (the options are the ones of the line).
fn lab_with_key(name: &str, options: &str) -> (Lab, Vec<u8>) {
    let lab = Lab::new(name);
    let (public, blob) = new_ed25519();
    let line = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    let line = if options.is_empty() {
        line
    } else {
        // The format of OpenSSH: the options are a field of their own and the
        // key type is the next one.
        format!("{} {}", options, line)
    };
    lab.write_keys(&[&line], 0o600);
    (lab, blob)
}

// ------------------------------------------------------------------------ //
// The authentication
// ------------------------------------------------------------------------ //

#[test]
fn the_password_is_always_refused() {
    let (lab, _blob) = lab_with_key("password", "");
    let guard = lab.guard();
    assert_eq!(
        guard.method_decision(AuthMethod::Password),
        Err(megadaemon_core::sshd_policy::RejectReason::PasswordNotAllowed)
    );
    assert_eq!(
        guard.auth_methods(),
        vec!["publickey"],
        "the only method offered must be the public key"
    );
}

#[test]
fn the_keyboard_interactive_is_always_refused() {
    let (lab, _blob) = lab_with_key("kbd", "");
    let guard = lab.guard();
    assert_eq!(
        guard.method_decision(AuthMethod::KeyboardInteractive),
        Err(megadaemon_core::sshd_policy::RejectReason::KeyboardInteractiveNotAllowed)
    );
}

#[test]
fn a_valid_ed25519_key_is_accepted() {
    let (lab, blob) = lab_with_key("valid", "");
    let guard = lab.guard();
    match guard.authorize_key("127.0.0.1", "root", &blob) {
        AuthOutcome::Accept { role, sha16 } => {
            assert_eq!(
                role,
                Role::Restricted,
                "a key without the tag is restricted"
            );
            assert_eq!(sha16.len(), 16, "the identity must be a sha16");
            assert_eq!(sha16, sha16_of(&blob));
        }
        AuthOutcome::Reject { reason } => panic!("the key must be accepted: {:?}", reason),
    }
}

#[test]
fn a_key_that_is_not_authorized_is_refused() {
    let (lab, _blob) = lab_with_key("unknown", "");
    let guard = lab.guard();
    let (_other_public, other_blob) = new_ed25519();
    match guard.authorize_key("127.0.0.1", "root", &other_blob) {
        AuthOutcome::Accept { .. } => panic!("a key that is not authorized must be refused"),
        AuthOutcome::Reject { reason } => {
            assert_eq!(
                reason,
                megadaemon_core::sshd_policy::RejectReason::UnknownKey
            );
        }
    }
}

#[test]
fn only_ed25519_keys_are_accepted() {
    let lab = Lab::new("types");
    let (public, _blob) = new_ed25519();
    let good = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    let rsa = good.replace("ssh-ed25519", "ssh-rsa");
    lab.write_keys(&[&rsa], 0o600);
    let state = check_key_file(&lab.state.join("authorized_keys"));
    assert!(state.is_ok(), "the file itself is fine: {:?}", state);
    let lines = megadaemon_core::sshd_policy::parse_authorized_keys(&format!("{}\n", rsa));
    assert_eq!(lines.len(), 1);
    match &lines[0] {
        KeyLine::Refused { reason } => {
            assert!(
                reason.starts_with("unsupported_key_type"),
                "the reason must name the type: {}",
                reason
            );
        }
        other => panic!("an rsa key must be refused: {:?}", other),
    }
}

#[test]
fn an_unknown_option_makes_the_line_refused() {
    let lab = Lab::new("options");
    let (public, _blob) = new_ed25519();
    let good = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    let line = format!("no-such-option {}", good);
    lab.write_keys(&[&line], 0o600);
    let lines = megadaemon_core::sshd_policy::parse_authorized_keys(&format!("{}\n", line));
    match &lines[0] {
        KeyLine::Refused { reason } => {
            assert!(
                reason.starts_with("unknown_option"),
                "the reason must name the option: {}",
                reason
            );
        }
        other => panic!("an unknown option must be refused: {:?}", other),
    }
}

#[test]
fn the_recovery_tag_is_the_only_way_to_the_root_shell() {
    let (lab, blob) = lab_with_key("recovery", "recovery");
    let guard = lab.guard();
    match guard.authorize_key("127.0.0.1", "root", &blob) {
        AuthOutcome::Accept { role, .. } => assert_eq!(role, Role::Recovery),
        AuthOutcome::Reject { reason } => panic!("the key must be accepted: {:?}", reason),
    }
}

// ------------------------------------------------------------------------ //
// The permissions of the authorized keys
// ------------------------------------------------------------------------ //

#[test]
fn the_server_refuses_to_start_with_a_world_readable_authorized_keys() {
    let lab = Lab::new("permissive");
    let (public, _blob) = new_ed25519();
    let line = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    lab.write_keys(&[&line], 0o644);
    let policy = SshPolicy::default();
    let built = if current_uid() == 0 {
        Guard::new(policy, &lab.state)
    } else {
        Guard::with_owner_uid(policy, &lab.state, current_uid())
    };
    let error = match built {
        Ok(_) => panic!("the server must refuse to start with a readable keys file"),
        Err(e) => e,
    };
    assert_eq!(
        error.code(),
        "authorized_keys_is_readable_by_others",
        "the reason must be the mode: {}",
        error.message()
    );
    assert!(
        error.message().contains("0600"),
        "the message must say what the mode must be: {}",
        error.message()
    );
}

#[test]
fn the_server_refuses_to_start_without_the_authorized_keys() {
    let lab = Lab::new("missing");
    let policy = SshPolicy::default();
    let built = if current_uid() == 0 {
        Guard::new(policy, &lab.state)
    } else {
        Guard::with_owner_uid(policy, &lab.state, current_uid())
    };
    let error = match built {
        Ok(_) => panic!("the server must refuse to start without the keys file"),
        Err(e) => e,
    };
    assert_eq!(error.code(), "authorized_keys_missing");
}

#[test]
fn the_server_refuses_to_start_with_a_keys_file_of_another_user() {
    if current_uid() != 0 {
        // The hosted runners of the CI do not run as root: the rule of the
        // owner cannot be exercised there (the mode rule is exercised above).
        return;
    }
    let lab = Lab::new("owner");
    let (public, _blob) = new_ed25519();
    let line = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    lab.write_keys(&[&line], 0o600);
    let path = lab.state.join("authorized_keys");
    std::os::unix::fs::chown(&path, Some(1000), Some(1000)).expect("the chown must work as root");
    let error = match Guard::new(SshPolicy::default(), &lab.state) {
        Ok(_) => panic!("the server must refuse to start with a keys file of another user"),
        Err(e) => e,
    };
    assert_eq!(error.code(), "authorized_keys_is_not_owned_by_root");
}

#[test]
fn the_server_refuses_to_start_with_a_readable_host_key() {
    let lab = Lab::new("host-key");
    let (public, _blob) = new_ed25519();
    let line = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    lab.write_keys(&[&line], 0o600);
    // The host key does not have to exist (it is generated on the first boot),
    // but when it exists it must be private.
    lab.write_file("ssh_host_ed25519", "a private key", 0o644);
    let policy = SshPolicy::default();
    let built = if current_uid() == 0 {
        Guard::new(policy, &lab.state)
    } else {
        Guard::with_owner_uid(policy, &lab.state, current_uid())
    };
    let error = match built {
        Ok(_) => panic!("the server must refuse to start with a readable host key"),
        Err(e) => e,
    };
    assert_eq!(error.code(), "host_key_is_readable_by_others");
}

// ------------------------------------------------------------------------ //
// The rate limit and the bans
// ------------------------------------------------------------------------ //

#[test]
fn the_rate_limit_trips_after_five_failures() {
    let (lab, _blob) = lab_with_key("rate", "");
    let guard = lab.guard();
    for i in 0..4 {
        assert!(
            guard.auth_failure("10.0.0.9").is_none(),
            "the failure {} must not ban yet",
            i + 1
        );
    }
    let ban = guard
        .auth_failure("10.0.0.9")
        .expect("the fifth failure must ban the peer");
    assert_eq!(ban.peer, "10.0.0.9");
    assert_eq!(ban.strikes, 1);
    // The clock can tick between the ban and the measurement: the tolerance
    // is two seconds, not zero.
    let duration = ban.until.saturating_sub(current_now());
    assert!(
        (30 * 60 - 2..=30 * 60 + 2).contains(&duration),
        "the first ban must last 30 minutes: {}",
        duration
    );
}

#[test]
fn a_banned_peer_is_refused() {
    let (lab, _blob) = lab_with_key("banned", "");
    let guard = lab.guard();
    for _ in 0..5 {
        let _ = guard.auth_failure("10.0.0.9");
    }
    assert!(
        guard.ban_of("10.0.0.9", current_now()).is_some(),
        "the peer must be banned"
    );
    assert_eq!(
        guard.open_connection("10.0.0.9"),
        Err(megadaemon_core::sshd_policy::RejectReason::PeerBanned)
    );
    match guard.authorize_key("10.0.0.9", "root", &new_ed25519().1) {
        AuthOutcome::Reject { reason } => {
            assert_eq!(
                reason,
                megadaemon_core::sshd_policy::RejectReason::PeerBanned
            )
        }
        other => panic!("a banned peer must be refused: {:?}", other),
    }
}

#[test]
fn the_ban_grows_with_the_strikes() {
    let (lab, _blob) = lab_with_key("backoff", "");
    let guard = lab.guard();
    let first = {
        for _ in 0..5 {
            let _ = guard.auth_failure("10.0.0.9");
        }
        guard
            .ban_of("10.0.0.9", current_now())
            .expect("the first ban")
    };
    let second = {
        for _ in 0..5 {
            let _ = guard.auth_failure("10.0.0.9");
        }
        guard
            .ban_of("10.0.0.9", current_now())
            .expect("the second ban")
    };
    assert_eq!(second.strikes, 2);
    // The second ban lasts twice as long (the tolerance is the clock).
    let first_duration = first.until.saturating_sub(current_now());
    let second_duration = second.until.saturating_sub(current_now());
    assert!(
        (30 * 60 - 2..=30 * 60 + 2).contains(&first_duration),
        "the first ban must last 30 minutes: {}",
        first_duration
    );
    assert!(
        (60 * 60 - 2..=60 * 60 + 2).contains(&second_duration),
        "the second ban must last 60 minutes: {}",
        second_duration
    );
}

#[test]
fn the_ban_list_survives_a_restart() {
    let (lab, _blob) = lab_with_key("restart", "");
    {
        let guard = lab.guard();
        for _ in 0..5 {
            let _ = guard.auth_failure("10.0.0.9");
        }
    }
    assert!(
        lab.state.join(BANS_FILE).exists(),
        "the ban list must be written to the state directory"
    );
    // A new guard (the server restarts) reads the bans from the disk.
    let guard = lab.guard();
    assert!(
        guard.ban_of("10.0.0.9", current_now()).is_some(),
        "the ban must survive the restart"
    );
    assert_eq!(
        guard.open_connection("10.0.0.9"),
        Err(megadaemon_core::sshd_policy::RejectReason::PeerBanned)
    );
}

#[test]
fn only_three_unauthenticated_connections_are_accepted() {
    let (lab, _blob) = lab_with_key("unauth", "");
    let guard = lab.guard();
    assert!(guard.open_connection("10.0.0.1").is_ok());
    assert!(guard.open_connection("10.0.0.2").is_ok());
    assert!(guard.open_connection("10.0.0.3").is_ok());
    assert_eq!(
        guard.open_connection("10.0.0.4"),
        Err(megadaemon_core::sshd_policy::RejectReason::TooManyUnauthenticated)
    );
}

#[test]
fn a_connection_that_disappears_does_not_eat_the_slots() {
    let (lab, _blob) = lab_with_key("leak", "");
    let guard = lab.guard();
    for _ in 0..3 {
        assert!(guard.open_connection("10.0.0.1").is_ok());
        guard.connection_closed();
    }
    assert_eq!(guard.unauthenticated(), 0);
    assert!(
        guard.open_connection("10.0.0.4").is_ok(),
        "the slots must be free again"
    );
}

#[test]
fn the_counters_never_wrap() {
    let (lab, _blob) = lab_with_key("wrap", "");
    let guard = lab.guard();
    // A failure without an open connection must not wrap the counter.
    let _ = guard.auth_failure("10.0.0.1");
    assert_eq!(guard.unauthenticated(), 0);
    assert!(guard.open_connection("10.0.0.2").is_ok());
    assert_eq!(guard.unauthenticated(), 1);
}

#[test]
fn only_two_sessions_are_accepted() {
    let (lab, _blob) = lab_with_key("sessions", "");
    let guard = lab.guard();
    assert!(guard.open_connection("10.0.0.1").is_ok());
    assert!(guard.open_connection("10.0.0.2").is_ok());
    assert!(guard.auth_success().is_ok());
    assert!(guard.auth_success().is_ok());
    assert_eq!(
        guard.auth_success(),
        Err(megadaemon_core::sshd_policy::RejectReason::TooManySessions)
    );
    assert_eq!(guard.sessions(), 2);
    guard.session_close();
    assert_eq!(guard.sessions(), 1);
}

// ------------------------------------------------------------------------ //
// The commands
// ------------------------------------------------------------------------ //

#[test]
fn a_restricted_key_cannot_run_a_forbidden_command() {
    for line in ["exec rm -rf /", "exec ls", "sync all", "overview"] {
        match check_command(Role::Restricted, line) {
            CommandDecision::Allow => panic!("'{}' must not be allowed for a restricted key", line),
            CommandDecision::Deny { reason } => assert!(
                reason == "root_command_requires_the_recovery_tag",
                "the reason of '{}' must be the tag: {}",
                line,
                reason
            ),
        }
    }
}

#[test]
fn a_restricted_key_can_run_the_read_only_commands() {
    for line in [
        "help",
        "status",
        "health",
        "metrics",
        "search something",
        "list claude",
        "apk list",
        "repos status",
        "tasks list",
        "tasks stats",
        "alerts list",
        "alerts status",
        "quit",
    ] {
        assert_eq!(
            check_command(Role::Restricted, line),
            CommandDecision::Allow,
            "'{}' must be allowed for a restricted key",
            line
        );
    }
}

#[test]
fn a_restricted_key_cannot_run_the_dangerous_subcommands() {
    for line in ["apk analyze /data/x.apk", "repos plan", "tasks destroy"] {
        match check_command(Role::Restricted, line) {
            CommandDecision::Allow => panic!("'{}' must not be allowed for a restricted key", line),
            CommandDecision::Deny { reason } => assert!(
                reason == "subcommand_not_allowed" || reason == "command_not_in_the_allowlist",
                "the reason of '{}' must be the subcommand: {}",
                line,
                reason
            ),
        }
    }
}

#[test]
fn a_recovery_key_can_run_the_whole_grammar() {
    for line in ["exec ls -la /data", "sync all", "overview", "status"] {
        assert_eq!(
            check_command(Role::Recovery, line),
            CommandDecision::Allow,
            "'{}' must be allowed for a recovery key",
            line
        );
    }
}

#[test]
fn an_unknown_command_is_refused_for_everybody() {
    // The interpreter refuses it too, but the policy says it first.
    assert!(matches!(
        check_command(Role::Restricted, "rm -rf /"),
        CommandDecision::Deny { .. }
    ));
}

// ------------------------------------------------------------------------ //
// The forwarding
// ------------------------------------------------------------------------ //

#[test]
fn the_forwarding_is_refused() {
    let (lab, _blob) = lab_with_key("forward", "");
    let guard = lab.guard();
    assert!(
        !guard.forwarding_allowed(),
        "the forwarding of ports, of the agent and of X11 must be refused"
    );
    assert!(
        !guard.sftp_allowed(),
        "the SFTP subsystem is off by default"
    );
}

#[test]
fn every_key_carries_the_restrictions() {
    let lab = Lab::new("restrictions");
    let (public, _blob) = new_ed25519();
    let good = authorized_key_line(&public, "lab@megadaemon").expect("the line must be built");
    lab.write_keys(&[&good], 0o600);
    let guard = lab.guard();
    let keys = guard.authorized_keys();
    assert_eq!(keys.len(), 1);
    let options = keys[0].options;
    assert!(options.no_port_forwarding);
    assert!(options.no_agent_forwarding);
    assert!(options.no_x11_forwarding);
    assert!(!options.recovery);
}

// ------------------------------------------------------------------------ //
// The audit
// ------------------------------------------------------------------------ //

#[test]
fn the_audit_carries_the_sha16_and_no_secret() {
    let (lab, blob) = lab_with_key("audit", "");
    let audit = Audit::new(&lab.state);
    let identity = sha16(&blob);
    let event = Event::command(
        "loopback",
        "127.0.0.1:51000",
        "allow",
        "exec curl -H 'Authorization: Bearer sk-super-secret-value' https://example.com",
    )
    .with_key(&identity)
    .with_user("root");
    assert!(audit.record(&event), "the event must be written");
    let lines = audit.lines();
    assert_eq!(lines.len(), 1, "one line per event: {:?}", lines);
    let line = &lines[0];
    assert!(
        line.contains(&identity),
        "the line must carry the sha16: {}",
        line
    );
    assert!(
        !line.contains("sk-super-secret-value"),
        "the secret must not reach the audit: {}",
        line
    );
    assert!(
        !line.contains("Bearer sk-"),
        "the secret must not reach the audit: {}",
        line
    );
    assert!(line.contains("loopback"), "the line must carry the channel");
    assert!(line.contains("allow"), "the line must carry the result");
}

#[test]
fn the_audit_never_writes_key_material() {
    let (lab, blob) = lab_with_key("audit-key", "");
    let audit = Audit::new(&lab.state);
    let line_text = authorized_key_line(&blob[19..], "lab@megadaemon").unwrap_or_default();
    let event = Event::command(
        "loopback",
        "127.0.0.1:51000",
        "allow",
        &format!("echo {}", line_text),
    );
    assert!(audit.record(&event));
    let lines = audit.lines();
    assert!(
        !lines[0].contains("ssh-ed25519"),
        "the key material must not reach the audit: {}",
        lines[0]
    );
}

#[test]
fn the_audit_file_is_private() {
    let (lab, _blob) = lab_with_key("audit-mode", "");
    let audit = Audit::new(&lab.state);
    assert!(audit.record(&Event::connection("loopback", "127.0.0.1:51000", "accept")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(audit.path())
            .expect("the audit file must exist")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the audit must be private");
    }
}

#[test]
fn the_redaction_covers_the_obvious_secrets() {
    assert!(!redact("password=hunter2").contains("hunter2"));
    assert!(!redact("token=abcdefghijklmnopqrstuvwxyz").contains("abcdefghij"));
    assert!(!redact("Authorization: Bearer abcdefghijklmnop").contains("abcdefghij"));
    assert!(!redact("ghp_0123456789abcdefghijklmnop").contains("ghp_"));
    assert!(
        !redact(concat!("-----BEGIN ", "OPENSSH PRIVATE KEY-----")).contains("BEGIN OPENSSH"),
        "a private key must be cut as a whole"
    );
    assert!(
        redact("exec ls -la /data").contains("/data"),
        "a path is not a secret: {}",
        redact("exec ls -la /data")
    );
}

// ------------------------------------------------------------------------ //
// The kill switch
// ------------------------------------------------------------------------ //

#[test]
fn the_kill_switch_closes_everything() {
    let (lab, blob) = lab_with_key("kill", "");
    let policy = SshPolicy::from_env_with(|key| {
        if key == "MEGADAEMON_SSH" {
            Some("0".to_string())
        } else {
            None
        }
    });
    assert!(!policy.enabled, "the kill switch must disable the server");
    let guard = lab.guard_with(policy.clone());
    assert_eq!(
        guard.open_connection("127.0.0.1"),
        Err(megadaemon_core::sshd_policy::RejectReason::Disabled)
    );
    assert_eq!(
        guard.method_decision(AuthMethod::PublicKey),
        Err(megadaemon_core::sshd_policy::RejectReason::Disabled)
    );
    match guard.authorize_key("127.0.0.1", "root", &blob) {
        AuthOutcome::Reject { reason } => {
            assert_eq!(reason, megadaemon_core::sshd_policy::RejectReason::Disabled)
        }
        other => panic!("the kill switch must close the authentication: {:?}", other),
    }
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    assert!(
        plans.iter().all(|p| !p.enabled),
        "the kill switch must close every channel: {:?}",
        plans
    );
}

#[test]
fn the_default_posture_is_the_loopback_only() {
    let policy = SshPolicy::from_env_with(|_| None);
    assert!(
        policy.enabled,
        "without configuration the server serves the loopback"
    );
    assert!(!policy.lan, "the LAN channel must be off by default");
    assert!(!policy.tunnel, "the tunnel channel must be off by default");
    assert!(!policy.sftp, "the SFTP subsystem must be off by default");
    assert_eq!(policy.port, 2222);
}

// ------------------------------------------------------------------------ //
// The channels
// ------------------------------------------------------------------------ //

#[test]
fn the_loopback_channel_is_the_only_one_that_is_on_by_default() {
    let lab = Lab::new("channels");
    let policy = SshPolicy::default();
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    let loopback = plans
        .iter()
        .find(|p| p.channel == Channel::Loopback)
        .expect("the loopback channel must be in the plan");
    assert!(loopback.enabled);
    assert_eq!(loopback.bind, "127.0.0.1");
    assert_eq!(loopback.port, 2222);
    let lan = plans
        .iter()
        .find(|p| p.channel == Channel::Lan)
        .expect("the LAN channel must be in the plan");
    assert!(!lan.enabled, "the LAN channel must be off by default");
    assert!(
        lan.reason.contains("MEGADAEMON_SSH_LAN=1"),
        "{}",
        lan.reason
    );
}

#[test]
fn the_lan_channel_needs_its_knob_and_an_address() {
    let lab = Lab::new("lan");
    let policy = SshPolicy::from_env_with(|key| {
        if key == "MEGADAEMON_SSH_LAN" {
            Some("1".to_string())
        } else {
            None
        }
    });
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    let lan = plans
        .iter()
        .find(|p| p.channel == Channel::Lan)
        .expect("the LAN channel must be in the plan");
    assert!(
        !lan.enabled,
        "without an address the LAN channel must stay off"
    );
    assert!(lan.reason.contains("IPv4"), "{}", lan.reason);

    let plans = sshd_channels::plan(
        &policy,
        &lab.state,
        Some("192.168.1.50".parse().expect("the address must be valid")),
        current_now(),
    );
    let lan = plans
        .iter()
        .find(|p| p.channel == Channel::Lan)
        .expect("the LAN channel must be in the plan");
    assert!(lan.enabled);
    assert_eq!(lan.bind, "192.168.1.50");
}

#[test]
fn the_wildcard_is_never_bound_without_the_lan_channel() {
    assert!(!sshd_channels::bind_is_allowed("0.0.0.0", false));
    assert!(sshd_channels::bind_is_allowed("0.0.0.0", true));
    assert!(sshd_channels::bind_is_allowed("127.0.0.1", false));
    assert!(!sshd_channels::bind_is_allowed("", true));
}

#[test]
fn the_tunnel_channel_refuses_the_quick_tunnel() {
    let lab = Lab::new("quick");
    lab.write_file(
        "channel.json",
        "{\"quick\":\"https://mag-stage.trycloudflare.com\",\"ts\":\"2026-12-07T22:37:05Z\"}",
        0o600,
    );
    let policy = SshPolicy::from_env_with(|key| {
        if key == "MEGADAEMON_SSH_TUNNEL" {
            Some("1".to_string())
        } else {
            None
        }
    });
    match sshd_channels::tunnel_capability(&lab.state, current_now()) {
        sshd_channels::TunnelCapability::NotCapable { reason } => {
            assert!(
                reason.contains("QUICK tunnel"),
                "the reason must name the quick tunnel: {}",
                reason
            );
            assert!(
                reason.contains("cannot carry SSH"),
                "the reason must say that it cannot carry SSH: {}",
                reason
            );
        }
        other => panic!("the quick tunnel cannot carry SSH: {:?}", other),
    }
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    let tunnel = plans
        .iter()
        .find(|p| p.channel == Channel::Tunnel)
        .expect("the tunnel channel must be in the plan");
    assert!(!tunnel.enabled, "the tunnel channel must refuse to pretend");
    assert!(tunnel.reason.contains("QUICK tunnel"), "{}", tunnel.reason);
}

#[test]
fn the_tunnel_channel_needs_a_named_tunnel_and_its_token() {
    let lab = Lab::new("named");
    lab.write_file(
        "ssh-tunnel.json",
        "{\"kind\":\"cloudflared-named-tcp\",\"endpoint\":\"ssh.example.com:22\",\"local_port\":2223}",
        0o600,
    );
    let policy = SshPolicy::from_env_with(|key| {
        if key == "MEGADAEMON_SSH_TUNNEL" {
            Some("1".to_string())
        } else {
            None
        }
    });
    // Without the one-time token the tunnel stays off.
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    let tunnel = plans
        .iter()
        .find(|p| p.channel == Channel::Tunnel)
        .expect("the tunnel channel must be in the plan");
    assert!(!tunnel.enabled);
    assert!(tunnel.reason.contains("token"), "{}", tunnel.reason);

    // With the token the tunnel is on.
    lab.write_file(
        "ssh-recovery-token",
        &format!(
            "token={}\nexpires={}\n",
            "a".repeat(40),
            current_now() + 600
        ),
        0o600,
    );
    let plans = sshd_channels::plan(&policy, &lab.state, None, current_now());
    let tunnel = plans
        .iter()
        .find(|p| p.channel == Channel::Tunnel)
        .expect("the tunnel channel must be in the plan");
    assert!(tunnel.enabled, "the tunnel must be on: {}", tunnel.reason);
    assert_eq!(tunnel.port, 2223);
    assert_eq!(tunnel.bind, "127.0.0.1");
}

#[test]
fn the_one_time_token_of_the_tunnel_is_used_once() {
    let (lab, _blob) = lab_with_key("token", "");
    let token_value = "b".repeat(40);
    lab.write_file(
        "ssh-recovery-token",
        &format!("token={}\nexpires={}\n", token_value, current_now() + 600),
        0o600,
    );
    let path = lab.state.join("ssh-recovery-token");
    let token = megadaemon_core::sshd_policy::RecoveryToken::load(&path)
        .expect("the token must be readable");
    let user = format!("recovery-{}", token_value);
    assert!(
        megadaemon_core::sshd_policy::check_tunnel_user(&user, &token, current_now()),
        "the user with the token must be accepted"
    );
    assert!(
        !megadaemon_core::sshd_policy::check_tunnel_user("recovery-wrong", &token, current_now()),
        "a wrong token must be refused"
    );
    assert!(
        !megadaemon_core::sshd_policy::check_tunnel_user("root", &token, current_now()),
        "a user without the token must be refused"
    );
    assert!(
        token.consume(&path),
        "the token must be deleted when it is used"
    );
    assert!(
        !path.exists(),
        "the one-time token must not survive its use"
    );
}

#[test]
fn an_expired_token_is_refused() {
    let (lab, _blob) = lab_with_key("expired", "");
    lab.write_file(
        "ssh-recovery-token",
        &format!("token={}\nexpires={}\n", "c".repeat(40), current_now() - 1),
        0o600,
    );
    let path = lab.state.join("ssh-recovery-token");
    let token = megadaemon_core::sshd_policy::RecoveryToken::load(&path)
        .expect("the token must be readable");
    assert!(token.is_expired(current_now()));
    let user = format!("recovery-{}", "c".repeat(40));
    assert!(
        !megadaemon_core::sshd_policy::check_tunnel_user(&user, &token, current_now()),
        "an expired token must be refused"
    );
}

// ------------------------------------------------------------------------ //
// Helpers
// ------------------------------------------------------------------------ //

/// The seconds since the epoch.
fn current_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The identity of a blob (the sha16).
fn sha16_of(blob: &[u8]) -> String {
    sha16(blob)
}

/// The path of the state directory of a lab (for the assertions).
#[allow(dead_code)]
fn state_of(lab: &Lab) -> &Path {
    &lab.state
}
