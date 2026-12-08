# TESTING.md — Qué se prueba y con qué criterio

Las pruebas son el contrato ejecutable de `DATA-FORMAT.md` y de los ADRs. Si una regla de esos
documentos no tiene una prueba, está sin verificar.

Los vectores criptográficos concretos (entradas → salidas esperadas) se registran al implementar,
en `src-tauri/tests/vectors/`. Nunca se inventan acá.

---

## 1. Criptografía

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 1.1 | Ida y vuelta con contraseña | Cifrar y descifrar devuelve el mismo `VaultData` |
| 1.2 | Ida y vuelta con BIP-39 | La frase de 12 palabras recupera la DEK y permite reescribir `key.enc` |
| 1.3 | Contraseña incorrecta | Falla con error de autenticación; no corrompe nada |
| 1.4 | Archivo corrupto | Falla sin pánico y sin escribir |
| 1.5 | AAD cruzado | `media/A.enc` renombrado a `B.enc` falla la autenticación |
| 1.6 | AAD de tipo | Un `vault.enc` abierto con el AAD de un archivo de otro tipo (p. ej. `!estado.local`) falla |
| 1.7 | Versión futura | `format_version = 2` devuelve `E_FORMAT_VERSION` |
| 1.8 | Cabecera inválida | Magic incorrecto, longitudes cortas, KDF fuera de rango: rechazo explícito |
| 1.9 | Nonce distinto | Dos cifrados del mismo contenido producen archivos distintos |
| 1.10 | Normalización NFC | Contraseña con acentos compuesta y descompuesta abren la misma bóveda |
| 1.11 | Zeroize | El material de clave no sobrevive al cierre (verificación con `zeroize` y auditoría de clones) |
| 1.12 | Frase inválida | Palabra fuera de la lista o checksum incorrecto se rechaza antes de derivar |
| 1.13 | Tipo de archivo | Un `recovery.enc` no se acepta como `key.enc`, ni al revés |
| 1.14 | Frase normalizada | Mayúsculas y espacios sobrantes se aceptan; palabras o checksum inválidos se rechazan |
| 1.15 | Recuperación | Frase válida + contraseña nueva reescribe `key.enc`; una frase de otra bóveda deja el `key.enc` viejo intacto |

---

## 2. Formato y persistencia

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 2.1 | Tamaños | `key.enc` y `recovery.enc` miden exactamente 112 bytes |
| 2.2 | Escritura atómica | Interrumpir antes del `rename` deja `.tmp`, nunca `vault.enc` truncado |
| 2.3 | `.tmp` huérfano | Se descarta al desbloquear |
| 2.4 | Respaldo | Con `vault.enc` dañado y `.bak` válido, se ofrece y aplica la restauración |
| 2.5 | Migración | `schemaVersion` menor se migra y **reescribe** el archivo (nonce y tag nuevos; el AAD no depende de `schemaVersion`) |
| 2.6 | JSON | Serialización con acentos y emojis sobrevive ida y vuelta |
| 2.7 | `schemaVersion` | Tras descifrar, uno mayor se rechaza con "actualizá la app"; uno menor se migra. El campo no está en la cabecera |
| 2.8 | Contenedor | `vault.enc`, medios y `!estado.local` ida y vuelta con su AAD; longitud 64 + N + 16 |
| 2.9 | KDF por tipo | Solo `key.enc` y `recovery.enc` usan Argon2id; el resto exige `kdf_id = 0` |
| 2.10 | Miniatura | El AAD de `t_<hash>.enc` usa el hash clínico del nombre, no el de la miniatura |
| 2.11 | Validación semántica | IDs duplicados, referencias rotas, UUIDs inválidos, hashes mal formados y `thumbHash != hash` se rechazan |
| 2.12 | Ciclo completo | Crear → abrir con contraseña → recuperar con frase → cambiar contraseña → restaurar desde `.bak` |
| 2.13 | Estado local | `!estado.local` ausente equivale a vacío; un archivo viejo sin `exported` se lee con lista vacía |
| 2.14 | Respaldo | La escritura anterior queda en `.bak`; un desbloqueo sano lo descarta; restaurar no copia el daño sobre el bueno |
| 2.15 | Paciente/sesión | Una foto se adjunta a un paciente y una sesión; código duplicado, nombre vacío o hash inválido no mutan la bóveda |
| 2.16 | Directorio | Búsqueda por nombre, código, ID externo o etiqueta; resumen con sesiones y fotos; nota vigente por `(createdAt, deviceId)` |
| 2.17 | Paciente existente | Una o varias fotos crean una sesión nueva para el paciente elegido, sin duplicarlo y actualizando `updatedAt`; un paciente inexistente no muta la bóveda |
| 2.18 | Evolución | Cada guardado agrega una revisión con el `parentId` vigente; texto vacío o sesión inexistente no mutan la bóveda |
| 2.19 | Archivar | Alternar `deleted` actualiza `updatedAt`; no borra revisiones ni adjuntos; un ID inexistente no muta la bóveda |
| 2.20 | Varias fotos | Agrega varios hashes a una sesión, deduplica por hash y no muta la bóveda si una foto falta o la sesión no existe |
| 2.21 | Alta con varias fotos | El selector inicial crea una única sesión con todas las fotos elegidas; deduplica hashes repetidos y rechaza una lista vacía sin mutar la bóveda |
| 2.22 | Historial de evoluciones | El expediente devuelve todas las revisiones ordenadas y marca una sola como vigente; la UI muestra el historial además de la nota vigente |
| 2.23 | Perfil profesional | Actualizar nombre, especialidad y matrícula recorta los campos y conserva la bóveda original; nombre o matrícula vacíos no mutan nada; la especialidad es opcional |
| 2.24 | KDF Android | El costo móvil (32 MiB × 2) es menor que el de escritorio y sigue dentro del rango aceptado por el formato |
| 2.25 | Zona corporal | Asignar o quitar la zona de una foto actualiza `updatedAt`; un hash inexistente no muta la bóveda |

---

## 3. Medios

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 3.1 | Orientación EXIF | Las 8 orientaciones quedan derechas después del pipeline |
| 3.2 | Metadatos | Ningún EXIF/GPS/XMP/ICC sobrevive |
| 3.3 | Alfa | PNG con transparencia se compone sobre blanco sin halos |
| 3.4 | Tamaño | Imagen > 40 MB o > 50 MP se rechaza con error claro |
| 3.5 | Dimensiones | Clínica ≤ 2048 px de eje mayor (nunca amplía); miniatura ≤ 320 px |
| 3.6 | Peso | 15 fotos clínicas reales promedian ≤ 450 KB (valida el ADR 0011) |
| 3.7 | Deduplicación | La misma foto ingerida dos veces produce un solo par de blobs |
| 3.8 | Integridad | Alterar un blob cifrado se detecta al descifrar |
| 3.9 | Hash | El nombre coincide con SHA-256 del claro |
| 3.10 | Formatos | JPEG, PNG, WebP, TIFF, BMP y GIF se aceptan; HEIC/AVIF se rechazan con error claro |
| 3.11 | Captura Android | Un base64 válido dentro de los límites se ingesta; base64 inválido o demasiado grande se rechaza sin escribir |

---

## 4. Sincronización

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 4.1 | Conmutatividad | Importar A→B o B→A produce el mismo estado |
| 4.2 | Idempotencia | Importar el mismo `.zip` dos veces no cambia nada |
| 4.3 | Unión de revisiones | Notas de ambos dispositivos se conservan todas |
| 4.4 | Bifurcación | Dos hijos del mismo `parentId` se detectan y se marcan |
| 4.5 | LWW con empate | Mismo `updatedAt` → gana el `deviceId` mayor de forma determinista |
| 4.6 | Zip-slip | `../evil`, rutas absolutas y enlaces simbólicos se rechazan |
| 4.7 | Nombres | Archivos fuera de la lista permitida se rechazan |
| 4.8 | Bóveda ajena | Un `.zip` con otra DEK se rechaza sin tocar el disco |
| 4.9 | Sin medios | Un `.zip` sin fotos aplica el merge y reporta las faltantes |
| 4.10 | Interrupción | Cortar entre medios y `vault.enc` deja huérfanos, nunca bóveda rota |
| 4.11 | Sin estado local | El paquete generado no contiene `media/!estado.local` nunca |
| 4.12 | `inc` | Incluye `vault.enc` completo y los medios presentes sin entrada en `exported` |
| 4.13 | Exportación fallida | Un `.zip` que no termina bien no agrega entradas a `exported`; el siguiente `inc` vuelve a incluir esos medios |
| 4.14 | Exportación `full` | Incluye manifiesto, `key.enc`, `recovery.enc`, `vault.enc` y los medios referenciados presentes; no incluye `media/!estado.local`; registra `exported` solo al terminar |
| 4.15 | Restauración en equipo nuevo | Un paquete `full` se valida y abre con la contraseña existente; escribe medios y luego la bóveda; informa medios faltantes |
| 4.16 | Contraseña incorrecta al restaurar | El paquete no se escribe ni modifica el destino |
| 4.17 | Restauración sobre bóveda existente | Se rechaza sin tocar la bóveda local |
| 4.18 | Exportación `inc` | Incluye `vault.enc` completo y solo los medios sin entrada en `exported`; no incluye claves |
| 4.19 | Merge conmutativo | Importar A→B o B→A deja el mismo contenido (salvo `deviceId` local) |
| 4.20 | Merge idempotente | Importar el mismo paquete dos veces no agrega revisiones ni adjuntos |
| 4.21 | Bifurcación | Dos revisiones con el mismo `parentId` se conservan y se marca la sesión con conflicto |
| 4.22 | Paquete ajeno | Un paquete de otra DEK se rechaza antes de escribir `vault.enc` |
| 4.23 | Medios faltantes | El merge se aplica igual y reporta cuántas fotos faltan |
| 4.24 | Resolución de conflicto | Elegir una versión agrega una revisión de merge con `mergedFrom`; no borra originales y el conflicto desaparece |
| 4.25 | Exportación directa | Escribir el `.zip` en un descriptor sin temporal produce un paquete válido y restaurable |

Las pruebas 4.1 a 4.5 se escriben como **propiedades** (generación aleatoria de historiales), no
como casos fijos.

---

## 5. Retención y liberación

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 5.1 | Archivar | La sesión desaparece de la vista activa y sigue en "Mostrar archivados" |
| 5.2 | Texto | Ninguna operación borra una revisión de nota |
| 5.3 | Sesión activa | Nunca se libera un medio referenciado por una sesión activa |
| 5.4 | Blob compartido | Si dos sesiones usan el hash y una está activa, no se libera |
| 5.5 | Miniatura | Tras liberar, `t_<hash>.enc` sigue existiendo y se muestra |
| 5.6 | Marcador local | Ni `purged` ni `exported` se escriben en `vault.enc` ni se propagan en el `.zip` |
| 5.7 | Restauración | Restaurar un `full` desde escritorio devuelve las fotos liberadas |
| 5.8 | Objetivo | "Liberar 300 MB" libera ≥ 300 MB o todo lo liberable, y lo informa |
| 5.9 | Orden | Libera de más antiguo a más reciente |
| 5.10 | Escritorio | No existe comando de liberación en la compilación de escritorio |
| 5.11 | Sin exportar | Una foto sin entrada en `exported` no se ofrece ni se libera, aunque la sesión esté archivada |

---

## 6. Verificación manual en dispositivo

No automatizable hoy; se registra en la matriz de dispositivos (Android 8 a 15, al menos un equipo
de gama baja).

| # | Prueba | Criterio |
| :--- | :--- | :--- |
| 6.1 | Sin `DCIM` | Tras capturar, no hay archivos nuevos en `DCIM`, `Pictures` ni caché |
| 6.2 | `FLAG_SECURE` | Captura de pantalla bloqueada, incluida la tarjeta de las 12 palabras |
| 6.3 | Segundo plano | La cámara se libera y la bóveda se bloquea en el mismo evento |
| 6.4 | Permiso de cámara | Denegar y conceder después deja la UI en estado coherente |
| 6.5 | `getUserMedia` | Disponible en el WebView de cada dispositivo objetivo |
| 6.6 | Comparador | 60 fps con dos imágenes de 2048 px; sin fugas de `ObjectURL` |
| 6.7 | Rotación y proceso muerto | Reconectar la cámara y volver a desbloquear sin estado inconsistente |
| 6.8 | Red | Con la bóveda abierta, la app no emite pedidos a hosts externos; `connect-src` solo permite IPC |
| 6.9 | Lentes | Si hay varias cámaras traseras, el selector cambia de lente; si hay una sola, no aparece |
| 6.10 | Zoom y foco | 1×/2× no rompen el encuadre; el foco continuo funciona y tap-to-focus no bloquea si falta soporte |
| 6.11 | Linterna | Enciende, apaga al disparar y no queda encendida al salir |
| 6.12 | Orientación | Una foto horizontal y una vertical quedan derechas; “Rotar 90°” corrige el caso raro |
| 6.13 | Transporte | La captura a 2048 px llega a Rust en menos de 1,5 s en el equipo objetivo (ADR 0013) |
| 6.14 | Indicador de cámara | Se apaga al disparar, al bloquear y al pasar a segundo plano |
| 6.15 | Selector Android | Elegir una foto de la galería devuelve un `content://` y la app la ingesta sin error de ruta |
| 6.16 | Captura múltiple | Desde una sesión, “Capturar fotos” permite tomar varias y agregarlas juntas al terminar |
| 6.17 | Zona corporal | Tocar una miniatura y elegir una zona del mapa actualiza la foto y se conserva al reabrir |
| 6.18 | Exportar Android | Guardar el `.zip` desde Android en Descargas o Drive produce un archivo mayor que 0 B y se puede volver a importar |
| 6.19 | Tema claro/oscuro | El botón Sol/Luna cambia todos los colores, la elección se conserva al reabrir y el visor de captura sigue oscuro |
| 6.20 | Zoom del visor | Una foto se puede acercar y alejar con botones, rueda y pellizco, arrastrar para recorrerla y reiniciar a 100% |

---

## 7. Criterio de "terminado" por fase

| Fase | Terminado cuando |
| :--- | :--- |
| 2 — Núcleo | Pasan todas las pruebas de §1 y §2 |
| 3 — Medios | Pasan §3 y se confirmó el presupuesto real de tamaño |
| 4 — Vistas | Flujo completo de consultorio en Android, sin sync ni informes |
| 5 — Sync | Pasan §4 y §5 completas |
| 6 — Informes | PDF con acentos, ñ y WebP; metadatos saneados |
| 7 — Endurecimiento | Pasa §6 en la matriz de dispositivos |
