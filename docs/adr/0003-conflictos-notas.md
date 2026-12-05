# ADR 0003 — Conflictos en notas clínicas

**Estado:** Aceptada · **Fecha:** 2026-12-05

## Contexto

`SKILL.md` §5 propone Last-Write-Wins por `updatedAt` para todo el modelo. Aplicado a la
evolución clínica (`notes`), LWW significa que dos ediciones concurrentes de la misma nota
dejan **una sola versión**: la otra desaparece sin aviso. Para datos clínicos eso no es un
detalle de implementación, es pérdida de información con implicancia legal y asistencial.

Además, LWW a nivel de sesión contamina el resto: perder una edición de nota arrastra también
la fecha, las etiquetas y los adjuntos que otra persona agregó en paralelo.

## Decisión

Las notas clínicas son **revisiones inmutables tipo *append-only***. Las ediciones nunca
sobrescriben: agregan.

### 1. Modelo

```typescript
interface ClinicalSession {
  id: string;
  patientId: string;
  date: number;
  revisions: NoteRevision[];   // append-only, orden por createdAt
  attachments: MediaAttachment[];
  meta?: Record<string, string>;
  deleted: boolean;
  updatedAt: number;           // se recalcula al agregar revisión o adjunto
}

interface NoteRevision {
  id: string;                  // UUID v4 generado en el dispositivo autor
  parentId?: string;           // revisión sobre la que se editó
  deviceId: string;            // quién la creó
  createdAt: number;           // epoch ms
  text: string;                // NUNCA se modifica después de creada
  mergedFrom?: string[];       // si fue una resolución manual de conflicto
}
```

### 2. Merge

- Unión de revisiones por `id`. Es una operación **conmutativa e idempotente**: importar el
  mismo zip dos veces da el mismo resultado.
- La nota vigente para mostrar es la revisión con mayor `(createdAt, deviceId)`, pero eso es
  solo presentación, no verdad almacenada.

### 3. Detección de conflicto

Dos revisiones con el mismo `parentId` forman una **bifurcación**: dos personas editaron desde
el mismo punto sin verse. No se elige ganadora automáticamente. Se muestra un aviso en el
expediente ("hay dos versiones de esta evolución") y ambas quedan accesibles.

Para v1.0 la resolución en UI es **elegir una** y crear una revisión nueva con
`parentId = punto de bifurcación` y `mergedFrom = [idA, idB]`. El merge manual completo
(editar un texto que combine ambas) llega en v1.1, pero **el texto nunca se pierde antes**.

### 4. `notes` deja de existir

Se elimina el campo `notes: string` del esquema. Mantenerlo como "copia de la última revisión"
es una invitación a que alguien lo escriba directamente y rompa el invariante. Toda lectura
pasa por una función que resuelve la revisión vigente.

### 5. Adjuntos

- Se agregan por unión de `MediaAttachment` por `hash`. Son inmutables.
- Quitar una foto en v1.0 no borra el blob: se marca `detachedRevisionId` en el adjunto y el
  blob sigue existiendo hasta la purga (ADR 0002 §8). Así el expediente histórico no cambia
  retroactivamente.
- El resto de los campos de la sesión (fecha, `meta`) sigue LWW por `updatedAt`.

### 6. Borrado

- `deleted = true` por LWW. Una sesión borrada conserva sus revisiones.
- Un borrado concurrente con una edición nueva: gana el `updatedAt` mayor, pero como la edición
  es una revisión, el texto agregado sigue existiendo y es recuperable. El peor caso es una
  sesión oculta con datos completos, no datos destruidos.

### 7. Beneficio colateral

El histórico de revisiones es, de hecho, un registro de cambios: la auditoría de v1.1 se
construye sobre esta estructura en lugar de sobre un log paralelo.

## Consecuencias

- **Positivas:** cero pérdida silenciosa de texto clínico; el merge es trivial de razonar y de
  testear por propiedades; la auditoría futura queda casi gratis.
- **Negativas:** `vault.enc` crece con cada edición (texto, no medios: despreciable en la
  práctica); la UI debe mostrar estado de conflicto, lo que agrega una pantalla o banner;
  el borrado real de una nota requiere purga explícita.
- **Deuda:** resolución de conflictos asistida y compactación de revisiones antiguas quedan para
  v1.1.

## Alternativas descartadas

- **LWW con copia de conflicto adjunta:** más barato, pero el conflicto queda como un texto
  pegado que nadie revisa; la nota "vigente" puede ser la equivocada sin que se note.
- **CRDT de texto (RGA/Automerge):** técnicamente elegante para edición colaborativa en vivo;
  sobredimensionado para un usuario que edita en un dispositivo por vez, y agrega una
  dependencia difícil de auditar.
- **Bloquear la edición por bloqueo de sesión:** requiere conectividad, que es justamente lo que
  el producto no tiene.
