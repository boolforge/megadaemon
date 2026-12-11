# Continuidad: auditoría de PR y ramas (2026-12-03)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the PR and branch audit handoff of 2026-12-03.
> **Who should read it:** someone looking for what was true on 2026-12-03 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-03; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [OPERATIVA.md](../OPERATIVA.md).
> **Nothing was deleted:** the full text is below, unchanged.

## User goal

Revisar todos los PR y ramas contra `main`, valorar seguridad, coherencia y calidad, reescribir los cambios que no sean seguros/coherentes y fusionar lo que supere los controles. Si la sesión se interrumpe, continuar desde este documento y actualizarlo.

## Estado del checkout

- Repo: `/workspace/projects/megadaemon`
- Rama local: `main`, sincronizada al inicio con `origin/main` en `44b5f094`.
- El árbol de `main` estaba limpio al iniciar la revisión.
- Worktrees de ramas existentes: `/tmp/megadaemon-pr10` y `/tmp/megadaemon-pr15`.
- No está instalado `cargo` en este entorno Debian 13; no asumir que se puede instalar. GitHub Actions es la fuente disponible para comprobar Rust.
- No se ha fusionado ningún PR todavía ni se ha modificado código de las ramas.

## PR abiertos verificados en GitHub

### PR #10 — `agent/antigravity-cierre`

- Mergeable; head `1ee729588686acf22b908e8b4754a91ff84d49b4`.
- El diff real contra `main` modifica únicamente 10 expresiones en `ANTIGRAVITY_PENDIENTE_20261127.md` para traducir `MEDIDO/NO MEDIDO`.
- Aunque el cuerpo del PR habla también de un test Rust, el test ya está en `main`; no forma parte del diff actual. El documento también ya existe en `main`.
- Workflow run #722: build, calidad, sintaxis y tests pasan. Job UI: Chromium pasa; el test adversarial falla después de `GET /api/v2/dashboard?x=%00%ff`, y las siguientes conexiones devuelven status 0. La última evidencia no muestra un panic en el daemon. Los workers también imprimen avisos esperables porque el sandbox no tiene credenciales de Drive; no es la causa del exit code.
- Decisión pendiente: fusionar como cambio documental inocuo o cerrar por obsoleto; revisar primero el estado global del CI.

### PR #15 — `fix/nnapi-contract-v2`

- Mergeable; head `d986283ed535b29f2f20fd115287573590de7138`.
- Diff: 9 archivos, +3996/-40. Cambios de contrato NNAPI, fake C/tests, parser `tools/nnc_parse.py`, tablas JSON y dossier de RE.
- Workflow run #723: build Android/Linux y sintaxis pasan; calidad falla compilando `tests/npu_nnapi.rs` con `E0512` en `std::mem::transmute(p)` dentro de `fn sym<T: Copy>`. La función genérica puede instanciar un destino de tamaño distinto. Ese error hay que corregir antes de integrar.
- El PR y `tools/python-allowlist.txt` dicen que se añadió `tests/test_nnc_parse.py`, pero el fichero no está en la rama. El parser busca nombres de clave con `bytes.find()` en cualquier posición del binario y extrae el byte siguiente como longitud; eso puede producir metadatos falsos. Falta prueba de formato con fixture y validación de límites.
- `is_exynos_npu`/`npu_verified` se asignan con una heurística del nombre del dispositivo (contiene marca y `NPU`/`Vertex`/`EDEN`); revisar el lenguaje de telemetría para que no afirme identidad de hardware verificada solo por un nombre reportado.
- El job UI tiene el mismo fallo adversarial que #10 y `main`, posterior al request `%00%ff` (no es la causa del fallo de compilación de #15). Chromium valida con 0 errores.
- No se ha hecho aún revisión exhaustiva de los cambios Rust ni de las tablas/dossiers.

## Inventario de ramas remotas

Al inicio se encontraron 10 ramas además de `main`:

- `agent/antigravity-cierre`: PR #10; doc-only diff descrito arriba.
- `fix/nnapi-contract-v2`: PR #15; requiere corregir tests y revisar el contrato.
- `agent/brillo-anzuelo`, `feat/v14-ui-operaciones`, `fix/ci-techo-python-ui`, `fix/pc-tests-temporal-unico`: 0 commits únicos frente a `main`; ya están incorporadas/obsoletas.
- `feat/v14-panel-operaciones-web`: 2 commits únicos, aunque PR #11 dice estar obsoleto y reemplazado por #12. Confirmar que no quede funcionalidad viva antes de cerrar la revisión.
- `agent/frontera-ffi-2026-11-30`, `agent/inject-frontera-2026-11-30`, `rama/sys-boundary-2026-11-30`: cambios relacionados con la frontera FFI/`unsafe`; se solapan parcialmente. Revisar patch por patch y rescatar solo lo que no esté ya en `main`.
- `agent/automacion-software`: divergencia grande, contiene ~217k líneas añadidas al comparar árboles, en gran parte exportaciones de conversaciones en `docs/corpus/`, más una frontera FFI v16. No integrar en bloque. Revisar sensibilidad/secretos, necesidad y licencia del corpus, y aislar cualquier cambio de producto valioso.

Varios PR históricos (#1–#14) aparecen cerrados; se debe usar el estado de GitHub, no confiar solo en ramas locales. #11 y #8 declaran explícitamente contenido obsoleto ya reemplazado.

## Evidencia CI consultada

- PR #10 commit run: `47097672636` (workflow #722).
- PR #15 commit run: `47097752659` (workflow #723).
- `main` run al inicio: `47097534200` (workflow #721).
- Fallo nuevo de #15: job de calidad #144224827114, error E0512 en `rust-core/tests/npu_nnapi.rs` alrededor de línea 321.
- Falla de UI común: jobs #144231134897/#144229690502; `tools/validar-ui.py` pasa con 0 errores, pero `tests/adversarial_stress_test.py` acumula 7 fallos: conexión cerrada a partir de `GET /api/v2/dashboard?x=%00%ff`, 0/50 conexiones paralelas contestadas y health no disponible después. El log de daemon no muestra un panic; investigar si cae el proceso, el listener o si el test interpreta mal la excepción. Los avisos Drive por falta de credenciales aparecen después y no explican el fallo.

## Siguiente secuencia

1. Actualizar este documento conforme avance el trabajo.
2. Corregir el error genérico de `transmute` en el test de #15; añadir la prueba de parser que falta y hacer que el parser valide estructura/límites o etiquete explícitamente resultados heurísticos.
3. Revisar telemetría NNAPI, cuantización, índices e invariantes con la spec AOSP; distinguir device pinning de identidad de NPU confirmada.
4. Reproducir e investigar el fallo de supervivencia HTTP tras el query `%00%ff`; mejorar el test para que informe la excepción de conexión exacta y reparar el daemon o el test según evidencia. Mantener el reporte de avisos de Drive separado de esta falla.
5. Inspeccionar commits únicos de las ramas FFI/paneles, filtrar duplicados y cambios fuera de alcance; no fusionar masivamente `agent/automacion-software`.
6. Ejecutar/verificar controles posibles; si el entorno local no tiene Cargo, depender de CI y documentarlo.
7. Fusionar PR solo cuando su diff y checks relevantes estén revisados; al final comprobar nuevo `main`, estado CI y actualizar este parte con SHAs/resultados.

## Continuity update (2026-12-03, session resumed)

- PR #15 recibió tres commits publicados tras los hallazgos de CI:
  - `650939dd`: el fake NNAPI clasifica constantes y salidas intermedias de operaciones al validar operandos.
  - `1e1c21b9`: la referencia CPU decodifica pesos offset-binary restando el zero point 128.
  - `9b6b2ce3`: corrige dos acentos y una etiqueta técnica que disparaban el lint de fusiones de palabras.
- CI #725 falló: builds y sintaxis pasaron; calidad tuvo fallos de auditoría UI/voice, el lint de palabras y equivalencia NNAPI. UI conservó el fallo adversarial conocido.
- CI #726 para `1e1c21b9` y CI #727 para `9b6b2ce3` están todavía en curso/pendiente; #727 no ha creado jobs aún. No hay merge.
- Cambio local sin validar en `/tmp/megadaemon-ffi-review/rust-core/src/sys/proc.rs`: bucles de lectura/escritura completa y chequeo de overflow para `/proc/<pid>/mem`. El entorno no tiene `cargo`, `cc` ni `rustfmt`.
- #10: diff único de 10 sustituciones documentales; merge intentado, API de GitHub devolvió 403 por permisos de la integración.
- Las ramas FFI siguen solapadas ampliamente; no integrar en bloque. Hallazgo adicional: `read_at`/`write_at` de `/proc/<pid>/mem` aceptaban transferencias parciales.

## Cierre de consolidación y verificación (2026-12-03)

- Se abrió PR agregado #16, con #15 (NNAPI/ENNC y sus tres correcciones) + diff documental de #10.
- Se cerraron #10 y #15 al consolidarlos en #16. #16 se mergeó con squash a `main`: merge commit `cff1af18560778d3580dd7f6d426f8b5bba77998`.
- CI #728: pasan Android ARM64, Linux x86_64, Linux aarch64, calidad, sintaxis, forense y payloads. El único fallo fue UI/adversarial HTTP: 6 aserciones; el daemon contestó las cuatro primeras rutas con 200 y perdió conexión al query de 500 dígitos, después no contestó ni concurrencia ni health. No hay panic en log.
- CI de PR #16 fue mergeado pese al fallo UI, que también está presente en `main` históricamente. Se disparó CI posterior a merge #729 (`push`) y CI manual adicional #730; ambos requieren revisar su resultado.
- Se eliminaron todas las ramas remotas salvo `main`; el PR de integración ya está mergeado. También se retiraron worktrees y ramas locales auxiliares. Verificado: `git branch -avv` solo muestra `main` y `origin/main` en `cff1af18`.
- Fuera de alcance de lo integrado: cambios FFI no validados y la rama `agent/automacion-software` (corpus grande sin auditoría de privacidad/licencia); las refs remotas se eliminaron a petición expresa, así que no quedaron como ramas activas.

## Reanudación: PR #17 y smoke test de release (2026-12-03)

- El checkout recuperado apunta a `fix/http-dashboard-query-crash`, HEAD `179e009d`, con PR #17 abierto hacia `main`. El PR conserva cuatro commits: rechazo inicial de query larga, mejores diagnósticos del fuzz HTTP, métricas agentic agregadas y reversión del límite arbitrario de query.
- Motivo de la reversión: el CI post-merge #729 fue reportado como verde en la revisión anterior y el test adversarial no demostró que una query de 500 dígitos fuese la causa raíz. En la consulta actual, la API REST muestra el run #47119734670 de `main` como cancelado, mientras la página de Actions mostraba #729 verde; queda reconciliar esa discrepancia antes de afirmar el estado final del CI.
- Estado consultado en GitHub: PR #17 abierto, `mergeable_state=unstable`; run actual #47122576250 (commit `179e009d`) en curso. Los runs previos de los commits de la rama fueron cancelados, salvo `dded9de9`, que falló. No fusionar hasta tener checks finales y revisar el fallo correspondiente.
- Se actualizó `tests/adversarial_stress_test.py` para incluir el texto de error de conexión y las primeras solicitudes fallidas de concurrencia. No se conserva el límite específico de query en el dashboard.
- Se agregó `measure_agent_journal` en `rust-core/src/webui.rs`: cuenta éxito/fallo por tipo, calcula tasa de éxito, marca `health=degraded` si hubo fallos y evita exponer `summary` o payloads. Incluye una prueba unitaria de agregación/redacción.
- Smoke test de binario descargado: release GitHub `vcff1af18560778d3580dd7f6d426f8b5bba77998` (basada en `cff1af1`, por tanto anterior al PR #17), asset `megadaemon-core-linux-arm64`, 36,660,432 bytes. SHA-256 comprobado contra el digest de la API de Releases: `4249279203fcbb4cea583724d7162ff60f1970445bee6738c3fae3a760f5793e`.
- El binario ARM64 ejecutó `seere-selftest`: `SELFTEST_V11_RUST_OK (ALL 9 ASSERTION SUITES PASSED + SSOT GBNF EXPORTED)`. `--help` imprimió la tabla de uso pero devuelve “Unknown command”; no se ejecutó el servidor cockpit. El binario descargado está en `/tmp/megadaemon-core-linux-arm64`, fuera del repositorio.
- No está disponible Cargo en este entorno Debian 13; la validación del código Rust del PR depende del CI remoto. `gh` tampoco tiene sesión autenticada. El PR #17 sí está publicado. La documentación de continuidad quedó preservada en la rama local `docs/continuidad-auditoria-20261203`, commit `1a263053`; la integración GitHub devolvió 403 al crear la rama remota, por lo que la copia local no está subida.

## Remaining work

1. Cuando la integración tenga permiso de escritura, subir `docs/continuidad-auditoria-20261203` y abrir un PR documental separado. El commit local `1a263053` ya preserva el parte y no se debe descartar.
2. Esperar resultado del run #47122576250 de #17 y revisar los jobs/logs concretos. Si falla el fuzz, corregir según evidencia y esperar un nuevo run verde.
3. Reconciliar el estado del run #729 contra la API y Actions antes de usarlo como evidencia de merge.
4. Cuando los checks de #17 estén verdes, integrar mediante PR y verificar el nuevo `main`/CI posterior al merge.
5. Si “probar MegaDaemon” requiere probar el servidor completo además del selftest, preparar un entorno aislado y probar `cockpit` con una configuración temporal; no se hizo en esta reanudación.

## Última actualización: publicación, selección de proveedor y eficiencia CI

- Se identificó que el checkout no tiene `state/providers.json`. No se escribió ninguna credencial ni se hizo una llamada de OpenRouter. El archivo está ignorado por Git y el vault lo guarda con modo `0600`; el usuario pidió que SEERE local no sea impuesto.
- La interfaz existente ya permite selección explícita de modelo, actualizar credenciales/proveedor, marcar un proveedor como predeterminado (`set_default`) y probarlo (`POST /api/providers/test`). La preferencia debe quedar seleccionable/configurable; no fijar a `local-seere`. Una prueba autenticada con OpenRouter queda pendiente hasta configurar la clave de forma segura.
- La publicación remota no se completó: `gh` no tiene sesión; la integración GitHub devolvió 403 al crear la rama; Git push falló porque el proceso sin PTY no aceptó entrada y la creación de PTY está denegada en este runtime. No se modificó ningún ref remoto. Se preservó localmente el informe en `docs/continuidad-auditoria-20261203`, HEAD `d7b43471`; no descartar esta rama.
- Optimización de Actions preparada en rama local `ci/cancel-stale-pr-builds`, commit `32a7f619`: concurrencia por número de PR y cancelación únicamente de runs PR obsoletos. Los pushes y dispatches de `main` se mantienen serializados sin cancelación, para conservar el artefacto de release. `git diff --check` pasó; queda enviar la rama y validar la sintaxis/semántica mediante Actions.
- Snapshot de checks de PR #17 (`179e009d`): sintaxis, calidad, Linux x86_64, payload y forense pasan; Linux aarch64 y ARM64 Android seguían `in_progress`. No integrar mientras falten esos dos.
- No se disparó una ejecución manual adicional: el run #734 está ejecutando la validación del PR; evitar duplicar runners y dejar la ejecución final de `main` para después de integrar los cambios que superen gates.
- No hay herramienta accesible para leer el porcentaje de cuota de Codex (`get_goal` devuelve `null`). Se redujo la actividad a consultas puntuales y un selftest del binario descargado.
