// ! The command line and the paths of the rescue.
//!
//! WHY THE DEFAULTS ARE THE PATHS OF THE PHONE
//! -------------------------------------------
//! The stack of MegaDaemon lives in Magisk (`/data/adb/service.d`), NOT in
//! Termux, so the canonical installation is `/data/adb/megadaemon` and its
//! state directory is `/data/adb/megadaemon/state`.  Every path can be
//! overridden, because the same binary has to work in the CI (a temporary
//! directory) and on the phone.

use std::path::{Path, PathBuf};

/// Default state directory (the one of the phone).
pub const DEFAULT_STATE_DIR: &str = "/data/adb/megadaemon/state";
/// Default installation directory (the one of the phone).
pub const DEFAULT_INSTALL_DIR: &str = "/data/adb/megadaemon";
/// Default repository of the releases.
pub const DEFAULT_REPO: &str = "boolforge/megadaemon";
/// Default port of the daemon (the cockpit answers `/health` there).
pub const DEFAULT_PORT: u16 = 9090;
/// Default budget of each step, in seconds.
pub const DEFAULT_TIMEOUT_S: u64 = 60;
/// Name of the binary in service.
pub const BINARY_NAME: &str = "megadaemon-core";
/// Suffix of the copy of the binary that was in service.
pub const PREV_SUFFIX: &str = ".prev";
/// Suffix of the file that is written before the atomic rename.
pub const NEW_SUFFIX: &str = ".new";
/// Name of the asset of the daemon for Android/ARM64.
pub const ASSET_BINARY: &str = "megadaemon-core-android-arm64";
/// Name of the asset with the published SHA-256.
pub const ASSET_CHECKSUM: &str = "megadaemon-core-android-arm64.sha256";
/// Name of the file with the GitHub token (inside the state directory).
pub const TOKEN_FILE_NAME: &str = ".gh_token";
/// Name of the journal (inside the state directory).
pub const JOURNAL_FILE_NAME: &str = "rescate.log";
/// Name of the temporary directory (inside the state directory).
pub const TMP_DIR_NAME: &str = "tmp";
/// Name of the file with the URL of the tunnel (inside the state directory).
pub const TUNNEL_URL_FILE: &str = "tunnel.url";

/// The options of the command line, as they were written.
///
/// The environment is NOT read here: the resolution of the paths is a
/// separate, pure function ([Config::resolve]) that takes the environment
/// as a lookup, so it can be tested without touching the process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cli {
    /// `--state-dir`
    pub state_dir: Option<PathBuf>,
    /// `--install-dir`
    pub install_dir: Option<PathBuf>,
    /// `--repo`
    pub repo: Option<String>,
    /// `--asset`
    pub asset: Option<String>,
    /// `--port`
    pub port: Option<u16>,
    /// `--timeout`
    pub timeout_s: Option<u64>,
    /// `--check`: diagnostics only, nothing is downloaded.
    pub check: bool,
    /// `--rollback`: go back to `megadaemon-core.prev`.
    pub rollback: bool,
    /// `--restart`: restart the daemon after the installation.
    pub restart: bool,
    /// `--json`: print the verdict as JSON.
    pub json: bool,
    /// `--help`
    pub help: bool,
}

/// Why the command line could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// A flag that this program does not know.
    UnknownFlag(String),
    /// A flag that needs a value and did not get one.
    MissingValue(&'static str),
    /// A value that cannot be used.
    BadValue {
        /// The flag that carries the bad value.
        flag: &'static str,
        /// The value that was written.
        value: String,
    },
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::UnknownFlag(flag) => write!(f, "unknown option '{flag}'"),
            CliError::MissingValue(flag) => write!(f, "the option '{flag}' needs a value"),
            CliError::BadValue { flag, value } => {
                write!(f, "the value '{value}' of '{flag}' is not valid")
            }
        }
    }
}

impl Cli {
    /// Reads the options.  `args` does NOT include the name of the program.
    pub fn parse(args: &[String]) -> Result<Cli, CliError> {
        let mut cli = Cli::default();
        let mut i = 0usize;
        while i < args.len() {
            let arg = args[i].as_str();
            // `--flag=value` is accepted as well as `--flag value`.
            let (flag, inline) = match arg.split_once('=') {
                Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
                _ => (arg, None),
            };
            let take_value = |flag: &'static str,
                              inline: &Option<String>,
                              i: &mut usize|
             -> Result<String, CliError> {
                if let Some(v) = inline {
                    return Ok(v.clone());
                }
                *i += 1;
                args.get(*i).cloned().ok_or(CliError::MissingValue(flag))
            };
            match flag {
                "--state-dir" => {
                    cli.state_dir = Some(PathBuf::from(take_value("--state-dir", &inline, &mut i)?))
                }
                "--install-dir" => {
                    cli.install_dir =
                        Some(PathBuf::from(take_value("--install-dir", &inline, &mut i)?))
                }
                "--asset" => {
                    let valor = take_value("--asset", &inline, &mut i)?;
                    if valor.trim().is_empty() {
                        return Err(CliError::BadValue {
                            flag: "--asset",
                            value: valor,
                        });
                    }
                    cli.asset = Some(valor.trim().to_string());
                }
                "--repo" => {
                    let repo = take_value("--repo", &inline, &mut i)?;
                    if repo.trim().is_empty() || !repo.contains('/') {
                        return Err(CliError::BadValue {
                            flag: "--repo",
                            value: repo,
                        });
                    }
                    cli.repo = Some(repo.trim().to_string());
                }
                "--port" => {
                    let value = take_value("--port", &inline, &mut i)?;
                    let port = value
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|p| *p > 0)
                        .ok_or_else(|| CliError::BadValue {
                            flag: "--port",
                            value: value.clone(),
                        })?;
                    cli.port = Some(port);
                }
                "--timeout" => {
                    let value = take_value("--timeout", &inline, &mut i)?;
                    let seconds = value
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|s| *s > 0)
                        .ok_or_else(|| CliError::BadValue {
                            flag: "--timeout",
                            value: value.clone(),
                        })?;
                    cli.timeout_s = Some(seconds);
                }
                "--check" => cli.check = true,
                "--rollback" => cli.rollback = true,
                "--restart" => cli.restart = true,
                "--json" => cli.json = true,
                "--help" | "-h" => cli.help = true,
                other => return Err(CliError::UnknownFlag(other.to_string())),
            }
            i += 1;
        }
        Ok(cli)
    }
}

/// The resolved configuration: the paths, the repository and the knobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where the state of the daemon lives (the journal, the token, the tmp).
    pub state_dir: PathBuf,
    /// Where the binary in service lives.
    pub install_dir: PathBuf,
    /// The repository of the releases (`owner/name`).
    pub repo: String,
    /// The name of the asset to download and to test.
    ///
    /// MEASURED (2026-12-07): the Android ARM64 binary needs bionic, so it
    /// CANNOT run under qemu-user on a Linux runner (the CI proves the
    /// rescue with the Linux ARM64 binary and the same code path).
    pub asset: String,
    /// The port where the daemon answers `/health`.
    pub port: u16,
    /// The budget of each step, in seconds.
    pub timeout_s: u64,
    /// Diagnostics only.
    pub check: bool,
    /// Go back to the previous binary.
    pub rollback: bool,
    /// Restart the daemon after the installation.
    pub restart: bool,
    /// Print the verdict as JSON.
    pub json: bool,
}

impl Config {
    /// Resolves the options into a configuration.
    ///
    /// The command line wins; the environment is the fallback (the phone
    /// exports `MEGADAEMON_STATE_DIR` and `MEGADAEMON_PREFIX`, and the
    /// tests of the repo use them).  `env` is a lookup, so this function is
    /// pure and testable.
    pub fn resolve(cli: &Cli, env: &dyn Fn(&str) -> Option<String>) -> Config {
        let env_value = |key: &str| -> Option<String> {
            env(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Config {
            state_dir: cli
                .state_dir
                .clone()
                .or_else(|| env_value("MEGADAEMON_STATE_DIR").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from(DEFAULT_STATE_DIR)),
            install_dir: cli
                .install_dir
                .clone()
                .or_else(|| env_value("MEGADAEMON_PREFIX").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from(DEFAULT_INSTALL_DIR)),
            repo: cli
                .repo
                .clone()
                .or_else(|| env_value("MEGADAEMON_REPO"))
                .unwrap_or_else(|| DEFAULT_REPO.to_string()),
            asset: cli
                .asset
                .clone()
                .or_else(|| env_value("MEGADAEMON_RESCATE_ASSET"))
                .unwrap_or_else(|| ASSET_BINARY.to_string()),
            port: cli
                .port
                .or_else(|| {
                    env_value("MEGADAEMON_COCKPIT_PORT")
                        .and_then(|v| v.parse::<u16>().ok())
                        .filter(|p| *p > 0)
                })
                .unwrap_or(DEFAULT_PORT),
            timeout_s: cli.timeout_s.unwrap_or(DEFAULT_TIMEOUT_S),
            check: cli.check,
            rollback: cli.rollback,
            restart: cli.restart,
            json: cli.json,
        }
    }

    /// The binary in service.
    pub fn binary_path(&self) -> PathBuf {
        self.install_dir.join(BINARY_NAME)
    }

    /// The copy of the binary that was in service.
    pub fn prev_path(&self) -> PathBuf {
        self.install_dir.join(format!("{BINARY_NAME}{PREV_SUFFIX}"))
    }

    /// The file that is written before the atomic rename.
    pub fn new_path(&self) -> PathBuf {
        self.install_dir.join(format!("{BINARY_NAME}{NEW_SUFFIX}"))
    }

    /// The temporary directory of this run (everything downloaded lands here).
    pub fn tmp_dir(&self) -> PathBuf {
        self.state_dir.join(TMP_DIR_NAME)
    }

    /// The journal of the rescues.
    pub fn journal_path(&self) -> PathBuf {
        self.state_dir.join(JOURNAL_FILE_NAME)
    }

    /// The file with the GitHub token (0600 on the phone).
    pub fn token_path(&self) -> PathBuf {
        self.state_dir.join(TOKEN_FILE_NAME)
    }

    /// The file with the URL of the tunnel.
    pub fn tunnel_url_path(&self) -> PathBuf {
        self.state_dir.join(TUNNEL_URL_FILE)
    }

    /// The URL of `/health` of the daemon in service.
    pub fn health_url(&self) -> String {
        format!("http://127.0.0.1:{}/health", self.port)
    }

    /// The URL of `/health` of the tunnel.
    pub fn tunnel_health_url(&self, tunnel: &str) -> String {
        let base = tunnel.trim().trim_end_matches('/');
        format!("{base}/health")
    }
}

/// The paths of a configuration, in a readable form (for the JSON verdict).
pub fn describe_paths(config: &Config) -> Vec<(String, String)> {
    vec![
        (
            "state_dir".to_string(),
            config.state_dir.display().to_string(),
        ),
        (
            "install_dir".to_string(),
            config.install_dir.display().to_string(),
        ),
        (
            "binary".to_string(),
            config.binary_path().display().to_string(),
        ),
        (
            "previous".to_string(),
            config.prev_path().display().to_string(),
        ),
        (
            "tmp_dir".to_string(),
            config.tmp_dir().display().to_string(),
        ),
    ]
}

/// Whether a directory can be written by this process (permission bits only:
/// the diagnosis must NOT write anything).
pub fn is_writable_dir(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => {
                let mode = meta.permissions().mode();
                meta.is_dir() && mode & 0o200 != 0
            }
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        path.is_dir()
    }
}
