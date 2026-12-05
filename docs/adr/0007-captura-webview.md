# ADR 0007 — Captura en WebView: `input capture` vs `getUserMedia`

**Estado:** Aceptada · **Fecha:** 2026-12-05 · **Enmienda parcial a [0005](0005-camara-android.md)**

## Contexto

Se propusieron dos caminos "nativos sin instalar nada", ambos dentro del WebView:

- **A. `<input type="file" accept="image/*" capture="environment">`**: abre la app de cámara del
  fabricante con todo su procesamiento (HDR, macro, flash).
- **B. `navigator.mediaDevices.getUserMedia`**: visor en vivo dentro de la interfaz React, con
  posibilidad de *ghost overlay* de la foto anterior.

Ambas son más simples que la actividad CameraX propuesta en el ADR 0005. Antes de aceptarlas se
verificó el comportamiento real de `wry` (motor WebView de Tauri en Android), porque de eso
depende qué garantías se pueden prometer.

## Evidencia (wry, rama `dev`, commit `be729e3`, 2026-12-05)

Archivo `src/android/kotlin/RustWebChromeClient.kt`:

1. **Opción A funciona sin código propio.** `onShowFileChooser` detecta `capture` + `image/*` y
   lanza `Intent(MediaStore.ACTION_IMAGE_CAPTURE)` con `EXTRA_OUTPUT` apuntando a un `FileProvider`.
   El archivo temporal se crea con `File.createTempFile("JPEG_…", ".jpg", activity.getExternalFilesDir(Environment.DIRECTORY_PICTURES))`.
2. **Nadie borra ese archivo.** No existe ninguna llamada a `delete` en ese archivo ni en el resto
   del módulo Android de wry.
3. **Opción B también funciona sin código propio.** `onPermissionRequest` consulta al handler de
   Rust; sin handler configurado devuelve `DEFAULT`, y `filterKnownPermissions` incluye
   `RESOURCE_VIDEO_CAPTURE`. Entonces pide `Manifest.permission.CAMERA` en tiempo de ejecución y
   concede el permiso al WebView.

## Correcciones a la propuesta

| Afirmación | Realidad |
| :--- | :--- |
| "El temporal va al directorio privado de **caché**" | Va a `getExternalFilesDir(DIRECTORY_PICTURES)`: almacenamiento **externo** del app, no la caché interna. `Android/data/<pkg>/files/Pictures/`. |
| "Se borra el temporal en milisegundos" | **No.** wry nunca lo borra y desde JS no hay ruta ni API para hacerlo. Sin código propio, quedan JPEG en claro acumulándose en disco. |
| "La foto nunca aparece en el carrete público" | Cierto en Android 10+ (esa ruta no la indexa MediaStore), **pero** algunas cámaras OEM ignoran `EXTRA_OUTPUT` y guardan además en `DCIM`. No es una garantía dura. |
| "`capture` abre siempre la cámara" | En wry sí lanza el intent directo (mejor que Chrome, que muestra un selector). Aun así el ROM puede interceptar el intent. |

La Opción A, tal como se describió, **solo cumple su promesa de borrado escribiendo código nativo**
— justo lo que se quería evitar. Sin código propio es la opción con la garantía más débil de las
tres.

## Decisión

### 1. La Opción B (`getUserMedia`) es el candidato primario del MVP

Razones, en orden de peso:

1. **Cumple el invariante de producto.** Ningún frame de la captura toca disco: el píxel va de la
   cámara al `<canvas>`/`ImageCapture` y de ahí a Rust. Es la única de las dos que sostiene
   "cero texto plano en disco" sin escribir Kotlin.
2. **Habilita el *ghost overlay*.** Ver la foto anterior semitransparente para repetir el encuadre
   no es un extra: es lo que hace útil al comparador *Antes / Después*. Con la app de cámara del
   sistema es imposible.
3. **No requiere código nativo.** wry ya concede `VIDEO_CAPTURE`; alcanza con declarar
   `android.permission.CAMERA` en el manifiesto.
4. **La pérdida de calidad es menor de lo que parece.** Como el pipeline (ADR 0011) reduce hasta
   2048 px y recodifica a WebP q88 —y un *still* de 1080p queda en 1920 sin ampliarse—, buena parte
   de la ventaja del HDR/macro del fabricante se diluye en el reescalado.

**No es un requisito bloqueante de v1.0.** Si el *spike* no cumple los criterios eliminatorios, la
captura pasa a v1.1 y v1.0 se entrega con el selector nativo (ADR 0010). Lo que no se hace es
entregar una captura que incumpla el criterio 4 (archivos en disco).

### 2. La cámara del sistema: fuera del MVP, con compuerta

No se implementa en v1.0 porque, tal como la ofrece wry, **no cumple el invariante**: deja un JPEG
en claro en almacenamiento externo del app y no lo borra (evidencia §1-2), y desde JS no hay forma
de eliminarlo.

Puede reabrirse si cumple **las cuatro condiciones**:

1. La app es dueña del temporal: `onShowFileChooser` propio con `EXTRA_OUTPUT` en caché interna.
2. Borrado verificado en el mismo paso, con comprobación posterior a la lectura.
3. Prueba en el OEM objetivo de que la cámara no guarda además una copia en `DCIM`.
4. Un ADR que registre la decisión y sus límites.

Sin las cuatro, el resultado es peor que no tenerla: una promesa de privacidad que se rompe en
silencio.

### 3. Calidad: modo de v1.1 y respaldo CameraX

La comparación de calidad es real: la cámara del sistema usa el sensor completo, HDR y macro; un
still de `getUserMedia` es más blando. Eso no cambia la decisión de v1.0, por tres razones:

1. **1080p no necesita ampliación.** 1920×1080 queda por debajo del techo de 2048, así que se
   guarda tal cual. Lo que se pierde es nitidez, no píxeles.
2. **El pipeline recodifica a q88 igual**, así que la brecha de detalle se achica.
3. **El overlay no existe en la cámara del sistema**, y es el diferencial del producto.

Por eso:

- **v1.0:** `getUserMedia`, con overlay.
- **v1.1:** **modo de calidad** con la cámara del sistema, para macro y detalle fino, cumpliendo las
  cuatro condiciones de §2.
- **Respaldo dentro de v1.0:** CameraX (actividad nativa, ADR 0005) solo si el *spike* demuestra que
  `getUserMedia` no alcanza en nitidez, foco o HDR.

Antes de concluir nada sobre calidad hay que probar **`ImageCapture.takePhoto()`** y
`width: { ideal: 4096 }`. Si están disponibles en el WebView del equipo, el still no es un frame de
video y la comparación cambia.

### 4. Regla permanente

Ninguna ruta de captura puede dejar un archivo en claro que la app no pueda borrar de forma
verificable. Si un temporal existe, lo crea la app, lo lee la app y lo borra la app, con
verificación posterior a la lectura.

### 5. Calidad del *still* en la Opción B

- Preferido: `ImageCapture.takePhoto()` si está disponible en el WebView objetivo (devuelve el JPEG
  del sensor sin reencodear).
- Si no: `<canvas>` a JPEG calidad 1.0. Hay una recodificación adicional antes del WebP, aceptada y
  documentada. **Nunca** base64 en el IPC: `ArrayBuffer` / canal binario.
- `facingMode: "environment"`, `width/height` con `ideal` alto y `focusMode: "continuous"`.

### 6. Ciclo de vida

- Al pasar la app a segundo plano se detienen todos los tracks (`video.srcObject = null`) y se
  bloquea la bóveda en el mismo evento. Una cámara encendida con la bóveda cerrada es una fuga.
- Se libera la cámara al salir de la vista de captura y al navegar, no solo al desmontar el
  componente.

## Criterios del *spike* (medibles, con *timebox* total de 3 días)

| # | Criterio | Umbral |
| :--- | :--- | :--- |
| 1 | Contexto seguro: `getUserMedia` disponible desde la URL de la app en Android | Sí/No |
| 2 | Resolución efectiva del *still* en eje mayor | ≥ 1920 px (1080p) en el 80% de los dispositivos; nunca se amplía |
| 3 | Nitidez: carta de prueba + foto de piel con textura fina, comparada contra la app nativa | Diferencia no evidente al 100% de zoom |
| 4 | Nada escrito en disco durante la captura | 0 archivos nuevos en `DCIM`, `Pictures`, caché interna y externa |
| 5 | Foco continuo estable en objeto cercano (macro) | Aceptable sin tocar pantalla |
| 6 | Latencia visor → bytes en Rust | < 1 s |
| 7 | Pico de memoria con 12 MP | Sin `OOM` en dispositivo de gama baja |
| 8 | `FLAG_SECURE` activo y preview funcionando | Sí |
| 9 | Detener tracks al pasar a segundo plano | Cámara liberada en < 1 s |

El criterio 2 lo cumple incluso 1080p, así que **el que decide es el 3** (nitidez). El 1, 4 y 9 son
eliminatorios.

Si 1, 2 o 3 fallan y no se corrigen en el *timebox* → se pasa a la Opción C. Los criterios 4 y 9
son no negociables: si fallan, la opción se descarta aunque el resto esté bien.

## Consecuencias

- **Positivas:** se evita mantener un plugin Kotlin y una `Activity` extra en el MVP; el flujo de
  comparación gana el *ghost overlay*; el invariante de "sin texto plano" se sostiene de verdad.
- **Negativas:** techo de calidad menor que la cámara del fabricante (HDR, macro real, flash
  avanzado); doble codificación cuando no hay `ImageCapture`; dependencia del soporte de
  `getUserMedia` en el WebView del dispositivo, que hay que verificar caso por caso.
- **Deuda:** si el uso clínico pide detalle macro, la Opción C se vuelve necesaria y hay que
  planificarla como trabajo propio (estimado 2-3 días de Kotlin + pruebas por dispositivo).

## Alternativas descartadas

- **Opción A con el `onShowFileChooser` de wry:** deja JPEG en claro que nadie borra; contradice la
  promesa central del producto.
- **Opción A con `onShowFileChooser` propio:** requiere el mismo esfuerzo que C y ofrece menos
  (sin overlay, sin control de encuadre).
- **Dos modos de captura en v1.0 (B + C):** duplica la superficie de pruebas en la etapa más
  frágil del producto.
