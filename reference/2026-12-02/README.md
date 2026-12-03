# Material RE del 2026-12-02 (Exynos 2100 / SM-G991B, SM-G998B)

Copia **fiel** de los documentos que el jefe adjuntó (nodo RE cloud-sandbox,
del 2026-11-20).  Cada fichero es **byte a byte** el del adjunto (mismo
sha256): aquí no se reescribe nada del RE.

| Fichero | Qué es | sha16 | bytes |
|---|---|---|---|
| p1_npu_eden.md | Informe P1 — NPU / EDEN (Exynos 2100, s5e9840) | a57c95aedd6efb47 | 11515 |
| p2.md | Informe P2 — TEE / secure world (Exynos 2100) | 9433ae5ae5b84762 | 4833 |
| p3.md | Informe P3 — Boot chain (SBL, bootloader, flags de verificación) | 67a09fcf7bcc128f | 3149 |
| P4_VENDOR_IOCTLS.md | P4 — ioctls propios del vendor Samsung/Exynos 2100 | ad4bbf9fa4ea4c2b | 9187 |
| P5_ROOT_DETECTION.md | P5 — Detección de root: la herramienta que faltaba y lo que mide de verdad | d3fa202dee26e3f9 | 8898 |
| prompt_agente_principal.md | Prompt para el agente principal (S21 Ultra maestro) | cc7cfabeaeadfa60 | 5458 |

## Nota sobre el nombre de P5

El adjunto llegó como "P5_ROOT_DETECTION (1).md" (el sufijo lo pone la descarga
al repetirse).  Las seis copias del adjunto tienen **el mismo sha256**
(d3fa202dee26e3f9): aquí se guarda con el nombre limpio.

## Lo que cada informe encarga al producto

- **P1 (NPU/EDEN)**: el ioctl del NPU y el dispatcher de EDEN (IEpicRequest).
- **P2 (TEE)**: el secure world y lo que se puede observar desde fuera.
- **P3 (boot chain)**: SBL, bootloader y los flags de verificación.
- **P4 (vendor ioctls)**: los ioctls propios del vendor (los que no están en la
  documentación pública).
- **P5 (root detection)**: la herramienta de detección de root y **lo que
  mide de verdad** (no lo que dice el marketing).

Todo esto es material de referencia del RE: no se ejecuta nada de aquí y no
lleva secretos.