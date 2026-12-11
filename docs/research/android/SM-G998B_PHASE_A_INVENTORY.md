# Fase A — Inventario Sanitizado del Dispositivo (`SM-G998B` / `p3s`)


> **What this is:** The Phase A inventory of the SM-G998B, measured live on the device.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha de captura:** 2026-12-10 (vía `rish`, `uid=2000`, solo lectura; sin números de serie, IMEI ni secretos).  
> **Estado:** `VERIFICADO EN DISPOSITIVO`

---

## 1. Hardware, Firmware y Bootloader

| Campo | Valor medido | Observación técnica |
| :--- | :--- | :--- |
| **Modelo / Codename** | `SM-G998B` / `p3s` (Exynos 2100, `arm64-v8a`) | Confirmado; no confundir con `o1s`/`t2s`/Snapdragon. |
| **Android / SDK / One UI** | Android `14` / SDK `34` / One UI `6.1` (`60100`) | Base stock Samsung `p3sxeea`. |
| **Fingerprint** | `samsung/p3sxeea/p3s:14/UP1A.231005.007/G998BXXSBGXED:user/release-keys` | — |
| **Bootloader / Baseband** | `G998BXXSBGXED` / `G998BXXSBGXED,G998BXXSBGXED` | **Bit de rollback Samsung = `B` (11)**. Subir a firmware `J` (19, p.ej. UN1CA `G998BXXSJHZC2`) es **irreversible** hacia abajo. |
| **Kernel activo** | `Linux 5.4.242-28575149-abG998BXXSBGXED #1 SMP PREEMPT Tue Jun 4 16:06:37 KST 2024 aarch64` | Kernel stock Samsung non-GKI 5.4 (no admite `.ko` LKM de KernelSU-Next 5.10+). |
| **Props AVB reportadas** | `verifiedbootstate=green`, `vbmeta.device_state=locked`, `flash.locked=1` | Valores enmascarados por Magisk/Kitsune en userspace; no implican bootloader cerrado real. |
| **Almacenamiento `/data`** | `225G` total · `181G` usado (`81%`) · **`44G` libres** | Margen suficiente para backups locales y pruebas. |
| **GPU / Driver activo** | `ARM, Mali-G78, OpenGL ES 3.2 v1.r38p1-01bet0-mbs2v41_0.0eb4bfd6f7cca3c2e19e3dd8d7094d82` | **El mod `r38p1` ya está instalado y activo** vía módulo `gpu_driver_9840`. |

---

## 2. Pila Root y Hooking Actual

### 2.1 Binario y gestores instalados

| Componente | Paquete / Ruta | Versión medida | Estado / Hallazgo |
| :--- | :--- | :--- | :--- |
| **Root activo** | `io.github.huskydg.magisk` (`/system/bin/magisk`, `/debug_ramdisk/su -> ./magisk`, `/system/bin/su -> ./magisk`) | `v27.2-kitsune-4` (`27002`) | **Obsoleto / estancado**; deja `su`, `magisk` y 16–20 entradas de mount visibles en namespaces sin privilegios (`denylist=0`). |
| **Gestor KSU residual** | `me.weishu.kernelsu` | Instalado | Sin backend KernelSU activo en el kernel stock 5.4.242. |
| **LSPosed activo** | `org.lsposed.manager` + módulo `zygisk_lsposed` | `v1.10.1 (7115)` (Jing Matrix) | Superado por `JingMatrix/Vector v2.2` (`3080`). |
| **Gestores Xposed redundantes** | `org.meowcat.edxposed.manager`, `org.lsposed.lspatch`, `io.github.revenge.xposed` | Instalados | Superficie de exposición innecesaria; consolidar y retirar tras inventario. |
| **Módulos Xposed instalados** | `io.boolforge.thoriumtoolbarfix` (`v1.2.0`), `com.agy.sysuiopt` (`v0.1.1`), `io.github.lsposed.disableflagsecure` | Activos | `disableflagsecure` duplica al módulo Magisk `flagsecurepatcher r17`. |
| **Diagnóstico integridad** | `com.henrikherzig.playintegritychecker` (`SPIC v1.4.0`), `io.github.vvb2060.magiskdetector` | Instalados | Listos para pruebas reproducibles de señales del sistema. |

### 2.2 Inventario completo de `/data/adb/modules` (27 módulos)

| ID | Estado | Nombre | Versión | Autor | Observación para migración |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `BetterKnownInstalled` | enabled | BetterKnownInstalled (BKI) | `v1.3.3` | `@T3SL4` | Revisar necesidad |
| `XtremeBS` | enabled | Xtreme Battery Saver | `v2.1.4` | `DethByte64` | Revisar impacto en Doze/agentes |
| `abootloop` | enabled | Anti bootloop | `v1.3.4` | `nedorazrab0` | Mantener o equivalente nativo |
| `com.chiller3.msd` | enabled | MSD | `v2.0` | `chenxiaolong` | Mantener si se usa almacenamiento masivo USB |
| `cromite-webview` | enabled | Cromite SystemWebView | `v153.0.8010.37` | `hddq` | Evaluar actualización o WebView de ROM |
| `faina` | enabled | "pm Install" from anywhere | `0.1` | `Kartatz` | Opcional |
| `fdroid-priv-ext` | enabled | F-Droid Privileged Extension | `20260221` | `qianbinbin` | Mantener si se usa F-Droid |
| `fix-settings-logpersist` | enabled | Fix Ajustes: logpersist (SELinux) | `1.0` | `cloud-sandbox` | Revisar en ROM destino |
| `flagsecurepatcher` | enabled | FlagSecurePatcher | `r17` | `j-hc` | **Duplicado** con `io.github.lsposed.disableflagsecure` |
| `gpu_driver_9840` | enabled | Exynos 2100 GPU Driver Update (r38p1) | `r38p1` | `EliteUI` | **Activo** — no reflashear encima |
| `hosts` | enabled | Systemless Hosts | `1.0` | `Magisk` | Compatible con Magisk/KSU |
| `isodrive` | enabled | Isodrive | `2.1` | `Marcel Alexandru Nitan` | Opcional |
| `luckypatcher_apps` | enabled | System Apps (LP) | `1.0` | `Chelpus` | **Alta señal de detección** — auditar retiro |
| `luckypatcher_inapp_zygisk` | enabled | Hook for Inapp (LP) | `12.10.6` | `Chelpus` | **Alta señal de detección** — auditar retiro |
| `luckypatcher_zygisk` | enabled | PMPatchLP | `12.10.6` | `v7878` | **Alta señal de detección** — auditar retiro |
| `megadaemon_csc_recording` | DISABLED | MegaDaemon CSC call recording | `v1.0` | `MegaDaemon` | Deshabilitado |
| `megadaemon_energy` | DISABLED | MegaDaemon Energy Core | `13.4.0` | `MegaDaemon` | Deshabilitado |
| `megadaemon_mitm_sqlite` | DISABLED | MegaDaemon MITM SQLite | `v1` | `MegaDaemon` | Deshabilitado |
| `mm` | enabled | Magisk Manager for Recovery Mode | `2026.02.28` | `VR25 & Rikj000` | Solo Magisk |
| `mmrl_wpd` | enabled | WiFi Password Viewer for MMRL | `5.7.7` | `Der_Googler` | Opcional |
| `playintegrityfix` | enabled | Integrity Box | `37` | `MEOWna` | Reemplazar por `osm0sis/PlayIntegrityFork` auditado |
| `tricky_store` | enabled | Tricky Store | `v1.4.1 (245)` | `5ec1cff` | Actualizado; valorar `TrickyStoreOSS` |
| `yt-morphe` | enabled | YouTube Morphe | `v21.04.223` | `NoName-exe` | **Solapado** con `yt-rvx` |
| `yt-rvx` | enabled | YouTube ReVanced eXtended | `v19.47.53` | `NoName-exe` | **Solapado** con `yt-morphe` |
| `zygisk-assistant` | enabled | Zygisk Assistant | `v2.1.4` | `snake-4` | Sustituir por `ReZygisk` + `TreatWheel`/`NoHello` o `SUSFS` |
| `zygisk-detach` | enabled | zygisk-detach | `v1.23.1` | `j-hc` | Compatible con ReZygisk |
| `zygisk_lsposed` | enabled | Zygisk - LSPosed | `v1.10.1 (7115)` | `Jing Matrix` | Migrar a `JingMatrix/Vector v2.2` |

---

## 3. Aplicaciones Sensibles Inventariadas (Política: Root Denegado por Defecto)

| Aplicación | Paquete | Versión medida | Root permitido |
| :--- | :--- | :--- | :--- |
| **BBVA** | `com.bbva.bbvacontigo` | `14.15.5` (`versionCode=2705567`) | **NO** |
| **Catastro** | `es.gob.catastro` | `2.0.10` (`versionCode=2026020504`) | **NO** |
| **Notifica / Notificaciones JdA** | `com.itsoft.notificacionesjda` | `4.0.3` (`versionCode=43`) | **NO** |

---

## 4. Inventario de Entornos Linux / Agentes y Plan de Deduplicación

| Entorno | Paquete / Ruta | ¿Usa `proot`? | Rol actual | Plan de consolidación |
| :--- | :--- | :--- | :--- | :--- |
| **Antigravity (`com.agy`)** | `/data/user/0/com.agy/files/usr` + `runtime/` | **No** (userspace nativo Android ARM64 Bionic) | IDE/agente actual con `pkg`, Python, Node, Rust/Cargo, `rish` | **Objetivo usuario:** dejar de duplicar toolchains propios y delegar terminal/CLI al runtime canónico (`Shelly` o `Termux`) cuando se migre, retirando primero carpetas huérfanas (`agy_standalone`, `standalone_runtime`, `antigravity-app-probe*`). |
| **Shelly** | `dev.shelly.terminal` (`v8.4.1`, `versionCode=3015`) | **No** (terminal nativa Kotlin + JNI `forkpty`) | Instalado (`2026-12-10`); incluye `bash`, Python 3, Node.js, Git, `agy-install`, MCP y hand-off a ClosePaw | **Candidato a runtime canónico único** tras probar `agy-install` y compatibilidad con Rust/Cargo. |
| **Termux** | `com.termux` + `api` / `boot` / `styling` | No (salvo proot-distro opcional) | Terminal Linux completo + puente `termux_shell` de ClosePaw | Mantener **solo** mientras `ClosePaw termux_shell` o compilaciones Rust/NDK dependan de él; no duplicar herramientas entre Termux y Shelly. |
| **ClosePaw** | `ai.closepaw` (`v0.1.0`, `versionCode=1`) | No | Automatización UI Android (Accessibility + Shizuku virtual display) | Instalado (`2026-12-10`); conectado a Antigravity mediante `tools/closepaw_agy_bridge.py` o endpoint HTTPS Gemini. |
| **Shizuku** | `moe.shizuku.privileged.api` | No | API privilegiada `uid=2000` (`rish`) sin root | Mantener como capa intermedia sin root para `ClosePaw` y diagnósticos. |
