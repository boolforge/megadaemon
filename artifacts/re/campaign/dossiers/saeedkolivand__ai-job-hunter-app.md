# saeedkolivand/ai-job-hunter-app

- URL: https://github.com/saeedkolivand/ai-job-hunter-app
- License: Apache-2.0 | Language: Rust (+ TypeScript monorepo) | Stars: 66 | Last push: 2026-12-03
- Size: 4887 files (1969 `.rs`, 1342 `.ts`, 934 `.tsx`, 228 `.md`), 42 MB

## Que es
Asistente de escritorio "local-first" para buscar empleo: raspa portales de empleo, compara las ofertas con tu currículum, puntúa la compatibilidad con ATS, detecta huecos de competencias y genera currículums y cartas de presentación (DOCX/PDF/TXT) con streaming. Funciona sin cuenta: con Ollama en local, con tu propia clave de API o **enrutando la tarea a un CLI de agente** (Claude Code, Codex, Gemini CLI). Incluye extensión de navegador para guardar ofertas con un clic y un "autopiloto" de búsquedas programadas. El público es quien busca empleo y quiere que sus datos no salgan del ordenador.

## Stack
Monorepo TypeScript (`apps/extension`, `apps/landing`, `packages/shared`, `packages/prompts`) con el núcleo Rust (Tauri). `rmcp`/CLI de agente para el enrutado, prompts como código (`packages/prompts/src/generate/`), y un repository con una **constitución de IA propia**: `.claude/agents/` (27 agentes), `.claude/commands/` (25 comandos), `.claude/hooks/` (9), `.claude/skills/` (más de 20), `.claude/review-rules/`, `.claude/review-checklists/`, `.claude/dormant/`. Extensiones para Chrome, Firefox, Microsoft Store y Snap.

## Arquitectura
- `packages/shared/` — contratos compartidos: `types/index.ts` (`JobRecord`, `JobEvent`, `MatchScore`, `ConstraintCheck`, `isKnockOut`, `JobTrustAssessment`, `RuntimeHealth`, `BootMetrics`) e `ipc/contracts/ai.ts` (`AiProviderRouting`, `AiStageOverride`, `AiSpendProviderTotals`, `AiSpendModelThinking`, `AiSpendWindow`, `AiSpendSummary`).
- `packages/prompts/` — los prompts como código con sus reglas: `generate/natural-voice/natural-voice.ts`, `generate/cover-letter/cover-letter.ts`, `generate/emphasis/emphasis.ts`, `generate/help-chat/help-chat.ts`.
- `apps/extension/` — la extensión: `lib/field-signal.ts`, `lib/answer-state.ts`, `lib/messages.ts`, `sidepanel/sidepanel.ts`.
- `packages/shared/src/ipc/extension-protocol-constants.ts` — el protocolo de la extensión con apretón de manos.
- `.claude/` — la constitución del proyecto (skills, agentes, comandos, reglas de revisión).

## Las tres mejores ideas
1. **El prompt lleva dentro la lista de "tells" del modelo, por idioma.** `natural-voice.ts` define `LEXICAL_CHECKED_EN`, `PROSE_CHECKED_EN`, `ANTI_AI_TELL_LEXICAL_EN`, `ANTI_AI_TELL_PROSE_EN`, `AI_TELL_WORDS_EN` (y las variantes en alemán e italiano) más `TEMPLATE_OPENERS_EN`: o sea, las palabras, giros y aperturas que delatan a un texto generado. La idea: **la calidad de la prosa se puede medir con listas explícitas**, no con "que suene bien". Dónde vive: `packages/prompts/src/generate/natural-voice/natural-voice.ts`.
2. **Fundamentación factual como regla de prompt, con las piezas presentes y ausentes.** `emphasis.ts` construye un bloque de grounding (`buildGroundingBlock`) que enumera lo que el currículum **sí** menciona (`present`) y lo que **no** (`absent`), con `FACTUAL_GROUNDING_RULES`. La idea: el modelo recibe la lista de lo que no puede afirmar, no sólo la lista de lo que puede. Dónde vive: `packages/prompts/src/generate/emphasis/emphasis.ts`.
3. **El handshake de la extensión tiene dominio, roles y vector de prueba.** `extension-protocol-constants.ts` (`EXTENSION_PROTOCOL_VERSION`, `HANDSHAKE_DOMAIN`, `HandshakeRole`, `handshakeMessage`, `HANDSHAKE_TEST_VECTOR`, `ExtensionChallengePayload`, `ExtensionAuthPayload`, `ExtensionAppliedCheckRequest`) define un apretón de manos con desafío y un **vector de prueba** para verificar la implementación. La idea: un protocolo sin vector de prueba no se puede auditar. Dónde vive: `packages/shared/src/ipc/extension-protocol-constants.ts`.

## Qué podría tomar MegaDaemon
- **Un gate de "tells" de IA para la salida del agente.** MegaDaemon ya tiene `crates/gates/src/lang.rs` (`tiene_cjk`, `tiene_mojibake`, `es_palabra`) y `ui_textos.rs`, y un gate que vigila que la salida esté en el idioma correcto. Las listas de `natural-voice.ts` encajan exactamente ahí: **el estilo robótico es un defecto medible**, igual que el idioma. Concreto: `crates/gates/src/lang.rs` + `crates/gates/src/higiene.rs`.
- **Fundamentación en el motor de auto-mejora.** `rust-core/src/agent_mejora.rs` (`analizar()`, `aprender()`) escribe conclusiones a disco; con un bloque de grounding (lo que la evidencia dice y lo que no) se evitaría que el motor aprenda conclusiones inventadas. Concreto: `rust-core/src/agent_mejora.rs`.
- **Gasto por proveedor, modelo y ventana.** `AiSpendProviderTotals`, `AiSpendModelThinking` y `AiSpendWindow` son un modelo de gasto con tres ejes. MegaDaemon tiene `rust-core/src/gasto_datos.rs`, `price_table.rs` y `delegate.rs` (`AccountStats`, `price_provenance`): el eje "ventana de razonamiento" (cuánto se gastó pensando y cuánto respondiendo) es nuevo y útil. Concreto: `rust-core/src/gasto_datos.rs`.
- **Una constitución versionada para los propios agentes.** `.claude/skills/` (20+), `.claude/agents/` (27), `.claude/commands/` (25), `.claude/review-rules/` y `.claude/review-checklists/` son las reglas del proyecto, versionadas y separadas del código. MegaDaemon tiene `rust-core/src/skills.rs` y `crates/gates/`: el equivalente es un conjunto de skills *del propio daemon* que la Web UI puede listar y el gate puede comprobar. Concreto: `rust-core/src/skills.rs` + `crates/gates/src/arnes.rs`.
- **Detectar ambigüedad antes de preguntar.** `field-signal.ts` (`AMBIGUOUS_WORDS`, `AMBIGUOUS_PREFIXED`, `isAmbiguousSignal`, `isHidden`) evita preguntar al usuario lo que ya está en los datos. Concreto: `rust-core/src/diagnostico.rs` / `rust-core/src/doctor.rs`.


**Puerto directo:** `apps/desktop/src-tauri/src/validate/content/language.rs` (`is_language_mismatch`, `function_words_for`, `needs_distinctive_evidence`) -> `crates/gates/src/lang.rs` (detectar que un texto está en otro idioma con evidencia de palabras funcionales).

**Puerto directo:** `apps/desktop/src-tauri/src/prompt_fence.rs` (`compile_fence_tag_pattern`, `neutralize_known_fence_tags`, `strip_fence_wrapper`) -> `rust-core/src/redact_forma.rs` (neutralizar los marcadores de valla antes de que la entrada llegue al modelo).

**Puerto directo:** `packages/prompts/src/generate/emphasis/emphasis.ts` (`buildGroundingBlock`, `FACTUAL_GROUNDING_RULES`) -> `rust-core/src/agent_mejora.rs` (bloque de fundamentación: lo que la evidencia dice y lo que no).

**Puerto directo:** `apps/desktop/src-tauri/tests/egress.rs` (`Egress`, `UnextractableEgress`, `extract_from_rust_sources`) -> `crates/gates/src/arnes.rs` (gate que corta la salida que no se puede extraer de forma segura).

**Puerto directo:** `packages/shared/src/ipc/extension-protocol-constants.ts` (`handshakeMessage`, `HANDSHAKE_DOMAIN`, `HANDSHAKE_TEST_VECTOR`) -> `rust-core/src/service_identity.rs` (apretón de manos con vector de prueba).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes.
- **Monorepo enorme (4.887 ficheros, 42 MB) con muchísima superficie de producto** (extensiones, Tauri, scraping, ATS, prompts en tres idiomas). Extraer ideas es fácil; copiar la estructura, no: MegaDaemon no necesita un `apps/landing`.
- **Riesgo de privacidad y de scraping**: raspar portales de empleo roza los ToS de muchos sitios, y la app maneja datos personales delicados. En MegaDaemon esto no aplica, pero sí la idea de "local-first" y de "trae tu propio modelo".
- **Dependencia de CLIs de terceros**: enrutar a Claude Code/Codex/Gemini CLI significa que el comportamiento depende de arneses ajenos; el mismo riesgo que ya tiene MegaDaemon con `agent_adapters.rs`.
- **Constante deriva**: 27 agentes y 25 comandos en `.claude/` que hay que mantener; el repo demuestra el coste de esa forma de gobierno.
