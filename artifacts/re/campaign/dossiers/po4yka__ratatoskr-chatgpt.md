# po4yka/ratatoskr-chatgpt

- URL: https://github.com/po4yka/ratatoskr-chatgpt
- License: BSD-3-Clause | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 460 files (119 `.rs`, **264 `.md`**, 21 `.yaml`), 2 MB

## Que es
El *bounded context* de archivo de ChatGPT dentro del proyecto mayor "Ratatoskr": conserva las exportaciones oficiales de ChatGPT como **evidencia inmutable**, normaliza proyectos y grafos de conversaciones, archiva los recursos referenciados y publica proyecciones locales consultables, todo **sin depender de una sesión de navegador de ChatGPT viva**. Además gestiona borrado de privacidad con lápidas y re-anuncio de lo que queda. No es una app de escritorio: es una pieza de servicio con contrato de datos y bus de eventos.

## Stack
Rust con un contrato de "hechos" (`ai_archive.*`) publicado por un **outbox transaccional** a JetStream bajo la identidad NATS del servicio. Especificaciones en YAML (`specs/`, 21 ficheros), skills del proyecto en `.agents/skills/` (21 skills de Rust: `rust-async-internals`, `rust-borrow-semantics`, `rust-tdd`, `rust-lints`, `rust-observability`, `rust-security`, `rust-serde`, `rust-panic-safety`, `rust-crate-architecture`…) y un flujo **OpenSpec** (`openspec-propose`, `openspec-apply-change`, `openspec-archive-change`, `openspec-sync-specs`, `openspec-update-change`). 264 ficheros `.md`: el repo es, sobre todo, especificación.

## Arquitectura
- **Importador**: lee la exportación, la guarda cruda e inmutable, hashea y correlaciona cada operación con la Plataforma; es *restart-safe* (reanudar una importación caída) y produce un informe terminal.
- **Parser**: normaliza el grafo (proyectos, Canvas, `assets.json` verificado) y admite **fixtures de owner's authorization**; sólo acepta un parser compilado con *golden* admitido.
- **Proyección**: cada importación persistida se proyecta a hechos `ai_archive.*` y un outbox transaccional los publica en JetStream.
- **Borrado**: `archive-`, `conversation-` y `tenant-scoped`; lápidas propiedad del usuario de la Plataforma y **re-anuncio de los registros que un archivo retenido todavía contiene**.
- **Re-parseo por versión exacta** y **informes de migración de parser**.
- `ArchiveReconciler` es una frontera de librería *probada* que el importador **no** llama: la reconciliación cumulativa entre snapshots no se persiste ni se publica (y el README lo dice).

## Las tres mejores ideas
1. **Un párrafo de estado que dice exactamente qué está hecho y qué no, con los motivos.** El README empieza con un bloque "Status:" que enumera lo verificado contra fixtures sintéticos, y después admite sin rodeos: "the synthetic parser is not support for a real ChatGPT export", "ArchiveReconciler is a tested library boundary that the importer does not call, so a cumulative reconciliation across snapshots is not persisted or published", y enumera lo "Planned and not implemented". La idea: **el estado real del sistema es parte de la documentación principal, no una nota al pie**. Dónde vive: la sección "Status" del `README.md`.
2. **Un flujo de cambio con skills, no con procesos.** `.agents/skills/openspec-propose`, `openspec-apply-change`, `openspec-archive-change`, `openspec-sync-specs` y `openspec-update-change` encadenan el ciclo de vida de una modificación: proponer → aplicar → archivar → sincronizar las especificaciones. La idea: **el cambio de software es un objeto con fases y artefactos**, y las skills son el vehículo. Dónde vive: `.agents/skills/openspec-*/`.
3. **Borrar de verdad significa lápida + re-anuncio de lo que sobrevive.** El borrado crea lápidas propiedad del usuario de la Plataforma y **re-anuncia los registros que un archivo retenido todavía contiene**: la idea es que el estado del sistema nunca queda ambiguo respecto a lo que se ha pedido borrar. Dónde vive: el módulo de borrado del servicio (y su contrato de hechos).

## Qué podría tomar MegaDaemon
- **El estado real del sistema, escrito en el README, como norma del proyecto.** MegaDaemon ya tiene esa cultura (`crates/gates/src/` documenta la regla y la evidencia medida; la memoria del proyecto insiste en "no|inventar nada"). Formalizarlo: cada módulo grande de `rust-core/src/` debería declarar qué está implementado, qué está verificado y qué **no** está implementado, con el motivo. Concreto: `rust-core/src/agent_mejora.rs`, `rust-core/src/delegate.rs`, `rust-core/src/subagentes.rs`.
- **Un ciclo de vida de cambio con skills (propose → apply → archive → sync).** MegaDaemon tiene `rust-core/src/skills.rs` (que ya sabe descubrir y cargar skills con frontmatter). Adoptar cuatro o cinco skills de flujo daría al daemon una forma de gestionar sus propios cambios de forma verificable. Concreto: `rust-core/src/skills.rs` + `rust-core/src/devlog.rs`.
- **Evidencia inmutable + proyección consultable.** "Los bytes oficiales son la verdad; la proyección se puede tirar y rehacer" (mismo patrón que `Sinity/polylogue`). MegaDaemon guarda journals y transcripts: aplicar la separación entre *registro inmutable* y *índice derivado* a `rust-core/src/logs.rs` y `sync_chats.rs` daríaoliansearch sin riesgo de perder evidencia. Concreto: `rust-core/src/logs.rs`.
- **Lápida + re-anuncio al borrar.** Cuando MegaDaemon borra una credencial o un artefacto (`secretos.rs`, `cert_vault.rs`, `backup_vault.rs`), dejar una lápida que diga "esto se borró" y re-anunciar lo que sobrevive evitaría el estado ambiguo. Concreto: `rust-core/src/secretos.rs`.
- **Escribir el "golden" antes que el parser.** "Se requiere un parser compilado con golden admitido antes de poder afirmar un esquema de proveedor": es exactamente la disciplina que aplica al gate de propiedad intelectual de MegaDaemon. Concreto: `crates/gates/src/propietario.rs`.


**Puerto directo:** `crates/chatgpt-archive/src/contract_projection.rs` (`project_import_facts`, `head_digest`, `completeness_report`) -> `rust-core/src/logs.rs` (proyección a hechos con digest de cabecera e informe de completitud).

**Puerto directo:** `crates/chatgpt-archive/src/privacy_deletion/rows.rs` (`insert_tombstones`, `mark_tombstone_finalized`, `delete_scoped_rows`) -> `rust-core/src/secretos.rs` (borrado con lápida y finalización atómica).

**Puerto directo:** `crates/chatgpt-archive/src/contract_projection/reannounce.rs` (`find_survivors`, `reannounce`, `retained_under_deleted`) -> `rust-core/src/sync_chats.rs` (re-anunciar lo que un archivo retenido todavía contiene tras un borrado).

**Puerto directo:** `crates/chatgpt-archive/src/blob_store.rs` (`read_verified`, `BlobStore`) -> `rust-core/src/recording_vault.rs` (almacén de bytes con lectura verificada).

**Puerto directo:** `crates/chatgpt-archive/src/portable_export.rs` (`PortableArchiveExporter`, `export_to_bytes_with_assets`) -> `rust-core/src/sync.rs` (exportación portable del archivo).

## Riesgos
- **Licencia BSD-3-Clause** (dato de cabecera): puerto directo del código, con la cláusula de no-endosamiento y la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Contexto de sistema distribuido**: el repo asume JetStream, identidad NATS, la Plataforma y un "tenant"; MegaDaemon es un daemon local. La mayoría de la arquitectura no es transferible; lo transferible es la *disciplina de honestidad* y el *ciclo de cambio*.
- **Riesgo de privacidad**: el servicio maneja exportaciones de ChatGPT con datos personales y tesis de borrado. Cualquier idea de borrado en MegaDaemon debe revisarse con el mismo cuidado que `crates/gates/src/propietario.rs` y la directiva de secretos (`secretos.rs`).
- **Sin comunidad**: 0 estrellas, sin issues, y el propio README admite que "Ratatoskr is in development" y que "no database holds data that has to survive a schema change". Es un sistema en construcción: hay que leerlo como tal.
- **Volumen documental desproporcionado**: 264 `.md` frente a 119 `.rs`. La lesson para MegaDaemon es que la especificación pesa más que el código, pero también que ese coste hay que pagarlo.
