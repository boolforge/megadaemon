// ! The command line of md-drive-oauth.
//!
// ! It is a thin wrapper: every decision lives in the library
// ! (megadaemon_drive_oauth), which is the part with the tests.

use megadaemon_drive_oauth::{
    resolve_paths, run_authorize, run_token, run_verify, AuthorizeOutcome, Cli, Command,
    HttpTransport, JsonSink, RetryPolicy, StdinSource, TextSink, TokenStatus, VerifyOutcome,
    ENV_CREDENTIALS, ENV_STATE_DIR, USAGE,
};
use serde_json::{json, Map, Value};

// / The exit code of a successful run.
const EXIT_OK: i32 = 0;
// / The exit code when the credential has to be renewed (or the renewal failed).
const EXIT_NEEDS_RENEWAL: i32 = 1;
// / The exit code when the state of the credential is unknown (network, IO...).
const EXIT_UNKNOWN: i32 = 2;
// / The exit code of a bad command line.
const EXIT_USAGE: i32 = 64;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    let cli = match megadaemon_drive_oauth::parse_args(args) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("ERROR: {}", error);
            eprintln!();
            eprintln!("{}", USAGE);
            return EXIT_USAGE;
        }
    };
    match &cli.command {
        Command::Help => {
            println!("{}", USAGE);
            EXIT_OK
        }
        Command::Version => {
            println!("md-drive-oauth {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        Command::Token(url) => command_token(&cli, url),
        Command::Verify => command_verify(&cli),
        Command::Authorize => command_authorize(&cli),
    }
}

fn command_token(cli: &Cli, url: &str) -> i32 {
    match run_token(url) {
        Ok(report) => {
            if cli.json {
                let mut value = Map::new();
                if let Some(code) = &report.code {
                    value.insert("code".to_string(), json!(code));
                }
                if let Some(error) = &report.error {
                    value.insert("error".to_string(), json!(error));
                }
                if let Some(description) = &report.description {
                    value.insert("description".to_string(), json!(description));
                }
                if let Some(state) = &report.state {
                    value.insert("state".to_string(), json!(state));
                }
                println!("{}", json!(Value::Object(value)));
            } else if let Some(code) = &report.code {
                println!("{}", code);
            } else {
                let description = report
                    .description
                    .as_ref()
                    .map(|d| format!(": {}", d))
                    .unwrap_or_default();
                eprintln!(
                    "ERROR: Google devolvio el error {}{}",
                    report.error.unwrap_or_default(),
                    description
                );
                return EXIT_NEEDS_RENEWAL;
            }
            EXIT_OK
        }
        Err(error) => {
            eprintln!("ERROR: {}", error);
            EXIT_NEEDS_RENEWAL
        }
    }
}

fn command_verify(cli: &Cli) -> i32 {
    let paths = resolve_paths(
        cli,
        environment(ENV_CREDENTIALS).as_deref(),
        environment(ENV_STATE_DIR).as_deref(),
    );
    let transport = HttpTransport::new(cli.timeout);
    let policy = RetryPolicy::default();
    match run_verify(&transport, cli, &paths, &policy) {
        Ok(outcome) => {
            print_verify(cli, &outcome);
            match outcome.status {
                TokenStatus::Ok { .. } => EXIT_OK,
                TokenStatus::Revoked { .. } | TokenStatus::Expired { .. } => EXIT_NEEDS_RENEWAL,
                TokenStatus::Unknown { .. } => EXIT_UNKNOWN,
            }
        }
        Err(error) => {
            eprintln!("ERROR: {}", error);
            EXIT_UNKNOWN
        }
    }
}

fn print_verify(cli: &Cli, outcome: &VerifyOutcome) {
    if cli.json {
        let mut value = Map::new();
        value.insert("status".to_string(), json!(outcome.status.label()));
        value.insert(
            "credentials_path".to_string(),
            json!(outcome.credentials_path.display().to_string()),
        );
        value.insert("client_id".to_string(), json!(outcome.client_id));
        value.insert(
            "refresh_token_sha16".to_string(),
            json!(outcome.refresh_token_fingerprint),
        );
        if let TokenStatus::Ok {
            access_token_fingerprint,
        } = &outcome.status
        {
            value.insert(
                "access_token_sha16".to_string(),
                json!(access_token_fingerprint),
            );
        }
        println!("{}", json!(Value::Object(value)));
        return;
    }
    println!("== credencial de Google Drive ==");
    println!("credencial:   {}", outcome.credentials_path.display());
    println!(
        "cliente:      {} (client_id)",
        megadaemon_drive_oauth::mask_client_id(&outcome.client_id)
    );
    println!(
        "refresh_token: (oculto, sha16 {})",
        outcome.refresh_token_fingerprint
    );
    println!();
    println!("estado:       {}", outcome.status.label());
    match &outcome.status {
        TokenStatus::Ok {
            access_token_fingerprint,
        } => {
            println!(
                "  el refresh_token actual sirve: la API de token devolvio un access_token (sha16 {})",
                access_token_fingerprint
            );
            println!("  no hay que hacer nada.");
        }
        TokenStatus::Revoked { detail } => {
            println!("  Google rechazo el refresh_token: {}", detail);
            println!("  => hay que volver a autorizar: md-drive-oauth autorizar");
        }
        TokenStatus::Expired { detail } => {
            println!("  el refresh_token ha expirado: {}", detail);
            println!("  => hay que volver a autorizar: md-drive-oauth autorizar");
        }
        TokenStatus::Unknown { detail } => {
            println!("  no se pudo saber el estado del refresh_token: {}", detail);
            println!("  (puede ser la red, no el token: vuelve a intentarlo o mira autorizar)");
        }
    }
}

fn command_authorize(cli: &Cli) -> i32 {
    let paths = resolve_paths(
        cli,
        environment(ENV_CREDENTIALS).as_deref(),
        environment(ENV_STATE_DIR).as_deref(),
    );
    let transport = HttpTransport::new(cli.timeout);
    let policy = RetryPolicy::default();
    let mut source = StdinSource;

    if !cli.json {
        println!("== renovar el token de Drive ==");
        println!("credencial:   {}", paths.credentials.display());
        println!(
            "cliente:      {}",
            megadaemon_drive_oauth::mask_client_id(
                cli.client_id
                    .as_deref()
                    .unwrap_or("(se lee del fichero de credenciales)")
            )
        );
        println!("scope:        {}", cli.scope);
        println!("redirect_uri: {}", cli.redirect_uri);
        println!();
    }

    let mut text_sink = TextSink;
    let mut json_sink = JsonSink;
    let outcome = {
        // The sink is chosen once: in JSON mode the flow only emits events.
        let sink: &mut dyn megadaemon_drive_oauth::Sink = if cli.json {
            &mut json_sink
        } else {
            &mut text_sink
        };
        run_authorize(&transport, &mut source, sink, cli, &paths, &policy)
    };

    match outcome {
        Ok(result) => match &result {
            AuthorizeOutcome::NotNeeded {
                credentials_path,
                refresh_token_fingerprint,
            } => {
                if cli.json {
                    println!(
                        "{}",
                        json!({
                            "result": "not_needed",
                            "credentials_path": credentials_path.display().to_string(),
                            "refresh_token_sha16": refresh_token_fingerprint,
                        })
                    );
                } else {
                    println!();
                    println!(
                        "credencial:   {} (sin tocar, sha16 {})",
                        credentials_path.display(),
                        refresh_token_fingerprint
                    );
                    println!();
                    println!("LISTO: el token de Drive sigue vivo, no hay nada que hacer.");
                }
                EXIT_OK
            }
            AuthorizeOutcome::Renewed {
                credentials_path,
                refresh_token_fingerprint,
                access_token_fingerprint,
                bytes,
            } => {
                if cli.json {
                    println!(
                        "{}",
                        json!({
                            "result": "renewed",
                            "credentials_path": credentials_path.display().to_string(),
                            "refresh_token_sha16": refresh_token_fingerprint,
                            "access_token_sha16": access_token_fingerprint,
                            "bytes": bytes,
                        })
                    );
                } else {
                    println!();
                    println!(
                        "  refresh_token nuevo: OK (sha16 {})",
                        refresh_token_fingerprint
                    );
                    println!(
                        "  token de acceso:     OK (sha16 {})",
                        access_token_fingerprint
                    );
                    println!("  Drive responde:      OK (GET /drive/v3/about)");
                    println!();
                    println!(
                        "credencial escrita:   {} (0600, {} B)",
                        credentials_path.display(),
                        bytes
                    );
                    warn_about_other_credentials(&paths);
                    println!();
                    println!("LISTO: el movil vuelve a poder publicar en Drive.");
                    println!(
                        "  el daemon NO necesita reinicio: al refrescar (o tras un 401) relee"
                    );
                    println!("  este mismo fichero y ya usa el token nuevo.");
                }
                EXIT_OK
            }
        },
        Err(error) => {
            eprintln!("ERROR: {}", error);
            eprintln!();
            eprintln!("el fichero de credenciales NO se ha tocado (sigue el que habia).");
            match error {
                megadaemon_drive_oauth::Error::Transport(_) => EXIT_UNKNOWN,
                megadaemon_drive_oauth::Error::Usage(_) => EXIT_USAGE,
                _ => EXIT_NEEDS_RENEWAL,
            }
        }
    }
}

fn warn_about_other_credentials(paths: &megadaemon_drive_oauth::Paths) {
    let others = megadaemon_drive_oauth::other_credential_locations(paths);
    if others.is_empty() {
        return;
    }
    println!();
    println!("ATENCION: hay credenciales de Drive en OTRO sitio (con el token viejo):");
    for path in others {
        println!("  {}", path.display());
    }
    println!("  si el daemon lee esa, dime cual y la renuevo:");
    println!("    md-drive-oauth --credentials <esa ruta> autorizar");
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}
