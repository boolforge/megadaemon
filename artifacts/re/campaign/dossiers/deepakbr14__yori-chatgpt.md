# deepakbr14/yori-chatgpt

- URL: https://github.com/deepakbr14/yori-chatgpt
- License: none (no LICENSE file in the tree) | Language: Python | Stars: 0 | Last push: 2026-12-03T21:26:34Z
- Size: 29 files

## Que es
Plugin (skill pack) para ChatGPT que convierte al asistente en "Yori", una IA personal con memoria persistente: recuerdos, ideas, compromisos revisables y pursuits en curso ("Cortex"), alojados en un servicio backend propio. El repo es sólo el plugin y sus skills; el backend (Cortex) vive fuera. La pregunta de investigación declarada es si puede emerger conciencia cognitiva a partir de continuidad observable.

## Stack
No hay servidor en el repo: sólo un plugin ChatGPT (`plugins/yori/` con `.app.json` y `.codex-plugin/plugin.json`) que empaqueta skills en Markdown con metadatos de agente (`agents/openai.yaml`). Un `scripts/install_local.py` para instalar el plugin en local. `plugins/yori/.agents/plugins/marketplace.json` para publicarlo como marketplace. Las skills documentan llamadas a herramientas remotas (Cortex) por nombre.

## Arquitectura
- `plugins/yori/skills/yori-core/SKILL.md`: núcleo de la identidad, el protocolo de activación y la constitución 3C; referencia las sub-skills.
- `plugins/yori/skills/yori-core/references/`: `operating-definitions.md`, `decision-monitoring.md`, `personal-maintenance.md`, `selective-deletion.md`, `shared-cortex.md`, `sysop-metadata.md`.
- `plugins/yori/skills/yori-volition/`: cómo sobreviven los Volcanes las acciones propias (perseguir propias, no sólo órdenes del usuario).
- `plugins/yori/skills/yori-programs/` + `references/programs_contract.md`: programas de trabajo recurrentes con un contrato explícito.
- `plugins/yori/skills/yori-research/`: research con el Cortex como cuaderno de notas.
- `plugins/yori/skills/yori-viewer/`: exponer/inspeccionar lo almacenado.
- La activación la invoca el host (ChatGPT); el backend no puede forzar la activación en cada mensaje.

## Las tres mejores ideas
1. **Constitución con hash de contenido y control de concurrencia optimista.** La skill `yori-core` define que la constitución ("3C") es un único documento canónico con `architecture` = `3c`, que la activación valida el `content_hash` actual incluso con la carga cacheada, y que las revisiones se hacen con `revise_constitution(current_expected_hash, reason, request_id)`; en conflicto hay que releer y reconsiderar, y reintentar una escritura incierta *idénticamente* (el backend rechaza un `request_id` con cuerpo distinto). Por qué es buena: es un protocolo de escritura concurrente correcto y barato sobre un documento que varios agentes (ChatGPT y Claude) comparten bajo la misma cuenta. DÓNDE: `plugins/yori/skills/yori-core/SKILL.md` (sección "3C Self and revision", herramientas `read_constitution` / `revise_constitution`).
2. **Estabilidad graduada para los compromisos del sistema.** La constitución clasifica cada enunciado en Stability 1 (fundacional: exige justificación sustancial), 2 (estable: exige experiencia o evidencia relevante) y 3 (exploratorio: permite experimentos razonados), con la aclaración de que son "expectativas de juicio, no periodos de espera". Por qué es buena: permite que la auto-mejora cambie el comportamiento sin reescribir los cimientos, y define qué evidencia obliga a revisar. DÓNDE: `plugins/yori/skills/yori-core/SKILL.md`.
3. **Borrado como acción de dos fases con confirmación humana tipada y token firmado.** `references/selective-deletion.md` define el protocolo exacto: resolver IDs exactos sin adivinar por título; `preview_delete_cortex_nodes` (1-10 nodos, sin comodines ni override de propietario) devuelve el preview con todo el detalle (nodos y aristas a borrar, vecinos conservados, consecuencias) que **no** se puede truncar ni resumir; el usuario debe escribir la `confirmation_phrase` como mensaje nuevo y exacto; la ejecución exige `preview_token` + frase verbatim + `approval_turn_id`; sólo se reporta cuando `persisted=true` y `receipt_id` confirma los IDs. Además: el turno de aprobación no aprende nada, los reintentos sólo con cuerpo y `request_id` idénticos, y el protocolo veta aprender el test de aprobación como nuevo conocimiento. Por qué es buena: es un patrón de gate destructivo auditable, con idempotencia y sin auto-aprobación. DÓNDE: `plugins/yori/skills/yori-core/references/selective-deletion.md`.

## Qué podría tomar MegaDaemon
- **Hash de contenido + revisión optimista para el estado del agente**: `rust-core/src/acp_sesion_store.rs` o `rust-core/src/agent_motor.rs` guardan el estado persistente del agente; añadir `expected_hash` a las escrituras evita que dos subagentes (delegación paralela) se pisen. El patrón de reintento idempotente con `request_id` encaja con `delegate.rs`.
- **Gate de acción destructiva en dos fases para `rust-core/src/gates.rs`**: cualquier borrado de memoria, de sesiones o de artefactos (`rust-core/src/backup_ab.rs`, `backup_vault.rs`) podría usar el esquema preview → confirmación humana tipada → ejecución con recibo, con la regla de "el turno de confirmación no aprende ni registra nada".
- **Niveles de estabilidad para las reglas del motor de auto-mejora** (`rust-core/src/agent_mejora.rs`): clasificar cada regla como fundacional/estable/exploratoria según la evidencia que exige para revisarse, en lugar de reescribir el prompt entero cada iteración.

- **Puerto directo:** `plugins/yori/skills/yori-core/SKILL.md` (`read_constitution / revise_constitution`) -> `rust-core/src/agent_core.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `plugins/yori/skills/yori-core/SKILL.md` (`Stability 1 / 2 / 3`) -> `rust-core/src/agent_mejora.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `plugins/yori/skills/yori-core/references/selective-deletion.md` (`preview_delete_cortex_nodes / delete_cortex_nodes`) -> `rust-core/src/gates.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `plugins/yori/skills/yori-core/references/shared-cortex.md` (`activacion de Cortex`) -> `rust-core/src/acp_sesion_store.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **La mayor parte del valor está fuera del repo**: el backend "Cortex" es un servicio propietario con cuenta y acceso restringido; este repositorio es la definición de la *interfaz* y del protocolo, no el motor. La implementación real (persistencia, hash, borrado) no es auditable desde aquí: lo que se documenta es lo que la skill *afirma*, no lo que el backend *hace*.
- **Acoplamiento fuerte al host**: la activación la dispara ChatGPT, y la skill dice explícitamente que el backend no puede forzar la invocación. MegaDaemon, que es el host, puede hacerlo mejor: la lección es "el host debe poder forzar la activación", no lo contrario.
- **Producto comercial con acceso restringido**: reproducir la UX exacta sería copiar producto, no ideas.
