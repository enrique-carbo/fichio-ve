# DESIGN.md — Sistema de diseño y experiencia clínica

Identidad visual, arquitectura de vistas y flujos de **Fichio VE**, diseñada como un **cuaderno
visual seguro** para usar de pie en el consultorio (Android) y para analizar sentado en el
escritorio.

---

## 1. Principios

- **Fidelidad relativa, no absoluta.** La paleta neutra evita alterar la percepción de piel y
  mucosas, pero la imagen pasa por WebP con pérdida y pierde el perfil de color (ADR 0011). La app
  sirve para comparar evolución, no como referencia colorimétrica. Nunca presentar una imagen como
  evidencia de color.
- **Roles distintos, interfaces distintas.** Android captura; el escritorio informa. No es la
  misma app con otro tamaño de pantalla (ADR 0008 §6).
- **Velocidad de consultorio:** capturar una foto y dictar la evolución debe tomar menos de 15
  segundos.
- **Nada destructivo a un toque.** Archivar es reversible y está cerca; liberar espacio es
  irreversible y vive en mantenimiento.
- **El estado vacío también informa.** Toda pantalla dice qué hacer cuando no hay nada que mostrar.

---

## 2. Paleta y tokens

La paleta deriva del logo de Fichio VE: azul marino `#162243` y azul claro `#D5DFF2`. Los tokens
son semánticos y cada tema define sus valores en `src/index.css`; el código usa `bg-canvas`,
`text-fg`, `border-line`, `bg-accent`, etc. Nunca se escriben colores literales en los componentes.

| Token | Rol | Claro | Oscuro | Uso |
| :--- | :--- | :--- | :--- | :--- |
| `--f-canvas` | Fondo | `#F3F6FC` | `#0A1020` | Pantalla y visor |
| `--f-surface` | Tarjetas | `#FFFFFF` | `#121B30` | Listados, barras |
| `--f-elevated` | Inputs, modales | `#EAF0F9` | `#1A2541` | Campos y controles |
| `--f-line` | Divisores | `#DCE4F2` | `#24304F` | Líneas de 1 px |
| `--f-line-strong` | Bordes activos | `#C3D0E6` | `#33436A` | Hover y foco |
| `--f-fg` | Texto | `#162243` | `#EDF1FA` | Nombres, notas |
| `--f-fg-muted` | Metadatos | `#4E5F82` | `#A6B4D1` | Fechas, etiquetas |
| `--f-fg-subtle` | Texto terciario | `#5A6A88` | `#7D8BA9` | Ayudas, placeholders |
| `--f-accent` | Acción primaria | `#2E4C8A` | `#6D8CD8` | Captura, desbloquear, confirmar |
| `--f-on-accent` | Texto sobre acento | `#FFFFFF` | `#0A1020` | Contraste de la acción primaria |
| `--f-accent-soft` | Acento en texto/icono | `#24407A` | `#A3BCF5` | Enlaces, iconos activos |
| `--f-privacy` | Modo Privacidad | `#8A5A00` | `#FBBF24` | Anonimización activa |
| `--f-danger` | Destructivo | `#B91C1C` | `#F87171` | Liberar espacio, errores |

**Tema claro y oscuro.** El tema inicial sigue al sistema. El botón Sol/Luna de la cabecera permite
elegir el otro y la preferencia se recuerda en `localStorage` (`fichio-theme`); es el único uso de
`localStorage` y no contiene datos clínicos. El visor de captura permanece oscuro en ambos temas
porque es la cámara, no una superficie de la app. Todos los pares texto/fondo cumplen contraste
≥ 4.5:1.

Tiles y radios: tarjetas `rounded-xl`, sombra solo en elementos flotantes, sin gradientes ni
animaciones decorativas.

### 2.1 Iconografía

**Librería: [Lucide](https://lucide.dev) (`lucide-react`).** Trazo lineal, consistente y sin relleno.
Se importa por icono (`import { Camera } from "lucide-react"`) para que el *bundler* elimine el
resto; no hay fuente de iconos ni sprite.

| Propiedad | Regla |
| :--- | :--- |
| Trazo | `strokeWidth={2}`, nunca relleno ni duotono |
| Tamaños | `16` en metadatos y texto en línea · `20` en botones · `24` en barras y cabeceras |
| Color | `currentColor`, hereda del token de texto; acento solo en la acción primaria |
| Alineación | Centrado óptico, no óptico-geométrico; `shrink-0` para que no se deforme |
| Animación | Ninguna, salvo `spin` en un estado de carga real |

**Reglas de uso:**

- **Nunca un icono solo sin etiqueta accesible.** Si el botón no tiene texto, lleva `aria-label`.
- **Icono solo cuando el significado es universal:** volver, cerrar, buscar, cámara.
- **Acciones destructivas o ambiguas llevan icono + texto.** "Liberar espacio" nunca es un tenedor
  suelto.
- **Sin emojis en la interfaz.** Un emoji cambia de forma entre dispositivos y rompe la consistencia
  clínica.
- **Una sola familia.** No se mezclan Lucide con iconos de otra librería ni con SVG sueltos.

**Mapa curado por flujo** (no se improvisa un icono fuera de esta lista sin justificarlo):

| Flujo | Iconos |
| :--- | :--- |
| Bóveda | `Lock` `Unlock` `KeyRound` `ShieldCheck` |
| Directorio | `Search` `User` `UserPlus` `ChevronRight` |
| Captura | `Aperture` `SwitchCamera` `Zap` `RotateCcw` `Check` `X` |
| Sesión y expediente | `Calendar` `Tag` `FileText` `MessageSquare` |
| Comparador | `Columns2` `MoveHorizontal` `ZoomIn` `ZoomOut` `Maximize2` |
| Visor de fotos | `ZoomIn` `ZoomOut` `Maximize2` `X` |
| Informes | `FileDown` `FileText` `Printer` |
| Sincronización | `Upload` `Download` `RefreshCw` `HardDrive` `CloudOff` |
| Mantenimiento | `Archive` `ArchiveRestore` `Trash2` `Gauge` |
| Privacidad | `Eye` `EyeOff` |
| Tema | `Sun` `Moon` |
| Estados | `AlertTriangle` `Info` `CheckCircle2` `XCircle` |

**Coherencia con los invariantes:** el icono de borrado (`Trash2`) aparece únicamente en la
confirmación de "Liberar espacio". Archivar usa `Archive`, nunca `Trash2`, porque no destruye. Si
aparece un `Trash2` en otra pantalla, es un error de diseño, no de criterio.

---

## 3. Vistas por plataforma

### Android — entrada

- Cabecera responsive: en pantallas angostas la marca va arriba y las acciones (Capturar, Exportar,
  Perfil, Bloquear) se acomodan en una grilla de dos columnas.
- Todo el contenido respeta los **safe-area insets** de Android: la barra de navegación y la de
  estado no tapan botones ni textos.

1. **Bóveda** (desbloqueo y recuperación con 12 palabras)
2. **Directorio** (pacientes, búsqueda, captura rápida)
3. **Captura** (visor, *ghost overlay*, confirmación y asignación)
4. **Expediente liviano** (línea de tiempo, ver foto, archivar)

### Escritorio — persistencia e informes

1. **Restaurar** (solo si no hay bóveda local) o **desbloqueo**
2. **Directorio** (búsqueda amplia, filtros, archivados)
3. **Expediente** (línea de tiempo, revisiones, metadatos)
4. **Comparador** (cortina, lado a lado, zoom sincronizado)
5. **Informes** (vista previa y exportación `.pdf` / `.md`)
6. **Mantenimiento** (uso de disco, sincronización, archivados)

El comparador completo y los informes **no existen en Android**. El teléfono no es un lugar de
análisis; es donde se toma la foto.

---

## 4. Flujos Android

### A. Inicialización y recuperación

1. **Primer uso:** el profesional define contraseña y, opcionalmente, sus datos de cabecera
   (nombre, especialidad, matrícula). La app crea la bóveda. **No existe creación en escritorio.**
2. **Tarjeta de respaldo:** grilla numerada del 1 al 12 con las palabras BIP-39 (lista inglesa),
   alto contraste, con *"Ya guardé mis 12 palabras en un lugar seguro"*. `FLAG_SECURE` impide
   fotografiarla desde otra app; el texto pide anotarla a mano.
3. **Recuperación:** enlace *"¿Olvidé mi contraseña"* → 12 campos con autocompletado del
   diccionario BIP-39 → nueva contraseña. Si la frase tiene una palabra fuera de la lista o un
   checksum inválido, se avisa; si es válida pero no abre, el mensaje no puede afirmar si fue la
   frase o un archivo dañado (DATA-FORMAT §8).

### B. Directorio

- Buscador instantáneo por nombre, `code`, `externalId` o etiquetas.
- Botón principal: **Capturar** (acción primaria, siempre visible).
- Barra inferior: *Pacientes* · *Capturar* · *Sincronizar*.
- Cada fila muestra nombre o `code` (según Modo Privacidad), última sesión y cantidad de fotos.
- Estado vacío: *"Todavía no hay pacientes. Creá uno al capturar la primera foto."*

### C. Captura

- Visor a pantalla completa con `getUserMedia`; los frames nunca tocan disco.
- **Ghost overlay:** la foto de la sesión anterior del paciente, semitransparente y con opacidad
  ajustable. Es la razón de existir del flujo: repetir el encuadre.
- **Controles por capacidad:** solo se muestran los que el equipo soporta. Ninguno bloquea la
  captura.
  - Selector de lente trasera si hay más de una cámara identificable.
  - Zoom **1× / 2×** digital; el 2× permite alejar el teléfono y corregir perspectiva, no agrega
    detalle real.
  - Enfoque continuo por defecto; **tap-to-focus** si el driver lo soporta.
  - **Linterna** si el equipo expone `torch`; se apaga al disparar y al salir.
  - **Temporizador de 2 s** opcional y botón de obturador grande. La tecla de volumen queda para
    una evaluación nativa posterior.
- **Orientación:** al disparar se lee `screen.orientation.angle` y la foto se rota antes de
  enviarse. La vista previa permite **Rotar 90°** si hace falta.
- La cámara se detiene **inmediatamente después del disparo**, al bloquear, al pasar a segundo
  plano y al desmontar la vista.
- Los controles inferiores de la captura respetan la barra de navegación de Android.
- Post-captura: vista previa, **repetir** o **confirmar**. Confirmar abre la tarjeta de sesión.
- Asignación: paciente existente (buscador) o nuevo (nombre + código autogenerado `PAC-####`).
- **Capturar para una sesión:** desde una sesión existente, **Capturar fotos** permite tomar
  varias fotos seguidas y agregarlas juntas a esa sesión, con el mismo resultado que
  **Agregar fotos**. Cada toma confirmada se suma a la lista; el encabezado muestra **Guardar N**
  y la cámara se reabre para la siguiente.
- **Agregar desde archivo:** acción secundaria que abre el selector nativo del sistema. Sirve para
  fotos previas o de equipos externos (dermatoscopio, radiografía). No hay guía de encuadre en este
  camino. La ruta de origen no se guarda.

### D. Sesión y dictado

- **Auto-focus** en la evolución clínica al confirmar la foto.
- Fuente mínima de `16px` (`text-base`) para evitar el zoom automático del WebView y desplegar el
  teclado con dictado del sistema.
- Campo amplio (`min-h-[120px]`), sin etiquetas intrusivas, placeholder *"Dictá o escribí la
  evolución clínica…"*.
- El texto vive en memoria hasta guardarse cifrado.
- La evolución es *append-only*: al guardar se agrega una revisión nueva y el expediente muestra
  la vigente más un **historial desplegable** con las anteriores, sin borrar ninguna.

### E. Archivar

- Acción en el expediente, a un toque, con aclaración: **"Se conserva en el historial clínico"**.
- Nunca dice "Eliminar".
- Si la sesión tiene un conflicto de nota sin resolver, se puede archivar igual, pero el conflicto
  sigue visible en "Mostrar archivados".

### F. Mantenimiento y liberar espacio

- Muestra el uso: *"340 MB de fotos · 2,1 MB de datos"* sobre un presupuesto de 2 GB.
- Aviso no bloqueante al 80 %; sugerencia firme al 100 %. **Nunca impide capturar.**
- **Liberar espacio:** se elige un objetivo ("dejar la base en 700 MB"), la app propone las fotos
  más antiguas de sesiones archivadas **que ya fueron exportadas**, muestra cuántas y cuántos MB, y
  pide confirmación. Conserva las miniaturas.
- Si hay fotos sin exportar, no las propone: explica que primero hay que exportarlas. La app no
  usa "a salvo"; muestra "exportada el \<fecha\>" y "N fotos sin exportar".
- Las sesiones activas nunca se tocan.

---

## 5. Flujos de escritorio

### A. Primer inicio

- Única acción: **"Restaurar bóveda desde `.zip`"**. Sin botón de crear.
- Se elige un paquete **`full`**, se ingresa la contraseña que ya usa el teléfono y la app valida
  el paquete antes de escribir nada. Si la contraseña o el archivo fallan, no se toca el disco.
- Si ya hay bóveda local, va directo al desbloqueo.

### A2. Ingesta

- **Selector nativo como camino principal**: elegir uno o varios archivos, asignarlos a un paciente
  y, opcionalmente, a una sesión nueva. Todas las fotos elegidas se guardan en una misma sesión.
- Webcam opcional, con el mismo visor y overlay que Android.
- Vista previa con el encuadre final antes de confirmar; el original no se toca.

### A3. Perfil profesional

- Acción **Perfil** en la cabecera, disponible con la bóveda abierta.
- Un único perfil por bóveda porque la app es de un solo usuario.
- Campos: **nombre y apellido**, **especialidad** (opcional) y **matrícula / registro**.
- Nombre y matrícula son obligatorios: son la cabecera de los informes PDF y Markdown.
- Se guarda cifrado dentro de `vault.enc`; la UI aclara que el perfil encabeza los informes.

### B. Directorio y expediente

- Directorio con filtros y contador de archivados.
- Expediente: cabecera con nombre, `code`, `externalId`, interruptor **Modo Privacidad**.
- Línea de tiempo con fecha, estado de la nota (vigente / *editada* / **conflicto**), adjuntos y
  marcador de imagen liberada si la miniatura existe sin el original.
- En conflicto, se muestran las versiones enfrentadas y se puede **elegir una**. La elección crea
  una revisión de merge con `mergedFrom`; las anteriores se conservan.
- Tocar una miniatura abre la foto clínica a tamaño completo; la ruta del original no se guarda.
  El visor permite **zoom 1×–5×** con botones, rueda o pellizco, paneo con arrastre y reinicio. El
  zoom es digital: no agrega detalle que la foto no tenga.
- Cada foto puede tener una **zona corporal** opcional. Se asigna desde la miniatura o antes de
  guardar una foto pendiente, con un mapa anterior/posterior.
- Filtro **"Mostrar archivados"** con marca visual.

### C. Comparador

- Selección de dos sesiones (*inicial* vs *control*).
- **Split slider** arrastrable y **lado a lado**.
- Zoom y paneo sincronizados.
- Sin ampliación más allá del 100 %: prometer detalle que no está sería deshonesto.

### D. Informes

- Desde una sesión o desde el comparador.
- Vista previa antes de exportar.
- Aviso permanente en la pantalla de exportación: **"Este informe sale sin cifrar. Guardalo en un
  lugar seguro."** Sin casilla de "no volver a mostrar".
- En Modo Privacidad, advertencia adicional: *"Las fotos pueden identificar al paciente."*
- Formatos: PDF (formal, con imágenes) y Markdown (texto limpio para pegar).

### E. Sincronización y mantenimiento

- **Exportar** desde la cabecera: elegir **paquete completo** o **incremental**, con selector de
  destino. El completo sirve para un equipo nuevo; el incremental envía la bóveda y las fotos que
  todavía no salieron.
- **Importar paquete** desde el directorio: aplica el merge sobre la bóveda abierta y reporta
  pacientes, sesiones, revisiones, fotos, conflictos y medios faltantes.
- Una sesión con dos revisiones que comparten `parentId` muestra el badge **Conflicto**; ambas
  versiones quedan visibles y el usuario puede elegir una. La elección agrega una revisión de
  merge; no se borra ninguna versión anterior.
- El `.zip` contiene la bóveda cifrada; la UI aclara que hay que guardarlo en un lugar seguro.
- Si faltan fotos liberadas, avisar antes de exportar: *"Faltan N fotos liberadas en el teléfono.
  Este paquete no las incluye."*
- Mostrar uso de disco y "N fotos sin exportar", sin herramienta de liberación: **en escritorio no
  se borra nada.**

---

## 6. Estados de error

| Situación | Mensaje | Acción |
| :--- | :--- | :--- |
| No se pudo abrir | "No se pudo abrir la bóveda. Puede ser la contraseña/frase o el archivo." | Reintentar · 12 palabras · restaurar `.zip` |
| Frase inválida (palabra o checksum) | "Alguna de las 12 palabras no es correcta." | Volver a intentar |
| Cabecera inválida | "El archivo de la bóveda está dañado." | Restaurar respaldo si existe · restaurar `.zip` |
| Paquete de otra bóveda | "Este paquete pertenece a otra bóveda." | Cancelar |
| Disco lleno | "No hay espacio para guardar." | Liberar espacio · exportar |
| Archivo no soportado | "No se pudo leer la imagen." | Elegir otro archivo |
| Archivo demasiado grande | "La imagen supera el límite (40 MB)." | Reducirla fuera de la app |
| Conflicto de nota | "Hay dos versiones de esta evolución." | Ver ambas · elegir una |
| Imagen liberada | "Imagen liberada el 12/03/2027." | Sincronizar desde escritorio |
| Media faltante | "Esta imagen no está en este dispositivo." | Sincronizar |
| Exportación pendiente | "N fotos sin exportar." | Exportar |

Los avisos globales de éxito y de error son descartables: cada uno tiene una **X** para cerrarlo
sin esperar a la próxima acción.

---

## 7. Privacidad en pantalla

- **Modo Privacidad** oculta `fullName` y `externalId`; muestra `code`.
- No altera imágenes y lo dice al exportar.
- `FLAG_SECURE` en Android: sin capturas de pantalla ni miniatura en recientes.
- El portapapeles solo recibe texto por acción explícita ("copiar nota").

---

## 8. Ergonomía y accesibilidad

- Objetivos táctiles de 44 px como mínimo.
- Contraste ≥ 4.5:1 en texto; los estados no dependen solo del color.
- Ningún flujo crítico requiere más de 3 toques desde el directorio.
- La app se puede usar con una mano: acciones primarias en el tercio inferior.
- Nada de menús profundos: si una función necesita un submenú, probablemente no pertenece al MVP.
