# PROMPT DE CONTINUACIÓN — Archivador forense de ChatGPT en MegaDaemon

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the continuation prompt for the agent that already has the ChatGPT forensic plan.
> **Who should read it:** someone looking for what was true on 2026-12-05 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-05; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CHATGPT_FORENSE.md](../CHATGPT_FORENSE.md).
> **Nothing was deleted:** the full text is below, unchanged.

> **Para el agente que YA tiene el plan.** El encargo original está mergeado en
> "main" (commit "92e0e41", fichero "EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md":
> la §1 es el encargo y las §2–§9 el contexto).  Este documento es lo que
> falta: **dónde está el trabajo, qué está hecho, qué está sin verificar y
> qué hay que terminar**.
>
> Repo: <https://github.com/boolforge/megadaemon>

---

## 1. DÓNDE ESTÁS

| Qué | Dónde |
|---|---|
| Plan (mergeado) | "main" · "EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md" · commit "92e0e41" |
| Implementación (WIP) | rama "agent/chatgpt-forense-impl" · commit "e5b37dd" |
| PR | <https://github.com/boolforge/megadaemon/pull/new/agent/chatgpt-forense-impl> |

La rama está basada en "main" CON el encargo mergeado: no hay que rebasar.

## 2. WHAT HAS BEEN DONE (read it before touching anything)

| Fichero | Qué es |
|---|---|
| "rust-core/src/chatgpt_forense.rs" (nuevo, 1.809 líneas) | el módulo: árbol, archivo, manifiesto, verificación, reindexado, informes |
| "rust-core/src/bin/md-chatgpt-forense.rs" (nuevo, 210 líneas) | el CLI: "archive", "verify", "index", "report", "status" |
| "rust-core/tests/chatgpt_forense_smoke.rs" (nuevo, 300 líneas) | el arnés: 9 pruebas deterministas, sin red y sin móvil |
| "rust-core/src/lib.rs" | una línea: "pub mod chatgpt_forense;" |
| "rust-core/src/effective_config.rs" | 6 knobs nuevos en la sección "forense" (ver §4) |
| "rust-core/src/sync_web.rs" | UNA línea: "load_vault" pasa de privado a "pub(crate)" (para leer la bóveda de sesiones).  Nada más del módulo de sincronización se toca |

Lo que hace el módulo, resumido:

- "construir_arbol": el árbol del "mapping" con TODOS los nodos (incluidos los
  que tienen "message: null"), las aristas "parent"/"children", las ramas
  alternativas, el objeto original de cada parte no textual, el
  "content.metadata" y el "message.metadata" completos.
- "archivar": pagina el listado real, escribe los bytes CRUDOS en disco antes
  de analizarlos, deriva el árbol, el Markdown y el HTML, descarga los
  adjuntos y escribe el manifiesto con el SHA-256 de cada cosa.
- "verificar": recalcula los hashes y contrasta con el manifiesto (detecta un
  fichero alterado).
- "indexar": reconstruye el manifiesto y los árboles desde los ficheros crudos
  (es la herramienta de recuperación).
- El transporte es una TRAIT ("Transporte"): "curl --output" en el móvil (el
  cuerpo viaja a un fichero, nunca por un "String" de Rust, que perdería los
  bytes) y un falso en las pruebas.

## 3. VERIFICATION STATUS (read it carefully: there is a catch)

1. **"main" NO COMPILA.** Al compilar la rama con rustc 1.100.1 salen 8
   errores, y **7 de ellos son preexistentes**: no están en el código de este
   trabajo, sino en "src/mobile/keeper.rs" (E0433 "procs::PidState",
   "procs::PidStatus", E0425 "ActorState", "estado_supervisor",
   "relanzar_supervisor") y en "src/config_drive.rs" (E0599 "as_ref" sobre un
   "serde_json::Value").  Esos ficheros NO los ha tocado esta rama: para
   probarlo hay un worktree limpio de "main" compilado aparte.
2. El octavo error sí era de este trabajo ("dyn Transporte" no era
   "Send + Sync" y el pool de hilos lo exige): corregido con el bound
   "pub trait Transporte: Send + Sync".
3. El arnés de pruebas **no se ha ejecutado todavía**: la compilación de la
   librería falla por los 7 errores ajenos antes de llegar a los tests.
4. Los gates del repositorio (crates/gates, crates/calidad) **no se han
   ejecutado**: el entorno de trabajo del que salió esta rama no tenía
   toolchain de Rust.

⇒ TU PRIMERA TAREA ES ESTA: en un entorno con Rust y con "main" arreglado (o
con el arreglo de los 7 errores, si te toca), compilar, correr las pruebas y
correr los gates.  Si "main" sigue roto, **no lo arregles dentro de esta
rama**: documéntalo como bloqueo, abre una rama aparte para "main" y dilo en
el informe.

## 4. THE 6 KNOBS (stated in the "forensic" section)

    forense.chatgpt_max_paginas          u64  = 500   (páginas del listado)
    forense.chatgpt_page_limit           u64  = 25    (conversaciones por página)
    forense.chatgpt_hilos                u64  = 4     (descargas simultáneas)
    forense.chatgpt_timeout_ms           u64  = 60000 (timeout de una petición)
    forense.chatgpt_adjuntos             bool = true  (descargar adjuntos)
    forense.chatgpt_max_adjunto_bytes    u64  = 67108864 (tope de un adjunto)

Los SEIS se leen en el código (gate "knobs": TECHO_HUERFANOS = 0), con el
getter del tipo correcto y el default de la fábrica.

## 5. DECISIONS ALREADY MADE (do not re-litigate them)

- El archivo forense es ADITIVO: nunca escribe en el almacén del sync.
- El crudo es la verdad; el árbol y los formatos derivados son un índice.
- El estado de la reanudación es un diario NDJSON ("state.ndjson"), una línea
  por conversación acabada; la reanudación comprueba el SHA-256 del fichero
  crudo antes de reutilizarlo (no se fía de la fecha).
- Hilos de "std" con "thread::scope" y un tope de 16; nada de tokio.
- El transporte es "curl" del dispositivo (con "su" si existe; directo si no),
  y el cuerpo va a un fichero con "--output".
- El manifiesto se escribe con rename atómico y lleva su propio SHA-256 en
  "manifest.sha256".
- Sin dependencias nuevas: "sha2", "rusqlite" no hacen falta, "zip" no hace
  falta todavía.

## 6. WHAT YOU HAVE TO FINISH (in this order)

1. **Compilar y arreglar**: "cargo build --lib", "cargo build --bins",
   "cargo test --test chatgpt_forense_smoke", "cargo clippy --release
   --all-targets -- -D warnings", "cargo fmt --check".
2. **Los gates del repositorio** (bloqueantes, ver "crates/calidad/src/steps.rs:65"):
   "md-gates sintaxis", "tipos", "unsafe", "nativo", "python", "modulos
   rust-core/src", "higiene rust-core/src", "knobs", "self-test", "arnes",
   "ui-textos", "propietario", "lang --catalogo", "estado state", "estado
   reference", "yaml", y "md-calidad all".
3. **El documento que falta**: "docs/CHATGPT_FORENSE.md" (en español, la fuente
   de verdad operativa: de dónde sale cada dato, esquema real medido, nivel de
   acceso, qué falta).  El modelo es "docs/SYNC_CHATS_POR_SERVICIO.md".
4. **Actualizar el encargo mergeado** ("EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md",
   §7): su esquema de ficheros dice "state.sqlite" y la implementación usa
   "state.ndjson".  Corrige el §7 para que el documento y el código digan lo
   mismo.
5. **La superficie del daemon** (opcional, decide y dilo): un
   "tool_definitions"/"dispatch" para que el archivador se pueda pedir desde
   el MCP, como hacen "sync.rs" y "sync/conversation_hub.rs".  No toques el
   modelo unificado de conversaciones.
6. **Probar en el móvil**: con una sesión cosechada real, "archive" de verdad
   (el daemon corre como root y su "curl" pasa Cloudflare).  Anota el
   resultado: 200, 403 del borde, o sin sesión.

## 7. WHAT IS STILL UNVERIFIED (DO NOT present it as good)

- **La URL de los adjuntos.**  "urls_de_adjunto" prueba dos candidatos
  ("/backend-api/files/{id}/download" y "files.oaiusercontent.com/{id}"): NO
  se midieron contra una sesión real.  El manifiesto dice de dónde salió cada
  byte; si ninguno responde, es un error, nunca un fichero vacío.
- **La autenticación.**  Sólo está verificada la sesión cosechada
  ("sync_web::harvest_sessions_for").  No hay OAuth de OpenAI, y no se debe
  inventar: un token de Google NO es una credencial de ChatGPT.
- **El Cloudflare.**  Un 403 puede ser el borde, no la sesión caducada:
  distínguelo en el informe.
- **Los endpoints** "/backend-api/*" son internos de la web de ChatGPT, sin
  contrato público.

## 8. THE REPO RULES (short reminder, the detail is in §2 of the order)

- Código y comentarios en INGLÉS; la documentación puede ir en español.
- Los textos que la UI renderiza, en inglés (gate "ui-textos").
- CERO dependencias nuevas, CERO Python nuevo, CERO shell nuevo, CERO "unsafe".
- Cada módulo nuevo = fichero + "pub mod" en "lib.rs" en el MISMO commit.
- Todo artefacto lleva su procedencia: "MEASURED" con su fecha y su cifra, o
  "NO VERIFICADO" con el motivo.
- Git: nunca "git add -A"; sólo tus rutas; nunca "push --force"; no reescribas
  "main".
- Los secretos no se imprimen ni se versionan.

## 9. THE REPORT THAT THE BOSS WAITS FOR

- Qué has arreglado y con qué fichero y línea.
- Los gates que has pasado (con su salida) y los que no (con el motivo).
- Las cifras medidas: conversaciones, bytes, nodos, ramas, adjuntos, tiempo.
- Lo que sigue sin verificar, sin adornos.
- El commit y la rama.
