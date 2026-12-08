# Fichio VE 🩺🔒

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/logo2.svg">
    <img src="public/logo1.svg" alt="Fichio VE" width="120">
  </picture>
</p>

**Fichio VE** (*Visual Evolution*) documenta la evolución visual de pacientes con fotografías
clínicas, sin que esas fotos se mezclen con el carrete del teléfono.

La bóveda se cifra en el dispositivo. No hay servidores, cuentas ni sincronización con nubes de
terceros: los datos viajan en un paquete `.zip` cifrado que el profesional guarda donde quiera.

> Proyecto en desarrollo. La documentación es el contrato: ver [`docs/`](docs/).

---

## Roles

| Plataforma | Rol | Qué hace |
| :--- | :--- | :--- |
| **Android** | Dispositivo de entrada | Captura, asigna fotos, archiva y sincroniza |
| **Escritorio** | Base persistente | Restaura la bóveda, organiza, compara y genera informes |

- La bóveda se crea **solo en Android** en producción.
- El escritorio se empareja restaurando un paquete `.zip` completo.
- Los informes se generan **solo en escritorio**.
- Las imágenes **nunca se liberan en escritorio**.

---

## Estado actual

Implementado:

- Núcleo criptográfico: AES-256-GCM, DEK/KEK, Argon2id y recuperación BIP-39.
- Bóveda cifrada con escritura atómica y respaldo `.bak`.
- Ingesta de imágenes con EXIF, corrección de orientación, WebP 2048/320 y SHA-256.
- Directorio de pacientes, expediente y asignación de fotos.
- Sesiones con varias fotos, miniaturas y visor de la foto clínica.
- Evolución clínica *append-only* con historial visible.
- Archivado reversible y filtro “Mostrar archivados”.
- Perfil profesional para encabezar informes.
- Exportación `.zip` `full` e `inc`, restauración en un equipo nuevo y merge entre dispositivos.
- Resolución de conflictos de evolución en la UI, eligiendo una versión y conservando el historial.
- Zona corporal opcional por foto, con mapa anterior/posterior.

Pendiente:

- Comparador antes/después y *ghost overlay*.
- Informes `.pdf` y `.md`.
- Mantenimiento y uso de disco.

---

## Stack

- **Runtime:** Tauri v2 (Rust)
- **Frontend:** React 19, TypeScript, Tailwind CSS v4 y Lucide
- **Criptografía:** `aes-gcm`, `argon2`, `bip39`, `sha2`, `zeroize`
- **Medios:** `image`, `webp`, `sha2`
- **Empaquetado:** `zip`

---

## Desarrollo

Requisitos: Node.js, pnpm, Rust y las dependencias de Tauri v2.

```bash
pnpm install
pnpm tauri dev
```

### Android

El proyecto Android ya está inicializado en `src-tauri/gen/android`.

Para compilar localmente necesitás JDK 17, Android SDK y NDK:

```bash
export JAVA_HOME=/ruta/al/jdk-17
export ANDROID_HOME=/ruta/al/android-sdk
export NDK_HOME="$ANDROID_HOME/ndk/27.0.12077973"

pnpm tauri android dev
```

El APK de debug también se compila en GitHub Actions
(`.github/workflows/android.yml`) y se descarga como artifact del workflow.

La firma release se configura con una keystore local o con secretos de GitHub; ver
[`docs/ANDROID-SIGNING.md`](docs/ANDROID-SIGNING.md).

Los pre-releases de Android, Linux y Windows se generan con el workflow manual
**Pre-release draft**; ver [`docs/PRE-RELEASE.md`](docs/PRE-RELEASE.md).

Comandos de verificación:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --tests
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
pnpm tsc --noEmit
pnpm build
```

---

## Documentación

- [`docs/README.md`](docs/README.md) — presentación, características y roadmap.
- [`docs/PLAN.md`](docs/PLAN.md) — fases y estado del proyecto.
- [`docs/SKILL.md`](docs/SKILL.md) — arquitectura e invariantes de implementación.
- [`docs/DATA-FORMAT.md`](docs/DATA-FORMAT.md) — formato de bytes y esquema de la bóveda.
- [`docs/DESIGN.md`](docs/DESIGN.md) — vistas, flujos y estados de UI.
- [`docs/THREAT-MODEL.md`](docs/THREAT-MODEL.md) — qué protege y qué no.
- [`docs/TESTING.md`](docs/TESTING.md) — contrato de pruebas.
- [`docs/adr/`](docs/adr/) — decisiones de arquitectura.
- [`AGENTS.md`](AGENTS.md) — guía de trabajo para desarrollo asistido.

---

## Privacidad

Los datos de pacientes no salen del dispositivo sin una acción explícita del profesional. Los
paquetes `.zip` contienen la bóveda cifrada. Los informes exportados salen sin cifrar y la app lo
advierte antes de generarlos.

La app facilita el cumplimiento de buenas prácticas de custodia y cifrado, pero **no declara
cumplimiento legal por sí sola**.

---

## Licencia

Apache License 2.0. Ver [`LICENSE`](LICENSE) y [`NOTICE`](NOTICE).

Los avisos de componentes de terceros están en
[`docs/THIRD-PARTY.md`](docs/THIRD-PARTY.md).
