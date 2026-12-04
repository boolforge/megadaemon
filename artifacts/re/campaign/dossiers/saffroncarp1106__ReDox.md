# saffroncarp1106/ReDox

- URL: https://github.com/saffroncarp1106/ReDox
- License: unknown (sin LICENSE en la raiz; el unico del arbol es de una fuente vendorizada) | Language: Rust | Stars: 2 | Last push: 2026-11-27
- Size: 291 files

## Que es
Una reescritura del front-end de Codex en Rust, hecha porque "1.2 GB de RAM para una ventana UI básica de Electron es ridículo". El nombre es un juego de palabras con la oxidación (el hierro se oxida y se convierte en óxido = se oxida y "se vuelve óxido"; y aquí el proyecto se "oxida" al reescribir). El beneficio real: reducir 10x el consumo de RAM y usar esa memoria liberada para un modelo Ollama local.

## Stack
Rust. Runtime de UI "Studio" empaquetado bajo `src/ui/studio_runtime` para que las builds normales funcionen desde el propio repo. Windows como plataforma principal (el recursolimiter usa Windows Job Objects); también hay builds para macOS ("Mac Build.sh"). `build.rs` para el pipeline.

## Arquitectura
- `src/ui/studio_runtime` — el runtime de UI embebido en el repo.
- **Resource limiter** (Windows Job Objects): un tope duro de CPU compartido, un techo de memoria comprometido derivado de la RAM física instalada, y un límite de tasa de red saliente, aplicados **al propio proceso y a todos sus descendientes** (incluida la conexión app-server de Codex y los comandos de shell del asistente). Los límites persisten entre reinicios; la página reporta cada operación de aplicación por separado, incluidos los fallos del SO y los límites anteriores potencialmente retenidos.
- Cobertura: tráfico saliente (Wi-Fi y Ethernet). **No** disponible: porcentaje de GPU, ancho de banda de disco, y limitación de red entrante (la API de disco de Windows no lo soporta en Windows 10 1607+; la API de red cubre sólo lo saliente).
- Lo que queda **fuera** del árbol de procesos: servidores Ollama externos, túneles independientes preexistentes, otras aplicaciones y el cómputo en la nube.
- `Launch ReDox.cmd` reconstruye lo cambiado y arranca el release; si la build falla, **para** en vez de arrancar un ejecutable viejo.

## Las tres mejores ideas
1. **Los presupuestos de recursos se aplican al árbol de procesos entero, con el propio proceso incluido** (Windows Job Objects). *Por qué es buena*: poner topes en el proceso que lanza al agente es lo único que funciona: los subagentes y sus shell commands heredan el tope. Es el control de recursos que un daemon que lanza agentes necesita. Punto de integración: el spawner de subagentes de `rust-core/src/` (en Linux, el equivalente es cgroups; en macOS, task_exjets o similar).
2. **Reportar cada aplicación de límite por separado, incluidos los fallos del SO y los límites anteriores retenidos** (README: "The page reports each enforcement operation separately, including OS failures and potentially retained previous limits"). *Por qué es buena*: honestidad operativa: si un tope no se pudo aplicar, la UI lo dice en vez de mostrar un estado verde. Es un patrón de gate: "no puedo garantizar X" es un estado de primera clase. Punto de integración: el módulo de gates y de salud de `rust-core/src/`.
3. **Declarar explícitamente lo que NO está cubierto** (GPU, disco, red entrante, procesos externos, cómputo en la nube). *Por qué es buena*: el alcance de un control de recursos es tan importante como el control mismo. La lista de exclusiones evita la falsa sensación de seguridad. Punto de integración: la documentación de los gates de `rust-core/src/` y la vista de "salud" de la Web UI.

## Qué podría tomar MegaDaemon
- **Topes de recursos heredados por los subagentes**: si MegaDaemon lanza Claude Code o Codex en un host compartido, cada subagente debería correr bajo un presupuesto (CPU, memoria, tiempo, red) que no pueda eludir. Punto de integración: el spawner del motor de delegación en `rust-core/src/`.
- **"No pude garantizar" como estado de primera clase en los gates**: cada gate debe poder responder "aplicado / no aplicado / parcialmente aplicado", y la Web UI debe mostrarlo. Punto de integración: el módulo de gates de `rust-core/src/`.
- **Documentar el alcance negativo de cada control**: un fichero que liste qué NO cubre cada gate.
- **Build atómica con parada en fallo**: si la build falla, no arrancar lo viejo (patrón análogo al "swap atómico" de whooper).

### Puerto directo

*Sin permiso de copia: las rutas de abajo son la especificación a reimplementar (200-400 líneas por idea), no ficheros a copiar.*

**Puerto directo:** `src/resources.rs` (`Limiter.apply`, `attach_current_process`, `upload_bytes_per_second`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `src/usage.rs` (`LimitWindow`, `remaining_percent`, `reset_label`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `src/delegation.rs` (`compact_handoff`, `OUTPUT_LIMIT`, `apply`) -> `rust-core/src/subagentes.rs`.
**Puerto directo:** `src/delegation_worker.rs` (`SharedReport`, `clipped`, `snapshot`) -> `rust-core/src/agent_digest.rs`.

## Riesgos
- **Reutilizacion:** sin fichero LICENSE en la raiz (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.