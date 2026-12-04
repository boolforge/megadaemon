# Terrydaktal/g

- URL: https://github.com/Terrydaktal/g
- License: ninguna (sin fichero LICENSE) | Language: Rust | Stars: 0 | Last push: 2026-11-29
- Size: 20 files

## Que es

CLI nativa en Rust para busqueda recursiva de regex y literales, snippets con contexto, extraccion de texto de PDF y auditoria de directorios. Sin argumentos, audita el directorio actual. El modo de busqueda lee los ficheros directamente: no requiere ripgrep, ni demonio en segundo plano, ni cache de contenidos. 20 ficheros, un binario, y una comparacion medida con ripgrep documentada en BENCHMARKS.md.

## Stack

Rust con las herramientas de busqueda de verdad: aho-corasick (busqueda multi patron en una pasada), memchr (busqueda de bytes con SIMD), simdutf8 (validacion UTF-8 rapida), regex mas regex-syntax (el motor de regex), ignore (respeto de .gitignore), itoa y pdf-extract (extraccion de PDF en memoria). Python 3.11+ y Git solo como dependencias de build (el generador de version), no en tiempo de ejecucion. Perfil de release con codegen-units y opt-level. examples/compare.rs como banco de comparacion.

## Arquitectura

- src/main.rs - el punto de entrada: dispatcha entre busqueda y auditoria.
- src/cli.rs - los argumentos: Options, con parse_args, stdin_is_pipe, parse_args_from, print_help, no_arguments_default_to_audit, one_sided_context_options_zero_the_other_side, context_and_short_flags_are_preserved. Hay una regla explicita: si das contexto solo por un lado, el otro se pone a cero.
- src/matching.rs - el motor de coincidencia: Matcher, Literals, AsciiMatches, TextMatch, Item, con find, next, new, may_match_bytes, count_bytes, scan, scan_lines, scan_line. **may_match_bytes** es la optimizacion clave: el indice de Aho-Corasick dice si un patron puede aparecer antes de buscar en serio.
- src/search.rs - la busqueda: SnippetRequest, ExtStats, LocalSearchStats, SearchStats, MatchedFiles, ReadFileResult, con preprocess_pattern, append_snippet, context_start, context_end, append_context, into_sorted_rows, read_file, visit.
- src/audit.rs - la auditoria: AuditVisitor, AuditVisitorBuilder, ThreadLocalAuditData, con visit, drop, build, run. El dato por hilo evita bloqueos en la auditoria paralela.
- src/file_policy.rs - la politica de ficheros: ext_of, is_hidden_path, bucket_of, wl_yes, resolve_roots, extension_rules_match_cli_tables, hidden_detection_checks_all_components, root_resolution_rejects_missing_paths_and_removes_nested_roots. Dos detalles: la deteccion de oculto comprueba **todos** los componentes de la ruta, y la resolucion de raices elimina las raices anidadas.
- build-support/ - el versionado: app_version.py (generador de contador bloqueado y metadatos congelados), app_version.rs (adaptador que invoca al generador en build time), app_version_runtime.rs (metadatos embebidos y manejador de --version), y un README con el contrato de versionado compartido.

## Las tres mejores ideas

1. **La politica de ficheros es codigo con tests, no una convencion.** file_policy.rs -> hidden_detection_checks_all_components y root_resolution_rejects_missing_paths_and_removes_nested_roots. Que una ruta "oculta" se detecte en todos sus componentes y que las raices anidadas se eliminen son detalles que se olvidan al reimplementar y que luego dan resultados raros (buscar dos veces lo mismo, o saltarse ficheros).
2. **El indice de Aho-Corasick decide antes de buscar.** matching.rs -> may_match_bytes y count_bytes: antes de pasar el regex, el matcher comprueba si el patron literal puede aparecer. Es la diferencia entre "buscar con regex" y "buscar rapido y confirmar con regex".
3. **La version se genera con un contador bloqueado en build time.** build-support/app_version.py es un generador determinista que se invoca desde build.rs y cuyo resultado se embebe en el binario. Es una cadena de suministro de release reproducible: la version del binario no depende de un servidor ni de git describe en el momento del build.

## Qué podría tomar MegaDaemon

- rust-core/src/re_strings.rs + rust-core/src/format_oracle.rs: el motor de busqueda con la optimizacion de "puede aparecer" (may_match_bytes) es directamente aplicable al indice de cadenas del motor de reversing.
- rust-core/src/util_fs.rs + rust-core/src/re_decompilers.rs: la politica de ficheros (ocultos en todos los componentes, raices anidadas eliminadas) evita dobles Recorridos en cualquier inventario.
- rust-core/src/self_update.rs: el versionado determinista con contador bloqueado y metadatos embebidos, que es lo que permite verificar una release.
- rust-core/src/doctor.rs: la idea de que sin argumentos la herramienta haga algo util y explicito (auditar el directorio actual), que es un buen default para un binario de linea de comandos.

Ganancia: busqueda rapida con la politica de ficheros resuelta en codigo, y un versionado de release determinista y verificable.

**Puerto directo:**
- `src/main.rs` (`main) -> `rust-core/src/re_strings.rs`
- `src/cli.rs` (`parse_args, stdin_is_pipe, parse_args_from) -> `rust-core/src/util_fs.rs`
- `src/matching.rs` (`find, next, may_match_bytes) -> `rust-core/src/self_update.rs`
- `src/search.rs` (`preprocess_pattern, append_snippet, context_start) -> `rust-core/src/util_fs.rs`

## Riesgos

- **Reutilizacion:** sin fichero LICENSE en el repo (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.
- **Codigo algo desordenado**: el propio README lo dice ("The old Bash/Python search implementation has been removed"), hay un binario historico versionado en la raiz (g/) que hay que ignorar, y el README avisa de usar el binario freshly built en lugar del historico. Tomar las ideas, no el fichero.
- **PDF en memoria**: pdf-extract carga el documento entero; con PDF grandes el consumo de memoria crece. Para un daemon que indexa ficheros, conviene un limite.
- **Madurez**: 20 ficheros, 0 estrellas, un solo autor. Util como referencia de rendimiento, no como dependencia.
