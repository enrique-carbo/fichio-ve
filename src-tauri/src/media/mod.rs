//! Pipeline y almacenamiento de medios.
//!
//! Contrato: `docs/SKILL.md` §3 y `docs/DATA-FORMAT.md` §10. El pipeline transforma una imagen
//! de entrada en dos WebP (clínica y miniatura) y un hash; el almacén las cifra y las guarda por
//! contenido.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::atomic_file::AtomicError;
use crate::crypto::FileError;

pub mod pipeline;
pub mod store;

pub use pipeline::{PreparedMedia, prepare_media};
pub use store::{IngestedMedia, MediaStore};

/// 40 MiB de entrada. Se valida antes de decodificar.
pub const MAX_INPUT_BYTES: usize = 40 * 1024 * 1024;
/// 50 megapíxeles. Se valida después de leer las dimensiones y antes de asignar los píxeles.
pub const MAX_PIXELS: u64 = 50_000_000;

pub const CLINICAL_MAX_SIDE: u32 = 2048;
pub const THUMBNAIL_MAX_SIDE: u32 = 320;
pub const CLINICAL_QUALITY: f32 = 88.0;
pub const THUMBNAIL_QUALITY: f32 = 70.0;

/// SHA-256 en hexadecimal minúsculas. Es el nombre del blob clínico y su AAD.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for &byte in digest.iter() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[derive(Debug)]
pub enum MediaError {
    TooLarge { bytes: usize, max: usize },
    TooManyPixels { pixels: u64, max: u64 },
    ZeroDimensions,
    ImageIo(io::Error),
    Decode(image::ImageError),
    Encode(String),
    InvalidHash,
    HashMismatch { expected: String, actual: String },
    File(FileError),
    Atomic(AtomicError),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => write!(
                f,
                "la imagen ocupa {bytes} bytes y supera el límite de {max}"
            ),
            Self::TooManyPixels { pixels, max } => write!(
                f,
                "la imagen tiene {pixels} píxeles y supera el límite de {max}"
            ),
            Self::ZeroDimensions => write!(f, "la imagen no tiene dimensiones"),
            Self::ImageIo(err) => write!(f, "no se pudo leer la imagen: {err}"),
            Self::Decode(err) => write!(f, "no se pudo decodificar la imagen: {err}"),
            Self::Encode(err) => write!(f, "no se pudo codificar el WebP: {err}"),
            Self::InvalidHash => write!(f, "hash de medio inválido"),
            Self::HashMismatch { expected, actual } => write!(
                f,
                "el contenido no coincide con su hash: esperado {expected}, calculado {actual}"
            ),
            Self::File(err) => write!(f, "archivo de medio inválido: {err}"),
            Self::Atomic(err) => write!(f, "no se pudo guardar el medio: {err}"),
            Self::Io { path, source } => {
                write!(f, "no se pudo leer {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ImageIo(err) => Some(err),
            Self::Decode(err) => Some(err),
            Self::File(err) => Some(err),
            Self::Atomic(err) => Some(err),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<image::ImageError> for MediaError {
    fn from(value: image::ImageError) -> Self {
        Self::Decode(value)
    }
}

impl From<FileError> for MediaError {
    fn from(value: FileError) -> Self {
        Self::File(value)
    }
}

impl From<AtomicError> for MediaError {
    fn from(value: AtomicError) -> Self {
        Self::Atomic(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_conocido() {
        // SHA-256 de "abc", vector estándar.
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
