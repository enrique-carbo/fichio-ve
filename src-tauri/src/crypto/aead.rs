//! AEAD: AES-256-GCM con AAD obligatorio y nonce aleatorio por escritura.
//!
//! Contrato: `docs/SKILL.md` §2.3 y ADR 0001. AES-GCM hace dos cosas a la vez:
//!
//! 1. **Confidencialidad:** sin la clave no se recupera el claro.
//! 2. **Autenticidad:** si cambia un byte del ciphertext, del nonce o del AAD, el tag falla.
//!
//! El AAD (datos autenticados pero no cifrados) ata el contenido a su contexto: "este blob es
//! la foto con hash X", "esta bóveda es del esquema 1". Sin AAD, un atacante podría mover un
//! blob válido a otro lugar y seguiría autenticando.
//!
//! No se expone un `seal` con nonce elegido por el llamador a propósito: reutilizar un nonce en
//! GCM rompe por completo la confidencialidad. Acá el nonce siempre sale del sistema.

use std::fmt;

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::format::NONCE_LEN;

/// Longitud de la DEK y de toda clave simétrica: AES-256.
pub const KEY_LEN: usize = 32;

/// El tag de GCM mide 16 bytes y viaja al final del ciphertext (DATA-FORMAT §2).
pub use super::format::GCM_TAG_LEN as TAG_LEN;

/// Clave simétrica de 32 bytes que se borra sola al salir de scope.
///
/// No implementa `Clone`: cada copia de material de clave tiene que ser explícita y también
/// zeroizada (SKILL §2.6). `Debug` la redacta para que no termine en un log por accidente.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct EncryptionKey([u8; KEY_LEN]);

impl EncryptionKey {
    /// Envuelve bytes que el llamador ya posee. El buffer de origen sigue siendo
    /// responsabilidad del llamador: conviene moverlo desde un `Zeroizing`.
    pub const fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    /// Genera una clave nueva con aleatoriedad del sistema operativo.
    pub fn generate() -> Result<Self, AeadError> {
        let mut bytes = [0u8; KEY_LEN];
        fill_random(&mut bytes)?;
        Ok(Self(bytes))
    }

    /// Clave en cero para que el KDF escriba directo en ella, sin copias intermedias en el
    /// stack que después habría que zeroizar por separado.
    pub(crate) const fn zeroed() -> Self {
        Self([0u8; KEY_LEN])
    }

    /// Acceso mutable reservado al módulo criptográfico (`kdf`). No se expone hacia afuera.
    pub(crate) fn as_mut_bytes(&mut self) -> &mut [u8; KEY_LEN] {
        &mut self.0
    }

    /// Construye una clave desde un buffer que debe medir exactamente `KEY_LEN`.
    ///
    /// Copia directo al arreglo interno, sin una copia intermedia que quede sin zeroizar.
    pub(crate) fn from_exact_slice(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != KEY_LEN {
            return None;
        }
        let mut key = Self::zeroed();
        key.0.copy_from_slice(bytes);
        Some(key)
    }

    /// Vista de los bytes. Solo para pasar la clave al cifrador; no se guarda.
    pub const fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for EncryptionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EncryptionKey([redactada])")
    }
}

/// Resultado de cifrar: nonce usado y `ciphertext || tag`.
///
/// El nonce no es secreto, pero sí único: se guarda en la cabecera del archivo y se pasa a
/// `open` sin tocarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub nonce: [u8; NONCE_LEN],
    /// Ciphertext más el tag de 16 bytes al final.
    pub ciphertext: Vec<u8>,
}

/// Cifra `plaintext` con un nonce aleatorio nuevo y el AAD dado.
///
/// El AAD no se guarda en el resultado: el llamador tiene que poder reconstruirlo igual al
/// descifrar. Por eso se deriva de datos que ya están en la cabecera o en el nombre del archivo.
pub fn seal(key: &EncryptionKey, aad: &[u8], plaintext: &[u8]) -> Result<Sealed, AeadError> {
    let cipher = build_cipher(key)?;

    let mut nonce = [0u8; NONCE_LEN];
    fill_random(&mut nonce)?;

    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| AeadError::AuthenticationFailed)?;

    Ok(Sealed { nonce, ciphertext })
}

/// Descifra y autentica. Devuelve el claro en un `Zeroizing` para que se borre al salir de
/// scope, aunque el llamador olvide hacerlo.
///
/// Cualquier fallo (clave distinta, AAD distinto, nonce tocado, un bit corrupto) produce el
/// mismo error: GCM no puede —ni debe— distinguirlos.
pub fn open(
    key: &EncryptionKey,
    aad: &[u8],
    nonce: [u8; NONCE_LEN],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, AeadError> {
    let cipher = build_cipher(key)?;

    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| AeadError::AuthenticationFailed)?;

    Ok(Zeroizing::new(plaintext))
}

fn build_cipher(key: &EncryptionKey) -> Result<Aes256Gcm, AeadError> {
    // `KEY_LEN` es 32 por tipo, así que esto no puede fallar; se mapea igual para no usar
    // `unwrap` en una ruta crítica (AGENTS.md, regla 2).
    Aes256Gcm::new_from_slice(key.as_bytes()).map_err(|_| AeadError::InvalidKeyLength)
}

fn fill_random(buffer: &mut [u8]) -> Result<(), AeadError> {
    getrandom::fill(buffer).map_err(|_| AeadError::RandomUnavailable)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AeadError {
    /// No se puede saber si fue la clave, el AAD, el nonce o la corrupción.
    AuthenticationFailed,
    /// El sistema no pudo entregar aleatoriedad; no se cifra con un nonce predecible.
    RandomUnavailable,
    /// Imposible con `KEY_LEN = 32`; existe para no usar `unwrap`.
    InvalidKeyLength,
}

impl fmt::Display for AeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AuthenticationFailed => {
                write!(f, "no se pudo autenticar el contenido")
            }
            Self::RandomUnavailable => {
                write!(f, "no se pudo obtener aleatoriedad del sistema")
            }
            Self::InvalidKeyLength => write!(f, "longitud de clave inválida"),
        }
    }
}

impl std::error::Error for AeadError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::format::{FileKind, Header, KdfParams};

    const AAD: &[u8] = b"fichio-ve|1|1|";

    fn key(byte: u8) -> EncryptionKey {
        EncryptionKey::from_bytes([byte; KEY_LEN])
    }

    fn plain_header(kind: FileKind) -> Header {
        Header::new(kind, KdfParams::None, [0u8; NONCE_LEN])
    }

    #[test]
    fn ida_y_vuelta() {
        let key = key(0x11);
        let plaintext = b"contenido clinico de prueba";

        let sealed = seal(&key, AAD, plaintext).expect("cifra");
        assert_eq!(sealed.nonce.len(), NONCE_LEN);
        assert_eq!(sealed.ciphertext.len(), plaintext.len() + TAG_LEN);

        let opened = open(&key, AAD, sealed.nonce, &sealed.ciphertext).expect("descifra");
        assert_eq!(&*opened, plaintext);
    }

    #[test]
    fn plaintext_vacio_es_valido() {
        let key = key(0x22);
        let sealed = seal(&key, AAD, b"").expect("cifra vacío");

        assert_eq!(sealed.ciphertext.len(), TAG_LEN);
        let opened = open(&key, AAD, sealed.nonce, &sealed.ciphertext).expect("descifra");
        assert!(opened.is_empty());
    }

    #[test]
    fn nonce_nuevo_por_escritura() {
        // TESTING 1.9: dos cifrados del mismo contenido producen archivos distintos.
        let key = key(0x33);
        let primero = seal(&key, AAD, b"misma foto").expect("primer cifrado");
        let segundo = seal(&key, AAD, b"misma foto").expect("segundo cifrado");

        assert_ne!(primero.nonce, segundo.nonce);
        assert_ne!(primero.ciphertext, segundo.ciphertext);
    }

    #[test]
    fn clave_incorrecta_falla() {
        // TESTING 1.3, en el nivel del primitivo.
        let sealed = seal(&key(0x44), AAD, b"secreto").expect("cifra");

        assert_eq!(
            open(&key(0x45), AAD, sealed.nonce, &sealed.ciphertext),
            Err(AeadError::AuthenticationFailed)
        );
    }

    #[test]
    fn un_bit_corrupto_falla() {
        // TESTING 1.4: falla sin pánico y no devuelve claro.
        let key = key(0x55);
        let sealed = seal(&key, AAD, b"foto").expect("cifra");

        let mut corrupto = sealed.ciphertext.clone();
        corrupto[0] ^= 0x01;

        assert_eq!(
            open(&key, AAD, sealed.nonce, &corrupto),
            Err(AeadError::AuthenticationFailed)
        );
    }

    #[test]
    fn tag_truncado_falla() {
        let key = key(0x66);
        let sealed = seal(&key, AAD, b"foto").expect("cifra");
        let sin_tag = &sealed.ciphertext[..sealed.ciphertext.len() - 1];

        assert_eq!(
            open(&key, AAD, sealed.nonce, sin_tag),
            Err(AeadError::AuthenticationFailed)
        );
    }

    #[test]
    fn aad_cruzado_entre_medios_falla() {
        // TESTING 1.5: un blob renombrado no autentica aunque la clave sea la correcta.
        let key = key(0x77);
        let hash_a = "a".repeat(64);
        let hash_b = "b".repeat(64);
        let media = plain_header(FileKind::Media);

        let sealed = seal(&key, &media.aad_media(&hash_a), b"foto de A").expect("cifra");

        assert_eq!(
            open(
                &key,
                &media.aad_media(&hash_b),
                sealed.nonce,
                &sealed.ciphertext
            ),
            Err(AeadError::AuthenticationFailed),
            "el AAD del nombre B no debe autenticar el contenido de A"
        );
    }

    #[test]
    fn aad_de_tipo_impide_intercambiar_archivos() {
        // TESTING 1.6: el `kind` forma parte del AAD; un vault no abre como estado local.
        let key = key(0x88);
        let vault = plain_header(FileKind::Vault);
        let estado_local = plain_header(FileKind::LocalState);

        let sealed = seal(&key, &vault.aad_plain(), br#"{"schemaVersion":1}"#).expect("cifra");

        assert_eq!(
            open(
                &key,
                &estado_local.aad_plain(),
                sealed.nonce,
                &sealed.ciphertext
            ),
            Err(AeadError::AuthenticationFailed)
        );
    }

    #[test]
    fn error_unico_para_clave_y_corrupcion() {
        // La UI no puede afirmar cuál de las dos fue (DATA-FORMAT §8).
        let clave = key(0x99);
        let sealed = seal(&clave, AAD, b"foto").expect("cifra");
        let mut corrupto = sealed.ciphertext.clone();
        corrupto[1] ^= 0x80;

        let por_clave = open(&key(0x9A), AAD, sealed.nonce, &sealed.ciphertext);
        let por_corrupcion = open(&clave, AAD, sealed.nonce, &corrupto);

        assert_eq!(por_clave, por_corrupcion);
    }

    #[test]
    fn debug_redacta_la_clave() {
        let key = EncryptionKey::from_bytes([0xAB; KEY_LEN]);
        let printed = format!("{key:?}");

        assert!(!printed.contains("AB"));
        assert!(printed.contains("redactada"));
    }
}
