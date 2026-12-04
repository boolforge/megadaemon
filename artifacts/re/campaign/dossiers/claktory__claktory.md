# claktory/claktory

- URL: https://github.com/claktory/claktory
- License: NOASSERTION (PolyForm Shield 1.0.0) | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 3168 files

## Que es
Claktory: "tu propio equipo de IA". Una app en tu propio ordenador donde los agentes de IA trabajan para ti como equipo y te avisan en el móvil cuando te necesitan. Rivet, el primer agente, construye el equipo para el trabajo que describes. Cada agente tiene nombre y rol, mantiene su conversación a lo largo de los días y trabaja con los demás en código, redacción, investigación, etc. Corre en Mac o en un servidor Linux, usa tu plan de Claude o ChatGPT o una API key, y tiene apps para iPhone, iPad y Android.

## Stack
Rust + Flutter. Workspace: `crates/factoryd` (el backend), `crates/factory-agent` (el agente de codificación), `crates/factory-protocol` (tipos Rust generados del esquema del protocolo), `proto/` (el esquema del protocolo wire, fuente de verdad), `app/` (frontend Flutter). Backend escuchando en `ws://127.0.0.1:7420`. Instalación en servidor Linux con systemd (`~/.factory/bin/factoryd pair "Device name"`, `loginctl enable-linger`).

## Arquitectura
- `proto/factory/v1/factory.proto` — **el protocolo es la fuente de verdad**: de ahí se regeneran los tipos de Rust (`crates/factory-protocol`) y los de Dart (`scripts/gen-proto.sh`). Un solo esquema, dos lenguajes.
- `crates/factoryd` — el backend: todo el estado vive aquí; las apps sólo muestran.
- `crates/factory-agent` — el agente que ejecuta el trabajo de los agentes de Claktory.
- `app/` — el frontend Flutter (macOS ahora; Linux y Windows desde el mismo código después).
- `scripts/` — `install.sh`, `dev.sh` (puerto 7421 y `~/.factory-dev`, para que el dev no toque el real), `release.sh`, `changelog.sh`, `gen-proto.sh`.
- `TENETS.md` — qué es Claktory; `docs/IDENTITY.md` — cómo se ve; `AGENTS.md` — cómo se trabaja en él.
- Configuración en `~/.factory/config.json`, proyectos en `~/.factory/workspace`; los cambios aplican en un segundo.

## Las tres mejores ideas
1. **Un único esquema de protocolo genera los tipos de ambos lados** (`proto/factory/v1/factory.proto` → `crates/factory-protocol` y `scripts/gen-proto.sh` → Dart). *Por qué es buena*: backend Rust y frontend Flutter no pueden divergir porque el contrato es un artefacto, no una convención. Es exactamente lo que MegaDaemon necesita si su Web UI y su daemon van a evolucionar juntos. Punto de integración: el esquema del protocolo de `rust-core/src/` (protobuf/JSON Schema) + el generador de tipos del front.
2. **El backend posee todo el estado; las apps son sólo vistas** (`crates/factoryd`; "the apps show it"). *Por qué es buena*: habilita múltiples clientes (móvil, tablet, web) sin duplicar estado, y permite que el daemon funcione sin UI. Punto de integración: la arquitectura de `rust-core/src/` — el daemon es la autoridad, la Web UI es una proyección (mismo patrón que flowba y eigenform).
3. **Desarrollo aislado del producto real** (`scripts/dev.sh`: puerto 7421, `~/.factory-dev`, app "Claktory Dev" separada). *Por qué es buena*: una instancia de desarrollo que no puede tocar producción es barata de implementar (un puerto y un directorio) y elimina una categoría entera de accidentes. Punto de integración: el arranque de `rust-core/src/` — un `MD_DEV_HOME`/`MD_DEV_PORT`.
4. **Emparejamiento de dispositivos por código** (`factoryd pair "Device name"`): el móvil se empareja con el servidor con un código. *Por qué es buena*: onboarding de un cliente remoto sin escribir URLs ni tokens a mano.

## Qué podría tomar MegaDaemon
- **Esquema de protocolo único para daemon y Web UI**: MegaDaemon tiene un `rust-core` y una Web UI que evolucionarán por separado; un único esquema (protobuf o JSON Schema) del que se generen los tipos de ambos lados elimina la deriva entre cliente y servidor. Punto de integración: el esquema del protocolo de `rust-core/src/` y el generador de tipos del front.
- **El daemon es la autoridad, la UI es una proyección**: si la Web UI de MegaDaemon es sólo una vista del estado del daemon (igual que las apps de Claktory lo son de `factoryd`), se pueden tener varios clientes (web, móvil, CLI) sin duplicar estado, y el daemon sigue siendo útil sin UI. Punto de integración: la capa de API de `rust-core/src/`.
- **Instancia de desarrollo aislada**: un puerto y un directorio de datos distintos para la instancia de desarrollo (`scripts/dev.sh`: puerto 7421, `~/.factory-dev`) eliminan de un plumazo los accidentes de desarrollo. Punto de integración: el arranque de `rust-core/src/` (variables de entorno de instancia).
- **Emparejamiento de dispositivos por código**: si la Web UI de MegaDaemon se consulta desde el móvil, un emparejamiento por código es más usable que escribir URLs y tokens a mano. Punto de integración: el flujo de onboarding de la Web UI.

## Riesgos
- **PolyForm Shield 1.0.0 (NOASSERTION)**: licencia **source-available, no open source**, y restringe explícitamente usar el software para ofrecer un producto competidor. **Nada de este repo puede entrar en MegaDaemon** (que sería un producto competidor en el espacio de "equipo de agentes"). Sólo ideas.
- **Flutter + Rust**: dos stacks y un puente (protobuf) — bien hecho, pero es un coste de dos toolchains.
- **3168 ficheros** con una app completa, un backend, un protocolo y apps móviles: escala de producto comercial.
- **El nombre interno es "Factory"** (`factoryd`, `~/.factory`, `Factory.app`) mientras el producto es Claktory: historia que hay que conocer para leer el código.
- **Planes de suscripción de terceros**: mismo terreno gris de ToS que el resto de la tanda.
