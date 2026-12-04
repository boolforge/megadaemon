# varun29ankuS/shodhRAG

- URL: https://github.com/varun29ankuS/shodhRAG
- License: Apache-2.0 | Language: Rust (Tauri) + TypeScript | Stars: 8 | Last push: 2026-11-30
- Size: 1840 files (árbol HEAD; 972 en app/, 546 en crates/, 192 en mobile/, 52 en docs/)

## Que es
Aplicación de escritorio para investigadores y equipos: apunta a tus carpetas de documentos, los parsea, les hace OCR, los indexa y los incrusta **en tu propio ordenador**, y responde preguntas con el modelo que elijas (local con Ollama o LM Studio, o en la nube con tu clave o tu suscripcion).
La promesa central es la **trazabilidad**: cada respuesta cita la pagina exacta, y se puede hacer clic en la cita para abrir el PDF en esa pagina con el pasaje resaltado.
Además construye un grafo de como se citan los papers entre si y compara resultados numericos entre trabajos, citando cada valor.
Va dirigido a quién investiga con documentos privados y no quiere subirlos a un servicio.

## Stack
- **Rust** con nucleo usable como biblioteca (546 ficheros en crates/), aplicación **Tauri** en app/ (972) y **móvil** en mobile/ (192).
- **Tailwind** con tokens de diseño mapeados a las variables CSS, y un viewer de PDF con **pdf.js servido desde el propio paquete instalado**, para que el visor funcione sin conexión y coincida siempre con la versión instalada.
- Modelos de busqueda y OCR descargados una vez (unos 650 MB) **verificando el SHA-256 de cada fichero**.
- Proveedores: OpenRouter, Anthropic, OpenAI, Google Gemini y xAI con clave propia, o suscripcion de Claude, ChatGPT, Copilot o Gemini.
- Actualizaciones firmadas: se comprueba una vez al dia, se instala solo si el usuario lo decide, y **una actualizacion cuya firma no verifica se rechaza**.
- Empaquetados de Rust y Node 22; CI con evaluación de recuperacion.

## Arquitectura
- **Citas comprobadas sin modelo de lenguaje**: "Each cited statement is checked on your computer against its passage, with no language model judging; unsupported statements are flagged inline." Es decir, la verificación de la cita es un comprobación mecanica contra el pasaje de origen, no un juicio de otro modelo. *Por que es buena:* es la idea que hace trustworthy el RAG; delegar la comprobación en un LLM reintroduce exactamente el problema que se queria evitar.
- **Carpetas que se mantienen al dia**: PDF, Word, PowerPoint, hojas de calculo, Markdown, LaTeX, HTML, ebooks, correos y código, con OCR para paginas escaneadas e imágenes.
- **Espacios de trabajo, memoria y tareas**: cada espacio tiene sus fuentes y sus instrucciones; la aplicación recuerda lo que se le pide y guarda tareas y calendario.
- **Privacidad con descripción operativa**: los documentos (texto, OCR y embeddings) no salen del ordenador y **la indexacion no hace ninguna llamada de red**; las preguntas y los pasajes recuperados si van al proveedor elegido; y el README admite una observacion incomodia: "With a cloud provider, the agent runtime has also been observed fetching public model metadata from its catalog". Modo de solo local (Settings, Privacy) que apaga herramientas web, modelos en la nube y la comprobación de actualizaciones.
- **Tokens de diseño con fuente única entre escritorio y móvil** (mobile/tokens.ts): los colores de estado del móvil se leen de la hoja de estilos del escritorio (--c-*) en tiempo de build y se inyectan como __SHODH_TOKENS__, "never copied"; el tema se escribe en data-theme antes de pintar.
- **Escala tipografica mantenida igual en dos sitios** por un test: app/src/lib/typeScale.ts y app/tests/typeScale.test.ts "keeps the two equal"; y una regla explícita de no bajar de 12 px, usando color y peso para lo secundario.
- **Arnes de rendimiento con fixtures deterministas** (app/perf/): una conversacion sintetica larga (markdown, código, citas, graficos y tablas) con la forma que devuelve load_conversations, "Deterministic, so runs before and after a change compare like with like"; y longChat.ts ejecuta la app real contra un backend simulado con una conversacion de más de 300 mensajes y deja que un driver por CDP (perf/measure.mjs) emita una respuesta sintetica.
- **Reglas de contribucion que son gates**: solo código de producción (nada de TODO, mocks, stubs ni placeholders), arreglar la causa raiz y **nunca debilitar una comprobación para que CI pase**, PRs enfocados y explicación del por que en el mensaje.
- **Umbral de cobertura como puerta**: vitest con thresholds lines 82 y el comentario "Just under today's numbers (about 84% of lines), so a drop fails test:coverage".

## Las tres mejores ideas
1. **Verificar las citas sin modelo de lenguaje: comprobación mecanica contra el pasaje de origen, y lo que no se sostiene se marca en línea.** *Por que es buena:* en un sistema RAG, el fallo grave no es una respuesta incorrecta sino una respuesta correcta con una cita falsa; comprobar la cita de forma mecanica (el pasaje soporta la afirmacion) es barato, local y determinista, mientras que preguntarle a un modelo reintroduce el problema. *Donde esta:* la etapa de verificación del pipeline de respuesta (en el nucleo Rust de crates/) y el marcado inline de lo no soportado.
2. **La comparación de resultados numericos entre papers, citando cada valor.** La idea (un grafo de citas y una tabla de cifras comparadas con su procedencia) convierte la app en una herramienta de síntesis scientifica y no solo de busqueda. *Por que es buena:* es el salto de "contestar preguntas" a "comparar evidencia", y es exactamente el tipo de razonamiento que un agente no hace bien solo. *Donde esta:* el módulo de grafo de citas y el de comparación numérica en el nucleo.
3. **Tokens de diseño con fuente única, verificados por build y por test, entre escritorio y móvil.** El móvil lee las variables CSS del escritorio en tiempo de build en vez de copiar los colores; la escala tipografica esta duplicada en dos sitios y un test obliga a que sigan siendo iguales. *Por que es buena:* elimina la deriva entre plataformas, que en una UI con móvil es el problema de mantenimiento cronic. *Donde esta:* mobile/tokens.ts y mobile/vite.config.ts (la inyeccion de __SHODH_TOKENS__), app/tailwind.config.ts y app/tests/typeScale.test.ts.

Extra: el **arnes de rendimiento con fixtures sinteticos deterministas** que ejecutan la app real contra un backend simulado: es la forma de medir una UI larga sin depender de un modelo real ni de la red, y hace comparables las corridas antes y después de un cambio.

## Qué podría tomar MegaDaemon
- **rust-core/src/gates.rs + rust-core/src/agent_digest.rs**: la idea de **verificar las afirmaciones del agente contra la evidencia local, sin un segundo modelo que juzgue**, es la más valiosa del lote para MegaDaemon, que ya tiene gates propios. Concreto: en gates.rs, un gate que comprueba que cada afirmacion del informe (o de un hallazgo del board) tiene un artefacto de respaldo local verificable, y marca en línea lo que no lo tiene. Ganancia: los informes de MegaDaemon dejan de ser afirmaciones y pasan a ser trazables, sin gastar una llamada de modelo extra.
- **rust-core/src/board.rs + rust-core/src/board_schema.rs**: la idea de la **comparación de resultados numericos entre fuentes, con la cita de cada valor**, es aplicable al board: una fila por metrica con su valor, su fuente y su fecha.
- **rust-core/src/self_update.rs**: la idea de **actualizaciones firmadas, comprobadas una vez al dia, instaladas solo con consentimiento y rechazadas si la firma no verifica** es directamente aplicable al auto-actualizador de MegaDaemon. Concreto: en self_update.rs, verificar la firma antes de descargar y volver a verificarla tras descargar.
- **rust-core/src/webui.rs**: la idea de los **tokens de diseño con fuente única entre la UI web y el panel móvil de MegaDaemon**, verificados por test, evita la deriva entre las dos interfaces.
- **rust-core/src/agent_mejora.rs**: la idea del **arnes de rendimiento determinista con fixtures sinteticos** es aplicable al motor de auto-mejora: medir el tiempo y el coste del motor con entradas reproducibles, sin llamar al modelo real.

**Puerto directo:**

- `crates/shodh-rag/src/harness/grounding/verify.rs` (`EntailmentScorer`) -> `rust-core/src/gates.rs`.
- `app/src-tauri/src/agent_tools/graph.rs` (`PaperGraphTool`) -> `rust-core/src/board.rs`.
- `mobile/tokens.ts` (`tokensCss`) -> `rust-core/src/webui.rs`.

**Puerto materializado (2026-12-04):** la idea 1 (verificacion mecanica de citas sin modelo) ya esta MATERIALIZADA en `rust-core/src/verifica_citas.rs`: modulo propio nuevo con test, cableado en `rust-core/src/lib.rs` (commit e7a6e81).
- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/verifica_citas.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: varun29ankuS/shodhRAG, `crates/shodh-rag/src/harness/grounding/verify.rs` (`EntailmentScorer`).
## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **Instaladores sin firmar**: el README reconoce que SmartScreen y Gatekeeper avisan; además la app esta en estado de previsualizacion con nuevas funciones en desarrollo.
- **Dependencia de OCR y busqueda pesados**: unos 650 MB de modelos y un stack de indexacion y embeddings; el coste en disco y en memoria es alto.
- **Verificar citas de forma mecanica tiene límites**: comprobar que el pasaje existe y es parecido no garantiza que sostenga la afirmacion; el sistema debe marcar el grado de confianza y no venderlo como prueba.
- **La observacion sobre el runtime en la nube** (que el agente también descarga metadatos públicos del catálogo del proveedor) es una advertencia valida para cualquier producto: la privacidad declarada debe auditarse contra el comportamiento real, no solo con la configuración.
