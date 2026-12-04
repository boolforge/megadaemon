# beskvladimir-create/deskhatch

- URL: https://github.com/beskvladimir-create/deskhatch
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-27
- Size: 61 files

Convierte cualquier HTML generado por una IA en una app de escritorio de verdad: icono propio, ventana propia, notificaciones, bandeja, atajos globales y acceso a ficheros limitado a las carpetas que concedes. Offline, sin cuenta, con tu modelo (Ollama, LM Studio, llama.cpp o cualquier clave de API). macOS y Linux.

## Que es

deskhatch es la version abierta de la idea de Instalar como app de Claude. No hay compilador ni build por app: un runtime pequeno firmado (Tauri 2, Rust, unos 5 MB) aloja paquetes de app, que son una carpeta con un manifiesto, un HTML y un icono. Las apps se pueden exportar a un fichero .hatch que se envia a otra persona, que lo abre y lo instala, sin tienda, sin cuenta y sin build. Tres niveles de permisos, aplicados en Rust y visibles en la galeria.

## Stack

- runtime/ (33 ficheros) en Rust con Tauri 2, tauri-plugin-notification, tauri-plugin-global-shortcut, tauri-plugin-dialog, tauri-plugin-opener, reqwest, keyring, zip, image, dirs, chrono, objc2 y objc2-app-kit para macOS.
- cli/ es un lanzador en Node (index.js) que instala y actualiza el runtime, con tests en test.js.
- examples/ (10) con apps de ejemplo, docs/ (5), scripts/.
- MIT.

## Arquitectura

**runtime/src/main.rs** documenta que el binario es a la vez la CLI y el host de apps, y lista las operaciones: abrir la galeria de apps instaladas, ejecutar una app, ejecutarla en modo desarrollo con recarga en vivo, instalar desde una carpeta, un .hatch o un HTML, generar una app con el modelo configurado e instalarla, y los subcomandos de listar, desinstalar, exportar, configurar, gestionar claves, listar modelos y el diagnostico.

**runtime/src/llm.rs** es el puente con el modelo: la llamada del script de la app llega aqui y habla con cualquier endpoint compatible con chat-completions de OpenAI. La resolucion tiene dos reglas importantes: **la clave de API se adjunta solo a un endpoint que eligio el usuario (o al endpoint propio del proveedor), nunca a una direccion que venga del paquete de la app**, y hay una funcion que reconoce si una URL es de loopback (localhost, el rango 127.0.0.0/8 y ::1). La precedencia de configuracion es: manifiesto de la app, luego configuracion del runtime por proveedor, luego configuracion global del runtime, y por ultimo los valores por defecto.

**runtime/src/store.rs** define el layout en disco: apps con el id, un almacen clave-valor por app, un fichero de permisos por app con las carpetas concedidas y la configuracion del runtime. Y hay un detalle de seguridad operacional: el runtime distingue el almacen por defecto del que se indica por variable de entorno, porque **un proceso que trabaja en otro almacen no debe limpiar lanzadores que no ha creado**. Es la clase de error que aparece cuando se ejecutan dos instalaciones o un test con un directorio distinto.

El modulo de guardia de red (runtime/src/netguard.rs) es la pieza de contencion del runtime: la app no tiene acceso a la red por su cuenta, pasa por el puente, y el modulo aplica los niveles de permisos. Los permisos de carpeta se conceden de forma explicita y quedan guardados.

## Las tres mejores ideas

1. **La clave de API nunca se adjunta a un endpoint que venga del paquete de la app.** La idea: la app puede pedir que se hable con un modelo, pero la clave solo se envia al endpoint que el usuario eligio en su configuracion o al endpoint propio del proveedor; una direccion metida en el manifiesto de la app no recibe nunca la credencial. Por que es buena: es el ataque clasico de las apps de escritorio con puente de modelo, y la regla lo cierra por construccion en vez de por analisis. Es directamente aplicable a `rust-core/src/llm_gateway.rs` y `rust-core/src/api_registry.rs` de MegaDaemon: una credencial debe estar ligada al destino, no al mensaje. Donde esta: runtime/src/llm.rs (la estructura de resolucion, la comprobacion de loopback y la precedencia de configuracion).

2. **El almacen por defecto frente al almacen por variable de entorno, con el efecto secundario prohibido.** La idea: el runtime sabe si esta trabajando en su almacen por defecto; si no, no toca nada de fuera (no borra lanzadores, no limpia apps). Por que es buena: evita el fallo de un proceso que, por configuracion, destruye recursos de otra instalacion, que es un error grave y facil de introducir en cualquier herramienta que tenga modo de pruebas. Para MegaDaemon, que tiene `rust-core/src/state_dir.rs` con rutas por instalacion, `state_dir.rs` y `store_manager.rs` son el sitio donde esta distincion debe existir de forma explicita. Donde esta: runtime/src/store.rs (las funciones de raiz, raiz por defecto y deteccion de si se trabaja en la por defecto).

3. **El paquete de app lleva sus permisos declarados, y la galeria los muestra.** La idea: el manifiesto declara nombre, icono, tamano de ventana, permisos, atajos y modelo por defecto; los permisos se aplican en el runtime Rust y son visibles en la galeria de apps instaladas, y las carpetas concedidas se guardan en un fichero por app. Por que es buena: hace que el permiso sea una propiedad visible y auditable del artefacto, no un ajuste oculto, y separa lo que la app pide de lo que el usuario concede. Es el patron que encaja con `rust-core/src/protocol_acp/permisos.rs` y con `tool_policy.rs`. Donde esta: runtime/src/manifest.rs y el layout de permisos en runtime/src/store.rs.

## Qué podría tomar MegaDaemon

- El **puente de modelo con la credencial atada al destino** es la idea mas importante: `rust-core/src/llm_gateway.rs` deberia separar la clave del transporte y adjuntarla solo cuando el destino pertenece al registro de proveedores que el usuario configuro (`api_registry.rs`, `provider_catalog.rs`). Si el destino lo elige un contenido externo (un artefacto, un APK, un mensaje), la clave no viaja.
- La **distincion entre el almacen por defecto y el almacen por configuracion** encaja con `rust-core/src/state_dir.rs` y con los modos de prueba de `rust-core/src/`: el daemon no debe limpiar recursos de una instalacion que no es la suya. Es una invariante barata de escribir y dificil de recuperar cuando se rompe.
- La **declaracion de permisos en el manifiesto y visible en la UI** es applicable al formato de las skills de `rust-core/src/skills.rs` y a los plugins: cada artefacto que se puede instalar deberia declarar que puede hacer, y la Web UI deberia mostrarlo antes de activarlo.

- **Puerto directo:** `runtime/src/llm.rs` (`is_loopback`) -> `rust-core/src/api_key.rs`.
- **Puerto directo:** `runtime/src/store.rs` (`default_root`) -> `rust-core/src/state_dir.rs`.
- **Puerto directo:** `runtime/src/manifest.rs` (`Manifest`) -> `rust-core/src/capability.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio macOS y Linux con un lanzador de Node**: la instalacion requiere Node (npx). MegaDaemon, que es un binario Rust unico que se instala solo, no debe copiar ese camino; la idea del runtime unico que aloja paquetes si es transferible al modelo de plugins de MegaDaemon.
- **Permisos de carpeta concedidos por el usuario**: el modelo de permisos por carpeta con registro de lo concedido es correcto, pero en un movil el modelo de permisos es distinto (permisos de Android, y el daemon ya los conoce en `rust-core/src/capability.rs`). Habria que mapear, no copiar.
- **Un solo estrella y 61 ficheros**: proyecto muy temprano. La idea de la clave atada al destino es solida y esta bien implementada en el codigo leido; el resto del producto no esta validado.
- **Riesgo del puente de modelo**: cualquier app instalada obtiene acceso al modelo del usuario. La mitigacion visible (permisos, clave no transferible, red vigilada) es justamente lo que hay que portar si se adopta el patron.
