//! Envoltura de la DEK: `key.enc` y `recovery.enc`.
//!
//! Contrato: `docs/DATA-FORMAT.md` §3 y §3.1; `docs/SKILL.md` §2.2.
//!
//! La DEK es la clave que cifra la bóveda y los medios. **No se deriva de la contraseña**: se
//! genera una vez con el sistema operativo y se guarda envuelta dos veces:
//!
//! - `key.enc`      = DEK cifrada con `Argon2id(NFC(contraseña))`
//! - `recovery.enc` = DEK cifrada con `Argon2id(BIP-39(frase, ""))`
//!
//! La ventaja del esquema DEK/KEK: cambiar la contraseña solo reescribe `key.enc`. La DEK no
//! cambia, así que no hay que recifrar `vault.enc` ni las fotos.
//!
//! La frase es de **12 palabras (128 bits)** de la lista inglesa de BIP-39. La lista está fija
//! para v1: cambiarla cambiaría la semilla y haría irrecuperables las bóvedas existentes.

use std::fmt;

use bip39::Mnemonic;
use zeroize::Zeroizing;

use super::aead::{AeadError, EncryptionKey, KEY_LEN};
use super::file::{AadContext, FileError, open_parsed, seal_file};
use super::format::{
    EncryptedFile, FileKind, FormatError, KDF_DEFAULT_M_COST, KDF_DEFAULT_P_COST,
    KDF_DEFAULT_T_COST, KdfParams, SALT_LEN,
};
use super::kdf::{KdfError, derive_kek_from_password, derive_kek_from_seed};

/// 128 bits de entropía → 12 palabras BIP-39.
const MNEMONIC_ENTROPY_LEN: usize = 16;

/// Costo del Argon2id para archivos nuevos.
///
/// Los valores por defecto son los del contrato; se pueden bajar para tests o para un
/// dispositivo muy lento (Fase 0). Cada archivo guarda sus propios parámetros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfConfig {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfConfig {
    fn default() -> Self {
        Self {
            m_cost: KDF_DEFAULT_M_COST,
            t_cost: KDF_DEFAULT_T_COST,
            p_cost: KDF_DEFAULT_P_COST,
        }
    }
}

impl KdfConfig {
    /// Costo reducido para crear bóvedas nuevas en Android.
    ///
    /// El escritorio mantiene 64 MiB × 3. En un teléfono de gama media el costo completo hace
    /// que crear o recuperar la bóveda tarde varios segundos; 32 MiB × 2 sigue estando dentro
    /// del rango aceptado por el formato y reduce el trabajo a la mitad.
    pub fn mobile() -> Self {
        Self {
            m_cost: 32_768,
            t_cost: 2,
            p_cost: 1,
        }
    }
}

/// Resultado de crear una bóveda nueva: la DEK, sus dos envolturas y la frase de recuperación.
///
/// No implementa `Debug` a propósito: imprimiría la frase.
pub struct VaultKeys {
    pub dek: EncryptionKey,
    pub key_file: Vec<u8>,
    pub recovery_file: Vec<u8>,
    /// 12 palabras para mostrar una sola vez. Se borra al salir de scope.
    pub phrase: Zeroizing<String>,
}

/// Crea la DEK y sus dos envolturas con parámetros Argon2id nuevos (salt aleatorio cada una).
pub fn create_vault_keys(password: &str, config: KdfConfig) -> Result<VaultKeys, EnvelopeError> {
    let dek = EncryptionKey::generate()?;

    let mut entropy = Zeroizing::new([0u8; MNEMONIC_ENTROPY_LEN]);
    getrandom::fill(&mut *entropy).map_err(|_| EnvelopeError::RandomUnavailable)?;
    let mnemonic = Mnemonic::from_entropy(&*entropy)?;

    let key_file = wrap_with_password(&dek, password, random_kdf_params(config)?)?;
    let recovery_file = wrap_with_mnemonic(&dek, &mnemonic, random_kdf_params(config)?)?;

    Ok(VaultKeys {
        dek,
        key_file,
        recovery_file,
        phrase: Zeroizing::new(mnemonic.to_string()),
    })
}

/// Genera un `KdfParams` con salt aleatorio y el costo indicado.
pub fn random_kdf_params(config: KdfConfig) -> Result<KdfParams, EnvelopeError> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|_| EnvelopeError::RandomUnavailable)?;
    KdfParams::argon2id(config.m_cost, config.t_cost, config.p_cost, salt)
        .map_err(EnvelopeError::Format)
}

/// Envuelve la DEK con una KEK derivada de la contraseña.
pub fn wrap_with_password(
    dek: &EncryptionKey,
    password: &str,
    kdf: KdfParams,
) -> Result<Vec<u8>, EnvelopeError> {
    let kek = derive_kek_from_password(password, kdf)?;
    wrap_dek(dek, &kek, FileKind::Key, kdf)
}

/// Envuelve la DEK con una KEK derivada de la semilla BIP-39.
pub fn wrap_with_mnemonic(
    dek: &EncryptionKey,
    mnemonic: &Mnemonic,
    kdf: KdfParams,
) -> Result<Vec<u8>, EnvelopeError> {
    let seed = Zeroizing::new(mnemonic.to_seed(""));
    let kek = derive_kek_from_seed(&*seed, kdf)?;
    wrap_dek(dek, &kek, FileKind::Recovery, kdf)
}

/// Envuelve la DEK con una contraseña nueva. Es el camino de recuperación: la DEK no cambia.
pub fn rewrap_password(
    dek: &EncryptionKey,
    new_password: &str,
    config: KdfConfig,
) -> Result<Vec<u8>, EnvelopeError> {
    wrap_with_password(dek, new_password, random_kdf_params(config)?)
}

/// Desenvuelve la DEK con la contraseña diaria.
pub fn unwrap_with_password(file: &[u8], password: &str) -> Result<EncryptionKey, EnvelopeError> {
    let encrypted = parse_expected(file, FileKind::Key)?;
    let kek = derive_kek_from_password(password, encrypted.header().kdf())?;
    open_dek(&encrypted, &kek)
}

/// Desenvuelve la DEK con la frase de 12 palabras.
///
/// La frase se normaliza a minúsculas y se recortan los extremos: BIP-39 usa palabras en
/// minúsculas y un usuario puede pegar la frase con mayúsculas o espacios de más.
pub fn unwrap_with_mnemonic(file: &[u8], phrase: &str) -> Result<EncryptionKey, EnvelopeError> {
    let encrypted = parse_expected(file, FileKind::Recovery)?;
    let normalized: Zeroizing<String> = Zeroizing::new(phrase.trim().to_lowercase());
    let mnemonic = Mnemonic::parse(normalized.as_str())?;
    let seed = Zeroizing::new(mnemonic.to_seed(""));
    let kek = derive_kek_from_seed(&*seed, encrypted.header().kdf())?;
    open_dek(&encrypted, &kek)
}

fn open_dek(
    encrypted: &EncryptedFile<'_>,
    kek: &EncryptionKey,
) -> Result<EncryptionKey, EnvelopeError> {
    let plaintext = match open_parsed(encrypted, kek, AadContext::Plain) {
        Ok(plaintext) => plaintext,
        Err(FileError::Aead(err)) => return Err(EnvelopeError::Aead(err)),
        Err(err) => return Err(EnvelopeError::File(err)),
    };

    EncryptionKey::from_exact_slice(&plaintext).ok_or(EnvelopeError::InvalidDekLength {
        len: plaintext.len(),
    })
}

fn wrap_dek(
    dek: &EncryptionKey,
    kek: &EncryptionKey,
    kind: FileKind,
    kdf: KdfParams,
) -> Result<Vec<u8>, EnvelopeError> {
    Ok(seal_file(
        kek,
        kind,
        kdf,
        AadContext::Plain,
        dek.as_bytes(),
    )?)
}

fn parse_expected(file: &[u8], expected: FileKind) -> Result<EncryptedFile<'_>, EnvelopeError> {
    let encrypted = EncryptedFile::parse(file)?;
    let found = encrypted.header().kind();
    if found != expected {
        return Err(EnvelopeError::WrongKind { expected, found });
    }
    Ok(encrypted)
}

#[derive(Debug)]
pub enum EnvelopeError {
    Format(FormatError),
    Kdf(KdfError),
    Aead(AeadError),
    File(FileError),
    Bip39(bip39::Error),
    RandomUnavailable,
    WrongKind { expected: FileKind, found: FileKind },
    InvalidDekLength { len: usize },
}

impl fmt::Display for EnvelopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(err) => write!(f, "formato inválido: {err}"),
            Self::Kdf(err) => write!(f, "no se pudo derivar la clave: {err}"),
            Self::Aead(AeadError::AuthenticationFailed) => write!(
                f,
                "no se pudo abrir: la contraseña/frase o el archivo no coinciden"
            ),
            Self::Aead(err) => write!(f, "falló el cifrado: {err}"),
            Self::File(err) => write!(f, "archivo cifrado inválido: {err}"),
            Self::Bip39(err) => write!(f, "frase BIP-39 inválida: {err}"),
            Self::RandomUnavailable => {
                write!(f, "no se pudo obtener aleatoriedad del sistema")
            }
            Self::WrongKind { expected, found } => write!(
                f,
                "se esperaba un archivo de tipo {} y llegó uno de tipo {}",
                expected.as_u8(),
                found.as_u8()
            ),
            Self::InvalidDekLength { len } => {
                write!(f, "la clave envuelta no mide {KEY_LEN} bytes (mide {len})")
            }
        }
    }
}

impl std::error::Error for EnvelopeError {}

impl From<FormatError> for EnvelopeError {
    fn from(value: FormatError) -> Self {
        Self::Format(value)
    }
}

impl From<KdfError> for EnvelopeError {
    fn from(value: KdfError) -> Self {
        Self::Kdf(value)
    }
}

impl From<AeadError> for EnvelopeError {
    fn from(value: AeadError) -> Self {
        Self::Aead(value)
    }
}

impl From<FileError> for EnvelopeError {
    fn from(value: FileError) -> Self {
        Self::File(value)
    }
}

impl From<bip39::Error> for EnvelopeError {
    fn from(value: bip39::Error) -> Self {
        Self::Bip39(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::format::HEADER_LEN;

    const PASSWORD: &str = "contraseña correcta";
    /// Vector BIP-39 válido y distinto de la frase aleatoria de una bóveda nueva.
    const OTRA_FRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon \
                              abandon abandon abandon about";

    fn fast_config() -> KdfConfig {
        KdfConfig {
            m_cost: 8 * 1024,
            t_cost: 1,
            p_cost: 1,
        }
    }

    #[test]
    fn el_costo_movil_es_menor_y_sigue_siendo_valido() {
        let mobile = KdfConfig::mobile();
        assert!(mobile.m_cost < KdfConfig::default().m_cost);
        assert!(mobile.t_cost < KdfConfig::default().t_cost);
        assert!(
            KdfParams::argon2id(
                mobile.m_cost,
                mobile.t_cost,
                mobile.p_cost,
                [0x11; SALT_LEN]
            )
            .is_ok()
        );
    }

    fn create() -> VaultKeys {
        create_vault_keys(PASSWORD, fast_config()).expect("crea la bóveda")
    }

    #[test]
    fn crea_dos_archivos_de_112_bytes() {
        // TESTING 2.1: cabecera 64 + DEK 32 + tag 16.
        let keys = create();

        assert_eq!(keys.key_file.len(), 112);
        assert_eq!(keys.recovery_file.len(), 112);

        let key = EncryptedFile::parse(&keys.key_file).expect("key.enc válido");
        assert_eq!(key.header().kind(), FileKind::Key);
        assert!(matches!(key.header().kdf(), KdfParams::Argon2id { .. }));

        let recovery = EncryptedFile::parse(&keys.recovery_file).expect("recovery.enc válido");
        assert_eq!(recovery.header().kind(), FileKind::Recovery);
        assert!(matches!(
            recovery.header().kdf(),
            KdfParams::Argon2id { .. }
        ));

        assert_eq!(keys.phrase.split_whitespace().count(), 12);
    }

    #[test]
    fn key_y_recovery_tienen_salt_independiente() {
        let keys = create();

        let key = EncryptedFile::parse(&keys.key_file).expect("key.enc");
        let recovery = EncryptedFile::parse(&keys.recovery_file).expect("recovery.enc");

        let (
            KdfParams::Argon2id { salt: salt_key, .. },
            KdfParams::Argon2id {
                salt: salt_recovery,
                ..
            },
        ) = (key.header().kdf(), recovery.header().kdf())
        else {
            panic!("ambos deben usar Argon2id");
        };

        assert_ne!(salt_key, salt_recovery);
    }

    #[test]
    fn ida_y_vuelta_con_contrasena() {
        // TESTING 1.1.
        let keys = create();
        let recovered = unwrap_with_password(&keys.key_file, PASSWORD).expect("la contraseña abre");

        assert_eq!(recovered.as_bytes(), keys.dek.as_bytes());
    }

    #[test]
    fn contrasena_incorrecta_falla_sin_panico() {
        // TESTING 1.3.
        let keys = create();
        let error =
            unwrap_with_password(&keys.key_file, "otra contraseña").expect_err("no debe abrir");

        assert!(matches!(
            error,
            EnvelopeError::Aead(AeadError::AuthenticationFailed)
        ));
    }

    #[test]
    fn nfc_en_la_contrasena_del_archivo() {
        // TESTING 1.10: la compuesta y la descompuesta abren la misma bóveda.
        let keys = create_vault_keys("José", fast_config()).expect("crea");
        let recovered = unwrap_with_password(&keys.key_file, "Jose\u{0301}").expect("la NFC abre");

        assert_eq!(recovered.as_bytes(), keys.dek.as_bytes());
    }

    #[test]
    fn bip39_recupera_la_misma_dek() {
        // TESTING 1.2.
        let keys = create();
        let recovered =
            unwrap_with_mnemonic(&keys.recovery_file, keys.phrase.as_str()).expect("la frase abre");

        assert_eq!(recovered.as_bytes(), keys.dek.as_bytes());
    }

    #[test]
    fn la_frase_es_case_insensitive() {
        let keys = create();
        let mayusculas = keys.phrase.to_uppercase();
        let recovered =
            unwrap_with_mnemonic(&keys.recovery_file, &mayusculas).expect("la frase abre");

        assert_eq!(recovered.as_bytes(), keys.dek.as_bytes());
    }

    #[test]
    fn bip39_permite_reescribir_key_enc() {
        // TESTING 1.2: recuperar la DEK y poner una contraseña nueva.
        let keys = create();
        let dek = unwrap_with_mnemonic(&keys.recovery_file, keys.phrase.as_str())
            .expect("recupera la DEK");

        let nuevo =
            rewrap_password(&dek, "nueva contraseña", fast_config()).expect("reescribe key.enc");

        assert_eq!(nuevo.len(), 112);
        assert!(
            unwrap_with_password(&nuevo, PASSWORD).is_err(),
            "la contraseña vieja no debe abrir el archivo nuevo"
        );

        let abierto =
            unwrap_with_password(&nuevo, "nueva contraseña").expect("la nueva contraseña abre");
        assert_eq!(abierto.as_bytes(), dek.as_bytes());
    }

    #[test]
    fn una_frase_valida_pero_incorrecta_no_abre() {
        let keys = create();
        let error = unwrap_with_mnemonic(&keys.recovery_file, OTRA_FRASE)
            .expect_err("otra frase no debe abrir");

        assert!(matches!(
            error,
            EnvelopeError::Aead(AeadError::AuthenticationFailed)
        ));
    }

    #[test]
    fn una_frase_invalida_se_rechaza_antes_de_derivar() {
        let keys = create();
        let error = unwrap_with_mnemonic(&keys.recovery_file, "no es una frase bip39")
            .expect_err("frase inválida");

        assert!(matches!(error, EnvelopeError::Bip39(_)));
    }

    #[test]
    fn un_archivo_del_tipo_equivocado_no_se_usa_como_clave() {
        let keys = create();
        let error =
            unwrap_with_password(&keys.recovery_file, PASSWORD).expect_err("no es un key.enc");

        assert!(matches!(
            error,
            EnvelopeError::WrongKind {
                expected: FileKind::Key,
                found: FileKind::Recovery
            }
        ));
    }

    #[test]
    fn un_bit_corrupto_falla() {
        // TESTING 1.4.
        let keys = create();
        let mut corrupto = keys.key_file.clone();
        let ultimo = corrupto.len() - 1;
        corrupto[ultimo] ^= 0x01;

        let error = unwrap_with_password(&corrupto, PASSWORD).expect_err("no debe abrir");
        assert!(matches!(
            error,
            EnvelopeError::Aead(AeadError::AuthenticationFailed)
        ));
    }

    #[test]
    fn archivo_truncado_falla_antes_de_derivar() {
        let keys = create();
        let error = unwrap_with_password(&keys.key_file[..HEADER_LEN - 1], PASSWORD)
            .expect_err("cabecera incompleta");

        assert!(matches!(
            error,
            EnvelopeError::Format(FormatError::TooShort { .. })
        ));
    }

    #[test]
    fn nonce_nuevo_en_cada_escritura() {
        // TESTING 1.9: mismo salt, misma contraseña, misma DEK; el archivo cambia.
        let dek = EncryptionKey::from_bytes([0x42; KEY_LEN]);
        let kdf = KdfParams::argon2id(8 * 1024, 1, 1, [7u8; SALT_LEN]).expect("kdf válido");

        let primero = wrap_with_password(&dek, PASSWORD, kdf).expect("primer archivo");
        let segundo = wrap_with_password(&dek, PASSWORD, kdf).expect("segundo archivo");

        assert_ne!(primero, segundo);
        assert_eq!(primero.len(), 112);
        assert_eq!(
            unwrap_with_password(&primero, PASSWORD)
                .expect("abre")
                .as_bytes(),
            dek.as_bytes()
        );
    }
}
