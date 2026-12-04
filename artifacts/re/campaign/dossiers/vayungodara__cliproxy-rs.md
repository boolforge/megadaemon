# vayungodara/cliproxy-rs

- URL: https://github.com/vayungodara/cliproxy-rs
- License: MIT | Language: Rust | Stars: 88 | Last push: 2026-12-03T21:03:07Z
- Size: 1259 files

## Que es
cliproxy-rs: reescritura en Rust del gateway CLIProxyAPI. Ofrece un único endpoint local (127.0.0.1:8317) para que Codex CLI y Claude Code usen DeepSeek, GLM, Kimi, OpenRouter y otras APIs, con traducción de protocolo y failover entre claves. Lee el mismo `config.yaml` y los mismos formatos de credenciales que el original, e implementa las rutas de cliente y la Management API v8.

## Stack
Workspace Rust con crates bajo `crates/cliproxy/` (el binario principal, con submódulos `discovery/`, `tui/`, `plugin_cli.rs`, `dotenv.rs`). Instala como binario único sin sudo ni toolchain (`install.sh`), además de Homebrew, Scoop, Cargo y Docker. TUI propia en Rust (`src/tui/` con `app.rs`, `dashboard.rs`, `keys.rs`, `logs.rs`, `oauth.rs`, `i18n.rs`, `golden.rs`). Benchmarks en Go y Python (`bench/`). CI con GitHub Actions, `cargo nextest` (`.config/nextest.toml`) y `clippy.toml`.

## Arquitectura
- `crates/cliproxy/src/discovery/`: descubrimiento de gateways locales — `advertise.rs`, `cli.rs`, `dns.rs`, `iface.rs`, `mdns.rs`.
- `crates/cliproxy/src/tui/`: la TUI de operación, con `golden.rs` (tests de regresión visual/ textual).
- `crates/cliproxy/tests/reference/`: **implementaciones de referencia** del original en Go (`discovery_main.go`, `plugin_cli_go.json`, etc.) usadas como fixtures, con `gen.sh` para regenerarlos.
- `crates/cliproxy/tests/fixtures/`: corpus JSON de entradas reales (`discovery_go_packets.json`, `plugin_wiring_go.json`).
- `bench/`: arnés de rendimiento con `gate.sh`, `soak.sh`, `summary.sh`, `claude-cache-replay.py`, `test-claude-cache-replay.py` y clientes de carga en Go.
- `PARITY.md`: matriz de paridad con CLIProxyAPI v8.0.35.

## Las tres mejores ideas
1. **Usar la implementación original como oráculo de contrato, con fixtures versionados.** En `crates/cliproxy/tests/reference/` hay una copia funcional del comportamiento del original en Go (`discovery_main.go`, `plugin_cli/main_fixture_test.go`, `mdns_main.go`) y en `crates/cliproxy/tests/fixtures/` los JSON de entrada reales (`discovery_go_packets.json`), con un `gen.sh` que regenera los fixtures. Por qué es buena: cuando reescribes un producto para no perder a sus usuarios, "paridad" se vuelve verificable archivo a archivo en vez de por memoria. DÓNDE: `crates/cliproxy/tests/reference/*`, `crates/cliproxy/tests/fixtures/*`, `PARITY.md`.
2. **Gates de benchmark comociudadanos de primer orden, con replay de tráfico real.** `bench/gate.sh`, `bench/summary.sh` y `bench/soak.sh`, más `bench/claude-cache-replay.py` y `bench/test-claude-cache-replay.py` (que graban tráfico real y lo reproducen), convierten "no hemos roto la latencia" en una comprobación automática. Por qué es buena: un gateway se rompe por latencia y por behavioural drift, y ninguno de los dos lo detecta un test unitario. DÓNDE: `bench/gate.sh`, `bench/claude-cache-replay.py`.
3. **Descubrimiento de servicios locales por tres vías independientes.** `src/discovery/` implementa `mdns.rs` (mDNS), `dns.rs` (DNS-SD) e `iface.rs` (interfaces de red) con un comando `cli.rs` y un modo `advertise.rs`. Por qué es buena: en un entorno con varios gateways locales (proxy, otro daemon, un portátil en la LAN), el descubrimiento por tres vías con un contrato común es lo que evita depender de un único mecanismo. DÓNDE: `crates/cliproxy/src/discovery/`.

## Qué podría tomar MegaDaemon
- **Fixtures de paridad contra una implementación de referencia** para `rust-core/src/llm_gateway.rs` y `antigravity_endpoint.rs`: la gateway de MegaDaemon traduce peticiones entre protocolos (Antigravity ↔ OpenAI ↔ Claude); guardar un corpus de peticiones/respuestas reales y compararlos byte a byte contra la implementación de referencia (el binario original) convertiría "no rompo el contrato" en un test. Los artefactos serían archivos en `rust-core/tests/fixtures/` + un `gen.sh` equivalente.
- **Gates de latencia con replay de tráfico real** para `telemetria.rs`: grabar el tráfico real del gateway en un entorno controlado y reproducirlo en CI evita que una "optimización" del routing rompa el streaming.
- **Descubrimiento multi-vía de instancias locales** para `rust-core/src/cockpit_server.rs` y `antigravity_gateway.rs`: el daemon podría descubrir otros MegaDaemon en la LAN (mDNS + DNS + interfaces) para formar un clúster, con el mismo contrato de tres vías.
- **TUI de operación con golden tests** para el CLI de MegaDaemon: `src/tui/golden.rs` es un patrón barato (comparar la salida renderizada contra un golden) para la parte textual del daemon.

- **Puerto directo:** `crates/cliproxy/src/discovery/mdns.rs` (`Browser / Collector / Responder`) -> `rust-core/src/cockpit_server.rs`.
- **Puerto directo:** `crates/cliproxy/src/tui/golden.rs` (`render / tabs_render_like_go`) -> `rust-core/src/board.rs`.
- **Puerto directo:** `crates/cliproxy/tests/fixtures/discovery_go_packets.json` (`corpus de paridad`) -> `rust-core/src/llm_gateway.rs`.
- **Puerto directo:** `bench/gate.sh` (`gate de benchmark`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `bench/claude-cache-replay.py` (`replay de la cache`) -> `rust-core/src/telemetria.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de "paridad" mal entendida**: replicar un gateway de otro proyecto es copiar su comportamiento; el puerto se limita a las *técnicas* (fixtures de paridad, gates de benchmark, descubrimiento), no a los endpoints concretos.
- **Alcance**: 1259 ficheros con Go, Python, Svelte y shell mezclados; el harness de benchmark es lo aprovechable, no el gateway.
- **Legal/ToS**: el objetivo (usar modelos alternativos en clientes oficiales) roza los términos de uso de esos clientes; para MegaDaemon el aprendizaje es técnico, no de producto.
