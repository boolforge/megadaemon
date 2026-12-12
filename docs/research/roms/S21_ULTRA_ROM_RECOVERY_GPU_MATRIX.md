# Matriz Zero-Trust: ROMs, Kernel, Recovery y GPU para SM-G998B (`p3s`)


> **What this is:** The zero-trust matrix of the ROMs, the recovery and the GPU of the S21 Ultra.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** CLAIM: this document is a plan or a description. The parts that were measured are marked as such inside it; everything else is a plan, not a result.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha:** 2026-12-10 · **Base instalada verificada:** `G998BXXSBGXED` (Android 14 / One UI 6.1, rollback `B`=11, kernel stock `5.4.242`, GPU Mali `r38p1` activa).  
> **Estado global:** consolidación documental y auditoría parcial; **no autoriza flasheos** hasta completar adquisición de ZIPs, verificación SHA-256 e inspección estática.

---

## 1. Matriz de decisión de ROMs candidatas (`p3s` / Exynos 2100)

| Proyecto | Fuente canónica | Evidencia disponible | Riesgos / Carencias | Veredicto |
| :--- | :--- | :--- | :--- | :--- |
| **UN1CA 3.2.1** | `salvogiangri/UN1CA` (`tag/3.2.1`, commit firmado `9f8add9`, `target/p3s`) | Árbol `p3s`, `config.sh`, `assertions.edify`, `install-end.edify` inspeccionados. MD5 `8044baa950e75064a0f31cd9cbf29ee5`, SHA-1 `316d53cb...`. | ZIP distribuido en Drive/GoFile **sin SHA-256 oficial** ni descarga auditada. Escribe `radio`, `vbmeta` y `bota` (`BL G998BXXSJHZC2`, rollback `J`=19 → **subida irreversible desde `B`=11**). Exige TWRP `afaneh92`. | **1ª candidata a auditoría binaria** (`BLOQUEADO` hasta inspeccionar ZIP) |
| **FloppyKernel v1.1.2** | `FlopKernel-Series/flop_exynos2100_kernel` + `compendium` | `VERIFICADO EN FUENTE` (2026-05-30). Linux `5.4.302`, Clang `22.0.2`, variantes `KSUNext-SUSFS`, `ReSukiSU-SUSFS`, `Vanilla` + TARs con SHA-256. | Soporta Android **12–16 QPR2**. **NO validado para Android 17** sin emparejar ABI/DTB/DTBO/módulos/ramdisk. | **Condicionado a ROM Android 14–16** |
| **ColorOS 17 Port RC10** | `malick186/S21-Ultra-5--p3s--Color-OS-17-Port--Experimental` | Receipt declara 14 particiones, SELinux Enforcing, `handset_install_tested=false`, `vbmeta_flags: 2` (`VERIFICATION_DISABLED`). | ZIP (7,68 GB) no público, certificado completo ausente, AVB desactivado, sin licencia verificada, cámara/VoLTE/VoWiFi/SMS incompletos. | **Experimental — NO apta para uso diario** |
| **MonsterROM C2** | XDA `t/4809376` | Referencias indirectas (donor `S942BXXU5CZJJ`, vendor `p3s`, Floppy `5.4.304`). | Sin repo público ni ZIP/SHA-256 auditado; reportes de lag QHD+, vídeo congelado, BT A2DP, Face Unlock negro y Play Integrity fallando. | **No cualificada** |
| **LineageOS 24.0 (A17)** | XDA `t/4812127` | Hilo experimental no oficial. | Reportes de huella y sensores luz/proximidad rotos; no flashear FloppyKernel 1.1.2 encima sin validar ABI Android 17. | **Experimental** |
| **BeyondROM** | — | Solo mención histórica (`v8.4` / A15 / One UI 7). | Sin fuente ni artefacto verificados. | **Desconocida / sin evaluar** |

---

## 2. Recovery: Fox Recovery R13 vs. Requisitos de ROM

- **Enlace aportado:** `https://xdaforums.com/t/recovery-sm-g998b-s21-ultra-fox-recovery-r13-stable-orangefox-r12-0-base.4810384/`
- **Estado:** `BLOQUEADO` (pendiente de auditoría de código fuente, maintainer, SHA-256 del ZIP/IMG, descifrado FBE en Android 14–16, manejo de `super`/particiones dinámicas, ADB sideload y compatibilidad con `vbmeta`).
- **Restricción crítica detectada:** el instalador de `UN1CA 3.2.1` (`assertions.edify`) comprueba explícitamente la cadena **`afaneh92`** en el recovery TWRP. Cambiar a Fox Recovery R13 sin verificar dicha comprobación abortaría la instalación de UN1CA. Por tanto, **no se declara "el mejor" ni se flashea** hasta elegir ROM y auditar el binario real.

---

## 3. Driver GPU Mali-G78 `r38p1` / Vulkan 1.3

- **Fuente:** `https://github.com/elitetest1/GpuDriverUpdate_Exynos2100` (`v1.3`, `Exynos2100-GPU-Drivers-v1.zip`, 34 MB, push 2026-01-25) · XDA `t/4776736`.
- **Hallazgo real (`VERIFICADO EN DISPOSITIVO`):**
  - El dispositivo **ya tiene instalado y activo** el módulo `/data/adb/modules/gpu_driver_9840` (`Exynos 2100 GPU Driver Update (r38p1)` by `EliteUI`).
  - `dumpsys SurfaceFlinger` confirma en vivo:
    `GLES: ARM, Mali-G78, OpenGL ES 3.2 v1.r38p1-01bet0-mbs2v41_0.0eb4bfd6f7cca3c2e19e3dd8d7094d82`.
- **Acción:** no reflashear encima sobre Android 14 actual. Al migrar a una ROM Android 15/16/17, **re-auditar compatibilidad ABI de blobs vendor y HAL gráfico** antes de volver a habilitar este módulo (los blobs vendor de una ROM más nueva pueden quedar rotos por un módulo de Android 14).

---

## 4. Preparación del sistema para migración limpia a futuras ROMs cocinadas

Para que futuras migraciones de Android sean rápidas, repetibles y seguras:
1. **Separar capas:** mantener intacto un manifiesto de migración que distinga:
   - *Capa firmware/bootloader* (bit de rollback Samsung, `BL`/`CP`/`CSC`, `vbmeta`).
   - *Capa root/hooking* (`Magisk v31.1` o `FloppyKernel KSUNext-SUSFS` + `ReZygisk` + `Vector v2.2`).
   - *Capa módulos propios* (`thorium-toolbar-fix` v1.2.0, `com.agy.sysuiopt` v0.1.1 — verificar firmas DEX en `services.jar`/`SystemUI.apk` tras cada cambio de ROM).
   - *Capa apps y datos* (backup verificado con hash antes de cualquier wipe/upgrade).
2. **Higiene de credenciales (P0):** si se expusieron credenciales OAuth (`application_default_credentials.json`) en sesiones anteriores, revocar y rotar desde `https://myaccount.google.com/connections` y `https://console.cloud.google.com/apis/credentials` antes de descargar paquetes externos (ZIP 5,9 GB de Drive/GoFile) localmente con verificación SHA-256.
3. **Gates obligatorios (Go/No-Go):** paquete identificado + SHA-256 calculado + scripts `edify`/`customize.sh` inspeccionados sin ejecutar + backup completo + rollback de `boot`/`vbmeta`/`recovery` probado.
