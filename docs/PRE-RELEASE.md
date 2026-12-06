# Pre-release de prueba

El workflow manual `.github/workflows/pre-release.yml` genera un **draft de GitHub Release** con
los tres targets.

## Ejecución

1. Actions → **Pre-release draft** → **Run workflow**.
2. Tag por defecto: `v0.1.0-pre.1`.
3. Al terminar, el release queda en **Draft** con los assets y `SHA256SUMS.txt`.

## Assets

| Plataforma | Formato |
| :--- | :--- |
| Android | APK `arm64`, firmado con la keystore release |
| Linux | AppImage y `.deb` x86_64 |
| Windows | Instalador NSIS x86_64 |

La versión interna de los binarios se toma del tag (`v0.1.0-pre.1` → `0.1.0-pre.1`).

## Limitaciones

- Los builds de escritorio de producción **no crean bóvedas**: solo restauran un `.zip` exportado
  desde Android (ADR 0008).
- Los instaladores de escritorio no están firmados con código. Windows puede mostrar SmartScreen;
  Linux puede requerir `chmod +x` sobre el AppImage.
- El APK es `arm64`. Los equipos Android de 32 bits no están cubiertos por este pre-release.
- Los informes PDF/Markdown todavía no están incluidos.

## Firma Android

El workflow usa los secretos `ANDROID_KEY_BASE64`, `ANDROID_KEY_ALIAS` y `ANDROID_KEY_PASSWORD`.
Ver [`ANDROID-SIGNING.md`](ANDROID-SIGNING.md).
