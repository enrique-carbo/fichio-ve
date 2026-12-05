//! Recuperación con la frase BIP-39 y cambio de contraseña.
//!
//! Orden obligatorio: desenvolver la DEK, **validar que abre la bóveda**, recién entonces
//! reescribir `key.enc`. Si la frase es válida para otra bóveda, o el `vault.enc` no abre, el
//! `key.enc` viejo queda intacto.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::atomic_file::{self, AtomicError};
use crate::crypto::{
    EncryptionKey, EnvelopeError, KdfConfig, rewrap_password, unwrap_with_mnemonic,
};

use super::model::VaultData;
use super::store::{VaultError, read_vault_with_backup, restore_vault_file};

#[derive(Debug)]
pub struct RecoveredVaultKeys {
    pub dek: EncryptionKey,
    pub vault: VaultData,
    pub recovered_from_backup: bool,
}

pub fn recover_vault_keys(
    key_path: &Path,
    recovery_path: &Path,
    vault_path: &Path,
    phrase: &str,
    new_password: &str,
    config: KdfConfig,
) -> Result<RecoveredVaultKeys, RecoveryError> {
    let recovery_file = fs::read(recovery_path).map_err(|source| RecoveryError::Io {
        path: recovery_path.to_path_buf(),
        source,
    })?;

    let dek = unwrap_with_mnemonic(&recovery_file, phrase)?;

    // La frase puede ser válida y pertenecer a otra bóveda. Verificar antes de tocar key.enc.
    let recovered = read_vault_with_backup(vault_path, &dek)?;
    let recovered_from_backup = recovered.backup.is_some();

    if recovered_from_backup {
        restore_vault_file(vault_path, &dek, &recovered.vault)?;
    }

    let new_key = rewrap_password(&dek, new_password, config)?;
    atomic_file::write_atomic(key_path, &new_key)?;

    Ok(RecoveredVaultKeys {
        dek,
        vault: recovered.vault,
        recovered_from_backup,
    })
}

#[derive(Debug)]
pub enum RecoveryError {
    Envelope(EnvelopeError),
    Vault(VaultError),
    Atomic(AtomicError),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Envelope(err) => write!(f, "{err}"),
            Self::Vault(err) => write!(f, "{err}"),
            Self::Atomic(err) => write!(f, "{err}"),
            Self::Io { path, source } => {
                write!(f, "no se pudo leer {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for RecoveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Envelope(err) => Some(err),
            Self::Vault(err) => Some(err),
            Self::Atomic(err) => Some(err),
            Self::Io { source, .. } => Some(source),
        }
    }
}

impl From<EnvelopeError> for RecoveryError {
    fn from(value: EnvelopeError) -> Self {
        Self::Envelope(value)
    }
}

impl From<VaultError> for RecoveryError {
    fn from(value: VaultError) -> Self {
        Self::Vault(value)
    }
}

impl From<AtomicError> for RecoveryError {
    fn from(value: AtomicError) -> Self {
        Self::Atomic(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{create_vault_keys, unwrap_with_password};
    use crate::vault::model::test_support::sample_vault;
    use crate::vault::write_vault_file;

    fn fast_config() -> KdfConfig {
        KdfConfig {
            m_cost: 8 * 1024,
            t_cost: 1,
            p_cost: 1,
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        key_path: PathBuf,
        recovery_path: PathBuf,
        vault_path: PathBuf,
        old_password: String,
        phrase: String,
        original_dek: Vec<u8>,
        vault: VaultData,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_path = dir.path().join("key.enc");
        let recovery_path = dir.path().join("recovery.enc");
        let vault_path = dir.path().join("vault.enc");
        let old_password = "contraseña vieja".to_string();

        let keys = create_vault_keys(&old_password, fast_config()).expect("crea");
        let vault = sample_vault();
        fs::write(&key_path, &keys.key_file).expect("key");
        fs::write(&recovery_path, &keys.recovery_file).expect("recovery");
        write_vault_file(&vault_path, &keys.dek, &vault).expect("vault");

        Fixture {
            _dir: dir,
            key_path,
            recovery_path,
            vault_path,
            old_password,
            phrase: keys.phrase.to_string(),
            original_dek: keys.dek.as_bytes().to_vec(),
            vault,
        }
    }

    #[test]
    fn recupera_valida_y_reescribe_key_enc() {
        let fixture = fixture();

        let recovered = recover_vault_keys(
            &fixture.key_path,
            &fixture.recovery_path,
            &fixture.vault_path,
            &fixture.phrase,
            "contraseña nueva",
            fast_config(),
        )
        .expect("recupera");

        assert_eq!(
            &recovered.dek.as_bytes()[..],
            fixture.original_dek.as_slice()
        );
        assert_eq!(recovered.vault, fixture.vault);
        assert!(!recovered.recovered_from_backup);

        let new_key = fs::read(&fixture.key_path).expect("key nueva");
        assert!(
            unwrap_with_password(&new_key, &fixture.old_password).is_err(),
            "la contraseña vieja ya no abre"
        );
        let dek = unwrap_with_password(&new_key, "contraseña nueva").expect("nueva abre");
        assert_eq!(&dek.as_bytes()[..], fixture.original_dek.as_slice());

        // La frase sigue siendo válida: recovery.enc no se tocó.
        let recovery = fs::read(&fixture.recovery_path).expect("recovery");
        let dek_frase = unwrap_with_mnemonic(&recovery, &fixture.phrase).expect("frase");
        assert_eq!(&dek_frase.as_bytes()[..], fixture.original_dek.as_slice());
    }

    #[test]
    fn una_frase_incorrecta_no_reescribe_key_enc() {
        let fixture = fixture();
        let old_key = fs::read(&fixture.key_path).expect("key vieja");
        let otra = create_vault_keys("otra", fast_config()).expect("otra bóveda");

        let error = recover_vault_keys(
            &fixture.key_path,
            &fixture.recovery_path,
            &fixture.vault_path,
            otra.phrase.as_str(),
            "contraseña nueva",
            fast_config(),
        )
        .expect_err("frase de otra bóveda");

        assert!(matches!(error, RecoveryError::Envelope(_)));
        assert_eq!(
            fs::read(&fixture.key_path).expect("key"),
            old_key,
            "el key.enc viejo queda intacto"
        );
        assert!(unwrap_with_password(&old_key, &fixture.old_password).is_ok());
    }
}
