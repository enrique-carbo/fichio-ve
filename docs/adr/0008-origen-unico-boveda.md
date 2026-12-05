# ADR 0008 — Origen único de la bóveda

**Estado:** Aceptada · **Fecha:** 2026-12-05 · Cierra la pregunta 5.1 del `PLAN.md`

## Contexto

Una bóveda tiene una DEK propia. Dos bóvedas creadas por separado tienen DEK distintas y un
`.zip` solo es importable si comparte DEK (ADR 0002 §1). Si el PC pudiera crear su propia bóveda,
el usuario quedaría con dos historias clínicas paralelas e incompatibles, y el camino para
unirlas sería descifrar ambas a la vez y re-cifrar una con la clave de la otra.

Ese comando de re-cifrado es técnicamente posible, pero es el punto del sistema donde dos
contraseñas conviven en memoria y donde un error deja una bóveda huérfana. Para un MVP no se
justifica.

## Decisión

1. **La bóveda se crea únicamente en Android.** El comando de creación no se expone en escritorio.
2. **El primer inicio en PC ofrece una sola acción:** "Restaurar bóveda desde `.zip`". Una vez
   restaurada, el PC abre la bóveda local con la contraseña diaria, como el teléfono.
3. **Cada dispositivo genera su propio `deviceId` al restaurar.** El `deviceId` del manifiesto
   identifica al emisor, no al receptor: copiarlo rompería el desempate de LWW y la autoría de
   revisiones (ADR 0003).
4. **La frase de 12 palabras viaja en el paquete** y no se regenera al restaurar. Restaurar no
   crea una bóveda nueva; recupera la existente.
5. **Nunca se implementa el re-cifrado entre bóvedas.** Si en el futuro se quiere, será un ADR
   propio y una herramienta separada, no un flujo de la app.

### 6. Roles asimétricos por plataforma

| Plataforma | Rol | Qué hace | Qué no hace |
| :--- | :--- | :--- | :--- |
| Android | Dispositivo de entrada | Captura, asigna a paciente, archiva, libera espacio, sincroniza | No genera informes; no es la base de datos |
| Escritorio | Base persistente | Restaura, organiza, compara, genera informes, sincroniza | No crea bóvedas; no libera medios (ADR 0009 §3.1) |

Consecuencia operativa: el flujo diario es **capturar en el teléfono y sincronizar al escritorio**.
El teléfono no es un respaldo; el respaldo es el escritorio. Esto se documenta en `README.md` como
hábito de uso ("sincronizá al cerrar el día"), no como una advertencia escondida.

## Enmienda 2026-12-05 — excepción de desarrollo

La regla de producción no cambia: una build de escritorio no expone `create_vault`. Para poder
iterar la UI y el pipeline sin un Android conectado, las builds de **desarrollo**
(`debug_assertions`) habilitan la creación en escritorio. La UI lo marca como "build de
desarrollo" y el comando de producción la rechaza.

La excepción no crea un segundo origen en producción ni cambia el modelo de sync: una bóveda
creada en un build de desarrollo es descartable y no se usa como base clínica.

## Consecuencias

- **Positivas:** una sola historia clínica por profesional; imposible quedar con bóvedas
  paralelas; se elimina toda una clase de errores de pérdida de datos; el modelo mental es
  "el teléfono captura y crea, el escritorio conserva e informa".
- **Negativas:** un profesional que solo tenga PC no puede usar la app. Debe documentarse en
  `README.md` como requisito: "Se necesita un dispositivo Android para crear la bóveda".
- **Negativas:** si el Android se pierde sin `.zip` exportado y sin las 12 palabras, la bóveda se
  pierde aunque el PC tenga los archivos: el PC restaurado necesita el paquete o la frase. La
  recuperación sigue dependiendo de que el profesional haya guardado la frase, exactamente como
  ya está diseñado.
- **Deuda:** no hay "emparejar un segundo Android" más que restaurando un `.zip`; sirve, pero no
  es intuitivo y hay que explicarlo en la UI.

## Alternativas descartadas

- **Crear en PC y fusionar por re-cifrado:** agrega un comando peligroso, dos contraseñas
  simultáneas y un caso de falla que deja datos inaccesibles.
- **Crear en PC aislado:** el usuario termina con dos historias clínicas y ninguna forma de
  unirlas; es la peor experiencia posible en el peor momento.
