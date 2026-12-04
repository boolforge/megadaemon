# MantakaMahir/hanasu

- URL: https://github.com/MantakaMahir/hanasu
- License: MIT | Language: Rust | Stars: 8 | Last push: 2026-12-03
- Size: 51 files

## Que es

Una app de dictado por voz para Windows y Linux, alternativa libre a Wispr Flow. Push-to-talk: hablas, transcribe y el texto acaba en la app que esta enfocada (un chat de editor, un documento, un prompt de IA). Se autentica con una cuenta ChatGPT compatible **via Codex**, o se lleva un endpoint propio compatible con OpenAI para speech-to-text. El repo es pequeno (51 ficheros) y muy bien delimitado: audio, transcripcion, entrega, ajustes, estado, actualizador.

## Stack

- **Rust** (17 .rs) en src/: app.rs (+ app/unix.rs, app/windows.rs), audio.rs, codex.rs, dashboard.rs, delivery.rs (+ unix/delivery.rs, unix/delivery_linux.rs), library.rs, settings.rs, status.rs, transcription.rs, updater.rs.
- **UI**: HTML/CSS/JS plano en ui/ (app.css, app.js, index.html, pill.html), sin framework.
- **Empaquetado**: scripts/package-linux.sh, scripts/package-windows.ps1, scripts/windows-installer.iss (Inno Setup), build.rs.
- **Licencia MIT**: puerto directo a rust-core/src/ permitido con la atribucion y el aviso de licencia en el fichero portado.
- **Docs de diseno**: DESIGN.md, PRODUCT.md, NOTICE.md.
- **Instalacion**: deb x64 y arm64, Setup.exe de Windows y EXE portable; instalador curl con SHA-256.

## Arquitectura

- src/audio.rs         captura (push-to-talk)
- src/transcription.rs  la transcripcion (endpoint propio o via Codex)
- src/codex.rs          la integracion con la cuenta ChatGPT via Codex
- src/delivery.rs       la entrega del texto; unix/delivery.rs y unix/delivery_linux.rs
-                     (la entrega es POR PLATAFORMA, con su propio modulo)
- src/status.rs         el estado (atajo, permisos); unix/status.rs
- src/app.rs            la maquina de estados, con variantes por unix y windows
- src/settings.rs, src/dashboard.rs, src/library.rs, src/updater.rs
- ui/                   la interfaz (pill + panel)

## Las tres mejores ideas

### 1. La entrega del texto como modulo POR PLATAFORMA, separado de la transcripcion

**La idea.** El nucleo (audio, transcripcion) no sabe nada de como se inyecta el texto. Eso lo sabe un modulo aparte (delivery.rs) que tiene **una variante por sistema** (unix/delivery.rs, unix/delivery_linux.rs, y el equivalente en windows.rs). El ajuste global de la app es pues "que se transcribe" y "como se entrega", con la entrega sustituible.

**Por que es buena.** Es el desacoplamiento correcto: la parte dificil (STT) es independiente delerme de la plataforma, y cada plataforma tiene sus rarezas (Wayland vs X11, el accesibilidad de las apps, el atajo global). El nucleo se puede probar entero sin la GUI.

**Donde esta.**
- src/delivery.rs, src/unix/delivery.rs, src/unix/delivery_linux.rs
- src/app/unix.rs y src/app/windows.rs (las diferencias del ciclo de vida de la app)
- src/status.rs y src/unix/status.rs (el estado del atajo y de los permisos, tambien partido)

### 2. La honestidad sobre la integracion no oficial, escrita en el README, no escondida

**La idea.** El README dice, sin rodeos: "The Codex integration is unofficial and uses an undocumented ChatGPT endpoint that may change." Y tambien: "Hanasu has no subscription of its own. Provider costs, compatibility, and limits apply." El sitio web del proyecto (mantakamahir.github.io/hanasu/) es la version oficial del manual.

**Por que es buena.** Es el mismo principio que ya se practica en MegaDaemon (el modulo agent_motor.rs: "un motor caido es un estado, no una respuesta"). **Decir por adelantado que la integracion puede romperse es parte del contrato.** En un mundo de endpoints no documentados (Codex, Antigravity, los gateways de suscripcion), esta honestidad vale mas que la funcionalidad.

**Donde esta.**
- La seccion de apertura del README (las dos frases citadas)
- src/codex.rs (la integracion aislada en su propio modulo, para que el resto no dependa de ella)
- NOTICE.md y THIRD-PARTY-LICENSES.txt

### 3. El informe de licencias de terceros GENERADO en el build, desde un dato

**La idea.** El repo tiene scripts/licenses.toml (los datos) y scripts/licenses.hbs (la plantilla) mas THIRD-PARTY-LICENSES.txt (el resultado). El informe de licencias de terceros es un artefacto **generado**, no escrito a mano.

**Por que es buena.** Los informes de licencias escritos a mano se quedan obsoletos en semanas; uno generado se regenera. Para MegaDaemon, que tiene un problema conocido de push protection y de secretos en el repo, tener el informe de licencias como artefacto de build (y por tanto verificable en CI) cierra una clase entera de problemas legales y de mantenimiento.

**Donde esta.**
- scripts/licenses.toml, scripts/licenses.hbs, THIRD-PARTY-LICENSES.txt
- build.rs (el hook del build)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_voice.rs + rust-core/src/antigravity_endpoint.rs + el build de rust-core.**

1. **La honestidad sobre el endpoint no documentado, como norma explicita.** MegaDaemon tiene antigravity_endpoint.rs y antigravity_gateway.rs, que hablan con un endpoint de un cliente no oficial. Adoptar la regla de hanasu: **la cabecera del modulo (el "doc comment" que MegaDaemon ya usa como convencion) debe declarar explicitamente que el endpoint no es oficial y que puede cambiar**, y el estado del motor debe distinguir "endpoint cambiado" de "fallo de red". Es coherente con agent_motor.rs y con la disciplina de "MEASURED" del proyecto.
2. **La voz como modulo con entrega por plataforma.** agent_voice.rs existe en MegaDaemon. El patron de hanasu (nucleo de voz independiente de la entrega, con una variante por plataforma) evita que la voz quede acoplada a como se inyecta el texto en cada destino. En el caso de MegaDaemon, con destino movil (ADB input text) y destino PC, la entrega por plataforma es exactamente la estructura correcta.
3. **El informe de licencias generado en el build.** scripts/licenses.toml + licenses.hbs es un patron de tres piezas trivial de adoptar: un fichero de datos, una plantilla y un fichero generado que se verifica en CI (que este regenerado y sin cambios). Con el push protection activo en MegaDaemon, tener tambien el informe de licencias al dia como artefacto verificable es coherente. Este patron vive fuera de rust-core/src/ (build.rs + paso de CI que regenera y compara), por eso no aparece en el bloque de puerto directo.

**Extra reutilizable:** la UI como HTML/CSS/JS plano sin framework, con un "pill" flotante y un panel. Para el cockpit de MegaDaemon (que es HTML served por cockpit_server.rs), este es el mismo modelo: cero build de front, cero node, un solo fichero que se sirve. Es la razon por la que el cockpit de MegaDaemon no tiene pipeline de front y sigue siendo desplegable en el movil.

**Puerto directo:**

- `src/delivery.rs` (`delivery`) -> `rust-core/src/agent_voice.rs`.
- `src/unix/delivery_linux.rs` (`delivery_linux`) -> `rust-core/src/agent_voice.rs`.
- `src/codex.rs` (`codex`) -> `rust-core/src/antigravity_endpoint.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **8 stars, sin topics, muy reciente**: repo pequeno y bien acotado, pero sin uso externo que valide el diseno.
- **Windows y Linux de escritorio, no movil Android**: el mecanismo de push-to-talk global, la inyeccion de texto y el atajo global son de escritorio. MegaDaemon corre en Android, donde la voz y la inyeccion de texto tienen otro modelo (accessibility, input method). La idea de separacion es transferible; la mecanica, no.
- **Dependencia de un endpoint no documentado**: la propia app lo declara. Si el endpoint cambia, la app se rompe; es un riesgo asumido, no resuelto.
- **La app declara que sus builds de Windows estan sin firmar** (el README lo dice: "Both Windows downloads are unsigned preview builds"). Para MegaDaemon, cuyo caso es el movil, el paralelismo es con la firma de APKs, no con instaladores de Windows.