# consusindustries/consus-launcher

- URL: https://github.com/consusindustries/consus-launcher
- License: Apache-2.0 | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 76 files

## Que es
Una app de escritorio pequeña (macOS y Windows) que hace de front door para herramientas de IA en entornos corporativos regulados: Claude Desktop, ChatGPT, Claude Code, Codex CLI, Pi, Factory y VS Code. El launcher **no es un gateway ni un agente de enforcement**: escribe la configuración de cada herramienta y la lanza. El portal de la organización (Consus) es quien emite las claves; el gateway es quien decide a qué puede llegar cada clave.

## Stack
Tauri 2 (frontend web + Rust), `src-tauri/`. Escribe configuración en rutas por herramienta: `~/.codex/config.toml`, `~/.claude-consus-gateway/`, `~/.codex-consus-gateway/`, `~/.pi-consus-gateway/`, `~/.factory-consus-gateway/`, `~/.vscode-consus-gateway/`, y `~/Library/Application Support/Claude-3p/configLibrary/`. Keychain del sistema para la clave. macOS y Windows.

## Arquitectura
- `src-tauri/src/` — la app: probablemente `main.rs` (ventana Tauri), `auth.rs` (login contra el portal), `launch.rs` (escritura de config + spawn), `keychain.rs` (almacenamiento de la clave por SO), `tools.rs` (el registro de herramientas soportadas), `clipboard.rs` (el caso especial de VS Code).
- Registro de herramientas: cada entrada declara nombre, "cómo se abre" (app en modo gateway / terminal / ventana propia) y **dónde escribe su configuración**.
- El login es un flujo OIDC/SAML del portal de la organización (Okta, Entra ID, Google Workspace o cualquier OIDC/SAML).

## Las tres mejores ideas
1. **Un perfil separado por herramienta, nunca el perfil del usuario** (`~/.claude-consus-gateway/` en lugar de `~/.claude/`, y así para todas). *Por qué es buena*: la configuración de la herramienta bajo control corporativo no puede contaminar la del usuario, y al revés; además permiterevocar "todo lo corporativo" desinstalando un directorio. *Dónde*: el registro de herramientas en el código del launcher y el módulo que escribe la configuración.
2. **"Sign out significa revocado"**: cerrar sesión en el launcher **revoca la clave en Consus antes** de olvidarla. *Por qué es buena*: si la clave sobreviviera al logout, el "salir" del usuario no sería una garantía. La regla "cerrar sesión = revocar" es la que un usuario espera y la que evita que la appogrotesca se lleve un token válido. *Dónde*: el flujo de auth del launcher.
3. **El caso especial de una herramienta que no puede recibir la clave de otro programa (VS Code)**: el launcher pone la clave en el portapapeles y **limpia el portapapeles dos minutos después**. *Por qué es buena*: reconoce que el patrón ideal (inyección programática) tiene excepciones, y que la excepción tiene que cerrarse con un mecanismo compensatorio explícito y temporizado, en vez deassumption de que "ya está bien". *Dónde*: el comando "Copy key" del launcher.

## Qué podría tomar MegaDaemon
- **Perfiles aislados por subagente**: si MegaDaemon lanza Claude Code / Codex como subagentes, cada uno debería correr con un HOME/config aislado, no el del daemon. Punto de integración: el spawner del motor de delegación en `rust-core/src/`.
- **"Logout = revoke"**: si MegaDaemon emite o almacena credenciales temporales para subagentes o servicios, cerrar sesión debe revocarlas en el origen, no sólo borrarlas localmente.
- **Limpieza temporizada del portapapeles / de los secretos en tránsito**: el patrón "pones el secreto en un sitio efímero y lo limpias con temporizador" es generalizable a los ficheros temporales de `rust-core/src/`.
- **Separar "front door" de "gateway"**: la lección de arquitectura es que el componente de escritorio no debe ser el punto de enforcement. En MegaDaemon, la Web UI y el daemon deben dejar claro cuál decide.

### Puerto directo

**Puerto directo:** `src-tauri/src/keychain.rs` (`get_key`, `set_key`, `delete_key`) -> `rust-core/src/secretos.rs`.
**Puerto directo:** `src-tauri/src/clipboard.rs` (`copy_secret`, `clear_if_unchanged`, `CLEAR_AFTER`) -> `rust-core/src/secretos.rs`.
**Puerto directo:** `src-tauri/src/signin.rs` (`new_verifier`, `challenge_of`, `login_url`, `b64url`) -> `rust-core/src/credenciales.rs`.
**Puerto directo:** `src-tauri/src/tools.rs` (`write_helpers`, `HELPERS`) -> `rust-core/src/provider_catalog.rs`.

## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).