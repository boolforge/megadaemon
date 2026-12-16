//! `agy-next` — Clean-room, zero-dependency, native ARM64 Rust CLI, Agent, PTY, MCP, pkg & daemon host.

use agy_agent::{run_agent, AgentConfig, Provider};
use agy_core::{json_escape, ops, pty, run_shell, HostTelemetry, RepoAudit};
use std::env;
use std::path::Path;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("status");

    match cmd {
        "status" => println!("{}", HostTelemetry::collect().to_json()),
        "audit" => {
            let base = args
                .get(1)
                .map(|s| s.as_str())
                .unwrap_or("/data/user/0/com.agy/files/agy-next/refs");
            let home = env::var("HOME").unwrap_or_else(|_| "/data/user/0/com.agy/files".into());
            let targets = [
                ("werdio325-png", format!("{}/werdio", base)),
                ("Yhoanes", format!("{}/yhoanes", base)),
                ("installed_com_agy_runtime", format!("{}/runtime", home)),
                (
                    "agy-next",
                    "/data/user/0/com.agy/files/agy-next".to_string(),
                ),
            ];
            let items: Vec<String> = targets
                .iter()
                .map(|(name, p)| RepoAudit::scan(name, Path::new(p)).to_json())
                .collect();
            println!("[{}]", items.join(","));
        }
        "mcp" => {
            if let Err(e) = agy_mcp::serve_stdio() {
                eprintln!("mcp error: {}", e);
                process::exit(1);
            }
        }
        "exec" => {
            let joined = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            if joined.is_empty() {
                eprintln!("usage: agy-next exec <command>");
                process::exit(2);
            }
            match run_shell(&joined, None) {
                Ok(r) => {
                    print!("{}", r.stdout);
                    eprint!("{}", r.stderr);
                    process::exit(r.exit_code);
                }
                Err(e) => {
                    eprintln!("exec error: {}", e);
                    process::exit(1);
                }
            }
        }
        "pty" => {
            let joined = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            if joined.is_empty() {
                eprintln!("usage: agy-next pty <command>");
                process::exit(2);
            }
            match pty::run_in_pty(&joined) {
                Ok(r) => {
                    print!("{}", r.output);
                    process::exit(r.exit_code);
                }
                Err(e) => {
                    eprintln!("pty error: {}", e);
                    process::exit(1);
                }
            }
        }
        "pkg" => handle_pkg(&args[1..]),
        "daemon" => handle_daemon(&args[1..]),
        "agent" => handle_agent(&args[1..]),
        "self-test" => {
            let t = HostTelemetry::collect();
            let mcp_ok = agy_mcp::handle_request(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            )
            .map(|r| r.contains("agy-next-mcp"))
            .unwrap_or(false);
            let exec_ok = run_shell("echo ok", None)
                .map(|r| r.exit_code == 0 && r.stdout.trim() == "ok")
                .unwrap_or(false);
            let pty_ok = pty::run_in_pty("echo pty_ok")
                .map(|r| r.exit_code == 0 && r.output.contains("pty_ok"))
                .unwrap_or(false);
            let mut cfg = AgentConfig::for_provider(Provider::Gemini);
            cfg.dry_run = true;
            let agent_ok = run_agent(&cfg, "ping")
                .map(|r| r.contains("\"mcp_probe_ok\":true"))
                .unwrap_or(false);

            let all_ok = mcp_ok && exec_ok && pty_ok && agent_ok;
            println!(
                "{{\"self_test\":\"{}\",\"arch\":\"{}\",\"mcp_ok\":{},\"exec_ok\":{},\"pty_ok\":{},\"agent_ok\":{}}}",
                if all_ok { "PASS" } else { "FAIL" },
                t.arch,
                mcp_ok,
                exec_ok,
                pty_ok,
                agent_ok
            );
            if !all_ok {
                process::exit(1);
            }
        }
        _ => {
            eprintln!("agy-next v0.1.0 — Clean-room Rust Android/Linux ARM64 Host");
            eprintln!("Commands: status | audit | mcp | exec <cmd> | pty <cmd> | pkg <subcmd> | daemon <subcmd> | agent [opts] <prompt> | self-test");
            process::exit(2);
        }
    }
}

fn handle_pkg(args: &[String]) {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("selftest");
    match sub {
        "selftest" => println!("{}", ops::pkg_selftest_json()),
        "installed" | "list" => {
            let pkgs = ops::list_installed_packages();
            for p in &pkgs {
                println!("{}\t{}", p.name, p.version);
            }
        }
        "search" => {
            let q = args.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
            for p in ops::list_installed_packages() {
                if p.name.to_lowercase().contains(&q) {
                    println!("{}\t{}", p.name, p.version);
                }
            }
        }
        _ => {
            eprintln!("usage: agy-next pkg [selftest|installed|search <q>]");
            process::exit(2);
        }
    }
}

fn handle_daemon(args: &[String]) {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    match sub {
        "status" => {
            let tasks = ops::daemon_list();
            println!(
                "{{\"status\":\"ready\",\"tasks\":{},\"store\":{}}}",
                tasks.len(),
                json_escape(&ops::daemon_store_path().to_string_lossy())
            );
        }
        "list" => {
            for (n, s, c) in ops::daemon_list() {
                println!("{}\t{}\t{}", n, s, c);
            }
        }
        "add" => {
            if args.len() < 4 {
                eprintln!("usage: agy-next daemon add <name> <schedule> <cmd>");
                process::exit(2);
            }
            let cmd = args[3..].join(" ");
            if let Err(e) = ops::daemon_add(&args[1], &args[2], &cmd) {
                eprintln!("daemon add error: {}", e);
                process::exit(1);
            }
            println!("{{\"added\":{}}}", json_escape(&args[1]));
        }
        "remove" => {
            let name = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match ops::daemon_remove(name) {
                Ok(removed) => println!("{{\"removed\":{}}}", removed),
                Err(e) => {
                    eprintln!("daemon remove error: {}", e);
                    process::exit(1);
                }
            }
        }
        "run-now" => {
            let name = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match ops::daemon_run_now(name) {
                Ok(out) => println!("{}", out),
                Err(e) => {
                    eprintln!("daemon run-now error: {}", e);
                    process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: agy-next daemon [status|list|add|remove|run-now]");
            process::exit(2);
        }
    }
}

fn handle_agent(args: &[String]) {
    let mut provider = Provider::Gemini;
    let mut dry_run = false;
    let mut model_override: Option<String> = None;
    let mut prompt_parts = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--provider" if i + 1 < args.len() => {
                provider = if args[i + 1].eq_ignore_ascii_case("openai") {
                    Provider::OpenAi
                } else {
                    Provider::Gemini
                };
                i += 2;
            }
            "--model" if i + 1 < args.len() => {
                model_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            other => {
                prompt_parts.push(other.to_string());
                i += 1;
            }
        }
    }

    let mut cfg = AgentConfig::for_provider(provider);
    cfg.dry_run = dry_run;
    if let Some(m) = model_override {
        cfg.model = m;
    }
    let prompt = prompt_parts.join(" ");
    if prompt.is_empty() {
        eprintln!(
            "usage: agy-next agent [--provider gemini|openai] [--model <m>] [--dry-run] <prompt>"
        );
        process::exit(2);
    }
    match run_agent(&cfg, &prompt) {
        Ok(out) => println!("{}", out),
        Err(e) => {
            eprintln!("agent error: {}", e);
            process::exit(1);
        }
    }
}
