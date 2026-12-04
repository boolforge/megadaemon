# Qyrhal/Eunomia

- URL: https://github.com/Qyrhal/Eunomia
- License: MIT | Language: Rust | Stars: 10 | Last push: 2026-12-02
- Size: 740 files (repositorio archivado)

Sistema de memoria para IA con grafo de entidades y recuerdos, agente con llamadas a herramientas y conectores (GitHub, Slack, Linear, Notion, Gmail, Discord, Stripe), construido en Rust sobre SurrealDB. Archivado por el autor.

## Que es

Eunomia es un backend de memoria persistente para agentes: vaults, entidades, recuerdos, recall, fusion de recuerdos, un grafo y una nube vectorial en 3D; un agente que llama a herramientas para escribir en esa memoria; y conectores que traen datos de servicios reales. Se autohospeda y se consume desde cualquier cliente MCP.

## Stack

- backend/ en Rust (247 ficheros): axum, tokio, tower, tower-http, surrealdb (la base de datos, con funciones SurrealQL propias), jsonwebtoken, bcrypt, sha2, rand, chrono, tracing, uuid, async-trait, base64, reqwest, aes-gcm, hmac, hex, utoipa (OpenAPI), opentelemetry y opentelemetry-otlp (trazas), pdf-extract, url.
- frontend/ en Next.js (138 ficheros) con cliente OpenAPI generado y tests Playwright de extremo a extremo.
- backend/fuzz/ con libfuzzer-sys: el backend se somete a fuzzing.
- deploy/ (6) con observabilidad, loadtest/ (6) con k6, scripts/ (21), docs/ (38).
- .impeccable/ con 269 ficheros, que es la carpeta mas grande del repo y no es codigo: es material de revision de diseno y de mocks.
- MIT.

## Arquitectura

El backend se organiza por dominio: auth.rs (autenticacion), authz.rs (autorizacion), cache/ (la memoria: recall y reflect, con envoltorios para herramientas), tools/ (el registro de herramientas MCP), mas los conectores, la ingesta y los trabajos en segundo plano.

**backend/src/auth.rs** define la autenticacion con dos vias que resuelven al mismo usuario: una cookie JWT de navegador o una cabecera de token personal de API. La sesion tiene una vida deslizante (se extiende como mucho una vez por hora) con un limite duro dentro del propio JWT, de modo que aunque se use a diario, un login nuevo la reemite pasado ese techo; y la expiracion del lado servidor es la autoridad, admitiendo tokens antiguos sin ese campo. Es un diseno que evita que una cookie viva para siempre sin obligar a reautenticar cada hora.

**backend/src/authz.rs** es la pieza mejor pensada del repo. Plantea **dos preguntas independientes, contestadas en el mismo sitio**: (1) que puede hacer este rol de vault (una matriz exhaustiva sobre propietario y miembro, aplicada por la funcion de autorizacion), y (2) que puede hacer esta credencial (un token lleva ambitos y una restriccion opcional de vault). El gate coloca al llamante de la peticion en un contexto de tarea, de modo que la autorizacion y las consultas de vault leen al mismo llamante, y un token restringido no puede alcanzar otro vault por ninguna via que pase por ahi. Y el detalle fino: **el tipo de ambito de vault solo puede construirse a traves de la funcion de autorizacion**, de modo que tener ese valor en la mano es la prueba de que la comprobacion se ejecuto.

**backend/src/cache/tools.rs** contiene los envoltorios de recall y reflect para las herramientas, con el detalle de que el rango temporal se coacciona de un array JSON de dos elementos a la tupla que espera la funcion interna, y que cualquier otra longitud es un error 400 en vez de un rango ignorado en silencio.

La documentacion de arquitectura es inusualmente buena: trabajos en segundo plano (cola, leases, workers, lider del planificador y reconciliadores), tenancy (base de control, una base por organizacion, aprovisionamiento y prueba de aislamiento), funciones SurrealQL con lista blanca, errores (codigos estables y formato problem+json), depuracion (identificadores de traza, capsulas de fallo y repeticion) y observabilidad (exportacion OpenTelemetry opcional con perfil SigNoz).

## Las tres mejores ideas

1. **La prueba de la comprobacion es un valor, no una convencion.** La idea: el ambito de vault es un tipo que solo puede construirse a traves de la funcion de autorizacion; por tanto, cualquier codigo que quiera operar sobre un vault debe haber pasado por la comprobacion, porque no puede obtener ese valor de otra forma. Por que es buena: convierte una regla de autorizacion en algo que el verificador de tipos garantiza, en vez de en una convencion que un refactor puede romper en silencio. Es de las pocas ideas del lote con capacidad real de prevenir una clase entera de fallos. Donde esta: backend/src/authz.rs (la construccion del ambito de vault y la funcion de autorizacion como su unico constructor).

2. **Dos preguntas de autorizacion separadas: rol y credencial.** La idea: el rol dice que puede hacer el usuario en ese vault (matriz exhaustiva de propietario y miembro); el ambito de la credencial dice que puede hacer este token (ambitos y restriccion de vault opcional). Son ortogonales y ambas se resuelven en el mismo modulo. Por que es buena: la mayoria de los sistemas confunden las dos y conceden o niegan de mas. Aqui la separacion hace que un token de servicio con ambito minimo no herede los privilegios de su propietario. Donde esta: backend/src/authz.rs (la matriz de permisos, el enum de rol y el ambito de la credencial).

3. **Errores con codigos estables y capsulas de fallo con repeticion.** La idea: la API expone codigos de error estables en un formato problem+json, y el sistema de depuracion trabaja con identificadores de traza, capsulas de fallo (que capturan el contexto minimo para reproducir) y un mecanismo de repeticion. Por que es buena: convierte el fallo en algo que otro agente puede investigar y repetir, en lugar de un log que hay que leer a mano. Es el complemento natural de un motor de auto-mejora. Donde esta: docs/errors.md, docs/debugging.md y la parte correspondiente del backend.

## Qué podría tomar MegaDaemon

- La **prueba de la comprobacion como tipo** es la idea mas potente del lote para `rust-core/src/gates.rs`: en vez de que cada modulo llame a una funcion de gate y confi en que lo hizo, el resultado del gate seria un tipo que solo el gate puede construir, y las operaciones sensibles solo aceptarian ese tipo. `rust-core/src/tool_policy.rs` y `rust-core/src/capability.rs` son los sitios donde ese tipo se usaria.
- La **separacion rol/credencial** aplica a `rust-core/src/secretos.rs` y a `protocol_acp/permisos.rs`: el permiso del agente (rol) y el ambito del token que lo invoca (credencial) son preguntas distintas, y ambas deben resolverse antes de ejecutar.
- El **formato de error estable y la capsula de fallo con repeticion** encaja con `rust-core/src/agent_digest.rs` y con `autorreparacion.rs`: un fallo de una herramienta deberia producir una capsula reproducible que el motor de auto-mejora pueda volver a ejecutar, que es justo lo que falta para que la auto-mejora sea fiable.

- **Puerto directo:** `backend/src/gate.rs` (`classify`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `backend/src/authz.rs` (`require_scope`) -> `rust-core/src/protocol_acp/permisos.rs`.
- **Puerto directo:** `backend/src/capsules.rs` (`redact`) -> `rust-core/src/redact_forma.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Repositorio archivado**: el autor lo cerro. El codigo y la documentacion siguen siendo de referencia (la calidad de docs/ es excepcional), pero no habra mantenimiento ni correcciones de seguridad.
- **Dependencia fuerte de SurrealDB**: el backend usa funciones SurrealQL propias y un modelo de datos especificamente de SurrealDB. MegaDaemon, con SQLite (`rust-core/src/sqlite_mitm.rs`) y ficheros planos (`state_dir.rs`), no puede adoptar la base; las ideas de autorizacion, si.
- **Multitenancy y multi-org**: el modelo de una base por organizacion con aprovisionamiento y prueba de aislamiento es un diseno de servidor multiusuario. MegaDaemon es un daemon monousuario de movil y adoptar esa complejidad seria un error de alcance. La idea atrasable es la de la prueba de aislamiento como test, no la del multi-tenant.
- **10 estrellas y 740 ficheros**: la proporcion de documentacion de arquitectura es mayor que la de codigo, lo cual es una buena noticia para leer y una mala noticia para el mantenimiento: lo que no esta documentado, no esta.
