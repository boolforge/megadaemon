# cayleb-james2008/ergon

- URL: https://github.com/cayleb-james2008/ergon
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 455 files

Plataforma de agentes de personal para empresas, autoalojada por la propia empresa en un solo binario. El empleado habla en ingles corriente y el agente termina el trabajo digital en tiempo real, se conecta a sus aplicaciones, construye herramientas reutilizables y pide un toque en el movil antes de las acciones de riesgo.

## Que es

Ergon da a cada empleado un agente personal aislado, con modo simple (hablar con el ordenador) y modo avanzado (flujos DAG de ramas multiples, vista de grafo de trabajo, programaciones y conectores propios). El binario unico de 12 MiB sustituye a Postgres, Redis y a un cluster de trabajadores. Lo mas interesante para el motor de auto-mejora es el circulo de herramientas: cuando un empleado repite una tarea, su agente escribe y prueba en sandbox una herramienta reutilizable y le envia una tarjeta de propuesta para instalarla o compartirla con la biblioteca de la empresa.

## Stack

- Rust con un nucleo muy reducido de dependencias: serde_json, ureq, rustls, rcgen (certificados generados), webpki-roots, sha2, ring, miniz_oxide (compresion), pdf-extract y libc. La UI se compila dentro del binario con build.rs, que comprime los chunks con gzip, calcula el crc32 y genera la etiqueta ETag, y embebe las skills.
- Frontend React en frontend/ (152 ficheros) con Radix y Base UI, Tailwind, lucide-react, motion y cmdk; el build de Vite tiene un modo standalone que produce un unico HTML.
- evals/ con un runner en Python que levanta una instancia real del binario, encuentra un puerto libre, llama al modelo, genera datos desordenados con semillas y comprueba los resultados.
- evidence/ (82 ficheros) con capturas, costes y despliegue; tests/ (51), docs/ (48).
- MIT.

## Arquitectura

El servidor expone el grafo de trabajo por HTTP y el acceso movil por la ruta de telefono. La memoria de empresa es compartida pero con visibilidad por ambito (companeta, rol y cliente), y cada empleado tiene sus espacios de trabajo aislados.

**src/audit_bundle.rs** es la pieza mas exportable: un **paquete de auditoria a prueba de manipulacion**, exportable y verificable de forma independiente. Combina la cadena de recibos SHA-256 ya verificada, el digest SHA-256 de cada fichero del espacio de trabajo con su numero de revisiones, el digest de la memoria permanente, la configuracion de las rutinas recurrentes y el historial de ejecuciones, y lo serializa en un unico JSON o Markdown con un **hash determinista** y un esquema versionado.

**src/auth.rs** centraliza la autenticacion multiusuario: PBKDF2-HMAC-SHA256 con 120000 iteraciones (con un minimo de 100000), longitud minima y maxima de contrasena, sesiones opacas persistidas con un tiempo de vida por defecto de 12 horas acotado entre 5 minutos y 30 dias, OIDC opcional con descubrimiento, codigo de autorizacion y PKCE, un limite de 256 autorizaciones OIDC pendientes con 10 minutos de vida, y un control de intentos de acceso fallidos (10 en una ventana de 5 minutos), todo con un control de acceso basado en roles centralizado.

**src/backup.rs** hace copia de seguridad automatica de la instancia completa, con verificacion offline, poda por retencion (24 horas por defecto, 14 copias), replicacion externa (carpeta local y S3 con firma SigV4) y una **restauracion atomica verificada**, con manifiesto versionado.

## Las tres mejores ideas

1. **Paquete de auditoria determinista y verificable de forma independiente.** La idea: el estado auditable de la instancia (cadena de recibos, digests de ficheros con su numero de revisiones, digest de memoria, configuracion de rutinas e historial) se exporta como un unico documento con esquema versionado y hash determinista, que cualquiera puede verificar por su cuenta. Por que es buena: convierte la trazabilidad en un artefacto transportable y auditable por un tercero, no en un panel interno que solo el operador ve. Es exactamente el patron que el gate de propiedad intelectual de MegaDaemon exige: prueba de que se hizo y de que se puede comprobar. Donde esta: src/audit_bundle.rs (la combinacion de fuentes, la version de esquema, el hash determinista y la verificacion independiente).

2. **Cadena de recibos con hash para cada accion del agente.** La idea: las acciones que el agente ejecuta y los ficheros que toca se encadenan en recibos con SHA-256, de modo que el paquete de auditoria incluye una cadena que se puede verificar. Por que es buena: es la diferencia entre un registro (un log) y una prueba (una cadena verificable), y es la misma idea que aporta la atestacion de gptme pero con un encadenamiento explicito. Donde esta: src/audit_bundle.rs (la cadena de recibos verificada) y el modulo que la produce.

3. **El agente construye sus propias herramientas y las propone para instalacion.** La idea: cuando el empleado repite una tarea, el agente escribe una herramienta reutilizable, la prueba en sandbox y envia una tarjeta de propuesta; el usuario puede instalarla para si o compartirla con la biblioteca de la empresa. Por que es buena: es un motor de auto-mejora con un bucle cerrado y verificable (la herramienta se prueba antes de proponerse) y con un humano en el bucle de forma natural. Es de las pocas implementaciones reales de auto-mejora con criterios de aceptacion claros. Donde esta: la generacion y las pruebas en sandbox de herramientas, y la tarjeta de propuesta en el flujo de permisos.

## Qué podría tomar MegaDaemon

- El **paquete de auditoria determinista** encaja directamente con rust-core/src/recordings.rs: MegaDaemon ya graba acciones y tiene gates.rs; el salto es exportar un documento con hash determinista y esquema versionado que se pueda verificar fuera del daemon. Eso serviria como evidencia ante el gate de propiedad intelectual.
- El **motor de herramientas propuestas por el propio agente** es la evolucion natural de rust-core/src/agent_mejora.rs y skills.rs: el daemon podria detectar una tarea repetida, generar una skill nueva, probarla en sandbox (sandbox_linux.rs, script_sandbox.rs) y proponerla al usuario antes de activarla. El bucle de propuesta y prueba es lo que falta para que la auto-mejora sea segura.
- Los **limites duros de seguridad con valores minimos y maximos explicitos** (iteraciones de PBKDF2, vida de sesion, longitud de contrasena) son un buen patron para rust-core/src/secretos.rs y argon2.rs: los limites se expresan como constantes con minimo y maximo, no como numeros magicos.

- **Puerto directo:** `src/audit_bundle.rs` (`AUDIT_BUNDLE_SCHEMA`) -> `rust-core/src/recordings.rs`.
- **Puerto directo:** `src/receipts.rs` (`build_chain`) -> `rust-core/src/call_recorder.rs`.
- **Puerto directo:** `src/self_improve.rs` (`ArtifactEvolution`) -> `rust-core/src/evolucion_artefacto.rs`.
- **Puerto aplicado (2026-12-04):** la pieza vive en `rust-core/src/evolucion_artefacto.rs`, con 8 tests propios, en el commit dbf27551. Va en un modulo propio y no en `agent_mejora.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de empresa, no de daemon personal**: multiusuario, multi-rol, con OIDC y ambitos de visibilidad por compania y por cliente. Casi todo eso es fuera del alcance de MegaDaemon, que es monousuario en el movil. Lo transferible es el patron de auditoria y el de herramientas propuestas; el modelo de permisos por rol y cliente, no.
- **Riesgo de los artefactos generados**: el agente escribe herramientas ejecutables y las propone como reutilizables. Sin un sandbox estricto y una revision, es una via de ejecucion de codigo no revisado. El repo lo hace en sandbox y con aprobacion; en MegaDaemon habria que extremarlo, porque el motor de auto-mejora (agent_mejora.rs) ya escribe en el sistema.
- **Criptografia propia de nuevo**: PBKDF2 a mano y comprobaciones de integridad propias. Es razonable para un binario pequeno, pero MegaDaemon ya tiene argon2.rs y cert_vault.rs: no hay que reimplementar criptografia.
- **Madurez**: 0 estrellas, 455 ficheros, ultimo push hace horas. La estructura es profesional y hay evals de verdad, pero sin usuarios que lo validen.
