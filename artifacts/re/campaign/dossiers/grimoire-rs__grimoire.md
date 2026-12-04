# grimoire-rs/grimoire

- URL: https://github.com/grimoire-rs/grimoire
- License: Apache-2.0 | Language: Rust | Stars: 17 | Last push: 2026-12-03
- Size: 2362 files (árbol HEAD; 663 en .agents/, 593 en .claude/, 548 en test/, 328 en src/, 90 en docs/)

## Que es
Gestor de paquetes de la configuración de agentes de IA: skills, reglas, agentes y servidores MCP, instalados en todos los clientes de programacion que se usen.
Se declara una skill una vez y grim la escribe en Claude Code, Copilot, Cursor, Codex, Gemini, Zed, Amp, Kiro, Junie y opencode, cada uno en el formato que ese cliente lee de verdad, y la fija por digest en un lockfile.
El almacenamiento es cualquier registro OCI (GHCR, Docker Hub o el propio), y no hay ningún servicio de Grimoire al que suscribirse.
Va dirigido a quién quiere la misma configuración de agentes en todos sus IDE y terminales, versionada y reproducible.

## Stack
- **Rust** con binarios precompilados para macOS, Linux y Windows (aarch64 y x86_64), instalador con verificación de checksum SHA-256, y accion de GitHub setup-grimoire@v1.
- **Registros OCI** como almacen de paquetes, con credenciales en el formato de Docker (~/.docker/config.json).
- **Un indice propio**: grim search lee un indice de paquetes (un directorio de punteros a los registros); el público es el defecto, no el sistema, y se puede generar el propio con npx @grimoire-rs/indexer init y servirlo con GitHub o GitLab Pages.
- **TUI** para navegar el indice, y una CLI con salida en texto plano o JSON.
- Build con un *hook launcher* (grim-hook) compilado con una invocacion anidada de cargo y perfil propio de tamaño.

## Arquitectura
- **Formato de comando uniforme** (src/command.rs): cada comando sigue parsear -> alcance y referencias tipadas -> operación -> informe construido a partir de los resultados de la operación -> render por Printable. Y una regla que conviene subrayar (src/api.rs): "Each command builds one of these report types from its operation results (never from echoed args)".
- **Superficie honesta por cliente**: donde un cliente no tiene una superficie real para un artefacto, grim lo dice y lo omite en vez de escribir una configuración que aparente estar instalada y no haga nada. El README lo formula como principio y lo enlaza a la matriz de compatibilidad.
- **Indice propio y con puerta de contribucion**: grim search lee el indice; el público es el defecto pero no el sistema; el indice propio puede servirse con Pages, y la puerta de contribucion rechaza un pull request que escriba un namespace que su autor no posee.
- **Asimetria deliberada entre login y logout** (src/command.rs): login **escribe** una credencial, así que un registro que no pudo ensamblar por completo podría enviar el secreto al host equivocado, y eso es fatal; logout **borra** una, y negarse a borrar porque un fichero no relacionado no se puede parsear deja la credencial ahí justo cuando el usuario más la necesita fuera, así que descarta la capa ilegible y continua. El código explica también que alcance tiene ese modo leniente y que **no** rescata un alias.
- **Catálogo con TTL y degradacion offline** (src/catalog.rs): construido solo sobre la costura de acceso OCI (listar el catálogo, elegir una etiqueta "latest" por repositorio y leer los metadatos de las anotaciones del manifiesto, sin descargar blobs), persistido en $GRIM_HOME/catalog.json con envolvente de versión, escritura atomica y TTL de una hora; sin red degrada a lo cacheado en vez de fallar.
- **Credenciales de lectura y escritura con la misma normalizacion de clave de registro** (src/auth.rs), de modo que la credencial escrita por grim login la encuentra un resolve posterior.
- **Decisiones del build script hechas testeables** (build/embed.rs): el fichero se incluye en build.rs y también en los tests unitarios mediante el atributo de ruta, "so the decisions that the script makes blind (no test harness runs a build script) stay testable"; además define la lista de variables de Cargo que describe al crate contenedor, que deben propagarse al build anidado, y las que no (clippy-driver, sccache, wrappers de compilación, instrumentacion de cobertura).
- **Publicación con SBOM y firmas** (scripts/backfill_release.py): una fila por plataforma con firma, SBOM y digest, y una distincion explícita entre un fallo de paso que no debe leerse como "ya hecho" y una plataforma que simplemente no puede generar SBOM.

## Las tres mejores ideas
1. **No escribir configuración que aparente estar instalada y no haga nada.** Donde un cliente no tiene una superficie honesta para un artefacto, grim lo dice y lo omite. *Por que es buena:* el fallo clasico de los gestores de configuración multiplataforma es el "instalado" fantasma: el fichero se escribe, el cliente lo ignora y el usuario cree que la skill esta activa. Declarar el hueco es más honesto que fingir. *Donde esta:* el principio del README con la matriz de compatibilidad de clientes, y el comando que materializa por cliente.
2. **La asimetria de severidad segun si la operación escribe o borra un secreto.** login es fatal si no puede garantizar a donde va la credencial; logout sigue adelante aunque un fichero no relacionado sea ilegible, porque negarse a borrar deja el secreto ahí justo cuando hay que quitarlo. *Por que es buena:* es un razonamiento de seguridad fino y corto, que evita tanto la fuga como el blocage de la remediacion, y esta escrito con sus límites ("lo que Lenient compra y lo que no"). *Donde esta:* src/command.rs (el enum de tratamiento de configuración global ilegible y el comentario que lo desarrolla).
3. **El informe se construye a partir de los resultados de la operación, nunca de los argumentos.** Cada comando produce un tipo de informe a partir de lo que realmente ocurrio y lo renderiza por la misma capa Printable, con exit codes tipados y un help bare que sale con código 0 para que los llamadores backend tengan una vía de descubrimiento estable. *Por que es buena:* evita la clase de bug en la que la CLI dice "instalado" porque se lo pidieron, aunque la operación fallara; además unifica salida humana y JSON. *Donde esta:* src/api.rs (la regla de los informes), src/app.rs (el despacho post-parseo y el help bare) y src/cli.rs.

Extra: la **lógica del build script escrita en un módulo aparte que los tests pueden importar**, porque no hay arnes que ejecute un build script: es la única forma de que esas decisiones no queden sin probar.

## Qué podría tomar MegaDaemon
- **rust-core/src/skills.rs**: la idea de **materializar el mismo contenido en el formato nativo de cada cliente, con digest y lockfile**, es la evolución natural de lo que ya hace MegaDaemon con las skills. Concreto: en skills.rs, un manifiesto con el contenido canonico y los "perfiles de destino" (Claude Code, Codex, OpenCode, Antigravity, MCP), cada uno con su formato y su hash; el lockfile fija el digest instalado. Ganancia: una sola fuente de verdad y materializacion reproducible por cliente.
- **rust-core/src/skills.rs + rust-core/src/catalogo_vivo.rs**: la idea de **decir "este cliente no tiene superficie para esto" en vez de escribir un fichero cosmetico** encaja con las capacidades de MegaDaemon: si un runtime no soporta un tipo de skill (por ejemplo un gate de alto nivel), hay que omitirlo y decirlo, no volcar un JSON que ese cliente ignore. Concreto: un enum de resultado por destino (instalado, omitido-no-soportado, omitido-conflicto) visible en la UI.
- **rust-core/src/credenciales.rs + rust-core/src/api_registry.rs + rust-core/src/service_identity.rs**: la idea de la **asimetria escribir/borrar** aplica al registro de proveedores de MegaDaemon: si al guardar una credencial no se puede garantizar a que host va a ir, debe fallar; si al borrarla hay un fichero de configuración ilegible, debe continuar y borrar la parte que puede. Concreto: en api_registry.rs, separar los modos de escritura estricta y de borrado tolerante.
- **rust-core/src/self_update.rs + rust-core/src/repo_updates.rs**: la idea del **catálogo con TTL, envolvente de versión, escritura atomica y degradacion offline** es aplicable al cache local de MegaDaemon (agent_digest, catalogo_vivo): sin red, servir lo cacheado en vez de fallar.
- **rust-core/src/lib.rs (build)**: la idea de **extraer la lógica del build script a un módulo testeable** es aplicable a los scripts de compilación que MegaDaemon tenga (si los hay).

**Puerto directo:**

- `src/install.rs` (`install_state`) -> `rust-core/src/skills.rs`.
- `src/command.rs` (`GlobalConfigPolicy`) -> `rust-core/src/config_efectiva.rs`.
- `src/api.rs` (`install_report`) -> `rust-core/src/credenciales.rs`.

## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **Superficie multiplataforma enorme**: cada cliente tiene su formato y sus rutas; el coste de mantenimiento por cliente es alto y recae en quién quiera soportar uno nuevo.
- **El indice propio es un proyecto dentro del proyecto**: un indice, un generador, un sitio y una puerta de contribucion son cuatro piezas más que mantener.
- **Confianza en registros OCI**: el lockfile por digest protege contra la deriva del contenido, pero la fuente sigue siendo un registro externo; habria que añadir firmas y SBOM en el camino de instalación de skills.
- **17 estrellas y push muy reciente**: sin adopción; el valor esta en los tres principios (superficie honesta, asimetria de escritura/borrado, informe desde resultados).
