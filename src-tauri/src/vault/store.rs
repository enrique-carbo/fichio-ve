//! Lectura y escritura de `vault.enc` y `!estado.local`.
//!
//! Contrato: `docs/DATA-FORMAT.md` §4, §5 y §9. El servicio no conoce la UI: recibe una DEK y
//! bytes o rutas, y devuelve el modelo ya validado.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::atomic_file::{self, AtomicError};
use crate::crypto::{
    AadContext, EncryptionKey, FileError, FileKind, KdfParams, open_file, seal_file,
};

use super::model::{CURRENT_SCHEMA_VERSION, LocalState, ValidationError, VaultData};

/// Descifra y valida `vault.enc` desde bytes en memoria.
pub fn read_vault(dek: &EncryptionKey, bytes: &[u8]) -> Result<VaultData, VaultError> {
    let plaintext = open_file(dek, FileKind::Vault, AadContext::Plain, bytes)?;
    parse_vault(&plaintext)
}

/// Sonda mínima para leer `schemaVersion` sin construir el árbol JSON completo.
#[derive(serde::Deserialize)]
struct SchemaProbe {
    #[serde(rename = "schemaVersion")]
    schema_version: Option<u64>,
}

/// Lee `schemaVersion` antes de mapear el resto.
///
/// Así una bóveda de un esquema futuro se rechaza con "actualizá la app" aunque tenga campos o
/// variantes que esta compilación todavía no conoce. La sonda ignora el resto del documento, y
/// la deserialización final escribe directo en `VaultData`, sin un `serde_json::Value`
/// intermedio que duplique el texto en memoria.
fn parse_vault(plaintext: &[u8]) -> Result<VaultData, VaultError> {
    let probe: SchemaProbe = serde_json::from_slice(plaintext)?;

    if let Some(version) = probe.schema_version
        && version > CURRENT_SCHEMA_VERSION as u64
    {
        return Err(ValidationError::UnsupportedSchemaVersion(
            u32::try_from(version).unwrap_or(u32::MAX),
        )
        .into());
    }

    let vault: VaultData = serde_json::from_slice(plaintext)?;
    vault.validate()?;
    Ok(vault)
}

/// Valida, serializa y cifra `vault.enc`. Devuelve el archivo completo.
pub fn write_vault(dek: &EncryptionKey, vault: &VaultData) -> Result<Vec<u8>, VaultError> {
    vault.validate()?;
    let json = Zeroizing::new(serde_json::to_vec(vault)?);
    Ok(seal_file(
        dek,
        FileKind::Vault,
        KdfParams::None,
        AadContext::Plain,
        &json,
    )?)
}

/// Lee `vault.enc` desde disco.
pub fn read_vault_file(path: &Path, dek: &EncryptionKey) -> Result<VaultData, VaultError> {
    let bytes = fs::read(path).map_err(|source| VaultError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    read_vault(dek, &bytes)
}

/// Escribe `vault.enc` de forma atómica, guardando la versión anterior en `.bak`.
///
/// Asume que el archivo actual es una bóveda válida que el llamador ya abrió. Si está dañado,
/// usar `restore_vault_file` para no copiar el daño sobre un respaldo bueno.
pub fn write_vault_file(
    path: &Path,
    dek: &EncryptionKey,
    vault: &VaultData,
) -> Result<(), VaultError> {
    let bytes = write_vault(dek, vault)?;
    atomic_file::backup_existing(path)?;
    atomic_file::write_atomic(path, &bytes)?;
    Ok(())
}

/// Restaura desde un respaldo ya descifrado, sin copiar el archivo dañado sobre el bueno.
///
/// Escribe la bóveda y borra el `.bak`: el respaldo ya cumplió su función.
pub fn restore_vault_file(
    path: &Path,
    dek: &EncryptionKey,
    vault: &VaultData,
) -> Result<(), VaultError> {
    let bytes = write_vault(dek, vault)?;
    atomic_file::write_atomic(path, &bytes)?;
    atomic_file::remove_backup(path)?;
    Ok(())
}

/// Bóveda abierta, con la ruta del respaldo si se recuperó de él.
#[derive(Debug)]
pub struct RecoveredVault {
    pub vault: VaultData,
    pub backup: Option<PathBuf>,
}

/// Intenta abrir la bóveda principal; si falla, prueba el `.bak`.
///
/// Nunca mezcla una clave incorrecta con un respaldo válido: si la DEK no es la misma, ambos
/// fallan y se devuelve el error del archivo principal. Limpia los `.tmp` huérfanos antes de
/// leer. Si el principal abre, borra el `.bak` (best effort); si se recupera del respaldo, lo
/// conserva para que el usuario pueda restaurarlo.
pub fn read_vault_with_backup(
    path: &Path,
    dek: &EncryptionKey,
) -> Result<RecoveredVault, VaultError> {
    atomic_file::cleanup_orphans(path)?;

    match read_vault_file(path, dek) {
        Ok(vault) => {
            // El archivo principal abrió: el respaldo anterior ya cumplió su función. Si no se
            // puede borrar, queda ahí y no afecta la lectura.
            let _ = atomic_file::remove_backup(path);
            Ok(RecoveredVault {
                vault,
                backup: None,
            })
        }
        Err(main_error) => {
            let backup = atomic_file::backup_path(path)?;
            match read_vault_file(&backup, dek) {
                Ok(vault) => Ok(RecoveredVault {
                    vault,
                    backup: Some(backup),
                }),
                Err(_) => Err(main_error),
            }
        }
    }
}

/// Descifra y valida `!estado.local` desde bytes en memoria.
pub fn read_local_state(dek: &EncryptionKey, bytes: &[u8]) -> Result<LocalState, VaultError> {
    let plaintext = open_file(dek, FileKind::LocalState, AadContext::Plain, bytes)?;
    let state: LocalState = serde_json::from_slice(&plaintext)?;
    state.validate()?;
    Ok(state)
}

/// Valida, serializa y cifra `!estado.local`.
pub fn write_local_state(dek: &EncryptionKey, state: &LocalState) -> Result<Vec<u8>, VaultError> {
    state.validate()?;
    let json = Zeroizing::new(serde_json::to_vec(state)?);
    Ok(seal_file(
        dek,
        FileKind::LocalState,
        KdfParams::None,
        AadContext::Plain,
        &json,
    )?)
}

/// Lee `!estado.local`; si no existe, devuelve el estado vacío (DATA-FORMAT §5).
///
/// Si existe pero no descifra, devuelve el error: el llamador decide si lo trata como vacío y
/// avisa, como manda el contrato.
pub fn read_local_state_file(path: &Path, dek: &EncryptionKey) -> Result<LocalState, VaultError> {
    match fs::read(path) {
        Ok(bytes) => read_local_state(dek, &bytes),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(LocalState::default()),
        Err(source) => Err(VaultError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Escribe `!estado.local` de forma atómica. No guarda respaldo: es estado reemplazable.
pub fn write_local_state_file(
    path: &Path,
    dek: &EncryptionKey,
    state: &LocalState,
) -> Result<(), VaultError> {
    let bytes = write_local_state(dek, state)?;
    atomic_file::write_atomic(path, &bytes)?;
    Ok(())
}

#[derive(Debug)]
pub enum VaultError {
    File(FileError),
    Json(serde_json::Error),
    Validation(ValidationError),
    Atomic(AtomicError),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(err) => write!(f, "archivo cifrado inválido: {err}"),
            Self::Json(err) => write!(f, "JSON de bóveda inválido: {err}"),
            Self::Validation(err) => write!(f, "bóveda inválida: {err}"),
            Self::Atomic(err) => write!(f, "no se pudo escribir: {err}"),
            Self::Io { path, source } => {
                write!(f, "no se pudo leer {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for VaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(err) => Some(err),
            Self::Json(err) => Some(err),
            Self::Validation(err) => Some(err),
            Self::Atomic(err) => Some(err),
            Self::Io { source, .. } => Some(source),
        }
    }
}

impl From<FileError> for VaultError {
    fn from(value: FileError) -> Self {
        Self::File(value)
    }
}

impl From<serde_json::Error> for VaultError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<ValidationError> for VaultError {
    fn from(value: ValidationError) -> Self {
        Self::Validation(value)
    }
}

impl From<AtomicError> for VaultError {
    fn from(value: AtomicError) -> Self {
        Self::Atomic(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{AeadError, KEY_LEN, seal_file};
    use crate::vault::model::test_support::sample_vault;

    fn dek() -> EncryptionKey {
        EncryptionKey::from_bytes([0x42; KEY_LEN])
    }

    fn otra_dek() -> EncryptionKey {
        EncryptionKey::from_bytes([0x43; KEY_LEN])
    }

    #[test]
    fn ida_y_vuelta_en_memoria() {
        let original = sample_vault();
        let bytes = write_vault(&dek(), &original).expect("cifra");
        let leido = read_vault(&dek(), &bytes).expect("descifra");

        assert_eq!(leido, original);
    }

    #[test]
    fn escribe_y_lee_desde_disco() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let original = sample_vault();

        write_vault_file(&path, &dek(), &original).expect("escribe");
        let leido = read_vault_file(&path, &dek()).expect("lee");

        assert_eq!(leido, original);
        assert!(!atomic_file::backup_path(&path).expect("bak").exists());
    }

    #[test]
    fn la_escritura_anterior_queda_en_el_respaldo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        let original = sample_vault();
        write_vault_file(&path, &dek(), &original).expect("primera");

        let mut segunda = original.clone();
        segunda.practitioner.specialty = "Dermatología pediátrica".to_string();
        write_vault_file(&path, &dek(), &segunda).expect("segunda");

        let backup = atomic_file::backup_path(&path).expect("bak");
        let en_respaldo = read_vault_file(&backup, &dek()).expect("lee respaldo");
        let actual = read_vault_file(&path, &dek()).expect("lee actual");

        assert_ne!(en_respaldo, actual);
        assert_eq!(en_respaldo, original);
        assert_eq!(actual, segunda);
    }

    #[test]
    fn al_abrir_el_principal_se_borra_el_respaldo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let primera = sample_vault();

        write_vault_file(&path, &dek(), &primera).expect("primera");
        let mut segunda = primera.clone();
        segunda.practitioner.specialty = "Otra".to_string();
        write_vault_file(&path, &dek(), &segunda).expect("segunda");

        let backup = atomic_file::backup_path(&path).expect("bak");
        assert!(backup.exists());

        let abierta = read_vault_with_backup(&path, &dek()).expect("abre principal");
        assert_eq!(abierta.vault, segunda);
        assert!(abierta.backup.is_none());
        assert!(!backup.exists());
    }

    #[test]
    fn se_recupera_del_respaldo_si_el_principal_esta_corrupto() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let primera = sample_vault();

        write_vault_file(&path, &dek(), &primera).expect("primera");
        let mut segunda = primera.clone();
        segunda.practitioner.specialty = "Otra".to_string();
        write_vault_file(&path, &dek(), &segunda).expect("segunda");

        let mut bytes = fs::read(&path).expect("lee corrupto");
        let ultimo = bytes.len() - 1;
        bytes[ultimo] ^= 0x01;
        fs::write(&path, bytes).expect("corrompe");

        let recuperada = read_vault_with_backup(&path, &dek()).expect("recupera");
        assert_eq!(recuperada.vault, primera);
        assert!(recuperada.backup.is_some());
    }

    #[test]
    fn restaurar_desde_respaldo_deja_la_principal_sana() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let primera = sample_vault();

        write_vault_file(&path, &dek(), &primera).expect("primera");
        let mut segunda = primera.clone();
        segunda.practitioner.specialty = "Otra".to_string();
        write_vault_file(&path, &dek(), &segunda).expect("segunda");

        let mut bytes = fs::read(&path).expect("lee");
        let ultimo = bytes.len() - 1;
        bytes[ultimo] ^= 0x01;
        fs::write(&path, bytes).expect("corrompe");

        let recuperada = read_vault_with_backup(&path, &dek()).expect("recupera");
        restore_vault_file(&path, &dek(), &recuperada.vault).expect("restaura");

        assert_eq!(read_vault_file(&path, &dek()).expect("lee"), primera);
        assert!(!atomic_file::backup_path(&path).expect("bak").exists());
    }

    #[test]
    fn con_clave_incorrecta_no_se_usa_el_respaldo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        write_vault_file(&path, &dek(), &sample_vault()).expect("primera");
        let mut segunda = sample_vault();
        segunda.practitioner.specialty = "Otra".to_string();
        write_vault_file(&path, &dek(), &segunda).expect("segunda");

        let error = read_vault_with_backup(&path, &otra_dek()).expect_err("clave incorrecta");
        assert!(matches!(
            error,
            VaultError::File(FileError::Aead(AeadError::AuthenticationFailed))
        ));
    }

    #[test]
    fn limpia_el_tmp_huerfano_antes_de_leer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let tmp = dir.path().join("vault.enc.tmp");
        let original = sample_vault();

        write_vault_file(&path, &dek(), &original).expect("escribe");
        fs::write(&tmp, b"temporal interrumpido").expect("tmp");

        let leido = read_vault_with_backup(&path, &dek()).expect("lee");
        assert_eq!(leido.vault, original);
        assert!(!tmp.exists());
    }

    #[test]
    fn no_escribe_ni_lee_un_schema_futuro() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let mut futuro = sample_vault();
        futuro.schema_version = 2;

        let error = write_vault_file(&path, &dek(), &futuro).expect_err("no escribe");
        assert!(matches!(
            error,
            VaultError::Validation(ValidationError::UnsupportedSchemaVersion(2))
        ));
        assert!(!path.exists());

        // Para probar la lectura hay que cifrarlo a mano, salteando la validación de escritura.
        let json = serde_json::to_vec(&futuro).expect("json");
        let bytes = seal_file(
            &dek(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            &json,
        )
        .expect("cifra");
        let error = read_vault(&dek(), &bytes).expect_err("no lee");
        assert!(matches!(
            error,
            VaultError::Validation(ValidationError::UnsupportedSchemaVersion(2))
        ));
    }

    #[test]
    fn archivo_inexistente_es_error_de_io() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("no-existe.enc");

        assert!(matches!(
            read_vault_file(&path, &dek()),
            Err(VaultError::Io { .. })
        ));
    }

    #[test]
    fn un_schema_futuro_se_rechaza_antes_de_mapear_campos_nuevos() {
        let json = serde_json::json!({
            "schemaVersion": 2,
            "deviceId": uuid::Uuid::new_v4().to_string(),
            "practitioner": {
                "fullName": "x",
                "specialty": "y",
                "licenseNumber": "z"
            },
            "patients": [],
            "sessions": [],
            "auditLog": [{
                "at": 0,
                "deviceId": uuid::Uuid::new_v4().to_string(),
                "action": "accion-que-esta-version-no-conoce"
            }]
        });
        let bytes = seal_file(
            &dek(),
            FileKind::Vault,
            KdfParams::None,
            AadContext::Plain,
            &serde_json::to_vec(&json).expect("json"),
        )
        .expect("cifra");

        let error = read_vault(&dek(), &bytes).expect_err("schema futuro");
        assert!(matches!(
            error,
            VaultError::Validation(ValidationError::UnsupportedSchemaVersion(2))
        ));
    }

    #[test]
    fn local_state_ida_y_vuelta() {
        let estado = LocalState {
            purged: vec![crate::vault::model::PurgedMedia {
                hash: "c".repeat(64),
                freed_at: 10,
                bytes: 100,
            }],
            exported: vec![crate::vault::model::ExportedMedia {
                hash: "d".repeat(64),
                exported_at: 20,
            }],
        };

        let bytes = write_local_state(&dek(), &estado).expect("cifra");
        let leido = read_local_state(&dek(), &bytes).expect("descifra");

        assert_eq!(leido, estado);
    }

    #[test]
    fn local_state_inexistente_es_vacio() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("!estado.local");

        assert_eq!(
            read_local_state_file(&path, &dek()).expect("vacío"),
            LocalState::default()
        );
    }

    #[test]
    fn local_state_en_disco_ida_y_vuelta() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("!estado.local");
        let estado = LocalState {
            purged: Vec::new(),
            exported: vec![crate::vault::model::ExportedMedia {
                hash: "e".repeat(64),
                exported_at: 30,
            }],
        };

        write_local_state_file(&path, &dek(), &estado).expect("escribe");
        assert_eq!(read_local_state_file(&path, &dek()).expect("lee"), estado);
    }

    #[test]
    fn local_state_con_hash_invalido_no_se_escribe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("!estado.local");
        let estado = LocalState {
            purged: vec![crate::vault::model::PurgedMedia {
                hash: "corto".to_string(),
                freed_at: 10,
                bytes: 100,
            }],
            exported: Vec::new(),
        };

        let error = write_local_state_file(&path, &dek(), &estado).expect_err("no escribe");
        assert!(matches!(
            error,
            VaultError::Validation(ValidationError::InvalidLocalHash { .. })
        ));
        assert!(!path.exists());
    }
}
