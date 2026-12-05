//! Criptografía de Fichio VE: formato en disco y AEAD.
//!
//! Contrato: `docs/DATA-FORMAT.md` y `docs/SKILL.md` §2. Este módulo no toca UI ni sistema de
//! archivos: recibe bytes, devuelve bytes o un error tipado.

pub mod aead;
pub mod envelope;
pub mod file;
pub mod format;
pub mod kdf;

pub use aead::{AeadError, EncryptionKey, KEY_LEN, Sealed, TAG_LEN, open, seal};
pub use envelope::{
    EnvelopeError, KdfConfig, VaultKeys, create_vault_keys, random_kdf_params, rewrap_password,
    unwrap_with_mnemonic, unwrap_with_password, wrap_with_mnemonic, wrap_with_password,
};
pub use file::{AadContext, FileError, open_file, seal_file};
pub use format::{
    EncryptedFile, FORMAT_VERSION, FileKind, FormatError, GCM_TAG_LEN, HEADER_LEN, Header,
    KdfParams, MAGIC, NONCE_LEN, SALT_LEN, is_media_hash,
};
pub use kdf::{KdfError, derive_kek_from_password, derive_kek_from_seed};
