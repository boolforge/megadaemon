# ShageeshanT/plumo

- URL: https://github.com/ShageeshanT/plumo
- License: MIT | Language: Rust (+ TypeScript/React, Tauri) | Stars: 0 | Last push: 2026-12-03
- Size: 306 files (28 `.rs`, 69 `.tsx`, 62 `.css`, 38 `.ts`), 4 MB

## Que es
App de escritorio para Windows: señalas una carpeta con CSV, Excel, Parquet o JSON, haces una pregunta ("¿cómo van las ventas por región?") y obtienes un **cuadro de mando interactivo** con un hallazgo escrito, las cifras clave con su tendencia y los gráficos. La IA es local (un modelo privado que se instala en tu equipo, 2,8 GB) o tu suscripción de ChatGPT/Claude; los ficheros nunca salen del ordenador. También hay historial, deshacer, paleta de comandos, vista previa de tablas, y un detalle muy poco común: copiar un gráfico a PowerPoint/Word/Excel como **gráfico real y editable con sus datos**.

## Stack
Tauri + React/TypeScript. Motor de datos **DuckDB** (vía `engine.rs`) para consultar los ficheros de la carpeta. Tres piezas Rust en `src-tauri/src/`: `engine.rs` (manifiesto y consulta de ficheros), `smallplan/` (el planificador), `spec.rs` (el contrato del cuadro), `generate.rs`, `providers/`, `clipboard/`, `local.rs` (instalación de la IA local). Front en `src/` con `viz/` (36 ficheros de gráficos), `ui/` (49) y `components/`. Instalación por PowerShell de una línea; 64 bits, 8 GB de RAM.

## Arquitectura
- `src-tauri/src/smallplan/menu.rs` — el **menú**: los granos, medidas, ejes de fecha, uniones y fuentes que el modelo puede pedir (`Grain`, `DateAxis`, `Join`, `Source`, `Target`, `Measure`, `Group`, `Menu`, `human`).
- `src-tauri/src/smallplan/build.rs` — la traducción del plan a SQL (`Resolved`, `where_sql`, `target_total`, `cur_prev_cte`).
- `src-tauri/src/spec.rs` — el contrato de salida: `DashboardSpec`, `Widget`, `WidgetKind`, `ValueFormat`, `json_schema`, `parse`, `normalize`, `check_template`, `check_result`, `usable_trend`.
- `src-tauri/src/generate.rs` — la ejecución (`build`, `build_small`, `run_widgets`, `run_trend`, `reopen`).
- `src-tauri/src/engine.rs` — DuckDB y el inventario de la carpeta (`Manifest`, `TablePreview`, `is_data_file`).
- `src/mock.ts` — un backend simulado con escenarios, para desarrollar la UI sin motor real.

## Las tres mejores ideas
1. **El modelo elige de un MENÚ; el código construye el plan.** `smallplan/menu.rs` define los granos, medidas, fechas y joins permitidos, y `build.rs` traduce el plan a SQL. Los tests lo dicen explícitamente: `the_schema_only_allows_menu_names`, `names_outside_the_menu_are_left_out_with_a_note`, `a_malformed_answer_is_asked_again_once`. La idea: **el modelo no escribe SQL, elige sobre un catálogo cerrado**, y lo que no está en el menú se descarta con una nota en vez de ejecutarse. Dónde vive: `src-tauri/src/smallplan/`.
2. **El plan se guarda; al reabrir no se llama a la IA.** `generate.rs` (`reopen`, `build_small`) vuelve a ejecutar los datos de un cuadro guardado sin volver a pedir nada al modelo: "saved dashboards reopen with fresh numbers and no AI call". La idea: **separar el plan (paga la IA) de los datos (barato)**, y poder reabrir sin coste. Dónde vive: `src-tauri/src/generate.rs`.
3. **El contrato de salida es un esquema validado, y se aceptan los JSON con valla.** `spec.rs` (`json_schema`, `parse`, `normalize`, `check_template`, `check_result`, `usable_trend`, `parses_fenced_json`, `v1_defaults_and_pie_alias`) valida la respuesta del modelo contra un esquema y, si un widget no cumple, ese widget se degrada (nunca rompe el cuadro). Dónde vive: `src-tauri/src/spec.rs`.

## Qué podría tomar MegaDaemon
- **El modelo elige sobre un catálogo cerrado.** MegaDaemon ya tiene catálogos vivos (`rust-core/src/catalogo_vivo.rs`, `model_catalog.rs`, `api_registry.rs`) y una política de herramientas (`tool_policy.rs`). La idea: en vez de "el modelo dice qué herramienta y con qué argumentos", "el modelo elige una entrada del catálogo y rellena huecos". Concreto: `rust-core/src/catalogo_vivo.rs` + `rust-core/src/tool_policy.rs`.
- **Validar la salida del modelo contra un esquema y degradar en vez de fallar.** `spec.rs` (`json_schema`, `parse`, `normalize`, `check_result`) es el patrón para el canal estructurado: si un campo no cuadra, se normaliza o se omite ese widget, y el resto sigue. Concreto: `rust-core/src/acp_schema.rs` + `rust-core/src/format_oracle.rs`.
- **Plano guardado + datos frescos, sin pagar la IA otra vez.** MegaDaemon tiene `rust-core/src/snapshot.rs` y `cache_keepalive.rs`: aplicar la separación "plan cara / datos barata" al motor de auto-mejora y a los cuadros de la Web UI evitaría llamadas repetidas. Concreto: `rust-core/src/snapshot.rs`.
- **Un backend simulado para la UI.** `src/mock.ts` (escenarios, `firstRun`, `partial`) es el mismo patrón que ya usan otras apps de esta tanda; MegaDaemon podría tener un modo demo en `rust-core/src/webui.rs` para trabajar en la interfaz sin el daemon.


**Puerto directo:** `src-tauri/src/smallplan/menu.rs` (`Menu`, `Grain`, `Measure`, `DateAxis`, `Group`) -> `rust-core/src/catalogo_vivo.rs` (catálogo cerrado: el modelo elige de un menú y lo que no está, no existe).

**Puerto directo:** `src-tauri/src/smallplan/build.rs` (`Resolved`, `from_id`, `fit_kind`, `target_dim`) -> `rust-core/src/format_oracle.rs` (resolver el modo de operación antes de ejecutar nada).

**Puerto directo:** `src-tauri/src/spec.rs` (`json_schema`, `parse`, `normalize`, `check_template`) -> `rust-core/src/acp_schema.rs` (validar la salida del modelo contra un esquema y degradar en vez de fallar).

**Puerto directo:** `src-tauri/src/generate.rs` (`reopen`, `run_widgets`, `Job`) -> `rust-core/src/snapshot.rs` (plan guardado y datos frescos: reabrir sin volver a pagar la IA).

**Puerto directo:** `src/mock.ts` (`mockCommand`, `scenario`, `firstRun`) -> `rust-core/src/webui.rs` (backend de demostración para trabajar en la UI sin daemon).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Windows only y muy joven**: 0 estrellas, creado el 1 de diciembre de 2026, 306 ficheros. App de escritorio con mucho trabajo visual (`src/ui/` con 49 ficheros, `design/` con 41) y relativamente poco núcleo conceptual.
- **Riesgo de inyección en el SQL**: la construcción del plan es la parte más delicada; el repo la resuelve con un menú cerrado, pero el patrón sólo es seguro si el menú no puede ampliarse desde fuera. Si MegaDaemon adopta la idea, el catálogo debe ser de sólo lectura en runtime.
- **El "copiar gráfico como objeto de Office"** (`clipboard/`) es una función muy concreta de Windows (Office/OOXML); el resto de la plataforma no aplica.
- **Modelo local de 2,8 GB y 3,5 GB de RAM**: el prefijo "local-first" tiene un coste real de recursos que hay que declarar en la UI, no esconder.
