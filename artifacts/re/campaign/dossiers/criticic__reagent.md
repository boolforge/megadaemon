# criticic/reagent

- URL: https://github.com/criticic/reagent
- License: unknown (sin fichero LICENSE en el arbol) | Language: Python | Stars: 14 | Last push: 2026-02-20
- Size: 86 files

## Que es

Un agente autonomo de IA para analisis de binarios e investigacion de vulnerabilidades. Combina el razonamiento del LLM con sub-agentes especializados que manejan herramientas estandar de ingenieria inversa en tiempo real: das un binario y un objetivo, y el sistema hace triaje, descompila, depura y entrega hallazgos **verificados**. El diferenciador declarado es la "Autonomous Verification": si el agente estatico hipotetiza que una funcion es una rutina de descifrado, el agente dinamico pone breakpoints, vacia registros y confirma o rechaza la hipotesis con evidencia de runtime.

## Stack

- **Python** (53 .py) con pyproject.toml, uv, litellm para el acceso a proveedores (Anthropic, OpenAI, Gemini con prefijo provider/model).
- **Herramientas RE**: LIEF (metadatos), rizin (desensamblado y descompilado), GDB y LLDB (depuracion).
- **Interfaz**: CLI (reagent analyze) y TUI (reagent tui) propia (src/reagent/tui/app.py, bridge.py).
- **Contexto**: gestion propia con ventana de contexto configurable (REAGENT_CONTEXT_WINDOW) y compactacion con un modelo rapido (REAGENT_FAST_MODEL).
- **Prompts de agente como ficheros**: agents/{orchestrator,triage,static,dynamic,coding}.md.
- **Conocimiento de herramientas como skills**: skills/gdb/{commands,workflows}.md, skills/lldb/{commands,workflows}.md, skills/rizin/{commands,patterns}.md.
- **Banco de pruebas propio**: crackme/ con 5 retos C de dificultad creciente (Makefile).

## Arquitectura

- src/reagent/
-   agent/agent.py, agent/loop.py, agent/orchestrator.py, agent/registry.py
-   model/binary.py, model/hypothesis.py     el BinaryModel
-   re/rizin.py, re/debugger.py, re/file_info.py
-   tool/base.py, tool/registry.py, tool/truncation.py
-   tool/builtin/  dmail.py, read_file.py, shell.py, skill.py, think.py, write_file.py
-   context/management.py                    la gestion de contexto
-   session/wire.py                          el protocolo de sesion
-   pty/buffer.py, manager.py, session.py    ejecucion en PTY
-   llm/message.py, provider.py, streaming.py
-   tui/app.py, bridge.py
-   cli.py, config/
- agents/*.md                               los prompts de cada agente
- skills/**/*.md                            el manual de las herramientas RE
- crackme/                                  los retos de prueba

## Las tres mejores ideas

### 1. El BinaryModel: observaciones -> hipotesis -> hallazgos verificados (un grafo, no un chat)

**La idea.** El estado del analisis no es un historial de mensajes: es un **modelo del binario** (model/binary.py) poblado de **hipotesis** (model/hypothesis.py). Cada hipotesis nace de una observacion y tiene un estado; el agente estatico genera hipotesis, el agente dinamico las somete a prueba (breakpoints, volcado de registros) y el resultado (confirmada o rechazada) es lo que pasa a hallazgo. El resultado final es un informe estructurado.

**Por que es buena.** Es la diferencia entre "el modelo dijo que es un XOR" y "el breakpoint en la funcion, con el registro eax volcado, demuestra que es un XOR". Estructura la investigacion de modo que **cada afirmacion tiene un estado de verificacion** y el informe final es la proyeccion de ese estado. Ademas, el estado es reutilizable: si el analisis se interrumpe, no se pierde el trabajo.

**Donde esta.**
- src/reagent/model/binary.py, src/reagent/model/hypothesis.py
- src/reagent/agent/orchestrator.py (reparte el trabajo entre especialistas)
- src/reagent/re/debugger.py y src/reagent/re/rizin.py (los que aportan la evidencia)

### 2. El prompt del agente es un FICHERO de texto versionado, y el manual de la herramienta es una skill

**La idea.** Cada rol de agente es un markdown en agents/ (orchestrator.md, triage.md, static.md, dynamic.md, coding.md). Y el conocimiento de las herramientas de RE no esta en el prompt ni en el codigo: esta en skills/gdb/commands.md, skills/gdb/workflows.md, skills/lldb/*, skills/rizin/commands.md, skills/rizin/patterns.md, que se cargan como skill (tool/builtin/skill.py).

**Por que es buena.** Los prompts se versionan, se revisan y se comparan como codigo; y el manual grows por comandos, no por parrafos del prompt. Es el mismo diseno que ya usan Claude Code y Codex con sus SKILL.md, y que MegaDaemon tiene en skills.rs.

**Donde esta.**
- agents/orchestrator.md, triage.md, static.md, dynamic.md, coding.md
- skills/gdb/commands.md, skills/gdb/workflows.md, skills/lldb/commands.md, skills/lldb/workflows.md, skills/rizin/commands.md, skills/rizin/patterns.md
- src/reagent/tool/builtin/skill.py (la carga de la skill), src/reagent/tool/registry.py

### 3. Un banco de pruebas propio y progresivo para poder medir si el agente mejora

**La idea.** En vez de depender de un benchmark externo, el repo incluye crackme/ con cinco retos C de dificultad creciente (password, XOR, keygen, buffer overflow, multistage) y un Makefile. Cada reto tiene un objetivo concreto ("Find the hardcoded password", "Recover the XOR-encoded flag", "Exploit buffer overflow and call the hidden win() function"), de modo que el resultado del agente se puede medir de forma binaria.

**Por que es buena.** Convierte "el agente es mejor" en una afirmacion verificable. Es exactamente lo que MegaDaemon necesita para su motor de auto-mejora (agent_mejora.rs): sin un banco de pruebas, cualquier "mejora" es una opinion.

**Donde esta.**
- crackme/Makefile y crackme/src/crackme0{1_password,2_xor,3_keygen,4_bof,5_multistage}.c
- La tabla de retos con su objetivo y su comando esta en el README
- src/reagent/re/file_info.py, re/rizin.py (las herramientas que deben resolverlos)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_mejora.rs + rust-core/src/re_ir.rs (o re_deep.rs) + rust-core/src/skills.rs + rust-core/src/meta_agent.rs.**

1. **El modelo de hipotesis con estado de verificacion, aplicado al RE.** MegaDaemon tiene un motor de RE enorme (re_ir.rs, re_deep.rs, re_strings.rs, re_crypto.rs, deobfuscate.rs, dex_decompile.rs, disasm.rs, format_oracle.rs...) pero el resultado vive en logs y en el texto de la respuesta. Adoptar el patron de reagent: **cada conclusion del RE es una hipotesis con estado (abierta, confirmada, rechazada) y su evidencia** (un offset, un hash, una linea de decompilacion). El informe que ve el jefe seria entonces la proyeccion de ese modelo, y no una prosa. Es, ademas, la forma natural de que agent_mejora.rs aprenda: "esta hipotesis se confirmo 8 veces con esta evidencia y esta otra se rechazo 3 veces".
2. **El prompt del agente como fichero y el manual de la herramienta como skill.** MegaDaemon ya tiene skills.rs y documentacion RE extensa. Adoptar la disciplina de reagent: los roles del motor (por ejemplo, "el que planifica", "el que descompila", "el que verifica en runtime") como markdown versionado, y el manual de cada herramienta (rizin, gdb, dex) como skill cargable, no como bloque de prompt gigante.
3. **Un banco de pruebas propio para medir la auto-mejora.** agent_mejora.rs hoy aprende de los fallos que ya ocurrieron. La idea de reagent es mas fuerte: **construir deliberadamente una bateria de casos con resultado binario** (por ejemplo, un APK con una clave embebida, un DEX con una routine ofuscada, un binario con un packer) y usarla como yardstick de la version del motor. Sin eso, "el agente ha mejorado" no es una afirmacion verificable.

**Extra reutilizable:** la gestion de contexto con modelo rapido (REAGENT_FAST_MODEL para compactar, REAGENT_CONTEXT_WINDOW explicito) es un detalle pequeno y muy aplicable a compaction_epoch.rs y a la eleccion de cuenta barata de delegate.rs.

Mecanica del puerto: sin cesion de derechos no se copia el fichero upstream; se **reimplementa** la idea en el modulo destino (200-400 lineas por idea) leyendo el upstream como especificacion y el README como documentacion de la idea.
**Puerto directo:**

- `src/reagent/model/hypothesis.py` (`hypothesis`) -> `rust-core/src/agent_mejora.rs` (reimplementar: no hay permiso de copiar).
- `src/reagent/model/binary.py` (`binary`) -> `rust-core/src/board.rs` (reimplementar: no hay permiso de copiar).
- `skills/gdb/workflows.md` (`workflows`) -> `rust-core/src/skills.rs` (reimplementar: no hay permiso de copiar).
- `agents/static.md` (`static`) -> `rust-core/src/agent_adapters.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **No hay cesion de derechos**: el repo no tiene fichero LICENSE en la raiz, asi que **no hay permiso de copiar**. El puerto practico es **reimplementar** la idea (200-400 lineas por idea) en el modulo destino, tomando el upstream como especificacion.
- **Python, no Rust**: el fuente es Python; el puerto a rust-core/src/ conserva el patron (los mismos roles de modulo y el mismo contrato de datos) escrito en Rust.
- **14 stars, sin topics, push de febrero de 2026**: casi 10 meses sin actividad relative al resto de la tanda (que se mueve a diario). El estado del repo es "funciona la demo" mas que "producto".
- **El dominio (crackmes, exploits) tiene implicaciones**: el repo incluye un reto de "exploit buffer overflow" y un "hidden win() function". Documentar la arquitectura de un agente de analisis de binarios es legitimo (es el dominio de MegaDaemon), pero usar el repo como guia para escribir exploits no lo es. El dosier se limita a la arquitectura.
- **Dependencia de herramientas externas**: LIEF, rizin, GDB y LLDB. En el movil Android, GDB y LLDB no existen: la idea de "verificacion dinamica con breakpoints" tendria que apoyarse en el propio motor de instrumentacion (instrumentacion_agy.rs, frida_hooks.rs), que es una linea de trabajo grande.