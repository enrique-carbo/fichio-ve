# Firma de Android

La firma release **no se versiona**. La keystore, `keystore.properties` y las contraseñas viven
fuera de Git.

## 1. Generar la keystore

```bash
keytool -genkeypair -v \
  -keystore ~/fichio-upload.jks \
  -keyalg RSA -keysize 2048 -validity 10000 \
  -alias upload
```

Guardá el archivo y las contraseñas en un lugar seguro. Si se pierden, no vas a poder publicar
actualizaciones de la app con la misma identidad.

## 2. Build local

Creá `src-tauri/gen/android/keystore.properties` (está ignorado por Git):

```properties
password=TU_PASSWORD
keyAlias=upload
storeFile=/home/usuario/fichio-upload.jks
```

Después:

```bash
export JAVA_HOME=/ruta/al/jdk-17
export ANDROID_HOME=/ruta/al/android-sdk
export NDK_HOME="$ANDROID_HOME/ndk/27.0.12077973"

pnpm tauri android build --apk --target aarch64 --ci
```

El APK queda en `src-tauri/gen/android/app/build/outputs/apk/universal/release/`.

## 3. GitHub Actions

El workflow manual `.github/workflows/android-release.yml` firma el APK con tres secretos del
repositorio:

| Secreto | Contenido |
| :--- | :--- |
| `ANDROID_KEY_BASE64` | La keystore codificada en base64, sin saltos de línea |
| `ANDROID_KEY_ALIAS` | `upload` (o el alias elegido) |
| `ANDROID_KEY_PASSWORD` | La contraseña de la keystore |

Para generar el base64:

```bash
base64 -w0 ~/fichio-upload.jks
```

Cargalos en **Settings → Secrets and variables → Actions → New repository secret**.

El workflow recorta espacios accidentales al principio/final del alias y la contraseña, y verifica
la keystore con `keytool` antes de compilar. Si la contraseña no coincide, falla ahí con un mensaje
claro en vez de romper el empaquetado.

Después ejecutá el workflow **Android release APK** desde la pestaña Actions. El artifact queda como
`fichio-ve-android-release`.

## Workflows manuales

Tanto el APK de debug como el release se compilan **solo con `workflow_dispatch`**. Un push no
dispara builds automáticamente.
