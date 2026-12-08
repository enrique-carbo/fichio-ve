# PLAN.md — Plan de trabajo de Fichio VE

**Estado:** planificación activa · **Fecha:** 2026-12-05 · **Código:** aún no iniciado

Este documento ordena el trabajo de Fichio VE desde el estado actual (solo documentación)
hasta el MVP. No reemplaza a `SKILL.md` ni a `DESIGN.md`: define **en qué orden**, **con qué
criterio de salida** y **con qué decisión previa** se hace cada cosa.

---

## 1. Reglas del plan

1. **Decisión antes que implementación.** Ninguna regla técnica se codifica sin un ADR que la
   respalde en `docs/adr/`.
2. **Un dueño por tema.** Cada tema vive en un solo documento. Los demás enlazan, no copian.
3. **Criterio de salida explícito.** Cada fase termina con algo verificable, no con "está listo".
4. **La documentación es el contrato.** Mientras no haya código, una ambigüedad en los `.md`
   es un bug del producto.
5. **Roles asimétricos.** Android captura; el escritorio persiste e informa (ADR 0008 §6). Toda
   regla de UI o de backend tiene que decir a qué plataforma aplica.

### 1.1 Mapa de propiedad documental

| Documento | Es dueño de | No debe contener |
| :--- | :--- | :--- |
| `AGENTS.md` | Reglas de trabajo, estructura objetivo, comandos, índice de docs | Especificaciones repetidas |
| `docs/README.md` | Presentación, características, instalación, roadmap | Formatos binarios ni algoritmos |
| `docs/SKILL.md` | Arquitectura y reglas de implementación (cripto, medios, sync) | Detalle UX |
| `docs/DESIGN.md` | Tokens, flujos, estados de UI, ergonomía | Criptografía ni formatos |
| `docs/DATA-FORMAT.md` | Bytes en disco, esquema TS/Rust, versionado, migraciones | UX |
| `docs/THREAT-MODEL.md` | Activos, adversarios, qué se garantiza y qué no | Implementación |
| `docs/TESTING.md` | Qué se prueba, con qué vectores y qué criterio de aceptación | Casos de UI detallados |
| `docs/adr/*` | Decisiones y su justificación histórica | Guías de uso |

---

## 2. Decisiones registradas

| # | Decisión | Estado |
| :--- | :--- | :--- |
| [0001](adr/0001-formato-cifrado-versionado.md) | Formato cifrado con cabecera versionada, parámetros KDF almacenados y AAD | Aceptada |
| [0002](adr/0002-sincronizacion-zip.md) | Semántica real de `full`/`inc`, `deviceId`, estado local `exported` y media faltante | Aceptada |
| [0003](adr/0003-conflictos-notas.md) | Notas con revisiones *append-only* + detección de bifurcación | Aceptada |
| [0004](adr/0004-pipeline-imagen.md) | Pipeline de imagen: orientación EXIF, metadatos, integridad (§1 de calidad reemplazada por 0011) | Aceptada |
| [0005](adr/0005-camara-android.md) | Cámara nativa CameraX como respaldo si `getUserMedia` no alcanza | Aceptada (condicionada al spike) |
| [0006](adr/0006-privacidad-export-auditoria.md) | Export en claro como excepción declarada, Modo Privacidad y auditoría diferida | Aceptada |
| [0007](adr/0007-captura-webview.md) | `getUserMedia` con overlay en v1.0; modo de calidad en v1.1 | Aceptada |
| [0008](adr/0008-origen-unico-boveda.md) | La bóveda solo se crea en Android; el PC se restaura desde `.zip` | Aceptada |
| [0009](adr/0009-retencion-y-borrado.md) | Retención: archivar sin destruir; fotos liberables solo en Android, por tamaño | Aceptada |
| [0010](adr/0010-ingesta-captura-y-archivo.md) | Ingesta: captura en vivo y selector nativo, una sola tubería | Aceptada |
| [0011](adr/0011-presupuesto-almacenamiento.md) | 2048 px q88, presupuesto de 2 GB y ~1,4 GB estimados en 5 años | Aceptada |

> Enmiendas del 2026-12-05: ADR 0001 (`schemaVersion` fuera del AAD), ADR 0002 (`exported` local
> para el `inc`) y ADR 0009 (§3.2: solo se libera lo exportado).

### 2.1 Decisiones menores (no requieren ADR, reversibles)

| Tema | Decisión | Por qué |
| :--- | :--- | :--- |
| Idioma | es-AR con todos los textos en un único archivo (sin framework de i18n) | Traducir después no obliga a tocar componente por componente |
| PDF | *crate* `printpdf` | Control de layout y fuentes embebidas; se valida en Fase 0 |
| Android mínimo | API 26 (Android 8.0) | Cubre casi todo el parque y simplifica pruebas de almacenamiento |
| Escritorio | Selector nativo como camino principal; webcam opcional | Coherente con ADR 0010 |
| Frase BIP-39 | 12 palabras, lista **inglesa** | ASCII, sin acentos y compatible con el estándar; la UI lo explica en español |

---

## 3. Fases

### Fase 0 — Cierre de decisiones y *spike* técnico (**no bloqueante**)

Objetivo: medir las dos incógnitas que pueden cambiar la arquitectura (calidad real de la captura y
rendimiento de Argon2 en Android). **Ninguna de las dos bloquea el MVP:** si la captura no cumple,
v1.0 sale con el selector nativo (ADR 0010) y la captura pasa a v1.1.

- [ ] Revisar las dependencias externas de §5 y cerrar el pendiente de conflicto en sesión
      archivada (ADR 0009 §1).
- [ ] *Spike* de captura Android (ADR 0007): evaluar `getUserMedia` primero, contra los 9
      criterios de la tabla. *Timebox* 3 días en total.
      - [ ] Declarar `android.permission.CAMERA` en el manifiesto generado.
      - [ ] Confirmar `window.isSecureContext` y que `getUserMedia` no está bloqueado.
      - [ ] Leer `track.getSettings().width/height` con `ideal: 4096` y probar
            `ImageCapture.takePhoto()`; si no existe, medir la doble codificación por `<canvas>`.
      - [ ] Comparar nitidez contra la cámara del sistema a 100 % de zoom (carta impresa a 30 cm).
      - [ ] Confirmar cero archivos escritos: `ls` de `DCIM`, `Pictures` y `Android/data/<pkg>`
            antes y después, más consulta a `MediaStore`.
      - [ ] Pico de memoria con 12 MP (`dumpsys meminfo`) y liberación de la cámara al pasar a
            segundo plano.
      - [ ] Medir el transporte base64 de la captura reducida a 2048 px (ADR 0013): tiempo,
            tamaño y memoria.
      - [ ] Probar controles de captura por capacidad (ADR 0014): selector de lentes, zoom 1×/2×,
            torch, tap-to-focus y rotación.
  - Si falla la nitidez (criterio 3) y `ImageCapture` no mejora la toma, se pasa a CameraX
    (ADR 0005, est. 2-3 días).
  - Si falla el criterio 1, 4 o 9, la opción se descarta aunque el resto pase.
- [ ] Medir Argon2id `m=64 MiB, t=3, p=1` en el dispositivo Android más lento del objetivo.
      Si supera ~1 s, bajar `m` y dejar registrado el valor final en ADR 0001.
      - [x] Ajuste inicial para Android: `m=32 MiB, t=2, p=1` (ADR 0015). Falta medirlo en el
            teléfono objetivo.
- [ ] Verificar que el WebView de Android renderiza el comparador a 60 fps con dos imágenes
      de 2048 px (riesgo de memoria y de `ObjectURL`).
- [ ] Validar el *crate* `printpdf` con acentos, ñ y JPEG/WebP embebido (decisión menor en §2.1).

**Salida:** ADR 0001 y 0005 actualizados con números reales; decisión de cámara tomada.

### Fase 1 — Alineación documental ✅ (completada 2026-12-05)

Objetivo cumplido: los documentos dicen lo mismo y lo que dicen es implementable.

| Documento | Estado |
| :--- | :--- |
| `AGENTS.md` | Reescrito: roles asimétricos, índice de documentación, estructura **objetivo**, invariantes con fuente, reglas de código |
| `docs/SKILL.md` | Reescrito: 8 secciones, enlaza a `DATA-FORMAT.md`, sin duplicar bytes ni decisiones |
| `docs/DESIGN.md` | Reescrito: vistas por plataforma, estados de error, "Archivar", liberación por tamaño, selector nativo de archivos (sin `<input>`) |
| `docs/README.md` | Reescrito: roles, requisito de Android, dos fuentes de ingesta, presupuesto real, aviso de export en claro |
| `docs/DATA-FORMAT.md` | **Nuevo**: cabecera, AAD, layouts, `VaultData`, `LocalState`, `.zip`, merge, validación, migraciones |
| `docs/THREAT-MODEL.md` | **Nuevo**: activos, adversarios, garantías, lo que no se garantiza, riesgos aceptados |
| `docs/TESTING.md` | **Nuevo**: 11 pruebas de cripto, 6 de formato, 9 de medios, 12 de sync, 10 de retención, 7 manuales |

**Verificado:** enlaces internos sin roturas, sin referencias a `2048 px`, `q92` ni `notes: string`
fuera de las menciones históricas de los ADRs, y ninguna contradicción entre documentos.

**Pendiente de esta fase, movido al código:** los números de Argon2 y el presupuesto real de
tamaño se confirman en Fase 0/3, no en documentos.

### Fase 2 — Núcleo criptográfico (Rust, sin UI)

Orden estricto, porque todo lo demás depende de esto.

- [x] Cabecera, *parseo* y validación de versión (rechazo explícito de `version > actual`).
- [x] Envoltura/desenvuelta de DEK con contraseña y con frase BIP-39.
- [x] Cifrado/descifrado de bóveda con AAD y nonce nuevo por escritura.
- [x] Escritura atómica (temporal + `fsync` + `rename`) y recuperación ante `.tmp` huérfano.
- [x] `Zeroize` en todas las copias de material de clave (no solo en el `State`).
- [ ] Vectores de prueba en `TESTING.md` verificados.

**Salida:** se puede crear una bóveda en Android, cerrarla, abrirla, restaurarla con las 12
palabras y detectar archivos corruptos o de otra bóveda, todo por tests. En escritorio solo
existe la restauración (ADR 0008). El ciclo completo está cubierto por `tests/vault_cycle.rs`.

### Fase 3 — Pipeline de medios

- [ ] Ingesta por IPC binario desde dos fuentes (captura y selector nativo), con límites de tamaño
      y de megapíxeles (ADR 0010). Una sola función, dos llamadores.
      - [x] Escritorio: `InvokeBody::Raw` y selector nativo por ruta.
      - [x] Android: selector nativo por ruta/`content://`, resuelto con `tauri-plugin-fs`.
      - [x] Android: captura en vivo reducida a 2048 px y transportada como base64 acotado
            (ADR 0013).
- [x] Orientación EXIF aplicada, metadatos descartados, color forzado a RGB8.
- [x] WebP clínico 2048 q88 + miniatura 320 q70, hash SHA-256, deduplicación.
- [x] Verificación de hash al descifrar (integridad + direccionamiento por contenido).
- [ ] Medir tamaño real con 10-15 fotos clínicas y confirmar el presupuesto del ADR 0011.

**Salida:** ida y vuelta foto → blob cifrado → imagen visible sin archivos en claro intermedios.
El pipeline está cubierto con tests sintéticos; la ingesta por IPC y la medición con fotos reales
se cierran al conectar la UI.

### Fase 4 — Modelo de datos y vistas por plataforma

- [x] `VaultData` v1 con revisiones de nota, según `DATA-FORMAT.md`.
- [x] Unlock con estados de error y recuperación con 12 palabras.
- [ ] Vistas por plataforma según `DESIGN.md`: Android (directorio, captura, línea de tiempo
      liviana) y escritorio (directorio, expediente, comparador, informes).
- [ ] Acción "Agregar desde archivo" con selector nativo, en ambas plataformas (ADR 0010).
- [x] Primer inicio en PC: solo "Restaurar desde `.zip`" (ADR 0008). La UI oculta la creación
      en builds de producción y la restauración ya está implementada.
- [x] Directorio (búsqueda por nombre, código, ID externo y etiquetas).
- [x] Asignación de una o varias fotos a un paciente existente o a uno nuevo.
- [x] Varias fotos en una misma sesión, con selección múltiple, deduplicación por hash y visor
      ampliado de la foto clínica.
- [x] Captura múltiple desde una sesión existente en Android, con guardado conjunto al terminar.
- [x] Zona corporal opcional por foto, con mapa anterior/posterior detallado.
- [x] Formulario del perfil profesional (nombre, especialidad y matrícula) para encabezar los
      informes PDF y Markdown.
- [ ] Expediente y línea de tiempo en ambas plataformas; comparador completo solo en escritorio
      y *ghost overlay* en la captura de Android.
      - [x] Expediente mínimo: datos del paciente, sesiones, nota vigente y miniaturas.
      - [x] Evolución clínica *append-only*: cada guardado agrega una revisión con `parentId` y `deviceId`.
      - [x] Historial visible de evoluciones anteriores, con la vigente destacada.
      - [x] Archivar sesiones y filtro “Mostrar archivados”.
      - [ ] Comparador y *ghost overlay*.
- [ ] Captura Android verificada en dispositivo físico: cámara, lentes, zoom, torch, orientación
      y transporte (ADR 0013/0014). La vista y el comando ya están implementados.
- [x] Acción "Archivar" con la aclaración de que se conserva (ADR 0009).
- [x] Filtro "Mostrar archivados".
- [ ] Pantalla de mantenimiento con uso de disco (ADR 0009/0011).
- [ ] "Liberar espacio" por objetivo de tamaño, solo en Android, con vista previa y confirmación;
      solo medios ya exportados (ADR 0009 §3.2).

**Salida:** flujo completo de consultorio en Android, todavía sin sync ni informes.

### Fase 5 — Sincronización `.zip`

- [x] Exportación `full` con `manifest.json`, excluyendo `media/!estado.local` y registrando los
      medios incluidos en `exported`.
- [x] Exportación `inc` usando `exported` para elegir los medios.
- [x] Restauración de un paquete `full` en un equipo sin bóveda: valida, abre con la contraseña
      existente y escribe primero los medios y después los archivos de bóveda.
- [x] Aviso de exportación incompleta cuando faltan fotos locales: informar, no bloquear.
- [x] Validación defensiva del zip (nombres permitidos, sin *zip-slip*, límite de tamaño).
- [x] Verificación de que el paquete pertenece a la misma bóveda (mismo DEK) al restaurar y al
      mergear.
- [x] Merge de registros (ADR 0003) y unión de medios; reporte de conflictos y medios faltantes.
- [x] Resolución de conflictos en UI: elegir una revisión y crear una revisión de merge con
      `mergedFrom`.
- [x] Import en dos etapas: medios primero, `vault.enc` después.

**Salida:** dos dispositivos convergen; un paquete incompleto se detecta en vez de corromper.

### Fase 6 — Informes `.pdf` y `.md` (básicos, solo escritorio)

Alcance deliberadamente acotado: un informe que se imprime o se adjunta, sin editor de plantillas
ni maquetación configurable. Generación únicamente en escritorio (ADR 0006 §1); el *crate* de PDF
no entra en el binario de Android.

- [ ] Plantilla con cabecera del profesional y referencia del paciente.
- [ ] Variante con Modo Privacidad (ver ADR 0006).
- [ ] Imagen individual y comparativa.
- [ ] Saneado de metadatos del PDF y advertencia de exportación en claro.
- [ ] Sesiones archivadas excluidas por defecto (ADR 0009). Sin marcador de "imagen liberada":
      el escritorio nunca libera medios y siempre tiene todas las fotos (ADR 0006 §1).

### Fase 7 — Endurecimiento Android

- [x] Proyecto Android inicializado en `src-tauri/gen/android`, con permiso `CAMERA` y mínimo API 26.
- [x] Workflow de GitHub Actions para compilar un APK de debug `aarch64`.
- [x] CSP estricta en producción y plugin `opener` retirado (webview, ambas plataformas).
- [x] Integración inicial de cámara `getUserMedia` con controles por capacidad (ADR 0013/0014).
- [ ] Validación de cámara en dispositivo físico y matriz de dispositivos.
- [ ] `FLAG_SECURE`, bloqueo al pasar a segundo plano, borrado de material en RAM.
- [ ] Pruebas en la matriz de dispositivos.

### v1.1 (fuera del MVP)

Biometría con Android Keystore · log de auditoría cifrado · **modo de calidad de captura con la
cámara del sistema** (ADR 0007 §3) · sync P2P por Wi-Fi/QR · resolución asistida de conflictos de
nota con texto combinado · **plantillas de informe editables por especialidad** (dermatología general,
dermoscopía, tricoscopía), con clonado de plantillas base, catálogo cifrado y vista previa
(ADR 0012, propuesta).

---

## 4. Riesgos

| Riesgo | Impacto | Mitigación |
| :--- | :--- | :--- |
| Calidad de `getUserMedia` insuficiente (macro/HDR) | Alto | Criterios 2 y 3 del *spike* con *timebox*; respaldo CameraX (ADR 0007/0005) |
| Cámara encendida con la bóveda bloqueada | Alto | Detener tracks en el mismo evento de bloqueo (ADR 0007 §6) |
| Argon2id lento en gama baja | Medio | Parámetros por archivo (ADR 0001) y medición en Fase 0 |
| Fotos importadas ya expuestas antes de entrar | Medio | Advertencia precisa en README; se tratan como entrada no confiable (ADR 0010, THREAT-MODEL §4.9) |
| Pérdida silenciosa de notas por LWW | Alto (clínico) | Revisiones *append-only* (ADR 0003) |
| `inc` mal entendido por el usuario | Medio | Nombre y UI explícitos + detección de medios faltantes |
| Base por encima del presupuesto de 2 GB | Medio | Aviso al 80% y 100%; liberación por tamaño (ADR 0009/0011) |
| Teléfono y escritorio dejan de ser copias idénticas tras liberar | Medio | Liberación local con marca `!estado.local`; aviso en export (ADR 0009) |
| Pérdida de fotos no sincronizadas al perderse el teléfono | Alto | El teléfono es entrada, no respaldo (ADR 0008 §6); aviso de "N fotos sin exportar" en la UI |
| Liberar una foto que nunca salió del teléfono | Alto | La liberación solo ofrece medios con `exported` (ADR 0009 §3.2) |
| Pérdida del escritorio después de liberar en el teléfono | Alto | Advertencia en la herramienta; ofrecer export antes de liberar (ADR 0009) |
| Deriva entre documentos | Medio | Dueño único por tema y revisión en cada fase |
| Sin importación: equipos externos (dermatoscopio, radiografías) no pueden entrar | Medio | Limitación declarada en README; criterio de reapertura medible en ADR 0010 |
| Cumplimiento legal asumido sin asesoría | Alto | `THREAT-MODEL.md` y revisión legal antes de v1.0 |

---

## 5. Decisiones y dependencias externas

**No quedan decisiones de producto abiertas.** Lo que sigue son dependencias que no resuelve el
código.

| # | Dependencia | Impacto | Estado |
| :--- | :--- | :--- | :--- |
| 5.8 | Plazo de conservación de la historia clínica | Alto | Lo define la normativa; la app no lo fija (ADR 0009) |
| 5.9 | Derecho de supresión del paciente | Medio | La app no lo implementa; se resuelve fuera (ADR 0009) |
| 5.10 | Validar el presupuesto de 2 GB con uso real | Bajo | Medir en piloto (ADR 0011) |

### Cerradas

| # | Decisión | Cómo se cerró |
| :--- | :--- | :--- |
| 5.1 | La bóveda solo se crea en Android; el PC se restaura | [ADR 0008](adr/0008-origen-unico-boveda.md) |
| 5.2 | Archivar sin destruir; fotos liberables solo en Android, por tamaño | [ADR 0009](adr/0009-retencion-y-borrado.md) |
| 5.3 | es-AR con textos centralizados | §2.1 |
| 5.4 | `printpdf` | §2.1 |
| 5.5 | API 26 | §2.1 |
| 5.6 | Privacidad desactivable al exportar con constancia | [ADR 0006](adr/0006-privacidad-export-auditoria.md) §4 |
| 5.7 | Dos fuentes de ingesta: captura en vivo y selector nativo | [ADR 0010](adr/0010-ingesta-captura-y-archivo.md) |
| 5.11 | Informes solo en escritorio; Android no los genera | [ADR 0006](adr/0006-privacidad-export-auditoria.md) §1 |
| 5.12 | Las imágenes del escritorio nunca se liberan | [ADR 0009](adr/0009-retencion-y-borrado.md) §3.1 |

Cada decisión se cierra como ADR nuevo, enmienda o decisión menor en §2.1, nunca como cambio
suelto en `SKILL.md`.
