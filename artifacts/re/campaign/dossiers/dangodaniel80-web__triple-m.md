# dangodaniel80-web/triple-m

- URL: https://github.com/dangodaniel80-web/triple-m
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 44 files

## Que es

Una skill de agente (para Claude, Codex, Antigravity, Cursor...) que hace una cosa: **buscar en la web, contrastar los hechos y dar UNA recomendacion clara, con la confianza, las fuentes y lo que no sabe**. El lema del repo lo dice: "Stop researching, start deciding." El programa de linea de comandos tiene un backlog de problemas (problems.json), toma snapshots y los restaura, comprueba dependencias contra registros publicos, ejecuta los checks del proyecto, comprueba reglas de patron, revisa un cambio con un modelo y comprueba un cambio contra reglas escritas. Y puede correr un agente autonomo que elige sus propios pasos.

## Stack

- **Rust** (24 .rs) en crates/triple-m-core (el nucleo: actions, agent, backlog, capabilities, capability, checks, deps, explain, mcp, model, orchestrator, registry, review, rules, rules_review, runner, secrets, snapshot) y crates/triple-m-cli (chat, main, setup).
- **problems.json**: el backlog de problemas como DATO.
- **Instaladores**: install/install.cmd, install.ps1, install.sh (copian un binario a ~/.local/bin, sin permisos de administrador).
- **Verificacion**: tools/check_skill.py, tools/smoke.py y tools/test_check_skill.py (el smoke test tiene su propio test).
- **Modelos gratuitos**: Groq por defecto (qwen/qwen3.8-27b; alternativa openai/gpt-oss-120b), Gemini como alternativa; y un nivel de potencia (high/balanced/low) que elige entre tres modelos.
- **Sin dependencias**: "You do not need Rust, Python, Node or anything else to run triple-m."

## Arquitectura

- problems.json                el backlog de problemas (dato)
- crates/triple-m-core/         backlog.rs, capability.rs, capabilities.rs, registry.rs,
-                              actions.rs, agent.rs, orchestrator.rs, runner.rs,
-                              checks.rs, rules.rs, rules_review.rs, review.rs,
-                              explain.rs, deps.rs, snapshot.rs, secrets.rs, mcp.rs
- crates/triple-m-cli/          chat.rs, main.rs, setup.rs
- tools/                        check_skill.py, smoke.py, test_check_skill.py

## Las tres mejores ideas

### 1. El backlog de problemas como DATO, y cada capacidad mapeada a un problema

**La idea.** El repo tiene un fichero problems.json con siete problemas, y el README lo afirma de forma verificable: "**All seven problems in problems.json now have a capability**." El programa puede listar el backlog, y hay un modulo de capacidades (capabilities.rs, capability.rs, registry.rs) que las declara.

**Por que es buena.** Es la forma mas simple y mas robusta de **priorizar por problema**: el producto no crece por features, crece por **problemas resueltos**, y el fichero de problemas es el tablero. Cuando el repositorio tiene 259 modulos en rust-core y un backlog de 60 defectos (AUDIT_ADVERSARIAL_V15.md), tener el backlog **como dato en un fichero declarativo, con el estado de cada capacidad al lado**, es exactamente el formato que hace falta para que un agente sepa que esta hecho.

**Donde esta.**
- problems.json (el backlog)
- crates/triple-m-core/src/{backlog.rs,capabilities.rs,capability.rs,registry.rs}
- La seccion "Status" del README (la afirmacion verificable de las 7 capacidades)

### 2. La clave se pide una vez, no se muestra mientras se escribe, y se guarda FUERA del proyecto

**La idea.** "It asks for your Groq key once. **Nothing is shown while you type or paste it.** It checks the key with Groq, then saves it in your own user folder (config.env). **The key is not saved in a project, so it cannot be committed by accident**, and it is never printed."

**Por que es buena.** Tres reglas de credencial bien puestas: entrada oculta, validacion antes de guardar, y **almacenamiento fuera del arbol del proyecto** (que es donde se cuelan los secretos por accidente). Para MegaDaemon, con un push protection que bloquea por secretos y con el historial de claves filtradas en el repo, esta es la receta exacta.

**Donde esta.**
- crates/triple-m-cli/src/setup.rs (la captura y la validacion)
- crates/triple-m-core/src/secrets.rs (el modulo de secretos)
- La seccion "What setup does" del README (las tres reglas)

### 3. El doctor que dice que falta, y el nivel de potencia como degradacion explicita

**La idea.** El comando doctor dice que herramientas del proyecto hay presentes. Y el nivel de potencia es una politica de tres niveles: high usa el modelo free mas grande, balanced el de por defecto, low el mas ligero y rapido; y el proveedor por defecto es "auto": usa Groq primero y, si se limita o da respuestas inservibles, pasa al segundo. El comando /model muestra cual esta respondiendo.

**Por que es buena.** La degradacion por proveedor y por nivel es una politica **declarada y visible**, no un fallback oculto. Y el doctor es la forma de que el agente (y el usuario) sepa desde el principio que herramientas faltan, en vez de fallar a mitad de una tarea.

**Donde esta.**
- crates/triple-m-core/src/{model.rs,registry.rs} (la eleccion de proveedor y modelo)
- crates/triple-m-core/src/deps.rs (la comprobacion de dependencias contra registros publicos)
- crates/triple-m-core/src/checks.rs (los checks del proyecto) y el comando doctor
- La seccion "Free models" del README (los tres niveles y el /model)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/doctor.rs + rust-core/src/cockpit_doctor.rs + crates/gates/ + rust-core/src/secretos.rs.**

1. **El backlog como dato, con el estado de cada capacidad al lado.** MegaDaemon tiene docs/AUDIT_ADVERSARIAL_V15.md con 60 defectos abiertos y un modulo board.rs que es el tablón de tareas. La idea de triple-m: **un fichero de problemas (JSON) que es la fuente, y un comando que lo lista y una capacidad declarada por problema**, de forma que el estado del backlog se pueda comprobar y no solo leer. El gate de crates/gates/ podria verificar que **todo problema abierto tiene su capacidad y su estado**, que es un invariante mecanico.
2. **El doctor que enumera lo que falta, como lista.** MegaDaemon tiene doctor.rs y cockpit_doctor.rs. La idea: **el doctor produce una LISTA de comprobaciones (presente/ausente/version) en vez de un veredicto**, con un formato que el cockpit pueda pintar y que un agente pueda consumir. Con los muchos subsistemas del proyecto (adb, node, magisk, apk, frida, los gateways), esa lista es mas util que un ok global.
3. **La degradacion por nivel, declarada y visible.** La politica de power level de triple-m (alto/equilibrado/rapido) mapeada al motor de MegaDaemon: **el daemon tiene modos de calidad** (usa el motor local, usa la cuenta gratuita, usa la cuenta de pago) y el usuario elige. Con la tabla de precios de price_table.rs y la calidad por cuenta de delegate.rs, los tres niveles son calculables. Y el equivalente del /model: **la respuesta dice que motor respondio** (el patron de OpenGateway: x-opengateway-account y x-opengateway-reason).

**Extra reutilizable:** la idea de no mostrar nada mientras se escribe la clave, y de nunca imprimirla, es un detalle de UX de seguridad que se aplica tal cual a la UI del cockpit de MegaDaemon cuando se configura una clave de proveedor.

**Puerto directo:**

- `problems.json` (`problems`) -> `rust-core/src/board.rs`.
- `crates/triple-m-core/src/capabilities.rs` (`capabilities`) -> `rust-core/src/board.rs`.
- `crates/triple-m-cli/src/setup.rs` (`setup`) -> `rust-core/src/credenciales.rs`.
- `crates/triple-m-core/src/deps.rs` (`deps`) -> `rust-core/src/doctor.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, "Early build"**: sin validacion externa. Ademas los binarios no estan firmados (el README lo avisa).
- **Producto de escritorio con modelos gratuitos de Groq**: el contexto (un key de Groq gratis, un LLM en la nube) es muy distinto del de MegaDaemon (un movil con cuentas propias y un motor local). Las ideas (backlog como dato, doctor como lista, degradacion declarada) son transferibles; el producto no.
- **Dependencia de la calidad del modelo gratuito**: la propia recomendacion central del producto (una recomendacion clara) depende de un modelo que puede no saber. El valor esta en la disciplina de la respuesta (confianza, fuentes, lo que no sabe), no en el modelo.
- **El repo tiene 44 ficheros y su propio README es mas largo que su codigo**: conviene no sobreinterpretar la profundidad del diseno.
