# ADR 0015 — Costo de Argon2id en Android

**Estado:** Aceptada · **Fecha:** 2026-12-06 · **Complementa:** [0001](0001-formato-cifrado-versionado.md)

## Contexto

El ADR 0001 fijó `Argon2id` con `m = 64 MiB`, `t = 3`, `p = 1`. En escritorio es un costo
razonable. En un teléfono de gama media, crear una bóveda deriva **dos** claves con ese costo
(contraseña y frase de recuperación), y la operación se percibe como varios segundos de espera.

El formato ya guarda `m`, `t` y `p` en la cabecera de cada archivo. Eso permite usar un costo
distinto por plataforma sin migrar bóvedas existentes: cada archivo se abre con sus propios
parámetros.

## Decisión

### 1. Costo para bóvedas nuevas en Android

| Plataforma | `m_cost` | `t_cost` | `p_cost` |
| :--- | ---: | ---: | ---: |
| Escritorio | 65 536 KiB (64 MiB) | 3 | 1 |
| **Android (nuevas)** | **32 768 KiB (32 MiB)** | **2** | **1** |

- Se aplica al **crear** una bóveda en Android.
- Se aplica también al **recuperar** con las 12 palabras y reescribir `key.enc` en Android.
- Las bóvedas existentes conservan los parámetros con los que fueron creadas: se leen de la
  cabecera, no de esta constante.
- El escritorio sigue usando 64 MiB × 3 para bóvedas nuevas de desarrollo.

### 2. Nada cambia en el formato

`m = 32768`, `t = 2`, `p = 1` cae dentro del rango aceptado por `DATA-FORMAT.md` §8:

- `m ∈ [8192, 1048576]`
- `t ∈ [1, 10]`
- `p ∈ [1, 4]`

No hay cambio de `format_version` ni de AAD.

### 3. Por qué 32 MiB × 2

- Reduce el trabajo a aproximadamente la mitad respecto de 64 MiB × 3.
- Sigue siendo un costo de memoria serio para un atacante offline.
- Evita bajar a 19 MiB, que es el mínimo recomendado por OWASP pero deja menos margen.
- La contraseña sigue siendo el factor principal; el KDF es una capa adicional.

## Consecuencias

- **Positivas:** crear y recuperar la bóveda en Android deja de ser una espera desproporcionada;
  no hay migración ni cambio de formato; el escritorio conserva el costo alto.
- **Negativas:** un atacante con el `key.enc` de un teléfono tiene un costo de fuerza bruta menor
  que con el archivo de escritorio. Se acepta por la diferencia de hardware y se documenta.
- **Deuda:** medir el tiempo real en el teléfono objetivo. Si sigue siendo lento, evaluar 19 MiB × 2;
  si sobra margen, subir a 48 MiB × 2.

## Alternativas descartadas

- **Mantener 64 MiB × 3 en Android:** más seguro, pero la creación y la recuperación se sienten
  como un cuelgue en gama media.
- **19 MiB × 2 en todas las plataformas:** castiga al escritorio sin necesidad.
- **Pedir biometría para crear la bóveda:** no elimina la derivación de la KEK y agrega una
  dependencia de hardware.
- **Mostrar una barra de progreso y no cambiar el costo:** no reduce el tiempo; solo lo hace más
  tolerable. Se puede agregar igual como mejora de UX.
