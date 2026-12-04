# llmmanorg/llmman

- URL: https://github.com/llmmanorg/llmman
- License: Apache-2.0 | Language: Rust | Stars: 610 | Last push: 2026-12-03
- Size: 714 files

Ejecuta cualquier agente (Claude Code, Codex, OpenCode y otros) contra un modelo que corre en tu propia maquina o contra cualquier proveedor alojado, con un solo comando. Los modelos se distribuyen como imagenes OCI.

## Que es

llmman launch claude --model qwen3.8 arranca un servidor de inferencia local, descarga la release probada de llama.cpp para tu GPU (como contenedor en Linux, como binario precompilado en el resto), carga el modelo y ejecuta el agente contra el. La tesis es doble: el agente es agnostico de proveedor (el mismo launch, run y list funcionan en local o en un proveedor alojado) y el modelo es agnostico de registro (cualquier registro OCI, Hugging Face incluido, sin catalogo curado ni cuenta con llmman).

## Stack

- Rust en src/ (241 ficheros) con axum y axum-server para el servidor, tokio, tokio-tungstenite, reqwest, rustls con webpki-roots y rustls-native-certs, tower-http, portable-pty, sha2 y hex, sha2 para hashes, tar, zip, flate2, zstd, libloading, multer, tokenizers, qrcode, indicatif, console, toml y toml_edit, walkdir, regex, chrono, dirs, dunce, getrandom, base64, anyhow, serde y serde_json, yaml_serde.
- **go-shim/ (45 ficheros)**: un shim en Go para lo que Cargo no cubre; build.rs tiene que **eliminar las secciones de unwind SEH del objeto go.o** porque el linker de MSVC las rechaza (el comentario del build.rs explica por que lld-link, usado en CI, no sirve para una instalacion por cargo: no se puede pasar el linker desde un build script, y el archivo es el unico lever que queda).
- **csi/internal/**: un driver de Container Storage Interface, para exponer el almacenamiento de modelos al runtime de contenedores.
NaN
- App movil y web en React Native con Expo (app/, 211 ficheros): xterm, expo-secure-store, expo-file-system, expo-router, expo-media-library, expo-camera, etc.
- vllm y sglang y mlx-lm se usan tal cual, sin forks.

## Arquitectura

El nucleo en src/ se organiza por comandos (src/cmd/, 92 ficheros) y por subsistemas: src/mediagen/, src/speech/, src/scan/, src/tk/ (toolkit), src/hf/ (Hugging Face). El workspace Cargo de rust/ tiene crates omni... no: en este repo los crates son omni-core, omni-platform y omni-ui-model, mas el crate principal.

El flujo de launch es: resolver el nombre del modelo, elegir el runtime (llama.cpp descargado y verificado, o llama-server ya en el PATH, o vllm, sglang, mlx-lm), arrancar el servidor de inferencia, y lanzar el agente apuntando a ese endpoint.

El flujo de transfer es la pieza mas interesante: pull entiende cualquier origen (hf.co, Docker Hub, un registro OCI propio) y puede empujar a cualquier destino OCI, opcionalmente firmado, **sin que la copia pase por el store local**.

## Las tres mejores ideas

1. **El modelo como artefacto OCI, con transferencia directa origen-destino.** La idea: un modelo es un artifact OCI estandar (un Image Layout que todos pueden leer), y la transferencia entre cualquier origen y cualquier registro OCI se hace sin copia intermedia en el store local, con firma opcional. Por que es buena: es la forma de mover modelos a entornos air-gapped o con requisitos de cumplimiento sin herramientas extra, y elimina la dependencia de un catalogo curado o de una cuenta con el proyecto. Donde esta: src/cmd/ (los comandos de transfer y pull) y la documentacion del README.

2. **El binario de Go integrado resolviendo una limitacion real del toolchain, documentada con su coste.** La idea: cuando Cargo no puede pasar opciones al linker (porque un paquete descargado no lee configuracion y un build script no puede fijar el linker), la unica palanca que queda es manipular el archivo intermedio: se eliminan las secciones de unwind SEH del go.o para que link.exe lo acepte. El propio codigo documenta el coste: Windows ya no puede desenrollar por frames de Go, perdiendo fidelidad de pila Go en depuradores y volcados de crash, y nada de lo que hace llmman lo necesita. Por que es buena: es un caso de ingenieria honesta: la solucion mas pequena posible, con el coste medido y anotado. Donde esta: build.rs (la funcion que limpia el archivo y el comentario con el porque) y go-shim/.

3. **Activos descargados fijados por sha256, y el build falla si no cuadran.** La idea: los iconos de la bandeja no viven en git; un build script los descarga de una release concreta, cada uno con su sha256 esperado, y **falla la build** si la descarga o el hash no coinciden (el comentario lo dice: un icono en blanco o equivocado es peor que no tener build). Por que es buena: convierte la verificacion de integridad en parte del proceso de compilacion y no en un paso opcional. Es exactamente el patron que MegaDaemon necesita en `rust-core/src/self_update.rs` y `repo_updates.rs`.

## Qué podría tomar MegaDaemon

- La **verificacion por hash que rompe el build** es directamente asimilable: `rust-core/src/self_update.rs`, `repo_updates.rs` y `rust-core/src/upgrades` deberian seguir el mismo patron (hash esperado en el codigo, descarga verificada, fallo ruidoso). El repo ya lo hace parcialmente (`repo_updates.rs` normaliza con sha256), pero la idea de **fallar el build** y no solo el runtime es mas fuerte.
- El **modelo como artefacto versionado y portable** encaja con `rust-core/src/model_catalog.rs`: si los perfiles de agente (prompt de sistema, herramientas, permisos) se empaquetan como un artefacto con manifiesto y hash, el motor de auto-mejora (`agent_mejora.rs`) podria versionarlos y distribuirlos igual que un modelo, con la misma trazabilidad.
- El **coste documentado de una solucion minima** es una leccion de forma para todo el proyecto: cuando el camino barato tiene un coste real (perdida de unwind en Go), el codigo debe decirlo. Es el estilo queMegaDaemon ya aplica en `rust-core/src/` con los gates de seguridad.

- **Puerto directo:** `src/cmd/transfer.rs` (`TransferArgs`) -> `rust-core/src/http_transfer.rs`.
- **Puerto directo:** `src/cmd/mod.rs` (`launch`) -> `rust-core/src/agent_adapters.rs`.
- **Puerto directo:** `desktop/build.rs` (`fetch`) -> `rust-core/src/self_update.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Fuerte atado a llama.cpp, GGUF, CUDA y a la ecosystem de OCI**: la idea del modelo como artefacto es transportable; la implementacion (tokenizers, vllm-plugin, CSI) no lo es a un daemon movil.
- **Descargas de binarios ejecutables**: el producto descarga una release de llama.cpp para la GPU del usuario y la ejecuta. Eso es un canal de ejecucion remota que hay que tratar como tal (hash, firma, allowlist de versiones). MegaDaemon ya tiene `rust-core/src/cert_vault.rs`, `signing_vault.rs` y `selfsigned_cert.rs`; la leccion es que ese camino debe ser auditable de principio a fin.
- **Registro OCI como dependencia de distribucion**: si el modelo vive en un registro externo, la disponibilidad del daemon depende de un tercero. En un daemon movil con almacenamiento limitado, la copia local (que llmman evita) puede ser obligatoria: la idea debe adaptarse, no copiarse.
- **App React Native con Expo**: aporta poco a MegaDaemon, que ya tiene su Web UI y su app movil nativas.
