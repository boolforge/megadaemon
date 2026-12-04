# j-pirate/patrimoine

- URL: https://github.com/j-pirate/patrimoine
- License: GPL-3.0 | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 1151 files

## Que es
"Patrimoine": una aplicación **libre de gestión patrimonial familiar**, en francés, para Linux. Permite seguir a varios miembros de una familia, sus activos, sus inmuebles, sus cuentas y sus participaciones en sociedades. El README advierte, con humor: "/!\ Entièrement programmé avec l'IA (ChatGPT)" — fue escrito íntegramente con IA.

## Stack
Rust. Distribución como AppImage (Pop!_OS 22.04, Ubuntu 22.04) y archivo .deb (Debian 13). Localización al francés. Asistente opcional incorporado y ocho tutoriales ilustrados para las primeras entradas sin conexión.

## Arquitectura
- Aplicación de escritorio Rust con su propio motor de persistencia.
- `distribution/0.3.0-popos22.04/` — el AppImage y su README de instalación.
- Dominio: personas → activos → bienes inmuebles / cuentas / participaciones en sociedades; el dashboard muestra el reparto de bienes y deudas y su evolución.

## Las tres mejores ideas
1. **Software libre orientado a dominio, con la IA como autor y no como buzzword** (el aviso "/!\ Entièrement programmé avec l'IA"). *Por qué es buena*: el repo es un caso real de "un producto entero producido por un agente", y aporta una lección sobre qué hace falta para que eso funcione: un dominio acotado (patrimonio familiar), un tutorial para las primeras entradas, y un asistente opcional. *Dónde*: la nota del README y el asistente incorporado.
2. **El dashboard de reparto y evolución** en vez de un CRUD de tablas. *Por qué es buena*: la vista principal de una herramienta de gestión patrimonial no es el formulario, es la foto de la situación. Aplicable a la Web UI de MegaDaemon: una vista de "estado del sistema" (salud de los agentes, gates passed/failed, coste) antes que un listado. *Dónde*: la vista principal de la app.
3. **Tutoriales ilustrados y modo offline para las primeras entradas** (ocho tutoriales). *Por qué es buena*: la fricción de un producto de datos no está en el modelo, está en la primera entrada. Es un patrón de onboarding transferible a la Web UI de MegaDaemon. *Dónde*: los tutoriales incluidos en la app.

## Qué podría tomar MegaDaemon
- **Onboarding guiado**: la Web UI de MegaDaemon, cuando se instala por primera vez, debería tener un camino guiado de 3-5 pasos (conectar un backend, autorizar un directorio, lanzar el primer agente) con datos de ejemplo. Punto de integración: la Web UI y el flujo de primer arranque en `rust-core/src/`.
- **Dashboard de estado como vista principal**: antes del listado de sesiones, un panel con salud, cuota, gates y coste. Punto de integración: la API de estado de la Web UI.
- **"Produit par IA" como claim honesto**: el repo lo dice sin adornos. MegaDaemon, que es un daemon agéntico, podría declarar de forma explícita qué partes son generadas y cuáles revisadas por humanos — que es justo lo que exige el gate de propiedad intelectual del proyecto.

### Puerto directo

**Puerto directo:** `crates/domain/src/registry.rs` (`RegistrySnapshot`, `validate_interval`, `RegistryHistoryEvent`) -> `rust-core/src/store_manager.rs`.
**Puerto directo:** `crates/domain/src/consolidation.rs` (`ConsolidationReport`, `EconomicWeight`, `RegistryIndex`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `crates/domain/src/guided.rs` (`GuidedRecord`, `GuidedFamilyInput`, `GuidedPropertyInput`) -> `rust-core/src/webui.rs`.
**Puerto directo:** `crates/application/src/dashboard.rs` (`DashboardService.get_dashboard`, `export_dashboard_report`) -> `rust-core/src/webui.rs`.

## Riesgos
- **Reutilizacion:** GPL-3.0. **Puerto directo**: el fichero se copia a rust-core conservando su cabecera GPL-3.0; el conjunto enlazado queda copyleft y hay que decirlo en la licencia del daemon.