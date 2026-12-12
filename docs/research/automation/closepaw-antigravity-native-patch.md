# Parche Nativo `LLMProvider.ANTIGRAVITY` para `imoonkey/closepaw`


> **What this is:** The native patch of ClosePaw for Antigravity.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** The statements are backed by the file and line citations given in the text. Nothing here was re-measured for the documentation reorganization of 2026-12-11.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Base auditada:** `https://github.com/imoonkey/closepaw` (rama `main`, `v0.1.0`, Apache-2.0).  
> **Nota de compilación:** El dispositivo `SM-G998B` no dispone de Gradle/Android SDK completos en local para compilar el APK Compose + LiquidAI Leap SDK (140 MB); este parche está listo para aplicarse en un fork de `imoonkey/closepaw` y compilarse mediante GitHub Actions CI.

---

## 1. Resumen de cambios necesarios en `imoonkey/closepaw`

| Fichero | Cambio | Motivo |
| :--- | :--- | :--- |
| `app/src/main/kotlin/ai/closepaw/llm/ModelCatalog.kt` | Añadir `ANTIGRAVITY(AuthMode.ApiKey)` a `enum class LLMProvider` | Permite enrutamiento limpio y sección propia en UI sin romper `OTHER`. |
| `app/src/main/kotlin/ai/closepaw/llm/OtherBaseUrlValidator.kt` | Permitir `http://127.0.0.1` y `http://localhost` también en builds `release` (solo loopback local) | Permite conectar al puente local `tools/closepaw_agy_bridge.py` (`http://127.0.0.1:45160/v1`) sin certificados autofirmados. |
| `app/src/main/res/xml/network_security_config.xml` | Declarar `<domain-config cleartextTrafficPermitted="true">` exclusivo para `127.0.0.1` y `localhost` | Android bloquea HTTP en claro por defecto en API 31+ salvo loopback declarado. |
| `app/src/main/kotlin/ai/closepaw/llm/LLMClientFactory.kt` | Enrutar `LLMProvider.ANTIGRAVITY` a `ChatCompletionClient` con `baseUrl` por defecto `http://127.0.0.1:45160/v1` (o override a `https://generativelanguage.googleapis.com/v1beta/openai`) | Reutiliza el streaming SSE, *tool calling*, visión y `CloudLlmRetry` ya probados en `ChatCompletionClient`. |
| `app/src/main/assets/llm_models.json` | Añadir entradas de catálogo `antigravity-gemini-2.5-pro` y `antigravity-gemini-2.5-flash` | Selección directa en el `ModelPicker`. |

---

## 2. Parche de referencia (Kotlin + XML + JSON)

### 2.1 `OtherBaseUrlValidator.kt` (permitir loopback local seguro)

```kotlin
// Sustituir el bloque `if (scheme == "http")` en OtherBaseUrlValidator.kt:
if (scheme == "http") {
    val isLoopback = host.lowercase() in setOf("localhost", "127.0.0.1")
    val isAllowedDebug = allowDebugHttp && host.lowercase() in DEBUG_HTTP_HOSTS
    if (!isLoopback && !isAllowedDebug) {
        return Result.failure(
            IllegalArgumentException(
                "http is allowed only for localhost / 127.0.0.1 loopback bridges"
            )
        )
    }
}
```

### 2.2 `network_security_config.xml`

```xml
<?xml version="1.0" encoding="utf-8"?>
<network-security-config>
    <base-config cleartextTrafficPermitted="false" />
    <domain-config cleartextTrafficPermitted="true">
        <domain includeSubdomains="false">127.0.0.1</domain>
        <domain includeSubdomains="false">localhost</domain>
    </domain-config>
</network-security-config>
```

### 2.3 `LLMClientFactory.kt` (enrutamiento `ANTIGRAVITY`)

```kotlin
LLMProvider.ANTIGRAVITY -> {
    val key = store?.requireApiKey(LLMProvider.ANTIGRAVITY)
        ?: throw MissingCredential(LLMProvider.ANTIGRAVITY)
    val baseUrl = baseUrlOverrides[LLMProvider.ANTIGRAVITY]
        ?: entry.baseUrl
        ?: "http://127.0.0.1:45160/v1"
    ChatCompletionClient(apiKey = key, baseUrl = baseUrl)
}
```

### 2.4 `assets/llm_models.json` (entradas nuevas)

```json
  "antigravity-gemini-2.5-pro": {
    "display_name": "Antigravity · Gemini 2.5 Pro",
    "provider": "ANTIGRAVITY",
    "api": "chat",
    "model_id": "gemini-2.5-pro",
    "base_url": "http://127.0.0.1:45160/v1",
    "context_window": 1000000
  },
  "antigravity-gemini-2.5-flash": {
    "display_name": "Antigravity · Gemini 2.5 Flash",
    "provider": "ANTIGRAVITY",
    "api": "chat",
    "model_id": "gemini-2.5-flash",
    "base_url": "http://127.0.0.1:45160/v1",
    "context_window": 1000000
  }
```

---

## 3. Verificación requerida al compilar el fork
1. Ejecutar `./gradlew testDebugUnitTest` (incluyendo tests de `OtherBaseUrlValidatorTest`, `LLMClientFactoryTest` y `ModelCatalogTest`).
2. Comprobar que `http://example.com` sigue rechazado y solo `http://127.0.0.1` / `http://localhost` (sin credenciales/query/fragmento) pasan.
3. Arrancar `python3 tools/closepaw_agy_bridge.py` y validar flujo completo `ModelDiscovery` (`/v1/models`) + chat con streaming y *tool call* desde ClosePaw.
