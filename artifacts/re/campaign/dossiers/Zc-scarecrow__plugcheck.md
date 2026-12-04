# Zc-scarecrow/plugcheck

- URL: https://github.com/Zc-scarecrow/plugcheck
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 28 files

## Que es

Validador y scaffolder de paquetes "Agent Plugins 1.0", un estandar abierto para que un mismo plugin funcione en VS Code, Cursor, GitHub Copilot, ChatGPT y Codex, Kiro y otros clientes. Binario estatico sin dependencias en tiempo de ejecucion. Es el repo mas pequeno y mas enfocado del lote: 28 ficheros, una idea, muy bien ejecutada.

## Stack

Rust con un perfil de release agresivo (LTO, strip, opt-level, panic abort, codegen-units=1) para producir un binario estatico minimo. Dependencias minimas: clap para la CLI, serde + serde_json para los ficheros de configuracion, tempfile para los tests. Sin framework, sin async, sin red. CI en .github/workflows/ci.yml. Un plugin de ejemplo en demo-plugin/ y documentacion en docs/.

## Arquitectura

- src/report.rs - el modelo de resultado: Severity, Diagnostic, Report, JsonReport, Summary, con error, warning, info, with_hint, push, errors, warnings. La salida es estable y legible por maquina.
- src/validate/plugin.rs - validacion de plugin.json: check_plugin_json, parse_schema_version, validate_name, is_reverse_domain, name_valid, name_invalid. Comprueba el nombre de dominio invertido (com.empresa.plugin).
- src/validate/mcp.rs - validacion de mcp.json: check_mcp_json, check_server, stdio_requires_command, http_requires_url, sse_requires_url, version_mismatch_is_error. El transporte determina que campos son obligatorios.
- src/validate/skills.rs - validacion de skills/: Frontmatter, parse, check_skills, accepts_utf8_bom_before_first_fence, rejects_missing_fence, handles_quoted_values, keeps_colons_inside_values. El parser de frontmatter es un parser real, no un regexp.
- src/scaffold.rs - generacion de plugins: plugin_json, mcp_json, skill_md, readme_md, scaffold, scaffold_from_template. Los templates pueden contener marcadores {{name}}.
- src/pack.rs - empaquetado ZIP reproducible: Packed, ZipEntry, crc32, put16, put32, collect_files, normalized. Implementa el formato ZIP a mano (con sus campos little-endian) para garantizar salida reproducible.
- src/compat.rs - informe de compatibilidad: CompatReport, check_compat, render_human, reports_declared_clients_and_transports, warns_when_clients_are_missing.

## Las tres mejores ideas

1. **Aislamiento de fallos: una skill rota avisa pero no invalida el plugin.** El README lo llama "failure-isolation principle" y es la decision de diseno central: validate/skills.rs reporta los problemas de una skill como warning, no como error. Consecuencia: un plugin con una skill subtly rota sigue siendo utilizable. Es el mismo criterio que un gate bien disenyado debe tener (fallar cerrado en lo critico, fallar abierto en lo accesorio).
2. **Salida estable en JSON para CI.** report.rs -> JsonReport con Summary de errors, warnings y skills_checked, y codigo de salida 0/1 segun validez. Los findings informativos (--verbose) nunca cambian el codigo de salida. Es la convencion correcta para una herramienta que se mete en un pipeline.
3. **ZIP reproducible escrito a mano.** pack.rs -> crc32, put16, put32, normalized: el mismo contenido produce el mismo byte a byte, con entradas normalizadas (mtime fijo, orden estable). La reproducibilidad es lo que permite verificar un paquete por hash, que es justo lo que hace falta cuando distributes plugins.

## Qué podría tomar MegaDaemon

- rust-core/src/skills.rs + rust-core/src/capability.rs: el criterio de aislamiento de fallos al cargar skills/plugins es directamente aplicable: una skill defectuosa no debe tumbar el motor de delegacion. MegaDaemon tiene skills.rs; el estandar Agent Plugins 1.0 es un formato de paquete que podria leer.
- rust-core/src/catalogo_vivo.rs + rust-core/src/plugin_data.rs: el formato de plugin (plugin.json + mcp.json + skills/) es un formato de intercambio razonable para los plugins de MegaDaemon.
- rust-core/src/gates.rs: el patron "error vs warning" con codigo de salida y salida JSON es como un gate deberia reportar a la CLI y a la Web UI.
- rust-core/src/crypto_scan.rs: el empaquetado reproducible es la base para firmar y distribuir artefactos de MegaDaemon (modulos, hooks) de forma verificable.

Ganancia: un formato de paquete interoperable para los plugins de MegaDaemon, con validacion y empaquetado reproducibles que se pueden verificar por hash.

**Puerto directo:**
- `src/report.rs` (`error, warning, info) -> `rust-core/src/skills.rs`
- `src/validate/plugin.rs` (`check_plugin_json, parse_schema_version, validate_name) -> `rust-core/src/catalogo_vivo.rs`
- `src/validate/mcp.rs` (`check_mcp_json, check_server, report) -> `rust-core/src/gates.rs`
- `src/validate/skills.rs` (`parse, get, check_skills) -> `rust-core/src/crypto_scan.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de un estandar en cierne**: Agent Plugins 1.0 es nuevo y el repo mismo lo declara. Si el estandar cambia, el validador queda obsoleto. Tratarlo como referencia de forma, no de formato.
- **Riesgo de parser de frontmatter**: parsear YAML a mano es donde se cuelan los bugs (BOM, comillas, dos puntos). Los tests cubren esos casos concretos, lo cual es buena senal, pero sigue siendo codigo critico.
- **Validador sin enforcement**: validar no es lo mismo queCXexecutar. Un plugin validado puede seguir siendo malicioso. En MegaDaemon, la validacion debe ser una de las capas, nunca la unica (gates.rs, tool_policy.rs).
