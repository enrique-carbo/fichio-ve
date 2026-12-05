//! Almacén de medios cifrados: `media/<hash>.enc` y `media/t_<hash>.enc`.
//!
//! Contrato: `docs/SKILL.md` §3. El nombre del blob es el SHA-256 del WebP clínico en claro, y
//! ese mismo hash es el AAD de la foto y de la miniatura.

use std::fs;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::atomic_file;
use crate::crypto::{
    AadContext, EncryptionKey, FileKind, KdfParams, is_media_hash, open_file, seal_file,
};

use super::{MediaError, prepare_media, sha256_hex};

/// Resultado de ingerir una imagen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedMedia {
    /// SHA-256 del WebP clínico; nombre y AAD de ambos blobs.
    pub hash: String,
    pub clinical_written: bool,
    pub thumbnail_written: bool,
    pub width: u32,
    pub height: u32,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
}

/// Acceso a un directorio `media/` con una DEK.
pub struct MediaStore<'a> {
    dir: &'a Path,
    dek: &'a EncryptionKey,
}

impl<'a> MediaStore<'a> {
    pub fn new(dir: &'a Path, dek: &'a EncryptionKey) -> Self {
        Self { dir, dek }
    }

    /// Procesa y guarda una imagen. Deduplica por hash: si el blob existe, no se reescribe.
    pub fn ingest(&self, input: &[u8]) -> Result<IngestedMedia, MediaError> {
        let prepared = prepare_media(input)?;
        let hash = prepared.hash;

        let clinical_path = self.clinical_path(&hash);
        let thumbnail_path = self.thumbnail_path(&hash);

        let clinical_written = if clinical_path.exists() {
            false
        } else {
            let encrypted = seal_file(
                self.dek,
                FileKind::Media,
                KdfParams::None,
                AadContext::MediaHash(&hash),
                &prepared.clinical,
            )?;
            atomic_file::write_atomic(&clinical_path, &encrypted)?;
            true
        };

        let thumbnail_written = if thumbnail_path.exists() {
            false
        } else {
            let encrypted = seal_file(
                self.dek,
                FileKind::Thumbnail,
                KdfParams::None,
                AadContext::MediaHash(&hash),
                &prepared.thumbnail,
            )?;
            atomic_file::write_atomic(&thumbnail_path, &encrypted)?;
            true
        };

        Ok(IngestedMedia {
            hash,
            clinical_written,
            thumbnail_written,
            width: prepared.width,
            height: prepared.height,
            thumbnail_width: prepared.thumbnail_width,
            thumbnail_height: prepared.thumbnail_height,
        })
    }

    /// Descifra la foto clínica y verifica que su contenido coincida con el nombre.
    pub fn read_clinical(&self, hash: &str) -> Result<Zeroizing<Vec<u8>>, MediaError> {
        validate_hash(hash)?;
        let path = self.clinical_path(hash);
        let bytes = fs::read(&path).map_err(|source| MediaError::Io {
            path: path.clone(),
            source,
        })?;

        let plaintext = open_file(
            self.dek,
            FileKind::Media,
            AadContext::MediaHash(hash),
            &bytes,
        )?;

        let actual = sha256_hex(&plaintext);
        if actual != hash {
            return Err(MediaError::HashMismatch {
                expected: hash.to_string(),
                actual,
            });
        }

        Ok(plaintext)
    }

    /// Descifra la miniatura. Su AAD está atado al hash clínico, no a un hash propio.
    pub fn read_thumbnail(&self, hash: &str) -> Result<Zeroizing<Vec<u8>>, MediaError> {
        validate_hash(hash)?;
        let path = self.thumbnail_path(hash);
        let bytes = fs::read(&path).map_err(|source| MediaError::Io {
            path: path.clone(),
            source,
        })?;

        open_file(
            self.dek,
            FileKind::Thumbnail,
            AadContext::MediaHash(hash),
            &bytes,
        )
        .map_err(MediaError::File)
    }

    pub fn has_clinical(&self, hash: &str) -> Result<bool, MediaError> {
        validate_hash(hash)?;
        Ok(self.clinical_path(hash).exists())
    }

    pub fn has_thumbnail(&self, hash: &str) -> Result<bool, MediaError> {
        validate_hash(hash)?;
        Ok(self.thumbnail_path(hash).exists())
    }

    fn clinical_path(&self, hash: &str) -> PathBuf {
        self.dir.join(format!("{hash}.enc"))
    }

    fn thumbnail_path(&self, hash: &str) -> PathBuf {
        self.dir.join(format!("t_{hash}.enc"))
    }
}

fn validate_hash(hash: &str) -> Result<(), MediaError> {
    if is_media_hash(hash) {
        Ok(())
    } else {
        Err(MediaError::InvalidHash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{KEY_LEN, seal_file};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    fn dek() -> EncryptionKey {
        EncryptionKey::from_bytes([0x42; KEY_LEN])
    }

    fn png_image(width: u32, height: u32) -> Vec<u8> {
        let mut image = RgbImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                image.put_pixel(x, y, Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
            }
        }

        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image)
            .write_to(&mut out, ImageFormat::Png)
            .expect("PNG");
        out.into_inner()
    }

    #[test]
    fn ingesta_crea_dos_blobs_y_los_lee() {
        // TESTING 3.5, 3.7 y 3.9.
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);
        let ingested = store.ingest(&png_image(400, 300)).expect("ingesta");

        assert!(ingested.clinical_written);
        assert!(ingested.thumbnail_written);
        assert_eq!((ingested.width, ingested.height), (400, 300));
        assert_eq!(
            (ingested.thumbnail_width, ingested.thumbnail_height),
            (320, 240)
        );
        assert!(dir.path().join(format!("{}.enc", ingested.hash)).exists());
        assert!(dir.path().join(format!("t_{}.enc", ingested.hash)).exists());

        let clinical = store.read_clinical(&ingested.hash).expect("lee clínica");
        assert_eq!(sha256_hex(&clinical), ingested.hash);

        let decoded = image::load_from_memory_with_format(&clinical, ImageFormat::WebP)
            .expect("WebP")
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (400, 300));

        let thumbnail = store.read_thumbnail(&ingested.hash).expect("lee miniatura");
        let decoded = image::load_from_memory_with_format(&thumbnail, ImageFormat::WebP)
            .expect("WebP")
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (320, 240));
    }

    #[test]
    fn deduplica_la_misma_imagen() {
        // TESTING 3.7.
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);
        let png = png_image(100, 100);

        let primera = store.ingest(&png).expect("primera");
        let segunda = store.ingest(&png).expect("segunda");

        assert_eq!(primera.hash, segunda.hash);
        assert!(!segunda.clinical_written);
        assert!(!segunda.thumbnail_written);

        let blobs = fs::read_dir(dir.path()).expect("dir").count();
        assert_eq!(blobs, 2);
    }

    #[test]
    fn corromper_el_blob_falla() {
        // TESTING 3.8.
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);
        let ingested = store.ingest(&png_image(80, 60)).expect("ingesta");

        let path = dir.path().join(format!("{}.enc", ingested.hash));
        let mut bytes = fs::read(&path).expect("lee");
        let ultimo = bytes.len() - 1;
        bytes[ultimo] ^= 0x01;
        fs::write(&path, bytes).expect("corrompe");

        assert!(matches!(
            store.read_clinical(&ingested.hash),
            Err(MediaError::File(_))
        ));
    }

    #[test]
    fn el_contenido_debe_coincidir_con_el_hash() {
        // TESTING 3.9: un blob válido con el AAD correcto pero otro contenido se detecta.
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);
        let hash = "a".repeat(64);

        let encrypted = seal_file(
            &dek,
            FileKind::Media,
            KdfParams::None,
            AadContext::MediaHash(&hash),
            b"esto no es el WebP que dice el nombre",
        )
        .expect("cifra");
        let path = dir.path().join(format!("{hash}.enc"));
        atomic_file::write_atomic(&path, &encrypted).expect("escribe");

        assert!(matches!(
            store.read_clinical(&hash),
            Err(MediaError::HashMismatch { .. })
        ));
    }

    #[test]
    fn un_hash_invalido_no_permite_salir_del_directorio() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);

        assert!(matches!(
            store.read_clinical("../otro"),
            Err(MediaError::InvalidHash)
        ));
        assert!(matches!(
            store.has_thumbnail("../otro"),
            Err(MediaError::InvalidHash)
        ));
    }

    #[test]
    fn la_miniatura_esta_atada_al_hash_clinico() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = dek();
        let store = MediaStore::new(dir.path(), &dek);
        let ingested = store.ingest(&png_image(50, 50)).expect("ingesta");

        let otro = "b".repeat(64);
        fs::copy(
            dir.path().join(format!("t_{}.enc", ingested.hash)),
            dir.path().join(format!("t_{otro}.enc")),
        )
        .expect("copia");

        assert!(matches!(
            store.read_thumbnail(&otro),
            Err(MediaError::File(_))
        ));
    }
}
