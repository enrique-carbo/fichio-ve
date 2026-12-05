//! Cabecera común de 64 bytes (DATA-FORMAT §2) y validación previa al descifrado (§8).
//!
//! Tamaño fijo a propósito: permite validar el archivo y leer los parámetros KDF **antes** de
//! derivar la clave. Un archivo de otra bóveda o de una versión futura se rechaza sin gastar
//! memoria ni tiempo en Argon2.

use std::fmt;

/// Firma de todo archivo cifrado: `"FICH"`.
pub const MAGIC: [u8; 4] = *b"FICH";
/// Longitud fija de la cabecera.
pub const HEADER_LEN: usize = 64;
/// Única versión de formato escrita por esta compilación.
pub const FORMAT_VERSION: u8 = 1;
/// El tag de AES-256-GCM viaja al final del ciphertext.
pub const GCM_TAG_LEN: usize = 16;

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;

/// Límites de los parámetros Argon2id que acepta la versión 1 (DATA-FORMAT §8.4).
pub const KDF_M_COST_MIN: u32 = 8 * 1024;
pub const KDF_M_COST_MAX: u32 = 1_048_576;
pub const KDF_T_COST_MIN: u32 = 1;
pub const KDF_T_COST_MAX: u32 = 10;
pub const KDF_P_COST_MIN: u32 = 1;
pub const KDF_P_COST_MAX: u32 = 4;

/// Parámetros Argon2id por defecto para archivos nuevos (DATA-FORMAT §3.1).
pub const KDF_DEFAULT_M_COST: u32 = 65_536;
pub const KDF_DEFAULT_T_COST: u32 = 3;
pub const KDF_DEFAULT_P_COST: u32 = 1;

/// `true` si `value` es un SHA-256 en hex minúsculas (64 caracteres), como el nombre de un
/// medio (`media/<hash>.enc`).
pub fn is_media_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Tipo de archivo cifrado (`kind`, DATA-FORMAT §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FileKind {
    /// `key.enc`: la DEK envuelta con la contraseña.
    Key = 1,
    /// `recovery.enc`: la DEK envuelta con la frase BIP-39.
    Recovery = 2,
    /// `vault.enc`: el JSON `VaultData`.
    Vault = 3,
    /// `media/<sha256>.enc`: WebP clínico.
    Media = 4,
    /// `media/t_<sha256>.enc`: miniatura WebP.
    Thumbnail = 5,
    /// `media/!estado.local`: JSON `LocalState` (liberados y exportados).
    LocalState = 6,
}

impl FileKind {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

impl TryFrom<u8> for FileKind {
    type Error = FormatError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Key),
            2 => Ok(Self::Recovery),
            3 => Ok(Self::Vault),
            4 => Ok(Self::Media),
            5 => Ok(Self::Thumbnail),
            6 => Ok(Self::LocalState),
            otro => Err(FormatError::UnknownKind(otro)),
        }
    }
}

/// Parámetros del KDF leídos de la cabecera. Se modela como enum para que "sin KDF" y "salt
/// distinto de cero" no puedan coexistir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KdfParams {
    /// `kdf_id = 0`: el archivo se cifra con la DEK directa (bóveda y medios).
    None,
    /// `kdf_id = 1`: Argon2id con parámetros explícitos.
    Argon2id {
        m_cost: u32,
        t_cost: u32,
        p_cost: u32,
        salt: [u8; SALT_LEN],
    },
}

impl KdfParams {
    /// Construye parámetros Argon2id válidos según DATA-FORMAT §8.4.
    pub fn argon2id(
        m_cost: u32,
        t_cost: u32,
        p_cost: u32,
        salt: [u8; SALT_LEN],
    ) -> Result<Self, FormatError> {
        check_range("kdf_m_cost", m_cost, KDF_M_COST_MIN, KDF_M_COST_MAX)?;
        check_range("kdf_t_cost", t_cost, KDF_T_COST_MIN, KDF_T_COST_MAX)?;
        check_range("kdf_p_cost", p_cost, KDF_P_COST_MIN, KDF_P_COST_MAX)?;
        if salt.iter().all(|byte| *byte == 0) {
            return Err(FormatError::ZeroSalt);
        }
        Ok(Self::Argon2id {
            m_cost,
            t_cost,
            p_cost,
            salt,
        })
    }

    /// `kdf_id` tal como viaja en la cabecera.
    pub const fn id(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Argon2id { .. } => 1,
        }
    }
}

fn check_range(param: &'static str, value: u32, min: u32, max: u32) -> Result<(), FormatError> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(FormatError::KdfOutOfRange {
            param,
            value,
            min,
            max,
        })
    }
}

/// Cabecera común. Sus campos son privados: solo se crea con `new` o con `parse`, ambos
/// validados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    format_version: u8,
    kind: FileKind,
    flags: u8,
    kdf: KdfParams,
    nonce: [u8; NONCE_LEN],
}

impl Header {
    /// Cabecera nueva para escribir. `flags` queda en 0: la versión 1 no define ninguno.
    pub const fn new(kind: FileKind, kdf: KdfParams, nonce: [u8; NONCE_LEN]) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            kind,
            flags: 0,
            kdf,
            nonce,
        }
    }

    /// Lee y valida una cabecera. Requiere al menos `HEADER_LEN` bytes; el resto no se mira
    /// aquí (el tag se valida en `EncryptedFile::parse`).
    pub fn parse(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < HEADER_LEN {
            return Err(FormatError::TooShort { len: bytes.len() });
        }

        let magic: [u8; 4] = read_array(bytes, 0)?;
        if magic != MAGIC {
            return Err(FormatError::BadMagic(magic));
        }

        let format_version = bytes[4];
        if format_version > FORMAT_VERSION {
            return Err(FormatError::UnsupportedVersion(format_version));
        }
        if format_version == 0 {
            return Err(FormatError::InvalidVersion(0));
        }

        let kind = FileKind::try_from(bytes[5])?;
        let flags = bytes[6];
        let kdf_id = bytes[8];

        let kdf = match kdf_id {
            0 => {
                let salt: [u8; SALT_LEN] = read_array(bytes, 24)?;
                if salt.iter().any(|byte| *byte != 0) {
                    return Err(FormatError::NonZeroSaltWithoutKdf);
                }
                KdfParams::None
            }
            1 => {
                let m_cost = read_u32(bytes, 12)?;
                let t_cost = read_u32(bytes, 16)?;
                let p_cost = read_u32(bytes, 20)?;
                let salt: [u8; SALT_LEN] = read_array(bytes, 24)?;
                KdfParams::argon2id(m_cost, t_cost, p_cost, salt)?
            }
            otro => return Err(FormatError::UnknownKdf(otro)),
        };

        let nonce: [u8; NONCE_LEN] = read_array(bytes, 40)?;

        Ok(Self {
            format_version,
            kind,
            flags,
            kdf,
            nonce,
        })
    }

    /// Serializa la cabecera. Los bytes reservados se escriben en cero.
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0..4].copy_from_slice(&MAGIC);
        out[4] = self.format_version;
        out[5] = self.kind.as_u8();
        out[6] = self.flags;
        out[8] = self.kdf.id();

        match self.kdf {
            KdfParams::None => {}
            KdfParams::Argon2id {
                m_cost,
                t_cost,
                p_cost,
                salt,
            } => {
                out[12..16].copy_from_slice(&m_cost.to_le_bytes());
                out[16..20].copy_from_slice(&t_cost.to_le_bytes());
                out[20..24].copy_from_slice(&p_cost.to_le_bytes());
                out[24..40].copy_from_slice(&salt);
            }
        }

        out[40..52].copy_from_slice(&self.nonce);
        out
    }

    pub const fn format_version(&self) -> u8 {
        self.format_version
    }

    pub const fn kind(&self) -> FileKind {
        self.kind
    }

    pub const fn flags(&self) -> u8 {
        self.flags
    }

    pub const fn kdf(&self) -> KdfParams {
        self.kdf
    }

    pub const fn nonce(&self) -> [u8; NONCE_LEN] {
        self.nonce
    }

    /// AAD para archivos sin contexto: `key.enc`, `recovery.enc`, `vault.enc` y `!estado.local`.
    ///
    /// `schemaVersion` **no** va acá: vive dentro del JSON cifrado y se valida después de
    /// descifrar (§8.1). Este método hace imposible repetir el error de incluirlo.
    pub fn aad_plain(&self) -> Vec<u8> {
        debug_assert!(
            !matches!(self.kind, FileKind::Media | FileKind::Thumbnail),
            "los medios necesitan AAD con hash"
        );
        self.aad_with_context("")
    }

    /// AAD para medios: ata el blob al SHA-256 de su contenido en claro.
    pub fn aad_media(&self, hash: &str) -> Vec<u8> {
        debug_assert!(
            matches!(self.kind, FileKind::Media | FileKind::Thumbnail),
            "solo los medios usan AAD con hash"
        );
        self.aad_with_context(hash)
    }

    fn aad_with_context(&self, context: &str) -> Vec<u8> {
        format!(
            "fichio-ve|{}|{}|{}",
            self.kind.as_u8(),
            self.format_version,
            context
        )
        .into_bytes()
    }
}

/// Archivo cifrado completo: cabecera validada + `ciphertext || tag`.
///
/// `EncryptedFile::parse` es el punto de entrada de todo descifrado: aplica todas las
/// validaciones de DATA-FORMAT §8 antes de que exista una clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedFile<'a> {
    header: Header,
    payload: &'a [u8],
}

impl<'a> EncryptedFile<'a> {
    /// Valida cabecera y longitud mínima del payload (ciphertext + tag GCM).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, FormatError> {
        let header = Header::parse(bytes)?;
        let payload = &bytes[HEADER_LEN..];
        if payload.len() < GCM_TAG_LEN {
            return Err(FormatError::PayloadTooShort { len: payload.len() });
        }
        Ok(Self { header, payload })
    }

    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// `ciphertext || tag`, tal cual viaja en el archivo.
    pub const fn payload(&self) -> &'a [u8] {
        self.payload
    }
}

/// Errores de formato. No dicen si la contraseña es incorrecta: eso solo lo decide GCM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    TooShort {
        len: usize,
    },
    BadMagic([u8; 4]),
    /// Versión futura: la única que exige "actualizá la app" (`E_FORMAT_VERSION`).
    UnsupportedVersion(u8),
    InvalidVersion(u8),
    UnknownKind(u8),
    UnknownKdf(u8),
    KdfOutOfRange {
        param: &'static str,
        value: u32,
        min: u32,
        max: u32,
    },
    ZeroSalt,
    NonZeroSaltWithoutKdf,
    PayloadTooShort {
        len: usize,
    },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { len } => write!(
                f,
                "archivo demasiado corto: {len} bytes (mínimo {HEADER_LEN})"
            ),
            Self::BadMagic(magic) => {
                write!(f, "cabecera inválida: se esperaba FICH, llegó {magic:?}")
            }
            Self::UnsupportedVersion(version) => write!(
                f,
                "versión de formato {version} no soportada; actualizá la app"
            ),
            Self::InvalidVersion(version) => {
                write!(f, "versión de formato {version} inválida")
            }
            Self::UnknownKind(kind) => write!(f, "tipo de archivo desconocido: {kind}"),
            Self::UnknownKdf(kdf) => write!(f, "KDF desconocido: {kdf}"),
            Self::KdfOutOfRange {
                param,
                value,
                min,
                max,
            } => write!(
                f,
                "parámetro KDF fuera de rango: {param} = {value} (válido {min}..={max})"
            ),
            Self::ZeroSalt => write!(f, "salt nulo con Argon2id"),
            Self::NonZeroSaltWithoutKdf => {
                write!(f, "salt distinto de cero sin KDF (kdf_id = 0)")
            }
            Self::PayloadTooShort { len } => write!(
                f,
                "carga demasiado corta: {len} bytes (mínimo {GCM_TAG_LEN} del tag GCM)"
            ),
        }
    }
}

impl std::error::Error for FormatError {}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, FormatError> {
    Ok(u32::from_le_bytes(read_array(bytes, offset)?))
}

fn read_array<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], FormatError> {
    let slice = bytes
        .get(offset..offset + N)
        .ok_or(FormatError::TooShort { len: bytes.len() })?;
    slice
        .try_into()
        .map_err(|_| FormatError::TooShort { len: bytes.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALT: [u8; SALT_LEN] = [7; SALT_LEN];
    const NONCE: [u8; NONCE_LEN] = [9; NONCE_LEN];

    fn argon2_header(kind: FileKind) -> Header {
        let kdf = KdfParams::argon2id(65_536, 3, 1, SALT).expect("parámetros válidos");
        Header::new(kind, kdf, NONCE)
    }

    fn plain_header(kind: FileKind) -> Header {
        Header::new(kind, KdfParams::None, NONCE)
    }

    #[test]
    fn cabecera_ida_y_vuelta() {
        let header = argon2_header(FileKind::Key);
        let bytes = header.encode();

        assert_eq!(bytes.len(), HEADER_LEN);
        assert_eq!(Header::parse(&bytes).expect("cabecera válida"), header);
    }

    #[test]
    fn layout_de_bytes_coincide_con_el_contrato() {
        let header = argon2_header(FileKind::Key);
        let bytes = header.encode();

        assert_eq!(&bytes[0..4], b"FICH");
        assert_eq!(bytes[4], 1, "format_version");
        assert_eq!(bytes[5], 1, "kind = key");
        assert_eq!(&bytes[6..8], &[0, 0], "flags y reserved");
        assert_eq!(bytes[8], 1, "kdf_id = Argon2id");
        assert_eq!(&bytes[9..12], &[0, 0, 0], "reserved");
        assert_eq!(
            u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
            65_536
        );
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(bytes[20..24].try_into().unwrap()), 1);
        assert_eq!(&bytes[24..40], &SALT);
        assert_eq!(&bytes[40..52], &NONCE);
        assert_eq!(&bytes[52..64], &[0u8; 12], "reserved");
    }

    #[test]
    fn key_y_recovery_miden_112_bytes() {
        // TESTING 2.1: cabecera + DEK de 32 B + tag de 16 B.
        assert_eq!(HEADER_LEN + 32 + GCM_TAG_LEN, 112);
    }

    #[test]
    fn rechaza_archivo_corto() {
        assert!(matches!(
            Header::parse(&[0u8; HEADER_LEN - 1]),
            Err(FormatError::TooShort { .. })
        ));
    }

    #[test]
    fn rechaza_magic_incorrecto() {
        let mut bytes = argon2_header(FileKind::Vault).encode();
        bytes[0..4].copy_from_slice(b"NOPE");

        assert!(matches!(
            Header::parse(&bytes),
            Err(FormatError::BadMagic(magic)) if magic == *b"NOPE"
        ));
    }

    #[test]
    fn version_futura_devuelve_e_format_version() {
        // TESTING 1.7: es el caso E_FORMAT_VERSION ("actualizá la app").
        let mut bytes = argon2_header(FileKind::Vault).encode();
        bytes[4] = 2;

        assert!(matches!(
            Header::parse(&bytes),
            Err(FormatError::UnsupportedVersion(2))
        ));
    }

    #[test]
    fn version_cero_es_cabecera_invalida() {
        // No es "actualizá la app": la versión 0 nunca existió.
        let mut bytes = argon2_header(FileKind::Vault).encode();
        bytes[4] = 0;

        assert!(matches!(
            Header::parse(&bytes),
            Err(FormatError::InvalidVersion(0))
        ));
    }

    #[test]
    fn rechaza_tipos_desconocidos() {
        for kind in [0u8, 7, 255] {
            let mut bytes = argon2_header(FileKind::Vault).encode();
            bytes[5] = kind;

            assert!(matches!(
                Header::parse(&bytes),
                Err(FormatError::UnknownKind(k)) if k == kind
            ));
        }
    }

    #[test]
    fn rechaza_kdf_desconocido() {
        let mut bytes = argon2_header(FileKind::Key).encode();
        bytes[8] = 2;

        assert!(matches!(
            Header::parse(&bytes),
            Err(FormatError::UnknownKdf(2))
        ));
    }

    #[test]
    fn rechaza_parametros_kdf_fuera_de_rango() {
        let casos = [
            (12, KDF_M_COST_MIN - 1),
            (12, KDF_M_COST_MAX + 1),
            (16, KDF_T_COST_MIN - 1),
            (16, KDF_T_COST_MAX + 1),
            (20, KDF_P_COST_MIN - 1),
            (20, KDF_P_COST_MAX + 1),
        ];

        for (offset, value) in casos {
            let mut bytes = argon2_header(FileKind::Key).encode();
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());

            assert!(
                matches!(
                    Header::parse(&bytes),
                    Err(FormatError::KdfOutOfRange { .. })
                ),
                "offset {offset} con valor {value} debió rechazarse"
            );
        }
    }

    #[test]
    fn argon2_exige_salt_no_nulo() {
        assert!(matches!(
            KdfParams::argon2id(65_536, 3, 1, [0u8; SALT_LEN]),
            Err(FormatError::ZeroSalt)
        ));

        // También al leer, no solo al construir.
        let mut bytes = argon2_header(FileKind::Key).encode();
        bytes[24..40].fill(0);
        assert!(matches!(Header::parse(&bytes), Err(FormatError::ZeroSalt)));
    }

    #[test]
    fn sin_kdf_el_salt_debe_ser_cero() {
        let mut bytes = plain_header(FileKind::Media).encode();
        bytes[24] = 1;

        assert!(matches!(
            Header::parse(&bytes),
            Err(FormatError::NonZeroSaltWithoutKdf)
        ));
    }

    #[test]
    fn sin_kdf_acepta_la_cabecera_conservando_el_tipo() {
        let header = plain_header(FileKind::Thumbnail);
        let bytes = header.encode();

        assert_eq!(bytes[8], 0, "kdf_id = 0");
        assert_eq!(Header::parse(&bytes).expect("cabecera válida"), header);
        assert_eq!(Header::parse(&bytes).unwrap().kind(), FileKind::Thumbnail);
    }

    #[test]
    fn exige_el_tag_gcm_completo() {
        let header = argon2_header(FileKind::Vault).encode();
        let mut justo_sin_tag = header.to_vec();
        justo_sin_tag.extend_from_slice(&[0u8; GCM_TAG_LEN - 1]);

        assert!(matches!(
            EncryptedFile::parse(&justo_sin_tag),
            Err(FormatError::PayloadTooShort { len }) if len == GCM_TAG_LEN - 1
        ));

        let mut con_tag = header.to_vec();
        con_tag.extend_from_slice(&[0u8; GCM_TAG_LEN]);
        let file = EncryptedFile::parse(&con_tag).expect("payload mínimo válido");
        assert_eq!(file.payload(), &[0u8; GCM_TAG_LEN]);
    }

    #[test]
    fn aad_coincide_con_el_contrato() {
        // `schemaVersion` no va en el AAD: va dentro del JSON cifrado.
        let vault = plain_header(FileKind::Vault);
        assert_eq!(vault.aad_plain(), b"fichio-ve|3|1|");

        let media = plain_header(FileKind::Media);
        let hash = "a".repeat(64);
        assert_eq!(
            media.aad_media(&hash),
            format!("fichio-ve|4|1|{hash}").into_bytes()
        );

        let key = argon2_header(FileKind::Key);
        assert_eq!(key.aad_plain(), b"fichio-ve|1|1|");
    }
}
