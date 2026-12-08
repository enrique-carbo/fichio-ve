# Fichio VE 🩺🔒

**Fichio VE** (*Visual Evolution*) es una aplicación para documentar la evolución visual de
pacientes con fotografías clínicas, sin que esas fotos se mezclen con el carrete del teléfono.

La bóveda se cifra en el dispositivo. No hay servidores, ni cuentas, ni sincronización en la nube
de terceros: los datos viajan en un paquete `.zip` cifrado que el profesional guarda donde quiera.

---

## Roles: no es la misma app en las dos plataformas

Esto es deliberado y conviene entenderlo antes de instalar nada.

| Plataforma | Rol | Qué hace |
| :--- | :--- | :--- |
| **Android** | Dispositivo de entrada | Captura, asigna fotos a pacientes, archiva, libera espacio, sincroniza |
| **Escritorio** | Base persistente | Recibe la bóveda, organiza, compara, genera informes, sincroniza |

- **La bóveda se crea solo en Android.** El escritorio se empareja restaurando el primer `.zip`.
- **Los informes se generan solo en escritorio.**
- **Las imágenes nunca se liberan en escritorio.** Es el archivo: si el teléfono libera espacio,
  el escritorio conserva la copia.

Consecuencia práctica: **se necesita un dispositivo Android para empezar a usar Fichio VE.**

---

## ✨ Características

- **Bóveda cifrada:** AES-256-GCM con separación de claves (DEK/KEK) y derivación Argon2id.
  Todo el archivo —base y fotos— está cifrado en reposo.
- **Recuperación con 12 palabras (BIP-39, lista inglesa):** al crear la bóveda se genera una frase
  semilla de 128 bits. Restaura el acceso sin depender de nadie.
- **Captura en vivo o importación desde archivo.** Se puede fotografiar dentro de la app (con guía
  de encuadre) o sumar una imagen que ya esté en el dispositivo, eligiéndola con el selector del
  sistema. Es el camino para dermatoscopios, radiografías y fotos tomadas antes.
- **Captura sin carrete:** lo que se fotografía dentro de Fichio VE nunca pasa por `DCIM` ni por
  Google Fotos. Lo que se importa ya estaba en el dispositivo antes de entrar.
- **Comparador *Antes / Después*:** cortina arrastrable, lado a lado y *ghost overlay* de la foto
  anterior para repetir el encuadre.
- **Informes básicos (`.pdf` y `.md`):** cabecera del profesional, referencia del paciente,
  evolución e imágenes. Se generan en escritorio.
- **Sincronización BYOC:** paquete `.zip` cifrado que se guarda en Google Drive, Proton Drive, un
  USB o una carpeta de red, usando el selector del sistema. Sin SDK de nube.
- **Modo Privacidad:** oculta nombre e ID externo del paciente en pantalla y en informes.

### Lo que la app no hace, a propósito

- **No escanea la galería ni pide permisos globales de almacenamiento.** Solo procesa el archivo que
  el usuario elige de forma explícita.
- **El `<input type="file">` del WebView no se usa.** Deja un temporal en claro que la app no puede
  borrar; el selector nativo no.
- **No es la historia clínica oficial.** Es una herramienta de apoyo: el expediente completo vive
  en el sistema del profesional.
- **No destruye datos a pedido.** Archivar oculta; el texto clínico se conserva siempre. Una
  solicitud de supresión se resuelve fuera de la app.
- **No amplía imágenes.** Si se necesita más resolución, se resuelve con herramientas externas.
  Ojo: el aumento con IA inventa detalle; sirve para presentar, no como evidencia diagnóstica.
- **No convierte HEIC/AVIF.** El selector acepta JPEG, PNG, WebP, TIFF, BMP y GIF; un HEIC se
  convierte fuera de la app antes de importarlo.

---

## ☁️ Sincronización

**Fichio VE** no tiene servidores propios ni cuentas de usuario.

1. Exportás un `.zip` cifrado (completo o solo fotos nuevas).
2. Lo guardás donde quieras: nube personal, USB, red local.
3. En el otro dispositivo, importás el `.zip`.

El **paquete incremental reenvía la base completa** (`vault.enc`) y solo ahorra fotos. Se llama
"rápida" en la UI, no "diferencial".

**El teléfono no es un respaldo.** El respaldo es el escritorio. El hábito correcto es
**sincronizar al cerrar el día**.

**La liberación de espacio no toca fotos sin exportar.** La app solo propone medios que ya salieron
al menos una vez en un `.zip`; si no alcanza, primero hay que exportar.

**Las 12 palabras recuperan la clave, no los datos.** Sirven para abrir una copia existente de la
bóveda; si el teléfono se pierde sin un `.zip`, no traen de vuelta las fotos.

---

## 🛠️ Stack

- **Runtime:** Tauri v2 (Rust) — Android y escritorio (Windows, macOS, Linux).
- **Frontend:** React 19 + TypeScript + Tailwind CSS v4, con **Lucide** (`lucide-react`) para
  iconografía.
- **Criptografía:** `aes-gcm`, `argon2`, `bip39`, `sha2`, `rand`, `zeroize`.
- **Medios:** `image` (decodificación, orientación EXIF y filtros), `webp`/libwebp (codificación
  lossy q88/q70), `sha2` (hash), `zip` con `Stored`.
- **Informes:** `printpdf`, solo en escritorio.

---

## 🗺️ Roadmap

- **v1.0:** bóveda cifrada, captura Android, directorio, expediente, comparador, sync `.zip` e
  informes `.pdf`/`.md` en escritorio.
- **v1.1:** desbloqueo biométrico con Android Keystore, registro de auditoría cifrado, resolución
  asistida de conflictos de nota, **modo de calidad de captura** (cámara del sistema para macro y
  detalle fino) y sincronización directa por Wi-Fi local.
- **v2.0:** interoperabilidad HL7 FHIR (`Patient`, `DiagnosticReport`, `Media`).

---

## 🚀 Desarrollo

```bash
pnpm install

# Escritorio
pnpm tauri dev

# Android (primera vez)
pnpm tauri android init
pnpm tauri android dev

# El APK de debug también se compila en GitHub Actions
# (.github/workflows/android.yml) y se descarga como artifact.

# Firma release: ver ANDROID-SIGNING.md
# (.github/workflows/android-release.yml, solo manual).

# Pre-release Android + Linux + Windows: ver PRE-RELEASE.md
# (.github/workflows/pre-release.yml, solo manual).

# Verificaciones
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tsc --noEmit
```

Antes de escribir código conviene leer `PLAN.md` y los ADRs en `docs/adr/`.

---

## 🛡️ Privacidad y marco legal

Fichio VE **facilita** el cumplimiento de la Ley 25.326 (Protección de Datos Personales) y la Ley
26.529 (Derechos del Paciente) en Argentina, y de normativas equivalentes: cifrado en reposo,
custodia local, control de acceso y mínimo dato.

**No declara cumplimiento legal por sí sola.** La conservación de la historia clínica, la
integridad de los registros y el tratamiento de una solicitud de supresión siguen siendo
responsabilidad del profesional y de su sistema de historia clínica principal. Los límites del
modelo de seguridad están en `docs/THREAT-MODEL.md`.

Los informes exportados **salen sin cifrar**, a la ruta que elija el profesional. La app lo avisa
en cada exportación.

## 📄 Licencia

Apache License 2.0. Ver [`LICENSE`](../LICENSE) y [`NOTICE`](../NOTICE).
