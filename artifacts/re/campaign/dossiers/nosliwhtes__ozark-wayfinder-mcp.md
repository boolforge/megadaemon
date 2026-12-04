# nosliwhtes/ozark-wayfinder-mcp

- URL: https://github.com/nosliwhtes/ozark-wayfinder-mcp
- License: **sin fichero LICENSE en el repo** | Language: Rust | Stars: 0 | Last push: 2026-11-29
- Size: 42 files, 109 KB

## Que es
Un servidor MCP estático en Rust que da **recuerdo citado sobre tus propias notas Markdown**, para el ChatGPT desktop, Codex y Claude Desktop. Nada sale de la máquina: un binario, sin daemon, sin cuenta y sin índice en la nube. La promesa central: "A question comes back as a passage with a `path:line` citation and a SHA-256 revision, plus a tier (`curated`, `unclassified`, `episodic`) and provenance counts. The model answers from the citation instead of from vibes."

## Stack
Rust puro, 42 ficheros, sin runtime de Python. SQLite, hashing y criptografía compilados dentro. Dependencia opcional de `qmd` (búsqueda semántica) con un Node 20.17+ privado si no existe (sin sudo, sin tocar el Node del sistema). `templates/`, `scripts/install.sh`, `tests/`.

## Arquitectura
- `src/tools.rs` — las herramientas MCP: `recall`, `recall_scan`, `open_passage`, `checkpoint`, `digest_of`, `path_exists`, `references`.
- `src/retrieval.rs` — la extracción: `token_re`, `field_re`, `fence_re`, `heading_re`, `date_re`, `terms_of`, `fence_capture`.
- `src/librarian.rs` — el bibliotecario: `walk`, `note_stems`, `index_required`, `links`, `render_report`.
- `src/checkpoint.rs` — los puntos de control: `Proposal`, `enabled`, `check_destination`, `proposal_payload`, `vault_id`, `propose`, `parse_time`, `validate`.
- `src/settings.rs` — `default_curated`, `default_imported`, `default_excluded`, `default_max_files`, `default_max_file_bytes`, `default_qmd_command`, `default_qmd_timeout`.
- `src/setup.rs` — la instalación por capas (`ensure_node`, `install_node_tarball`, `prepend_path`, `node_ok`).
- `src/mcp.rs` — el servidor MCP sobre stdio (`tool_list`, `call_tool`, `respond_error`).

## Las tres mejores ideas
1. **Toda respuesta lleva cita verificable: `path:line`, revisión SHA-256, tier y recuentos de procedencia.** La idea: **el modelo responde desde la cita, no desde la impresión**, y además se puede saber si la cita es de material curado, sin clasificar oPreferably/episódico. Dónde vive: `src/tools.rs` (`references`, `digest_of`, `checkpoint`) y `src/settings.rs` (los `default_curated/imported/excluded`).
2. **Cada capa degrada con un motivo impreso en vez de romper la instalación.** "Every layer degrades with a printed reason instead of failing the install", y el instalador acepta `--no-qmd` / `--no-clients`. La idea: **la degradación se declara y se puede desactivar a mano**. Dónde vive: `src/setup.rs` y `src/main.rs` (`apply_layers`, `resolve_vault`).
3. **Un "bibliotecario" que ordena el vault y refresca el índice, con informe.** `src/librarian.rs` (`walk`, `index_required`, `links`, `render_report`) es una tarea programada con salida legible. La idea: **la mantenimiento del archivo propio del agente es un trabajo más, con su informe**. Dónde vive: `src/librarian.rs`.

## Qué podría tomar MegaDaemon
- **Citas con `path:line` y digest en todo lo que el daemon afirma.** Esto encaja de forma directa con el motor de auto-mejora (`rust-core/src/agent_mejora.rs`, `analizar()`/`aprender()`): cada conclusión debería apuntar al fichero y línea de la que sale, con la revisión con la que se calculó. Concreto: `rust-core/src/agent_mejora.rs` + `rust-core/src/logs.rs`.
- **Tiers de material y exclusiones explícitas.** `default_curated`/`default_imported`/`default_excluded`: clasificar el material del agente (curado, importado, excluido) para que el modelo no cite de todo igual. Concreto: `rust-core/src/skills.rs` y `rust-core/src/catalogo_vivo.rs`.
- **Degradar con motivo, no fallar.** Concreto: `rust-core/src/doctor.rs` y `rust-core/src/lab_kit.rs`.
- **Un MCP estático, sin daemon ni cuenta.** Concreto: `rust-core/src/mcp_server.rs`.


**Puerto directo:** `src/tools.rs` (`recall`, `open_passage`, `digest_of`, `references`) -> `rust-core/src/agent_mejora.rs` (cada afirmación del motor con su cita `path:line` y su digest de revisión). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `src/checkpoint.rs` (`Proposal`, `propose`, `check_destination`, `validate`) -> `rust-core/src/board.rs` (punto de control con validación del destino antes de escribir). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `src/librarian.rs` (`walk`, `index_required`, `links`, `render_report`) -> `rust-core/src/devlog.rs` (tarea programada de mantenimiento con informe legible). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `src/settings.rs` (`default_curated`, `default_imported`, `default_excluded`, `default_max_files`) -> `rust-core/src/skills.rs` (tiers del material: curado, importado y excluido). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `src/setup.rs` (`ensure_node`, `install_node_tarball`, `prepend_path`) -> `rust-core/src/self_update.rs` (instalación por capas que degrada con motivo impreso). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Ya está en código:** `rust-core/src/citas_digest.rs` (commit `ed5cc41`), 8 tests propios en verde (crate aislado); destino `rust-core/src/agent_mejora.rs`. Citas con digest: cada afirmacion apunta a `ruta:inicio-fin` y a la revision con la que se leyo; si el fichero cambio, la cita se marca obsoleta y no se sirve.

**Ya está en código:** `rust-core/src/citas_digest.rs` (commit `ed5cc41`), 8 tests propios en verde (crate aislado); destino `rust-core/src/agent_mejora.rs`. citas con digest: la afirmacion apunta a ruta:linea y a su revision

## Riesgos
- **No hay fichero `LICENSE` en el repo**: no hay cesión de derechos, así que **no hay permiso de copiar**; el puerto práctico es **reimplementar** (200-400 líneas por idea).
- **Repo de un día y 0 estrellas**: nada está validado por terceros.
- **Dependencia opcional de `qmd` y de un Node privado**: la instalación descarga un runtime; en un entorno corporativo eso es un problema de política. En MegaDaemon, cualquier descarga automática debe pasar por `rust-core/src/self_update.rs` y el gate.
- **Riesgo de privacidad**: el vault Markdown es material personal; el MCP lo expone al modelo. El repo lo dice ("Nothing leaves the machine") y por eso es local, pero cualquier cliente MCP remoto cambiaría la ecuación.
- **El valor está en el formato de la cita**, no en el buscador: la parte semántica puede desaparecer; la parte de "cita + digest + tier" es la que debe permanecer.
