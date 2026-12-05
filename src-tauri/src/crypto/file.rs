//! Contenedor cifrado genérico: cabecera de 64 bytes + AEAD + AAD por tipo.
//!
//! Contrato: `docs/DATA-FORMAT.md` §2, §2.1 y §3. Es la única función que compone un archivo
//! cifrado; la usan la bóveda, los medios, el estado local y la envoltura de la DEK.
//!
//! El AAD no se guarda: se reconstruye desde la cabecera y, en los medios, desde el hash del
//! nombre del archivo. Por eso el hash **tiene que** estar disponible antes de descifrar.

use std::fmt;

use zeroize::Zeroizing;

use super::aead::{AeadError, EncryptionKey, open, seal};
use super::format::{
    EncryptedFile, FileKind, FormatError, GCM_TAG_LEN, HEADER_LEN, Header, KdfParams, NONCE_LEN,
    is_media_hash,
};

/// Contexto del AAD. Es un enum, no un `&str`, para que no se pueda pasar un `schemaVersion`
/// a una bóveda ni un hash a una clave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AadContext<'a> {
    /// `key.enc`, `recovery.enc`, `vault.enc` y `!estado.local`: contexto vacío.
    Plain,
    /// `media/<hash>.enc` y `media/t_<hash>.enc`: hash clínico en minúsculas.
    MediaHash(&'a str),
}

/// Cifra `plaintext` y devuelve el archivo completo (cabecera + ciphertext + tag).
pub fn seal_file(
    key: &EncryptionKey,
    kind: FileKind,
    kdf: KdfParams,
    context: AadContext<'_>,
    plaintext: &[u8],
) -> Result<Vec<u8>, FileError> {
    validate_kdf(kind, kdf)?;

    // El AAD no incluye el nonce, así que se puede calcular antes de sellar.
    let header = Header::new(kind, kdf, [0u8; NONCE_LEN]);
    let aad = aad_for(&header, context)?;
    let sealed = seal(key, &aad, plaintext)?;

    let header = Header::new(kind, kdf, sealed.nonce);
    let mut out = Vec::with_capacity(HEADER_LEN + sealed.ciphertext.len());
    out.extend_from_slice(&header.encode());
    out.extend_from_slice(&sealed.ciphertext);
    debug_assert_eq!(out.len(), HEADER_LEN + plaintext.len() + GCM_TAG_LEN);
    Ok(out)
}

/// Descifra y autentica un archivo completo, verificando el tipo esperado.
pub fn open_file(
    key: &EncryptionKey,
    expected: FileKind,
    context: AadContext<'_>,
    bytes: &[u8],
) -> Result<Zeroizing<Vec<u8>>, FileError> {
    let file = EncryptedFile::parse(bytes)?;
    let found = file.header().kind();
    if found != expected {
        return Err(FileError::WrongKind { expected, found });
    }
    open_parsed(&file, key, context)
}

/// Igual que `open_file`, pero recibe una cabecera ya parseada.
///
/// Lo usa la envoltura de la DEK, que necesita leer `kdf` antes de derivar la KEK.
pub(crate) fn open_parsed(
    file: &EncryptedFile<'_>,
    key: &EncryptionKey,
    context: AadContext<'_>,
) -> Result<Zeroizing<Vec<u8>>, FileError> {
    validate_kdf(file.header().kind(), file.header().kdf())?;
    let aad = aad_for(file.header(), context)?;
    let plaintext = open(key, &aad, file.header().nonce(), file.payload())?;
    Ok(plaintext)
}

fn validate_kdf(kind: FileKind, kdf: KdfParams) -> Result<(), FileError> {
    let expected_argon2 = matches!(kind, FileKind::Key | FileKind::Recovery);
    let is_argon2 = matches!(kdf, KdfParams::Argon2id { .. });

    if expected_argon2 == is_argon2 {
        Ok(())
    } else {
        Err(FileError::InvalidKdfForKind {
            kind,
            expected_argon2,
        })
    }
}

fn aad_for(header: &Header, context: AadContext<'_>) -> Result<Vec<u8>, FileError> {
    match (header.kind(), context) {
        (FileKind::Media | FileKind::Thumbnail, AadContext::MediaHash(hash)) => {
            if !is_media_hash(hash) {
                return Err(FileError::InvalidMediaHash);
            }
            Ok(header.aad_media(hash))
        }
        (FileKind::Media | FileKind::Thumbnail, AadContext::Plain) => {
            Err(FileError::MissingMediaHash)
        }
        (_, AadContext::MediaHash(_)) => Err(FileError::UnexpectedMediaHash),
        (_, AadContext::Plain) => Ok(header.aad_plain()),
    }
}

#[derive(Debug)]
pub enum FileError {
    Format(FormatError),
    Aead(AeadError),
    WrongKind {
        expected: FileKind,
        found: FileKind,
    },
    InvalidKdfForKind {
        kind: FileKind,
        expected_argon2: bool,
    },
    MissingMediaHash,
    UnexpectedMediaHash,
    InvalidMediaHash,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(err) => write!(f, "formato inválido: {err}"),
            Self::Aead(AeadError::AuthenticationFailed) => {
                write!(f, "no se pudo autenticar el contenido")
            }
            Self::Aead(err) => write!(f, "falló el cifrado: {err}"),
            Self::WrongKind { expected, found } => write!(
                f,
                "se esperaba un archivo de tipo {} y llegó uno de tipo {}",
                expected.as_u8(),
                found.as_u8()
            ),
            Self::InvalidKdfForKind {
                kind,
                expected_argon2,
            } => {
                let requirement = if *expected_argon2 {
                    "usar Argon2id"
                } else {
                    "no usar KDF"
                };
                write!(f, "el tipo {} debe {requirement}", kind.as_u8())
            }
            Self::MissingMediaHash => write!(f, "los medios necesitan un hash en el AAD"),
            Self::UnexpectedMediaHash => {
                write!(f, "este tipo de archivo no lleva hash en el AAD")
            }
            Self::InvalidMediaHash => {
                write!(
                    f,
                    "el hash del medio debe ser 64 caracteres hex en minúsculas"
                )
            }
        }
    }
}

impl std::error::Error for FileError {}

impl From<FormatError> for FileError {
    fn from(value: FormatError) -> Self {
        Self::Format(value)
    }
}

impl From<AeadError> for FileError {
    fn from(value: AeadError) -> Self {
        Self::Aead(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::aead::KEY_LEN;

    fn key() -> EncryptionKey {
        EncryptionKey::from_bytes([0x11; KEY_LEN])
    }

    fn hash(byte: &str) -> String {
        byte.repeat(64)
    }

    fn argon2_kdf() -> KdfParams {
        KdfParams::argon2id(8 * 1024, 1, 1, [7u8; 16]).expect("KDF válido")
    }

    #[test]
    fn vault_ida_y_vuelta() {
        let plaintext = br#"{"schemaVersion":1}"#;
        let file = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            plaintext,
        )
        .expect("cifra");

        assert_eq!(file.len(), HEADER_LEN + plaintext.len() + GCM_TAG_LEN);

        let abierto =
            open_file(&key(), FileKind::Vault, AadContext::Plain, &file).expect("descifra");
        assert_eq!(&*abierto, plaintext);
    }

    #[test]
    fn media_ida_y_vuelta_con_su_hash() {
        let h = hash("a");
        let file = seal_file(
            &key(),
            FileKind::Media,
            KdfParams::None,
            AadContext::MediaHash(&h),
            b"webp clinico",
        )
        .expect("cifra");

        let abierto =
            open_file(&key(), FileKind::Media, AadContext::MediaHash(&h), &file).expect("descifra");
        assert_eq!(&*abierto, b"webp clinico");
    }

    #[test]
    fn un_medio_renombrado_no_autentica() {
        let h = hash("a");
        let otro = hash("b");
        let file = seal_file(
            &key(),
            FileKind::Media,
            KdfParams::None,
            AadContext::MediaHash(&h),
            b"webp",
        )
        .expect("cifra");

        let error = open_file(&key(), FileKind::Media, AadContext::MediaHash(&otro), &file)
            .expect_err("el hash no coincide");

        assert!(matches!(
            error,
            FileError::Aead(AeadError::AuthenticationFailed)
        ));
    }

    #[test]
    fn la_miniatura_usa_el_hash_del_nombre() {
        // DATA-FORMAT §2.1: `t_<hash>` usa el hash clínico, no el de la miniatura.
        let clinico = hash("c");
        let file = seal_file(
            &key(),
            FileKind::Thumbnail,
            KdfParams::None,
            AadContext::MediaHash(&clinico),
            b"webp miniatura",
        )
        .expect("cifra");

        assert!(
            open_file(
                &key(),
                FileKind::Thumbnail,
                AadContext::MediaHash(&clinico),
                &file
            )
            .is_ok()
        );
    }

    #[test]
    fn vault_no_acepta_hash_de_medio() {
        let h = hash("a");
        let error = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::MediaHash(&h),
            b"{}",
        )
        .expect_err("un vault no lleva hash");

        assert!(matches!(error, FileError::UnexpectedMediaHash));
    }

    #[test]
    fn un_medio_exige_hash() {
        let error = seal_file(
            &key(),
            FileKind::Media,
            KdfParams::None,
            AadContext::Plain,
            b"webp",
        )
        .expect_err("un medio necesita hash");

        assert!(matches!(error, FileError::MissingMediaHash));
    }

    #[test]
    fn rechaza_hash_mal_formado() {
        for invalido in [hash("A"), hash("g"), "a".repeat(63), "a".repeat(65)] {
            let error = seal_file(
                &key(),
                FileKind::Media,
                KdfParams::None,
                AadContext::MediaHash(&invalido),
                b"webp",
            )
            .expect_err("hash inválido");

            assert!(matches!(error, FileError::InvalidMediaHash));
        }
    }

    #[test]
    fn el_kdf_debe_coincidir_con_el_tipo() {
        let error = seal_file(
            &key(),
            FileKind::Vault,
            argon2_kdf(),
            AadContext::Plain,
            b"{}",
        )
        .expect_err("un vault no usa KDF");
        assert!(matches!(error, FileError::InvalidKdfForKind { .. }));

        let error = seal_file(
            &key(),
            FileKind::Key,
            KdfParams::None,
            AadContext::Plain,
            &[0u8; 32],
        )
        .expect_err("key.enc exige Argon2id");
        assert!(matches!(error, FileError::InvalidKdfForKind { .. }));
    }

    #[test]
    fn verifica_el_tipo_esperado() {
        let file = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            b"{}",
        )
        .expect("cifra");

        let error = open_file(&key(), FileKind::Key, AadContext::Plain, &file)
            .expect_err("tipo equivocado");

        assert!(matches!(
            error,
            FileError::WrongKind {
                expected: FileKind::Key,
                found: FileKind::Vault
            }
        ));
    }

    #[test]
    fn nonce_nuevo_en_cada_escritura() {
        let primero = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            b"{}",
        )
        .expect("primer archivo");
        let segundo = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            b"{}",
        )
        .expect("segundo archivo");

        assert_ne!(primero, segundo);
        assert!(open_file(&key(), FileKind::Vault, AadContext::Plain, &primero).is_ok());
        assert!(open_file(&key(), FileKind::Vault, AadContext::Plain, &segundo).is_ok());
    }

    #[test]
    fn un_bit_corrupto_falla() {
        let mut file = seal_file(
            &key(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            b"{}",
        )
        .expect("cifra");
        let ultimo = file.len() - 1;
        file[ultimo] ^= 0x01;

        let error =
            open_file(&key(), FileKind::Vault, AadContext::Plain, &file).expect_err("corrupto");
        assert!(matches!(
            error,
            FileError::Aead(AeadError::AuthenticationFailed)
        ));
    }

    #[test]
    fn cabecera_incompleta_falla() {
        let error = open_file(&key(), FileKind::Vault, AadContext::Plain, &[0u8; 63])
            .expect_err("cabecera incompleta");
        assert!(matches!(
            error,
            FileError::Format(FormatError::TooShort { .. })
        ));
    }
}
