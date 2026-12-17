// The binary is a thin wrapper - all the logic lives in the lib
// (`megadaemon_core`), which is what enables `cargo test`.
use megadaemon_core::*;

use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};

fn print_usage() {
    eprintln!("MegaDaemon Native Rust Core v13.1 Zenith (Pure Rust ARM64 + Exynos 2100 NPU + LTO-Decomp v3.4 CIRX)");
    eprintln!("Usage: megadaemon-core <command> [args...]");
    eprintln!("Commands:");
    eprintln!("  cockpit [port]                              Launch 100% Pure-Rust Multi-Threaded Cockpit HTTP Server (default: 3000)");
    eprintln!("  supervisor                                   The mobile supervisor (the native 99-megadaemon.sh)");
    eprintln!("  keeper                                       The keeper/guardian (the native 97-megadaemon-keeper.sh)");
    eprintln!("  tunel                                        The tunnel loop (the native 98-cloudflared.sh)");
    eprintln!("  adb-tcp [on|off|status|watch]                ADB over TCP, persistent (the native 91-adb-tcp.sh)");
    eprintln!("  antigravity [run|status|catchup|supervisor]  The Antigravity backlog (the native task runner/supervisor)");
    eprintln!("  mcp-server                                  Run Antigravity JSON-RPC 2.0 MCP Server over stdio (MiniMax + RE Tools)");
    eprintln!("  chat <model_id> <prompt>                    Query any catalog provider (MiniMax M3.1-Flash/M3, Groq, OpenRouter, Google AI Studio, ...) or Local SEERE");
    eprintln!("  chat <model_id> <prompt> [--reasoning]      Same, but also prints the model's reasoning (off by default)");
    eprintln!("  gateway <json>                              OpenAI-compatible gateway (same routing as POST /v1/chat/completions)");
    eprintln!("  vps <plan|provision|teardown|doctor>        Provision a free VPS (Oracle Cloud / AWS); --provider oracle|aws --dry-run");
    eprintln!("  die-binwalk <file>                          Detect It Easy + Binwalk + Scalpel + Bulk Extractor + Comtype Scanner");
    eprintln!("  cirx-ssa [mas]                              LTO-Decomp v3.4 CIRX Micro-RTL SSA, Risk Score S/R & SMT-LIB2 Export");
    eprintln!("  re-spec-check <spec.md> [--only <checks>] [--summary] [--strict]   The structural checks of the LTO-Decomp specification, in NDJSON");
    eprintln!("  re-spec-bank <spec.md> [--golden <file>]                             The reproducible bank against the captured output");
    eprintln!("  re-record validate <entry.json>                                       The validation of a scratchpad entry or a verification record");
    eprintln!("  cirx-conformance                                                      The conformance vectors of the CIRX reference");
    eprintln!("  re-spec-artifacts <spec.md> [--out <dir>]                             The artifacts of the lane with their manifest (one directory, versioned names)");
    eprintln!("  mba <expr>                                  D810/Goomba Mixed Boolean-Arithmetic (MBA) Algebraic Simplifier");
    eprintln!("  kaitai <file> [template] [offset]           ImHex/Kaitai Struct Declarative Binary Parser");
    eprintln!(
        "  rizin <file> [mode] [arch]                  Native ARM64 Rizin 0.9.1 Multi-OS Inspector"
    );
    eprintln!("  frida <mode> <module> <sym_or_off> [proc]   Frida DBI Script Generator (attach|stalker|native_call|android_jni|tenet_mem)");
    eprintln!("  npu-cv                                      Exynos 2100 NPU + Mali-G78 + VLA Computer Vision ROI Telemetry");
    eprintln!("  unifier                                     Scan & Unify All 9 Projects Across the Device Ecosystem");
    eprintln!("  rea <plat> [query] [max]                    REA Ghidra 2.7MB C Corpus Indexer & ScummVM C++ Transpiler");
    eprintln!("  cfg <plat> [offset] [count]                 Native Control Flow Graph (CFG) Lifter & Mermaid Generator");
    eprintln!(
        "  bindiff <plat>                              Multi-ISA Cross-Platform Function Matcher"
    );
    eprintln!("  hw-mmio <plat>                              Hardware MMIO Register Annotator & Auto-Struct Reconstructor");
    eprintln!("  crypto-scan <plat>                          Shift-JIS String Decoder & Konami LZSS/RLE Scanner");
    eprintln!("  seere <query> [--max-turns N] [--env-in-prompt]   Execute SEERE v13.1 GBNF Local Harness (0 tokens if possible)");
    eprintln!("  seere-prompt [es|en]                         Dump the static SEERE system prompt (for token accounting)");
    eprintln!("  seere-grammar                                Dump the active GBNF grammar");
    eprintln!("  power                                        Show battery/charging/thermal state and the active policy");
    eprintln!("  brillo <sub> [n] [aplicar]                    Brillo del movil: estado | rapido | informe [muestras] [s] | fijar N | maximo | config | reafirmar | shim | sensor | diagnostico [aplicar] | observar [muestras] [s] | adaptativo [aplicar] | costo | vigilante (arrancar|parar|tick)");
    eprintln!("  seere-selftest                              Run SEERE v12 Assertion Suites & Export Shared GBNF/Prompts");
    eprintln!("  npu-probe                                   Probe Exynos 2100 NPU (/dev/vertex10, EDEN, KleidiAI) & Pin Cores 4-7");
    eprintln!("  npu-probe --vs4l                            Sondea el driver VS4L/NPU (ioctl SIN argumento => devuelve el tamano que espera)");
    eprintln!("  csc-verify                                Verifica en el movil si la feature de grabacion nativa (CSC) esta activa");
    eprintln!("  rootcheck <paquete>[,...]                 Banco de pruebas de ocultacion de root: veredicto + evidencia");
    eprintln!("  rootcheck --state                        Que senales de root quedan a la vista ahora mismo");
    eprintln!(
        "  rootcheck --exec <paquete>               Arranca la app y captura su logcat filtrado"
    );
    eprintln!("  magisk list|enable|disable|install       Gestion real de modulos Magisk (install valida el ZIP)");
    eprintln!("  magisk shamiko [<zip>]                   Ficha de la release oficial + estado real en el movil");
    eprintln!("  locate-roms [refresh]                       Native Multi-Platform ROM & Binary Auto-Discovery");
    eprintln!("  disasm <plat> <file> [offset] [count]       Native Multi-Arch Disassembler");
    eprintln!("  hex <file> [offset] [length]                Native Hex & ASCII Inspector");
    eprintln!(
        "  deobfuscate <plat> <file>                   Native Konami XOR Script Deobfuscator"
    );
    eprintln!("  dumper <plat> <file>                        Native Asset Signature Extractor");
    eprintln!("  entropy <file> [block_size]                 Shannon Entropy Block Classifier");
    eprintln!("  pattern <file> <pattern_str> [max_matches]  Wildcard AOB Pattern Scanner");
    eprintln!("  pointers <file> <base_hex> [is_be] [max]    32-bit Pointer Table Miner");
    eprintln!("  diff <file_a> <file_b> [base_hex] [max]     Memory Snapshot Differential Engine");
    eprintln!("  shm-status                                  Zero-Copy VLA SHM Bus Header Status");
    eprintln!(
        "  shm-frame-bmp                               Render Live 24-bit BMP Frame from SHM"
    );
}

/// D-10 (P0): panic hook with backtrace.
///
/// Release uses `panic = "unwind"` (v15), so a panic on a request
/// thread is caught by `catch_unwind` (=> the request returns 500 and the
/// daemon continues) but a panic in a background thread **kills the process**
/// (=> the "134" that was seen on the mobile, which CANNOT be a Rust panic).
/// With this hook each panic leaves a real trace: message, thread and backtrace.
///
/// The backtrace is ALWAYS captured (not only with RUST_BACKTRACE=1): in the
/// mobile no one puts that variable and without this the 134 is indecipherable.
///
/// MEASURED (2026-12-08, the owner's phone): `eprintln!` PANICS when stderr
/// cannot be written (the shell pipes the output to `head`, which exits after
/// a few lines => the write fails with EPIPE).  A panic INSIDE the panic hook
/// is a DOUBLE panic: the Rust runtime ABORTS the process (SIGABRT, exit 134)
/// => the daemon died of a broken pipe while it was publishing the telemetry.
/// Here the write NEVER panics: the error of the write is ignored on purpose
/// (there is nowhere else to report it: the pipe is already broken).
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let hilo = std::thread::current()
            .name()
            .unwrap_or("<sin nombre>")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let _ = writeln!(
            std::io::stderr(),
            "[megadaemon][PANIC] hilo={} panic={}\n{}",
            hilo,
            info,
            backtrace
        );
    }));
}

/// Prints a JSON result WITHOUT ever panicking and with a machine-readable
/// verdict on the FIRST line.
///
/// WHY (measured on the owner's phone, 2026-12-08):
/// * the shell pipes the output of the daemon to `head -6`, which exits after
///   six lines => the next write fails with EPIPE => `println!` PANICS => (with
///   the old hook) the process aborted with SIGABRT.  A broken pipe is not a
///   failure of the command, so the write must not panic.
/// * the scripts read the result with a pattern like `'"ok":true'`: the pretty
///   JSON prints `"ok": true` (WITH a space) and the pattern never matched =>
///   the phone said "the report was NOT uploaded" while it had been uploaded.
///   The verdict line is compact (`"ok":true`) and comes FIRST, so a reader
///   that only takes the first lines still gets the outcome.
fn emitir_json(v: &serde_json::Value) {
    let mut veredicto = serde_json::Map::new();
    veredicto.insert(
        "ok".to_string(),
        serde_json::json!(v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false)),
    );
    if let Some(b) = v.get("verificado").and_then(|x| x.as_bool()) {
        veredicto.insert("verificado".to_string(), serde_json::json!(b));
    }
    let stdout = std::io::stdout();
    let mut h = stdout.lock();
    let _ = writeln!(
        h,
        "{}",
        serde_json::json!(serde_json::Value::Object(veredicto))
    );
    let _ = writeln!(h, "{}", serde_json::to_string_pretty(v).unwrap_or_default());
    let _ = h.flush();
}

fn main() {
    install_panic_hook();
    // MEASURED (2026-11-25, mobile): the daemon announced the SHA of the binary
    // DISK while running another one in memory (7 hours lag, login
    // broken).  The photo of the binary in service is taken first, before
    // that nothing can replace the file.
    megadaemon_core::self_update::fijar_identidad_de_arranque();
    // MEASURED (2026-12-05): the OOM killer took the daemon and the tunnel
    // while two lanes measured models at the same time.  The control plane
    // (this process, the tunnel, its watchdog and the keeper) is protected
    // from the first instruction: it is the only thing that can bring the
    // phone back.
    megadaemon_core::presion::proteger_control_plano();
    // MEASURED (2026-12-05, mobile): when starting up there are no children in flight, so
    // that ALL the zombies left over from the previous life are collected.
    let _ = megadaemon_core::sys::reaper::recolectar_zombis(0);
    // MEASURED (2026-12-05): 48 MB of real, non-swappable RAM for critical work
    // (the API and channel publishing) when mobile chokes.
    let _ = megadaemon_core::sys::memoria::reservar(48 * 1024 * 1024);
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        std::process::exit(1);
    }

    match args[1].as_str() {
        // MEASURED (2026-12-04, the boss): «replace the shell with Rust and
        // integrate it into MegaDaemon.  The supervisor, the keeper and the tunnel already
        // already WRITTEN in Rust (`movil/supervisor.rs`, `movil/keeper.rs`)
        // but they were not reachable: the mobile still had 1,927 shell lines.
        // These subcommands replace `99-megadaemon.sh`,
        // `97-megadaemon-keeper.sh`, and `98-cloudflared.sh`.
        "ctl" => {
            let code = megadaemon_core::ctl::run_cli(&args[2..]);
            std::process::exit(code);
        }
        "probe-hw" => {
            let v = megadaemon_core::ctl::run_probe_hw_json();
            println!("{}", serde_json::to_string(&v).unwrap_or_default());
        }
        "probe-npu" => {
            // MEASURED (2026-12-11, the phone): this is the CHILD process that
            // loads the vendor libraries (the NPU HAL, libneuralnetworks.so,
            // the Mali OpenCL/Vulkan drivers).  The daemon NEVER loads them:
            // it spawns this child, reads its JSON and forgets it.  A crash
            // of the HAL kills THIS process, not the daemon.
            let carga = megadaemon_core::npu_bridge::probe_carga_dinamica();
            println!(
                "{}",
                serde_json::to_string(&carga).unwrap_or_else(|_| "{}".to_string())
            );
        }
        "supervisor" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            if megadaemon_core::ctl::is_paused(&cfg.prefix) {
                eprintln!(
                    "supervisor: PAUSED sentinel active at {}; exiting cleanly",
                    cfg.prefix.display()
                );
                return;
            }
            megadaemon_core::mobile::supervisor::correr(&cfg);
        }
        "keeper" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            if megadaemon_core::ctl::is_paused(&cfg.prefix) {
                eprintln!(
                    "keeper: PAUSED sentinel active at {}; exiting cleanly",
                    cfg.prefix.display()
                );
                return;
            }
            megadaemon_core::mobile::keeper::correr(&cfg);
        }
        "tunel" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            megadaemon_core::mobile::supervisor::correr_tunel(&cfg);
        }
        // MEASURED (2026-12-07, lane N3): the natives of `91-adb-tcp.sh` and of
        // the Antigravity backlog already existed (`movil/adb.rs` and
        // `movil/antigravity.rs`), but they were only reachable through
        // `megadaemon-movil`, a binary that the CI does NOT publish for the
        // phone => ON THE DEVICE the native path did not exist and the shell
        // was the only way.  These two subcommands put them in
        // `megadaemon-core`, the binary that IS installed in the prefix.
        //
        //   megadaemon-core adb-tcp [on|off|status|watch]
        //   megadaemon-core antigravity [run|status|catchup|supervisor]
        "adb-tcp" | "adb" => {
            let acfg = megadaemon_core::mobile::adb::ConfigAdb::desde_entorno();
            match args.get(2).map(|s| s.as_str()).unwrap_or("watch") {
                "on" | "enable" => {
                    let ok = megadaemon_core::mobile::adb::enable(&acfg);
                    std::process::exit(if ok { 0 } else { 1 });
                }
                "off" | "disable" => {
                    megadaemon_core::mobile::adb::disable(&acfg);
                    std::process::exit(0);
                }
                "status" => {
                    let v = megadaemon_core::mobile::adb::status(&acfg);
                    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                    std::process::exit(0);
                }
                "watch" => megadaemon_core::mobile::adb::correr(&acfg),
                otro => {
                    eprintln!(
                        "uso: megadaemon-core adb-tcp [on|off|status|watch] (recibido: {otro})"
                    );
                    std::process::exit(2);
                }
            }
        }
        "antigravity" => {
            // The Config of Antigravity is ANOTHER type than the one of the
            // mobile: it reads `AGY_ROOT` and `ANTIGRAVITY_*` with the SAME
            // names and the SAME defaults as the shell did.
            let acfg = megadaemon_core::mobile::antigravity::Config::desde_entorno();
            match args.get(2).map(|s| s.as_str()).unwrap_or("supervisor") {
                "run" | "once" | "ciclo" => {
                    let informe = megadaemon_core::mobile::antigravity::correr_ciclo(&acfg);
                    let v = informe.a_json(&acfg);
                    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                    // A failure NEVER exits 0 (the codes are the shell's:
                    // 75 = another cycle is running, 78 = preflight, 124 =
                    // timeout, 1 = the cycle failed).
                    std::process::exit(if informe.ok {
                        0
                    } else if informe.rc != 0 {
                        informe.rc
                    } else {
                        1
                    });
                }
                "status" => {
                    let v = megadaemon_core::mobile::antigravity::estado(&acfg);
                    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                    std::process::exit(0);
                }
                "catchup" => {
                    let hechos = megadaemon_core::mobile::antigravity::ejecutar_catchup(&acfg);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&hechos).unwrap_or_default()
                    );
                    std::process::exit(0);
                }
                "supervisor" | "watch" => {
                    megadaemon_core::mobile::antigravity::correr_supervisor(&acfg)
                }
                otro => {
                    eprintln!(
                        "uso: megadaemon-core antigravity [run|status|catchup|supervisor] (recibido: {otro})"
                    );
                    std::process::exit(2);
                }
            }
        }
        "cockpit" => {
            let port = args
                .get(2)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(3000);
            // v15 (W0): autonomous voice loop.  Explicit opt-in
            // (MEGADAEMON_VOICE=1): 1 action per tick, cooldown, hourly budget,
            // per hour and NEVER restarts or new processes.
            megadaemon_core::voice_runtime::spawn_autonomous_loop();
            // MEASURED (2026-12-04, the boss): the tasks that the owner
            // ASSIGNS to the daemon are worked on BY the daemon: the worker
            // takes the queued tasks and runs them with a free provider of
            // the rotation (the owner does not have to drive them).
            megadaemon_core::assigned_task_daemon::spawn_worker();
            // v18: PERMANENT auto-update ("always self-update").
            // always"). The thread checks the release manifest,
            // Download only if there is a new version, verify the SHA-256 and
            // leave the previous one in `.prev`.  It is deactivated with
            // MD_NO_AUTO_UPDATE=1.  After installing, it comes out with code 10 yes
            // There is a supervisor (to relaunch it with the new binary).
            {
                let ruta = std::env::var("MEGADAEMON_BIN").ok().unwrap_or_else(|| {
                    if cfg!(target_os = "android") {
                        // MEASURED (2026-11-23, mobile): the path was in
                        // `/data/local/tmp/megadaemon/megadaemon-core`, which is
                        // VOLATILE: the binary now lives in
                        // `/data/adb/megadaemon/megadaemon-core` => the
                        // auto-updater could not find the file and
                        // responded "the sha256 of the file could not be calculated
                        // installed binary" => the phone NEVER updated
                        // never (continued on d7d72f1 with the release of 6d8bc56
                        // already published).
                        // Now the route leaves from the same place as the
                        // supervisor and the environment repairman.
                        megadaemon_core::repair_environment::Config::del_entorno().binario()
                    } else {
                        std::env::current_exe()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|_| "megadaemon-core".to_string())
                    }
                });
                // The path is copied before it is consumed: the launcher takes it
                // remains (move) and the log wants it for the event of
                // startup event.
                let binario_registrado = ruta.clone();
                megadaemon_core::self_update::lanzar_auto_actualizador(
                    std::path::PathBuf::from(ruta),
                    // 30 min: the phone is up to date with the latest build without
                    // depend on reboots.  Can be extended with
                    // MD_AUTO_UPDATE_INTERVAL_MIN.
                    30,
                );
                // v18: AGENT SECRETS (OpenRouter, GitHub) COME FROM
                // GOOGLE DRIVE and the device installs them only in its vault
                // 0600: no one types a key on the mobile screen.
                //
                // MEASURED (2026-12-03, mobile): on mobile the supervisor is the
                // SCRIPT (`99-megadaemon.sh`), NOT the
                // `megadaemon-movil supervise` => the supervisor thread
                // Rust (which does install the secrets) did not run and the
                // secrets did NOT install themselves.  This cockpit thread
                // installs them the same, with the same cadence (every 12 shifts
                // 30 s = 6 min) and the same "once" warning if Drive
                // is unavailable.
                {
                    let cfg = megadaemon_core::mobile::Config::desde_entorno();
                    if let Err(e) = std::thread::Builder::new()
                        .name("md-secretos-drive".to_string())
                        .spawn(move || {
                            let mut estado =
                                megadaemon_core::mobile::supervisor::EstadoSecretos::default();
                            let mut turno =
                                megadaemon_core::mobile::supervisor::CADA_CUANTOS_SECRETOS;
                            loop {
                                std::thread::sleep(std::time::Duration::from_secs(30));
                                turno = turno.wrapping_add(1);
                                let _ = megadaemon_core::mobile::supervisor::asegurar_secretos(
                                    &cfg,
                                    &mut estado,
                                    turno,
                                );
                            }
                        })
                    {
                        eprintln!("no se pudo arrancar el hilo md-secretos-drive: {e}");
                    }
                }
                // The watchdog is installed ONLY (the daemon runs as root on
                // `/data/local/tmp`): Magisk runs it on every boot and relaunches
                // the daemon when the auto-update leaves it with
                // code 10. Without this, the update is installed but not
                // goes into service until the next reboot.
                megadaemon_core::supervisor::asegurar_supervisor();
                // MEASURED (2026-11-23): the dev log was
                // empty at startup (it was only written when auto-updating and
                // when instrumenting) => the UI painted “No events” although the
                // daemon had been alive for hours.  The boot is recorded.
                megadaemon_core::devlog::append(
                    "arranque",
                    serde_json::json!({
                        "build": megadaemon_core::self_update::build_commit(),
                        "binario": binario_registrado,
                        "puerto": port,
                        "version": env!("CARGO_PKG_VERSION"),
                    }),
                );
                // MEASURED (2026-11-23, quality audit): the task queue
                // was saved to disk (`task_scheduler::persist`), but
                // `task_scheduler::restore` was NEVER called anywhere in the
                // crate => every daemon restart (or every auto-update
                // with code 10) it started with the EMPTY queue.  The work in
                // course was lost with each restart, contrary to what the
                // doc of the module ("a reboot does not lose work in progress").
                let tareas = megadaemon_core::task_scheduler::restore();
                if tareas > 0 {
                    eprintln!("task_scheduler: {tareas} tarea(s) restauradas de la cola en disco");
                }
                // MEASURED (2026-11-23): the URL of the public tunnel is EPHIMERA
                // (trycloudflare changes at each startup) and who coordinates
                // From the outside there is no way to find it.  The mobile
                // ADVERTISE here: post a "beat" with its URL on the board
                // (Drive) => the fleet always finds it, although the
                // Internet goes down and the URL changes when you return.
                if let Ok(dir) = std::env::var("MEGADAEMON_STATE_DIR") {
                    // MEASURED (2026-11-23): Supervisor writes the URL to
                    // `$PREFIX/tunnel.url` and the daemon looked for it in
                    // `$STATE_DIR/tunnel.url` => the phone was NEVER advertised
                    // on the board => the fleet couldn't find it.
                    // The TWO sites are looked at (the supervisor's is in charge).
                    let prefijo = std::env::var("MEGADAEMON_PREFIX")
                        .unwrap_or_else(|_| "/data/adb/megadaemon".to_string());
                    let candidatas = [
                        std::path::Path::new(&prefijo).join("tunnel.url"),
                        std::path::Path::new(&dir).join("tunnel.url"),
                    ];
                    for tunel in candidatas.iter() {
                        let Ok(txt) = std::fs::read_to_string(tunel) else {
                            continue;
                        };
                        let url = txt.trim().to_string();
                        if url.starts_with("http") {
                            let cuerpo = serde_json::json!({
                                "url": url,
                                "puerto": megadaemon_core::cockpit_server::puerto_mcp(),
                                "inst": megadaemon_core::mesh::instance_id_de(&dir),
                                "node": megadaemon_core::resonance::nodo_actual(),
                                "caps": megadaemon_core::capability::registry()
                                    .iter()
                                    .map(|c| c.id)
                                    .collect::<Vec<&str>>(),
                            });
                            if let Ok(mut t) = megadaemon_core::resonance::Tablon::abrir(&dir) {
                                t.publicar("latido", cuerpo);
                            }
                            break;
                        }
                    }
                }
                // v21: CONTINUOUS TUNNEL ADVERTISEMENT.
                //
                // MEASURED (2026-11-25): Cloudflare quick tunnel generates
                // a new RANDOM URL every time you reconnect (and
                // reconnects when switching WiFi/mobile data, losing signal,
                // or upon death cloudflared).  Previously the URL was only published
                // on daemon STARTUP => root was stuck for hours with a
                // Dead URL without knowing that there was a living one.
                //
                // Here we watch `tunnel.url` and publish to the Drive
                // Drive as soon as it changes (and every 5 min so that the "beat"
                // stay fresh).  Root reads it with tools/ver-tunel.py and
                // connects only: this is the equivalent of "mosh" here, where
                // what migrates is the URL, not the IP.
                {
                    let dir = std::env::var("MEGADAEMON_STATE_DIR")
                        .unwrap_or_else(|_| megadaemon_core::cockpit_server::state_dir());
                    let dir2 = dir.clone();
                    let _ = std::thread::Builder::new()
                        .name("anuncio-tunel".to_string())
                        .spawn(move || {
                            let mut ultima: String = String::new();
                            let mut ultimo_publicado = std::time::Instant::now();
                            loop {
                                // The current URL: that of the daemon, or that of the
                                // watchdog if the daemon has not written it.
                                let mut url = String::new();
                                for cand in [
                                    format!("{dir2}/tunnel.url"),
                                    format!("{dir2}/../tunnel.url"),
                                    "/data/adb/megadaemon/tunnel.url".to_string(),
                                ] {
                                    if let Ok(t) = std::fs::read_to_string(&cand) {
                                        let t = t.trim().to_string();
                                        // MEASURED (2026-12-01, boss mobile):
                                        // `tunnel.url` ended up holding
                                        // "https://api.trycloudflare.com" (the
                                        // Cloudflare API URL, NOT a
                                        // tunnel) => the daemon advertised it to
                                        // the fleet and published it as
                                        // presence marker: root
                                        // connected to a URL that was not from
                                        // mobile.  Here it is filtered with the
                                        // SAME criteria used by the rest of the
                                        // daemon (`autorreparacion`).
                                        if t.starts_with("https://")
                                            && megadaemon_core::self_repair::url_tunel_valida(&t)
                                        {
                                            url = t;
                                            break;
                                        }
                                        if t.starts_with("https://") {
                                            eprintln!(
                                                "tunel anunciado: NO, {t} no es un túnel (API de Cloudflare)"
                                            );
                                        }
                                    }
                                }
                                // MEASURED (2026-12-03): the heartbeat was only
                                // published when the URL CHANGED => the node's
                                // "last seen" went stale
                                // (the PC appeared 5 days later) although the
                                // node was still alive. Now it refreshes
                                // every 5 minutes even if the URL does not change.
                                let cambia = !url.is_empty() && url != ultima;
                                let caduca = std::time::Instant::now()
                                    .duration_since(ultimo_publicado)
                                    >= std::time::Duration::from_secs(300);
                                if !url.is_empty() && (cambia || caduca) {
                                    if cambia {
                                        ultima = url.clone();
                                    }
                                    ultimo_publicado = std::time::Instant::now();
                                    let cuerpo = serde_json::json!({
                                        "url": url,
                                        "puerto": megadaemon_core::cockpit_server::puerto_mcp(),
                                        "build": megadaemon_core::self_update::build_commit(),
                                        "inst": megadaemon_core::mesh::instance_id_de(&dir2),
                                        "node": megadaemon_core::resonance::nodo_actual(),
                                        "caps": megadaemon_core::capability::registry()
                                            .iter()
                                            .map(|c| c.id)
                                            .collect::<Vec<&str>>(),
                                    });
                                    if let Ok(mut t) =
                                        megadaemon_core::resonance::Tablon::abrir(&dir2)
                                    {
                                        t.publicar("latido", cuerpo);
                                        eprintln!("tunel anunciado: {url}");
                                    }
                                    // And the PRESENCE MARKER on Drive: this is
                                    // what root follows (tools/ver-tunel.py)
                                    // to migrate only when the URL changes.
                                    match megadaemon_core::diagnostics::publicar_presencia(&url) {
                                        Ok(_) => eprintln!("presencia publicada: {url}"),
                                        Err(e) => eprintln!("presencia: no se pudo publicar: {e}"),
                                    }
                                }
                                // Every 60s: The thread checks the URL and if
                                // has changed, the republic (in case the
                                // first attempt failed with no network).
                                std::thread::sleep(std::time::Duration::from_secs(60));
                            }
                        })
                        .map_err(|e| eprintln!("anuncio de tunel: no se pudo arrancar: {e}"));
                }
                // v18: syncs Antigravity unified runtime on startup.
                if let Err(e) = megadaemon_core::antigravity_clone::unificar_runtime() {
                    eprintln!("antigravity: runtime no unificado: {e}");
                }
                // v20: COORDINATION BUS deploys on startup.
                // MEASURED (2026-11-23): nobody called `Mesh::attach` =>
                // `mesh_board.json` was never created and ALL instances
                // reported "Coordination bus not deployed": the
                // swarm did not exist even if the bus code was
                // whole.  Now start the ES daemon and deploy the bus.
                {
                    let dir = std::env::var("MEGADAEMON_STATE_DIR")
                        .unwrap_or_else(|_| megadaemon_core::cockpit_server::state_dir());
                    match megadaemon_core::mesh::desplegar_bus(&dir) {
                        Ok(v) => eprintln!(
                            "bus: desplegado (instancia {}, rol {})",
                            v.get("instancia").and_then(|x| x.as_str()).unwrap_or("?"),
                            v.get("rol").and_then(|x| x.as_str()).unwrap_or("?")
                        ),
                        Err(e) => eprintln!("bus: no se pudo desplegar: {e}"),
                    }
                    // MEASURED (2026-12-03): the WORKER of the plank
                    // shared board existed but NOBODY STARTED IT =>
                    // tasks that another node published stayed on
                    // "queued" without ever being executed ("these things are
                    // ignore"). Now the daemon starts it.
                    let _bus_worker = megadaemon_core::bus_ejecutor::bucle(1, Some(dir.as_str()));

                    // And the SQLite dashboard worker: claims only the
                    // queued tasks and executes them (the "Claim" button was the
                    // only way for someone to take them).
                    let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
                    let _board_worker = megadaemon_core::coordination::worker(1, sd.as_deref());

                    // Heartbeat: every 45 s the presence on the board is renewed,
                    // so that the other nodes see this instance alive.
                    let _ = std::thread::Builder::new()
                        .name("mesh-latido".to_string())
                        .spawn(move || loop {
                            std::thread::sleep(std::time::Duration::from_secs(45));
                            let _ = megadaemon_core::mesh::latido(&dir);
                        })
                        .map_err(|e| eprintln!("bus: no se pudo arrancar el latido: {e}"));
                }

                // v19: Antigravity instrumentation is AUTOMATIC.
                // The daemon checks every minute (cheap: metadata, not
                // 181 MB hashes) and re-instrument what's missing:
                // if the app restores its `.so`, it is re-applied without anyone touching
                // nothing.  This is what was missing to "start Antigravity"
                // noticed (user complaint, 2026-11-23).
                if megadaemon_core::effective_config::bool_de(
                    "instrumentacion_agy.automatica",
                    true,
                ) {
                    let puerto =
                        megadaemon_core::effective_config::u64_de("general.puerto_gateway", 9090)
                            as u16;
                    let _ = std::thread::Builder::new()
                        .name("instrumentacion-agy".to_string())
                        .spawn(move || {
                            megadaemon_core::agy_instrumentation::bucle_automatico(puerto)
                        })
                        .map(|_| {
                            eprintln!(
                                "instrumentación AGY: ciclo automático cada 60 s (configurable)"
                            );
                        })
                        .map_err(|e| {
                            eprintln!("instrumentación AGY: no se pudo arrancar el ciclo: {e}");
                        });
                }
            }
            // v21: the daemon PUBLISHES ITS DIAGNOSIS to Drive every N min.
            //
            // MEASURED (2026-11-25): the diagnosis depended on the
            // user paste text in the chat.  With this the mobile publishes
            // its state (processes, ports, /health, stack, binary, log, and
            // shim NDJSON) to `MegaDaemon/diagnostico/<node>/` and
            // root reads it from the sandbox with tools/leer-diagnostico.py:
            // without ADB, without tunnel and without gluing anything.
            {
                let min = megadaemon_core::effective_config::u64_de("diagnostico.publicar_min", 30);
                if min > 0 {
                    megadaemon_core::diagnostics::publicar_periodico(min);
                    eprintln!("diagnostico: publicación en Drive cada {min} min");
                }
            }
            // v17: DRIVE TELEMETRY + CONNECTION DATA.
            //
            // MEASURED (2026-11-26): when the mobile tunnel falls (the quick
            // tunnel changes hostname and the canonical relay goes down), the
            // sandbox remains BLIND and must be diagnosed "by hand".  with this
            // the mobile PUSHES its status and connection data to Drive ⇒ the
            // root can read them from wherever he is, without depending on the tunnel.
            // Interval doubles automatically in power-save mode (low battery).
            {
                let min = megadaemon_core::effective_config::u64_de("telemetria.publicar_min", 15);
                if min > 0 {
                    megadaemon_core::telemetria::publicar_periodico(min);
                    eprintln!("telemetria: publicación en Drive cada {min} min");
                }
            }
            // v17: the BUS WORKER pulls orders from the board (Drive) and the
            // execute.  This is what allows you to control the mobile phone and its apps
            // (even in the foreground) WITHOUT anyone having to be there
            // connected: the bus is the single point of contact.
            {
                let min = megadaemon_core::effective_config::u64_de("bus.ciclo_min", 10);
                if min > 0 {
                    megadaemon_core::bus_ejecutor::bucle(min, None);
                    eprintln!("bus: worker de ordenes cada {min} min");
                }
            }
            // v23: the SELF-IMPROVEMENT CYCLE of the delegation engine.
            //
            // MEASURED (2026-12-03): the settings proposed by the engine (turn off
            // the burned account, activate the free one without use, raise or lower
            // priority for your success rate, lower the budget if
            // exceeded) were only applied MANUALLY from the UI => the engine
            // It got better on its own.  Here a thread applies them alone and persists them.
            {
                let min = megadaemon_core::effective_config::u64_de("delegacion.ciclo_min", 30);
                if min > 0 {
                    let _ = std::thread::Builder::new()
                        .name("md-delegacion".to_string())
                        .spawn(move || {
                            // The first cycle waits a bit: let the
                            // daemon come up and the engine deploy.
                            std::thread::sleep(std::time::Duration::from_secs(60));
                            let mut ultima_config: u64 = 0;
                            loop {
                                let r = megadaemon_core::webui::ciclo_automejora();
                                let n = r
                                    .get("ajustes_aplicados")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                if n > 0 {
                                    eprintln!("delegacion: {n} ajuste(s) aplicado(s) por el ciclo automatico");
                                }
                                // MEASURED (2026-12-03): the engine also CREATES
                                // configuration: learn from use, from
                                // boss's experience, mistakes and
                                // the research (the living catalog).  His
                                // cadence is ITS OWN (`auto_mejora.intervalo_min`),
                                // not that of the delegation cycle.
                                let ahora = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                let cada = megadaemon_core::effective_config::u64_de(
                                    "auto_mejora.intervalo_min",
                                    60,
                                )
                                .max(5);
                                if ahora.saturating_sub(ultima_config) >= cada * 60 {
                                    ultima_config = ahora;
                                    let c = megadaemon_core::agent_ajustes::ciclo();
                                    let k = c.get("applied").and_then(|v| v.as_u64()).unwrap_or(0);
                                    if k > 0 {
                                        eprintln!(
                                            "self-tuning: {k} adjustment(s) applied by the automatic cycle"
                                        );
                                    }
                                }
                                // The delegation cycle interval is
                                // reread each turn: the knob is live.
                                let paso = megadaemon_core::effective_config::u64_de(
                                    "delegacion.ciclo_min",
                                    30,
                                )
                                .max(1);
                                std::thread::sleep(std::time::Duration::from_secs(paso * 60));
                            }
                        })
                        .map_err(|e| eprintln!("delegacion: no se pudo arrancar el ciclo: {e}"));
                }
            }
            // v21: the daemon RECONCILIATES ITS OWN STACK at boot and each
            // 10 min.
            //
            // MEASURED (2026-11-25, mobile): the binary was updated but the
            // supervisor stayed old (with the VOLATILE prefix) => could not
            // find the binary => could not relaunch the daemon => phone
            // without daemon and in a reboot loop.  In addition, the Web UI served
            // It was V1 (7 views, without Antigravity) because the HTML on disk
            // was old.
            //
            // Here the daemon carries INSIDE the supervisor, the keeper, the
            // Antigravity scripts, and the Web UI (see `stack`), and rewrites
            // whatever differs.  It is idempotent and does nothing if everything is
            // in your place.  If the supervisor changes, he is killed so that
            // load the new version (the keeper revives it).
            {
                let _ = std::thread::Builder::new()
                    .name("stack-reconciliacion".to_string())
                    .spawn(|| {
                        let cfg = megadaemon_core::stack::Config::del_entorno();
                        // On a PC (non-Android) do not touch `/data/adb`.
                        let puede = cfg.android
                            || std::fs::create_dir_all(&cfg.prefijo).is_ok();
                        if !puede {
                            return;
                        }
                        loop {
                            let inf = megadaemon_core::stack::reconciliar(&cfg);
                            if inf.cambio() {
                                eprintln!("stack: {}", inf.linea());
                                for e in &inf.escritos {
                                    eprintln!("stack: escrito {e}");
                                }
                                for (r, m) in &inf.fallidos {
                                    eprintln!("stack: FALLO {r}: {m}");
                                }
                                if inf.supervisor_cambiado {
                                    let ok = megadaemon_core::stack::reiniciar_supervisor();
                                    eprintln!(
                                        "stack: el supervisor cambio y se reinicio={ok} (lo revive el keeper)"
                                    );
                                }
                            }
                            // MEASURED (2026-11-25, mobile): with the battery in
                            // "seal" (<20% without charger) reconciliation
                            // is spaced out: it is discretionary work and it only
                            // It matters that the stack is in place.
                            let espera = if megadaemon_core::battery_advanced::modo_ahorro_activo() {
                                1800
                            } else {
                                600
                            };
                            std::thread::sleep(std::time::Duration::from_secs(espera));
                        }
                    })
                    .map_err(|e| eprintln!("stack: no se pudo arrancar la reconciliacion: {e}"));
            }
            // v22: the daemon SELF-REPAIRS.
            //
            // MEASURED (2026-11-28, mobile): the process mess (4
            // supervisors, 4 watchdogs, 5 cloudflared, 6 daemons,
            // load1=58) was done by the keeper, which counts as "dead" when
            // supervisor when he cannot read his cmdline (SELinux) and
            // relaunches BEHIND the one who is already alive.  And the tunnel URL is
            // I was left with the one from the API (api.trycloudflare.com) => the mobile
            // no public URL.  All of this is detected and fixed by itself.
            // daemon, every N minutes, with budget (max per hour),
            // "already restored" marker, and increasing backoff => does NOT
            // loop.
            {
                let min =
                    megadaemon_core::effective_config::u64_de("autorreparacion.ciclo_min", 10);
                if min > 0 {
                    match megadaemon_core::self_repair::bucle(min) {
                        Ok(_) => eprintln!("autorreparacion: ciclo automatico cada {min} min"),
                        Err(e) => eprintln!("autorreparacion: no se pudo arrancar el ciclo: {e}"),
                    }
                }
                // The AGENTIC layer on top of the deterministic one: it checks
                // whether the repair WORKED, remembers what worked and asks
                // the model when a symptom survives every known remedy.
                let min_agente = megadaemon_core::effective_config::u64_de(
                    "autorreparacion.agente_ciclo_min",
                    20,
                );
                if min_agente > 0 {
                    match megadaemon_core::agent_repair::bucle(min_agente) {
                        Ok(_) => {
                            eprintln!("reparacion-agente: ciclo automatico cada {min_agente} min")
                        }
                        Err(e) => eprintln!("reparacion-agente: no se pudo arrancar el ciclo: {e}"),
                    }
                }
                // The configuration can ARRIVE through Google Drive: it is the
                // one channel that does not go through the tunnel, so the
                // fleet can reconfigure the phone even when the tunnel is
                // dead.
                let min_drive =
                    megadaemon_core::effective_config::u64_de("auto_mejora.drive_ciclo_min", 15);
                if min_drive > 0 {
                    match megadaemon_core::config_drive::bucle(min_drive) {
                        Ok(_) => {
                            eprintln!(
                                "config-drive: lee la configuracion de Drive cada {min_drive} min"
                            )
                        }
                        Err(e) => eprintln!("config-drive: no se pudo arrancar el ciclo: {e}"),
                    }
                }
                // The system RECONFIGURES itself from its own evidence
                // (usage, experience, errors and research).
                let min_mejora =
                    megadaemon_core::effective_config::u64_de("auto_mejora.intervalo_min", 60);
                if min_mejora > 0 {
                    match megadaemon_core::auto_config::ciclo(min_mejora) {
                        Ok(_) => {
                            eprintln!("mejora: el sistema reconfigura solo cada {min_mejora} min")
                        }
                        Err(e) => eprintln!("mejora: no se pudo arrancar el ciclo: {e}"),
                    }
                }
            }
            // v19 — Brightness: the watcher (policy shim) keeps
            // brightness in MANUAL and at maximum, and respects what the user does
            // with the system buttons.  It only starts on an Android mobile
            // (in the cloud there is no screen) and it can be turned off with
            // MEGADAEMON_BRILLO=0.
            {
                let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
                let r = megadaemon_core::brightness::arrancar_si_movil(sd.as_deref());
                if r.get("accion").and_then(|v| v.as_str()) == Some("vigilante_arrancado") {
                    eprintln!(
                        "brillo: vigilante arrancado (intervalo {} s)",
                        r.get("intervalo_s").and_then(|v| v.as_u64()).unwrap_or(0)
                    );
                }
            }
            if let Err(e) = cockpit_server::run_server(port) {
                eprintln!("Cockpit server error: {}", e);
                std::process::exit(1);
            }
        }

        "mcp-server" => {
            // The worker of the assigned tasks also runs here: a task that
            // was queued (run_now=false) is taken by the daemon itself.
            megadaemon_core::assigned_task_daemon::spawn_worker();
            mcp_server::run_stdio_mcp_server();
        }

        // v17 — auto-update WITHOUT curl or wget (the mobile phone does not have them).
        //
        // `megadaemon-core update`         -> checks and installs
        // `megadaemon-core update --check` -> check only (1 request)
        //
        // Exit code 10 = "new version installed" => the
        // supervisor restarts the daemon with the new binary.
        // `megadaemon-core self-test` — startup SELF-TEST.
        //
        // MEASURED 2026-11-25 (user: "it doesn't break at every
        // auto-update"): The auto-updater checked the SHA-256 of the
        // binary downloaded, but NOT for the binary to BOOT.  an asset
        // corrupted in the release (or a binary that does not boot on that mobile)
        // was installed and the mobile was left without a daemon: the copy to
        // `.prev` existed, but no one restored it.
        //
        // This command does a minimal boot (state dir, write,
        // configuration, SHA-256) WITHOUT network and WITHOUT opening the cockpit, and print
        // a marker. The auto-updater runs it on `.new` BEFORE
        // installing it: if it fails to boot, nothing is installed.
        // The agentic self-repair, on demand: it detects, repairs, verifies
        // and learns.
        "agent-repair" => {
            let informe = megadaemon_core::agent_repair::ciclo();
            println!(
                "{}",
                serde_json::to_string_pretty(&informe).unwrap_or_default()
            );
        }
        "self-test" => match megadaemon_core::self_update::autocomprobacion() {
            Ok(marca) => {
                println!("{marca}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("SELFTEST-FALLO: {e}");
                std::process::exit(1);
            }
        },

        "update" => {
            let solo_comprobar = args.iter().any(|a| a == "--check");
            let ruta = std::env::var("MEGADAEMON_BIN")
                .ok()
                .unwrap_or_else(|| "/data/local/tmp/megadaemon/megadaemon-core".to_string());
            let rc = megadaemon_core::self_update::cli(std::path::Path::new(&ruta), solo_comprobar);
            std::process::exit(rc);
        }

        // v17 — `probe` and `channel` in the MAIN binary.
        //
        // MEASURED on 2026-11-21: the mobile does NOT have curl, it does NOT have wget
        // (`toybox wget` -> "Unknown command", rc=127) and `channel-publish`
        // could not be installed (its download also used wget).  Result:
        // the recovery script's health probe ALWAYS gave 0 and the
        // channel was never published => the mobile phone seemed dead while it was alive.
        //
        // Now the daemon binary itself acts as a probe and publisher:
        // zero external dependencies on mobile.
        "probe" => {
            // `megadaemon-core probe <url>`  -> prints the HTTP status code.
            let url = args.get(2).map(|s| s.as_str()).unwrap_or("");
            if url.is_empty() {
                eprintln!("uso: megadaemon-core probe <url>");
                std::process::exit(2);
            }
            let (code, es_daemon, detalle) = megadaemon_core::channel::probe_url_detalle(url);
            // In stdout, ONLY the number: it is what the scripts read.
            println!("{code}");
            if !detalle.is_null() {
                eprintln!("{}", serde_json::to_string(&detalle).unwrap_or_default());
            }
            std::process::exit(if es_daemon { 0 } else { 1 });
        }

        "channel" => {
            // `megadaemon-core channel publish` -> publishes the channel state.
            // `megadaemon-core channel probe <url>` -> alias of `probe`.
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("publish");
            match sub {
                "probe" => {
                    let url = args.get(3).map(|s| s.as_str()).unwrap_or("");
                    let (code, es_daemon, _) = megadaemon_core::channel::probe_url_detalle(url);
                    println!("{code}");
                    std::process::exit(if es_daemon { 0 } else { 1 });
                }
                "publish" => {
                    let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
                    let mut out =
                        megadaemon_core::channel::publish(sd.as_deref(), None, None, None, None);
                    // MEASURED (2026-12-05, the boss's mobile): This subcommand is
                    // the one they call the guardian and the installer, and ONLY published
                    // the paste: the repo (canonical discovery point) was
                    // I was left with a URL from two weeks ago and the sandbox was losing
                    // the mobile after a restart.  Now also publish to the repo
                    // and VERIFIES it by reading it back.
                    let repo = megadaemon_core::channel::publicar_y_verificar(sd.as_deref(), None);
                    // MEASURED (2026-12-08, the owner's phone): the publication to
                    // the repo was judged by the EXIT CODE only and this arm
                    // always ended with 0 => a channel that was NOT published (or
                    // NOT verified) looked like a success.  Now the exit code
                    // says what happened and the JSON carries the real cause.
                    let repo_ok = repo["ok"].as_bool().unwrap_or(false)
                        && repo["verificado"].as_bool().unwrap_or(false);
                    if let Some(o) = out.as_object_mut() {
                        o.insert("repo".to_string(), repo.clone());
                        o.insert("verificado".to_string(), serde_json::json!(repo_ok));
                    }
                    emitir_json(&out);
                    std::process::exit(if repo_ok { 0 } else { 1 });
                }
                _ => {
                    eprintln!("uso: megadaemon-core channel [publish|probe <url>]");
                    std::process::exit(2);
                }
            }
        }

        // v17 — Hash of a file: the mobile does NOT have `sha256sum` (the shell
        // Android is a toybox and it doesn't come with it) ⇒ the installer needs a way
        // NATIVE to calculate the SHA-256 to verify the bundle by value.
        //   megadaemon-core hash <file> [<file> ...]
        "hash" => {
            let rutas: Vec<String> = args.iter().skip(2).cloned().collect();
            if rutas.is_empty() {
                eprintln!("uso: megadaemon-core hash <fichero> [<fichero> ...]");
                std::process::exit(2);
            }
            let mut rc = 0;
            for ruta in rutas {
                match megadaemon_core::self_update::sha256_de_fichero(std::path::Path::new(&ruta)) {
                    Some(h) => println!("{h}  {ruta}"),
                    None => {
                        eprintln!("no se pudo leer {ruta}");
                        rc = 1;
                    }
                }
            }
            std::process::exit(rc);
        }

        // v17 — THE TOOLING OF THE PC, in NATIVE (fronts 5 and 6).
        //   megadaemon-core pc <recuperar|instalar|finalizar|conectar|relay|rom|backup> [args]
        //
        // This replaces the `deploy/phone-recover.sh` scripts,
        // `deploy/phone-recover-from-pc.sh`, `deploy/phone_finalize.sh`,
        // `deploy/install-phone.sh`, `deploy/mdo.sh`, `deploy/megadaemon-connect.sh`,
        // `deploy/relay-pc.sh`, `deploy/rom_migrate.sh`, and `deploy/backup_phone.sh`.
        //
        // MEASURED: the real transport is the NATIVE ADB client (`crate::pc::MovilAdb`
        // about `crate::adb_client`): the `adb` binary is not invoked
        // platform-tools, which was what broke the adjacent `adb`.
        "pc" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "ayuda".to_string());
            // `--timeout <sec>` (default 20).
            let timeout = std::time::Duration::from_secs(
                args.get(3)
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(20),
            );
            // The local ADB server (127.0.0.1:5037) with the serial that
            // given by `ANDROID_SERIAL`; if none, it picks automatically.
            //
            // MEASURED (2026-11-30, F5 note): the type is F5's
            // (`pc::adbio::AdbServidor`), NOT the `pc::MovilAdb` of F6: both
            // implement DIFFERENT traits with different shapes (the one from F6
            // returns `Result<String,String>` and pushes raw bytes; F5's
            // returns `Resultado<Salida>` and works with files), and the
            // functions on this front ask for F5 => with the other not
            // coerce (E0277).
            let serie = std::env::var("ANDROID_SERIAL").unwrap_or_default();
            let mut movil =
                megadaemon_core::pc::adbio::AdbServidor::nuevo("127.0.0.1:5037", &serie, timeout);
            let mut web = megadaemon_core::pc::web::WebUreq::nuevo();

            let informe = match sub.as_str() {
                "recuperar" => {
                    let o = megadaemon_core::pc::recuperar::Opciones::default();
                    megadaemon_core::pc::recuperar::recuperar(&mut movil, &mut web, &o)
                }
                "instalar" => {
                    let mut o = megadaemon_core::pc::instalar::Opciones::default();
                    o.modo = megadaemon_core::pc::instalar::Modo::Instalar;
                    megadaemon_core::pc::instalar::instalar(&mut movil, &o)
                }
                "finalizar" => {
                    let mut o = megadaemon_core::pc::instalar::Opciones::default();
                    o.modo = megadaemon_core::pc::instalar::Modo::Finalizar;
                    megadaemon_core::pc::instalar::finalizar(&mut movil, &mut web, &o)
                }
                "conectar" => {
                    let o = megadaemon_core::pc::conectar::Opciones::default();
                    match args.get(4).map(|s| s.as_str()).unwrap_or("listar") {
                        "listar" => {
                            megadaemon_core::pc::conectar::listar_herramientas(&mut web, &o)
                        }
                        "doctor" => megadaemon_core::pc::conectar::doctor(&mut web, &o),
                        "llamar" => {
                            let nombre = args.get(5).map(|s| s.as_str()).unwrap_or("");
                            let argumentos: serde_json::Value = args
                                .get(6)
                                .and_then(|s| serde_json::from_str(s).ok())
                                .unwrap_or_else(|| serde_json::json!({}));
                            megadaemon_core::pc::conectar::llamar_herramienta(
                                &mut web, &o, nombre, argumentos,
                            )
                        }
                        otro => {
                            let mut inf = megadaemon_core::pc::Informe::nuevo(format!(
                                "MEGADAEMON · conectar {otro}: uso=listar|doctor|llamar <tool> [json]"
                            ));
                            inf.ok = false;
                            inf
                        }
                    }
                }
                "relay" => {
                    let o = megadaemon_core::pc::relay::Opciones::default();
                    let mut beacon = megadaemon_core::pc::relay::BeaconLan::default();
                    megadaemon_core::pc::relay::relay(&mut web, &mut beacon, &o)
                }
                "rom" => {
                    let o = megadaemon_core::pc::rom::Opciones::default();
                    megadaemon_core::pc::rom::migrar_rom(&mut movil, &o)
                }
                "backup" => {
                    let o = megadaemon_core::pc::backup::Opciones::default();
                    megadaemon_core::pc::backup::respaldar(&mut web, &o)
                }
                otro => {
                    let mut inf = megadaemon_core::pc::Informe::nuevo(format!(
                        "MEGADAEMON · pc {otro}: uso=recuperar|instalar|finalizar|conectar|relay|rom|backup"
                    ));
                    inf.ok = false;
                    inf
                }
            };
            // Text report for humans; with `--json`, also
            // JSON for the agent.
            print!("{}", informe.texto());
            if args.iter().any(|a| a.as_str() == "--json") {
                if let Ok(txt) = serde_json::to_string_pretty(&informe) {
                    println!("{txt}");
                }
            }
            if !informe.ok {
                std::process::exit(1);
            }
        }

        // v19 — THE NATIVE RECOVERY OF THE PHONE (lane N2).
        //   megadaemon-core recuperacion <estado|verificar|recuperar|limpiar|clave|canal|doctor>
        //
        // The recovery of the phone lived in `tools/*.sh` (34 scripts, 6,424 lines
        // of shell that ran ON THE PHONE as root, under `/system/bin/sh`).  These
        // subcommands are their native replacement: the same jobs, with a REAL exit
        // code and a structured error (a failure is NEVER 0: the `rc=0` lie of the
        // shell is the anti-pattern this lane has to kill).
        //
        // The kills are made **by PID with the identity verified** (pid + starttime
        // of `/proc/<pid>/stat`); `pkill -f` does not exist in this path.
        "recuperacion" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "estado".to_string());
            if matches!(sub.as_str(), "ayuda" | "help" | "--help" | "-h") {
                println!("megadaemon-core recuperacion <estado|verificar|recuperar|limpiar|clave|canal|doctor>");
                println!(
                    "  --json               the report in JSON (the default is the human report)"
                );
                println!("  --dominio=D          the domain of the swarm (canal, doctor)");
                println!("  --telefono=IP        the mobile on the LAN (doctor)");
                println!("  --sin-actualizar     the recovery does not install the new release");
                println!("  --sin-reiniciar      the recovery does not restart the daemon");
                println!("  --sin-tunel          the recovery does not touch the tunnel");
                std::process::exit(0);
            }
            let valor = |nombre: &str| -> Option<String> {
                let prefijo = format!("{nombre}=");
                args.iter()
                    .find_map(|a| a.strip_prefix(prefijo.as_str()))
                    .map(|s| s.to_string())
            };
            let solo_json = args.iter().any(|a| a == "--json");
            let cfg = megadaemon_core::mobile::instalador::Config::del_entorno();
            // (payload, human lines, exit code)
            let (salida, lineas, codigo): (serde_json::Value, Vec<String>, i32) = match sub.as_str()
            {
                "estado" | "state" => {
                    let v = megadaemon_core::recuperacion::recuperar::estado_json(&cfg);
                    let mut l = Vec::new();
                    if let Some(b) = v.get("binario") {
                        l.push(format!(
                            "binario en servicio: {} B (sha16 {})",
                            b.get("bytes").and_then(|x| x.as_u64()).unwrap_or(0),
                            b.get("sha16").and_then(|x| x.as_str()).unwrap_or("")
                        ));
                    }
                    if let Some(d) = v.get("daemon") {
                        l.push(format!(
                            "daemon: pid {} (starttime {})",
                            d.get("pid").and_then(|x| x.as_i64()).unwrap_or(0),
                            d.get("starttime").and_then(|x| x.as_u64()).unwrap_or(0)
                        ));
                    } else {
                        l.push("daemon: NO corre".to_string());
                    }
                    match v.get("tunel").and_then(|x| x.as_str()) {
                        Some(u) => l.push(format!("tunel: {u}")),
                        None => l.push("tunel: sin tunnel.url".to_string()),
                    }
                    (v, l, 0)
                }
                "verificar" | "verify" => {
                    let informe = megadaemon_core::recuperacion::verificar::correr(&cfg);
                    let codigo = informe.exit_code();
                    (informe.a_json(), informe.lineas(), codigo)
                }
                "recuperar" | "recover" => {
                    let mut opts = megadaemon_core::recuperacion::recuperar::Opciones::default();
                    if args.iter().any(|a| a == "--sin-actualizar") {
                        opts.actualizar = false;
                    }
                    if args.iter().any(|a| a == "--sin-reiniciar") {
                        opts.reiniciar = false;
                    }
                    if args.iter().any(|a| a == "--sin-reparar") {
                        opts.reparar = false;
                    }
                    if args.iter().any(|a| a == "--sin-tunel") {
                        opts.tunel = false;
                    }
                    let informe = megadaemon_core::recuperacion::recuperar::recuperar(&cfg, &opts);
                    let codigo = informe.exit_code();
                    (informe.a_json(), informe.lineas(), codigo)
                }
                "limpiar" | "cleanup" => {
                    let r = megadaemon_core::recuperacion::limpiar::limpiar(&cfg);
                    let mut l: Vec<String> = r
                        .muertos
                        .iter()
                        .map(|(pid, m)| format!("pid {pid}: {}", m.as_str()))
                        .collect();
                    l.push(format!("conservados: {}", r.conservados.len()));
                    (r.a_json(), l, 0)
                }
                "clave" | "key" => match megadaemon_core::recuperacion::clave::sincronizar(&cfg) {
                    Ok(r) => {
                        let l = vec![format!("huella (fnv1a64): {}", r.huella)];
                        (r.a_json(), l, 0)
                    }
                    Err(e) => (
                        serde_json::json!({"ok": false, "error": e}),
                        vec![format!("ERROR: {e}")],
                        1,
                    ),
                },
                "canal" | "channel" => {
                    let dominio = valor("--dominio").unwrap_or_else(|| {
                        megadaemon_core::recuperacion::canal::DOMINIO_POR_DEFECTO.to_string()
                    });
                    let c = megadaemon_core::recuperacion::canal::Canal::con_dominio(&dominio);
                    let informe = megadaemon_core::recuperacion::canal::comprobar(&c, 10);
                    let codigo = informe.exit_code();
                    (informe.a_json(), informe.lineas(), codigo)
                }
                "doctor" => {
                    let mut o = megadaemon_core::recuperacion::doctor::Opciones::default();
                    if let Some(d) = valor("--dominio") {
                        o.dominio = d;
                    }
                    if let Some(t) = valor("--telefono") {
                        o.telefono = t;
                    }
                    let informe = megadaemon_core::recuperacion::doctor::diagnosticar(&o);
                    let codigo = informe.exit_code();
                    (informe.a_json(), informe.lineas(), codigo)
                }
                _ => {
                    eprintln!("subcomando desconocido: {sub}");
                    eprintln!(
                        "megadaemon-core recuperacion <estado|verificar|recuperar|limpiar|clave|canal|doctor>"
                    );
                    std::process::exit(2);
                }
            };
            if solo_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&salida).unwrap_or_default()
                );
            } else {
                for l in &lineas {
                    println!("{l}");
                }
            }
            // A failure is NEVER 0: the exit code comes from the report.
            std::process::exit(codigo);
        }

        // v18 — THE MOBILE CONTROL PLANE, in the CLI (native).
        //   megadaemon-core movil <estado|comprobar|auto-update|instalar|reparar|recuperar|selftest>
        //
        // MEASURED (2026-12-03, mobile): the contract was DOCUMENTED in
        // `movil/instalador.rs` ("megadaemon-core movil auto-update [--check]")
        // but NEVER implemented: the `movil` module (install, bootstrap,
        // fix, auto_update, channel) had no entry point per line
        // of orders.  Consequence measured on mobile: the auto-updater
        // NATIVE updater (the only one that works, since the phone has NO `curl` or
        // `wget`) could only be launched by the web API, which requires the token
        // session ⇒ from the mobile there was no way to update it.
        // Now the supervisor can call you:
        //       "$MEGADAEMON_BIN" movil auto-update
        "movil" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "estado".to_string());
            if matches!(sub.as_str(), "ayuda" | "help" | "--help" | "-h") {
                println!(
                    "megadaemon-core movil <estado|comprobar|auto-update [--check]|instalar|reparar|recuperar|selftest>"
                );
                println!(
                    "acciones: {}",
                    megadaemon_core::maintenance::ACCIONES.join(", ")
                );
                std::process::exit(0);
            }
            let cuerpo: serde_json::Value = match sub.as_str() {
                "auto-update" | "auto_update" | "autoupdate" => {
                    if args.iter().any(|a| a == "--check") {
                        serde_json::json!({"accion": "comprobar"})
                    } else {
                        serde_json::json!({
                            "accion": "actualizar",
                            "aplicar": !args.iter().any(|a| a == "--dry-run"),
                            "reiniciar": !args.iter().any(|a| a == "--no-restart"),
                        })
                    }
                }
                "comprobar" | "check" => serde_json::json!({"accion": "comprobar"}),
                "instalar" | "install" => {
                    serde_json::json!({"accion": "instalar", "modo": "instalar"})
                }
                "reparar" | "repair" => serde_json::json!({"accion": "reparar"}),
                "recuperar" | "recover" => serde_json::json!({"accion": "recuperar"}),
                "selftest" => serde_json::json!({"accion": "selftest"}),
                _ => serde_json::json!({"accion": "estado"}),
            };
            let out = megadaemon_core::maintenance::dispatch(&cuerpo);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            let ok = out.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            std::process::exit(if ok { 0 } else { 1 });
        }

        // v17 — Telemetry to Drive (native, without curl: the mobile does not have it).
        //   megadaemon-core telemetria [estado|publicar|conexion|listo|sonda <url>|artefacto <path>]
        "telemetria" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "estado".to_string());
            let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
            let out: serde_json::Value = match sub.as_str() {
                "publicar" => match megadaemon_core::telemetria::publicar(sd.as_deref()) {
                    Ok(v) => v,
                    Err(e) => serde_json::json!({"ok": false, "error": e}),
                },
                "conexion" => match megadaemon_core::telemetria::publicar_conexion(sd.as_deref()) {
                    Ok(v) => v,
                    Err(e) => serde_json::json!({"ok": false, "error": e}),
                },
                "listo" => megadaemon_core::telemetria::estado_listo(sd.as_deref()),
                "sonda" => megadaemon_core::telemetria::sonda_tunel(
                    args.get(3).map(|s| s.as_str()).unwrap_or(""),
                ),
                "artefacto" => {
                    let ruta = args.get(3).cloned().unwrap_or_default();
                    match megadaemon_core::telemetria::subir_artefacto(
                        &ruta,
                        args.get(4).map(|s| s.as_str()),
                        None,
                        sd.as_deref(),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    }
                }
                _ => megadaemon_core::telemetria::recoger(sd.as_deref()),
            };
            emitir_json(&out);
            // "ready" and "probe" are the two queries that a supervisor
            // need: The exit code tells whether the node is useful.
            // MEASURED (2026-12-08, the owner's phone): `artefacto` fell into
            // the `_ => true` arm => a FAILED upload of the installation report
            // exited 0 and the shell read "rc=0" as "it went well".  A command
            // that publishes now exits non-zero when the publication did not
            // happen (or could not be verified).
            let ok = match sub.as_str() {
                "listo" => out["listo"].as_bool().unwrap_or(false),
                "sonda" => out["ok"].as_bool().unwrap_or(false),
                "publicar" | "conexion" | "artefacto" => {
                    out["ok"].as_bool().unwrap_or(false)
                        && out["verificado"].as_bool().unwrap_or(false)
                }
                _ => true,
            };
            std::process::exit(if ok { 0 } else { 1 });
        }

        // v17 — Jazztel data spending (the WiFi vs mobile breakdown and the
        // comparison with the operator's figure).
        //   megadaemon-core gasto <estado|movil|wifi|avisos|desglose>
        "gasto" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "estado".to_string());
            let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
            let out: serde_json::Value = match sub.as_str() {
                "movil" => {
                    megadaemon_core::data_spend::dispatch(&serde_json::json!({"accion": "movil"}))
                }
                "wifi" => {
                    megadaemon_core::data_spend::dispatch(&serde_json::json!({"accion": "wifi"}))
                }
                "avisos" => megadaemon_core::data_spend::avisos(sd.as_deref(), None),
                "desglose" => megadaemon_core::data_spend::desglose(sd.as_deref()),
                _ => megadaemon_core::data_spend::estado(sd.as_deref()),
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }

        // v19 — Mobile brightness: politics shim on
        // `screen_brightness_mode` (manual ⇒ ambient light sensor stops
        // send), brightness at maximum by default and respect for the buttons
        // of the system.  Each writing is checked against the applied gloss.
        //   megadaemon-core brillo <estado|fijar N|maximo|config|reafirmar|shim|vigilante>
        "brillo" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "estado".to_string());
            let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
            let valor = args.get(3).and_then(|v| v.parse::<u64>().ok());
            let out: serde_json::Value = match sub.as_str() {
                "fijar" => megadaemon_core::brightness::fijar(
                    valor.unwrap_or(255).min(255) as u8,
                    sd.as_deref(),
                ),
                "maximo" => megadaemon_core::brightness::maximo(sd.as_deref()),
                "config" => megadaemon_core::brightness::config(sd.as_deref()),
                "reafirmar" => megadaemon_core::brightness::reafirmar(sd.as_deref()),
                "shim" => megadaemon_core::brightness::shim_estado(sd.as_deref()),
                "observar" => megadaemon_core::brightness::observar(
                    args.get(3)
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(12),
                    args.get(4).and_then(|v| v.parse::<u64>().ok()).unwrap_or(5),
                ),
                "adaptativo" => megadaemon_core::brightness::dispatch(&serde_json::json!({
                    "accion": "adaptativo",
                    "aplicar": args.get(3).map(|s| s.as_str()) == Some("aplicar"),
                })),
                "costo" => megadaemon_core::brightness::costo(sd.as_deref()),
                "rapido" => megadaemon_core::brightness::estado_rapido(sd.as_deref()),
                "informe" => megadaemon_core::brightness::informe(
                    sd.as_deref(),
                    args.get(3)
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(12),
                    args.get(4).and_then(|v| v.parse::<u64>().ok()).unwrap_or(5),
                ),
                "shim_probar" => megadaemon_core::brightness::dispatch(&serde_json::json!({
                    "accion": "shim_probar",
                    "clave": args.get(3).cloned().unwrap_or_else(|| "screen_brightness".to_string()),
                    "valor": args.get(4).cloned().unwrap_or_else(|| "247".to_string()),
                })),
                "diagnostico" => megadaemon_core::brightness::diagnostics(
                    sd.as_deref(),
                    args.get(4).map(|s| s.as_str()) == Some("aplicar"),
                ),
                "vigilante" => match args.get(3).map(|s| s.as_str()).unwrap_or("tick") {
                    "arrancar" => megadaemon_core::brightness::arrancar_vigilante(sd.as_deref()),
                    "parar" => megadaemon_core::brightness::parar_vigilante(),
                    _ => megadaemon_core::brightness::tick(sd.as_deref()),
                },
                _ => megadaemon_core::brightness::estado(sd.as_deref()),
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }

        // v17 — PULL command bus (executes what the bus brings).
        //   megadaemon-core bus [--maximo N] [--forzar] [--simulacion]
        "bus" => {
            let maximo = args
                .iter()
                .position(|a| a == "--maximo")
                .and_then(|i| args.get(i + 1))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let o = megadaemon_core::bus_ejecutor::Opciones {
                nodo: String::new(),
                maximo,
                forzar: args.iter().any(|a| a == "--forzar"),
                simulacion: args.iter().any(|a| a == "--simulacion"),
                verificar_firmas: !args.iter().any(|a| a == "--sin-verificar-firmas"),
                sincronizar: !args.iter().any(|a| a == "--sin-sincronizar"),
            };
            let inf = megadaemon_core::bus_ejecutor::ciclo(&o, None);
            let out = serde_json::json!({
                "ejecutadas": inf.ejecutadas,
                "saltadas": inf.saltadas,
                "sin_confirmar": inf.sin_confirmar,
                "ajenas": inf.ajenas,
                "sin_verificar": inf.sin_verificar,
                "bus_ok": inf.bus_ok,
                "motivo": inf.motivo,
                "detalle": inf.detalle,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }

        // v17 — Deep APK RE (xrefs, REST routes, pins, and decryptors).
        //   megadaemon-core redeep <apk> [analizar|rutas|pins|descifradores|xrefs] [search]
        "redeep" => {
            let sub = args
                .get(2)
                .cloned()
                .unwrap_or_else(|| "analizar".to_string());
            let apk = args.get(3).cloned().unwrap_or_default();
            let buscar = args.get(4).cloned().unwrap_or_default();
            if apk.is_empty() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": "the APK path is missing (megadaemon-core redeep <apk> [action])"
                    }))
                    .unwrap_or_default()
                );
                std::process::exit(2);
            }
            let out = megadaemon_core::re_deep::dispatch(&serde_json::json!({
                "accion": sub,
                "ruta": apk,
                "buscar": buscar,
            }));
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            let ok = out["ok"].as_bool().unwrap_or(false);
            std::process::exit(if ok { 0 } else { 1 });
        }

        // v18 — The MegaDaemon harness: the daemon runs the banks with its
        // own command line (with deadline per step) and returns the report.
        //   megadaemon-core harness <oneliner|shell|gates> [--json]
        // Exit code: 0 = all green, 1 = some red.
        "harness" => {
            let banco = args.get(2).cloned().unwrap_or_else(|| "oneliner".to_string());
            let json = args.iter().any(|a| a == "--json");
            let raiz = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let reporte = megadaemon_core::harness::ejecutar(&banco, &raiz);
            if json {
                println!("{reporte}");
            } else {
                println!("{}", megadaemon_core::harness::prompt(&reporte));
            }
            std::process::exit(if reporte["ok"].as_bool().unwrap_or(false) { 0 } else { 1 });
        }

        // v17 — Diagnosis and recovery.  If there is the `mddoctor` binary
        // (the forensic core in C, 26 KB, without dependencies) the: is the
        // one that knows about battery, thermal, PSI, zombies, stale locks, and disk.
        // If absent, falls back to native Rust diagnostics.
        //   megadaemon-core doctor [scan|doctor|recover] [--json]
        // Exit code: 0 = all OK, 1 = warnings, 2 = critical.
        "doctor" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "doctor".to_string());
            let mut candidatas: Vec<String> = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidatas.push(dir.join("mddoctor").to_string_lossy().into_owned());
                }
            }
            candidatas.push("mddoctor".to_string());
            let ejecutado = false;
            for c in candidatas {
                if std::path::Path::new(&c).exists() {
                    match std::process::Command::new(&c).arg(&sub).status() {
                        Ok(s) => {
                            std::process::exit(s.code().unwrap_or(1));
                        }
                        Err(_) => continue,
                    }
                }
            }
            if !ejecutado {
                eprintln!(
                    "doctor: no se encontro `mddoctor` (compilalo con: gcc -O2 -o mddoctor tools/mddoctor.c)"
                );
                eprintln!("doctor: se usa el diagnostico nativo de Rust");
                let out = megadaemon_core::diagnostics::recoger();
                println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                std::process::exit(0);
            }
        }

        // v16 — Automation layer (CLI of the 5 new modules).
        //   megadaemon-core automation <list|add|remove|enable|disable|poll|events|fire|journal>
        //   megadaemon-core cron       <list|add|remove|tick|plan|resume>
        //   megadaemon-core energy    <status|snapshot|profiles|apply|set_profile> [profile]
        //   megadaemon-core comms     <status|consent|decide|handle|journal> [event] [peer] [text]
        //   megadaemon-core bridge    <detect|report|fire|inbox> [package] [action]
        "automation" | "cron" | "energy" | "comms" | "bridge" => {
            let cmd = args[1].as_str();
            let action = args.get(2).cloned().unwrap_or_else(|| "list".to_string());
            let rest: Vec<String> = args.iter().skip(3).cloned().collect();
            let r: serde_json::Value = match cmd {
                "automation" => match action.as_str() {
                    "add" => {
                        // The rule arrives as JSON in the last argument.
                        let raw = rest.join(" ");
                        let rule: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(
                            |e| serde_json::json!({"ok": false, "error": e.to_string()}),
                        );
                        match megadaemon_core::automation_runtime::automation_add(&rule) {
                            Ok(v) => v,
                            Err(e) => serde_json::json!({"ok": false, "error": e}),
                        }
                    }
                    "remove" => match megadaemon_core::automation_runtime::automation_remove(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "enable" => match megadaemon_core::automation_runtime::automation_toggle(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                        true,
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "disable" => match megadaemon_core::automation_runtime::automation_toggle(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                        false,
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "poll" => megadaemon_core::automation_runtime::automation_poll(false),
                    "events" => serde_json::json!({
                        "ok": true,
                        "events": megadaemon_core::automation_runtime::poll_events().iter().map(|e| serde_json::json!({
                            "kind": e.kind.as_str(), "key": e.key, "value": e.value, "ts": e.ts
                        })).collect::<Vec<_>>(),
                    }),
                    "fire" => {
                        let kind = rest.first().cloned().unwrap_or_default();
                        let key = rest.get(1).cloned().unwrap_or_default();
                        let text = rest.get(2).cloned().unwrap_or_default();
                        match megadaemon_core::automation_runtime::automation_fire(
                            &kind, &key, None, &text, false,
                        ) {
                            Ok(v) => v,
                            Err(e) => serde_json::json!({"ok": false, "error": e}),
                        }
                    }
                    "journal" => megadaemon_core::automation_runtime::automation_journal(50),
                    _ => megadaemon_core::automation_runtime::automation_list(),
                },
                "cron" => match action.as_str() {
                    "add" => {
                        let raw = rest.join(" ");
                        let job: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(
                            |e| serde_json::json!({"ok": false, "error": e.to_string()}),
                        );
                        match megadaemon_core::automation_runtime::cron_add(&job) {
                            Ok(v) => v,
                            Err(e) => serde_json::json!({"ok": false, "error": e}),
                        }
                    }
                    "remove" => match megadaemon_core::automation_runtime::cron_remove(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "tick" => megadaemon_core::automation_runtime::cron_tick(false),
                    "plan" => megadaemon_core::automation_runtime::cron_plan(),
                    "resume" => megadaemon_core::automation_runtime::cron_resume(),
                    _ => megadaemon_core::automation_runtime::cron_list(),
                },
                "energy" => match action.as_str() {
                    "snapshot" => serde_json::json!({
                        "ok": true,
                        "raw": megadaemon_core::automation_runtime::probe_energy_text(),
                        "snapshot": megadaemon_core::energy_automation::snapshot_to_json(
                            &megadaemon_core::automation_runtime::energy_snapshot(),
                        ),
                    }),
                    "profiles" => megadaemon_core::automation_runtime::energy_profiles(),
                    "apply" => megadaemon_core::automation_runtime::energy_apply(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                    ),
                    "set_profile" => match megadaemon_core::automation_runtime::energy_set_profile(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    _ => megadaemon_core::automation_runtime::energy_status(),
                },
                "comms" => match action.as_str() {
                    "decide" => match megadaemon_core::automation_runtime::comms_decide(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                        rest.get(1).map(|s| s.as_str()).unwrap_or(""),
                        rest.get(2).map(|s| s.as_str()).unwrap_or(""),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "handle" => match megadaemon_core::automation_runtime::comms_handle(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                        rest.get(1).map(|s| s.as_str()).unwrap_or(""),
                        rest.get(2).map(|s| s.as_str()).unwrap_or(""),
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "journal" => megadaemon_core::automation_runtime::comms_journal(50),
                    _ => megadaemon_core::automation_runtime::comms_status(),
                },
                _ => match action.as_str() {
                    "report" => megadaemon_core::automation_runtime::bridge_report(),
                    "fire" => match megadaemon_core::automation_runtime::bridge_fire(
                        rest.first().map(|s| s.as_str()).unwrap_or(""),
                        rest.get(1).map(|s| s.as_str()).unwrap_or(""),
                        &[],
                    ) {
                        Ok(v) => v,
                        Err(e) => serde_json::json!({"ok": false, "error": e}),
                    },
                    "inbox" => megadaemon_core::automation_runtime::bridge_inbox(),
                    _ => megadaemon_core::automation_runtime::bridge_detect(),
                },
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }

        // v15 (W0): manual voice (status | plan | act | whoami | catalog).
        // Useful for debugging the self-contained loop without waiting for the next tick.
        "voice" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "status".to_string());
            let mut payload = serde_json::Map::new();
            payload.insert("action".into(), serde_json::Value::String(action.clone()));
            for a in args.iter().skip(3) {
                if let Some((k, v)) = a.split_once('=') {
                    let key = k.trim_start_matches("--").to_string();
                    match key.as_str() {
                        "llm" | "broadcast" => {
                            payload.insert(
                                key,
                                serde_json::Value::Bool(v.trim() == "1" || v.trim() == "true"),
                            );
                        }
                        "args" => {
                            let parsed: serde_json::Value =
                                serde_json::from_str(v).unwrap_or(serde_json::Value::Null);
                            payload.insert(key, parsed);
                        }
                        _ => {
                            payload.insert(key, serde_json::Value::String(v.to_string()));
                        }
                    }
                }
            }
            let r = megadaemon_core::voice_runtime::handle(
                &action,
                &serde_json::Value::Object(payload),
            );
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }

        // v13.3 — Conversation sync engine (CLI).
        "sync" => {
            let services: Option<Vec<String>> = args.get(2).map(|s| {
                s.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect()
            });
            let cookies = args.iter().any(|a| a == "--cookies");
            let r = megadaemon_core::sync::run_sync(services, cookies);
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }

        "conv-search" => {
            let q = args.get(2).cloned().unwrap_or_default();
            let svc = args.get(3).cloned();
            let r = megadaemon_core::sync::search(&q, svc.as_deref(), None, 20);
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }

        // v13.4 — new capabilities
        "capabilities" => {
            let r = megadaemon_core::capability::verify();
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "tasks" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "list".into());
            let r = match action.as_str() {
                "run" => {
                    serde_json::json!({ "executed": megadaemon_core::task_scheduler::run_due(5) })
                }
                "stats" => megadaemon_core::task_scheduler::stats(),
                "journal" => megadaemon_core::task_scheduler::journal_json(50),
                _ => megadaemon_core::task_scheduler::list_json(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "alerts" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "list".into());
            let r = match action.as_str() {
                "check" => megadaemon_core::alerts::check_rules(),
                "status" => megadaemon_core::alerts::status(),
                _ => megadaemon_core::alerts::list(None, false, 50),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "agent" => {
            let goal = args.get(2).cloned().unwrap_or_default();
            let r = megadaemon_core::agent_core::run(&goal, true, 5);
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "profile" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "analyze".into());
            let r = match action.as_str() {
                "briefing" => megadaemon_core::profile_analysis::briefing(true),
                "drift" => megadaemon_core::profile_analysis::topic_drift(30),
                "digest" => megadaemon_core::profile_analysis::daily_digest(14),
                _ => megadaemon_core::profile_analysis::analyze(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "apk" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "inventory".into());
            let r = match action.as_str() {
                "analyze" => megadaemon_core::apk_inventory::analyze_apk(
                    args.get(3).map(|s| s.as_str()).unwrap_or(""),
                ),
                "dump" => megadaemon_core::apk_inventory::dump_all(
                    args.get(3)
                        .map(|s| s.as_str())
                        .unwrap_or("/data/local/tmp/apks"),
                ),
                _ => megadaemon_core::apk_inventory::inventory(50),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "repos" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "status".into());
            let r = match action.as_str() {
                "plan" => megadaemon_core::repo_updates::plan(None),
                "watch" => megadaemon_core::repo_updates::watch_once(),
                "repos" => megadaemon_core::repo_updates::repos(),
                _ => megadaemon_core::repo_updates::status(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "bookmarks" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "inventory".into());
            let r = match action.as_str() {
                "export" => megadaemon_core::bookmarks::export_all(
                    args.get(3)
                        .map(|s| s.as_str())
                        .unwrap_or("/data/local/tmp/bookmarks.html"),
                ),
                "passkeys" => megadaemon_core::bookmarks::passkey_inventory(),
                _ => megadaemon_core::bookmarks::inventory(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "battery" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "status".into());
            let r = match action.as_str() {
                "apply" => megadaemon_core::battery_saver::apply(true, false, None),
                "xbs" => megadaemon_core::battery_saver::xbs_config(),
                _ => megadaemon_core::battery_saver::status(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "git" => {
            let action = args.get(2).cloned().unwrap_or_else(|| "status".into());
            let r = match action.as_str() {
                "identity" => megadaemon_core::git_ops::identity(),
                "log" => megadaemon_core::git_ops::log(10),
                _ => megadaemon_core::git_ops::status(),
            };
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "scrape" => {
            let url = args.get(2).cloned().unwrap_or_default();
            let r =
                megadaemon_core::service_identity::scrape(&url, "browser.mobile", true, 512 * 1024);
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }
        "sshd" => {
            let _port = args
                .get(2)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(2222);
            #[cfg(feature = "ssh")]
            {
                megadaemon_core::sshd::run_sync(port, "0.0.0.0");
            }
            #[cfg(not(feature = "ssh"))]
            {
                eprintln!(
                    "Este binario se compiló sin la feature `ssh`. Reconstruye con: --features ssh"
                );
                std::process::exit(2);
            }
        }
        "conv-stats" => {
            let r = megadaemon_core::sync::status();
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        }

        "daad" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("scan");
            if sub == "catalog" {
                let platform = args.get(3).map(|s| s.as_str()).filter(|s| !s.is_empty());
                let query = args.get(4).map(|s| s.as_str()).filter(|s| !s.is_empty());
                match megadaemon_core::daad::DAADCatalog::open_default() {
                    Ok(cat) => {
                        let stats = cat.get_stats().ok();
                        let games = cat.query_games(platform, query).unwrap_or_default();
                        let out = serde_json::json!({
                            "ok": true,
                            "stats": stats,
                            "count": games.len(),
                            "games": games,
                        });
                        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                    }
                    Err(e) => {
                        eprintln!("Error abriendo catalogo DAAD: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                let target_path = args.get(3).cloned().unwrap_or_default();
                if target_path.is_empty() {
                    eprintln!("Uso: megadaemon daad <scan|embedded|media|disasm|catalog> [fichero|plataforma] [filtro]");
                    std::process::exit(1);
                }
                let data = match std::fs::read(&target_path) {
                    Ok(d) => d,
                    Err(e) => {
                        eprintln!("Error leyendo {}: {}", target_path, e);
                        std::process::exit(1);
                    }
                };
                match sub {
                    "scan" => {
                        let analysis = megadaemon_core::daad::DAADBytecodeParser::parse_ddb(
                            &data,
                            &target_path,
                        );
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&analysis).unwrap_or_default()
                        );
                    }
                    "embedded" => {
                        if let Some((offset, size, analysis)) =
                            megadaemon_core::daad::DAADBytecodeParser::find_embedded_ddb(&data)
                        {
                            println!(
                                "Encontrado DDB embebido en offset 0x{:08X} ({} bytes):",
                                offset, size
                            );
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&analysis).unwrap_or_default()
                            );
                        } else {
                            println!("No se encontró DDB embebido.");
                        }
                    }
                    "media" => {
                        let media = megadaemon_core::daad::MediaInspector::inspect_media(
                            &data,
                            &target_path,
                        );
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&media).unwrap_or_default()
                        );
                    }
                    "disasm" => {
                        let dialect = args.get(4).map(|s| s.as_str()).unwrap_or("v2");
                        let (condacts, next_offset) =
                            megadaemon_core::daad::CondActDisassembler::disassemble_stream(
                                &data, 0, dialect,
                            );
                        let out = serde_json::json!({
                            "dialect": dialect,
                            "count": condacts.len(),
                            "next_offset": next_offset,
                            "condacts": condacts,
                        });
                        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                    }
                    _ => {
                        eprintln!("Comando daad desconocido: {}", sub);
                        std::process::exit(1);
                    }
                }
            }
        }

        "chat" => {
            // v16 (DEFAULT-10): Internal Reasoning (CoT) is NO longer supported
            // prints by default.  Before the CLI dumped the `reasoning`
            // raw to stdout (and from there to the mobile log).  Now it is necessary
            // request it: `chat <model> <prompt> --reasoning`.
            let mut model: Option<&str> = None;
            let mut want_reasoning = false;
            let mut rest: Vec<&str> = Vec::new();
            for a in args.iter().skip(2) {
                match a.as_str() {
                    "--reasoning" => want_reasoning = true,
                    _ => rest.push(a.as_str()),
                }
            }
            // Compatibility: `chat <model> <prompt...>` (model first).
            if !rest.is_empty() {
                model = Some(rest[0]);
                rest.remove(0);
            }
            let prompt = if rest.is_empty() {
                "Hello".to_string()
            } else {
                rest.join(" ")
            };
            let mut res = providers::execute_chat(&prompt, model, None, None, 1024);
            if !want_reasoning {
                res.reasoning = String::new();
            }
            println!("{}", serde_json::to_string_pretty(&res).unwrap());
        }

        "code" => {
            let mut workspace =
                std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let mut model: Option<String> = None;
            let mut session_id: Option<String> = None;
            let mut max_turns: usize = 20;
            let mut allow_outside = false;
            let mut goal_parts: Vec<String> = Vec::new();
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--workspace" | "--cwd" => {
                        if let Some(v) = args.get(i + 1) {
                            workspace = std::path::PathBuf::from(v);
                            i += 2;
                            continue;
                        }
                    }
                    "--model" => {
                        if let Some(v) = args.get(i + 1) {
                            model = Some(v.clone());
                            i += 2;
                            continue;
                        }
                    }
                    "--session" => {
                        if let Some(v) = args.get(i + 1) {
                            session_id = Some(v.clone());
                            i += 2;
                            continue;
                        }
                    }
                    "--max-turns" => {
                        if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                            max_turns = v;
                            i += 2;
                            continue;
                        }
                    }
                    "--allow-outside" => {
                        allow_outside = true;
                        i += 1;
                        continue;
                    }
                    other => {
                        goal_parts.push(other.to_string());
                    }
                }
                i += 1;
            }
            let goal = goal_parts.join(" ");
            if goal.trim().is_empty() {
                eprintln!("Uso: megadaemon code [--workspace <dir>] [--model <id>] [--session <id>] [--max-turns <n>] <objetivo>");
                std::process::exit(1);
            }
            let cfg = megadaemon_core::agent_coding::CodingAgentConfig {
                workspace_root: workspace,
                max_turns,
                max_context_chars: 120_000,
                model,
                session_id,
                allow_outside_workspace: allow_outside,
            };
            let report = megadaemon_core::agent_coding::run_coding_session_live(&goal, &cfg);
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
        }

        "go-retool" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("analyze");
            let fp = args.get(3).map(|s| s.as_str()).unwrap_or("");
            if fp.is_empty() {
                eprintln!("Uso: megadaemon go-retool <analyze|container|functions|ghidra_json> <binario> [filtro]");
                std::process::exit(1);
            }
            let query = args.get(4).map(|s| s.as_str());
            let rep = megadaemon_core::go_retool::handle_action(
                sub,
                std::path::Path::new(fp),
                query,
                500,
            );
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }

        "eid" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("help");
            match sub {
                "inspect-p12" => {
                    let fp = args.get(3).map(|s| s.as_str()).unwrap_or("");
                    let pass = args.get(4).map(|s| s.as_str()).unwrap_or("");
                    if fp.is_empty() {
                        eprintln!("Uso: megadaemon eid inspect-p12 <archivo.p12> [password]");
                        std::process::exit(1);
                    }
                    match megadaemon_core::es_eid::load_pkcs12(std::path::Path::new(fp), pass) {
                        Ok(id) => println!(
                            "{}",
                            serde_json::to_string_pretty(&id.inspection).unwrap_or_default()
                        ),
                        Err(e) => {
                            eprintln!("eid inspect-p12 error: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
                "dnie-atr" => {
                    let hex_str = args.get(3).map(|s| s.as_str()).unwrap_or("");
                    let bytes: Vec<u8> = (0..hex_str.len())
                        .step_by(2)
                        .filter_map(|i| {
                            hex_str
                                .get(i..i + 2)
                                .and_then(|h| u8::from_str_radix(h, 16).ok())
                        })
                        .collect();
                    let res = megadaemon_core::es_eid::inspect_dnie_atr(&bytes);
                    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                }
                _ => {
                    println!("Uso: megadaemon eid <inspect-p12|dnie-atr> ...");
                }
            }
        }

        "ast" => {
            let fp = args.get(2).map(|s| s.as_str()).unwrap_or("");
            if fp.is_empty() {
                eprintln!("Uso: megadaemon ast <archivo.rs>");
                std::process::exit(1);
            }
            match megadaemon_core::code_ast::analyze_file(std::path::Path::new(fp)) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("ast error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        "re-disasm" => {
            let arch = args.get(2).map(|s| s.as_str()).unwrap_or("arm64");
            let hex_str = args.get(3).map(|s| s.as_str()).unwrap_or("");
            if hex_str.is_empty() {
                eprintln!("Uso: megadaemon re-disasm <arm64|arm|x86_64|x86_32|m68k|6800|6809|ppc|mips|riscv64> <hex_bytes>");
                std::process::exit(1);
            }
            let bytes: Vec<u8> = (0..hex_str.len())
                .step_by(2)
                .filter_map(|i| {
                    hex_str
                        .get(i..i + 2)
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                })
                .collect();
            let res = if arch == "x86_32" || arch == "x86_64" {
                let bits = if arch == "x86_32" { 32 } else { 64 };
                Ok(megadaemon_core::re_disasm::disasm_x86_iced(
                    &bytes, bits, 0x400000, 128,
                ))
            } else {
                megadaemon_core::re_disasm::disasm_capstone(&bytes, arch, 0x400000, 128)
            };
            match res {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("disasm error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        "rhai" => {
            let script = args.get(2).map(|s| s.as_str()).unwrap_or("40 + 2");
            let rep = megadaemon_core::script_sandbox::eval_sandboxed(script, 50_000);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }

        "jobs" => {
            let db = std::path::Path::new(&megadaemon_core::cockpit_server::state_dir())
                .join("megadaemon_jobs.db");
            let q = megadaemon_core::job_queue::JobQueue::open(&db).expect("open job queue");
            let list = q.list(50).unwrap_or_default();
            println!(
                "{}",
                serde_json::to_string_pretty(&list).unwrap_or_default()
            );
        }

        "audit" => {
            let db = std::path::Path::new(&megadaemon_core::cockpit_server::state_dir())
                .join("megadaemon_audit.db");
            let rows = megadaemon_core::tool_policy::AuditJournal::open(&db)
                .and_then(|j| j.recent(50))
                .unwrap_or_default();
            println!(
                "{}",
                serde_json::to_string_pretty(&rows).unwrap_or_default()
            );
        }

        //   megadaemon-core agy-logs [--json] [--n 200]
        //
        // The logs of the Antigravity app ITSELF (where the error is
        // login data) and the account status.  They can be poured into
        //   stdout or upload to Drive with `--publicar` (useful from the phone,
        // without ADB or root having to paste text).
        "agy-logs" => {
            let json = args[2..].iter().any(|a| a == "--json");
            let publicar = args[2..].iter().any(|a| a == "--publicar");
            let n: usize = args[2..]
                .iter()
                .position(|a| a == "--n")
                .and_then(|i| args[2 + i + 1].parse().ok())
                .unwrap_or(200);
            let v = megadaemon_core::diagnostics::logs_de_la_app_publicos(n);
            if publicar {
                match megadaemon_core::diagnostics::publicar_logs_agy(&v) {
                    Ok(r) => println!("{}", r),
                    Err(e) => {
                        eprintln!("agy-logs: {e}");
                        std::process::exit(1);
                    }
                }
            } else if json {
                println!("{}", v);
            } else {
                for f in v["ficheros"].as_array().cloned().unwrap_or_default() {
                    println!("== {}", f["fichero"].as_str().unwrap_or("?"));
                    for l in f["lineas"].as_array().cloned().unwrap_or_default() {
                        println!("{}", l.as_str().unwrap_or(""));
                    }
                }
            }
            std::process::exit(0);
        }

        "drive-vfs" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("ls");
            let vpath = args.get(3).map(|s| s.as_str()).unwrap_or("drive:/");
            let st = megadaemon_core::cockpit_server::state_dir();
            let res: Result<serde_json::Value, String> = match sub {
                "ls" => megadaemon_core::drive_vfs::ls(vpath, Some(&st), 100)
                    .map(|v| serde_json::to_value(v).unwrap_or(serde_json::Value::Null)),
                "stat" => megadaemon_core::drive_vfs::stat_path(vpath, Some(&st))
                    .map(|v| serde_json::to_value(v).unwrap_or(serde_json::Value::Null)),
                "find" => megadaemon_core::drive_vfs::find_by_name(vpath, Some(&st), 100)
                    .map(|v| serde_json::to_value(v).unwrap_or(serde_json::Value::Null)),
                "mkdir" => megadaemon_core::drive_vfs::mkdir_p(vpath, Some(&st))
                    .map(|id| serde_json::json!({"ok": true, "folder_id": id})),
                "cat" | "read" => megadaemon_core::drive_vfs::read_file_bytes(vpath, 65536, Some(&st))
                    .map(|b| serde_json::json!({"ok": true, "bytes": b.len(), "text": String::from_utf8_lossy(&b)})),
                _ => Err("Uso: megadaemon drive-vfs <ls|stat|find|mkdir|cat> <drive:/path|query>".to_string()),
            };
            match res {
                Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
                Err(e) => {
                    eprintln!("drive-vfs error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        //   megadaemon-core drive-tubo <listar|inventario|subir|bajar|tubo> [args]
        //     THE PIPE: Google Drive as EXTERNAL storage. `tubo` uploads a
        // file or a folder, VERIFY the sha256 and (if everything checks)
        // delete the local copy; Only the inventory remains locally.
        "drive-tubo" | "drive-tube" => {
            let rc = megadaemon_core::drive_tube::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core plugin-data <validar-glob|validar-identidad|listar|
        //     plugins|escribir|leer|purgar>
        //     PLUGIN_DATA by IDENTITY (pattern 9 of
        // docs/DISENO_PATRONES_CLI_RUST.md): the data of a plugin
        // survive your updates (the path does not carry the version)
        // and globs are validated without '..', '#' or '@'.
        "plugin-data" | "plugin_data" => {
            let rc = megadaemon_core::plugin_data::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core cache-keepalive <prefijo|evaluar|politica>
        // Provider Prompt Cache Keepalive (Pattern 2)
        //     docs/DISENO_PATRONES_CLI_RUST.md): which entries form the
        // cacheable prefix and if it has to be heated.  Save money:
        //     a stable prefix is billed at cache pricing.
        "cache-keepalive" | "cache_keepalive" => {
            let rc = megadaemon_core::cache_keepalive::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core compaction-epoch <epochs|vista|revertir> [epoch]
        // Compaction BY EPOCH (pattern 4): compaction does NOT erase,
        //     marks an epoch; previous history remains searchable.
        "compaction-epoch" | "compaction_epoch" => {
            let rc = megadaemon_core::compaction_epoch::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core acp-transport <parsear|enmarcar|ids>
        //   megadaemon-core acp-sesion <nueva|listar|cancelar|reanudar|fork|bosque>
        //   megadaemon-core acp-permisos <evaluar|describir>
        //     ACP v1 protocol layer (docs/DECISION_ACP.md §3):
        //     JSON-RPC 2.0, session lifecycle, and permissions
        //     (deny > ask > allow, alongside real isolation).
        "acp-transport" | "acp_transport" => {
            let rc = megadaemon_core::protocol_acp::transport::run_cli(&args[2..]);
            std::process::exit(rc);
        }
        "acp-sesion" | "acp_sesion" => {
            let rc = megadaemon_core::protocol_acp::sesion::run_cli(&args[2..]);
            std::process::exit(rc);
        }
        "acp-permisos" | "acp_permisos" => {
            let rc = megadaemon_core::protocol_acp::permisos::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core reparar [--diagnostico] [--json]
        // Diagnose and REPAIR the environment of the node itself (prefix
        //     persistent prefix, binary, watchdog, keeper, API key, Drive
        //     credentials, and web template). Idempotent.
        "reparar" | "repair" => {
            let rc = megadaemon_core::repair_environment::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core autorreparar [--accion=restaurar|estado] [--json]
        //                    [--fuerza] [--restaurar]
        //
        // The daemon FIXES ITSELF: diagnoses the MEASURED symptoms of the
        //   phone (process mess, invalid tunnel URL, dead tunnel,
        //   legacy 8765, daemon without /health, outdated build, telemetry,
        // channel, instance base, outdated stack, files
        //   stack files) and runs the `tools/restaurar-movil.sh` flow.
        // With hourly budget, "already restored" mark and backoff
        //   increasing backoff: does not loop.
        "autorreparar" | "autorreparacion" => {
            let rc = megadaemon_core::self_repair::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core stack [--reconciliar] [--json]
        //
        //   The daemon bundles INSIDE the supervisor, keeper, cloudflared,
        // Antigravity scripts and the Web UI.  "stack" says if what
        // What is on disk is exactly what the binary has;
        //   "--reconciliar" rewrites what differs (idempotent) and
        // restart the supervisor if this changes.
        //
        // MEASURED (2026-11-25, mobile): The installed supervisor was a
        //   old version with VOLATILE prefix => could not find the
        //   binary => could not relaunch daemon => phone without daemon.
        "stack" => {
            let cfg = megadaemon_core::stack::Config::del_entorno();
            let json = args[2..].iter().any(|a| a == "--json");
            let reconciliar = args[2..]
                .iter()
                .any(|a| a == "--reconciliar" || a == "reconciliar" || a == "reparar");
            if !reconciliar {
                let v = megadaemon_core::stack::estado_json(&cfg);
                if json {
                    println!("{}", v);
                } else {
                    println!("stack (prefijo {}):", cfg.prefijo);
                    for f in v["ficheros"].as_array().cloned().unwrap_or_default() {
                        println!(
                            "  [{}] {}  (origen {})",
                            if f["ok"].as_bool().unwrap_or(false) {
                                "ok"
                            } else {
                                "DESFASADO"
                            },
                            f["ruta"].as_str().unwrap_or("?"),
                            f["origen"].as_str().unwrap_or("?")
                        );
                    }
                    println!(
                        "  {} de {} correctos",
                        v["correctos"].as_u64().unwrap_or(0),
                        v["total"].as_u64().unwrap_or(0)
                    );
                }
                std::process::exit(0);
            }
            let inf = megadaemon_core::stack::reconciliar(&cfg);
            let reiniciado = if inf.supervisor_cambiado {
                megadaemon_core::stack::reiniciar_supervisor()
            } else {
                false
            };
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": inf.ok(),
                        "informe": inf.a_json(),
                        "supervisor_reiniciado": reiniciado,
                        "estado": megadaemon_core::stack::estado_json(&cfg),
                    })
                );
            } else {
                println!("{}", inf.linea());
                for e in &inf.escritos {
                    println!("  escrito: {e}");
                }
                for (r, m) in &inf.fallidos {
                    eprintln!("  FALLO {r}: {m}");
                }
                if inf.supervisor_cambiado {
                    println!(
                        "  el supervisor cambio: reiniciado={reiniciado} (lo revive el keeper)"
                    );
                }
            }
            std::process::exit(if inf.ok() { 0 } else { 1 });
        }

        //   megadaemon-core bundle [--instalar] [--json]
        //
        // Download the META ARTIFACT (a single .tar.gz with the binary, the
        // supervisor, keeper, Antigravity scripts and Web UI),
        // verifies the SHA-256 of EVERY file against its manifest.json and
        // install everything.  If a single hash doesn't match, it doesn't install anything.
        //
        // It is the COMPLETE installation/update path; the stack
        //   self-contained stack (`stack` command) is the offline self-repair
        //   offline.
        "bundle" => {
            let json = args[2..].iter().any(|a| a == "--json");
            let instalar = args[2..]
                .iter()
                .any(|a| a == "--instalar" || a == "instalar" || a == "install");
            if !instalar {
                let url = megadaemon_core::bundle::url_bundle();
                match megadaemon_core::bundle::sha256_bundle() {
                    Ok(sha) => {
                        if json {
                            println!("{}", serde_json::json!({"url": url, "sha256": sha}));
                        } else {
                            println!("bundle: {url}");
                            println!("  sha256: {sha}");
                            println!("  usa: megadaemon-core bundle --instalar");
                        }
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("bundle: no se pudo consultar: {e}");
                        std::process::exit(1);
                    }
                }
            }
            match megadaemon_core::bundle::instalar() {
                Ok(inf) => {
                    if json {
                        println!("{}", inf.a_json());
                    } else {
                        println!("bundle instalado (build {})", inf.build);
                        for i in &inf.instalados {
                            println!("  instalado: {i}");
                        }
                        for (r, m) in &inf.fallidos {
                            eprintln!("  FALLO {r}: {m}");
                        }
                    }
                    std::process::exit(if inf.ok() { 0 } else { 1 });
                }
                Err(e) => {
                    eprintln!("bundle: {e}");
                    std::process::exit(1);
                }
            }
        }

        //   megadaemon-core diagnostico [--publicar] [--json] [--intel]
        //
        // Collects the full state of the node and, with --publish, uploads it to
        //   Drive (MegaDaemon/diagnostico/<node>/). That way root sees
        // Mobile status without ADB and without pasting text in the chat.
        "diagnostico" | "diagnostics" => {
            let json = args[2..].iter().any(|a| a == "--json");
            let publicar = args[2..]
                .iter()
                .any(|a| a == "--publicar" || a == "publicar" || a == "publish");
            if publicar {
                match megadaemon_core::diagnostics::publicar() {
                    Ok(v) => {
                        if json {
                            println!("{}", v);
                        } else {
                            println!(
                                "diagnostico publicado en Drive: {}",
                                v["vfs"].as_str().unwrap_or("?")
                            );
                        }
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("diagnostico: {e}");
                        std::process::exit(1);
                    }
                }
            }
            // The reading of the diagnosis by a model: the SHARED chain of
            // providers (with its retries and its redaction) with the
            // transport of the daemon (ureq).  Without a key there is no
            // chain and the command says so.
            let intel = args[2..]
                .iter()
                .any(|a| a == "--intel" || a == "--preguntar" || a == "intel");
            if intel {
                match megadaemon_core::intel_diagnostico::read_diagnosis() {
                    Ok(i) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::json!({
                                    "ok": true,
                                    "provider": i.provider,
                                    "model": i.model,
                                    "attempts": i.attempts,
                                    "answer": i.text,
                                })
                            );
                        } else {
                            println!(
                                "===== MODEL ANSWER ({} {}) =====\n{}\n===== END =====",
                                i.provider, i.model, i.text
                            );
                        }
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("diagnostico --intel: {e}");
                        std::process::exit(1);
                    }
                }
            }
            let v = megadaemon_core::diagnostics::recoger();
            if json {
                println!("{}", v);
            } else {
                println!("{}", megadaemon_core::diagnostics::a_markdown(&v));
            }
            std::process::exit(0);
        }

        "retro-tools" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("axml");
            let fp = args.get(3).map(|s| s.as_str()).unwrap_or("");
            if fp.is_empty() {
                eprintln!("Uso: megadaemon retro-tools <axml|font-1bpp|saturn-pal|scummvm-save|dex-origins> <archivo>");
                std::process::exit(1);
            }
            let bytes = std::fs::read(fp).unwrap_or_else(|e| {
                eprintln!("read {}: {}", fp, e);
                std::process::exit(1);
            });
            let out = match sub {
                "axml" => match megadaemon_core::axml_parser::parse_axml(&bytes) {
                    Ok(r) => serde_json::to_value(r).unwrap_or_default(),
                    Err(e) => {
                        eprintln!("axml error: {}", e);
                        std::process::exit(1);
                    }
                },
                "font-1bpp" => megadaemon_core::retro_gfx::extract_1bpp_glyphs(&bytes, 64),
                "saturn-pal" => megadaemon_core::retro_gfx::inspect_saturn_palette(&bytes, true),
                "scummvm-save" => megadaemon_core::scummvm_save::parse_scummvm_savegame(&bytes),
                "dex-origins" => megadaemon_core::dex_origins::scan_dex_origins(&bytes),
                other => {
                    eprintln!("subcomando desconocido '{}'", other);
                    std::process::exit(1);
                }
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }

        "drive-sync" => {
            let local_dir = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let remote_name = args.get(3).map(|s| s.as_str()).unwrap_or("MegaDaemon_Sync");
            let parent_id = args
                .windows(2)
                .find(|w| w[0] == "--parent")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            let workers = args
                .windows(2)
                .find(|w| w[0] == "--workers")
                .and_then(|w| w[1].parse::<usize>().ok())
                .unwrap_or(8);
            let verify_delete = args.iter().any(|a| a == "--verify-delete");
            if local_dir.is_empty() {
                eprintln!("Uso: megadaemon drive-sync <local_dir> <remote_folder> [--parent <id>] [--workers 8] [--verify-delete]");
                std::process::exit(1);
            }
            let st = megadaemon_core::cockpit_server::state_dir();
            match megadaemon_core::drive_native::upload_dir_parallel(
                std::path::Path::new(local_dir),
                remote_name,
                parent_id,
                workers,
                verify_delete,
                Some(&st),
            ) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("drive-sync error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        "die-binwalk" => {
            let fp = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let rep = binwalk_die::analyze_binary_full(fp);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "cirx-ssa" => {
            let mas = args
                .get(2)
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.75);
            let rep = cirx_rtl::run_reference_pipeline(mas, 10, 0.05, 3, 1, 0);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        // The engine of the LTO-Decomp specification (the nativization of
        // lto-decomp/): the structural checks, the reproducible bank, the
        // validation of the schemas and the conformance of the CIRX reference.
        "re-spec-check" => {
            let code = re_spec::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "re-spec-bank" => {
            let code = re_bank::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "re-record" => {
            let code = re_record::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "cirx-conformance" => {
            let code = cirx_conformance::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "re-spec-artifacts" => {
            let code = re_artifacts::dispatch(&args[2..]);
            std::process::exit(code);
        }

        "mba" => {
            let expr = if args.len() > 2 {
                args[2..].join(" ")
            } else {
                "(x ^ y) + 2*(x & y)".into()
            };
            let rep = kaitai_imhex::simplify_mba_expression(&expr);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "kaitai" => {
            let fp = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let tmpl = args
                .get(3)
                .map(|s| s.as_str())
                .unwrap_or("sega_m68k_vectors");
            let off = args.get(4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            match kaitai_imhex::parse_struct_at_offset(fp, tmpl, off, None) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap()),
                Err(e) => {
                    eprintln!("{}", e);
                    std::process::exit(1);
                }
            }
        }

        "rizin" => {
            let fp = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let mode = args.get(3).map(|s| s.as_str()).unwrap_or("info");
            let arch = args.get(4).map(|s| s.as_str());
            let rep = frida_dbi::run_rizin_analysis(fp, mode, arch);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "frida" => {
            let mode = args.get(2).map(|s| s.as_str()).unwrap_or("attach");
            let module = args.get(3).map(|s| s.as_str()).unwrap_or("libtarget.so");
            let sym = args.get(4).map(|s| s.as_str()).unwrap_or("0x1000");
            let proc_n = args
                .get(5)
                .map(|s| s.as_str())
                .unwrap_or("com.example.target");
            let rep = frida_dbi::generate_frida_script(mode, module, sym, proc_n);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "npu-cv" => {
            let rep = npu_cv::analyze_vla_frame_and_accel();
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "unifier" => {
            let rep = unifier::scan_unified_ecosystem();
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "rea" => {
            let plat = args.get(2).map(|s| s.as_str()).unwrap_or("segacd");
            let query = args.get(3).map(|s| s.as_str()).unwrap_or("");
            let max_r = args
                .get(4)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(5);
            let rep = rea_assistant::analyze_ghidra_corpus(plat, query, max_r);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        // v21: `megadaemon-core config-set <ruta.punteada> <json>`
        //
        // MEASURED (2026-11-25, mobile): Antigravity instrumentation
        // had to be DISABLED manually (via HTTP) so that the language server
        // It would start, and reactivating it required the session token.  With this
        // CLI the recovery script reactivates it without HTTP or token.
        //
        //   megadaemon-core config-set instrumentacion_agy.activa true
        //   megadaemon-core config-set instrumentacion_agy.modo_so '"falso"'
        //   megadaemon-core config-get instrumentacion_agy.activa
        "config-set" | "config-get" => {
            let ruta = args.get(2).cloned().unwrap_or_default();
            if ruta.is_empty() {
                eprintln!(
                    "uso: megadaemon-core <config-set|config-get> <ruta.punteada> [valor-json]"
                );
                std::process::exit(2);
            }
            if args[1] == "config-get" {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &megadaemon_core::effective_config::valor(&ruta)
                            .unwrap_or(serde_json::Value::Null)
                    )
                    .unwrap_or_default()
                );
                return;
            }
            let valor_txt = args.get(3).cloned().unwrap_or_default();
            let valor: serde_json::Value = serde_json::from_str(&valor_txt)
                .unwrap_or_else(|_| serde_json::Value::String(valor_txt.clone()));
            // From "a.b.c" to {"a":{"b":{"c":value}}}.
            let mut anidado = valor.clone();
            let mut partes: Vec<&str> = ruta.split('.').rev().collect();
            let primera = partes.remove(0);
            for p in partes.into_iter().rev() {
                anidado = serde_json::json!({ p: anidado });
            }
            let cambios = serde_json::json!({ primera: anidado });
            match megadaemon_core::effective_config::escribir(&cambios) {
                Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
                Err(e) => {
                    eprintln!("config-set error: {e}");
                    std::process::exit(1);
                }
            }
        }
        "cfg" => {
            let plat = args.get(2).map(|s| s.as_str()).unwrap_or("segacd");
            let offset = args.get(3).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let count = args
                .get(4)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(28);
            if let Some(rom) = rom_locator::resolve_binary(plat) {
                match cfg_lifter::lift_cfg(
                    plat,
                    &rom.platform_name,
                    &rom.arch,
                    &rom.path,
                    offset,
                    count,
                ) {
                    Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap()),
                    Err(e) => {
                        eprintln!("CFG error: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                eprintln!("Binary for platform '{}' not found", plat);
                std::process::exit(1);
            }
        }

        "bindiff" => {
            let plat = args.get(2).map(|s| s.as_str()).unwrap_or("segacd");
            let rep = bindiff::run_cross_platform_bindiff(plat);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "hw-mmio" => {
            let plat = args.get(2).map(|s| s.as_str()).unwrap_or("segacd");
            let (_, _, _, c_path, _) = rom_locator::platform_metadata(&plat.to_lowercase());
            let sample = fs::read_to_string(c_path)
                .map(|s| megadaemon_core::util_text::truncate_chars(&s, 65536))
                .unwrap_or_default();
            let rep = hw_mapper::analyze_text_for_mmio_and_structs(plat, &sample);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "crypto-scan" => {
            let plat = args.get(2).map(|s| s.as_str()).unwrap_or("segacd");
            if let Some(rom) = rom_locator::resolve_binary(plat) {
                let rep = crypto_scan::scan_crypto_and_encodings(plat, &rom.path);
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                eprintln!("Binary for platform '{}' not found", plat);
                std::process::exit(1);
            }
        }

        "seere" => {
            if args.len() < 3 {
                eprintln!("Usage: megadaemon-core seere <query>");
                std::process::exit(1);
            }
            let mut query_parts: Vec<String> = Vec::new();
            let mut max_turns = 4usize;
            let mut env_in_prompt = false;
            // BUG v13.2 (HW-09): With "--max-turns 8", the "8" ended in the
            // LLM query (the flag was skipped but its value was not).
            // Now the value of the flag is consumed.
            let rest = &args[2..];
            let mut i = 0usize;
            while i < rest.len() {
                let a = &rest[i];
                if a == "--env-in-prompt" {
                    env_in_prompt = true;
                } else if a == "--max-turns" {
                    if let Some(v) = rest.get(i + 1) {
                        max_turns = v.parse().unwrap_or(4);
                        i += 1;
                    }
                } else if let Some(v) = a.strip_prefix("--max-turns=") {
                    max_turns = v.parse().unwrap_or(4);
                } else {
                    query_parts.push(a.clone());
                }
                i += 1;
            }
            let query = query_parts.join(" ");
            // v13.2 (S02): Taint Guardian blocks execution and
            // delegation when context comes from untrusted content
            // (web/file).  Operator's explicit hatch exhaust.
            let allow_tainted = env::var("SEERE_ALLOW_TAINTED")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            let cfg = seere_v11::SeereConfig {
                max_turns,
                allow_tools: true,
                bin_mode: false,
                plan_mode: false,
                allow_exec: true,
                allow_external: false,
                env_in_prompt,
                re_opcodes: false,
                allow_tainted,
            };
            let res = seere_v11::run_seere(&query, &cfg);
            println!("{}", serde_json::to_string(&res).unwrap());
        }

        "power" => {
            let (st, pol) = power_policy::current_policy();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "policy": pol.name, "max_turns": pol.max_turns,
                    "prefer_local": pol.prefer_local, "allow_heavy": pol.allow_heavy,
                    "max_tokens": pol.max_tokens, "reason": pol.reason,
                    "charging": st.charging, "battery_pct": st.capacity_pct,
                    "battery_temp_c": st.battery_temp_c, "cpu_temp_c": st.cpu_temp_c,
                    "thermal_hot": st.thermal_hot, "system_power_save": st.system_power_save,
                    "governor": st.governor
                }))
                .unwrap()
            );
        }
        "seere-prompt" => {
            let lang = if args.len() > 2 {
                args[2].clone()
            } else {
                "es".to_string()
            };
            println!("{}", seere_v11::sys_prompt("REACT", &lang));
        }
        "seere-grammar" => {
            println!("{}", seere_v11::build_act_grammar());
        }
        "seere-selftest" => match seere_v11::selftest() {
            Ok(msg) => println!("{}", msg),
            Err(e) => {
                eprintln!("SEERE v12 selftest failed: {}", e);
                std::process::exit(1);
            }
        },

        "npu-probe" => {
            // v15: `--vs4l` probes the NPU driver with the right method
            // (ioctl WITHOUT argument => driver returns the size it expects).
            if args.iter().any(|a| a == "--vs4l" || a == "-v") {
                let rep = npu_vs4l::probe();
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                let rep = npu_bridge::probe_exynos_npu_completo();
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            }
        }

        "csc-verify" => {
            // CSC post-patch checker: the native recording feature
            // Is it really active on mobile? (not "should be").
            // `csc-verify --expect <value>` requires an EXACT value (e.g.
            // "RecordingAllowed" or "RecordingAllowedByMenu,disclaimer_latin").
            let expect = args
                .windows(2)
                .find(|w| w[0] == "--expect")
                .map(|w| w[1].to_string());
            let rep = csc_verify::verify_expecting(expect.as_deref());
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "csc-patch" => {
            // Applies (or SIMULATES) a new value for a CSC feature and
            // VERIFY that the re-encoded XML changes from sha256 and that the
            // value is applied.
            //
            //   megadaemon-core csc-patch --value RecordingAllowedByMenu,disclaimer_latin
            //   megadaemon-core csc-patch --value RecordingAllowed --apply
            //
            // Without `--apply` it is a SIMULATION: it does not touch the mobile (by default it does not
            // factory legal value is changed).
            let value = args
                .windows(2)
                .find(|w| w[0] == "--value")
                .map(|w| w[1].to_string());
            let feature = args
                .windows(2)
                .find(|w| w[0] == "--feature")
                .map(|w| w[1].to_string())
                .unwrap_or_else(|| "CscFeature_VoiceCall_ConfigRecording".to_string());
            let apply = args.iter().any(|a| a == "--apply");
            let Some(valor) = value else {
                eprintln!(
                    "Uso: megadaemon-core csc-patch --value <valor> [--feature <nombre>] [--apply]"
                );
                std::process::exit(2);
            };
            let csc = csc_patch::active_csc().unwrap_or_else(|| "AMO".to_string());
            let modulo = if apply {
                std::path::PathBuf::from(csc_patch::MODULE_DIR)
            } else {
                std::path::PathBuf::from("/data/local/tmp/megadaemon/csc_patch_dryrun")
            };
            let antes = csc_patch::read_csc_xml(&csc)
                .ok()
                .and_then(|_| {
                    let ruta = csc_patch::xml_candidates(&csc)
                        .into_iter()
                        .find(|p| p.exists())
                        .unwrap_or_default();
                    std::fs::read(&ruta)
                        .ok()
                        .map(|b| root_occlusion::sha256_hex(&b))
                })
                .unwrap_or_else(|| "?".to_string());
            let rep = match csc_patch::patch(&csc, &feature, &valor, &modulo) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("csc-patch error: {}", e);
                    std::process::exit(1);
                }
            };
            // Verification: the written file is read again, its
            // sha256, decoded (OMC), and the value is verified.
            let bytes = std::fs::read(&rep.modulo).unwrap_or_default();
            let despues = root_occlusion::sha256_hex(&bytes);
            let leido = root_occlusion::read_device_file(&rep.modulo, 1 << 20).and_then(|b| {
                let (xml, _enc, _err) = csc_verify::decode_csc_file(&b);
                xml.and_then(|x| rom_migration::csc_feature_get(&x, &feature))
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "modo": if apply { "aplicado" } else { "simulacion" },
                    "csc": rep.csc,
                    "feature": rep.feature,
                    "valor_anterior": rep.valor_anterior,
                    "valor_pedido": rep.valor_nuevo,
                    "valor_leido_del_fichero_re_codificado": leido,
                    "valor_aplicado": leido.as_deref() == Some(rep.valor_nuevo.as_str()),
                    "sha256_antes": antes,
                    "sha256_despues": despues,
                    "sha256_cambia": antes != despues,
                    "bytes": rep.bytes_escritos,
                    "fichero": rep.modulo,
                    "contents_db_actualizado": rep.contents_db_actualizado,
                    "aviso": if apply {
                        "reinicia para que el framework lea el fichero; sin --apply esto es solo una simulacion"
                    } else {
                        "SIMULACION: no se ha escrito nada en el modulo"
                    },
                }))
                .unwrap()
            );
        }

        "rootcheck" => {
            // Root-hiding test harness:
            //   megadaemon-core rootcheck <package> [<package>...]
            // megadaemon-core rootcheck --state (seen right now)
            //   megadaemon-core rootcheck --exec <pkg>  (execution test)
            //   megadaemon-core rootcheck --static <pkg>
            // Output: JSON with the table app -> signal -> verdict.
            let mut pkgs: Vec<String> = Vec::new();
            let mut mode = "audit";
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--state" => mode = "state",
                    "--exec" => mode = "exec",
                    "--static" => mode = "static",
                    "--csc" => mode = "csc",
                    other => pkgs.push(other.to_string()),
                }
                i += 1;
            }
            if pkgs.is_empty() && mode == "audit" {
                eprintln!("Usage: megadaemon-core rootcheck <paquete>[,<paquete>...] | --state | --exec <pkg> | --static <pkg> | --csc");
                std::process::exit(2);
            }
            let packages = serde_json::json!(pkgs);
            let rep = android::root_occlusion_audit(&packages, "", mode);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "magisk" => {
            // Real Magisk module management:
            //   megadaemon-core magisk list
            //   megadaemon-core magisk enable <id> | disable <id>
            //   megadaemon-core magisk validate <zip>
            //   megadaemon-core magisk install <zip> [--enable] [--dry-run]
            //   megadaemon-core magisk shamiko [<zip>] [--enable] [--dry-run]
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("list");
            let rest: Vec<String> = args.iter().skip(3).cloned().collect();
            let has = |f: &str| rest.iter().any(|a| a == f);
            let positional: Vec<String> = rest
                .iter()
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .collect();
            let enable = has("--enable");
            let dry_run = if has("--dry-run") {
                true
            } else {
                !has("--real")
            };
            let rep = match sub {
                "list" => android::magisk_module("list", "", "", "", "", enable, dry_run),
                "enable" | "disable" => {
                    let id = positional.first().cloned().unwrap_or_default();
                    android::magisk_module(sub, &id, "", "", "", enable, dry_run)
                }
                "validate" => {
                    let zip = positional.first().cloned().unwrap_or_default();
                    android::magisk_module("validate_zip", "", "", "", &zip, enable, dry_run)
                }
                "install" => {
                    let zip = positional.first().cloned().unwrap_or_default();
                    android::magisk_module("install", "", "", "", &zip, enable, dry_run)
                }
                "shamiko" => {
                    let zip = positional.first().cloned().unwrap_or_default();
                    android::magisk_module("shamiko", "", "", "", &zip, enable, dry_run)
                }
                other => {
                    eprintln!("Subcomando desconocido: {}", other);
                    std::process::exit(2);
                }
            };
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "locate-roms" => {
            let refresh = args
                .get(2)
                .map(|s| s == "1" || s == "true")
                .unwrap_or(false);
            let roms = rom_locator::locate_all(refresh);
            println!("{}", serde_json::to_string(&roms).unwrap());
        }

        "disasm" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core disasm <plat> <file> [offset] [count]");
                std::process::exit(1);
            }
            let plat = &args[2];
            let file_path = &args[3];
            let offset = args.get(4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let count = args
                .get(5)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(16);
            let (plat_name, arch, _, _, _) = rom_locator::platform_metadata(plat);
            match disasm::disassemble_file(plat, plat_name, arch, file_path, offset, count) {
                Ok(rep) => println!("{}", serde_json::to_string(&rep).unwrap()),
                Err(e) => {
                    eprintln!("Disasm error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        "hex" => {
            if args.len() < 3 {
                eprintln!("Usage: megadaemon-core hex <file> [offset] [length]");
                std::process::exit(1);
            }
            let file_path = &args[2];
            let offset = args.get(3).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let length = args
                .get(4)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(256);
            match disasm::inspect_hex(file_path, "ARM64/Retro", offset, length) {
                Ok(rep) => println!("{}", serde_json::to_string(&rep).unwrap()),
                Err(e) => {
                    eprintln!("Hex error: {}", e);
                    std::process::exit(1);
                }
            }
        }

        "deobfuscate" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core deobfuscate <plat> <file>");
                std::process::exit(1);
            }
            let rep = deobfuscate::deobfuscate_binary(&args[2], &args[3], 32);
            println!("{}", serde_json::to_string(&rep).unwrap());
        }

        "dumper" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core dumper <plat> <file>");
                std::process::exit(1);
            }
            let rep = deobfuscate::extract_assets_scan(&args[2], &args[3]);
            println!("{}", serde_json::to_string(&rep).unwrap());
        }

        "entropy" => {
            if args.len() < 3 {
                eprintln!("Usage: megadaemon-core entropy <file> [block_size]");
                std::process::exit(1);
            }
            let file_path = &args[2];
            let block_size = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1024);

            let mut f = match File::open(file_path) {
                Ok(file) => file,
                Err(e) => {
                    eprintln!("Error opening file: {}", e);
                    std::process::exit(1);
                }
            };
            let mut data = Vec::new();
            if let Err(e) = f.read_to_end(&mut data) {
                eprintln!("Error reading file: {}", e);
                std::process::exit(1);
            }

            let res = entropy::scan_entropy(&data, block_size);
            println!("{}", serde_json::to_string(&res).unwrap());
        }

        "pattern" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core pattern <file> <pattern_str> [max_matches]");
                std::process::exit(1);
            }
            let file_path = &args[2];
            let pat_str = &args[3];
            let max_matches = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(128);

            let mut f = match File::open(file_path) {
                Ok(file) => file,
                Err(e) => {
                    eprintln!("Error opening file: {}", e);
                    std::process::exit(1);
                }
            };
            let mut data = Vec::new();
            if let Err(e) = f.read_to_end(&mut data) {
                eprintln!("Error reading file: {}", e);
                std::process::exit(1);
            }

            match pattern::scan_pattern(&data, pat_str, max_matches) {
                Ok(res) => println!("{}", serde_json::to_string(&res).unwrap()),
                Err(err) => {
                    eprintln!("Pattern error: {}", err);
                    std::process::exit(1);
                }
            }
        }

        "pointers" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core pointers <file> <base_vaddr_hex> [is_be] [max]");
                std::process::exit(1);
            }
            let file_path = &args[2];
            let base_hex = args[3].trim_start_matches("0x");
            let base_vaddr = u32::from_str_radix(base_hex, 16).unwrap_or(0);
            let is_be = args
                .get(4)
                .map(|s| s == "1" || s == "true")
                .unwrap_or(false);
            let max_res = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(128);

            let mut f = match File::open(file_path) {
                Ok(file) => file,
                Err(e) => {
                    eprintln!("Error opening file: {}", e);
                    std::process::exit(1);
                }
            };
            let mut data = Vec::new();
            if let Err(e) = f.read_to_end(&mut data) {
                eprintln!("Error reading file: {}", e);
                std::process::exit(1);
            }

            let res = pointers::scan_pointers_32(&data, base_vaddr, is_be, max_res);
            println!("{}", serde_json::to_string(&res).unwrap());
        }

        "diff" => {
            if args.len() < 4 {
                eprintln!("Usage: megadaemon-core diff <file_a> <file_b> [base_vaddr_hex] [max]");
                std::process::exit(1);
            }
            let file_a_path = &args[2];
            let file_b_path = &args[3];
            let base_hex = args
                .get(4)
                .map(|s| s.trim_start_matches("0x"))
                .unwrap_or("0");
            let base_vaddr = u32::from_str_radix(base_hex, 16).unwrap_or(0);
            let max_res = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(256);

            let mut f_a = match File::open(file_a_path) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Error opening file_a: {}", e);
                    std::process::exit(1);
                }
            };
            let mut buf_a = Vec::new();
            f_a.read_to_end(&mut buf_a).unwrap();

            let mut f_b = match File::open(file_b_path) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Error opening file_b: {}", e);
                    std::process::exit(1);
                }
            };
            let mut buf_b = Vec::new();
            f_b.read_to_end(&mut buf_b).unwrap();

            let res = snapshot::diff_snapshots(&buf_a, &buf_b, base_vaddr, max_res);
            println!("{}", serde_json::to_string(&res).unwrap());
        }

        "shm-status" => match shm::read_shm_status() {
            Ok(hdr) => println!("{}", serde_json::to_string(&hdr).unwrap()),
            Err(e) => {
                eprintln!("SHM Error: {}", e);
                std::process::exit(1);
            }
        },

        "shm-frame-bmp" => {
            // v13.2 (HW-08): The header is written by the app and can be
            // incoherent (1000x1000 in a 1 MB file) -> the slice
            // burst with panic.  The validated snapshot is now used.
            let bmp_bytes = match shm::read_frame_snapshot() {
                Ok(snap) if snap.header.width > 0 && snap.header.height > 0 => shm::encode_bmp_24(
                    snap.header.width as u32,
                    snap.header.height as u32,
                    &snap.rgb,
                ),
                _ => shm::generate_tactical_hud_bmp(682, 448),
            };
            io::stdout().write_all(&bmp_bytes).unwrap();
        }

        "vps" => {
            // MEASURED (2026-12-17): the provisioner of the free VPS
            // (Oracle Cloud Always Free / AWS Free Tier).  The uploader of
            // Drive is INJECTED (the module does not depend on the client of
            // Drive of the tree) and the credential of Drive comes from the
            // state of the daemon, NEVER from the tree.
            let state = Some(megadaemon_core::state_dir::state_dir());
            let target = megadaemon_core::drive_client::DriveTarget::root();
            let code = megadaemon_core::vps_provision::run_cli(
                &args[2..],
                &|path: &std::path::Path, name: &str| {
                    match megadaemon_core::drive_native::upload_file(
                        path,
                        name,
                        &target,
                        state.as_deref(),
                    ) {
                        Ok(uploaded) => Ok(uploaded.file_id),
                        Err(e) => Err(e),
                    }
                },
            );
            std::process::exit(code);
        }

        cmd => {
            eprintln!("Unknown command: {}", cmd);
            print_usage();
            std::process::exit(1);
        }
    }
}
