# DATA-FORMAT.md — Formato en disco y en `.zip`

Definición de bytes de Fichio VE. Todo implementador de Rust debe poder leer este documento sin
consultar los ADRs; los ADRs explican **por qué**, este documento dice **qué**.

Convenciones: enteros **little-endian**, texto **UTF-8 sin BOM**, fechas **epoch en milisegundos
UTC**.

---

## 1. Inventario de archivos

```
app_data_dir/
├── key.enc                 # DEK envuelta con la contraseña
├── recovery.enc            # DEK envuelta con la frase BIP-39
├── vault.enc               # VaultData cifrado
└── media/
    ├── <sha256>.enc        # foto clínica cifrada
    ├── t_<sha256>.enc      # miniatura cifrada
    └── !estado.local       # estado local: liberados y exportados (no se sincroniza)
```

`<sha256>` es el hash hexadecimal en minúsculas del **claro** de la foto clínica: 64 caracteres.

---

## 2. Cabecera común (64 bytes)

Todo archivo cifrado empieza igual. Tamaño fijo a propósito: permite validar el archivo y leer los
parámetros KDF **antes** de derivar la clave.

| Offset | Bytes | Campo | Valor |
| ---: | ---: | :--- | :--- |
| 0 | 4 | `magic` | `"FICH"` (46 49 43 48) |
| 4 | 1 | `format_version` | `1` |
| 5 | 1 | `kind` | ver §3 |
| 6 | 1 | `flags` | `0` |
| 7 | 1 | `reserved` | `0` |
| 8 | 1 | `kdf_id` | `1` Argon2id v19 (0x13) · `0` no aplica |
| 9 | 3 | `reserved` | `0` |
| 12 | 4 | `kdf_m_cost` | KiB de memoria |
| 16 | 4 | `kdf_t_cost` | iteraciones |
| 20 | 4 | `kdf_p_cost` | paralelismo |
| 24 | 16 | `salt` | aleatorio; ceros si `kdf_id = 0` |
| 40 | 12 | `nonce` | aleatorio por cifrado |
| 52 | 12 | `reserved` | `0` |

Tras la cabecera: `ciphertext || tag` (AES-256-GCM, tag de 16 bytes al final).

### 2.1 AAD

```
AAD = "fichio-ve|" + kind + "|" + format_version + "|" + contexto
```

`kind` y `format_version` en decimal ASCII (ej. `1`, `3`).

| `kind` | `contexto` |
| ---: | :--- |
| 1, 2, 3, 6 | cadena vacía |
| 4, 5 | hash SHA-256 hex (64 caracteres) |

En `kind = 5` el contexto es el **mismo hash clínico** del nombre `t_<hash>.enc`, no el SHA-256
de la miniatura. Así el AAD se reconstruye desde el nombre del archivo antes de descifrar.

**`schemaVersion` no forma parte del AAD.** Vive dentro del JSON cifrado y el tag de GCM ya
autentica el contenido completo. Incluirlo en el AAD era circular: haría falta descifrar para
construir el AAD con el que se descifra. El lector lo valida **después** de descifrar (§8.1).

Nota de migración: cambiar `schemaVersion` **exige reescribir `vault.enc`**, porque cambia el
plaintext y hay que recalcular el tag. Ya no es por el AAD, sino porque el JSON cambió.

---

## 3. Tipos de archivo

| `kind` | Archivo | Cifra |
| ---: | :--- | :--- |
| 1 | `key.enc` | DEK de 32 B |
| 2 | `recovery.enc` | DEK de 32 B |
| 3 | `vault.enc` | JSON `VaultData` |
| 4 | `media/<hash>.enc` | WebP clínico |
| 5 | `media/t_<hash>.enc` | WebP miniatura (320 px q70) |
| 6 | `media/!estado.local` | JSON `LocalState` |

Tamaños resultantes: `key.enc` y `recovery.enc` = 64 + 32 + 16 = **112 bytes**. Un medio = 64 + N + 16.
El claro de `key.enc` y `recovery.enc` es exactamente la DEK de 32 B; el resto es cabecera y tag.

### 3.1 Derivación de claves

```
KEK           = Argon2id(NFC(contraseña), salt, m, t, p, out = 32)
KEK_recovery  = Argon2id(BIP39_seed(frase, ""), salt, m, t, p, out = 32)
```

Por defecto `m = 65536` KiB (64 MiB), `t = 3`, `p = 1`. En Android, las bóvedas nuevas usan
`m = 32768` KiB (32 MiB), `t = 2`, `p = 1` (ADR 0015). Los valores reales se leen de la cabecera.
La versión de Argon2 es la **19 (0x13)**, fija para `kdf_id = 1`: no hay byte de versión de KDF, y
un cambio de versión exigiría un `kdf_id` nuevo.

La frase es de **12 palabras (128 bits de entropía)** de la **lista inglesa** de BIP-39, con
`passphrase = ""`; la semilla resultante son 64 bytes. La lista queda fija para v1: cambiarla
cambiaría la semilla y haría irrecuperables las bóvedas existentes. La entrada se normaliza como
define BIP-39 (NFKD), se recortan los extremos y se pasa a minúsculas; las palabras deben
pertenecer a la lista.

---

## 4. `VaultData` (los 64 bytes de cabecera + JSON)

```typescript
interface VaultData {
  schemaVersion: 1;              // se valida después de descifrar; no va en el AAD
  deviceId: string;              // UUID v4 del dispositivo que escribe
  practitioner: PractitionerProfile;
  patients: Patient[];
  sessions: ClinicalSession[];
  auditLog?: AuditEntry[];       // reservado para v1.1, no se escribe en v1.0
}

interface PractitionerProfile {
  fullName: string;
  specialty: string;
  licenseNumber: string;
}

interface Patient {
  id: string;                    // UUID v4
  code: string;                  // código interno, ej. "PAC-0482"
  externalId?: string;           // DNI / N° de historia externa (FHIR Patient.identifier)
  fullName: string;
  tags: string[];
  meta?: Record<string, string>;
  updatedAt: number;
  deleted: boolean;              // archivado (nunca destruye)
}

interface ClinicalSession {
  id: string;
  patientId: string;
  date: number;
  revisions: NoteRevision[];     // append-only, nunca se edita
  attachments: MediaAttachment[];
  meta?: Record<string, string>;
  updatedAt: number;
  deleted: boolean;              // archivado
}

interface NoteRevision {
  id: string;
  parentId?: string;             // revisión sobre la que se editó
  deviceId: string;
  createdAt: number;
  text: string;
  mergedFrom?: string[];         // resolución manual de conflicto
}

interface MediaAttachment {
  hash: string;
  thumbHash: string;             // igual a hash; la miniatura no tiene hash propio
  label?: string;
  createdAt: number;
  detachedRevisionId?: string;   // quitada de la sesión en esa revisión
  bodyZone?: string;             // zona corporal elegida (opcional)
}

`bodyZone` se agregó como campo opcional sin cambiar `schemaVersion`: un cliente anterior lo ignora
y puede descartarlo al reescribir la bóveda. La app actual lo conserva y el merge lo completa si el
otro dispositivo lo tiene.

interface AuditEntry {           // reservado v1.1
  at: number;
  deviceId: string;
  action: "unlock" | "view" | "edit" | "export" | "import" | "lock";
  targetId?: string;
}
```

**No existe `notes: string`.** La nota vigente se deriva de `revisions` (la de mayor
`(createdAt, deviceId)`); se calcula al leer y nunca se persiste como campo aparte.

**No existe `purgedAt`.** Qué blobs tiene cada dispositivo es estado local (§5).

`thumbHash` es igual a `hash` (ADR 0004): la miniatura se llama `t_<hash>` y usa el hash clínico
como AAD, no tiene hash propio. `MediaAttachment::new` lo garantiza y §8.2 lo valida.

El espejo en Rust usa los mismos nombres y `#[serde(rename_all = "camelCase")]`. La validación
semántica que JSON no puede imponer se aplica con `VaultData::validate` (§8.2).

---

## 5. `LocalState` — `media/!estado.local`

Estado **de este dispositivo**. Cifrado con `kind = 6`, AAD vacío. **Nunca se incluye en el
`.zip`** y se descarta al restaurar un paquete: describe este dispositivo y ningún otro.

```typescript
interface LocalState {
  purged:   { hash: string; freedAt: number; bytes: number }[];
  exported: { hash: string; exportedAt: number }[];
}
```

- `purged`: blobs que este dispositivo liberó. Alimenta el estado "imagen liberada".
- `exported`: medios incluidos en una exportación **exitosa** desde este dispositivo. Se registra
  por `hash` recién cuando el `.zip` terminó de escribirse. No afirma que el paquete siga
  existiendo ni que el otro dispositivo lo haya importado: la UI dice "exportada el \<fecha\>",
  nunca "a salvo".
- Un `inc` incluye los medios presentes que **no** tengan entrada en `exported` (§6.2).
- "Liberar espacio" solo puede elegir medios con entrada en `exported` (ADR 0009 §3.2).
- Si el archivo no existe **o no descifra**, se trata como ambas listas vacías y se avisa. Con
  `exported` vacío no se libera nada, y el próximo `inc` incluye todo lo presente: más grande,
  nunca incompleto.
- `exported` es la única fuente para decidir qué falta exportar; no hay marca de agua compartida en
  `vault.enc`. La última exportación se deduce del `exportedAt` más reciente.

Estados de un adjunto, al leer:

| Blob clínico | En `purged` | Estado en UI |
| :--- | :--- | :--- |
| presente | — | normal |
| ausente | sí | "imagen liberada el \<fecha\>" (miniatura conservada) |
| ausente | no | "no disponible en este dispositivo" (sincronizar) |

---

## 6. `.zip`

### 6.1 Layout

```
manifest.json
key.enc
recovery.enc
vault.enc
media/<sha256>.enc
media/t_<sha256>.enc
```

Método de compresión `Stored` para los `.enc` (ya están cifrados). `manifest.json` puede ir
`Deflated`.

`media/!estado.local` **no forma parte del formato**: es estado local del dispositivo
(DATA-FORMAT §5) y su ausencia de la lista es intencional.

No se aceptan otras rutas. Al importar: rechazar `..`, `/` absolutos y entradas no listadas;
descomprimir sin seguir enlaces; imponer tamaño máximo total y por entrada.

### 6.2 `manifest.json`

Va en claro a propósito: permite validar el paquete sin la DEK.

```typescript
interface Manifest {
  manifestVersion: 1;
  app: "fichio-ve";
  type: "full" | "inc";
  deviceId: string;
  exportedAt: number;
  vaultSchemaVersion: number;
  media: { hash: string; bytes: number }[];
}
```

- `full`: todos los medios referenciados **que existan en este dispositivo**.
- `inc`: `vault.enc` completo + los medios presentes que **no** tengan entrada en `exported`
  (DATA-FORMAT §5). No hay `lastExportAt`: el estado local es la fuente.
- `exported` se actualiza **solo** cuando la exportación termina correctamente. Si el `.zip`
  falla, no se marca ningún medio y el siguiente `inc` los vuelve a incluir.
- `vaultSchemaVersion` es informativo para validar antes de descifrar. El valor autoritativo es
  `VaultData.schemaVersion`, que viaja dentro del ciphertext y el tag autentica (§8.1).
- `media` lista solo lo incluido. Lo que falta se detecta comparando con `vault.enc`.
- Cada hash aparece una sola vez; `bytes` es la suma de los blobs incluidos para ese hash
  (clínico y miniatura).

---

## 7. Reglas de merge

| Tipo | Regla |
| :--- | :--- |
| `Patient` | LWW por `updatedAt`; desempate por `deviceId` |
| `ClinicalSession.revisions` | Unión por `id` (conmutativa e idempotente) |
| `ClinicalSession.attachments` | Unión por `hash` |
| `ClinicalSession.date`, `meta` | LWW por `updatedAt` |
| `deleted` | LWW por `updatedAt`; las revisiones se conservan siempre |

Bifurcación: dos revisiones con el mismo `parentId`. No se resuelve automáticamente; se marca.

---

## 8. Validación al leer

Antes de derivar cualquier clave:

1. `len >= 64` y `magic == "FICH"`.
2. `format_version == 1`; si es mayor → error `E_FORMAT_VERSION` ("actualizá la app");
   `0` nunca existió y se rechaza como cabecera inválida (no como versión futura).
3. `kind` conocido (1-6).
4. Si `kdf_id == 1`: `kdf_m_cost ∈ [8192, 1048576]`, `kdf_t_cost ∈ [1, 10]`, `kdf_p_cost ∈ [1, 4]`,
   `salt` no nulo.
5. Si `kdf_id == 0`: `salt` todo ceros.
6. Longitud mínima del ciphertext + tag (16 bytes).
7. `kdf_id == 1` solo para `kind` 1 y 2; `kind` 3-6 exigen `kdf_id == 0`.

**Un fallo de autenticación GCM no distingue contraseña incorrecta de archivo corrupto.** La UI no
debe afirmar cuál de las dos es; ofrece reintentar o restaurar.

### 8.1 Después de descifrar `vault.enc`

`schemaVersion` no está en el AAD (§2.1): el tag de GCM autentica el JSON completo. Una vez
abierto:

1. Leer `schemaVersion` del JSON genérico **antes** de mapear el resto. Si es mayor → "actualizá
   la app", aunque el documento tenga campos o variantes que esta versión no conozca. Un JSON que
   no parsea es corrupción; no se migra a ciegas.
2. Si es menor que el actual **y conocido**, migrar en memoria. `0` nunca existió: es inválido.
3. El campo del JSON es la única fuente; no se duplica en la cabecera.

### 8.2 Validación semántica de `VaultData`

JSON no tiene claves foráneas ni unicidad. Después de descifrar y parsear, antes de usar la bóveda:

1. `vault.deviceId`, `patient.id`, `session.id`, `revision.id`, `revision.deviceId`,
   `audit.deviceId`, `parentId`, `mergedFrom` y `detachedRevisionId` son UUIDs válidos.
2. `patient.id` y `session.id` son únicos; `revision.id` es único en toda la bóveda.
3. Cada `session.patientId` existe en `patients`.
4. `hash` y `thumbHash` de cada adjunto son 64 caracteres hex en minúsculas, y
   `thumbHash == hash` (la miniatura no tiene hash propio).

Un fallo es **duro**: la bóveda no se usa ni se reescribe. Las inconsistencias recuperables (por
ejemplo, un `parentId` que no llegó en un paquete parcial) quedan para la validación con
advertencias de la fase de sync; no se mezclan con estos errores estructurales.

---

## 9. Escritura atómica

1. Escribir en `<archivo>.tmp` en el mismo directorio.
2. `fsync` del archivo.
3. `rename` sobre el destino.
4. `fsync` del directorio.

Reglas:

- Nunca truncar el archivo bueno.
- Al desbloquear, descartar `.tmp` y `.bak.tmp` huérfanos.
- Conservar `vault.enc.bak` de la última escritura exitosa hasta el próximo desbloqueo correcto.
  El respaldo se escribe con la misma disciplina: `.bak.tmp` → `fsync` → `rename` → `.bak`.
- Permisos `0600` en Unix (Linux, macOS y Android); en Windows, ACL del perfil del usuario. En
  Android, además, el archivo vive en el directorio privado de la app.
- El `fsync` del directorio se hace en Linux/Android. En Windows y macOS el sistema no lo expone de
  forma portable; el `rename` sigue siendo atómico, pero la durabilidad ante un corte queda a
  cargo del sistema de archivos.

---

## 10. Límites

| Límite | Valor |
| :--- | :--- |
| Entrada de imagen | 40 MB · 50 MP |
| Eje mayor clínico | 2048 px (WebP q88); techo, nunca amplía |
| Miniatura | 320 px (WebP q70) |
| Tamaño total del `.zip` | 4 GB (validar antes de descomprimir) |
| Entrada individual del `.zip` | 2 GB |
| Presupuesto de la bóveda | 2 GB por defecto, aviso al 80 % |

---

## 11. Migraciones

1. Leer con la versión actual; si `schemaVersion` o `format_version` son menores, migrar en
   memoria.
2. Escribir el archivo nuevo con la versión actual (nonce y tag nuevos; el AAD cambia solo si
   cambia `format_version`) en `.tmp`.
3. `fsync` + `rename` + respaldo previo.
4. Nunca migrar un archivo sin respaldo válido.

Los cambios de `schemaVersion` **siempre** reescriben `vault.enc`, porque cambia el plaintext y hay
que recalcular el tag. Ya no es por el AAD.
