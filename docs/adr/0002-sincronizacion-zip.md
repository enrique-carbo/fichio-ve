# ADR 0002 — Sincronización `.zip`

**Estado:** Aceptada · **Fecha:** 2026-12-05

## Contexto

`SKILL.md` menciona exportación `full` e `inc`, pero no define qué contiene cada una.
El modelo actual (una única `vault.enc` monolítica) hace imposible un incremental real de la
base de datos: la bóveda se descifra y se reescribe entera. Además faltan las piezas de estado
que un merge necesita: identidad de dispositivo y estado local de exportación.

También hay un problema de fondo no documentado: **dos bóvedas creadas por separado tienen
DEK distintas y no se pueden fusionar**. Un `.zip` solo es importable en una bóveda que
comparta la misma DEK.

## Decisión

### 1. Requisito de origen

Un `.zip` solo se importa en una bóveda con la **misma DEK**. En la práctica: el segundo
dispositivo se inicializa **restaurando** el `.zip` del primero, nunca creando una bóveda nueva
([ADR 0008](0008-origen-unico-boveda.md)). Si el DEK no coincide, el import aborta con "este
paquete pertenece a otra bóveda" antes de tocar nada.

### 2. Estado nuevo en la bóveda

```typescript
interface VaultData {
  schemaVersion: 1;
  deviceId: string;          // UUID v4, generado al crear o al restaurar la bóveda
  practitioner: PractitionerProfile;
  patients: Patient[];
  sessions: ClinicalSession[];
}
```

`deviceId` es el desempate del merge y el origen de cada revisión de nota (ADR 0003).

### 3. Semántica de los paquetes

| Tipo | Contenido |
| :--- | :--- |
| `full` | `manifest.json`, `key.enc`, `recovery.enc`, `vault.enc`, **todos** los `media/*.enc` referenciados que existan localmente |
| `inc` | `manifest.json`, `vault.enc` **completo**, y los medios presentes que **no** tengan entrada en `exported` |

> **Enmienda por [0009](0009-retencion-y-borrado.md):** el concepto "todos los medios" pasa a ser
> "todos los que existan en este dispositivo". Un teléfono que liberó espacio puede exportar un
> `full` incompleto; la UI lo advierte y el importador lo informa en vez de tratarlo como
> corrupción. La bóveda sigue referenciando la foto: es una falta local, no un borrado del
> registro.

El incremental **no** reduce el tamaño de la base: reescribe `vault.enc` completo. Solo ahorra
fotos. Esto se documenta explícitamente en `README.md` y en la UI ("Sincronización rápida:
envía solo fotos nuevas"), porque prometer lo contrario genera desconfianza.

No hay una marca de agua compartida en la bóveda: el estado local `exported` es la fuente para
saber qué medios faltan enviar (enmienda 2026-12-05).

> **Enmienda 2026-12-05 — `exported` local.** La selección original (`createdAt > lastExportAt`)
> usaba una marca de agua compartida que no responde "¿este dispositivo ya mandó este blob?" y que
> se desfasa tras un merge o un reloj mal configurado. Se agrega al `LocalState`
> (`media/!estado.local`) un conjunto `exported`:
>
> - Se registra por `hash` **solo** después de una exportación exitosa.
> - Un `inc` incluye los medios presentes sin entrada en `exported`.
> - Si el estado local falta o no descifra, se trata como vacío: el próximo `inc` incluye todo lo
>   presente. Más grande, nunca incompleto.
> - `exported` es local: no entra en la bóveda ni en el `.zip`, y se descarta al restaurar.
> - Se elimina `lastExportAt` de `VaultData` y del manifiesto: era estado del dispositivo dentro de
>   la bóveda compartida y quedó reemplazado por `exported`.
>
> Ver DATA-FORMAT §5 y ADR 0009 §3.2.

### 4. `manifest.json`

```json
{
  "manifestVersion": 1,
  "app": "fichio-ve",
  "type": "full",
  "deviceId": "…",
  "exportedAt": 1765000000000,
  "vaultSchemaVersion": 1,
  "media": [{ "hash": "…", "bytes": 214320 }]
}
```

El manifiesto va **en claro a propósito**: es lo que permite validar el paquete y detectar
faltantes sin la DEK. Costo asumido: un observador del zip ve cuántas fotos viajan y de qué
tamaño. Se documenta en `THREAT-MODEL.md` y no se mitiga (padding sería teatro).

`exported` es local; la selección de medios de un `inc` se hace contra él (enmienda 2026-12-05), no
contra un campo del manifiesto. `vaultSchemaVersion` es informativo: el valor autoritativo es el
`schemaVersion` del JSON, autenticado por el tag.

### 5. Import en dos etapas

1. **Validación defensiva:** rechazar rutas con `..` o `/`, aceptar solo los nombres exactos
   (`manifest.json`, `key.enc`, `recovery.enc`, `vault.enc`, `media/<64 hex>.enc`,
   `media/t_<64 hex>.enc`), imponer un tamaño máximo total y por entrada, y descomprimir sin
   seguir enlaces.
   `media/!estado.local` **no** forma parte del formato: es estado local del dispositivo
   (ADR 0009 §2) y su ausencia de la lista es intencional.
2. **Medios primero:** se escriben los blobs que falten. Son direccionados por contenido, así que
   reescribir uno existente es inocuo. Un fallo aquí no corrompe la bóveda.
3. **Bóveda después:** merge en memoria, escritura atómica de `vault.enc`.

Si el proceso muere entre 2 y 3, quedan blobs huérfanos que el recolector elimina; nunca una
bóveda que referencia fotos inexistentes que acaban de escribirse.

### 6. Detección de medios faltantes

Tras el merge, el importador verifica que exista un blob local para cada `hash` referenciado.
Si falta alguno (porque el `.inc` se hizo con un estado `exported` desactualizado), la importación
**sí se aplica** pero se informa: "faltan N fotos; pedí una exportación completa desde el otro
dispositivo". No se revierte el merge: perder notas por una foto faltante sería peor.

### 7. Merge de registros

- `Patient`: Last-Write-Wins por `updatedAt`; desempate por `deviceId` si son iguales.
- `ClinicalSession`: unión de revisiones (ADR 0003); los campos escalares por LWW.
- `deleted: true`: LWW normal. Las revisiones de una sesión borrada **se conservan** hasta la
  purga, porque el borrado lógico es reversible y la nota es el dato clínico.
- Relojes: un `updatedAt` en el futuro (> 24 h) se acepta pero se advierte; rechazarlo podría
  bloquear ediciones legítimas de un dispositivo con hora mal configurada. Se documenta el
  riesgo en `THREAT-MODEL.md` en lugar de fingir que no existe.

### 8. Recolección de basura de medios

**Solo en Android.** La compilación de escritorio no ejecuta esta recolección (ADR 0009 §3.1).

Un blob se elimina físicamente solo si:

- no lo referencia ninguna sesión (ni siquiera borrada lógicamente), **y**
- tiene más de 30 días de antigüedad (margen para imports en curso), **y**
- la purga se ejecuta durante el desbloqueo, nunca durante una captura.

Los blobs compartidos entre pacientes son el mismo archivo; el conteo de referencias se calcula
en memoria al purgar, sin contador persistido.

> **Enmienda por [0009](0009-retencion-y-borrado.md):** se agrega una segunda vía de borrado
> físico, siempre explícita y nunca automática: la liberación de medios de sesiones **archivadas**
> hasta llegar a un objetivo de espacio elegido por el usuario (criterio por tamaño, no por fecha).
> Es **local al dispositivo**: se registra en `media/!estado.local` (cifrado, nunca exportado) y
> no se escribe en la bóveda. Lo demás de esta sección sigue igual.

## Consecuencias

- **Positivas:** contrato claro y verificable; el import no puede dejar la bóveda inconsistente;
  la identidad de dispositivo habilita el merge por revisión; el `inc` ya no depende del reloj ni
  de una marca de agua compartida, y la purga puede exigir que la foto haya salido antes.
- **Negativas:** el incremental se llama "incremental" pero reenvía la base completa; el zip
  revela cantidad y tamaño de fotos. `exported` crece con la cantidad de medios (decenas de bytes
  por foto).
- **Deuda:** no hay sincronización automática ni diferencial real de `vault.enc`; si la bóveda
  creciera mucho, habría que partir el modelo en registros cifrados independientes.

## Alternativas descartadas

- **Registros cifrados independientes desde v1:** permite incremental real, multiplica la
  complejidad de merge y de consistencia. Se posterga.
- **Merge en el servidor / cuenta de usuario:** contradice el diseño zero-knowledge sin cuentas.
- **Rechazar el paquete si falta un medio:** castiga al usuario por una foto, no por un dato
  clínico.
