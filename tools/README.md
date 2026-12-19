# Utilidades de operación

| Script | Para qué |
|---|---|
| `md-recordings.sh` | Índice unificado de grabaciones + backup de seguridad con MANIFEST (usa el binario Rust `md-recordings`). `--self-test` hace una prueba determinista local. |
| `megadaemon_local_doctor.sh` | Diagnóstico de sólo lectura del MegaDaemon **local**: DNS, relay 80/443, canónico, móvil en la LAN y la key del móvil (sólo sha16). Dice el REMEDIO exacto de cada fallo. |
| `mdmcp.py` | Cliente MCP de **megadaemon** (JSON-RPC 2.0 sobre HTTP). Lista herramientas, invoca herramientas y hace búsquedas de conversaciones. |
| `upload_bin.py` | Sube un binario al dispositivo por trozos vía MCP y **verifica el SHA-256** en destino. |

## Uso

```bash
export MEGADAEMON_API_KEY="$(cat ~/.md_key)"
export MEGADAEMON_TOKEN="$(cat ~/.md_token)"

python3 tools/mdmcp.py tools
python3 tools/mdmcp.py call system_overview '{}'
python3 tools/mdmcp.py call sync_conversations '{"include_cookies": true}'
python3 tools/mdmcp.py call search_conversations '{"query": "carteles anuncios", "limit": 5}'
python3 tools/mdmcp.py call conversation_stats '{}'

python3 tools/upload_bin.py rust-core/target/aarch64-linux-android/release/megadaemon-core \
    /data/local/tmp/megadaemon/megadaemon-core.new
```

Las claves se leen del propio dispositivo:
`/data/local/tmp/megadaemon/state/megadaemon_api.key` y `.../cockpit_token`.

## Grabaciones (índice unificado y backup)

```bash
tools/md-recordings.sh --help
tools/md-recordings.sh scan   --root /sdcard/MegaDaemon/recordings --app /sdcard/WhatsApp/Media
tools/md-recordings.sh backup --root /sdcard/MegaDaemon/recordings --dest ~/backups/recordings
tools/md-recordings.sh verify --dest ~/backups/recordings
tools/md-recordings.sh --self-test
```

No graba nada: sólo indexa, unifica y respalda lo que ya existe. El MANIFEST
(NDJSON + `manifest.json`) queda en el destino y el backup es incremental e
idempotente. Detalle: `docs/GRABACIONES_INDICE_Y_BACKUP.md`.

## "No me funciona" (el MegaDaemon local)

```bash
tools/megadaemon_local_doctor.sh
tools/megadaemon_local_doctor.sh --json
```

Sólo lee: comprueba DNS, el relay en 80/443, el canónico `/channel.json`, el
móvil en la LAN y si el móvil encuentra su **propia** key (un 403 no es key
caducada: es que el daemon no encuentra el fichero). Imprime el comando
exacto que arregla cada fallo. No imprime secretos (de la key, sólo el sha16).

## Las herramientas NATIVAS (`crates/herramientas`)

MEASURED (2026-12-04): las herramientas del flujo de desarrollo son **binarios**
(zero dependencies, se compilan en segundos y sin red).  Cada una conserva
el comportamiento y los codigos de salida del script que sustituye.

| Binario | Sustituye a | Que hace |
|---|---|---|
| `md-mirror` | `tools/mirror.sh` | empuja `main` y las etiquetas a los espejos (GitLab, Codeberg, Gitea) y dice cual esta ATRASADO o DIVERGIDO |
| `md-phone-mcp` | `tools/phone_mcp.sh` | cliente MCP del movil por el tunel (JSON-RPC 2.0 sobre `/mcp`) |
| `md-generar-movil` | `tools/generar-movil.py` | ensambla `tools/megadaemon-movil.sh` (el script unico del movil) |
| `md-doctor-local` | `tools/md_doctor.py` | diagnostico de la cadena local (DNS, relay, movil en la LAN, tunel, MCP) |
| `md-verdict-inventory` | `tools/verdict_inventory.py` | escribe `docs/SOFTWARE_INVENTORY_VERDICT.md` desde los datos MEDIDOS |
| `md-bundle` | `tools/construir-bundle.sh` | el bundle meta (el binario + el stack + el manifiesto con el SHA-256 de cada fichero) |
| `md-movil-autocontenido` | `tools/crear-movil-autocontenido.sh` | el one-liner del movil CON EL PAQUETE DENTRO |
| `md-bootstrap-canal` | `tools/bootstrap_canal.py` | diagnostico del canal (repo, herramientas, token, DNS, relay, tunel, key del MCP, CI) y su reparacion (`--apply`) |
| `md-build` | `tools/build.sh` | compila con el candado y el guardian (un solo actor compila a la vez) |
| `md-build-arm64-md-backup` | `tools/build_arm64_md_backup.sh` | compila `md-backup` para ARM64 (Android) con el NDK r26c |
| `md-compilar-demangle-rust` | `tools/compilar-demangle-rust.sh` | compila el demangler canonico de Rust (rustc-demangle) sin `cargo` |
| `md-verificar-movil` | `tools/verificar-movil.sh` | espera al movil por el tunel y dice que build trae (mismo texto y codigos) |
| `md-estado` | `tools/estado.sh` | el tablon del enjambre en un comando (git, CI, backlog, gates, movil) |
| `md-git-commit-retry` | `tools/git-commit-retry.sh` | commit con reintentos cuando otro worker tiene el `index.lock` |
| `md-extraer-ghidra-script` | `tools/extraer-ghidra-script.sh` | extrae el GhidraScript del modulo Rust a `tools/ghidra-scripts/MdGhidra.java` |
| `md-auditar-referencia` | `tools/auditar-referencia.sh` | audita las referencias fichero:linea de un informe contra un SHA |
| `md-reconstruir` | `tools/reconstruir.sh` | reconstruccion multi-motor de un binario (Ghidra + Rizin + fusion) |
| `md-re-claude-code` | `tools/re-claude-code.sh` | descarga el binario de Claude Code y extrae lo legible (los marcadores) |

```bash
cargo build --release --offline --manifest-path crates/herramientas/Cargo.toml

crates/herramientas/target/release/md-doctor-local --selftest
crates/herramientas/target/release/md-generar-movil
crates/herramientas/target/release/md-verdict-inventory --check
crates/herramientas/target/release/md-mirror --check
crates/herramientas/target/release/md-bootstrap-canal --diagnostico
```

Los codigos de salida son los de los scripts: 0 = todo verde, 1 = hay un
problema (con el detalle), 2 = el uso es incorrecto.
