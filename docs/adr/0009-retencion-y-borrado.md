# ADR 0009 — Retención, borrado y ciclo de vida de los medios

**Estado:** Aceptada · **Fecha:** 2026-12-05 · Revisada tras los ADR 0011 y la definición de roles por plataforma

## Contexto

El esquema define `deleted: boolean` y nada más. Eso deja sin responder qué pasa con los datos y,
sobre todo, deja abierto el crecimiento: si nada se destruye nunca, la base crece de forma
monótona, y esa fue una restricción explícita del producto ("no puede crecer de forma
indefinida").

Los roles ya están definidos y simplifican la decisión: **el teléfono es el dispositivo de entrada;
el escritorio es la base de datos persistente y el generador de informes.** El escritorio nunca
libera imágenes. Eso significa que la copia completa existe siempre en un solo lugar, y que
cualquier liberación es, por construcción, una operación local del teléfono.

La clave es que **el peso no está donde parece**:

| Dato | Tamaño típico | Crecimiento |
| :--- | :--- | :--- |
| Texto de una evolución | ~0,5-2 KB | Despreciable |
| Una foto clínica (ADR 0011) | ~200 KB | Es todo el problema |

Diez mil evoluciones pesan menos de 20 MB. Mil fotos pesan 200 MB. Por lo tanto, la política de
retención no tiene que ser la misma para los dos: **el registro clínico se conserva, el anexo
fotográfico se puede administrar.**

Y el alcance declarado lo habilita: la app es una herramienta de apoyo, no la historia clínica
oficial. El expediente completo vive en el sistema principal del profesional; acá vive el
seguimiento visual.

## Decisión

### 1. Los registros no se destruyen: se archivan

- "Archivar" marca `deleted = true`. La sesión sale de la línea de tiempo.
- El **texto de las revisiones nunca se borra** (ADR 0003). Ocupa megabytes en toda la vida de la
  app y es el dato clínico.
- Existe un filtro **"Mostrar archivados"** en el expediente. Sin él, archivar sería indistinguible
  de borrar para el usuario y volveríamos a la mentira.
- El dashboard de mantenimiento informa cuántas sesiones hay archivadas.
- Si una sesión archivada tiene una **bifurcación de nota sin resolver** (ADR 0003), el conflicto no
  se vuelve invisible: el filtro "Mostrar archivados" la marca y la pantalla de mantenimiento
  muestra un contador. Archivar no se bloquea, pero un texto en disputa no puede quedar fuera de la
  vista.

### 2. La liberación es local al dispositivo: el teléfono libera, el escritorio conserva

El teléfono es la copia de trabajo y el escritorio es el archivo. Liberar espacio en el celular
**no afecta la copia del escritorio**: el blob sigue guardado ahí y un día se puede recuperar
restaurando un `.zip` completo.

Esto obliga a un cambio de esquema importante: **el estado de liberación no puede vivir en
`vault.enc`**. Si `purgedAt` viajara dentro de la bóveda, el escritorio recibiría el aviso y
ocultaría una foto que sigue teniendo. La bóveda ignora qué copias locales existen.

```typescript
// Esquema compartido: igual para todos los dispositivos.
interface MediaAttachment {
  hash: string;
  thumbHash: string;   // igual a hash; la miniatura no tiene hash propio
  label?: string;
  createdAt: number;
  // sin purgedAt: el registro no sabe qué blobs tiene cada dispositivo
}
```

```typescript
// Archivo local, cifrado con la DEK, nunca incluido en el .zip.
// media/!estado.local
interface LocalState {
  purged:   { hash: string; freedAt: number; bytes: number }[];
  exported: { hash: string; exportedAt: number }[];   // enmienda §3.2
}
```

- La UI deduce el estado de cada adjunto así:
  - existe el blob clínico → se muestra normalmente;
  - falta el blob clínico pero figura en `purged` → se muestra la miniatura conservada
    con la marca "imagen liberada el 12/03/2027";
  - falta el blob clínico y **no** figura en el archivo local → "no disponible en este
    dispositivo, sincronizá desde el escritorio".
- Distinguir los dos casos evita un mensaje incorrecto: una liberación es una decisión tomada, una
  falta es una sincronización pendiente.
- El archivo local (`media/!estado.local`) se excluye explícitamente del `.zip` (ADR 0002) y se
  descarta al restaurar, porque describe este dispositivo y ningún otro.

### 3. La liberación se mide por tamaño, nunca por fecha

Herramienta **"Liberar espacio"**, **solo en Android** y fuera del flujo de consultorio. El criterio
es el espacio, no el calendario: una foto de hace dos años que el profesional todavía consulta no
se toca, y una de la semana pasada de una sesión archivada sí puede liberarse si hace falta lugar
—siempre que ya haya salido del teléfono (§3.2).

**Condición previa no negociable:** solo son elegibles los medios con entrada en `exported`
(DATA-FORMAT §5). Una foto que nunca salió en una exportación exitosa no se propone, no se
selecciona y no se libera, aunque la sesión esté archivada. Si el objetivo no se alcanza, la app
ofrece exportar primero.

1. Solo considera sesiones **archivadas** (las activas nunca se tocan).
2. Un blob se libera **solo si todas las sesiones que lo referencian están archivadas**. Un mismo
   blob puede estar en dos sesiones por deduplicación; si una está activa, no se toca.
3. Se elige un **objetivo**: "dejar la base en 700 MB" o "liberar 300 MB".
4. El orden de liberación es **el más antiguo primero** (por `createdAt` del adjunto y, en empate,
   por `date` de la sesión), para que lo reciente quede intacto.
5. Muestra de antemano cuántas fotos, de qué sesiones y cuántos MB se liberarían.
6. Exige confirmación explícita; si faltan fotos por exportar, ofrece exportar el `.zip` ahora.
7. Al terminar informa cuánto se liberó y cuánto queda.

Se libera el blob clínico (`media/<hash>.enc`, ~200 KB) y **se conserva la miniatura**
(`media/t_<hash>.enc`, ~20 KB). Así el teléfono recupera ~90% del espacio pero la línea de tiempo
sigue mostrando la historia y el *ghost overlay* de la próxima captura sigue teniendo referencia
visual. Perder eso último volvería inútil el comparador desde el teléfono.

No se libera por antigüedad ni por un plazo: el criterio que el usuario entiende es el espacio que
le queda. Tampoco hay purga programada, ni temporizador, ni opción "borrar al archivar".

### 3.1 El escritorio no tiene herramienta de liberación

No es una opción deshabilitada ni un botón gris: **no existe**. En escritorio no hay ninguna ruta
de código que borre un blob, ni siquiera como mantenimiento. Si mañana aparece un bug de UI, no
tiene qué romper.

El escritorio sí puede archivar sesiones (es un cambio en la bóveda, no en el disco), pero nunca
libera medios.

### 3.2 Solo se libera lo que ya salió del dispositivo

Enmendado 2026-12-05. La versión original ofrecía exportar antes de liberar, pero no impedía
liberar una foto que nunca había salido del teléfono. Eso convierte un aviso en una pérdida
irreversible: el escritorio no la tiene y la frase BIP-39 no recupera datos, solo la clave.

La regla es simple: **"Liberar espacio" solo considera medios con entrada en `exported`**
(DATA-FORMAT §5). Si no hay suficientes, la app ofrece exportar primero y explica por qué. Una
foto sin exportar no se propone, no se selecciona y no se libera, ni siquiera si la sesión está
archivada. `exported` se actualiza solo cuando la exportación termina correctamente; un `.zip`
fallido no habilita nada.

### 4. Presupuesto y aviso

- Presupuesto por defecto: **2 GB**, ajustable en la pantalla de mantenimiento.
- Aviso no bloqueante al 80% del presupuesto; sugerencia firme al 100%.
- Nunca bloquea capturar ni guardar: una app que se niega a registrar una foto en el consultorio
  es peor que una llena.

### 5. Nada destructivo cerca del flujo diario

La única acción destructiva sobre medios **referenciados** es el botón de la herramienta de
liberación, con confirmación explícita. "Archivar" está en el expediente, a un toque, porque es
reversible. La recolección de blobs huérfanos **no referenciados** (ADR 0002 §8) es mantenimiento:
no puede perder una foto que la bóveda referencia.

## Consecuencias

- **Positivas:** el crecimiento queda acotado sin destruir el registro clínico; el usuario controla
  cuándo y cuánto se libera; el escritorio conserva el archivo completo; un restaurar desde `.zip`
  recupera lo liberado.
- **Positivas:** una foto sin exportar no se puede liberar (§3.2), así que la protección no depende
  de que el usuario lea un aviso.
- **Positivas:** los informes se generan en escritorio, que nunca libera medios, así que **un informe
  nunca muestra una imagen faltante** por causa de la liberación. El marcador "imagen liberada" es
  propio de la vista del teléfono.
- **Positivas:** la liberación es local, así que no puede propagarse por error a otro dispositivo ni
  corromper el merge: la bóveda nunca deja de referenciar la foto, solo deja de estar en un disco.
- **Negativas:** el teléfono y el escritorio dejan de ser copias idénticas. Un `.zip` exportado
  desde el celular puede no incluir fotos liberadas; hay que avisarlo en la pantalla de
  exportación y no tratarlo como error.
- **Negativas:** si se pierde el escritorio después de liberar, esas fotos se pierden. El teléfono
  ya no las tiene y no hay otra copia.
- **Negativas:** al ordenar por antigüedad, si el profesional solo archivó sesiones recientes, la
  liberación tocará fotos recientes. La vista previa existe justamente para que eso no sea una
  sorpresa.
- **Negativas:** la app **no puede cumplir una solicitud de supresión total** de un paciente. El
  profesional resuelve eso en su sistema principal. Se documenta en `README.md` y
  `THREAT-MODEL.md`.
- **Deuda:** si aparece la necesidad legal de destrucción total, será un ADR nuevo con un comando
  separado y exportación obligatoria.

## Pendiente para cerrar

- [ ] Validar el presupuesto por defecto (2 GB) con uso real.

Decisiones menores adoptadas por defecto, revisables sin migración: los informes **no** incluyen
sesiones archivadas salvo que se pida explícitamente.
