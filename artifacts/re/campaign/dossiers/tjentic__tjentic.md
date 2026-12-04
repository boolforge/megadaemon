# tjentic/tjentic

- URL: https://github.com/tjentic/tjentic
- License: unknown (no hay fichero LICENSE en el repositorio; la API devuelve null) | Language: Python (CLI tj) + Rust (tj-listener) | Stars: 0 | Last push: 2026-12-03
- Size: 264 files (árbol HEAD; 107 en tj/, 62 en src/, 30 en tests/, 29 en scripts/)

## Que es
TJentic abre Claude Code o Codex en tu terminal, sin modificarlos, y les añade sus propias herramientas e instrucciones mediante las opciones del propio cliente.
Se puede reanudar una conversacion, traspasar una tarea a otra sesión o seguir un pull request enlazado incluso después de cerrar la pestana.
El modelo es hibrido: la CLI Python tj gestiona el arranque y el producto; un listener en Rust (tj-listener) se queda escuchando, y guarda las sesiones, los items y las esperas en una base SQLite del directorio de estado.
Va dirigido a quién quiere que su agente cree y siga work items (en GitHub o Azure Boards) y que el trabajo sobreviva al cierre de la terminal.

## Stack
- **Python** para la CLI de usuario (tj/), con una estructura de comandos de una línea cada uno.
- **Rust** para el listener (src/), que es quién sostiene el estado y las esperas.
- **SQLite** en el directorio de estado: una única base para sesiones y workflows.
- Integración con **GitHub vía el propio login de gh** del usuario y con **Azure Boards por su API REST**.
- **Marketplace de plugins** con versiones fijadas (*pins*).
- Suite de verificación en **scripts/** que lanza el CLI real dentro de una terminal pexpect y comprueba lo que realmente sale.

## Arquitectura
El README incluye un diagrama mermaid con ocho pasos. En resumen:
1. El usuario arranca cada sesión desde el directorio del proyecto (tj claude / tj codex).
2. El cliente nativo corre **sin modificar**, con las herramientas e instrucciones de TJ anadidas por sus propias opciones.
3. El agente crea items de seguimiento y espera a pull requests mediante las herramientas de TJ.
4. El Python tj cede el store, la recuperacion, los trackers y las esperas al tj-listener en Rust.
5. Todo queda en una base SQLite en la carpeta de estado.
6. La creación de items y el seguimiento de pull requests salen por el login propio de gh y por la API REST de Azure Boards.
7. Un aviso llega a la sesión cuando un pull request vigilado necesita atención.
8. tj plugins update instala los plugins que el repositorio selecciona, en las versiones fijadas del marketplace.
- **scripts/native_terminal.py** maneja las sesiones reales con pexpect (dimensiones, timeouts, captura de logs numerados) y comprueba prompts y salidas.
- **scripts/verify_item_create.py** verifica leyendo el registro JSON del listener **dentro de una respuesta real del CLI o del MCP**, no simulada, y comprueba el outcome, el estado y la referencia del item.
- **scripts/verify_native_recovery.py** monta fixtures de recuperacion (incluida una sesión con reglas antiguas que apuntan a un marketplace retirado) para comprobar que la recuperacion funciona tras cerrar la terminal.
- **scripts/require_review.py** escribe en los rulesets de GitHub la exigencia de un status check concreto, con Renovate como único actor de bypass, y falla con el motivo que devuelve la propia GitHub.
- **scripts/install_clients.py** fija las versiones de los clientes en clients.toml y verifica que el binario instalado reporta la versión esperada.

## Las tres mejores ideas
1. **El cliente nativo corre sin tocar: las herramientas y las instrucciones se inyectan por las opciones del propio cliente.** El diagrama lo marca explícitamente: "Client: Claude Code or Codex, unmodified", y el paso 2 dice "The client runs unchanged, with TJ's tools and instructions added through its own options". *Por que es buena:* es la diferencia entre un harness que sobrevive a las actualizaciones del cliente y uno que se rompe en cada release; además el usuario mantiene el control de su CLI. *Donde esta:* el desenho del flujo en el README y el arranque en scripts/native_terminal.py y scripts/verify_native_startup.py.
2. **CLI en Python para el producto, listener en Rust para el estado: división rápida de iteración frente a permanencia.** El paso 4 del diagrama es literal: "The Python tj hands the store, recovery, trackers and waits to the Rust tj-listener". *Por que es buena:* la parte que el usuario toca a menudo y la que debe sobrevivir horas se separan por criterio de responsabilidad, no por gusto; además el proceso Python puede salir y el estado queda en el daemon Rust y en SQLite. *Donde esta:* la división entre tj/ y src/ y la figura del listener en el diagrama.
3. **La verificación se hace contra el CLI real, no contra un mock, y se comprueba lo que el modelo recibió.** Los scripts de verify levantan el binario en una terminal pexpect, capturan la petición real al modelo y leen el registro JSON del listener dentro de la respuesta del CLI o del MCP; hay hasta un fixture de "publicador retirado" para la recuperacion de proyectos con reglas antiguas. *Por que es buena:* el fallo típico de un harness agéntico es que el test pasa porque el mock no reproduce lo que hace el cliente de verdad. *Donde esta:* scripts/verify_native_startup.py (la captura del primer request al modelo), scripts/verify_item_create.py y scripts/verify_native_recovery.py.

Extra: **el noticing de plugins en versions fijadas** (tj plugins update instala lo que el repositorio selecciona, en los pins del marketplace) evita que una actualizacion del marketplace rompa un proyecto.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_adapters.rs + rust-core/src/persistent_shell.rs + rust-core/src/acp_sesion_store.rs**: la idea del **harness que no modifica el cliente nativo** es la que ya sostiene el puente de MegaDaemon con Antigravity (antigravity_bridge.rs) y con los CLI de IA. Concreto: documentar y hacer explícito el contrato de que las instrucciones y herramientas de MegaDaemon entran por las opciones del propio cliente y no por parcheo, y anadirlo como invariante en el README del módulo.
- **rust-core/src/daemon_socket.rs + rust-core/src/service_bus.rs + rust-core/src/state_dir.rs**: la idea de **la CLI delega el estado a un proceso listener persistente** encaja con el modelo de MegaDaemon: el binario de una sola ejecución (un comando de la CLI) habla con el daemon por socket, y el daemon mantiene en SQLite las sesiones, los trackers y las esperas. Ganancia: el trabajo sobrevive al cierre de la terminal, que es el problema que TJentic resuelve explícitamente.
- **rust-core/src/mcp_server.rs**: la idea de **leer el registro del listener dentro de la respuesta real del CLI o del MCP** (verificar sobre la respuesta de verdad, no sobre una simulacion) es un patrón de test excelente para los gates de MegaDaemon: en lugar de invocar la funcion, invocar la ruta completa MCP y comprobar que el JSON que ve el cliente lleva el registro correcto.
- **rust-core/src/github_connector.rs**: la idea de **exigir un status check concreto en los rulesets, con un único actor de bypass**, es transferible a github_connector.rs: los gates de MegaDaemon podrían exigir su propio check en los PRs del proyecto, con una excepción acotada para el bot de dependencias.
- **rust-core/src/sync.rs + rust-core/src/hooks_bridge.rs**: la idea de **instalar plugins en versiones fijadas por el repositorio** encaja con skills.rs: las skills de MegaDaemon deberían instalarse con pin, no "a la ultima", para que un proyecto sea reproducible.

**Puerto directo:**

- `scripts/native_terminal.py` (`submit`) -> `rust-core/src/agent_adapters.rs`. (reimplementar: no hay permiso de copiar)
- `src/tjentic/listener.py` (`listener_path`) -> `rust-core/src/daemon_socket.rs`. (reimplementar: no hay permiso de copiar)
- `scripts/verify_native_startup.py` (`verify`) -> `rust-core/src/mcp_server.rs`. (reimplementar: no hay permiso de copiar)

## Riesgos
- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.
- **Dualidad de lenguajes**: Python para el producto y Rust para el estado obliga a mantener dos artefactos, dos toolchains y dos procesos; en un proyecto grande como MegaDaemon esa división tiene un coste real.
- **Dependencia fuerte de la integración con GitHub y Azure Boards**: las reglas, los items y los avisos dependen de APIs externas con sus propios límites y permisos.
- **0 estrellas y push muy reciente**: sin adopción; el valor esta en el criterio (cliente intacto, listener en Rust, verificación sobre el binario real).
- **Riesgo de los pins de plugins**: fijar versiones es lo que hace reproducible el proyecto, pero los plugins viejos acumulan vulnerabilidades; hace falta una política de actualizacion que el proyecto no documenta.
