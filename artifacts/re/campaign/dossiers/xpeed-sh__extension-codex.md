# xpeed-sh/extension-codex

- URL: https://github.com/xpeed-sh/extension-codex
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-28
- Size: 47 files

## Que es

Una extension de Codex para **Xpeed**: permite usar Codex con inicio de sesion de ChatGPT
oficial y ofrece herramientas para las sesiones de terminal seleccionadas.
La pieza interesante para un daemon es la politica de restauracion: las conversaciones guardadas
se restauran con su hilo original de proveedor, pero el README es explicito en lo que **no** se
restaura: "los tokens de ambito vivo y las aprobaciones pendientes **nunca** se restauran", y
"las credenciales del proveedor siguen gestionadas por el runtime oficial de Codex".

## Stack

- Rust; version `0.3.5`; `VERSION` y `CHANGELOG.md` en la raiz.
- Extension opcional para Xpeed 0.9.1+; se distribuye en el paquete de la extension.
- Estado persistido en `%APPDATA%/xpeed/extensions/.chat-state/xpeed.codex.json`.
- Sin API key ni instalacion remota de Codex: el runtime oficial de Codex gestiona las
  credenciales.
- Fixtures de prueba separados: `fixtures/mock_provider.rs`.

## Arquitectura

- **Adaptador de proveedor opcional** (`src/main.rs`, `29 KB`): el comentario del
  modulo es "adaptador de proveedor opcional; el ejecutable de Xpeed **no contiene codigo del
  protocolo de Codex**".
- **Herramientas de sesion** (`src/session_tools.rs`): "contrato experimental de
  herramientas dinamicas del app-server"; `MINIMUM_RUNTIME`, `supports_runtime()`,
  `definitions()`, `thread_params()`, con sus tests.
- **Proveedor de simulacion** (`fixtures/mock_provider.rs`): "fixture de prueba, excluido de
  las builds de produccion y de los paquetes de la extension".

## Las tres mejores ideas

1. **La capacidad se anuncia con un MINIMO DE RUNTIME, y se comprueba antes de usarse.**
   `src/session_tools.rs` declara `MINIMUM_RUNTIME` y `supports_runtime()`:
   la herramienta solo se ofrece si el runtime presente cumple el minimo.
   Por que es buena: es la diferencia entre "el comando falla con un error raro" y "el comando
   no aparece porque el entorno no lo soporta". Y evita el fallo silencioso de una integracion
   que parece funcionar pero produce datos incompletos porque le falta una capacidad del
   runtime.
   Donde esta: `src/session_tools.rs`.

2. **El ejecutable principal NO contiene codigo del protocolo: la integracion es una extension
   opcional.**
   `src/main.rs` lo declara: "adaptador de proveedor opcional; el ejecutable de Xpeed no
   contiene codigo del protocolo de Codex". Y los fixtures de prueba estan
   **excluidos de las builds de produccion y de los paquetes**.
   Por que es buena: es la disciplina de "el nucleo no depende de las integraciones". El nucleo
   puede evolucionar sin arrastrar el protocolo de cada proveedor, y la integracion se puede
   actualizar o quitar sola. Ademas, excluir los fixtures del paquete publicado evita
   shipping de codigo de prueba.
   Donde esta: `src/main.rs` y `fixtures/mock_provider.rs`.

3. **Lo que se restaura y lo que no, escrito de forma explicita en el contrato del producto.**
   El README define el limite: se restauran las conversaciones (con su hilo original de
   proveedor al proximo mensaje), el modelo, las preferencias de acceso a tareas y los borradores;
   **no** se restauran los tokens de ambito vivo ni las aprobaciones pendientes; y las
   credenciales las gestiona el runtime oficial.
   Por que es buena: es una politica de seguridad aplicada al estado persistido. Un token de
   ambito o una aprobacion pendiente son **capacidades**, no datos: restaurarlos daria acceso
   que el usuario ya no tiene. Declararlo en el contrato evita que un futuro cambio de
   implementation los reintroduzca por descuido.
   Donde esta: el contrato de restauracion (README) y su implementacion en `src/main.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/acp_sesion_store.rs` y
  `rust-core/src/antigravity_sessions.rs`.**
  La idea de la politica de restauracion. Concreto: el estado de sesion del daemon debe declarar
  que se persiste (conversacion, modelo, preferencias) y que **no** (tokens de ambito vivo,
  aprobaciones pendientes, credenciales). Es la diferencia entre un estado serializable y uno
  que regala capacidades al reiniciar.
  Ganancia: reiniciar el daemon no devuelve permisos revocados.
- **Punto de integracion secundario: `rust-core/src/capability.rs`.**
  La idea del minimo de runtime por capacidad. Concreto: cada capacidad del catalogo declara
  que version o que condicion del runtime necesita, y el dispatcher no ofrece la capacidad si
  no se cumple. Ganancia: se evita el fallo silencioso por capacidad parcial.
- **Tercero: `rust-core/src/mcp_ext.rs` / `rust-core/src/mcp_server.rs`.**
  La idea de la integracion como extension opcional sin codigo de protocolo en el nucleo. Es
  lo que ya hace MegaDaemon con `crates/hooks-payload` y
  `crates/injector-payload`, y conviene hacerlo explicito: el nucleo del daemon no debe
  contener el protocolo de ningun tercero.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/session_tools.rs` (`MINIMUM_RUNTIME, supports_runtime, definitions`) -> `rust-core/src/capability.rs`
- `src/main.rs` (`Input, Pending, Server`) -> `rust-core/src/mcp_ext.rs`
- `fixtures/mock_provider.rs` (`emit, event, main`) -> `rust-core/src/delegate.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 1 estrella, 0 issues, creado el 2026-10-15, con version 0.3.5 y un
  `CHANGELOG`: hay ritmo de trabajo, pero sin comunidad.
- **Dependencia fuerte de terceros:** la extension depende de Xpeed y del runtime oficial de
  Codex, dos cosas que no controlamos. La idea del minimo de runtime es justamente la que
  sobrevive a esa dependencia.
- **Limites del analisis:** se leyeron el README (10 KB) y la superficie publica de 3 ficheros
  Rust de 47 (el muestreo solo detecto 3 con codigo pubico). No se leyeron las implementaciones.
  El comportamiento exacto es NO VERIFICADO.
