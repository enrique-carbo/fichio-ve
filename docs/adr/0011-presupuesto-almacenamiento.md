# ADR 0011 — Presupuesto de almacenamiento y calidad de imagen

**Estado:** Aceptada · **Fecha:** 2026-12-05 · **Revisión:** 2026-12-05, calidad elevada a 2048 px q88 · Reemplaza §1 de [0004](0004-pipeline-imagen.md)

> **Motivo de la revisión:** al confirmarse que el **escritorio es la base de datos principal** y el
> generador de informes (ADR 0008 §6) —nunca libera medios y tiene espacio—, el costo de almacenar
> una imagen mejor deja de ser un problema. La versión anterior (1600 px q85) se eligió cuando la
> restricción dominante era el espacio del teléfono.

## Contexto

El alcance real quedó aclarado: la app sirve para **tomar algunas fotos clínicas, que no se
mezclen con el carrete del teléfono, sincronizarlas y generar informes básicos**. No es un
archivo de resolución diagnóstica ni la historia clínica oficial.

De ahí salen tres restricciones que el ADR 0004 no contemplaba:

1. **La base no puede crecer sin techo.**
2. **La compresión es un requisito, no un compromiso.**
3. Si alguna vez se necesita más resolución, se resuelve **fuera de la app** con herramientas de
   IA.

El ADR 0004 había fijado 2048 px q92 sobre la premisa de máxima fidelidad clínica. La primera
versión de este ADR bajó a 1600 px q85 al asumir que la restricción era el almacenamiento. Con el
escritorio como base principal, la restricción cambió: se recupera la resolución, con una calidad
razonable, y se mantiene el control por presupuesto en el teléfono.

Una aclaración para no prometer de más: **la captura con `getUserMedia` suele entregar 1920×1080**,
y el pipeline nunca amplía. Subir el techo a 2048 mejora las **fotos importadas** (dermatoscopio,
radiografía, cámara de otro equipo) y las capturas que superen ese tamaño; no inventa detalle en un
frame de 1080p.

## Decisión

### 1. Parámetros de imagen (reemplazan los del ADR 0004)

| Versión | Eje mayor | Formato | Calidad | Tamaño estimado |
| :--- | ---: | :--- | ---: | ---: |
| Clínica | **2048 px** | WebP | **88** | 330-450 KB |
| Miniatura | 320 px | WebP | 70 | 15-25 KB |

**El eje mayor es un techo, no un objetivo: nunca se amplía.** Un original más chico se guarda tal
cual. El orden del pipeline, la orientación EXIF, el descarte de metadatos, la normalización a RGB8 y
la verificación de hash del ADR 0004 **siguen vigentes**.

Presupuesto resultante, con un uso de 5 sesiones por semana y 3 fotos por sesión:

| Configuración | Por año | En 5 años |
| :--- | ---: | ---: |
| **2048 px q88 (vigente)** | **~290 MB** | **~1,4 GB** |
| 1600 px q85 (anterior) | ~160 MB | ~0,8 GB |
| 2560 px q90 | ~500 MB | ~2,5 GB |

Los números son estimaciones, a verificar con fotos clínicas reales en la Fase 3. El presupuesto del
teléfono sube a **2 GB** para absorber el cambio sin obligar a liberar espacio durante el primer año
de uso.

### 2. No se guarda el original

El archivo tal como salió del sensor se descarta. Es una consecuencia deliberada del alcance: la
app es un cuaderno de seguimiento visual, no un archivo de imágenes fuente.

**Advertencia que hay que documentar en `README.md`:** el aumento de resolución con IA *inventa*
detalle que no estaba en la foto. Sirve para presentaciones o para imprimir, no para afirmar
hallazgos diagnósticos que el archivo no contiene. La app no debe presentar imágenes ampliadas
como evidencia.

### 3. La misma calidad en ambos dispositivos

El escritorio no guarda una versión de mayor resolución: archiva el mismo blob cifrado que produjo
el teléfono. Mantener una segunda calidad por dispositivo duplicaría el pipeline y la lógica de
sincronización, y el aumento de resolución se resuelve fuera de la app (§2).

Consecuencia de diseño: **el escritorio es el archivo y el teléfono es la copia de trabajo.** El
teléfono puede liberar fotos para no llenarse; el escritorio las conserva y las devuelve al
restaurar un `.zip` completo.

### 4. Presupuesto y control de crecimiento

- **Presupuesto por defecto: 2 GB**, ajustable por el profesional en la pantalla de
  mantenimiento. Rige el teléfono; en escritorio solo se muestra el uso.
- La app muestra el uso actual sin tecnicismos: "340 MB de fotos, 2,1 MB de datos".
- Aviso no bloqueante al **80%** del presupuesto y sugerencia firme al **100%**.
- La liberación de espacio **se mide por tamaño, nunca por fecha** (ADR 0009 §3): el usuario elige
  cuánto quiere liberar y la app elige las fotos más antiguas de sesiones archivadas.
- **Ninguna purga es automática ni silenciosa.**

### 5. Por qué 2048 px alcanza

- **Impresión:** en un PDF a 12 cm de ancho, 2048 px son ~430 dpi. Por encima de eso no se gana
  nada perceptible en una impresora de consultorio.
- **Comparador:** a pantalla completa en un monitor, 2048 px permiten 3× de zoom sin ampliar.
- **Recorte:** da margen para reencuadrar en el informe sin que se note blando.
- El detalle fino (una lesión puntual) se resuelve con una segunda foto más cerca, que es la
  práctica clínica habitual, no con más píxeles en la misma toma.

## Consecuencias

- **Positivas:** informes con mejor detalle impreso; margen de recorte; las fotos importadas de
  equipos clínicos conservan su resolución útil.
- **Negativas:** ~1,4 GB en 5 años en el teléfono, con liberación periódica; el `.zip` de
  sincronización crece en la misma proporción.
- **Riesgo asumido:** el aumento con IA puede producir detalle falso; queda declarado y limitado a
  uso externo, nunca como función de la app.

## Alternativas descartadas

- **2560 px q90:** ~2,5 GB en 5 años para un margen de impresión que nadie usa.
- **1600 px q85:** la versión anterior; ahorraba espacio en el teléfono, pero con el escritorio como
  base el ahorro ya no era la restricción.
- **Guardar el original comprimido sin pérdida (PNG/WebP *lossless*):** multiplica el tamaño por
  4-8 y contradice el objetivo de compresión.
