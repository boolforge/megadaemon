# gptme/gptme

- URL: https://github.com/gptme/gptme
- License: MIT | Language: Python | Stars: 4503 | Last push: 2026-12-03
- Size: 2240 files

Agente personal que corre en cualquier terminal (portatil, ssh, tmux, CI), multi-proveedor, local-first, con herramientas de shell, Python, web y vision. Uno de los CLIs de agente mas antiguos (primavera de 2023) y todavia muy activo.

## Que es

gptme es un agente que se usa como un colega en la terminal: le pides cosas en lenguaje natural y ejecuta shell, escribe ficheros, consulta la web. Su tesis es que un agente debe ser agnostico de proveedor (Anthropic, OpenAI, Google, OpenRouter, Ollama o tu suscripcion de ChatGPT) y local-first (tus datos, tus modelos, tu terminal). No es solo un coding agent: se presenta como asistente general de trabajo del conocimiento.

## Stack

- Python (paquete gptme, instalado con pip o pipx); version calculada desde git cuando no esta congelado, con el flag _is_frozen() para el binario empaquetado.
- Dependencias de primer nivel: httpx y requests para los proveedores, tiktoken para tokens, prompt-toolkit para la linea de comandos, rich para la salida.
- Interfaces: CLI (gptme/cli/), TUI con Textual (gptme-tui), Web UI en webui/ (373 ficheros React) y app de escritorio con Tauri (tauri/src-tauri/, que usa gptme como sidecar congelado).
- gptme/tools/ (82 ficheros) para las herramientas, gptme/llm/ (30) para los proveedores, gptme/hooks/ (59) para hooks, gptme/eval/ (118) para la evaluacion.
- Adaptador ACP propio en packages/gptme-acp/ y gptme/acp/.
- gptme/lessons/skills/ contiene skills con requisitos por lenguaje.

## Arquitectura

El nucleo es gptme/chat.py, con chat() como entrada y _run_chat_loop() y _run_chat_loop_inner() como motor del bucle. Ese bucle es concurrente: _drain_external_prompt_queue() mete los prompts que el usuario dejo en cola mientras el agente trabajaba, _park_remaining_prompts() los aparca, el proceso de conversacion mantiene el hilo, _log_token_usage() acumula tokens, e IdleNotificationWake y _start_auto_naming_thread() dan nombre automatico a las conversaciones y avisan al quedar inactivo.

La capa de mensajes es gptme/message.py (Message, RoleType) con gptme/logmanager.py (LogManager) como cuaderno de la sesion, y gptme/prompts.py (get_prompt) para componer el prompt del sistema. Las herramientas viven en gptme/tools/, los proveedores en gptme/llm/. El servidor web en gptme/server/ y la UI en webui/ comparten el mismo LogManager.

Dos piezas transversales importantes: gptme/attestation.py y gptme/anti_slop.py.

## Las tres mejores ideas

1. **Atestacion criptografica de lo que el agente escribe.** La idea: cuando el agente crea o modifica un fichero, se genera una atestacion con el hash del contenido, el commit del workspace, el identificador del agente, el id de sesion y la identidad del modelo, con un id derivado en base62. Por que es buena: convierte el dicho del agente en prueba de que se escribio y en que contexto, que es justo lo que necesita un motor de auto-mejora para auditar sus propias transformaciones. Donde esta: gptme/attestation.py (create_file_attestation, create_text_attestation, get_workspace_commit, get_agent_id, get_session_id, get_model_identity, _canonical_json, _base62_encode).

2. **Gate de calidad anti-slop medible.** La idea: en vez de que la respuesta no sea mala, se define un detector de smells (rafagas de frases repetidas, overuse de la raya, etc.) con tolerancias, y una funcion evaluate_gate() que devuelve un veredicto y un informe con los top contadores. Por que es buena: convierte la calidad de la prosa del modelo en una senal booleana y auditable, que se puede romper en un gate de CI. Donde esta: gptme/anti_slop.py (detect_smells, evaluate_gate, _count_staccato_runs, _format_report).

3. **Cola de prompts externa al turno en curso.** La idea: mientras el agente trabaja, el usuario puede encolar mas instrucciones; el bucle las drena en el momento seguro, entre turnos, en vez de interrumpir. Por que es buena: es la diferencia entre un chat y un planificador de trabajo; ademas se acompana de reanudacion de sesion (_apply_resume_msgs) y de hilo de auto-naming. Donde esta: gptme/chat.py (_drain_external_prompt_queue, _park_remaining_prompts, IdleNotificationWake) y gptme/logmanager.py.

## Qué podría tomar MegaDaemon

La **atestacion** es la idea mas transferible al motor de auto-mejora: rust-core/src/agent_mejora.rs y rust-core/src/meta_agent.rs podrian firmar cada parche o cada fragmento que el daemon aplica a si mismo con hash SHA-256, commit, modelo y sesion, guardando el registro en rust-core/src/recordings.rs o en state_dir.rs. Eso convierte la auto-mejora en algo auditable y reversible, que es justo lo que exige el gate de propiedad intelectual del proyecto. En rust-core/src/gates.rs habria una comprobacion: ninguna escritura de auto-mejora pasa sin atestacion.

El **gate anti-slop** sugiere un gate nuevo en rust-core/src/gates.rs para las salidas de los agentes: un contador de muletillas y repeticiones es barato en Rust y encaja con rust-core/src/agent_digest.rs, que ya resume la actividad del agente. Aplicable tambien a los textos que el daemon muestra en la Web UI (webui.rs, i18n.rs).

La **cola de prompts** es exactamente rust-core/src/cola_mensajes.rs mas task_scheduler.rs: MegaDaemon ya tiene cola de mensajes; el matiz que aporta gptme es drenar en el punto seguro del turno, no en cola libre.

- **Puerto directo:** `gptme/attestation.py` (`create_file_attestation`) -> `rust-core/src/signing_vault.rs`.
- **Puerto directo:** `gptme/anti_slop.py` (`detect_smells`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `gptme/chat.py` (`_drain_external_prompt_queue`) -> `rust-core/src/cola_mensajes.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Riesgo de dependencia conceptual**: la atestacion de gptme asume un unico workspace git con commit; MegaDaemon opera sobre un movil Android con trees sueltos y sin git en el movil (rust-core/src/movil/). Habria que redefinir el commit como un hash de estado propio: es una adaptacion, no un calco.
- **Anti-slop es un detector heuristico de ingles**: aplicarlo a salidas en espanol exigiria reescribir los detectores (_count_staccato_runs mide repeticiones de puntuacion) y su umbral em_dash_tolerance es discutible. Riesgo de falsos positivos que bloqueen al gate.
- **Volumen**: 2240 ficheros con tests/ de 745 y webui/ de 447; la ratio de codigo real es mucho menor. No sirve como modelo de tamano, solo de ideas.
