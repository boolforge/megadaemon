# kosukesaigusa/codex-turnrail

- URL: https://github.com/kosukesaigusa/codex-turnrail
- License: Apache-2.0 | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 8328 files

## Que es
Una app de menú (macOS) para usar **varias cuentas de ChatGPT** con Codex dentro de la app oficial de ChatGPT. Conserva tus conversaciones de Codex al cambiar de cuenta y selecciona la cuenta automáticamente según la carpeta en la que estés trabajando. Es un producto independiente, sin afiliación con OpenAI.

## Stack
Rust en el repositorio (el motor de routing) + una app **Swift** nativa para macOS (el README describe "The Swift app and local account…"). Apple silicon, macOS 14+. Lectura de los logs de sesión de Codex bajo `~/.codex/sessions`; credenciales en el **Keychain de macOS**; store compartido `~/.codex`. La app se distribuye como ZIP (no .dmg) para el usuario.

## Arquitectura
- Motor Rust: **routing por carpeta** (reglas de carpeta que se aplican a subcarpetas), selección de cuenta antes de cada turno, y **un turno activo conserva su cuenta**; los cambios aplican al turno siguiente, incluso al reanudar una tarea interrumpida.
- Cuentas: cada una muestra **uso restante, hora de reset y último uso**. Reautenticación y baja de cuenta en el menú de Cuentas.
- Historial de routing y de peticiones de modelo guardado bajo Application Support, para poder continuar conversaciones tras cambios de cuenta o interrupciones.
- Semántica declarada: ChatGPT sigue con su cuenta original; Turnrail enruta **las peticiones de modelo**; las Apps conectadas, sus subidas y otros servicios siguen usando el sign-in de ChatGPT.

## Las tres mejores ideas
1. **Reglas de carpeta con herencia a subcarpetas y asignación de cuentas permitidas** (motor Rust de routing). *Por qué es buena*: liga la elección de credencial al *contexto de trabajo* (el repo/carpeta), no a un ajuste global. Es la forma correcta de compartir cuentas de forma segura: cada carpeta sólo ve las cuentas que el usuario le ha autorizado. *Dónde*: el módulo de routing del motor Rust.
2. **El turno activo conserva su cuenta; el cambio aplica al siguiente turno** (incluso al reanudar). *Por qué es buena*: evita el clásico bug de "cambié de cuenta a mitad de conversación y el contexto cruzó cuentas". Es un invariante explícito y documentado. *Dónde*: el módulo de routing del motor Rust.
3. **La honestidad sobre el alcance del routing**: el README declara explícitamente que los ficheros referenciados por un ID de servidor pueden ser inaccesibles para la cuenta enrutada, y que sólo se deben combinar cuentas autorizadas para los mismos datos. *Por qué es buena*: el producto dice dónde puede fallar y pone la carga de la configuración segura en el usuario de forma explícita. *Dónde*: la sección "Conversation data" del README y la lógica de asignación por carpeta.

## Qué podría tomar MegaDaemon
- **Routing de credenciales por contexto de proyecto**: si MegaDaemon delega a subagentes con distintas credenciales (cuenta, gateway, modelo), la decisión debería estar ligada al proyecto/carpeta, con una lista explícita de credenciales permitidas por contexto. Punto de integración: el módulo de credenciales/selección de backend del motor de delegación en `rust-core/src/`.
- **Invariante de "el turno activo no cambia de credencial"**: un cambio de backend aplica al turno siguiente. Punto de integración: el estado de sesión en `rust-core/src/`.
- **Separar "identidad de la cuenta" de "permisos de los datos"**: el producto reconoce que enrutar peticiones de modelo no es enrutar *datos* (Apps, subidas, ficheros). Para un daemon con gates, esa distinción es un patrón de gate: "qué credencial" y "con qué ámbito" son dos ejes.

### Puerto directo

**Puerto directo:** `app/Sources/CodexTurnrailCore/AccountRouting.swift` (`AccountRoutingScope`, `DirectoryAccountRule`, `AccountRoutingConfiguration`) -> `rust-core/src/provider_catalog.rs`.
**Puerto directo:** `app/Sources/CodexTurnrailCore/AccountRegistry.swift` (`AccountRegistryState`, `TurnrailAccount`, `AccountRegistryStore`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `app/Sources/CodexTurnrailCore/AccountCredentialStore.swift` (`RouterCredential`) -> `rust-core/src/credenciales.rs`.
**Puerto directo:** `app/Sources/CodexTurnrailCore/AccountResetCredits.swift` (`AccountResetCredits`, `AccountResetCredit`, `ResetType`) -> `rust-core/src/quota_guard.rs`.

## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).