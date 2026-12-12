# Directorio Maestro de Investigación y Referencias — SM-G998B, Root, Automatización y MegaDaemon


> **What this is:** The index of the research dossiers: the master SM-G998B dossier, the root migration, the ROM matrix and the automation bridge.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha de consolidación:** 2026-12-10  
> **Repositorio canónico:** `https://github.com/boolforge/megadaemon`  
> **Política de evidencia (Zero Trust):** Cada afirmación está etiquetada como `VERIFICADO EN DISPOSITIVO`, `VERIFICADO EN FUENTE`, `OBSERVADO EN CÓDIGO`, `DECLARADO POR EL AUTOR`, `NO VERIFICADO` o `BLOQUEADO`. Ningún documento de este directorio autoriza flasheos automáticos de bootloader, recovery, kernel o particiones críticas.

---

## 1. Índice de documentos del dossier (en este repositorio)

| Área | Documento | Contenido |
| :--- | :--- | :--- |
| **Inventario Dispositivo** | [`android/SM-G998B_PHASE_A_INVENTORY.md`](android/SM-G998B_PHASE_A_INVENTORY.md) | Fase A medida en vivo (`SM-G998B`/`p3s`, One UI 6.1 `G998BXXSBGXED`, kernel `5.4.242`, 27 módulos Magisk, GPU Mali `r38p1` activa, deduplicación de runtimes Antigravity/Termux/Shelly). |
| **Root y Hooking** | [`root/MIGRATION_KITSUNE_LSPOSED.md`](root/MIGRATION_KITSUNE_LSPOSED.md) | Plan y matriz ADR para migrar `Kitsune Mask v27.2-kitsune-4` → `KernelSU-Next + SUSFS (FloppyKernel)` o `Magisk v31.1`, sustituir `LSPosed v1.10.1` → `JingMatrix/Vector v2.2` + `ReZygisk v1.0.0`, política de lista blanca estricta, auditoría Zero-Trust de `ANI-RootHiding-AIO` y protocolo `SPIC`. |
| **ROM, Kernel, Recovery y GPU** | [`roms/S21_ULTRA_ROM_RECOVERY_GPU_MATRIX.md`](roms/S21_ULTRA_ROM_RECOVERY_GPU_MATRIX.md) | Matriz Zero-Trust de `UN1CA 3.2.1`, `ColorOS 17 RC10`, `MonsterROM C2`, `LineageOS 24`, `BeyondROM`, `FloppyKernel v1.1.2`, `Fox Recovery R13`, estado real de `Mali r38p1` y checklist de migración a futuras ROMs Android. |
| **Automatización y Agentes** | [`automation/SHELLY_CLOSEPAW_ANTIGRAVITY.md`](automation/SHELLY_CLOSEPAW_ANTIGRAVITY.md) | Instalación verificada (SHA-256) de `SPIC v1.4.0`, `Shelly v8.4.1` (con `agy-install` confirmado) y `ClosePaw v0.1.0`, guardrails de seguridad, soporte inmediato y puente Antigravity (`tools/closepaw_agy_bridge.py`). |
| **Parche nativo ClosePaw** | [`automation/closepaw-antigravity-native-patch.md`](automation/closepaw-antigravity-native-patch.md) | Diseño y diff exacto sobre `imoonkey/closepaw` (`LLMProvider.ANTIGRAVITY`, `OtherBaseUrlValidator`, `LLMClientFactory`, `llm_models.json`) para soporte nativo en compilaciones propias. |
| **Refactorización MegaDaemon** | [`megadaemon/MONOLITH_RESURRECTION_ROADMAP.md`](megadaemon/MONOLITH_RESURRECTION_ROADMAP.md) | Plan de resurrección y refactorización del monolito Rust (`bin/megadaemon-core` 42 MB → `dist/megadaemon-core-arm64` 11 MB ya medido; hoja de ruta <20 MB con contratos, benchmarks y KPIs). |

---

## 2. Directorio clasificado de enlaces de referencia (GitHub y XDA)

### 2.1 MegaDaemon y módulos propios (`boolforge`)

| Proyecto | URL | Estado / Notas |
| :--- | :--- | :--- |
| **MegaDaemon** | `https://github.com/boolforge/megadaemon` | `VERIFICADO EN DISPOSITIVO` — Repo principal (`rust-core` v13.4.0, 21 crates). |
| **Thorium Toolbar Fix** | `https://github.com/boolforge/thorium-toolbar-fix` | `VERIFICADO EN DISPOSITIVO` — v1.2.0 (`JniRawPtr` compatible con Thorium M158). |
| **AGY SystemUI Opt** | `https://github.com/boolforge/agy-systemui-opt` | `VERIFICADO EN DISPOSITIVO` — v0.1.1 (verificado contra `services.jar`/`SystemUI.apk` G998BXXSBGXED). |

### 2.2 Root, Zygisk, Hooking y Verificación de Integridad

| Proyecto | URL | Última release (2026-12-10) | Licencia | Estado |
| :--- | :--- | :--- | :--- | :--- |
| **Magisk (upstream)** | `https://github.com/topjohnwu/Magisk` | `v31.1` (2026-10-25, push 2026-12-10) | GPL-3.0 | `VERIFICADO EN FUENTE` — Candidato Magisk moderno |
| **KernelSU-Next** | `https://github.com/KernelSU-Next/KernelSU-Next` | `v3.4.2` (2026-10-13, push 2026-12-06) | GPL-3.0 | `VERIFICADO EN FUENTE` — En `p3s` (5.4 non-GKI) requiere kernel integrado (`FloppyKernel KSUNext-SUSFS`) |
| **ReZygisk** | `https://github.com/PerformanC/ReZygisk` | `v1.0.0` (2026-05-10, push 2026-12-07) | GPL-3.0 | `VERIFICADO EN FUENTE` — Implementación Zygisk C pura open-source |
| **Vector (JingMatrix LSPosed)** | `https://github.com/JingMatrix/LSPosed` | `v2.2` (`Vector-v2.2-3080-Release.zip`, push 2026-12-07) | GPL-3.0 | `VERIFICADO EN FUENTE` — Sucesor moderno de LSPosed (Android 8.1–17) |
| **SPIC Android** | `https://github.com/herzhenr/spic-android` | `v1.4.0` (`spic-v1.4.0.apk`, 11,2 MB) | MIT | `VERIFICADO EN DISPOSITIVO` — Instalado (`com.henrikherzig.playintegritychecker`) |
| **AROMA-Next Installer** | `https://github.com/Miustone/AROMA-Next-Installer` | `V26.12-RC7` (2026-12-06) | Apache-2.0 | `VERIFICADO EN FUENTE` — Instalador recovery; no aprobado para flasheo |
| **ANI-RootHiding-AIO** | `https://github.com/Miustone/ANI-RootHiding-AIO` | `latest` (2026-12-06, 18 ítems, `SHA-256: 81655beb...`) | No especificada | `VERIFICADO EN FUENTE` — `manifest.json` auditado; no instalar en bloque |
| **Hilo XDA ANI-RootHiding** | `https://xdaforums.com/t/aroma-next-installer-ani-roothiding-aio-modern-root-hiding-suite.4810666/` | — | — | `VERIFICADO EN FUENTE` (referencia) |

### 2.3 ROMs, Kernel, Recovery y GPU (`SM-G998B` / `p3s` / Exynos 2100)

| Proyecto | URL | Release / Tag | Estado |
| :--- | :--- | :--- | :--- |
| **UN1CA** | `https://github.com/salvogiangri/UN1CA` (`target/p3s`) | `3.2.1` (commit `9f8add9`) | `VERIFICADO EN FUENTE` — 1ª candidata a auditoría binaria; ZIP externo pendiente |
| **FloppyKernel Exynos 2100** | `https://github.com/FlopKernel-Series/flop_exynos2100_kernel` | `flop-v1.1.2` (2026-05-30; variantes `KSUNext-SUSFS`, `ReSukiSU-SUSFS`, `Vanilla`) | `VERIFICADO EN FUENTE` — Android 12–16 QPR2 (Linux 5.4.302); no validado para Android 17 |
| **FloppyKernel Compendium** | `https://github.com/FlopKernel-Series/flop_exynos2100-build_compendium` | `flop-v1.1.2` | `VERIFICADO EN FUENTE` — TARs + SHA-256 |
| **ColorOS 17 Port (p3s)** | `https://github.com/malick186/S21-Ultra-5--p3s--Color-OS-17-Port--Experimental` | `rc10` | `VERIFICADO EN FUENTE` — Experimental (`vbmeta_flags: 2`, ZIP no público, no apta uso diario) |
| **MonsterROM C2 (XDA)** | `https://xdaforums.com/t/rom-port-stable-sm-g998b-p3s-monsterrom-based-android-17-one-ui-9-5-galaxy-s21-ultra-5g.4809376/` | C2 | `NO VERIFICADO` — Sin repo/hash público auditado |
| **LineageOS 24.0 p3s (XDA)** | `https://xdaforums.com/t/rom-17-unofficial-p3s-experimental-lineageos-24-0-for-s21-ultra-exynos.4812127/` | Experimental | `NO VERIFICADO` — Reportes de huella/sensores pendientes |
| **Fox Recovery R13 (XDA)** | `https://xdaforums.com/t/recovery-sm-g998b-s21-ultra-fox-recovery-r13-stable-orangefox-r12-0-base.4810384/` | R13 (OrangeFox R12.0 base) | `BLOQUEADO` — Sin hashes/fuente auditados todavía |
| **Exynos 2100 Mali r38p1** | `https://github.com/elitetest1/GpuDriverUpdate_Exynos2100` | `v1.3` (`Exynos2100-GPU-Drivers-v1.zip`, 34 MB) | `VERIFICADO EN DISPOSITIVO` — `gpu_driver_9840` (`r38p1`) **ya está activo** en el dispositivo |
| **Hilo XDA Mali r38p1** | `https://xdaforums.com/t/driver-mod-exynos-2100-mali-gpu-r38p1-vulkan-1-3-update-port.4776736/` | — | `VERIFICADO EN DISPOSITIVO` (driver equivalente ya corriendo) |

### 2.4 Automatización, Terminal y Agentes Android

| Proyecto | URL | Última release (2026-12-10) | Licencia | Estado |
| :--- | :--- | :--- | :--- | :--- |
| **Shelly** | `https://github.com/RYOITABASHI/Shelly` | `v8.4.1` (`Shelly-v8.4.1.apk`, 730,9 MiB, SHA-256 verificado) | GPL-3.0 | `VERIFICADO EN DISPOSITIVO` — Instalado (`dev.shelly.terminal`), incluye `agy-install` y hand-off ClosePaw |
| **ClosePaw** | `https://github.com/imoonkey/closepaw` | `v0.1.0` (`app-release.apk`, 140,2 MiB) | Apache-2.0 | `VERIFICADO EN DISPOSITIVO` — Instalado (`ai.closepaw`) + puente Antigravity en `tools/closepaw_agy_bridge.py` |

### 2.5 Seguridad y Documentación Oficial Android

- Google Account Connections (rotación/revocación OAuth): `https://myaccount.google.com/connections`
- Google Cloud Console Credentials: `https://console.cloud.google.com/apis/credentials`
- Android 16 Platform Docs: `https://developer.android.com/about/versions/16`
- Android Verified Boot (AVB): `https://source.android.com/docs/security/features/verifiedboot`
- AOSP `fs_mgr` / `avb`: `https://android.googlesource.com/platform/system/core/+/refs/heads/main/fs_mgr/` · `https://android.googlesource.com/platform/external/avb/+/refs/heads/main/`
