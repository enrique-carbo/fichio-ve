# ADR 0004 — Pipeline de imagen clínica

**Estado:** Aceptada — §1 reemplazada por [0011](0011-presupuesto-almacenamiento.md) · **Fecha:** 2026-12-05

> **Nota:** la tabla de §1 quedó reemplazada por el ADR 0011 (2048 px / q88) al aclararse el
> alcance del producto. Sigue vigente todo el resto: orden del pipeline, orientación EXIF antes
> de descartar metadatos, pérdida asumida del perfil ICC, metadatos descartados y verificación de
> hash al descifrar.

## Contexto

`DESIGN.md` justifica la paleta neutra por "fidelidad cromática clínica", pero `SKILL.md`
convierte cada foto a **WebP 88%** y descarta metadatos. Es una pérdida de calidad y de
información de color real. Además, al descartar EXIF sin aplicar antes la orientación, las fotos
pueden quedar rotadas: es el bug más probable del pipeline tal como está escrito.

## Decisión

### 1. Parámetros (superados por el ADR 0011)

| Versión | Eje mayor | Formato | Calidad |
| :--- | ---: | :--- | :--- |
| Clínica | 2048 px | WebP | **92** |
| Miniatura | 320 px | WebP | 70 |

88 → 92 sube el detalle en piel y mucosas con un aumento de tamaño moderado (del orden de
15-30% sobre 88, a verificar con fotos reales antes de fijar el número).

### 2. Orden del procesamiento

1. Validar tamaño: rechazar entradas > 40 MB o > 50 MP.
2. Decodificar.
3. **Aplicar orientación EXIF** (`Orientation` 1-8) sobre los píxeles.
4. Descartar todos los metadatos (EXIF, GPS, XMP, ICC, comentarios).
5. Normalizar a RGB8; si hay alfa, componer sobre blanco.
6. Redimensionar con `Lanczos3` (clínica) y `Triangle` (miniatura).
7. Codificar WebP.
8. `hash = SHA-256(bytes_webp_clinica)`.
9. Cifrar ambos buffers y guardar; deduplicar por `hash`.

El paso 3 antes del 4 es un requisito duro: sin él se pierde la orientación para siempre y el
usuario ve fotos acostadas. Debe estar cubierto por un test con las 8 orientaciones.

### 3. Excepción a la regla de nombres

La miniatura deriva de la clínica (`t_<hash>`), no tiene hash propio. Evita dos cálculos y
mantiene la relación 1:1 verificable.

### 4. Perfil de color: pérdida asumida

La librería `image` no preserva el perfil ICC. Se asume y se documenta:

- La app **no es una referencia colorimétrica**; sirve para comparar evolución, no para
  diagnosticar por color absoluto.
- La comparación *Antes / Después* es válida en tanto la iluminación sea similar; por eso la UI
  del comparador puede sugerir (sin bloquear) "usar la misma luz que en la sesión anterior".
- `DESIGN.md` debe decir "fidelidad relativa", no "fidelidad cromática", que promete más de lo
  que el pipeline entrega.

### 5. Metadatos que se pierden (aceptado)

- Fecha/hora de captura original → se usa `createdAt` del dispositivo.
- Modelo de cámara, apertura, ISO → irrelevantes para el expediente.
- GPS → se elimina a propósito (privacidad).

Se documenta en `THREAT-MODEL.md` que la foto es un registro visual de seguimiento, no una
prueba forense de la escena.

### 6. Verificación al descifrar

Al leer un medio se decodifica, se recalcula SHA-256 del claro y se compara con el hash del
nombre. El AAD (ADR 0001) ya impide el intercambio entre archivos, pero el recálculo detecta
corrupción de almacenamiento y cumple el círculo de integridad del direccionamiento por
contenido.

## Consecuencias

- **Positivas:** orientación correcta; calidad clínica predecible; expectativa de color honesta;
  integridad verificable en cada lectura.
- **Negativas:** ~20% más de almacenamiento que q88; pruebas adicionales sobre 8 orientaciones y
  entradas patológicas (truncadas, CMYK, PNG con alfa).
- **Deuda:** soporte de ICC y modo DNG/RAW no previstos.

## Alternativas descartadas

- **Near-lossless:** máxima fidelidad, archivos 3-5× mayores; el zip por nube personal se vuelve
  incómodo en un teléfono con miles de fotos.
- **Mantener 88% sin cambios:** no resuelve la contradicción con el documento de diseño ni el
  problema de orientación.
- **Guardar el original además del WebP:** duplica el riesgo de privacidad y el tamaño; viola el
  principio de mínima retención.
