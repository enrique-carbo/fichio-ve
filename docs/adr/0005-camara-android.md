# ADR 0005 — Captura de cámara Android sin `DCIM`

**Estado:** Aceptada, condicionada al *spike* — prioridad reordenada por [0007](0007-captura-webview.md) · **Fecha:** 2026-12-05

> **Nota:** esta ADR define la **cámara nativa (CameraX)**, que pasó a ser el respaldo de calidad
> tras verificarse en el ADR 0007 que `getUserMedia` funciona dentro del WebView. Sigue vigente el
> marco (spike con *timebox*, alcance Android + escritorio, verificación de que no se toca
> `DCIM`) y las opciones técnicas de abajo, que solo se ejecutan si la vía del WebView no alcanza.

## Contexto

`SKILL.md` y `README.md` prometen que las fotos "viajan en memoria al backend Rust sin tocar
`DCIM`". Es la promesa de seguridad más difícil de cumplir de todo el producto y hoy no tiene
estrategia técnica. Tauri v2 no ofrece un plugin oficial de cámara que garantice eso.

Complejidades reales que la documentación actual omite:

1. La vista previa de cámara es una `View` nativa. El WebView de Tauri no puede hospedarla sin
   composición de vistas nativas, que es frágil entre versiones de Android y de WebView.
2. La intención del sistema (`ACTION_IMAGE_CAPTURE`) **exige** un `Uri` de salida; sin pasar por
   almacenamiento no hay captura.
3. Una foto de 12 MP en un teléfono de gama baja puede agotar memoria si se mantienen copias
   simultáneas para redimensionar y cifrar.

## Decisión

### 1. Spike primero, con *timebox*

Este spike corresponde a la **cámara nativa**. Solo se ejecuta si el spike de `getUserMedia`
(ADR 0007) no cumple sus criterios 1, 2 o 3.

Tres días de trabajo máximo. Criterios de aceptación, todos obligatorios:

- Capturar con `CameraX` (`ImageCapture`, `CAPTURE_MODE_MINIMIZE_LATENCY`) y obtener los bytes
  JPEG en memoria, sin escribir ningún archivo.
- Verificar en el dispositivo que no se crea nada en `DCIM`, `Pictures` ni caché del sistema.
- Funciona con `FLAG_SECURE` activo.
- Orientación correcta (EXIF aplicado antes de descartar metadatos, ADR 0004).
- Tiempo captura → blob cifrado registrado, y pico de memoria medido con 12 MP.
- Permiso `CAMERA` denegado y luego concedido, sin dejar la UI en estado inconsistente.

Si alguno falla y no se corrige dentro del *timebox*, se ejecuta el fallback.

### 2. Cámara nativa con actividad dedicada (CameraX)

Una `Activity` de Android, mínima, que muestra la vista previa de `CameraX` y devuelve los bytes
a Rust por el canal del plugin. La invoca un comando Tauri.

Por qué: evita por completo la composición de vistas nativas dentro del WebView, que es la parte
que más se rompe. La UI de React nunca "ve" la cámara: ve una pantalla nativa de captura y
después recibe el resultado.

### 3. Intento del sistema con caché cifrada (último recurso)

`ACTION_IMAGE_CAPTURE` con salida en `cacheDir` de la app (privado, no `DCIM`), lectura inmediata,
migración a blob cifrado y **borrado del JPEG en claro en el mismo paso**, con reintento y
verificación de borrado. Garantía más débil (existe una ventana de milisegundos en
almacenamiento privado), aceptable solo si la cámara nativa tampoco es viable.

Lo que **no** se acepta como fallback: importar desde la galería como flujo de captura principal.
Rompe la promesa de no tocar el carrete.

### 4. Escritorio

La captura por webcam en PC es opcional para v1.0 y, si existe, usa `getUserMedia` dentro del
WebView: los frames nunca salen del proceso. **No hay importación de archivos de imagen** en
ninguna plataforma (ADR 0010); los medios llegan a PC únicamente cifrados, dentro del `.zip`.

### 5. Alcance de plataforma

Solo Android y escritorio. iOS queda fuera, y se documenta así para no arrastrar decisiones
(Info.plist, AVCapture) que hoy no se van a implementar.

## Consecuencias

- **Positivas:** la promesa de seguridad queda respaldada por una verificación medible; el riesgo
  se resuelve antes de comprometer el MVP.
- **Negativas:** si gana la opción A, hay código Kotlin propio que mantener fuera del flujo de
  Rust/TS; esa pieza necesita pruebas manuales por dispositivo.
- **Deuda:** la opción B deja una ventana de exposición en caché; si se adopta, `THREAT-MODEL.md`
  debe declararla textualmente.

## Alternativas descartadas

- **Plugin comunitario de cámara:** no garantiza "sin archivo" y su mantenimiento no depende del
  proyecto.
- **Composición de `PreviewView` dentro del WebView:** máxima integración de UI, máxima fragilidad.
- **Captura vía `MediaStore`:** viola el requisito central del producto.
