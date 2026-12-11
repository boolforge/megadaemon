# Plan de Migración: Kitsune Mask → Root Moderno, LSPosed → Vector y Lista Blanca Estricta


> **What this is:** The migration from Kitsune Mask to Magisk and from LSPosed to Vector, step by step.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** CLAIM: this document is a plan or a description. The parts that were measured are marked as such inside it; everything else is a plan, not a result.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha:** 2026-12-10 · **Dispositivo:** `SM-G998B` (`p3s`, Exynos 2100, Linux `5.4.242` non-GKI, Android 14 / One UI 6.1)  
> **Relacionado:** [`docs/ROOT_OCCLUSION_MAGISK.md`](../../ROOT_OCCLUSION_MAGISK.md) · [`SM-G998B_PHASE_A_INVENTORY.md`](../android/SM-G998B_PHASE_A_INVENTORY.md)

---

## 1. Diagnóstico del estado actual (`VERIFICADO EN DISPOSITIVO`)

1. **Root actual (`v27.2-kitsune-4`):** basado en Magisk Delta/Kitsune (mantenimiento estancado respecto a Magisk `v31.1` y KernelSU-Next `v3.4.2`). En auditorías previas (`ROOT_OCCLUSION_MAGISK.md`) se midió `denylist=0`, dejando `/system/bin/su`, `/debug_ramdisk/su` y 16–20 entradas `magisk` en `/proc/<pid>/mounts` visibles para cualquier app.
2. **Hooking actual:** coexisten `zygisk_lsposed v1.10.1 (7115)` con **cuatro** gestores instalados (`org.lsposed.manager`, `org.lsposed.lspatch`, `org.meowcat.edxposed.manager`, `io.github.revenge.xposed`) más módulos duplicados (`flagsecurepatcher` + `disableflagsecure`) y 3 módulos `luckypatcher_*` que generan ruido masivo en cualquier verificación de integridad del sistema.

---

## 2. Comparativa de arquitectura Root (Migración desde Kitsune Mask)

> **Restricción clave de Exynos 2100 (`p3s`):** el kernel es **Linux 5.4 non-GKI**. Los módulos LKM `.ko` de `KernelSU-Next v3.4.2` exigen GKI `5.10+`. Por tanto, KernelSU-Next en `p3s` **requiere un kernel compilado con KSU-Next + SUSFS integrado** (como `FloppyKernel v1.1.2 KSUNext-SUSFS`).

| Criterio | Opción A: `KernelSU-Next` + `SUSFS` (vía `FloppyKernel`) | Opción B: `topjohnwu/Magisk v31.1` (upstream) | Opción C: `APatch` |
| :--- | :--- | :--- | :--- |
| **Modelo de permisos** | **Allowlist en espacio de kernel por defecto** (`su` inexistente para cualquier UID fuera de la lista blanca) | Allowlist de Superuser en userspace + `Zygisk`/`ReZygisk` + unmount | KernelPatch in-kernel (requiere `CONFIG_KALLSYMS`) |
| **Mantenimiento (2026-12)** | Muy activo (`KernelSU-Next v3.4.2`, push 2026-12-06; `FloppyKernel` con variante `KSUNext-SUSFS`) | Muy activo (`Magisk v31.1`, 64.7k★, push 2026-12-10) | Activo, pero menor adopción en `p3s`/Exynos 2100 |
| **Compatibilidad `p3s` Stock 14** | Requiere flashear `Floppy_v1.1.2-KSUNext-SUSFS-exynos2100` (solo Android 12–16 QPR2) | **Directa sobre kernel stock `5.4.242` y futuras ROMs** (parcheo de `boot.img`/`init_boot.img`) | Dependiente de símbolos del kernel Samsung 5.4 |
| **Integración con `Vector` (LSPosed)** | Excelente vía **`ReZygisk v1.0.0`** | Excelente vía **`ReZygisk v1.0.0`** (desactivando Zygisk interno de Magisk) | Vía `ReZygisk` |
| **Riesgo de migración** | Medio (cambio de kernel + sustitución de ramdisk) | **Bajo** (desinstalar Kitsune → parchear `boot.img` stock con Magisk v31.1) | Medio-Alto |
| **Recomendación** | **Óptima al migrar a ROM moderna Android 15/16 con FloppyKernel** | **Óptima en transición inmediata sin cambiar de kernel** | Descartada salvo necesidad específica |

### Decisión recomendada (en 2 pasos seguros)
1. **Paso inmediato (sobre Android 14 stock actual, mínimo riesgo):** retirar `Kitsune Mask v27.2`, instalar **`topjohnwu/Magisk v31.1`** + **`PerformanC/ReZygisk v1.0.0`** + **`JingMatrix/Vector v2.2`** (desactivando Zygisk integrado de Magisk para usar `ReZygisk` en C puro).
2. **Paso definitivo (junto con la migración a ROM Android 15/16 verificada):** evaluar transición a **`FloppyKernel KSUNext-SUSFS` + `KernelSU-Next` + `ReZygisk` + `Vector`**, logrando aislamiento por allowlist a nivel de kernel (cero exposición de `su`/mounts a apps no autorizadas por diseño).

---

## 3. Sustitución moderna de LSPosed (`LSPosed v1.10.1` → `JingMatrix/Vector v2.2`)

- **Candidato recomendado (`VERIFICADO EN FUENTE`):** [`JingMatrix/LSPosed`](https://github.com/JingMatrix/LSPosed) — renombrado a **Vector** (`Vector-v2.2-3080-Release.zip`, GPL-3.0, 13.5k★, Android 8.1–17).
- **Integración Zygisk:** usar **`PerformanC/ReZygisk v1.0.0`** (C puro, código abierto, compatible tanto con Magisk v31.1 como con KernelSU-Next).
- **Limpieza obligatoria previa/simultánea:**
  1. Desinstalar gestores obsoletos/redundantes: `org.meowcat.edxposed.manager`, `org.lsposed.lspatch`, `io.github.revenge.xposed` y `me.weishu.kernelsu` (mientras no corra KSU).
  2. Eliminar duplicados de módulos: elegir entre `flagsecurepatcher` o `io.github.lsposed.disableflagsecure`; elegir entre `yt-morphe` o `yt-rvx`.
  3. Retirar módulos de alto ruido (`luckypatcher_*`) antes de ejecutar la batería de verificación.
- **Scopes mínimos estrictos en Vector:**
  - `io.boolforge.thoriumtoolbarfix` → **solo** `org.chromium.thorium` (verificado v1.2.0 con Thorium M158).
  - `com.agy.sysuiopt` → **solo** `android` y `com.android.systemui` (verificado v0.1.1).
  - **Prohibido** activar hooks globales o incluir apps bancarias/administración (`com.bbva.bbvacontigo`, `es.gob.catastro`, `com.itsoft.notificacionesjda`) en el ámbito de ningún módulo.

---

## 4. Política de Lista Blanca Estricta de Root y Verificación (`SPIC`)

### 4.1 Principio de mínimo privilegio (Deny-by-Default)
- **Política por defecto:** toda app nueva o existente recibe **DENY** para root y **ningún** hook activo.
- **Lista blanca explícita (ejemplo inicial a mantener versionado):**

| Paquete | Rol | Root | Shizuku | Justificación |
| :--- | :--- | :--- | :--- | :--- |
| `com.topjohnwu.magisk` / KSU Manager | Gestor root | Sí | No | Administración del sistema |
| `com.termux` | Terminal Linux | Condicional (solo tareas admin) | Sí | Diagnóstico y builds locales |
| `dev.shelly.terminal` | Runtime/terminal agentes | **No** (por defecto) | Opcional | Ejecutar tareas sin privilegios root |
| `ai.closepaw` | Agente UI | **No** | Sí (pantalla virtual) | Separación estricta de privilegios |
| `com.bbva.bbvacontigo` | Banca | **PROHIBIDO** | **PROHIBIDO** | App sensible |
| `es.gob.catastro` | Administración pública | **PROHIBIDO** | **PROHIBIDO** | App sensible |
| `com.itsoft.notificacionesjda` | Administración pública | **PROHIBIDO** | **PROHIBIDO** | App sensible |

### 4.2 Límites técnicos y de alcance
- **Realismo técnico:** ninguna configuración en un dispositivo con bootloader desbloqueado garantiza invisibilidad absoluta frente a atestación hardware remota o heurísticas propietarias de terceros. El objetivo de ingeniería defendible es: (1) lista blanca estricta sin fugas de `su`/mounts/props innecesarios, (2) scopes de hooking aislados y (3) verificación reproducible de señales estándar del sistema mediante herramientas de diagnóstico abiertas como **`SPIC`** (`com.henrikherzig.playintegritychecker`, MIT, ya instalado).
- **Frontera de cumplimiento:** no se realizará ingeniería inversa, descompilación ni creación de *bypasses* contra binarios propietarios de terceros (banca o administración pública como BBVA, Catastro o Notifica). Las pruebas se limitan a auditoría del propio sistema (`megadaemon-core rootcheck`, `/proc/self/mounts`, propiedades del sistema y veredictos estándar de Play Integrity con `SPIC`).

---

## 5. Auditoría Zero-Trust de `ANI-RootHiding-AIO` (`VERIFICADO EN FUENTE`)

Se inspeccionó `manifest.json` y `SHA256SUMS.txt` de la release `latest` (`2026-12-06`, `SHA-256: 81655beb661587c74f9477be9e82df8d4475553f41db78ebea7996435ba52399`, 37,6 MB).

**Hallazgo crítico:** `ANI-RootHiding-AIO.zip` es un **meta-paquete de 18 componentes** (14 módulos + 4 APKs), varios de ellos **mutuamente excluyentes o redundantes** (p. ej. incluye *a la vez* `ReZygisk` y `ZygiskNext`, `TreatWheel` y `NoHello`, `TrickyStore` y `TrickyStoreOSS`, `PlayIntegrityFork` y `PlayIntegrityFix`).

**Veredicto Zero-Trust:**
- **NO flashear el AIO en bloque.** Usar su `manifest.json` únicamente como catálogo de versiones aguas arriba y auditar/instalar **de forma individual y desde sus repositorios canónicos** solo la combinación mínima coherente con el backend elegido:
  - Backend Magisk v31.1: `PerformanC/ReZygisk v1.0.0` + `JingMatrix/Vector v2.2` + `PerformanC/Treat-Wheel-Zygisk` (o `NoHello`) + `osm0sis/PlayIntegrityFork` + `TrickyStore`/`TrickyStoreOSS`.
  - Backend KernelSU-Next (`FloppyKernel KSUNext-SUSFS`): añadir `sidex15/susfs4ksu-module` (solo si la versión SUSFS del kernel coincide exactamente).

---

## 6. Gate de Rollback antes de tocar `boot.img`
1. Extraer y respaldar `boot.img` y `vbmeta.img` del firmware exacto `G998BXXSBGXED` (comprobando `SHA-256`).
2. Confirmar acceso a Download Mode / Odin / Heimdall y recovery funcional.
3. Desactivar módulos conflictivos (`luckypatcher_*`, `zygisk_lsposed` antiguo, `zygisk-assistant`) **antes** del cambio de gestor root para evitar bootloops.
4. Validar arranque, `SPIC` (guardando JSON con fecha y nonce), telefonía/datos y apps críticas en cada paso.
