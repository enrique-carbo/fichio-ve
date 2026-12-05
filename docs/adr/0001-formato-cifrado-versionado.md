# ADR 0001 — Formato cifrado versionado

**Estado:** Aceptada · **Fecha:** 2026-12-05

## Contexto

`SKILL.md` define `key.enc = [salt][nonce][ct]` y `vault.enc = [nonce][ct]`. Ese formato no
tiene número de versión, no registra los parámetros de Argon2id y no ata el cifrado a su
contexto. Consecuencia práctica: una vez creada la primera bóveda, **no se puede** subir el
costo de Argon2id, cambiar de KDF, agregar AAD ni distinguir un archivo de otro sin romper a
todos los usuarios existentes.

## Decisión

### 1. Cabecera fija de 64 bytes

Todos los archivos cifrados comienzan con la misma cabecera:

| Offset | Tamaño | Campo | Valor |
| ---: | ---: | :--- | :--- |
| 0 | 4 | `magic` | `"FICH"` |
| 4 | 1 | `format_version` | `1` |
| 5 | 1 | `kind` | ver tabla |
| 6 | 1 | `flags` | `0` (reservado para futuro) |
| 7 | 1 | `reserved` | `0` |
| 8 | 1 | `kdf_id` | `1` = Argon2id, `0` = no aplica |
| 9 | 3 | `reserved` | `0` |
| 12 | 4 | `kdf_m_cost` | KiB de memoria (LE, u32) |
| 16 | 4 | `kdf_t_cost` | iteraciones (LE, u32) |
| 20 | 4 | `kdf_p_cost` | paralelismo (LE, u32) |
| 24 | 16 | `salt` | aleatorio; ceros si `kdf_id = 0` |
| 40 | 12 | `nonce` | aleatorio por cifrado |
| 52 | 12 | `reserved` | `0` |

Tras la cabecera: `ciphertext || tag` de AES-256-GCM.

| `kind` | Archivo |
| ---: | :--- |
| 1 | `key.enc` |
| 2 | `recovery.enc` |
| 3 | `vault.enc` |
| 4 | `media/<hash>.enc` |
| 5 | `media/t_<hash>.enc` |
| 6 | `media/!estado.local` (ampliación por [0009](0009-retencion-y-borrado.md) §2) |

La cabecera tiene tamaño fijo a propósito: un lector puede validar el archivo y leer los
parámetros KDF **antes** de intentar derivar la clave, y no depende de la longitud del salt ni
del nonce.

### 2. AAD (datos autenticados adicionales)

Todo cifrado usa AAD textual construido así:

```
AAD = "fichio-ve|" + kind + "|" + format_version + "|" + contexto
```

| `kind` | `contexto` |
| :--- | :--- |
| 1, 2, 3, 6 | cadena vacía |
| 4, 5 | hash SHA-256 en hex (64 caracteres) del contenido en claro |

Efecto: un blob de medio copiado a otro nombre, o un archivo con el `kind` cambiado, falla la
autenticación en lugar de descifrarse silenciosamente en el lugar equivocado. El hash ya se usaba
como nombre de archivo, así que esto no agrega almacenamiento.

> **Enmienda 2026-12-05:** `schemaVersion` salió del AAD de `kind = 3`. Ver §6.

### 3. Derivación de claves

- **Contraseña diaria → KEK:** `Argon2id(password = NFC(contraseña), salt = 16 B`, `m = 64 MiB`,
  `t = 3`, `p = 1)`. Salida de 32 B.
- **Normalización:** Unicode NFC obligatoria antes de derivar; sin ella, una contraseña con
  acentos puede no abrir en otro teclado y el error es indistinguible de una clave incorrecta.
- **Frase de recuperación → KEK:** mnemónica de 12 palabras (128 bits) de la lista **inglesa**,
  `seed = BIP-39(mnémonica, passphrase = "")` → 64 B, y luego `Argon2id(seed, salt, m, t, p)`. La
  frase aporta 128 bits de entropía; Argon2id protege además contra un atacante que ya tenga el
  `recovery.enc` y quiera probar variantes.
- **Los parámetros se leen de la cabecera**, nunca de constantes del código. Cambiar el costo
  futuro implica escribir la cabecera nueva, no una migración masiva.

### 4. Ciclo de vida del archivo

- **Escritura atómica:** escribir en `<archivo>.tmp`, `fsync`, `rename` sobre el destino.
  Un corte de energía deja `.tmp` huérfano, nunca un `vault.enc` a medias.
- **Recuperación:** al desbloquear, si existe `vault.enc.tmp`, se descarta. Si el
  descifrado del `vault.enc` falla pero existe `vault.enc.bak` válido, se ofrece restaurarlo.
- **Retrocompatibilidad:** un lector acepta `format_version <= la suya`; si es mayor, aborta con
  un mensaje explícito ("actualizá la app") en lugar de intentar adivinar.
- **Rotación de DEK:** no contemplada en v1. Se documenta como limitación conocida.

### 5. Nonces

Nonce aleatorio de 96 bits en cada escritura, incluida cada reescritura de `vault.enc`. Con
un solo usuario y escrituras del orden de miles por año, la colisión es despreciable. No se
usa contador porque el estado del contador sería un nuevo punto de falla.

### 6. Enmienda 2026-12-05 — `schemaVersion` fuera del AAD

La versión original incluía `schemaVersion` en el contexto del AAD de `vault.enc`. Es circular:
para descifrar hay que construir el AAD, pero `schemaVersion` vive **dentro** del JSON cifrado y
la cabecera no lo tiene. No había forma de obtenerlo antes de descifrar.

Se saca del AAD:

- `schemaVersion` sigue dentro de `VaultData`; el tag de GCM ya autentica el JSON completo.
- El lector lo valida **después** de descifrar: menor → migrar en memoria; mayor → "actualizá la
  app" (DATA-FORMAT §8.1).
- Cambiar `schemaVersion` sigue exigiendo reescribir `vault.enc`, porque cambia el plaintext y hay
  que recalcular el tag. Ya no es por el AAD.
- Es un cambio pre-v1: no hay archivos en circulación y `format_version` sigue en 1.

## Consecuencias

- **Positivas:** el esquema es evolucionable; los archivos son distinguibles y verificables
  antes de descifrar; el costo de KDF es ajustable por dispositivo sin migrar datos.
- **Negativas:** 64 bytes de sobrecarga por archivo (irrelevante frente a un WebP de 200-500 KB);
  una implementación de lector más estricta que un simple `[nonce][ct]`.
- **Deuda:** la rotación de clave queda pendiente; si se compromete la DEK, hoy la única salida
  es crear una bóveda nueva y reimportar.

## Alternativas descartadas

- **Sin cabecera (`[salt][nonce][ct]`):** más simple, pero congela los parámetros para siempre.
- **Formato CBOR/JSON con metadatos en claro:** agrega una dependencia de serialización y expone
  más estructura de la necesaria.
- **Nonce derivado del contenido (SIV):** requeriría un modo de operación distinto; se prefiere
  AES-GCM estándar por disponibilidad de auditoría y de la librería `aes-gcm`.

## Pendiente

- [ ] Confirmar `m` en el dispositivo Android más lento del objetivo (Fase 0).
- [ ] Registrar el valor final de los parámetros en este ADR.
