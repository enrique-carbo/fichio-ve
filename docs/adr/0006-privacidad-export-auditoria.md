# ADR 0006 — Modo Privacidad, exportación en claro y auditoría

**Estado:** Aceptada · **Fecha:** 2026-12-05

## Contexto

Tres afirmaciones de los documentos no cierran:

1. `SKILL.md` dice "cero texto plano en disco", pero los informes `.pdf`/`.md` se escriben en
   claro en la ruta que elija el usuario. La regla, tal como está, se contradice a sí misma.
2. `DESIGN.md` propone que el Modo Privacidad oculte el nombre "para interconsultas o docencia",
   pero el informe incluye fotografías, y una foto de rostro identifica tanto como el nombre.
3. No hay registro de auditoría, y en uso clínico suele exigirse poder reconstruir quién vio o
   modificó qué.

## Decisión

### 1. Los informes se generan únicamente en escritorio

El teléfono captura y el escritorio informa. Android no incluye generador de PDF ni de Markdown en
v1.0: además de evitar código duplicado, saca el *crate* de PDF del binario de Android y reduce
superficie y tamaño de la app.

El escritorio, que nunca libera medios (ADR 0009 §3.1), siempre tiene todas las fotos: **un informe
no puede mostrar una imagen faltante**. Eso elimina la necesidad de la variante "imagen liberada"
en los documentos exportados.

### 2. La exportación en claro es una excepción declarada

Se reformula la regla:

> Ningún dato se escribe en claro **salvo** la exportación explícita del profesional, que es un
> acto deliberado, a una ruta elegida por él, y se informa como tal.

Consecuencias concretas:

- El PDF/MD se genera en memoria y se escribe una sola vez, directamente en el destino.
- La pantalla de exportación muestra: "Este informe sale sin cifrar. Guardalo en un lugar
  seguro." Sin casilla de "no volver a mostrar".
- No se generan temporales en `cacheDir` ni se abre el PDF con visores que dejen copias.

### 3. Modo Privacidad oculta identidad, no imágenes

En v1.0 el Modo Privacidad:

- **Oculta** `fullName` y `externalId` en pantalla y en el informe (queda `code`).
- **No** altera las imágenes.
- Muestra una advertencia explícita al exportar en este modo: "Las fotos pueden identificar al
  paciente por sí mismas."

Recortar o difuminar rostros queda en v1.1, cuando exista detección de rostro local; hacerlo a
mano no es fiable y una falsa sensación de anonimato es peor que la advertencia.

### 4. Desactivar el Modo Privacidad al exportar

Permitido, con confirmación explícita y dejando constancia en el propio informe de qué modo se
usó (metadato `privacyMode: true|false` en el documento). Un informe que no dice qué modo usó es
ambiguo para quien lo recibe.

### 5. Exportaciones y portapapeles

- La única acción que pone datos de paciente en el portapapeles es "copiar nota", explícita.
- No se copia automáticamente ningún dato de identificación.
- `FLAG_SECURE` cubre también la tarjeta de las 12 palabras: no puede fotografiarse desde otra
  app. Se documenta que la frase debe anotarse a mano.

### 6. Auditoría: se reserva, se implementa en v1.1

Se agrega al esquema, sin uso en v1.0:

```typescript
interface AuditEntry {
  at: number;
  deviceId: string;
  action: "unlock" | "view" | "edit" | "export" | "import" | "lock";
  targetId?: string;   // id de paciente o sesión
}
// VaultData.auditLog?: AuditEntry[]  — cifrado dentro de vault.enc
```

Razón para diferir: escribir auditoría en cada apertura multiplica las escrituras de
`vault.enc` (riesgo de desgaste y de corrupción) y agranda la superficie del MVP. Reservar el
campo evita una migración costosa después.

El histórico de revisiones (ADR 0003) ya cubre la parte de "qué cambió", que es la más
importante; v1.1 agrega "quién lo miró".

### 7. Metadatos del PDF

- Fijar `Producer`/`Creator` a "Fichio VE" y `CreationDate` a la fecha del informe.
- No incluir rutas, nombre de dispositivo ni nombre de usuario del sistema.
- El autor del documento es el profesional de la cabecera, que es intencional y necesario.

### 8. Marco legal: lo que la app afirma y lo que no

La app facilita el cumplimiento (cifrado, custodia local, control de acceso), pero **no declara
cumplimiento legal por sí sola**. `README.md` debe decir "facilita el cumplimiento" y remitir a
`THREAT-MODEL.md`, en lugar de sugerir que la Ley 25.326 o la 26.529 quedan resueltas por usar
AES-GCM. La retención de la historia clínica y la integridad de los registros siguen siendo
responsabilidad del profesional y del sistema de historia clínica principal.

## Consecuencias

- **Positivas:** ninguna afirmación del producto queda desmentida por su propio comportamiento;
  la advertencia de privacidad es honesta.
- **Negativas:** el Modo Privacidad es menos "mágico" de lo que sugiere el nombre; el usuario
  podría esperar anonimato visual.
- **Deuda:** auditoría real y anonimización de imágenes en v1.1.

## Alternativas descartadas

- **Cifrar el PDF exportado:** el profesional necesita adjuntarlo a otros sistemas; un PDF
  cifrado con contraseña que no puede abrir el destinatario es peor que uno en claro avisado.
- **Auditoría completa en el MVP:** costo de escritura y de pruebas desproporcionado.
- **Difuminado automático de rostros en v1.0:** una detección fallida crea anonimato falso.
