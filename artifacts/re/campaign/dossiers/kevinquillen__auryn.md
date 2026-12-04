# kevinquillen/auryn

- URL: https://github.com/kevinquillen/auryn
- License: MIT | Language: Rust | Stars: 5 | Last push: 2026-12-03
- Size: 101 files (árbol HEAD; 36 en src/, 28 en tests/, 18 en docs/, 6 en benches/)

## Que es
Navegador y reanudador de sesiones de IA, local-first: descubre, busca, previsualiza y reanuda sesiones de varios proveedores (Claude Code, OpenAI Codex CLI, Gemini CLI, GitHub Copilot CLI) desde una sola interfaz de terminal.
Lee el almacenamiento en disco de cada herramienta y genera una lista unificada, ordenada y buscable; reanudar significa invocar el comando nativo del proveedor.
Es estrictamente de solo lectura: nunca modifica ficheros propiedad del proveedor.
Va dirigido a quién alterna entre varias herramientas de IA y pierde el hilo de lo que hizo ayer.

## Stack
- **Rust**, TUI propia (sin framework de terminal), con binarios precompilados para macOS, Linux y Windows, instalables por Homebrew o por release.
- SQLite (rusqlite) para un indice privado y desechable de resumenes de sesión.
- Trait  Provider: registrar un proveedor nuevo no obliga a tocar la TUI ni la CLI.
- **Benchmarks propios** (benches/) que miden carga, busqueda, metadata, cache e historico, leyendo VmRSS y VmHWM de /proc/self/status.
- 28 ficheros de tests y 18 de documentación.

## Arquitectura
- **src/app.rs** es el orquestador: posee la configuración y el registro de proveedores (Vec de Box de dyn Provider) y expone las operaciones de alto nivel (escanear todos los proveedores en una lista unificada y ordenada, localizar una sesión por id para reanudar). El comentario del módulo es explícito: "It contains no provider-specific logic".
- **src/cache.rs** es el indice SQLite descartable de resumenes de sesión parseados: "Reuses unchanged summaries while leaving conversation files authoritative", es decir, la cache es derivada y los ficheros del proveedor mandan. Puede abrirse en modo deshabilitado, que nunca lee ni escribe cache persistente, y reconstruye una base danada cuando hace falta.
- **src/config.rs** define defaults, (de)serialización TOML y carga/guardado, con dos garantias de robustez: claves desconocidas toleradas (una config escrita por una versión más nueva no rompe la vieja) y todos los campos con default (un fichero ausente nunca es fatal).
- **src/cli.rs** define la CLI: el comando desnudo lanza la TUI; el resto son subcomandos scriptizables (list, filter, ...) con salida en tabla o JSON mediante --json para consumo por maquina.
- **benches/** miden el coste real (carga de snapshot, lote filtrado, busqueda) y, en el caso de search, la aserción comprueba que las sesiones visibles en la TUI coinciden exactamente con el resultado de la función de ranking, es decir, el benchmark hace de test de equivalencia entre UI y lógica.

## Las tres mejores ideas
1. **Una cache derivada que nunca es la fuente de verdad, y que se puede desactivar.** La cache SQLite guarda resumenes ya parseados y los reutiliza mientras el fichero de sesión no cambie, pero los ficheros del proveedor siguen siendo autoritativos; además existe un modo deshabilitado que no toca disco y una reconstrucción automática si la base esta danada. *Por que es buena:* una cache de este tipo es la parte que más bugs genera (obsoleta, corrupta, mal invalidada); hacerla descartable y derivada la convierte en una optimización, nunca en una dependencia. *Donde esta:* src/cache.rs (SessionCache, Pending, el modo disabled y la reconstrucción).
2. **Techos duros sobre lo que la configuración puede pedir, para que ni un usuario ni un atacanteIh drive el consumo de memoria.** La config expone preview_turns y max_file_bytes, pero ambos tienen techo fijo (16 MiB por fichero de sesión, 256 MiB como límite duro), con el comentario explícito de que una config hostil o equivocada no debe retener texto ilimitado durante el escaneo. *Por que es buena:* los límites sin techo en funciones de configuración son un Denial of Service local esperando; el patrón (valor por defecto, techo duro y motivo escrito) es barato y auditable. *Donde esta:* src/config.rs (preview_turns, max_file_bytes y sus límites).
3. **Frontmatter explícito de lo que la herramienta NO hace, como parte del diseño.** El README tiene una seccion "What Auryn does not do": no gestiona credenciales ni guarda API keys, no hace de proxy ni transmite trafico, no enruta ni cambia de modelo, no modifica la configuración ni los ficheros de sesión del proveedor, no arranca daemons en segundo plano, telemetria ni analitica. Y lo repite: "It is a discovery, search, preview, and resume tool, not a router, proxy, gateway, or credential manager." *Por que es buena:* declara el límite de responsabilidad en la primera pagina, lo que evita que la herramienta se use para lo que no es y hace auditable su superficie de ataque. *Donde esta:* README, seccion "What Auryn does not do", y la ausencia deliberada de módulos de credenciales o de red en src/.

Extra: el **benchmarks que son tests de equivalencia** (benches/search.rs comprueba que lo que muestra la TUI coincide con lo que devuelve el ranking) es una forma subestimada de atar la UI a la lógica sin escribir un framework de tests de UI.

## Qué podría tomar MegaDaemon
- **rust-core/src/acp_sesion_store.rs + rust-core/src/sync_chats.rs**: la idea del **almacen derivado y descartable de sesiones, con los ficheros originales como fuente de verdad**, encaja con el store de sesiones ACP de MegaDaemon. Concreto: en acp_sesion_store.rs, separar el indice cacheado (rápido de listar) del volcado real (autoritativo), con modo sin cache para cuando el estado deba ser exacto. Ganancia: listar y buscar sesiones deja de costar un parseo completo en cada petición.
- **rust-core/src/config_efectiva.rs + rust-core/src/auto_config.rs**: la idea de los **techos duros sobre valores de configuración** es directamente aplicable: cualquier knob de MegaDaemon que controle retencion de texto o tamaño de fichero debe tener techo, no solo valor por defecto. Concreto: un validador en config_efectiva.rs que recorte los valores fuera de rango y lo registre.
- **rust-core/src/skills.rs + rust-core/src/mcp_server.rs**: la idea del **frontmatter de lo que no se hace** puede convertirse en un documento de contrato de módulo en MegaDaemon: cada módulo declara que no hace (por ejemplo, "el indexador de sesiones no abre red"), lo que hace el mapa de capacidades más honesto y auditable.
- **rust-core/src/agent_digest.rs + rust-core/src/board.rs**: la idea del **test de equivalencia entre lo que se muestra y lo que se calcula** se puede aplicar a la Web UI de MegaDaemon: un test que verifique que el listado que ve el usuario coincide con el resultado de la funcion de filtrado del board.
- **rust-core/src/catalogo_vivo.rs**: el patrón de **registro de proveedores por trait, sin lógica específica en el orquestador**, es el que ya usan provider_catalog.rs y providers.rs; la idea a tomar es el criterio de que añadir un proveedor no toca la UI.

**Puerto directo:**

- `src/cache.rs` (`SessionCache`) -> `rust-core/src/acp_sesion_store.rs`.
- `src/config.rs` (`AppConfig`) -> `rust-core/src/config_efectiva.rs`.
- `src/app.rs` (`App`) -> `rust-core/src/skills.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo lectura como promesa, no como garantia técnica**: aunque el README lo afirma, nada impide que una versión futura escriba en el almacenamiento del proveedor; la garantia hay que vigilarla en el código.
- **Depende de formatos internos de terceros**: Claude Code, Codex CLI y Gemini CLI no documentan su almacenamiento de sesiones; un cambio upstream rompe el descubrimiento silenciosamente, y el usuario veria una lista vacia sin explicación.
- **Dependencias de perfiles globales**: el escaneo de ~/.claude y ~/.claude-* toca el home del usuario; en un entorno multi-cuenta eso puede ser una fuga de contexto entre perfiles.
- **Baja adopción**: 5 estrellas y push muy reciente; el valor esta en el criterio de diseño (cache derivada, techos duros, límites declarados), no en el código.
