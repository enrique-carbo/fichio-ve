# THREAT-MODEL.md — Qué protege Fichio VE y qué no

Una página de honestidad. Si una promesa no está acá, no existe.

---

## 1. Activos

| Activo | Sensibilidad | Dónde vive |
| :--- | :--- | :--- |
| Fotos clínicas | Alta (identifican al paciente) | `media/*.enc` |
| Nombre, DNI, ID externo | Alta | `vault.enc` |
| Notas de evolución | Alta | `vault.enc` |
| Frase de 12 palabras | Crítica (abre todo) | Papel, cabeza del profesional |
| Contraseña diaria | Crítica | Memoria del profesional |

---

## 2. Adversarios considerados

| # | Escenario | Resultado esperado |
| :--- | :--- | :--- |
| A1 | Teléfono perdido o robado, sin desbloqueo | Sin acceso: todo cifrado con AES-256-GCM |
| A2 | Alguien revisa la galería del teléfono | Nada: la app no escribe en `DCIM` ni en `MediaStore` |
| A3 | El `.zip` en la nube personal del usuario es accedido por el proveedor | Sin acceso al contenido; solo metadatos (§4.2) |
| A4 | Otra app intenta capturar la pantalla | Bloqueado por `FLAG_SECURE` en Android |
| A5 | Otra app o el teclado aprenden lo que se dicta | Parcial: ver §4.5 |
| A6 | Alguien encuentra el teléfono desbloqueado con la app abierta | Riesgo real: ver §4.4 |

---

## 3. Qué garantiza el modelo

1. **Confidencialidad en reposo** de la base, las fotos y el paquete `.zip`, siempre que la
   contraseña o la frase no estén comprometidas.
2. **Integridad autenticada:** cada archivo está atado a su tipo, versión y contexto (AAD). Un blob
   movido de nombre, o un `vault.enc` de otra versión, falla en lugar de descifrarse.
3. **Sin carrete público:** la captura ocurre dentro del WebView; ningún frame se escribe en disco.
4. **Sin servidores ni cuentas:** no hay backend que pueda ser comprometido ni requerido por un
   tercero.
5. **Protección ante capturas de pantalla** en Android.
6. **Recuperación sin dependencias externas:** la frase BIP-39 restaura el acceso sin pedirle nada
   a nadie.
7. **Cero pérdida de texto clínico por escrituras concurrentes:** las notas son revisiones
   inmutables; un conflicto se detecta, no se sobrescribe.

---

## 4. Qué **no** garantiza

### 4.1 Malware con privilegios

Un atacante con root, con el teléfono desbloqueado y la app abierta, o capaz de instrumentar el
proceso, puede leer la DEK en memoria. Ninguna app puede evitarlo. Consecuencia: el modelo protege
ante robo y acceso casual, no ante un dispositivo comprometido activamente.

### 4.2 Metadatos del paquete

`manifest.json` va en claro y revela: cuántas fotos viajan, de qué tamaño, fecha de exportación e
identificador de dispositivo. **No revela identidad del paciente ni contenido.** No se mitiga con
padding porque sería teatro; se declara.

### 4.3 La exportación de informes sale en claro

Un `.pdf` o `.md` exportado no está cifrado y vive en la ruta que elija el profesional. La app lo
avisa en cada exportación. Desde ese momento, la custodia es del usuario y de su sistema de
historia clínica.

### 4.4 Sesión abierta en un dispositivo desbloqueado

Mientras la bóveda está desbloqueada, cualquiera con el teléfono en la mano ve lo mismo que el
profesional. Mitigación: bloqueo al pasar a segundo plano y `FLAG_SECURE`. No hay protección
adicional posible.

### 4.5 Teclado y dictado

El dictado usa el teclado del sistema (Gboard, Samsung). Ese teclado puede tener historial,
sugerencias o sincronización en la nube, y la app no lo controla. Consecuencia: el texto clínico
puede salir del dispositivo por el teclado, antes de llegar a la bóveda. No hay mitigación en v1.0
más que la advertencia. Un teclado propio queda descartado por costo y por ergonomía.

### 4.6 Reloj del sistema

El merge usa `updatedAt`. Un dispositivo con la hora muy adelantada gana los conflictos de LWW. Se
acepta y se advierte (§5.4). Rechazar registros "del futuro" bloquearía ediciones legítimas.

### 4.7 Borrado real

La app **no destruye** datos a pedido. Archivar oculta; liberar espacio borra fotos **solo en el
teléfono** y de forma manual. Una solicitud de supresión total se resuelve fuera de la app.

### 4.8 Resolución de imágenes

Las fotos se guardan a 2048 px como máximo (o su tamaño original si es menor) con pérdida y sin perfil ICC. El aumento con IA externa inventa
detalle. No son evidencia diagnóstica de color ni de microestructura.

### 4.9 Fotos importadas

Una foto importada con el selector nativo (ADR 0010) **ya existía en el dispositivo o en su nube**
antes de llegar a la app: pudo haberse subido a Google Fotos, compartido o sincronizado. La app la
cifra a partir de ese momento, pero **no puede des-exponer el pasado** ni verificar su procedencia
(recortes, ediciones, origen real).

Consecuencia: la promesa "nunca pasa por el carrete" aplica a las fotos **capturadas dentro de la
app**. El README lo dice con esa precisión.

### 4.10 Conclusiones legales

El cifrado no equivale a cumplimiento normativo. La retención, la integridad de los registros y el
tratamiento de datos personales son responsabilidad del profesional.

### 4.11 La frase de recuperación no es un respaldo de los datos

Las 12 palabras permiten desenvolver la DEK **de una copia de la bóveda que ya existe**. Si el
teléfono se pierde y nunca se exportó un `.zip`, la frase no recupera nada: no contiene las fotos
ni el texto. El respaldo de los datos es el escritorio y el `.zip`; la frase es el respaldo de la
clave. La UI y el README lo dicen con esa precisión.

### 4.12 WebView y red

La CSP de producción no permite conexiones externas: `connect-src` solo habilita el IPC de Tauri.
Un script comprometido puede leer el claro mientras la bóveda está desbloqueada (riesgo ya
declarado en §4.1/§4.4), pero no puede exfiltrarlo por red. El plugin `opener` se retiró. Abrir
`connect-src` o `script-src` a un origen externo exige una justificación explícita y una revisión
del modelo.

---

## 5. Riesgos residuales aceptados

| # | Riesgo | Mitigación actual | Aceptado por |
| :--- | :--- | :--- | :--- |
| 5.1 | Pérdida de la frase de 12 palabras | La frase se muestra una sola vez; se pide anotarla a mano | Es el costo de no tener servidores |
| 5.2 | Pérdida del escritorio después de liberar en el teléfono | Aviso y exportación ofrecida antes de liberar | El teléfono no es la copia completa |
| 5.3 | Fotos sin sincronizar al perderse el teléfono | Aviso de "N fotos sin exportar" y la liberación solo toca medios ya exportados | El teléfono es entrada, no respaldo |
| 5.4 | Reloj desfasado gana un LWW | El texto igual sobrevive como revisión | Bajo impacto real, alto costo de mitigar |
| 5.5 | Teclado del sistema con historial | Advertencia en la documentación | Un teclado propio rompe la ergonomía |
| 5.6 | Sin registro de auditoría en v1.0 | Revisiones cubren "qué cambió" | Se implementa en v1.1 (ADR 0006 §6) |

---

## 6. Supuestos que, si fallan, rompen el modelo

1. El sistema operativo no está comprometido.
2. La contraseña no es reutilizada ni débil.
3. La frase BIP-39 se guardó fuera del teléfono.
4. El reloj del dispositivo está razonablemente bien.
5. El usuario exporta con regularidad y guarda el `.zip` en un lugar distinto del teléfono.

Si cualquiera de estos falla, la app no puede compensarlo.
