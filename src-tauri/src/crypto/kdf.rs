//! Derivación de la KEK: de contraseña (o semilla BIP-39) a una clave de 32 bytes.
//!
//! Contrato: `docs/DATA-FORMAT.md` §3.1 y `docs/SKILL.md` §2.2/§2.4.
//!
//! Argon2id es lento **a propósito**: consume tiempo y memoria para que probar millones de
//! contraseñas sea caro. Un SHA-256 sería rapidísimo y, por lo tanto, inútil para una
//! contraseña humana. Los parámetros (`m`, `t`, `p`) y el salt salen de la cabecera del
//! archivo, nunca de constantes del código: así un archivo viejo sigue abriendo con los
//! parámetros con los que se escribió.
//!
//! Dos detalles que no son opcionales:
//!
//! - **NFC antes de derivar.** `"José"` puede escribirse como `U+00E9` o como `e + U+0301`.
//!   Sin normalizar, la misma contraseña tecleada en otro dispositivo produce otra clave y el
//!   error es indistinguible de "contraseña incorrecta" (TESTING 1.10).
//! - **Zeroizar.** La contraseña normalizada, el material intermedio y la memoria interna de
//!   Argon2 contienen información sensible. Todo se borra al salir de scope.

use std::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use super::aead::{EncryptionKey, KEY_LEN};
use super::format::KdfParams;

/// Deriva la KEK desde una contraseña humana.
///
/// El `&str` de entrada pertenece al llamador; esta función no lo copia sin normalizar. La
/// copia NFC sí se zeroiza.
pub fn derive_kek_from_password(password: &str, kdf: KdfParams) -> Result<EncryptionKey, KdfError> {
    let normalized: Zeroizing<String> = Zeroizing::new(password.nfc().collect());
    derive(normalized.as_bytes(), kdf)
}

/// Deriva la KEK desde material binario, en particular la semilla BIP-39 de 64 bytes.
///
/// No se normaliza: una semilla es binaria, no texto. El llamador es responsable de zeroizar
/// el buffer de entrada (en la práctica, un `Zeroizing<[u8; 64]>`).
pub fn derive_kek_from_seed(seed: &[u8], kdf: KdfParams) -> Result<EncryptionKey, KdfError> {
    derive(seed, kdf)
}

fn derive(material: &[u8], kdf: KdfParams) -> Result<EncryptionKey, KdfError> {
    let (m_cost, t_cost, p_cost, salt) = match kdf {
        KdfParams::None => return Err(KdfError::NoKdf),
        KdfParams::Argon2id {
            m_cost,
            t_cost,
            p_cost,
            salt,
        } => (m_cost, t_cost, p_cost, salt),
    };

    // `Params::new` revalida aunque el header ya lo haya hecho. Si alguien construye un
    // `KdfParams` inválido a mano, esto lo frena antes de reservar memoria.
    let params =
        Params::new(m_cost, t_cost, p_cost, Some(KEY_LEN)).map_err(KdfError::InvalidParams)?;

    // Argon2id v19 (0x13) es la única versión que define `kdf_id = 1` (DATA-FORMAT §2).
    let block_count = params.block_count();
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

    // Se escribe directo en la clave para no dejar una copia intermedia en el stack.
    let mut key = EncryptionKey::zeroed();
    // La feature `zeroize` del crate no borra el `Vec<Block>` que asigna
    // `hash_password_into`. Se pasa la memoria explícitamente, envuelta en `Zeroizing`, para
    // que el estado intermedio (decenas de MiB) se borre al salir de scope.
    let mut memory = Zeroizing::new(vec![Block::default(); block_count]);
    argon2
        .hash_password_into_with_memory(material, &salt, key.as_mut_bytes(), memory.as_mut_slice())
        .map_err(KdfError::DerivationFailed)?;

    Ok(key)
}

#[derive(Debug)]
pub enum KdfError {
    /// Se pidió derivar con un archivo que no declara KDF (`kdf_id = 0`).
    NoKdf,
    InvalidParams(argon2::Error),
    DerivationFailed(argon2::Error),
}

impl fmt::Display for KdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKdf => write!(f, "el archivo no declara un KDF"),
            Self::InvalidParams(err) => write!(f, "parámetros Argon2id inválidos: {err}"),
            Self::DerivationFailed(err) => write!(f, "falló la derivación Argon2id: {err}"),
        }
    }
}

impl std::error::Error for KdfError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::aead::{open, seal};

    /// 8 MiB / 1 iteración: el mínimo del contrato, para que los tests no tarden.
    fn fast_kdf() -> KdfParams {
        KdfParams::argon2id(8 * 1024, 1, 1, [7u8; 16]).expect("parámetros válidos")
    }

    fn kek(password: &str) -> EncryptionKey {
        derive_kek_from_password(password, fast_kdf()).expect("deriva")
    }

    #[test]
    fn deriva_32_bytes_de_forma_deterministica() {
        let primera = kek("contraseña correcta");
        let segunda = kek("contraseña correcta");

        assert_eq!(primera.as_bytes().len(), KEY_LEN);
        assert_eq!(primera.as_bytes(), segunda.as_bytes());
    }

    #[test]
    fn nfc_compuesta_y_descompuesta_abren_lo_mismo() {
        // TESTING 1.10: visualmente iguales, bytes distintos.
        let compuesta = "José";
        let descompuesta = "Jose\u{0301}";
        assert_ne!(compuesta.as_bytes(), descompuesta.as_bytes());

        assert_eq!(kek(compuesta).as_bytes(), kek(descompuesta).as_bytes());

        let enie_compuesta = "ñ";
        let enie_descompuesta = "n\u{0303}";
        assert_eq!(
            kek(enie_compuesta).as_bytes(),
            kek(enie_descompuesta).as_bytes()
        );
    }

    #[test]
    fn contrasena_incorrecta_produce_otra_clave_y_no_abre() {
        // TESTING 1.3, ahora con la KEK real.
        let correcta = kek("correcta");
        let incorrecta = kek("incorrecta");
        assert_ne!(correcta.as_bytes(), incorrecta.as_bytes());

        let sealed = seal(&correcta, b"aad", "contenido de la bóveda".as_bytes()).expect("cifra");
        assert!(
            open(&incorrecta, b"aad", sealed.nonce, &sealed.ciphertext).is_err(),
            "la clave derivada de otra contraseña no debe autenticar"
        );
    }

    #[test]
    fn el_salt_cambia_la_clave() {
        let con_sal_a = KdfParams::argon2id(8 * 1024, 1, 1, [0xAA; 16]).expect("válido");
        let con_sal_b = KdfParams::argon2id(8 * 1024, 1, 1, [0xBB; 16]).expect("válido");

        let a = derive_kek_from_password("misma", con_sal_a).expect("deriva");
        let b = derive_kek_from_password("misma", con_sal_b).expect("deriva");

        assert_ne!(a.as_bytes(), b.as_bytes());
    }

    #[test]
    fn los_parametros_del_header_se_usan_de_verdad() {
        // Si el código ignorara m/t/p y usara los defaults, estas claves coincidirían.
        let base = KdfParams::argon2id(8 * 1024, 1, 1, [7u8; 16]).expect("válido");
        let mas_memoria = KdfParams::argon2id(16 * 1024, 1, 1, [7u8; 16]).expect("válido");
        let mas_iteraciones = KdfParams::argon2id(8 * 1024, 2, 1, [7u8; 16]).expect("válido");
        let mas_paralelismo = KdfParams::argon2id(8 * 1024, 1, 2, [7u8; 16]).expect("válido");

        let k0 = derive_kek_from_password("misma", base).expect("deriva");
        let k1 = derive_kek_from_password("misma", mas_memoria).expect("deriva");
        let k2 = derive_kek_from_password("misma", mas_iteraciones).expect("deriva");
        let k3 = derive_kek_from_password("misma", mas_paralelismo).expect("deriva");

        assert_ne!(k0.as_bytes(), k1.as_bytes());
        assert_ne!(k0.as_bytes(), k2.as_bytes());
        assert_ne!(k0.as_bytes(), k3.as_bytes());
    }

    #[test]
    fn la_semilla_binaria_es_deterministica() {
        let semilla = [0x42u8; 64];
        let otra_semilla = [0x43u8; 64];

        let a = derive_kek_from_seed(&semilla, fast_kdf()).expect("deriva");
        let b = derive_kek_from_seed(&semilla, fast_kdf()).expect("deriva");
        let c = derive_kek_from_seed(&otra_semilla, fast_kdf()).expect("deriva");

        assert_eq!(a.as_bytes(), b.as_bytes());
        assert_ne!(a.as_bytes(), c.as_bytes());
    }

    #[test]
    fn sin_kdf_no_se_deriva() {
        assert!(matches!(
            derive_kek_from_password("x", KdfParams::None),
            Err(KdfError::NoKdf)
        ));
        assert!(matches!(
            derive_kek_from_seed(&[0u8; 64], KdfParams::None),
            Err(KdfError::NoKdf)
        ));
    }

    #[test]
    fn parametros_invalidos_fallan_antes_de_reservar_memoria() {
        // Construcción directa a propósito: simula un bug del llamador y verifica que el KDF
        // no confía ciegamente en el enum.
        let invalido = KdfParams::Argon2id {
            m_cost: 0,
            t_cost: 1,
            p_cost: 1,
            salt: [7u8; 16],
        };

        assert!(matches!(
            derive_kek_from_password("x", invalido),
            Err(KdfError::InvalidParams(_))
        ));
    }
}
