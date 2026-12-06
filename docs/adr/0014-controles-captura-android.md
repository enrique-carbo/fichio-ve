# ADR 0014 — Controles de captura Android: lentes, zoom, linterna y estabilidad

**Estado:** Propuesta · **Fecha:** 2026-12-06 · **Complementa:** [0007](0007-captura-webview.md) y [0013](0013-captura-android-transporte.md)

## Contexto

El ADR 0007 eligió `getUserMedia` para capturar dentro del WebView y el ADR 0013 definió cómo
transportar la imagen a Rust. Falta la capa que hace usable la captura en un consultorio real:

- teléfonos con varias cámaras traseras;
- lesiones que se ven mejor a 25–30 cm con zoom que a 5 cm;
- iluminación cálida o cavidades que necesitan linterna;
- rotación del dispositivo;
- micro-trepidación al tocar la pantalla;
- cámara encendida más tiempo del necesario.

Android WebView **no expone las mismas capacidades en todos los equipos**. La regla de esta ADR es:
**detectar, mostrar solo lo que funciona y degradar sin bloquear la captura**.

## Decisión

### 1. Detección de capacidades antes de mostrar controles

Al iniciar el stream:

- `track.getCapabilities()` y `track.getSettings()` se consultan con manejo de errores;
- si una capacidad no existe o lanza, el control no se muestra;
- `applyConstraints` se envuelve en `try/catch`; si falla, se vuelve a la configuración anterior;
- ningún control opcional puede impedir disparar una foto.

La UI muestra solo los controles disponibles. Un teléfono de una sola cámara no ve selector de
lentes; uno sin linterna no ve el botón de torch.

### 2. Selección de lente trasera

- Se enumeran los `videoinput` **después** de obtener permiso.
- Si hay más de una cámara trasera identificable, se muestra un selector discreto.
- El cambio se hace por `deviceId`, no por suposiciones de índice.
- Si el OEM expone una sola cámara lógica o no permite cambiar de lente, se usa la principal.
- **No se promete cambio automático a macro.** Algunos teléfonos lo hacen por software, otros no
  lo exponen al WebView. La app no puede garantizarlo.

### 3. Zoom 1× / 2×

- Si `getCapabilities().zoom` existe, se muestran botones **1×** y **2×**.
- El 2× es **digital** en la mayoría de los equipos: mejora la perspectiva al permitir alejar el
  teléfono, pero no agrega detalle real.
- La UI lo rotula como “2× digital” y no promete resolución diagnóstica.
- No se ofrece zoom libre en v1.0: dos pasos son suficientes y más fáciles de usar con una mano.
- Si el rango no incluye 2×, el botón no aparece.

### 4. Enfoque

- Por defecto: `focusMode: "continuous"`.
- **Tap-to-focus** solo si el driver reporta `pointsOfInterest` y `focusMode`:
  - se normalizan las coordenadas del toque al rango 0–1;
  - se aplica `single-shot` y luego se vuelve a continuo;
  - si falla, no se muestra error: sigue el enfoque continuo.
- La app no fuerza modos que el equipo no soporta.

### 5. Linterna / torch

- Si `getCapabilities().torch` existe, se muestra un interruptor.
- Se aplica con `track.applyConstraints({ advanced: [{ torch: true }] })`.
- La linterna se apaga automáticamente al disparar, al detener el stream y al salir de la vista.
- La UI advierte que el LED continuo calienta el teléfono y consume batería.
- Si el equipo no soporta torch, no se muestra el control. No se simula con flash.

### 6. Orientación

El canvas no genera EXIF. Por eso:

- al disparar se lee `screen.orientation.angle`;
- la imagen se rota al eje vertical antes de dibujarse en el canvas de 2048 px;
- la vista previa de confirmación incluye un botón **Rotar 90°** para corregir casos raros de
  sensores montados distinto;
- la rotación se aplica a los píxeles; no se depende de metadatos que el canvas no tiene.

### 7. Ciclo de vida de la cámara

Regla estricta:

- `track.stop()` inmediatamente después del disparo, antes de pasar a la pantalla de evolución;
- también al pasar a segundo plano, al bloquear la bóveda, al desmontar la vista y al cancelar;
- el indicador verde de cámara de Android debe apagarse;
- no se mantiene el stream “por si el usuario vuelve”.

### 8. Disparo estable

- Botón grande de obturador.
- Temporizador breve de **2 segundos** opcional para evitar micro-trepidación.
- La tecla de volumen **no se promete en v1.0**: el WebView no garantiza recibir `keydown` de
  volumen. Queda como evaluación de un puente nativo en v1.1, con su propio ADR si se implementa.

## Flujo de captura

```text
abrir vista
  → pedir permiso
  → getUserMedia(environment, ideal 4096)
  → detectar capacidades
  → mostrar solo controles soportados
  → encuadrar (opcional: linterna, zoom, lente, tap-to-focus)
  → disparar (ImageCapture si existe; si no, canvas)
  → track.stop() inmediato
  → rotar y reducir a 2048 en canvas
  → vista previa + Rotar 90° + confirmar
  → base64 acotado a Rust (ADR 0013)
  → ingesta, cifrado y sesión
```

## Pruebas manuales mínimas

En al menos tres equipos:

1. **Multi-cámara:** selector de lentes visible y cambio funcional.
2. **Una sola cámara:** sin selector, captura normal.
3. **Sin torch:** el control no aparece.
4. **Con torch:** enciende, apaga al disparar y no queda encendido al salir.
5. **Rotación:** foto vertical y horizontal quedan derechas.
6. **Zoom:** 1× y 2× no rompen el encuadre ni el foco.
7. **Ciclo de vida:** el indicador verde se apaga al disparar, al bloquear y al pasar a segundo
   plano.
8. **Gama baja:** la UI sigue respondiendo; si un constraint falla, la captura no se bloquea.

## Consecuencias

- **Positivas:** mejor encuadre y foco; menos distorsión de perspectiva; iluminación controlada;
  fotos derechas; cámara apagada cuando no se usa.
- **Negativas:** la experiencia varía por equipo; el zoom 2× es digital; el selector de lentes
  puede no existir; la tecla de volumen queda pendiente.
- **Riesgo asumido:** algunos OEM ignoran constraints aunque `getCapabilities` los reporte. Se
  maneja con fallback y se documenta en la matriz de pruebas.
- **Deuda:** puente nativo para teclas de volumen y, si hace falta, CameraX para macro real
  (ADR 0005).

## Alternativas descartadas

- **Solo 1× y sin linterna:** más simple, pero peor para piel, cavidad oral y encuadre a distancia.
- **Zoom libre:** más controles, más errores y ninguna ventaja clara en v1.0.
- **Forzar macro por índice de cámara:** los índices no son estables entre fabricantes.
- **Tecla de volumen en WebView:** no es confiable; se evalúa nativo después.
- **Mantener el stream vivo:** calienta, consume batería y deja el indicador de cámara encendido.
