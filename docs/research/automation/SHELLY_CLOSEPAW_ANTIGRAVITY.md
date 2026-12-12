# Automatización Android: SPIC, Shelly, ClosePaw e Integración Antigravity


> **What this is:** The installation of SPIC, Shelly and ClosePaw and the integration with Antigravity.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** The statements are backed by the file and line citations given in the text. Nothing here was re-measured for the documentation reorganization of 2026-12-11.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha:** 2026-12-10 · **Dispositivo:** `SM-G998B` (`p3s`, Android 14 / SDK 34)  
> **Estado:** APKs verificadas e instaladas en espacio de usuario (`VERIFICADO EN DISPOSITIVO`); puente Antigravity implementado y probado.

---

## 1. Aplicaciones instaladas y verificadas (2026-12-10)

| App | Repo GitHub | Versión | Paquete Android | Licencia | SHA-256 del APK instalado | Estado |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **SPIC** | `herzhenr/spic-android` | `v1.4.0` (`7`) | `com.henrikherzig.playintegritychecker` | MIT | `a9b0036ed4b78b486fcd957fc7038d441cd6e896961ffb6b1bccfd7f03b3e471` | `VERIFICADO EN DISPOSITIVO` |
| **Shelly** | `RYOITABASHI/Shelly` | `v8.4.1` (`3015`) | `dev.shelly.terminal` | GPL-3.0 | `db84af9b2ef6f894d38a2d9448093ec391821960c96767eac11e3b221133528e` *(verificado contra `.sha256` oficial)* | `VERIFICADO EN DISPOSITIVO` |
| **ClosePaw** | `imoonkey/closepaw` | `v0.1.0` (`1`) | `ai.closepaw` | Apache-2.0 | `ccf3769cdd3002c3adc08e9a9c1135557851bb75ec9a2637a6d5b779b809e1b5` | `VERIFICADO EN DISPOSITIVO` |

---

## 2. Verificación de Shelly (`v8.4.1`) frente a la documentación

- **Discrepancia resuelta (`VERIFICADO EN FUENTE`):** la última release real en GitHub es **`v8.4.1`** (`766.483.079 B` ≈ `730,9 MiB`, publicada el `2026-11-19`, último push `2026-12-10`).
- **`agy-install` confirmado (`VERIFICADO EN FUENTE`):** el README de Shelly `main` documenta explícitamente `agy-install` (descarga el binario oficial de Android de Antigravity verificando `SHA-512` del manifiesto de Google) y confirma `agy --version` en dispositivo.
- **Sin Termux ni `proot`:** Shelly embebe un emulador de terminal nativo en Kotlin (derivado de Termux) + JNI `forkpty` + `bash`, Python 3, Node.js, Git, `ripgrep`, `sqlite3`, `jq`, servidor MCP opt-in y **hand-off directo a ClosePaw** (`shelly closepaw --wait "<goal>"`).
- **Alineación con la eliminación del entorno duplicado de Antigravity:** una vez probado `agy-install` dentro de `dev.shelly.terminal`, Shelly puede actuar como runtime unificado de terminal/agentes, retirando duplicidades de toolchains sin borrar Termux hasta confirmar que no quedan dependencias activas.

---

## 3. Soporte de Antigravity en ClosePaw (`ai.closepaw`)

### 3.1 Análisis de la arquitectura LLM de ClosePaw (`OBSERVADO EN CÓDIGO`)
Inspección directa de `imoonkey/closepaw` (`doc/main/infra/llm.md`, `LLMClientFactory.kt`, `ChatCompletionClient.kt`, `OtherBaseUrlValidator.kt`, `assets/llm_models.json`):

1. ClosePaw define 5 proveedores en `LLMProvider`: `OPENAI_API`, `OPENAI_CODEX`, `OPENROUTER`, `OTHER` y `LOCAL_LFM`.
2. El proveedor **`OTHER`** usa `ChatCompletionClient` (API estándar OpenAI `/v1/chat/completions` + `/v1/models`, con streaming SSE, visión multimodal y *tool calling*).
3. **Restricción clave detectada en `OtherBaseUrlValidator.kt`:**
   - En builds **release** (`app-release.apk` oficial `v0.1.0`), `OtherBaseUrlValidator` exige **`https://`** sin excepciones.
   - En builds **debug** (`allowDebugHttp = true`), permite **`http://127.0.0.1` / `http://localhost`**.

### 3.2 Dos vías operativas para usar Antigravity / Gemini en ClosePaw

#### Vía 1 — Inmediata con el APK oficial ya instalado (`ai.closepaw v0.1.0`, sin recompilar)
Google ofrece un endpoint **HTTPS oficial compatible con OpenAI** que cumple la política estricta de `OtherBaseUrlValidator.kt`:
- **Provider:** `Other` (API Key)
- **Base URL:** `https://generativelanguage.googleapis.com/v1beta/openai`
- **API Key:** tu clave de Gemini API (almacenada en el `AuthStore` local de ClosePaw, nunca en la URL).
- **Modelos:** `gemini-2.5-pro`, `gemini-2.5-flash` (con soporte de visión y *function calling*).

#### Vía 2 — Puente local Antigravity (`tools/closepaw_agy_bridge.py`) + Parche nativo `LLMProvider.ANTIGRAVITY`
Para usar tu **sesión/OAuth de Antigravity** (`~/.gemini/jetski-standalone-oauth-token` o `GEMINI_API_KEY`) y exponer los modelos de Antigravity con total trazabilidad y control local:
1. Se ha implementado el puente compatible con OpenAI en [`tools/closepaw_agy_bridge.py`](../../../tools/closepaw_agy_bridge.py) (con tests unitarios en [`tools/test_closepaw_agy_bridge.py`](../../../tools/test_closepaw_agy_bridge.py)):
   - Escucha en `127.0.0.1:45160` (evitando los puertos reservados `45157`/`45158` de Antigravity).
   - Implementa `GET /v1/models` y `POST /v1/chat/completions` (modo síncrono y streaming SSE, traduciendo mensajes, imágenes y `tools` OpenAI ↔ Gemini/Antigravity).
   - **Fail-closed:** exige `Authorization: Bearer <token>` local (`CLOSEPAW_AGY_BRIDGE_TOKEN`) y nunca registra tokens ni cabeceras sensibles.
2. En el APK oficial `release`, requiere exponerse vía HTTPS local (o recompilar ClosePaw con el parche nativo documentado en [`closepaw-antigravity-native-patch.md`](closepaw-antigravity-native-patch.md), que añade la pestaña `LLMProvider.ANTIGRAVITY` y habilita `http://127.0.0.1` loopback en `OtherBaseUrlValidator.kt`).

---

## 4. Orden recomendado de puesta en marcha y guardrails de seguridad

1. **ClosePaw (`ai.closepaw`):** abrir la app, completar permisos de Accesibilidad, superposición y exclusión de batería; activar Shizuku si se desea pantalla virtual; configurar `Other` (`https://generativelanguage.googleapis.com/v1beta/openai`) o ChatGPT/OpenRouter.
2. **Shelly (`dev.shelly.terminal`):** abrir Shelly, ejecutar `agy-install` para vincular Antigravity y probar `agy --version`; mantener el servidor MCP apagado hasta configurar reglas explícitas de aprobación.
3. **Puente opcional `termux_shell`:** Termux + `com.termux.api` + Shizuku ya están instalados en el dispositivo; activar el bridge solo si se necesita consola desde la burbuja flotante de ClosePaw.
4. **Guardrails obligatorios:**
   - Ni Shelly ni ClosePaw reciben root por defecto.
   - Mantener bloqueada la automatización sobre apps bancarias, autenticadores y wallets (BBVA, Catastro, Notifica).
   - Exigir aprobación manual en operaciones destructivas o de instalación.
