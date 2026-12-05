# ADR 0012 — Gestor de informes separado, solo en escritorio

**Estado:** Propuesta · **Fecha:** 2026-12-05

## Contexto

La app nació como una bóveda de imágenes clínicas: captura, organiza y conserva fotos y evolución.
Los informes son otra responsabilidad: plantillas por especialidad, renderizado PDF/Markdown,
historial de informes generados y una salida que el profesional adjunta a la historia clínica
externa.

Meterlos dentro de `vault.enc` obligaría a:

- cargar en Android un generador de PDF que el teléfono no usa (ADR 0006 §1);
- ampliar el esquema de la bóveda y sus migraciones;
- definir merge de plantillas e informes en el `.zip`;
- mezclar el ciclo de vida de la imagen con el de un documento generado.

La decisión de producto es explícita: **Fichio VE gestiona imágenes y evolución; el gestor de
informes es un módulo separado, solo de escritorio, con su propia base y su propio respaldo.**

## Decisión

### 1. Crate separado y solo escritorio

Se crea un crate `fichio-reports` (nombre de trabajo) que:

- **no se compila en Android**;
- no conoce Tauri, la bóveda ni el selector de archivos;
- recibe un snapshot de la app y devuelve un informe;
- se puede probar sin levantar la UI ni descifrar una bóveda.

La app de escritorio lo integra como dependencia condicional y expone comandos solo en esa
plataforma. En Android los comandos y la vista de informes no existen.

### 2. La bóveda no se modifica

El gestor de informes **nunca escribe en `vault.enc`**. La app arma un DTO de entrada:

```text
practitioner + patient + sessions + photos + evolution + privacy_mode
```

El gestor lo convierte en un `ReportDocument` intermedio y lo renderiza. La bóveda sigue siendo la
única fuente de verdad de imágenes, pacientes y evolución.

### 3. Base propia, cifrada y bloqueada con la bóveda

El gestor mantiene su propio almacén, separado de `vault.enc`:

- plantillas y versiones;
- informes generados;
- PDF/Markdown renderizado;
- snapshot de los datos usados;
- metadatos de generación.

Reglas:

- se cifra con las primitivas existentes (AES-256-GCM) y la misma DEK de la bóveda;
- se abre solo mientras la bóveda está desbloqueada;
- no tiene contraseña propia ni una segunda frase de recuperación;
- no contiene datos de pacientes fuera del snapshot de cada informe;
- el formato exacto del almacén se define en `DATA-FORMAT.md` antes de implementarlo.

**No se usa SQLite con texto plano.** Si más adelante el volumen justifica SQL real, se evalúa
SQLCipher o una migración equivalente en un ADR nuevo. Para el MVP, un almacén documental cifrado
es suficiente y reduce dependencias.

### 4. Informes inmutables

Cada informe generado es un registro **inmutable**, igual que una revisión de nota:

- guarda la plantilla y su versión;
- guarda un snapshot del paciente, la sesión y la evolución usados;
- guarda el PDF/Markdown resultante;
- registra fecha, Modo Privacidad y versión de la app.

Si se regenera o se cambia la plantilla, se crea **otro** informe. No se edita el anterior. Eso
permite reimprimir un informe viejo aunque la ficha del paciente haya cambiado.

### 5. Plantillas por especialidad

La base de plantillas contempla:

- plantillas base incluidas por la app;
- plantillas creadas por el usuario a partir de una base;
- etiquetas de especialidad, por ejemplo dermatología general, dermoscopía o tricoscopía;
- versionado y archivo lógico de plantillas.

La edición es **por bloques** (título, texto, campo, imagen, par de imágenes, tabla, salto de
página), no un lenguaje de scripting. Las variables permitidas son controladas:
`{{patient.code}}`, `{{session.date}}`, `{{note.current}}`, etc.

La plantilla **ordena y recuerda campos**. No diagnostica, no sugiere tratamientos y no contiene
lógica clínica automática.

### 6. Respaldo propio

La base de informes **no entra en el `.zip` de la bóveda**. Tiene su propio paquete cifrado de
respaldo, con:

- plantillas;
- índice de informes;
- PDF/Markdown cifrados;
- snapshots.

El paquete se exporta e importa por separado. El formato, la restauración y un eventual merge se
definen en un ADR o en `DATA-FORMAT.md` antes de implementar esa parte.

Consecuencia explícita: **un respaldo de la bóveda no respalda los informes**. La UI debe mostrarlo
sin ambigüedad.

### 7. Salida hacia la historia clínica externa

El informe puede exportarse a PDF o Markdown para adjuntarlo a la historia clínica del paciente
fuera de la app. Esa exportación:

- sale en claro, a una ruta elegida por el profesional;
- muestra el aviso de exportación sin cifrar (ADR 0006 §2);
- no crea temporales ni copias ocultas;
- no convierte a la base local en la historia clínica oficial.

La base local es un **registro de informes generados**, no el expediente legal.

### 8. Un solo usuario

La app sigue siendo de un solo usuario. Hay una única biblioteca de informes por instalación, sin
cuentas ni perfiles múltiples. Las plantillas son del profesional, no de una organización.

## Consecuencias

- **Positivas:**
  - Android no carga código de PDF ni plantillas.
  - La bóveda y su `.zip` no cambian.
  - El gestor puede evolucionar, testearse y hasta reemplazarse sin tocar el núcleo clínico.
  - Los informes viejos quedan reproducibles por el snapshot y la versión de plantilla.
- **Negativas:**
  - Hay una segunda base con datos de pacientes: debe cifrarse y bloquearse correctamente.
  - Hay dos respaldos: bóveda e informes. Omitir uno pierde esa parte.
  - Los informes no viajan en el `.zip` de la bóveda.
  - El snapshot duplica datos a propósito para que un informe no cambie si la ficha se edita.
- **Riesgos asumidos:**
  - Si el usuario no respalda la base de informes, esos documentos se pierden con el equipo.
  - La exportación a la historia clínica externa sigue siendo texto claro.
  - La base puede crecer si se guardan muchos PDF con imágenes.

## Alternativas descartadas

- **Guardar todo en `vault.enc`:** sincroniza y respalda junto con la bóveda, pero obliga a cargar
  PDF en Android, amplía el esquema y complica el merge.
- **SQLite en texto plano:** viola la regla de no dejar datos de pacientes sin cifrar.
- **Contraseña separada para informes:** agrega otra clave que el usuario puede olvidar y otro
  ciclo de recuperación; la DEK de la bóveda ya cubre el caso.
- **Una segunda app de escritorio:** separa de verdad, pero multiplica procesos, IPC y experiencia
  de instalación; un crate integrado es suficiente para v1.
- **Editor de plantillas con scripting:** demasiada superficie, difícil de validar y de renderizar
  igual en PDF y Markdown.

## Pendiente antes de aceptar

1. Formato exacto del almacén cifrado y de su respaldo.
2. Definir si el respaldo de informes es `full` solamente o admite merge en una etapa posterior.
3. Campos de cabecera que faltan en `PractitionerProfile` (clínica, dirección, contacto, logo).
4. Plantillas base y variables exactas.
5. Crate de PDF y estrategia de pruebas visuales.
6. Confirmar que el snapshot incluye imágenes embebidas en el PDF y cómo se representa en Markdown.

Hasta cerrar estos puntos, esta ADR queda como **Propuesta**.
