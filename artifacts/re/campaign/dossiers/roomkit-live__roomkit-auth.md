# roomkit-live/roomkit-auth

- URL: https://github.com/roomkit-live/roomkit-auth
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-02
- Size: 60 files

## Que es
Una librería Rust que implementa **"Sign in with ChatGPT"** (y "Sign in with Google") para aplicaciones que corren en la máquina del usuario. La persona aprueba la aplicación en su navegador y la aplicación obtiene un token de acceso para la API de Responses de OpenAI que consume su plan de ChatGPT — sin API key ni client secret, y **sin acceso a sus conversaciones**. La librería se ocupa de las partes fáciles de equivocar: registrar la aplicación, verificar quién firmó, almacenar credenciales con seguridad, renovar tokens y revocarlos.

## Stack
Rust puro (MSRV 1.92), con Tokio. Dependencias mínimas a propósito: firma de aserciones con **ring** en lugar de `jsonwebtoken` y sin compilador C. Features: `google-cloud` (identidades de servidor), `microsoft_entra` (`src/microsoft_entra/`). `src/`: `signin.rs`, `signin/exchange.rs`, `callback.rs`, `loopback.rs`, `store.rs`, `secret.rs`, `pace.rs`, `tls.rs`, `http.rs`, `remote.rs`, `google.rs`, `google/signin.rs`, `google_cloud/` (`adc.rs`, `borrowed.rs`, `environment.rs`, `json.rs`, `key.rs`, `metadata.rs`, `token.rs`, `user.rs`), `python_json.rs`, `error.rs`, `lib.rs`. Tests en `src/tests/` (`google.rs`, `remote.rs`), `src/google_cloud/tests.rs`, `src/microsoft_entra/tests.rs`.

## Arquitectura
- `src/signin.rs` + `src/signin/exchange.rs` — el flujo de sign-in y el intercambio del código por tokens; `src/callback.rs` — el servidor de callback de loopback; `src/loopback.rs` — la escuchas local.
- `src/store.rs` — almacenamiento de credenciales; `src/secret.rs` — el envoltorio de secretos.
- `src/google.rs` + `src/google/signin.rs` — el ciclo de cuentas de Google (PKCE, `Google::accounts`, `Google::access_token`, `Google::sign_out`) con almacenamiento **separado** del de ChatGPT.
- `src/google_cloud/` — identidades de servidor: `GoogleCloud::service_account`, `GoogleCloud::application_default` (ADC), `borrowing(email)`, `access_token()`; con `metadata.rs` para el servidor de metadatos de GCP. Firma de la aserción con `ring`.
- `src/pace.rs` — **pace**: probablemente ritmo de peticiones al endpoint de token, para no ser bloqueado.
- `src/remote.rs` — sign-in remoto (por `devices``: el código se muestra en otro dispositivo).
- `src/python_json.rs` — un lector de JSON en Rust puro, sin dependencias, para no arrastrar `serde_json` donde no hace falta.

## Las tres mejores ideas
1. **La app no obtiene acceso a las conversaciones, sólo a la API** (el README lo garantiza explícitamente: "your application gets no access to their ChatGPT conversations"). *Por qué es buena*: el alcance del permiso se define en el contrato del token, no en la confianza en la app. Para MegaDaemon, la regla análoga es que el token de un subagente tenga un *scope* declarado y verificable. *Dónde*: la definición del flujo en `src/signin.rs`/`src/signin/exchange.rs`.
2. **Google con almacenamiento privado separado del de ChatGPT** (`src/google.rs`, `src/google/signin.rs`): `Google::sign_in`, `SignIn::remote`, `Google::accounts`, `Google::access_token`, `Google::sign_out`, y "separate private storage from ChatGPT". *Por qué es buena*: dos proveedores de identidad en el mismo binario con el mismo store es una fuga cruzada. Punto de integración: `src/google.rs` y `src/store.rs`.
3. **Implementar un cliente nativo sin `jsonwebtoken` ni compilador C, firmando con `ring`** (`src/google_cloud/key.rs`, `src/google_cloud/token.rs`). La aserción se firma con `ring` y el token se guarda "hasta shortly before it expires" (con margen de refresco). *Por qué es buena*: dependencias mínimas =Fewer problemas de cross-compilación y de supply chain, algo muy relevante para un daemon que se distribuye a muchos hosts. Y el margen de renovación evita un 401 en producción. *Dónde*: `src/google_cloud/token.rs`, `src/google_cloud/key.rs`.

## Qué podría tomar MegaDaemon
- **Scope de token declarado y verificable**: si MegaDaemon emite credenciales a subagentes o a hosts remotos, el token debería llevar un ámbito explícito (qué proyectos, qué herramientas) y el receptor debería poder verificarlo. Punto de integración: el módulo de credenciales de `rust-core/src/`.
- **Almacenamiento de secretos separado por proveedor**: si MegaDaemon admite Claude, OpenAI, Gemini y credenciales de empresa, cada uno en su store, sin cruce. Punto de integración: `rust-core/src/` — el módulo de secretos.
- **Margen de renovación**: renovar antes de expirar y no en el momento exacto, para que un fallo de red no provoque un 401 en mitad de un turno de agente.
- **Dependencias mínimas en el binario distribuido**: criterio de selección de crates para el daemon que se despliega en muchos hosts.
- **Sign-in remoto (`SignIn::remote`)**: un flujo de autorización donde el código se muestra en otro dispositivo (el móvil) — útil para una Web UI de MegaDaemon accesible desde el teléfono.

### Puerto directo

**Puerto directo:** `src/store.rs` (`Store`, `Record`, `check_file`, `MAX_ACCOUNTS`) -> `rust-core/src/secretos.rs`.
**Puerto directo:** `src/secret.rs` (`Secret`, `expose_secret`) -> `rust-core/src/secretos.rs`.
**Puerto directo:** `src/google_cloud/token.rs` (`Granted`, `jittered`, `PASSING_STATUSES`) -> `rust-core/src/provider_retry.rs`.
**Puerto directo:** `src/pace.rs` (`Pace`, `Wait`, `Clock`) -> `rust-core/src/quota_guard.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).