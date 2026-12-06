# ADR 0013 — Transporte de la captura Android sin archivo temporal

**Estado:** Propuesta · **Fecha:** 2026-12-06

## Contexto

El ADR 0007 eligió `getUserMedia` como camino principal de captura en Android: el frame vive en el
WebView y nunca toca disco. El problema es el paso siguiente: **llevar esos bytes a Rust**.

En escritorio el camino es `InvokeBody::Raw` y funciona. En Android, Tauri no expone ese cuerpo
binario al comando. Las alternativas conocidas tienen costos distintos:

| Camino | Problema |
| :--- | :--- |
| `InvokeBody::Raw` | No disponible en Android |
| `Vec<u8>` por JSON | Un array de números pesa 3–4× más que los bytes |
| Base64 del original | 12 MP pueden ser varios MB y bloquear el WebView |
| Archivo temporal | Deja un JPEG en claro que hay que borrar y verificar |
| Servidor local / protocolo propio | Superficie y complejidad innecesarias para v1 |

El pipeline ya reduce a **2048 px** (ADR 0011). Ese dato cambia la ecuación: la captura que hay que
transportar no es el original del sensor, sino una imagen acotada.

## Decisión

### 1. La captura se reduce a 2048 px antes de salir del WebView

- Si `ImageCapture.takePhoto()` está disponible, se obtiene el still y se dibuja en un `<canvas>`
  con el eje mayor limitado a 2048 px.
- Si no está disponible, se dibuja el frame de video en el mismo canvas.
- El canvas **no incluye el ghost overlay**: el overlay es una ayuda de encuadre, no parte de la
  foto clínica.

### 2. Se transporta como base64 acotado

La imagen reducida se codifica para transporte como JPEG de calidad alta o WebP, y se envía a Rust
como una cadena base64:

```text
canvas.toDataURL("image/jpeg", 0.92)
  → se quita el prefijo data:
  → invoke("ingest_capture_base64", { data })
```

Reglas duras:

- **Solo se permite base64 para este camino y después de reducir a 2048 px.**
- Límite de la cadena codificada: **8 MB**.
- Límite de los bytes decodificados: **6 MB**.
- El comando recibe `Zeroizing<String>` y valida el tamaño antes de decodificar.
- Si no cumple el límite, se rechaza la captura. No se sube el límite para “que pase”.
- El archivo original del sensor no se envía por IPC.

### 3. Rust sigue siendo el único que produce el blob clínico

El comando decodifica base64 y llama a la **misma tubería de ingesta** que el selector nativo:

- valida tamaño y megapíxeles;
- aplica orientación y descarta metadatos;
- normaliza a RGB8;
- reduce a WebP 2048 q88 y miniatura 320 q70;
- calcula SHA-256;
- cifra y escribe con escritura atómica.

La codificación JPEG/WebP del canvas es **solo transporte**. El formato final sigue siendo el del
pipeline.

### 4. Sin archivos temporales

Esta decisión evita:

- crear un JPEG en caché o almacenamiento externo;
- depender de `tauri-plugin-fs` para escribir bytes;
- borrar y verificar un temporal;
- dejar residuos si la app se cierra entre la captura y la ingesta.

El buffer vive en memoria durante la llamada y se descarta al terminar. Si la bóveda está bloqueada,
el comando rechaza la captura.

### 5. Solo Android

El camino `ingest_capture_base64` es para Android. En escritorio se mantiene `InvokeBody::Raw` y el
selector nativo por ruta. No se agrega una segunda vía de ingesta en escritorio.

### 6. Límites y rechazo

| Caso | Resultado |
| :--- | :--- |
| Cadena base64 > 8 MB | Rechazo antes de decodificar |
| Bytes decodificados > 6 MB | Rechazo antes de procesar |
| Imagen > 50 MP | Rechazo del pipeline existente |
| Bóveda bloqueada | Rechazo |
| Canvas vacío o captura fallida | Rechazo, sin escribir nada |

## Por qué

1. **Cumple el invariante fuerte:** no hay archivo en claro en disco.
2. **Es compatible con la limitación real de Tauri en Android:** no depende de `InvokeBody::Raw`.
3. **El tamaño es manejable:** una imagen de 2048 px ronda 300–600 KB; en base64, 400–800 KB.
4. **No agrega plugins ni código nativo:** menos superficie, menos dependencias y menos permisos.
5. **La calidad final la decide Rust:** el canvas es transporte, no la fuente de verdad.

## Validación en el *spike*

Antes de aceptar esta ADR, medir en el teléfono objetivo:

- tiempo de `canvas.toDataURL` a 2048 px;
- tamaño real de la cadena base64 con una foto clínica;
- latencia de `invoke` y pico de memoria del WebView;
- disponibilidad de `ImageCapture.takePhoto()`;
- calidad final del WebP contra la misma foto procesada desde archivo.

Criterio de aceptación: captura y transporte por debajo de **1,5 s** en el equipo objetivo, sin
cierre del WebView ni pico de memoria anómalo.

Si no se cumple, las alternativas son:

- dividir la cadena en chunks base64;
- volver a un temporal bajo control de la app, con borrado verificado;
- pasar a CameraX (ADR 0005).

Cualquiera de esas rutas requiere una enmienda a esta ADR.

## Consecuencias

- **Positivas:** sin temporales en claro; sin plugin de filesystem; una sola tubería de ingesta;
  compatible con el pipeline y el cifrado existentes.
- **Negativas:** doble codificación (canvas → JPEG/WebP → WebP final); overhead de base64; el
  WebView hace el resize antes de que Rust valide la imagen.
- **Riesgo asumido:** `toDataURL` puede ser lento en equipos de gama baja. Se mide en el *spike* y
  se baja resolución o calidad si hace falta, sin romper el límite de 2048 px.
- **Deuda:** si el *spike* falla, la captura puede pasar a v1.1 y v1.0 queda con el selector nativo
  (ADR 0010), como ya estaba previsto.

## Alternativas descartadas

- **Base64 del original:** tamaño y memoria desproporcionados; además el pipeline lo reduce igual.
- **Array JSON de `Vec<u8>`:** pesa más que base64 y no aporta nada.
- **Archivo temporal con `tauri-plugin-fs`:** obliga a escribir un JPEG en claro y a verificar el
  borrado; se prefiere no tener el archivo.
- **Protocolo propio o servidor local:** demasiada superficie para una captura.
- **CameraX nativo:** sigue siendo el respaldo si `getUserMedia` no alcanza en calidad (ADR 0005),
  pero no es la primera opción porque pierde el overlay y agrega código nativo.
