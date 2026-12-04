# wenxig/alvin9999-sub

- URL: https://github.com/wenxig/alvin9999-sub
- License: MIT | Language: Rust | Stars: 327 | Last push: 2026-12-02T23:58:37Z
- Size: 27 files

## Que es
Agregador de nodos de proxy: recoge automáticamente los nodos v2ray/ss publicados por Alvin9999 y los publica en formatos consumibles (enlace v2ray y configuración Clash), servidos como ficheros estáticos en `data/` y generados por un binario Rust que también se puede ejecutar en local o en un router.

## Stack
Rust mínimo (~19,5 KB de código fuente): `src/main.rs`, `src/cli.rs`, `src/extract.rs` (+ `src/extract/tests.rs`), `src/clash.rs`, `src/sources.rs`. Sin dependencias async ni framework; el parseo es sobre HTML con regex. Python sólo para `scripts/benchmark.py`. Fixtures reales en `tests/fixtures/` (`ss.html`, `v2ray.html`, `sub.yaml`). Salida publicada en `data/sub.txt` y `data/sub.yaml`, con `data/ci-status.json` como estado del CI.

## Arquitectura
- `src/sources.rs`: las fuentes remotas a las que se scrapea.
- `src/extract.rs`: extracción de nodos desde HTML/subs (`tests.rs` con sus propios tests).
- `src/clash.rs`: conversión al formato Clash.
- `src/cli.rs`: la interfaz; `src/main.rs`: el binario.
- CI que regenera `data/` y escribe `data/ci-status.json`.

## Las tres mejores ideas
1. **Presupuesto de recursos explícito y medido: 3,18 MiB de pico de RSS y 9,09 ms de tiempo de CPU.** El README lo da como característica («alto rendimiento»: pico de 3,18 MiB de RSS y 9,09 ms de CPU), y hay `scripts/benchmark.py` para reproducirlo. Por qué es buena idea: en un daemon que debe vivir en un móvil (Android) junto a un navegador y una app de chat, el presupuesto de RSS/CPU no es un detalle: es una restricción de diseño. MegaDaemon debería medir y publicar sus cifras igual (`bench/` en el propio repo, o `benchmarks` de `telemetria.rs`). DÓNDE: `README.md` (cifras) y `scripts/benchmark.py`.
2. **Salida poliformato por flags, con un modo "sólo stdout" para tuberías.** `-W/--write` escribe a fichero; `-W -v` escribe sólo los enlaces a stdout; `--no-write --enable-clash > clash.yaml` genera sólo Clash; "al generar ambos formatos en stdout, primero los enlaces V2Ray, luego un salto de línea, y después la config Clash". Por qué es buena: el formato de salida es un contrato de CLI estable que permite encadenar con otras herramientas, y es idéntico en fichero y en pipe. DÓNDE: `src/cli.rs`.
3. **Estado del CI publicado como dato, no como log.** `data/ci-status.json` se sirve por HTTP y el README lo muestra como badge ("«no cambia» porque los nodos están sanos y no necesitan actualización" — "no cambia porque los nodos están sanos, no hace falta actualizar"). Por qué es buena: convierte el pipeline en un servicio observable por terceros sin depender de GitHub Actions. DÓNDE: `data/ci-status.json` y el workflow de CI.

## Qué podría tomar MegaDaemon
- **Presupuesto de recursos como criterio de gate**: MegaDaemon corre en un S21 Ultra vía MCP (`adb_client.rs`, `android.rs`). Publicar "RSS pico, CPU, batería consumida" por ruta y bloquear un gate si se supera el presupuesto es el tipo de métrica que el proyecto necesita y nadie tiene.
- **Salida poliformato del CLI**: `mdctl` podría hablar JSON (para agentes), texto plano (para humanos) y CSV/SQLite (para informes) con los mismos datos, con un modo "sólo stdout" para tuberías.
- **Estado del servicio publicado como fichero JSON**: `cockpit_server.rs` podría exponer `/status.json` con el estado real (upstreams vivos, gates, cuota) para que otros agentes lo consulten sin integrarse.

- **Puerto directo:** `src/extract.rs` (`is_subscription / decode_entities`) -> `rust-core/src/util_text.rs`.
- **Puerto directo:** `src/clash.rs` (`render / preserve_link_options`) -> `rust-core/src/config_efectiva.rs`.
- **Puerto directo:** `src/cli.rs` (`Options::parse`) -> `rust-core/src/main.rs`.
- **Puerto directo:** `scripts/benchmark.py` (`medicion de RSS y CPU`) -> `rust-core/src/telemetria.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **El dominio (nodos de proxy / "el eufemismo local para saltar la censura") es sensible y politically cargado**: el repo incluye un descargo legal extenso y muy específico (obligaciones de cumplir la ley china, prohibiciones de uso,etc.). Para MegaDaemon, Adoptar la *técnica* (binario mínimo, pipeline de datos) es inocuo; adoptar el *producto* no lo es, y el propio README dice que el contenido viene de terceros sin garantía.
- **Sin servidor, sin estado, sin auth**: el diseño es stateless y eso es intencionado; no hay nada que añadir a un daemon con gates.
- **27 ficheros, 0 tests de integración**: los fixtures de `tests/fixtures/` son lo único que ata el parser al mundo real; es un buen recordatorio de guardar el HTML real como fixture.
