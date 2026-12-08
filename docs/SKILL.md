---
name: fichio-ve-architecture
description: Arquitectura técnica de Fichio VE — DEK/KEK, BIP-39, pipeline de medios, sincronización .zip, informes e invariantes por plataforma.
---

# SKILL: Arquitectura Técnica de Fichio VE

Reglas técnicas obligatorias para desarrollar en **Fichio VE**. El detalle de bytes está en
`DATA-FORMAT.md`; el *por qué* de cada decisión, en `docs/adr/`. Este documento no repite ambos:
manda y enlaza.

---

## 1. Principios

1. **Roles asimétricos** (ADR 0008 §6): Android es el dispositivo de entrada; el escritorio es la
   base persistente y el generador de informes. Toda regla de este documento dice a qué plataforma
   aplica cuando no es obvia.
2. **Dos fuentes de ingesta, una tubería** (ADR 0010): captura en vivo (`getUserMedia`) y selector
   nativo de archivos. Ambas llaman a la misma función de ingesta. El `<input type="file">` del
   WebView queda excluido por el temporal en claro de wry.
3. **Cero texto plano en disco** — con una excepción declarada: la exportación explícita de un
   informe a la ruta que elija el profesional (ADR 0006 §2).
4. **La bóveda es la fuente de verdad.** Lo que no está en `vault.enc` no existe; lo que está, se
   conserva. Una bóveda que descifra pero no valida (IDs duplicados, referencias rotas, hashes
   inválidos) **no se usa**.
5. **El estado local no entra en la bóveda.** Qué blobs tiene cada dispositivo es asunto de ese
   dispositivo (ADR 0009 §2).

---

## 2. Criptografía

Detalle de formato, cabecera y AAD: `DATA-FORMAT.md`. Reglas:

1. **DEK:** 32 bytes de `OsRng`, creada una sola vez, en Android. Nunca sale del proceso en claro.
2. **Doble envoltura:** contraseña diaria → Argon2id → KEK que cifra la DEK (`key.enc`); frase
   BIP-39 de 12 palabras (lista inglesa) → semilla → Argon2id → KEK que cifra una segunda copia
   (`recovery.enc`).
3. **AES-256-GCM** en todo, con nonce aleatorio de 12 bytes por escritura y **AAD obligatorio** que
   ata el cifrado a su contexto (ADR 0001).
4. **Normalización NFC** de la contraseña antes de derivar. Sin esto, una contraseña con acentos
   puede no abrir en otro teclado y el error es indistinguible de una clave incorrecta.
5. **Parámetros KDF leídos de la cabecera**, nunca de constantes del código. Los valores por
   defecto son `m = 64 MiB`, `t = 3`, `p = 1`; en Android las bóvedas nuevas usan
   `m = 32 MiB`, `t = 2`, `p = 1` (ADR 0015). Se confirman midiendo en Android de gama baja.
6. **`Zeroize` en todas las copias** de material de clave, no solo en el `State`. Una DEK clonada
   para una operación deja una copia viva si no se envuelve.
7. **Escritura atómica:** temporal en el mismo directorio, `fsync`, `rename`. Nunca escritura
   directa sobre el archivo bueno.
8. **Rotación de DEK:** no existe en v1. Es una limitación conocida y documentada, no un pendiente
   olvidado.

---

## 3. Pipeline de medios (ADR 0004 + 0011)

Orden obligatorio, sin excepciones:

1. Recibir bytes por IPC binario en escritorio (`InvokeBody::Raw`). El **selector nativo** entrega
   una ruta y el backend lee el archivo: no hay copia en el WebView ni temporal de wry. En Android,
   el selector devuelve un `content://` y se resuelve con `tauri-plugin-fs`; la captura en vivo usa
   base64 acotado (ADR 0013). **Nunca base64** en el camino general: la excepción de captura está
   declarada en su ADR.
2. Rechazar entradas > 40 MB o > 50 MP.
3. Decodificar.
4. **Aplicar orientación EXIF** (1-8) sobre los píxeles.
5. Descartar todos los metadatos: EXIF, GPS, XMP, ICC, comentarios.
6. Normalizar a RGB8; si hay alfa, componer sobre blanco.
7. Generar dos versiones:
   - **Clínica:** máximo 2048 px de eje mayor, `Lanczos3`, WebP **q88** (~380 KB). Es un techo: nunca se amplía.
   - **Miniatura:** máximo 320 px de eje mayor, `Triangle`, WebP **q70** (~20 KB).
8. `hash = SHA-256(bytes_webp_clinica)`.
9. Cifrar ambos buffers y guardar en `media/<hash>.enc` y `media/t_<hash>.enc`. El **mismo**
   `hash` clínico es el nombre y el AAD de las dos: la miniatura no usa su propio SHA-256.
10. Deduplicar: si el blob existe, no se reescribe.

Formatos de entrada: **JPEG, PNG, WebP, TIFF, BMP y GIF** (`image`). HEIC y AVIF no se aceptan;
se convierten fuera de la app. La codificación WebP es **lossy con libwebp** (`webp`): el encoder
de `image` es lossless y no permite q88/q70.

El paso 4 antes del 5 es un requisito duro: sin él se pierde la orientación para siempre. Debe
estar cubierto por un test con las 8 orientaciones.

**Integridad:** al descifrar el blob clínico se recalcula SHA-256 del claro y se compara con el
nombre. La miniatura no tiene hash propio: su integridad la da el AAD/GCM, que la ata al hash
clínico. El AAD ya impide intercambiar archivos; el recálculo del clínico detecta, además,
corrupción de almacenamiento.

**Lo que no se hace:** guardar el original, guardar una segunda calidad para escritorio, o
"mejorar" la imagen. El perfil ICC se pierde a propósito y la comparación es relativa, no
colorimétrica.

---

## 4. Sincronización `.zip` (ADR 0002 + 0009)

1. **Requiere la misma DEK.** Un paquete de otra bóveda se rechaza antes de tocar nada.
2. **Validación defensiva:** nombres exactos permitidos, sin `..` ni rutas, límite de tamaño total
   y por entrada, sin seguir enlaces.
3. **Import en dos etapas:** primero los medios (idempotentes por hash), después `vault.enc` con
   escritura atómica. Si el proceso muere en el medio, quedan blobs huérfanos, nunca una bóveda
   rota.
4. **Merge:** registro por registro (ADR 0003 para notas, LWW por `updatedAt` para el resto,
   desempate por `deviceId`).
5. **Medios faltantes:** se aplica el merge igual y se informa. No se revierte por una foto.
6. **El paquete puede estar incompleto** si el teléfono liberó espacio. La exportación lo avisa; el
   importador lo informa como falta local, no como corrupción.
7. **El estado local (`media/!estado.local`: `purged` + `exported`) no se exporta nunca.** Es
   estado del dispositivo. `exported` decide qué entra en un `inc` y qué se puede liberar.
8. **Android y el destino de exportación:** el `.zip` se genera en la caché privada de la app y un
   plugin nativo lo copia al documento elegido dentro del callback del selector. Ese callback es el
   único momento en que el permiso temporal del proveedor (Drive, Files, etc.) está vigente. En
   escritorio se mantiene temporal + `rename` atómico.

---

## 5. Informes (ADR 0006)

- **Solo escritorio.** Android no incluye generador de PDF ni de Markdown.
- Se generan en memoria y se escriben una sola vez en el destino elegido con el selector nativo.
- **Sesiones archivadas excluidas por defecto.**
- **Modo Privacidad** oculta `fullName` y `externalId`, no altera imágenes, y advierte que una foto
  puede identificar al paciente.
- Constancia del modo usado en el propio documento (`privacyMode`).
- Metadatos del PDF: `Producer`/`Creator` = "Fichio VE", `CreationDate` = fecha del informe. Sin
  rutas, sin nombre de dispositivo.

---

## 6. Endurecimiento por plataforma

**Android (ADR 0007):**

- Captura con `getUserMedia` dentro del WebView. `facingMode: "environment"`, foco continuo.
- La cámara del sistema **no** es parte de v1.0. Vuelve en v1.1 como modo de calidad, con las cuatro
  condiciones del ADR 0007 §2 (temporal propio, borrado verificado, prueba por fabricante, ADR).
- `ImageCapture.takePhoto()` si está disponible; si no, `<canvas>` a JPEG q1.0 y recodificación en
  Rust.
- Declarar `android.permission.CAMERA`; wry concede `VIDEO_CAPTURE` por defecto.
- **Al pasar a segundo plano:** detener todos los tracks **y** bloquear la bóveda en el mismo
  evento. Una cámara encendida con la bóveda cerrada es una fuga.
- `FLAG_SECURE` activo en toda la app, incluida la tarjeta de las 12 palabras.
- Liberar la cámara al salir de la vista, no solo al desmontar.

**Escritorio:**

- Restauración desde `.zip`; la creación solo existe en builds de desarrollo (ADR 0008,
  enmienda 2026-12-05).
- **Sin ninguna ruta de código que borre un medio** (ADR 0009 §3.1).
- **Selector nativo como camino principal de ingesta** (ADR 0010), más webcam opcional. La ruta de
  origen no se persiste; el archivo se lee, se procesa y se descarta.
- Los medios de otros dispositivos llegan cifrados dentro del `.zip`.

---

## 7. Errores y corrupción

- **Versión de formato mayor a la soportada:** abortar con "actualizá la app". Nunca intentar
  adivinar.
- **Descifrado fallido:** validar cabecera y longitudes antes de derivar: eso detecta corrupción
  estructural. Si la cabecera es válida y el tag falla, **no se puede distinguir** contraseña o
  frase incorrecta de corrupción; la UI no afirma cuál fue y ofrece reintentar o restaurar
  (DATA-FORMAT §8). Una frase con palabra o checksum inválido sí se rechaza antes de derivar.
- **`.tmp` huérfano al desbloquear:** descartar. Si `vault.enc` no descifra y existe un respaldo
  válido, ofrecerlo.
- **Disco lleno:** nunca truncar un archivo existente. Fallar y avisar.
- **Medio ausente:** tres estados (presente, liberado en este dispositivo, pendiente de
  sincronizar) con mensajes distintos (ADR 0009 §2).

---

## 8. Fronteras

El frontend (`src/`) **no** hace criptografía, no descifra, no mergea, no toca el sistema de
archivos y no genera informes. Recibe datos ya resueltos y captura eventos.

El backend (`src-tauri/src/`) no decide UX: aplica reglas y devuelve estados.

Toda URL creada con `URL.createObjectURL()` se revoca en el cleanup del `useEffect`.
