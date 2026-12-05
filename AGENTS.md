# AGENTS.md — Instrucciones de desarrollo para Fichio VE

Guía operativa para agentes de IA y desarrolladores. Este archivo dice **cómo trabajar**; el
detalle técnico vive en `docs/`. No repetirlo acá.

## Contexto

**Fichio VE** (*Visual Evolution*) documenta la evolución visual de pacientes con fotos clínicas
que no se mezclan con el carrete del teléfono. Construida con **Tauri v2**, **Rust**, **React 19**,
**TypeScript**, **Tailwind CSS v4** y **Lucide** para iconografía.

**Roles asimétricos** (ADR 0008 §6): Android captura; el escritorio persiste y genera informes. La
bóveda se crea solo en Android. Toda regla de código debe decir a qué plataforma aplica.

## Índice de documentación

| Documento | Contenido |
| :--- | :--- |
| `docs/PLAN.md` | Fases, riesgos, estado del proyecto |
| `docs/SKILL.md` | Arquitectura e invariantes de implementación |
| `docs/DATA-FORMAT.md` | Formato de bytes, esquema `VaultData`, migraciones |
| `docs/DESIGN.md` | Tokens, vistas por plataforma, flujos, estados |
| `docs/THREAT-MODEL.md` | Qué protege y qué no |
| `docs/TESTING.md` | Qué se prueba y criterio de aceptación |
| `docs/adr/` | Decisiones y su justificación |

Cada tema tiene **un solo dueño**. Si algo cambia, se edita ese documento y los demás enlazan.

## Principios

1. **Minimalismo:** pocas vistas por plataforma, definidas en `DESIGN.md`; sin menús profundos ni
   librerías de UI pesadas. Tailwind puro y componentes pequeños. Iconos: solo Lucide, según
   `DESIGN.md` §2.1.
2. **Separación estricta:**
   - **Frontend (`src/`):** render de UI, estado efímero de vista, captura de eventos. **Cero**
     criptografía, cero merge, cero acceso al sistema de archivos, cero generación de informes.
   - **Backend (`src-tauri/src/`):** criptografía, medios, persistencia, sync, informes.
3. **Seguridad primero:** nunca almacenar datos de pacientes sin cifrar. Ni `localStorage`, ni
   `IndexedDB`, ni archivos planos, ni temporales de los que la app no sea dueña.
4. **La documentación es el contrato.** Un cambio de comportamiento se refleja en el `.md`
   correspondiente en el mismo commit.

## Estructura objetivo

> Estructura en construcción. El núcleo criptográfico, la escritura atómica, el modelo de bóveda y
> el pipeline de medios ya existen; el resto se agrega por fase.

```text
fichio-ve/
├── AGENTS.md
├── docs/
│   ├── PLAN.md  README.md  SKILL.md  DESIGN.md
│   ├── DATA-FORMAT.md  THREAT-MODEL.md  TESTING.md
│   └── adr/
├── src/                        # Frontend React + TS + Tailwind
│   ├── components/             # Directorio, Captura, Comparador, vista previa de Informe
│   ├── hooks/                  # ciclo de vida de medios, ObjectURL, cámara
│   ├── lib/                    # formato de fechas y utilidades de UI
│   ├── types/                  # espejo de las estructuras Rust
│   └── App.tsx
└── src-tauri/
    ├── capabilities/           # permisos Android y escritorio
    └── src/
        ├── crypto/             # DEK/KEK, Argon2id, AES-256-GCM, Zeroize
        │   ├── format.rs       # cabecera, AAD, validación
        │   ├── aead.rs         # AES-256-GCM
        │   ├── kdf.rs          # Argon2id + NFC
        │   ├── envelope.rs     # key.enc / recovery.enc
        │   └── file.rs         # contenedor cifrado genérico
        ├── vault/              # modelo y persistencia de la bóveda
        │   ├── model.rs        # VaultData, LocalState, validación semántica
        │   ├── store.rs        # vault.enc / !estado.local, .bak
        │   ├── profile.rs      # perfil único del profesional para informes
        │   ├── recovery.rs     # frase BIP-39 → nueva contraseña
        │   └── session.rs      # paciente + sesión + fotos + evolución + archivo
        ├── atomic_file.rs      # escritura atómica, .bak y huérfanos
        ├── media/              # pipeline y almacén de medios
        │   ├── pipeline.rs     # EXIF, RGB8, WebP 2048/320, SHA-256
        │   └── store.rs        # media/<hash>.enc y t_<hash>.enc
        ├── sync.rs             # .zip, merge, medios faltantes
        ├── report.rs           # PDF/MD (solo escritorio)
        └── lib.rs              # comandos Tauri y estado global
```

## Comandos

```bash
pnpm tauri dev                              # Escritorio
pnpm tauri android dev                      # Android por USB
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tsc --noEmit
```

## Reglas al modificar código

1. **Tipos sincronizados:** al cambiar una estructura en `src/types/`, actualizar su equivalente
   `#[derive(Serialize, Deserialize)]` en `src-tauri/src/` en el mismo cambio.
2. **Sin `.unwrap()`** en rutas críticas: entrada de usuario, lectura de archivos, descifrado,
   parseo de `.zip`. Usar `?` con errores tipados.
3. **`URL.createObjectURL()`** siempre se revoca en el cleanup del `useEffect`.
4. **Temporales bajo control de la app:** si una vía produce un archivo en claro, la app lo crea, lo
   lee y lo borra con verificación. No agregar una vía de ingesta nueva sin un ADR (ADR 0007 §2,
   ADR 0010).
5. **AAD obligatorio** en todo cifrado nuevo; nunca cifrar sin contexto.
6. **Nunca ampliar una imagen** ni prometer detalle que el archivo no tiene.
7. **Nada destructivo sobre medios referenciados fuera de "Liberar espacio"**, y solo en Android
   (ADR 0009 §3.1). La única otra eliminación es la recolección de blobs huérfanos **no
   referenciados** (ADR 0002 §8), también solo en Android; no puede perder una foto que la bóveda
   referencia.
8. **Escritorio sin borrado:** no agregar comandos que eliminen medios en la compilación de
   escritorio, ni siquiera para mantenimiento.

## Invariantes que no se negocian

| Invariante | Fuente |
| :--- | :--- |
| Nada de texto plano en disco, salvo el informe exportado explícitamente | ADR 0006 §2 |
| La bóveda se crea solo en Android en producción (builds de desarrollo pueden crear en escritorio) | ADR 0008 |
| Las notas son inmutables; un conflicto se detecta, no se sobrescribe | ADR 0003 |
| La liberación de medios es local, explícita y solo en Android | ADR 0009 |
| La bóveda nunca deja de referenciar una foto por una liberación local | ADR 0009 §2 |
| `media/!estado.local` nunca entra en el `.zip` | ADR 0002 / DATA-FORMAT §5 |
| Una foto nunca exportada no se libera | ADR 0009 §3.2 |
| Un `.zip` de otra bóveda se rechaza antes de tocar nada | ADR 0002 §1 |

Si una tarea requiere romper uno de estos invariantes, **no se implementa**: se propone un ADR.
