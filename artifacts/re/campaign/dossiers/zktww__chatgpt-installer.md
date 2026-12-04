# zktww/chatgpt-installer

- URL: https://github.com/zktww/chatgpt-installer
- License: MIT | Language: Rust (+ TypeScript/React, Tauri) | Stars: 9 | Last push: 2026-12-03
- Size: 46 files (14 `.rs`, 8 `.tsx/`.ts`, 7 `.md`)

## Que es
Instalador de un clic para la app oficial de escritorio de ChatGPT en Windows: descarga el paquete MSIX directamente del CDN oficial de OpenAI (sin Microsoft Store, sin reempaquetar, sin servidores de terceros), lo verifica localmente y lo instala o actualiza conservando la sesión iniciada. Nació de un dolor concreto: la Store bloquea por región, va retrasada y da errores `0x80072EFD`; los "paquetes verdes" de terceros no se pueden autenticar. El público es el usuario final que quiere la app oficial, rápido y sin la tienda de Microsoft.

## Stack
Rust (backend Tauri `src-tauri/`) + React con Fluent UI v9 (front `src/`). Win32 directo: `Get-AuthenticodeSignature`, `IsWow64Process2`, `Add-AppxPackage`, `Add-AppxProvisionedPackage`, `schtasks`. PowerShell invocado como subprocess (`src-tauri/src/ps.rs`). Empaquetado "portable" de un solo fichero (~5,9 MB) y variante con instalador. Publicación en WinGet. CI de releases multi-arquitectura (x64 y ARM64) con `.sha256` por artefacto.

## Arquitectura
Separación estricta entre **capa de comandos** (`src/backend.ts` define `CommandName`, `CommandParams`, `CommandHandlers`, `InstallerBackend`, `connectBackend`) y **implementación** (`src-tauri/src/cmds.rs`: `check_env`, `prepare_download`, `start_download`, `pause_download`, `discard_package`, `verify_package`, `app_info`, `take_resume_action`). Módulos Rust separados por responsabilidad: `download.rs`, `verify.rs`, `install.rs`, `env_check.rs`, `sys.rs`, `errors.rs`, `settings.rs`, `autoupdate.rs`, `ps.rs`, `constants.rs`. La máquina de estados vive en el front (`src/installer.ts`: `InstallerState`, `DownloadState`, `UpdateState`, `Elevation`, `Retry`, `Screen`). Existe además un **backend de demostración** (`src/demo.ts`, `createDemoBackend`, `PACKAGE_SIZE`, `LATEST_VERSION`) que simula la descarga completa para poder probar y enseñar la UI sin backend real.

## Las tres mejores ideas
1. **Reanudación con `If-Range`: nunca pegar trozos de dos versiones.** Al reanudar una descarga parcial se manda `If-Range: <ETag>` con la huella guardada del paquete anterior; si el upstream ya publicó otra versión, el servidor lo indica y el instalador **descarta el parcial y reinicia** en lugar de componer un paquete corrupto. Es la regla "el integrity check se hace en la reanudación, no sólo al final". Dónde vive: `src-tauri/src/download.rs` (`read_etag`, `run_download`, `is_local_stale`).
2. **La versión se deduce de los metadatos HTTP, no de una API.** Al abrir la app se manda un `HEAD` al CDN y se lee la versión que el propio origen escribe en `x-ms-meta-package_version`, con repliegue a `ETag` cuando la cabecera falta. Dónde vive: `src-tauri/src/download.rs` (`head_cdn_info`, `cmp_versions`, `version_compare`) y `src-tauri/src/constants.rs` (`msix_url_for_arch`).
3. **Cuatro verificaciones independientes antes de instalar, y el paquete se parsea a mano.** Se exige: firma Authenticode `Valid`, `Subject` exactamente igual al editor oficial, `Issuer` de la CA de Microsoft (nada de autofirmados) y el `AppxManifest.xml` interno con la identidad y la arquitectura esperadas. La idea: la verificación no delega en un solo servicio de confianza, contrasta cuatro señales que un atacante tendría que falsear todas. Dónde vive: `src-tauri/src/verify.rs` (`verify_package`, `dn_has`, `issuer_cn`, `read_manifest_identity`, `arch_matches_host`).

## Qué podría tomar MegaDaemon
- **Verificación en cuatro pasos para los APK que instala el daemon.** MegaDaemon ya tiene `rust-core/src/apk_inventory.rs`, `apk_deobfuscator.rs`, `signing.rs`, `cert_android.rs` y `cert_vault.rs`. La idea: instalar un APK exige (1) firma válida, (2) subject exacto esperado, (3) cadena de raíz conocida, (4) manifiesto interno coherente con el paquete y la arquitectura declarados; y si cualquiera falla, no se instala. Concreto: `rust-core/src/signing.rs` + `rust-core/src/apk_inventory.rs`.
- **Quoting de shell como módulo con tests, no como concatenación.** `src-tauri/src/ps.rs` (`quote_literal`, `quote_single`, `win_quote_arg`) tiene tests dedicados para espacios, comillas y barra invertida final. MegaDaemon ejecuta comandos en el móvil y en el host (`rust-core/src/persistent_shell.rs`, `adb_tool.rs`): un quoter con *property tests* es barato y evita una familia entera de inyecciones. Concreto: `rust-core/src/persistent_shell.rs` + `rust-core/src/adb_tool.rs`.
- **"La arquitectura física, no la emulada".** `IsWow64Process2` (`src-tauri/src/sys.rs` → `native_arch`) evita el error clásico de tratar un ARM64 emulado como x64. MegaDaemon trabaja con ADB y con binarios de distintos sois: la idea de "preguntar al hardware, no al emulador" aplica al `rust-core/src/movil/` y a `rust-core/src/hw_mapper.rs`. Concreto: `rust-core/src/hw_mapper.rs`.
- **Backend de demostración para la Web UI.** `src/demo.ts` (`createDemoBackend`) permite desarrollar y enseñar la interfaz sin backend. MegaDaemon tiene `rust-core/src/webui.rs` y `web/`: un modo demo con datos falsos expedite el trabajo visual sin tocar el daemon real. Concreto: `rust-core/src/webui.rs`.


**Puerto directo:** `src-tauri/src/verify.rs` (`verify_package`, `dn_has`, `issuer_cn`, `read_manifest_identity`, `arch_matches_host`) -> `rust-core/src/signing.rs` (verificación en cuatro pasos: firma, subject exacto, cadena de raíz, manifiesto interno).

**Puerto directo:** `src-tauri/src/download.rs` (`read_etag`, `is_local_stale`, `cmp_versions`, `head_cdn_info`) -> `rust-core/src/self_update.rs` (reanudación con `If-Range` y comparación de versión por metadatos HTTP).

**Puerto directo:** `src-tauri/src/ps.rs` (`quote_literal`, `quote_single`, `win_quote_arg`) -> `rust-core/src/persistent_shell.rs` (quoter de shell con tests para espacios, comillas y barra final).

**Puerto directo:** `src-tauri/src/sys.rs` (`native_arch`) -> `rust-core/src/hw_mapper.rs` (detección de la arquitectura física y no de la emulada).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). Las constantes de OpenAI son específicas del producto y hay que parametrizarlas al portar.
- **Acoplamiento fuerte a un producto ajeno**: las constantes de verificación (el CN exacto del editor, la URL del CDN, el nombre del paquete `OpenAI.Codex`) son específicas de ChatGPT. Copiar ese patrón exige parametrizar la identidad esperada; si se copia tal cual, es un gate que no protege nada.
- **Es una app de Windows** (Win32, MSIX, UAC, Tauri): la mitad de las ideas no aplica al daemon en Linux/Android tal cual; sólo la lógica de verificación y de reanudación son portables.
- **Superficie de distribución**: el repo publica binarios ejecutables; un gate de propiedad intelectual debe mirar con lupa cualquier artefacto precompilado que entre al repo (no es el caso aquí, pero es el riesgo de la categoría).
- **Seguridad del poder que se instala**: una herramienta que instala software con privilegios debe auditarse más que una app normal; el valor real del repo está en el protocolo de verificación, no en la UI.
