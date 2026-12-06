# Decisiones de Arquitectura (ADR)

Registro de decisiones de Fichio VE. Cada ADR explica **qué se decidió, por qué y qué se
sacrificó**. No se edita el contenido de una decisión aceptada: si cambia, se agrega un ADR
nuevo que la reemplaza y se actualiza su estado.

| # | Decisión | Estado |
| :--- | :--- | :--- |
| [0001](0001-formato-cifrado-versionado.md) | Formato cifrado versionado con parámetros KDF y AAD | Aceptada |
| [0002](0002-sincronizacion-zip.md) | Sincronización `.zip`: semántica `full`/`inc` y merge | Aceptada |
| [0003](0003-conflictos-notas.md) | Notas clínicas con revisiones *append-only* | Aceptada |
| [0004](0004-pipeline-imagen.md) | Pipeline de imagen clínica (orientación EXIF, metadatos, integridad) | Aceptada (calidad reemplazada por 0011) |
| [0005](0005-camara-android.md) | Captura de cámara Android sin `DCIM` | Aceptada, condicionada al *spike* (CameraX como respaldo, ver 0007) |
| [0006](0006-privacidad-export-auditoria.md) | Modo Privacidad, export en claro y auditoría | Aceptada |
| [0007](0007-captura-webview.md) | `getUserMedia` con overlay en v1.0; modo de calidad en v1.1 | Aceptada |
| [0008](0008-origen-unico-boveda.md) | La bóveda solo se crea en Android; el PC se restaura | Aceptada |
| [0009](0009-retencion-y-borrado.md) | Retención: archivar sin destruir; fotos liberables solo en Android | Aceptada |
| [0010](0010-ingesta-captura-y-archivo.md) | Ingesta: captura en vivo y selector nativo, una sola tubería | Aceptada |
| [0011](0011-presupuesto-almacenamiento.md) | Presupuesto y calidad: 2048 px q88, techo de 2 GB en el teléfono | Aceptada |
| [0012](0012-gestor-informes-escritorio.md) | Gestor de informes separado, solo escritorio, con base cifrada y respaldo propios | Propuesta |
| [0013](0013-captura-android-transporte.md) | Transporte de la captura Android sin archivo temporal: base64 acotado tras reducir a 2048 px | Aceptada |
| [0014](0014-controles-captura-android.md) | Controles de captura Android: lentes, zoom 1×/2×, torch, orientación y disparo estable | Aceptada |
| [0015](0015-argon2-android.md) | Costo de Argon2id en Android: 32 MiB × 2 para bóvedas nuevas | Aceptada |

Estados posibles: **Propuesta** · **Aceptada** · **Reemplazada parcialmente por NNNN** ·
**Reemplazada por NNNN** · **Descartada**.
