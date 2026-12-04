# jeremiahmvze/AIGENT

- URL: https://github.com/jeremiahmvze/AIGENT
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 22 files

## Que es

Un lanzador pequeño (y auto-declarado como vibe-coded) para macOS y Windows que permite tener varias copias con sesion iniciada por separado de Claude y ChatGPT al mismo tiempo. Cada copia, llamada perfil, es una app real con su propio icono del Dock, su nombre, sus ventanas y su propio login. Sin overlays ni bordes, y sin iconos extra en el Dock. En Windows la version es un acceso directo con su propio user-data-dir; en macOS, un clon APFS.

## Stack

- **macOS**: Swift (Package.swift, Sources/AIGENT/main.swift, Profiles.swift, Views.swift) con swift build y un --self-test.
- **Windows**: Rust en windows/ (main.rs, core.rs, ui.rs, win.rs, icon.rs, dev_stub.rs) con installer.nsi (NSIS) y build.sh.
- **Instalacion**: build.sh (compila, firma e instala en /Applications), build.sh --release (DMG ad-hoc firmada), windows/build.sh.
- **Firma**: build.sh y el certificado autofirmado opcional AI Launcher Local en el Llavero, que evita que macOS vuelva a pedir permisos tras cada recompilacion.
- **Docs**: README.md, ROADMAP.md.

## Arquitectura

- Sources/AIGENT/Profiles.swift   la gestion de perfiles (clon APFS, bundle ID,
-                                 icono, --user-data-dir, reconstruccion al actualizar)
- Sources/AIGENT/Views.swift      la interfaz (favoritos, secciones, badges)
- Sources/AIGENT/main.swift       el arranque y el --self-test
- windows/src/core.rs, ui.rs, win.rs, icon.rs   el equivalente en Windows
- build.sh, windows/build.sh, windows/installer.nsi   el empaquetado

## Las tres mejores ideas

### 1. El perfil es un CLON APFS de la app: casi no cuesta disco y es una app de verdad

**La idea.** "A profile is an APFS clone of the installed app (it uses almost no disk space). It has its own **bundle ID and icon**, and starts with **--user-data-dir** pointing at its own data folder." Los perfiles viven en ~/Applications/AI Profiles/ y **funcionan aunque el lanzador este cerrado**.

**Por que es buena.** Es la identidad por datos, no por configuracion: cada instancia es realmente una aplicacion distinta, con su propio bundle ID (asi el sistema las trata como apps diferentes) y su propio directorio de datos (asi los logins no se mezclan). Y el clon APFS hace que tener dos copias cueste casi nada en disco, porque el sistema de ficheros comparte los bloques.

**Donde esta.**
- Sources/AIGENT/Profiles.swift (el clon, el bundle ID, el icono y el user-data-dir)
- La seccion "How it works" del README (el mecanismo y el coste)
- windows/src/core.rs (el equivalente en Windows, donde no hay clon sino un acceso directo con su propio --user-data-dir)

### 2. El perfil se RECONSTRUYE solo cuando la app se actualiza, conservando los logins

**La idea.** "When Claude or ChatGPT updates, a profile **rebuilds itself on its next launch**. Sign-ins and data are kept." Es decir: el perfil no queda roto tras una actualizacion de la app base; se reconstruye en el siguiente arranque y conserva las sesiones iniciadas.

**Por que es buena.** Resuelve el fallo que haria inservible el patron: una app que se actualiza rompe todos los clones. La reconstruccion diferida (en el siguiente arranque, no en segundo plano) es simple y no requiere ningun watcher. Y el dato (los logins) esta separado del binario (el clon), que es la separacion correcta.

**Donde esta.**
- Sources/AIGENT/Profiles.swift (la deteccion de version y la reconstruccion)
- La seccion "How it works" del README (la regla de reconstruccion al actualizar)

### 3. La identidad visible de cada perfil: icono propio, badge y seccion plegable

**La idea.** Cada perfil tiene su icono (el de la app con un badge, un emoji, una letra o una imagen propia), los favoritos se arrastran para reordenar, y hay secciones plegables. En Windows el badge de emoji se dibuja en un solo color (blanco), por una limitacion del sistema.

**Por que es buena.** Con varias instancias identicas, la identidad visual es la unica forma de no equivocarse, y el badge lo resuelve sin una sola linea de texto. Y el plegado de secciones mas los favoritos son el patron de gestion de una lista corta con elementos que se usan a diario.

**Donde esta.**
- Sources/AIGENT/Views.swift (los iconos, los badges, los favoritos y las secciones)
- Sources/AIGENT/Profiles.swift (los perfiles y sus iconos custom)
- windows/src/icon.rs (el dibujo de iconos en Windows) y la seccion de caveats de Windows en el README

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/state_dir.rs + rust-core/src/antigravity_sessions.rs + rust-core/src/api_registry.rs + rust-core/src/credenciales.rs.**

1. **La identidad por DATOS, no por configuracion.** MegaDaemon guarda sus credenciales y sesiones en state_dir.rs y por credencial en api_registry.rs. La idea de AIGENT: cada perfil de agente o de cuenta es un directorio propio con su propio estado, y se identifica por el directorio, no por un campo en un fichero compartido. Concreto: si el daemon habla con varias cuentas de Antigravity o varias instalaciones de Codex, cada una tendria su propio directorio de estado, y cambiar de cuenta es cambiar de directorio. Eso elimina de raiz la clase de bugs de sesiones mezcladas, que es exactamente lo que pasa hoy con la key del daemon en una ruta y la del instalador en otra, con el 403 ya medido.
2. **La reconstruccion diferida al arrancar.** Un perfil clonado que se queda viejo cuando la app base se actualiza es un fallo silencioso. Para MegaDaemon, el equivalente es que el estado derivado que se puede reconstruir (indices, caches, permisos compilados) se reconstruya en el arranque y no en segundo plano, y que el estado que no se puede (credenciales, sesiones, journal) se conserve intacto. Con state_dir.rs esto es una convencion de directorios: lo derivado en un subdirectorio aparte, versionado con la version que lo produjo, y se regenera si no cuadra.
3. **La identidad visible de cada instancia.** Con varias cuentas o varios motores (local, Antigravity, Codex, cuentas gratuitas), la UI necesita distinguir cual es cual sin leer texto. La idea: cada cuenta o perfil tiene su icono y su color, y ese color viaja con la respuesta del gateway, como el x-opengateway-account de OpenGateway. El cockpit podria asi pintar cada respuesta con el color de la cuenta que la atendio, lo que hace la conversacion multi-cuenta legible de un vistazo.

**Extra reutilizable:** el certificado autofirmado local para evitar que el sistema vuelva a pedir permisos tras cada recompilacion es una leccion operativa pequena y util, aplicable a los builds del daemon para el movil.

**Puerto directo:**

- `Sources/AIGENT/Profiles.swift` (`Profiles`) -> `rust-core/src/state_dir.rs`.
- `windows/src/core.rs` (`defaults_for`) -> `rust-core/src/antigravity_sessions.rs`.
- `Sources/AIGENT/Views.swift` (`Views`) -> `rust-core/src/cockpit_server.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, beta, y auto-descrito como vibe-coded**: el propio repo lo dice. El valor del dosier es el patron (clon APFS mas user-data-dir), no la calidad del codigo, que es Swift y muy basico (22 ficheros).
- **Solo de escritorio (macOS 14+ en Apple Silicon; Windows 10/11 x64)**: nada de esto aplica a Android, donde el equivalente seria una app por perfil, que es un problema distinto.
- **Depende de apps de terceros cuyos flags pueden cambiar**: el flag --user-data-dir es un detalle de la app empaquetada. El README ya avisa de que no esta verificado que ChatGPT para Windows lo respete.
- **Riesgo de confusion con cuentas multiples y terminos de servicio**: el patron de varias copias con sesion iniciada por separado es precisamente el que usan los casos de uso de cuentas gratuitas que MegaDaemon ya practica. La idea es tecnicamente neutra; el uso que se haga de ella es responsabilidad del operador.
