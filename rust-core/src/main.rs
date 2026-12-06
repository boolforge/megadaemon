// El binario es un envoltorio fino: toda la lógica vive en la lib
// (megadaemon_core), que es lo que permite `cargo test`.
use megadaemon_core::*;

use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};

fn print_usage() {
    eprintln!("MegaDaemon Native Rust Core v13.1 Zenith (Pure Rust ARM64 + Exynos 2100 NPU + LTO-Decomp v3.4 CIRX)");
    eprintln!("Usage: megadaemon-core <command> [args...]");
    eprintln!("Commands:");
    eprintln!("  cockpit [port]                              Launch 100% Pure-Rust Multi-Threaded Cockpit HTTP Server (default: 3000)");
    eprintln!("  mcp-server                                  Run Antigravity JSON-RPC 2.0 MCP Server over stdio (MiniMax + RE Tools)");
    eprintln!("  chat <model_id> <prompt>                    Query any catalog provider (MiniMax M3.1-Flash/M3, Groq, OpenRouter, Google AI Studio, ...) or Local SEERE");
    eprintln!("  chat <model_id> <prompt> [--reasoning]      Same, but also prints the model's reasoning (off by default)");
    eprintln!("  gateway <json>                              OpenAI-compatible gateway (same routing as POST /v1/chat/completions)");
    eprintln!("  die-binwalk <file>                          Detect It Easy + Binwalk + Scalpel + Bulk Extractor + Comtype Scanner");
    eprintln!("  cirx-ssa [mas]                              LTO-Decomp v3.4 CIRX Micro-RTL SSA, Risk Score S/R & SMT-LIB2 Export");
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

/// D-10 (P0): hook de panic con backtrace.
///
/// El release usa `panic = "unwind"` (v15), asi que un panic en un hilo de
/// peticion lo captura `catch_unwind` (=> la peticion responde 500 y el
/// daemon sigue) pero un panic en un hilo de fondo **mata el proceso**
/// (=> el "134" que se vio en el movil, que NO puede ser un panic Rust).
/// Con este hook cada panic deja rastro real: mensaje, hilo y backtrace.
///
/// El backtrace se captura SIEMPRE (no solo con RUST_BACKTRACE=1): en el
/// movil nadie pone esa variable y sin esto el 134 es indescifrable.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let hilo = std::thread::current()
            .name()
            .unwrap_or("<sin nombre>")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        eprintln!(
            "[megadaemon][PANIC] hilo={} panic={}\n{}",
            hilo, info, backtrace
        );
    }));
}

fn main() {
    install_panic_hook();
    // MEASURED (2026-11-25, movil): el daemon anunciaba el SHA del binario de
    // DISCO mientras ejecutaba otro en memoria (7 horas de desfase, login
    // roto).  La foto del binario en servicio se toma lo primero, antes de
    // que nada pueda sustituir el fichero.
    megadaemon_core::self_update::fijar_identidad_de_arranque();
    // MEASURED (2026-12-05): the OOM killer took the daemon and the tunnel
    // while two lanes measured models at the same time.  The control plane
    // (this process, the tunnel, its watchdog and the keeper) is protected
    // from the first instruction: it is the only thing that can bring the
    // phone back.
    megadaemon_core::presion::proteger_control_plano();
    // MEASURED (2026-12-05, el móvil): al arrancar no hay hijos en vuelo, así
    // que se recogen TODOS los zombis que quedaron de la vida anterior.
    let _ = megadaemon_core::sys::reaper::recolectar_zombis(0);
    // MEASURED (2026-12-05): 48 MB reales y no intercambiables para lo crítico
    // (la API y la publicación del canal) cuando el móvil se ahoga.
    let _ = megadaemon_core::sys::memoria::reservar(48 * 1024 * 1024);
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        std::process::exit(1);
    }

    match args[1].as_str() {
        // MEASURED (2026-12-04, el jefe): «sustituye el shell por Rust e
        // intégralo en MegaDaemon».  El supervisor, el keeper y el túnel ya
        // estaban ESCRITOS en Rust (movil/supervisor.rs, movil/keeper.rs)
        // pero no eran alcanzables: el móvil seguía con 1.927 líneas de shell.
        // Estos subcomandos son los que sustituyen a `99-megadaemon.sh`,
        // `97-megadaemon-keeper.sh` y `98-cloudflared.sh`.
        "supervisor" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            megadaemon_core::mobile::supervisor::correr(&cfg);
        }
        "keeper" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            megadaemon_core::mobile::keeper::correr(&cfg);
        }
        "tunel" => {
            let cfg = megadaemon_core::mobile::Config::desde_entorno();
            megadaemon_core::mobile::supervisor::correr_tunel(&cfg);
        }
        "cockpit" => {
            let port = args
                .get(2)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(3000);
            // v15 (W0): bucle autónomo de la voz.  Opt-in explícito
            // (MEGADAEMON_VOICE=1): 1 acción por tick, cooldown, presupuesto
            // por hora y NUNCA reinicios ni procesos nuevos.
            megadaemon_core::voice_runtime::spawn_autonomous_loop();
            // MEASURED (2026-12-04, the boss): the tasks that the owner
            // ASSIGNS to the daemon are worked on BY the daemon: the worker
            // takes the queued tasks and runs them with a free provider of
            // the rotation (the owner does not have to drive them).
            megadaemon_core::assigned_task_daemon::spawn_worker();
            // v18: auto-actualización PERMANENTE ("que se auto actualice
            // siempre").  El hilo comprueba el manifiesto de la release,
            // descarga sólo si hay versión nueva, verifica el SHA-256 y
            // deja el anterior en `.prev`.  Se desactiva con
            // MD_NO_AUTO_UPDATE=1.  Tras instalar, sale con código 10 si
            // hay supervisor (para que lo relance con el binario nuevo).
            {
                let ruta = std::env::var("MEGADAEMON_BIN").ok().unwrap_or_else(|| {
                    if cfg!(target_os = "android") {
                        // MEASURED (2026-11-23, movil): la ruta estaba en
                        // `/data/local/tmp/megadaemon/megadaemon-core`, que es
                        // VOLATIL: el binario ya vive en
                        // `/data/adb/megadaemon/megadaemon-core` => el
                        // auto-actualizador no encontraba el fichero y
                        // respondia "no se pudo calcular el sha256 del
                        // binario instalado" => el movil NO se actualizaba
                        // nunca (siguió en d7d72f1 con el release de 6d8bc56
                        // ya publicado).
                        // Ahora la ruta sale del mismo sitio que el
                        // supervisor y que el reparador de entorno.
                        megadaemon_core::repair_environment::Config::del_entorno().binario()
                    } else {
                        std::env::current_exe()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|_| "megadaemon-core".to_string())
                    }
                });
                // La ruta se copia antes de consumirla: el lanzador se la
                // queda (move) y la bitácora la quiere para el evento de
                // arranque.
                let binario_registrado = ruta.clone();
                megadaemon_core::self_update::lanzar_auto_actualizador(
                    std::path::PathBuf::from(ruta),
                    // 30 min: el movil esta al dia con la ultima build sin
                    // depender de reinicios.  Se puede alargar con
                    // MD_AUTO_UPDATE_INTERVAL_MIN.
                    30,
                );
                // v18: LOS SECRETOS DEL AGENTE (OpenRouter, GitHub) LLEGAN DE
                // GOOGLE DRIVE y el dispositivo los instala solo en su vault
                // 0600: nadie teclea una key en la pantalla del movil.
                //
                // MEDIDO (2026-12-03, movil): en el movil el supervisor es el
                // SCRIPT (`99-megadaemon.sh`), NO el binario
                // `megadaemon-movil supervise` => el hilo del supervisor
                // Rust (que si instala los secretos) no corria y los
                // secretos NO se instalaban solos.  Este hilo del cockpit
                // los instala igual, con la misma cadencia (cada 12 turnos
                // de 30 s = 6 min) y el mismo aviso de "una vez" si Drive
                // no esta disponible.
                {
                    let cfg = megadaemon_core::mobile::Config::desde_entorno();
                    std::thread::Builder::new()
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
                        });
                }
                // El watchdog se instala SOLO (el daemon corre como root en
                // /data/local/tmp): Magisk lo ejecuta en cada boot y relanza
                // el daemon cuando la auto-actualizacion lo deja con
                // codigo 10.  Sin esto, la actualizacion se instala pero no
                // entra en servicio hasta el siguiente reinicio.
                megadaemon_core::supervisor::asegurar_supervisor();
                // MEASURED (2026-11-23): la bitácora de desarrollo estaba
                // vacía al arrancar (sólo se escribía al auto-actualizar y
                // al instrumentar) => la UI pintaba «Sin eventos» aunque el
                // daemon llevaba horas vivo.  Se registra el arranque.
                megadaemon_core::devlog::append(
                    "arranque",
                    serde_json::json!({
                        "build": megadaemon_core::self_update::build_commit(),
                        "binario": binario_registrado,
                        "puerto": port,
                        "version": env!("CARGO_PKG_VERSION"),
                    }),
                );
                // MEASURED (2026-11-23, auditoría de calidad): la cola de tareas
                // se guardaba en disco (`task_scheduler::persist`) pero
                // `task_scheduler::restore` NO se llamaba NUNCA en todo el
                // crate => cada reinicio del daemon (o cada auto-actualización
                // con código 10) arrancaba con la cola VACÍA.  El trabajo en
                // curso se perdía en cada reinicio, contra lo que promete el
                // doc del módulo ("un reinicio no pierde el trabajo en curso").
                let tareas = megadaemon_core::task_scheduler::restore();
                if tareas > 0 {
                    eprintln!("task_scheduler: {tareas} tarea(s) restauradas de la cola en disco");
                }
                // MEASURED (2026-11-23): la URL del tunel publico es EFIMERA
                // (trycloudflare cambia en cada arranque) y quien coordina
                // desde fuera no tiene forma de encontrarla.  El movil se
                // ANUNCIA aqui: publica un "latido" con su URL en el tablon
                // (Drive) => la flota lo encuentra siempre, aunque el
                // internet se caiga y la URL cambie al volver.
                if let Ok(dir) = std::env::var("MEGADAEMON_STATE_DIR") {
                    // MEASURED (2026-11-23): el supervisor escribe la URL en
                    // `$PREFIX/tunnel.url` y el daemon la buscaba en
                    // `$STATE_DIR/tunnel.url` => NUNCA se anunciaba el móvil
                    // en el tablón => la flota no lo encontraba.
                    // Se miran los DOS sitios (el del supervisor manda).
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
                // v21: ANUNCIO CONTINUO DEL TÚNEL.
                //
                // MEASURED (2026-11-25): el quick tunnel de Cloudflare genera
                // una URL ALEATORIA nueva cada vez que se reconecta (y se
                // reconecta al cambiar de WiFi a datos, al perder cobertura
                // o al morir cloudflared).  Antes la URL solo se publicaba
                // al ARRANCAR el daemon => el root se quedaba horas con una
                // URL muerta sin saber que habia otra viva.
                //
                // Aqui se vigila `tunnel.url` y se publica en el tablón de
                // Drive en cuanto cambia (y cada 5 min para que el "latido"
                // siga fresco).  El root lo lee con tools/ver-tunel.py y se
                // conecta solo: esto es el equivalente a "mosh" aqui, donde
                // lo que migra es la URL, no la IP.
                {
                    let dir = std::env::var("MEGADAEMON_STATE_DIR")
                        .unwrap_or_else(|_| megadaemon_core::cockpit_server::state_dir());
                    let dir2 = dir.clone();
                    std::thread::Builder::new()
                        .name("anuncio-tunel".to_string())
                        .spawn(move || {
                            let mut ultima: String = String::new();
                            let mut ultimo_publicado = std::time::Instant::now();
                            loop {
                                // La URL vigente: la del daemon, o la del
                                // watchdog si el daemon no la ha escrito.
                                let mut url = String::new();
                                for cand in [
                                    format!("{dir2}/tunnel.url"),
                                    format!("{dir2}/../tunnel.url"),
                                    "/data/adb/megadaemon/tunnel.url".to_string(),
                                ] {
                                    if let Ok(t) = std::fs::read_to_string(&cand) {
                                        let t = t.trim().to_string();
                                        // MEASURED (2026-12-01, móvil del jefe):
                                        // `tunnel.url` llegó a valer
                                        // "https://api.trycloudflare.com" (la
                                        // URL de la API de Cloudflare, NO un
                                        // túnel) ⇒ el daemon lo anunciaba a
                                        // la flota y lo publicaba como
                                        // marcador de presencia: el root
                                        // conectaba a una URL que no era del
                                        // móvil.  Aquí se filtra con el
                                        // MISMO criterio que usa el resto del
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
                                // MEASURED (2026-12-03): el latido solo se
                                // publicaba cuando la URL CAMBIABA => el
                                // "ultimo visto" del nodo se quedaba viejo
                                // (el PC aparecia con 5 dias) aunque el
                                // nodo siguiese vivo.  Ahora se refresca
                                // cada 5 minutos aunque la URL no cambie.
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
                                    // Y el MARCADOR DE PRESENCIA en Drive: es
                                    // lo que sigue el root (tools/ver-tunel.py)
                                    // para migrar solo cuando la URL cambia.
                                    match megadaemon_core::diagnostics::publicar_presencia(&url) {
                                        Ok(_) => eprintln!("presencia publicada: {url}"),
                                        Err(e) => eprintln!("presencia: no se pudo publicar: {e}"),
                                    }
                                }
                                // Cada 60 s: el hilo comprueba la URL y, si
                                // ha cambiado, la republica (por si el
                                // primer intento fallo sin red).
                                std::thread::sleep(std::time::Duration::from_secs(60));
                            }
                        })
                        .map_err(|e| eprintln!("anuncio de tunel: no se pudo arrancar: {e}"));
                }
                // v18: sincroniza el runtime unificado de Antigravity al arrancar.
                if let Err(e) = megadaemon_core::antigravity_clone::unificar_runtime() {
                    eprintln!("antigravity: runtime no unificado: {e}");
                }
                // v20: el BUS DE COORDINACION se despliega al arrancar.
                // MEASURED (2026-11-23): `Mesh::attach` no lo llamaba nadie =>
                // el fichero `mesh_board.json` no se creaba nunca y TODAS las
                // instancias decian "Bus de coordinacion no desplegado": el
                // enjambre no existia aunque el codigo del bus estuviera
                // entero.  Ahora arrancar el daemon ES desplegar el bus.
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
                    // MEASURED (2026-12-03): el TRABAJADOR del tablon
                    // compartido existia pero NO LO ARRANCABA NADIE => las
                    // tareas que publicaba otro nodo se quedaban en
                    // "queued" sin ejecutarse nunca ("estas cosas se
                    // ignoran").  Ahora el daemon lo arranca.
                    let _bus_worker = megadaemon_core::bus_ejecutor::bucle(1, Some(dir.as_str()));

                    // Y el trabajador del tablero SQLite: reclama solo las
                    // tareas en cola y las ejecuta (el boton "Claim" era la
                    // unica manera de que alguien las tomara).
                    let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
                    let _board_worker = megadaemon_core::coordination::worker(1, sd.as_deref());

                    // Latido: cada 45 s se renueva la presencia en el tablero,
                    // para que los demas nodos vean a esta instancia viva.
                    std::thread::Builder::new()
                        .name("mesh-latido".to_string())
                        .spawn(move || loop {
                            std::thread::sleep(std::time::Duration::from_secs(45));
                            let _ = megadaemon_core::mesh::latido(&dir);
                        })
                        .map_err(|e| eprintln!("bus: no se pudo arrancar el latido: {e}"));
                }

                // v19: la instrumentacion de Antigravity es AUTOMATICA.
                // El daemon comprueba cada minuto (barato: metadatos, no
                // hashes de 181 MB) y vuelve a instrumentar lo que falte:
                // si la app restaura su `.so`, se repone sin que nadie toque
                // nada.  Es lo que faltaba para que "arrancar Antigravity"
                // se notase (queja del usuario, 2026-11-23).
                if megadaemon_core::effective_config::bool_de(
                    "instrumentacion_agy.automatica",
                    true,
                ) {
                    let puerto =
                        megadaemon_core::effective_config::u64_de("general.puerto_gateway", 9090)
                            as u16;
                    std::thread::Builder::new()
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
            // v21: el daemon PUBLICA SU DIAGNOSTICO en Drive cada N min.
            //
            // MEASURED (2026-11-25): el diagnóstico dependía de que el
            // usuario pegase texto en el chat.  Con esto el móvil publica
            // su estado (procesos, puertos, /health, stack, binario, log y
            // NDJSON del shim) en `MegaDaemon/diagnostico/<nodo>/` y el
            // root lo lee desde el sandbox con tools/leer-diagnostico.py:
            // sin ADB, sin túnel y sin pegar nada.
            {
                let min = megadaemon_core::effective_config::u64_de("diagnostico.publicar_min", 30);
                if min > 0 {
                    megadaemon_core::diagnostics::publicar_periodico(min);
                    eprintln!("diagnostico: publicación en Drive cada {min} min");
                }
            }
            // v17: TELEMETRIA A DRIVE + DATOS DE CONEXION.
            //
            // MEASURED (2026-11-26): cuando el túnel del móvil cae (el quick
            // tunnel cambia de hostname y el relé canónico se cae), el
            // sandbox se queda CIEGO y hay queiagnosticar "a mano".  Con esto
            // el móvil EMPUJA su estado y sus datos de conexión a Drive ⇒ el
            // root puede leerlos desde donde esté, sin depender del túnel.
            // El periodo se duplica solo en modo ahorro (batería baja).
            {
                let min = megadaemon_core::effective_config::u64_de("telemetria.publicar_min", 15);
                if min > 0 {
                    megadaemon_core::telemetria::publicar_periodico(min);
                    eprintln!("telemetria: publicación en Drive cada {min} min");
                }
            }
            // v17: el WORKER DEL BUS tira órdenes del tablón (Drive) y las
            // ejecuta.  Esto es lo que permite controlar el móvil y sus apps
            // (incluso en primer plano) SIN que nadie tenga que estar
            // conectado: el bus es el único punto de contacto.
            {
                let min = megadaemon_core::effective_config::u64_de("bus.ciclo_min", 10);
                if min > 0 {
                    megadaemon_core::bus_ejecutor::bucle(min, None);
                    eprintln!("bus: worker de ordenes cada {min} min");
                }
            }
            // v23: el CICLO DE AUTOMEJORA del motor de delegación.
            //
            // MEDIDO (2026-12-03): los ajustes que propone el motor (apagar
            // la cuenta quemada, activar la gratuita sin uso, subir o bajar
            // la prioridad por su tasa de éxito, bajar el presupuesto si se
            // excede) sólo se aplicaban A MANO desde la UI => el motor no
            // mejoraba solo.  Aquí un hilo los aplica solo y los persiste.
            {
                let min = megadaemon_core::effective_config::u64_de("delegacion.ciclo_min", 30);
                if min > 0 {
                    std::thread::Builder::new()
                        .name("md-delegacion".to_string())
                        .spawn(move || {
                            // El primer ciclo espera un poco: deja que el
                            // daemon levante y se despliegue el motor.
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
                                // MEASURED (2026-12-03): el motor tambien CREA
                                // configuracion: aprende del uso, de la
                                // experiencia del jefe, de los errores y de
                                // la investigacion (el catalogo vivo).  Su
                                // ritmo es SUYO (auto_mejora.intervalo_min),
                                // no el del ciclo de delegacion.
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
                                // El intervalo del ciclo de delegacion se
                                // relee en cada vuelta: el knob es vivo.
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
            // v21: el daemon RECONCILIA SU PROPIO STACK al arrancar y cada
            // 10 min.
            //
            // MEASURED (2026-11-25, movil): el binario se actualizaba pero el
            // supervisor se quedaba viejo (con el prefijo VOLATIL) => no
            // encontraba el binario => no podia relanzar el daemon => movil
            // sin daemon y en bucle de reinicios.  Ademas la Web UI servida
            // era la V1 (7 vistas, sin Antigravity) porque el HTML en disco
            // era viejo.
            //
            // Aqui el daemon lleva DENTRO el supervisor, el keeper, los
            // scripts de Antigravity y la Web UI (ver `stack`), y reescribe
            // lo que difiera.  Es idempotente y no hace nada si todo esta
            // en su sitio.  Si el supervisor cambio, se le mata para que
            // cargue la version nueva (lo revive el keeper).
            {
                std::thread::Builder::new()
                    .name("stack-reconciliacion".to_string())
                    .spawn(|| {
                        let cfg = megadaemon_core::stack::Config::del_entorno();
                        // En un PC (no Android) no se toca /data/adb.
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
                            // MEASURED (2026-11-25, movil): con la bateria en
                            // "seal" (<20 % sin cargador) la reconciliacion
                            // se espacia: es trabajo discrecional y solo
                            // importa que el stack este en su sitio.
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
            // v22: el daemon se REPARA SOLO.
            //
            // MEASURED (2026-11-28, movil): el "pastel" de procesos (4
            // supervisores, 4 watchdogs, 5 cloudflared, 6 daemons,
            // load1=58) lo hacia el keeper, que cuenta como "muerto" al
            // supervisor cuando no puede leer su cmdline (SELinux) y lo
            // relanza DETRAS del que ya esta vivo.  Y la URL del tunel se
            // quedaba con la de la API (api.trycloudflare.com) => el movil
            // sin URL publica.  Todo eso lo detecta y lo arregla el propio
            // daemon, cada N minutos, con presupuesto (max por hora),
            // marca de "ya restaurado" y backoff creciente => NO entra en
            // bucle.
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
            // v19 — Brillo: el vigilante (shim de política) mantiene el
            // brillo en MANUAL y al máximo, y respeta lo que haga el usuario
            // con los botones del sistema.  Sólo arranca en un móvil Android
            // (en la nube no hay pantalla) y se puede apagar con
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

        // v17 — auto-actualizacion SIN curl ni wget (el movil no los tiene).
        //
        // `megadaemon-core update`         -> comprueba e instala
        // `megadaemon-core update --check` -> solo comprueba (1 peticion)
        //
        // Codigo de salida 10 = "se instalo una version nueva" => el
        // supervisor reinicia el daemon con el binario nuevo.
        // `megadaemon-core self-test` — AUTOCOMPROBACIÓN de arranque.
        //
        // MEASURED 2026-11-25 (el usuario: "que no se rompa en cada
        // auto-update"): el auto-actualizador verificaba el SHA-256 del
        // binario descargado, pero NO que el binario ARRANQUE.  Un asset
        // corrupto en la release (o un binario que no arranca en ese móvil)
        // se instalaba y el móvil se quedaba sin daemon: la copia al
        // `.prev` existía, pero nadie la restauraba.
        //
        // Este comando hace un arranque mínimo (state dir, escritura,
        // configuracion, SHA-256) SIN red y SIN abrir el cockpit, e imprime
        // una marca.  El auto-actualizador lo ejecuta sobre el `.new` ANTES
        // de instalarlo: si no arranca, no se instala nada.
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

        // v17 — `probe` y `channel` en el binario PRINCIPAL.
        //
        // MEASURED el 2026-11-21: el móvil NO tiene curl, NO tiene wget
        // (`toybox wget` -> "Unknown command", rc=127) y `channel-publish`
        // no se podía instalar (su descarga también usaba wget).  Resultado:
        // el sondeo de salud del script de recuperación daba SIEMPRE 0 y el
        // canal nunca se publicaba => el móvil parecía muerto estando vivo.
        //
        // Ahora el propio binario del daemon hace de sonda y de publicador:
        // cero dependencias externas en el móvil.
        "probe" => {
            // `megadaemon-core probe <url>`  -> imprime el codigo HTTP.
            let url = args.get(2).map(|s| s.as_str()).unwrap_or("");
            if url.is_empty() {
                eprintln!("uso: megadaemon-core probe <url>");
                std::process::exit(2);
            }
            let (code, es_daemon, detalle) = megadaemon_core::channel::probe_url_detalle(url);
            // En stdout, SOLO el numero: es lo que leen los scripts.
            println!("{code}");
            if !detalle.is_null() {
                eprintln!("{}", serde_json::to_string(&detalle).unwrap_or_default());
            }
            std::process::exit(if es_daemon { 0 } else { 1 });
        }

        "channel" => {
            // `megadaemon-core channel publish`  -> publica el estado del canal.
            // `megadaemon-core channel probe <url>` -> alias de `probe`.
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
                    // MEASURED (2026-12-05, el móvil del jefe): este subcomando es
                    // el que llaman el guardián y el instalador, y SÓLO publicaba
                    // el paste: el repo (el punto canónico de descubrimiento) se
                    // quedaba con una URL de hacía dos semanas y el sandbox perdía
                    // el móvil tras un reinicio.  Ahora publica también en el repo
                    // y lo VERIFICA leyéndolo de vuelta.
                    let repo = megadaemon_core::channel::publicar_y_verificar(sd.as_deref(), None);
                    if let Some(o) = out.as_object_mut() {
                        o.insert("repo".to_string(), repo);
                    }
                    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                }
                _ => {
                    eprintln!("uso: megadaemon-core channel [publish|probe <url>]");
                    std::process::exit(2);
                }
            }
        }

        // v17 — Hash de un fichero: el móvil NO tiene `sha256sum` (el shell de
        // Android es toybox y no lo trae) ⇒ el instalador necesita una forma
        // NATIVA de calcular el SHA-256 para verificar el bundle por valor.
        //   megadaemon-core hash <fichero> [<fichero> ...]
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

        // v17 — EL TOOLING DEL PC, en NATIVO (frentes 5 y 6).
        //   megadaemon-core pc <recuperar|instalar|finalizar|conectar|relay|rom|backup> [args]
        //
        // Esto sustituye a los guiones `deploy/phone-recover.sh`,
        // `deploy/phone-recover-from-pc.sh`, `deploy/phone_finalize.sh`,
        // `deploy/install-phone.sh`, `deploy/mdo.sh`, `deploy/megadaemon-connect.sh`,
        // `deploy/relay-pc.sh`, `deploy/rom_migrate.sh` y `deploy/backup_phone.sh`.
        //
        // MEASURED: el transporte real es el cliente ADB NATIVO (`crate::pc::MovilAdb`
        // sobre `crate::adb_client`): no se invoca el binario `adb` de
        // platform-tools, que era lo que uninstallaba el `adb` de al lado.
        "pc" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "ayuda".to_string());
            // `--timeout <seg>` (por defecto 20).
            let timeout = std::time::Duration::from_secs(
                args.get(3)
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(20),
            );
            // El servidor ADB local (127.0.0.1:5037) con el serie que
            // diga `ANDROID_SERIAL`; si no hay ninguno, el propio decide.
            //
            // MEASURED (2026-11-30, aviso de F5): el tipo es el de F5
            // (`pc::adbio::AdbServidor`), NO el `pc::MovilAdb` de F6: los dos
            // implementan traits DISTINTOS con formas distintas (el de F6
            // devuelve `Result<String,String>` y empuja bytes sueltos; el de
            // F5 devuelve `Resultado<Salida>` y trabaja con ficheros), y las
            // funciones de este frente piden el de F5 => con el otro no
            // coerciona (E0277).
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
            // El informe en texto para el humano; con `--json`, tambien el
            // JSON para el agente.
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

        // v18 — EL PLANO DE CONTROL DEL MÓVIL, en la CLI (nativo).
        //   megadaemon-core movil <estado|comprobar|auto-update|instalar|reparar|recuperar|selftest>
        //
        // MEASURED (2026-12-03, móvil): el contrato estaba DOCUMENTADO en
        // `movil/instalador.rs` ("megadaemon-core movil auto-update [--check]")
        // pero NUNCA se implementó: el módulo `movil` (instalar, bootstrap,
        // fix, auto_update, canal) no tenía ningún punto de entrada por línea
        // de órdenes.  Consecuencia medida en el móvil: el auto-actualizador
        // NATIVO (el único que funciona, porque el móvil NO tiene `curl` ni
        // `wget`) sólo se podía lanzar por la API web, que exige el token de
        // sesión ⇒ desde el móvil no había ninguna forma de actualizarlo.
        //   Ahora el supervisor puede llamarlo:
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

        // v17 — Telemetría a Drive (nativa, sin curl: el móvil no lo tiene).
        //   megadaemon-core telemetria [estado|publicar|conexion|listo|sonda <url>|artefacto <ruta>]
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
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            // "listo" y "sonda" son las dos consultas que un supervisor
            // necesita: el código de salida dice si el nodo sirve.
            let ok = match sub.as_str() {
                "listo" => out["listo"].as_bool().unwrap_or(false),
                "sonda" => out["ok"].as_bool().unwrap_or(false),
                _ => true,
            };
            std::process::exit(if ok { 0 } else { 1 });
        }

        // v17 — Gasto de datos de Jazztel (el desglose WiFi vs móvil y la
        // comparación con la cifra del operador).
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

        // v19 — Brillo del móvil: shim de política sobre
        // `screen_brightness_mode` (manual ⇒ el sensor de luz ambiente deja de
        // mandar), brillo al máximo por defecto y respeto por los botones
        // del sistema.  Cada escritura se verifica contra el brillo aplicado.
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

        // v17 — Bus de órdenes PULL (ejecuta lo que el bus trae).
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

        // v17 — RE profunda de APK (xrefs, rutas REST, pins y descifradores).
        //   megadaemon-core redeep <apk> [analizar|rutas|pins|descifradores|xrefs] [buscar]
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

        // v17 — Diagnóstico y recuperación.  Si esta el binario `mddoctor`
        // (el nucleo forense en C, 26 KB, sin dependencias) se usa el: es el
        // que sabe de bateria, termica, PSI, zombies, locks rancios y disco.
        // Si no esta, se cae al diagnostico nativo en Rust.
        //   megadaemon-core doctor [scan|doctor|recover] [--json]
        // Codigo de salida: 0 = todo OK, 1 = avisos, 2 = critico.
        "doctor" => {
            let sub = args.get(2).cloned().unwrap_or_else(|| "doctor".to_string());
            let mut candidatas: Vec<String> = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidatas.push(dir.join("mddoctor").to_string_lossy().into_owned());
                }
            }
            candidatas.push("mddoctor".to_string());
            let mut ejecutado = false;
            for c in candidatas {
                if std::path::Path::new(&c).exists() {
                    match std::process::Command::new(&c).arg(&sub).status() {
                        Ok(s) => {
                            ejecutado = true;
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

        // v16 — Capa de automatización (CLI de los 5 módulos nuevos).
        //   megadaemon-core automation <list|add|remove|enable|disable|poll|events|fire|journal>
        //   megadaemon-core cron       <list|add|remove|tick|plan|resume>
        //   megadaemon-core energy    <status|snapshot|profiles|apply|set_profile> [perfil]
        //   megadaemon-core comms     <status|consent|decide|handle|journal> [evento] [peer] [texto]
        //   megadaemon-core bridge    <detect|report|fire|inbox> [paquete] [accion]
        "automation" | "cron" | "energy" | "comms" | "bridge" => {
            let cmd = args[1].as_str();
            let action = args.get(2).cloned().unwrap_or_else(|| "list".to_string());
            let rest: Vec<String> = args.iter().skip(3).cloned().collect();
            let r: serde_json::Value = match cmd {
                "automation" => match action.as_str() {
                    "add" => {
                        // La regla llega como JSON en el último argumento.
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

        // v15 (W0): la voz a mano (status | plan | act | whoami | catalog).
        // Útil para depurar el bucle autónomo sin esperar al siguiente tick.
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

        // v13.3 — Motor de sincronización de conversaciones (CLI).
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

        // v13.4 — capacidades nuevas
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
            // v16 (DEFECTO-10): el razonamiento interno (CoT) ya NO se
            // imprime por defecto.  Antes el CLI volcaba el `reasoning`
            // crudo a stdout (y de ahí al log del móvil).  Ahora hace falta
            // pedirlo: `chat <modelo> <prompt> --reasoning`.
            let mut model: Option<&str> = None;
            let mut want_reasoning = false;
            let mut rest: Vec<&str> = Vec::new();
            for a in args.iter().skip(2) {
                match a.as_str() {
                    "--reasoning" => want_reasoning = true,
                    _ => rest.push(a.as_str()),
                }
            }
            // Compatibilidad: `chat <modelo> <prompt...>` (el modelo, el primero).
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
        //   Los logs de la PROPIA app de Antigravity (donde esta el error
        //   real del login) y el estado de la cuenta.  Se pueden volcar a
        //   stdout o subir a Drive con `--publicar` (util desde el movil,
        //   sin ADB ni que el root tenga que pegar texto).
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
        //     EL TUBO: Google Drive como almacen EXTERNO.  `tubo` sube un
        //     fichero o una carpeta, VERIFICA el sha256 y (si todo cuadra)
        //     borra la copia local; en local queda solo el inventario.
        "drive-tubo" | "drive-tube" => {
            let rc = megadaemon_core::drive_tube::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core plugin-data <validar-glob|validar-identidad|listar|
        //     plugins|escribir|leer|purgar>
        //     PLUGIN_DATA por IDENTIDAD (patrón 9 de
        //     docs/DISENO_PATRONES_CLI_RUST.md): los datos de un plugin
        //     sobreviven a sus actualizaciones (la ruta no lleva la versión)
        //     y los globs se validan sin '..', '#' ni '@'.
        "plugin-data" | "plugin_data" => {
            let rc = megadaemon_core::plugin_data::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core cache-keepalive <prefijo|evaluar|politica>
        //     Keepalive del caché de prompt del proveedor (patrón 2 de
        //     docs/DISENO_PATRONES_CLI_RUST.md): qué entradas forman el
        //     prefijo cacheable y si hay que calentarlo.  Ahorra dinero:
        //     un prefijo estable se cobra a precio de caché.
        "cache-keepalive" | "cache_keepalive" => {
            let rc = megadaemon_core::cache_keepalive::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core compaction-epoch <epochs|vista|revertir> [epoch]
        //     Compactación POR ÉPOCA (patrón 4): la compactación NO borra,
        //     marca una época; el historial anterior sigue consultable.
        "compaction-epoch" | "compaction_epoch" => {
            let rc = megadaemon_core::compaction_epoch::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core acp-transport <parsear|enmarcar|ids>
        //   megadaemon-core acp-sesion <nueva|listar|cancelar|reanudar|fork|bosque>
        //   megadaemon-core acp-permisos <evaluar|describir>
        //     La capa de protocolo ACP v1 (docs/DECISION_ACP.md §3):
        //     JSON-RPC 2.0, ciclo de vida de sesión y permisos
        //     (deny > ask > allow, con el aislamiento real al lado).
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
        //     Diagnostica y REPARA el entorno del propio nodo (prefijo
        //     persistente, binario, watchdog, keeper, API key, credenciales
        //     de Drive y plantilla web).  Es idempotente.
        "reparar" | "repair" => {
            let rc = megadaemon_core::repair_environment::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core autorreparar [--accion=restaurar|estado] [--json]
        //                    [--fuerza] [--restaurar]
        //
        //   El daemon se ARREGLA SOLO: diagnostica los sintomas MEASURED del
        //   movil (pastel de procesos, URL de tunel invalida, tunel caido,
        //   8765 legacy, daemon sin /health, build desfasado, telemetria,
        //   canal, base de la instancia, stack desfasado, ficheros del
        //   stack) y ejecuta el proceso de tools/restaurar-movil.sh.
        //   Con presupuesto por hora, marca de "ya restaurado" y backoff
        //   creciente: no entra en bucle.
        "autorreparar" | "autorreparacion" => {
            let rc = megadaemon_core::self_repair::run_cli(&args[2..]);
            std::process::exit(rc);
        }

        //   megadaemon-core stack [--reconciliar] [--json]
        //
        //   El daemon lleva DENTRO el supervisor, el keeper, cloudflared,
        //   los scripts de Antigravity y la Web UI.  "stack" dice si lo que
        //   hay en disco es exactamente lo que lleva el binario;
        //   "--reconciliar" reescribe lo que difiere (idempotente) y
        //   reinicia el supervisor si este cambio.
        //
        //   MEASURED (2026-11-25, movil): el supervisor instalado era una
        //   version vieja con el prefijo VOLATIL => no encontraba el
        //   binario => no podia relanzar el daemon => movil sin daemon.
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
        //   Descarga el ARTEFACTO META (un unico .tar.gz con el binario, el
        //   supervisor, el keeper, los scripts de Antigravity y la Web UI),
        //   verifica el SHA-256 de CADA fichero contra su manifest.json y lo
        //   instala todo.  Si un solo hash no coincide, no instala nada.
        //
        //   Es la via de instalacion/actualizacion COMPLETA; el stack
        //   autocontenido (comando `stack`) es la via de autorreparacion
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

        //   megadaemon-core diagnostico [--publicar] [--json]
        //
        //   Recoge el estado completo del nodo y, con --publicar, lo sube a
        //   Drive (MegaDaemon/diagnostico/<nodo>/).  Asi el root ve el
        //   estado del movil sin ADB y sin pegar texto en el chat.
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
        // MEASURED (2026-11-25, movil): la instrumentacion de Antigravity
        // hubo que DESACTIVAR a mano (por HTTP) para que el language server
        // arrancara, y reactivarla exigia el token de sesion.  Con este
        // CLI el script de recuperacion la reactiva sin HTTP ni token.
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
            // De "a.b.c" a {"a":{"b":{"c":valor}}}.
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
            // BUG v13.2 (HW-09): con "--max-turns 8", el "8" acababa en la
            // consulta del LLM (la bandera se saltaba pero su valor no).
            // Ahora se consume el valor de la bandera.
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
            // v13.2 (S02): el guardián de taint bloquea la ejecución y la
            // delegación cuando el contexto viene de contenido no fiable
            // (web/fichero).  Escape hatch explícito del operador.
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
            // v15: `--vs4l` sondea el driver NPU con el metodo correcto
            // (ioctl SIN argumento => el driver devuelve el tamano que espera).
            if args.iter().any(|a| a == "--vs4l" || a == "-v") {
                let rep = npu_vs4l::probe();
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                let rep = npu_bridge::probe_exynos_npu();
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            }
        }

        "csc-verify" => {
            // Verificador post-parche del CSC: la feature de grabacion nativa
            // esta realmente activa en el movil? (no "deberia estarlo").
            // `csc-verify --expect <valor>` exige un valor EXACTO (p.ej.
            // "RecordingAllowed" o "RecordingAllowedByMenu,disclaimer_latin").
            let expect = args
                .windows(2)
                .find(|w| w[0] == "--expect")
                .map(|w| w[1].to_string());
            let rep = csc_verify::verify_expecting(expect.as_deref());
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        }

        "csc-patch" => {
            // Aplica (o SIMULA) un valor nuevo para una feature del CSC y
            // VERIFICA que el XML re-codificado cambia de sha256 y que el
            // valor queda aplicado.
            //
            //   megadaemon-core csc-patch --value RecordingAllowedByMenu,disclaimer_latin
            //   megadaemon-core csc-patch --value RecordingAllowed --apply
            //
            // Sin `--apply` es una SIMULACIÓN: no toca el móvil (por defecto no
            // se cambia el valor legal de fábrica).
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
            // Verificación: se vuelve a leer el fichero escrito, se calcula su
            // sha256, se descodifica (OMC) y se comprueba el valor.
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
            // Banco de pruebas de ocultacion de root:
            //   megadaemon-core rootcheck <paquete> [<paquete>...]
            //   megadaemon-core rootcheck --state      (que se ve ahora mismo)
            //   megadaemon-core rootcheck --exec <pkg>  (prueba de ejecucion)
            //   megadaemon-core rootcheck --static <pkg>
            // Salida: JSON con la tabla app -> senal -> veredicto.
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
            // Gestion real de modulos Magisk:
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
            // v13.2 (HW-08): la cabecera la escribe la app y puede ser
            // incoherente (1000x1000 en un fichero de 1 MB) -> el slice
            // reventaba con panic.  Ahora se usa la instantánea validada.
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

        cmd => {
            eprintln!("Unknown command: {}", cmd);
            print_usage();
            std::process::exit(1);
        }
    }
}
