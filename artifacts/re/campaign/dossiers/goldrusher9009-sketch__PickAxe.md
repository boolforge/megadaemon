# goldrusher9009-sketch/PickAxe

- URL: https://github.com/goldrusher9009-sketch/PickAxe
- License: MIT + Apache-2.0 (doble licencia en la raiz) | Language: Rust | Stars: 1 | Last push: 2026-11-30
- Size: 1190 files (árbol HEAD; 839 en crates/, 110 en assets/, 85 en vendor/, 35 en packaging/)

## Que es
Servidor MCP (y CLI) para **estudiar como esta hecho un software** -- webs, aplicaciones de escritorio y de móvil, juegos y ficheros -- y reconstruirlo en limpio.
El flujo completo es estudiar, construir, comprobar y dejar listo: un agente de programacion construye un proyecto nuevo en el stack que le pidas y después se compara con el original y se refina hasta que se parece.
Es la misma categoría que el motor de RE de MegaDaemon, peroorientado a producto: el valor esta en el **bucle de reconstrucción verificada** (comparar el resultado con el original pantalla a pantalla) más que en el desensamblado.
Va dirigido a quién quiere entender una aplicación o un juego y hacer su propia versión, con la evidencia a la vista.

## Stack
- **Rust** con un workspace grande (crates/ con 839 ficheros), apps de CLI, web (WASM) y de escritorio, y un **toolkit de ingeniería inversa** que el instalador coloca junto al ejecutable.
- **Servidor MCP** expuesto por HTTP (también como servidor alojado de solo lectura en pickaxe.run/mcp) y, a la vez, **cada herramienta es un subcomando de la CLI**: mismo motor para la app de escritorio, la CLI y cualquier agente MCP.
- Instaladores para macOS/Linux (sh) y Windows (PowerShell) que conectan el servidor a todos los clientes que Detecten (Claude Code, Cursor, Codex, Gemini CLI, Copilot); --no-rea y --dry-run disponibles.
- CLI en Rust instalable con cargo install, con 30+ herramientas listadas por "pickaxe-cli doctor".
- **pickaxe-web**: aplicación WASM que hace la triaje de binarios (ELF, PE, Mach-O, DOS) en el navegador, sin que el fichero salga del cliente.

## Arquitectura
- **Ciclo con evidencia**: "Every answer cites the evidence behind it, and anything the tools are unsure about is flagged, not guessed." El ejemplo del README enseña el resultado: 12 paginas mapeadas, 9 llamadas a servidor entendidas, la copia escrita, 11 de 12 pantallas coinciden con el original y **1 pantalla necesita tu ojo**.
- **Clean room por defecto, deep opcional**: "Clean room (default) works only from what a user can see. Deep also reads program code, for your private, authorized use." Los flags son globales y por ejecución (--deep, que entra en conflicto con --clean_room), de modo que la decisión se toma siempre explícitamente y no por defecto global.
- **Permiso de ejecución con escalamiento explícito**: el flag global --allow_run es "Allow tools that run code or change a device without asking", es decir, el nivel de permiso se eleva a mano y por corrida.
- **Un motor, muchas superficies** (apps/pickaxe-cli/src/main.rs): "every tool as a subcommand, the MCP server, setup, doctor and headless chat", con códigos de salida declarados (0 correcto, 1 la operación fallo con error estructurado impreso, 2 error de uso, 130 interrumpido).
- **tool_args.rs**: el parseo genérico de argumentos usa el **JSON schema de la herramienta** para tipar cada flag, acepta --json con objeto literal o con @fichero.json, y deduce el formato de salida (--output-format global, o --format cuando la herramienta no tiene el suyo).
- **output.rs**: formatos json (bonito si hay TTY), jsonl, md, text, csv y tsv (las filas de un resultado, pensadas para una hoja de calculo).
- **rebuild_cmd.rs**: el workflow entero en headless, con las preguntas y aprobaciones respondidas en la terminal o automáticamente con --unattended, donde **las aprobaciones se rechazan**, de modo que nada fuera del proyecto ocurre sin una persona.
- **El proyecto vive en una carpeta** (--project, extensión .cany) donde se guardan la evidencia, la memoria y el diario, creados si faltan.
- **Triaje en el navegador** (apps/pickaxe-web/src/triage.rs): triage puro y sincrono (sin reloj, hilos ni sistema de ficheros, para que sea seguro en el navegador), con un límite de lectura (4 MB) para la entropia, el SHA-256 del fichero y las limitaciones explicitas en el resultado.
- **Conciencia de DPI en Windows** (build.rs): manifiesto PerMonitorV2 para que las capturas de ventana y las coordenadas de pantalla esten en pixeles reales a cualquier escalado; si falta el compilador de recursos es un aviso, salvo que el workflow de release lo convierta en error.

## Las tres mejores ideas
1. **Cada respuesta cita la evidencia, y lo que las herramientas no saben con certeza se marca como dudoso en vez de inventarse.** El motor produce hechos con su respaldo (12 paginas, 9 llamadas a servidor) y separa lo verificado de lo que necesita_revision humana ("1 screen needs your eye"). *Por que es buena:* es la diferencia entre una herramienta de RE que informa y una que entretiene; el patrón es directamente transferable al motor de RE de MegaDaemon (re_engine.rs, re_fusion.rs): cada afirmacion del informe lleva su artefacto de respaldo y las zonas sin cobertura se declaran. *Donde esta:* la capa de evidencia del motor y el formato de salida de la CLI (que expone la evidencia estructurada en JSON).
2. **Clean room y deep como una decisión por ejecución, no una configuración permanente.** Los dos modos son flags globales que se contradicen entre si, y el deep es el que abre la lectura de código del objetivo. *Por que es buena:* el nivel de permiso queda registrado en el comando que se ejecuto y no en un estado que alguien cambio hace tres dias; además el deep se puede limitar a una corrida puntual. *Donde esta:* los flags globales de apps/pickaxe-cli/src/main.rs y la distincion clean room/deep del README.
3. **Un solo motor, muchas superficies, y una CLI que es también el servidor MCP.** Cada herramienta es a la vez un subcomando y un tool MCP, con códigos de salida y formatos de salida uniformados (json, jsonl, md, csv, tsv), y el parseo de argumentos derivado del JSON schema de la herramienta. *Por que es buena:* mantiene una sola implementación (el motor) y permite usarla desde un agente, desde un script o desde la app sin divergencias; el CSV/TSV además hace que la salida sea directamente consumible por una hoja de calculo o por el board de MegaDaemon. *Donde esta:* apps/pickaxe-cli/src/main.rs, tool_args.rs y output.rs.

Extra: el **modo unattended que rechaza las aprobaciones** (en vez de aprobarlas solo) es una decisión de diseño muy segura: la automacion no puede ampliar el alcance de permisos.

## Qué podría tomar MegaDaemon
- **rust-core/src/re_engine.rs + rust-core/src/re_fusion.rs + rust-core/src/re_ir.rs**: la idea de la **comparación verificadora entre lo reconstruido y lo original, pantalla a pantalla, con las discrepancias marcadas para revisión humana** es la evolución natural del motor de RE de MegaDaemon. Concreto: en re_fusion.rs, un paso de verificación que compare el resultado reconstruido con el original y emita un recuento (N de M coinciden) más la lista de discrepancias, sin decidir por el usuario. Ganancia: convierte "he descompilado esto" en "esto coincide en N de M puntos, y estos son los que hay que mirar".
- **rust-core/src/mcp_server.rs + rust-core/src/tool_policy.rs**: la idea del **mismo motor expuesto como CLI y como MCP con formatos de salida unificados** es aplicable: cada herramienta de RE de MegaDaemon debería tener su verbo de CLI y su tool MCP, con salida JSON canonica y salida CSV para el board.
- **rust-core/src/gates.rs + rust-core/src/tool_policy.rs**: la idea de los **niveles de acceso (clean room frente a deep) decididos por corrida** es aplicable a las herramientas de RE: una corrida solo puede analizar lo observable, y el acceso al código descompilado requiere una escalacion explícita y por ejecución.
- **rust-core/src/disasm.rs + rust-core/src/binwalk_die.rs + rust-core/src/format_oracle.rs**: la idea del **triaje en el navegador sin que el fichero salga del cliente** es una idea de privacidad aplicable: una vista de triaje de binarios (tipo, tamaño, sha256, entropia) ejecutada en el cliente, útil para la UI de MegaDaemon con APK y binarios.
- **rust-core/src/board.rs + rust-core/src/agent_digest.rs**: la idea del **salida CSV/TSV de un resultado** es directamente consumible por el board de MegaDaemon.

**Puerto directo:**

- `crates/evidence/src/canonical.rs` (`canonical_json`) -> `rust-core/src/re_engine.rs`.
- `apps/pickaxe-cli/src/main.rs` (`deep_for_run`) -> `rust-core/src/mcp_server.rs`.
- `apps/pickaxe-cli/src/output.rs` (`Format`) -> `rust-core/src/gates.rs`.

- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/evidencia_canonica.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: goldrusher9009-sketch/PickAxe, `crates/evidence/src/canonical.rs` (`canonical_json`).
## Riesgos
- **Doble licencia MIT + Apache-2.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva el aviso de la licencia elegida (una de las dos, con su cabecera).
- **Zona etica y legal sería**: reconstruir aplicaciones y juegos ajenos, en modo deep leyendo su código, es un terreno de propriedade intelectual. El propio proyecto distingue clean room (solo lo que un usuario puede ver) de deep (lee el código) y limita el deep a uso privado autorizado, pero hay que revisar los terminos antes de usar cualquier parte.
- **Servidor alojado que analiza webs de terceros**: pickaxe.run/mcp expone análisis de sitios públicos desde infraestructura ajena, con implicaciones de privacidad y de condiciones de servicio.
- **Superficie muy grande**: 1190 ficheros con 85 vendorizados y un toolkit de RE completo; la mitad del valor son las herramientas de análisis, que se solapan con lo que MegaDaemon ya tiene.
- **1 estrella, push reciente**: sin adopción; el valor esta en el bucle de verificación y en el modelo clean/deep.
