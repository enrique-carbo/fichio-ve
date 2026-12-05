# ADR 0010 — Ingesta de medios: captura en vivo y selector nativo

**Estado:** Aceptada · **Fecha:** 2026-12-05 · Reemplaza la versión "solo captura" del mismo día

## Contexto

La primera versión de esta ADR prohibía importar archivos, para garantizar un único camino de
ingesta. Esa regla nació de un problema real (el `<input type="file">` de wry deja un JPEG en claro
que nadie borra, ADR 0007 §1-2) pero se aplicó de más: confundió **el input del WebView** con
**leer un archivo que el usuario elige**.

Son caminos distintos:

| Camino | Temporal | Quién controla |
| :--- | :--- | :--- |
| `<input type="file">` en el WebView | Sí, gestionado por wry | Nadie |
| **Selector nativo** (`tauri-plugin-dialog`) | No | La app |
| Captura en vivo (`getUserMedia`) | No | La app |

Al mismo tiempo, la captura tiene riesgos no medidos (calidad real, soporte del WebView por
fabricante) y el producto necesita casos que la cámara no cubre: dermatoscopio, ecógrafo,
radiografía, fotos tomadas antes de instalar la app.

## Decisión

**v1.0 tiene dos fuentes de ingesta y una sola tubería.**

1. **Captura en vivo** (`getUserMedia`, ADR 0007) como experiencia principal en Android, con
   *ghost overlay*.
2. **Selector nativo de archivos** (`tauri-plugin-dialog`) como camino garantizado, disponible en
   Android y en escritorio.

Ambas alimentan **la misma función de ingesta**: mismas validaciones, mismo strip de metadatos,
mismo redimensionado, mismo hash, mismo cifrado (SKILL.md §3). No hay dos pipelines.

### Reglas de la importación

- El archivo lo elige el usuario; la app **no** escanea la galería ni pide permisos de
  almacenamiento global.
- La ruta de origen **no se guarda** en la bóveda: se lee, se procesa y se descarta.
- Los límites del pipeline aplican igual: 40 MB, 50 MP.
- El contenido se trata como no confiable: se decodifica con `image`, nunca se confía en la
  extensión ni en el MIME.
- La app **no borra el original** ni puede garantizar qué hizo el usuario con él.

### Lo que sigue excluido

`<input type="file">` en el WebView, por el temporal en claro de wry. Cualquier otra vía de ingesta
requiere un ADR nuevo.

## Por qué

1. **Es casi gratis.** La tubería ya existe; cambia solo la fuente de bytes.
2. **Desbloquea el MVP.** Si el *spike* de cámara falla, v1.0 se entrega igual con el selector.
3. **Cubre la realidad clínica.** Un dermatoscopio o una radiografía no salen de `getUserMedia`.
4. **No rompe el invariante.** Sin temporal, sin archivo en claro creado por la app.
5. **El *ghost overlay* sigue siendo exclusivo de la captura**, y eso está bien: es una mejora de un
   flujo, no un requisito para usar la app.

## Consecuencias

- **Positivas:** el MVP deja de depender de una incógnita; cobertura clínica real; el flujo nunca
  queda bloqueado por una cámara que no responde.
- **Negativas:** una foto importada **ya estaba** en la galería o en la nube del usuario antes de
  llegar a la app. La promesa "sin carrete" aplica a lo que la app captura, no a lo que el usuario
  trae. El README debe decirlo con precisión, sin ambigüedad.
- **Negativas:** no se puede verificar la procedencia de una imagen importada (cadena de ediciones,
  recortes previos). Se trata como entrada no confiable y se declara.
- **Deuda:** el overlay queda solo en captura; si un flujo importado necesita alineación, no la
  tendrá en v1.0.

## Alternativas descartadas

- **Solo selector nativo, sin captura:** el más simple y el más rápido de entregar, pero se pierde
  el overlay y la promesa "no pasa por el carrete" en el caso principal.
- **`<input type="file">`:** temporal en claro que wry no borra.
- **Solo captura:** era la versión anterior; bloquea el MVP en una incógnita y deja afuera los
  equipos clínicos.
