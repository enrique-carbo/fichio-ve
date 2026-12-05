//! Exportación y restauración de la bóveda como paquete `.zip`.
//!
//! Contrato: `docs/DATA-FORMAT.md` §6–§8 y `docs/adr/0002-sincronizacion-zip.md`.
//! Esta primera entrega solo genera paquetes `full` y restaura en una bóveda nueva; el paquete
//! `inc` y el merge quedan para la siguiente iteración.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::atomic_file::{self, AtomicError};
use crate::crypto::{EncryptionKey, EnvelopeError, is_media_hash, unwrap_with_password};
use crate::vault::{
    LocalState, VaultData, VaultError, read_local_state_file, read_vault, write_local_state_file,
};

const MANIFEST_FILE: &str = "manifest.json";
const KEY_FILE: &str = "key.enc";
const RECOVERY_FILE: &str = "recovery.enc";
const VAULT_FILE: &str = "vault.enc";
const LOCAL_STATE_FILE: &str = "!estado.local";
const MEDIA_DIR: &str = "media";

const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENVELOPE_BYTES: u64 = 1024 * 1024;
const MAX_VAULT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEDIA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    manifest_version: u32,
    app: String,
    #[serde(rename = "type")]
    kind: String,
    device_id: String,
    exported_at: i64,
    vault_schema_version: u32,
    media: Vec<ManifestMedia>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ManifestMedia {
    hash: String,
    bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub media_count: usize,
    pub media_bytes: u64,
    pub missing_media: usize,
    /// `false` si el `.zip` se escribió pero no se pudo registrar `exported`.
    pub exported_marked: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSummary {
    pub media_files: usize,
    pub media_bytes: u64,
    pub missing_media: usize,
}

#[derive(Debug)]
pub enum SyncError {
    Io { path: PathBuf, source: io::Error },
    Zip(zip::result::ZipError),
    Json(serde_json::Error),
    Vault(VaultError),
    Atomic(AtomicError),
    Validation(crate::vault::ValidationError),
    InvalidPackage(String),
    MissingEntry(String),
    DuplicateEntry(String),
    TooLarge(String),
    CarefulOpen,
    AlreadyExists,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "error de E/S en {}: {source}", path.display()),
            Self::Zip(err) => write!(f, "el paquete .zip no se pudo leer: {err}"),
            Self::Json(err) => write!(f, "el manifiesto del paquete no es válido: {err}"),
            Self::Vault(err) => write!(f, "la bóveda del paquete no es válida: {err}"),
            Self::Atomic(err) => write!(f, "no se pudo escribir la restauración: {err}"),
            Self::Validation(err) => {
                write!(f, "la bóveda del paquete no pasó la validación: {err}")
            }
            Self::InvalidPackage(reason) => write!(f, "paquete inválido: {reason}"),
            Self::MissingEntry(name) => write!(f, "al paquete le falta {name}"),
            Self::DuplicateEntry(name) => write!(f, "el paquete repite la entrada {name}"),
            Self::TooLarge(name) => write!(f, "{name} supera el tamaño máximo permitido"),
            Self::CarefulOpen => write!(
                f,
                "no se pudo abrir el paquete: contraseña incorrecta o archivo dañado"
            ),
            Self::AlreadyExists => write!(
                f,
                "ya existe una bóveda en este dispositivo; la restauración solo crea una nueva"
            ),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<io::Error> for SyncError {
    fn from(source: io::Error) -> Self {
        Self::Io {
            path: PathBuf::new(),
            source,
        }
    }
}

impl From<zip::result::ZipError> for SyncError {
    fn from(value: zip::result::ZipError) -> Self {
        Self::Zip(value)
    }
}

impl From<serde_json::Error> for SyncError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<VaultError> for SyncError {
    fn from(value: VaultError) -> Self {
        Self::Vault(value)
    }
}

impl From<AtomicError> for SyncError {
    fn from(value: AtomicError) -> Self {
        Self::Atomic(value)
    }
}

impl From<crate::vault::ValidationError> for SyncError {
    fn from(value: crate::vault::ValidationError) -> Self {
        Self::Validation(value)
    }
}

impl From<EnvelopeError> for SyncError {
    fn from(_: EnvelopeError) -> Self {
        Self::CarefulOpen
    }
}

fn io_error(path: &Path, source: io::Error) -> SyncError {
    SyncError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Exporta un paquete `full`: manifiesto, envolturas, bóveda y todos los medios referenciados
/// que existan localmente. El estado local `exported` se actualiza solo si el zip termina bien.
pub fn export_full(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    dest: &Path,
    now: i64,
) -> Result<ExportSummary, SyncError> {
    vault.validate()?;

    let key_path = vault_dir.join(KEY_FILE);
    let recovery_path = vault_dir.join(RECOVERY_FILE);
    let vault_path = vault_dir.join(VAULT_FILE);
    let key_bytes = fs::read(&key_path).map_err(|err| io_error(&key_path, err))?;
    let recovery_bytes = fs::read(&recovery_path).map_err(|err| io_error(&recovery_path, err))?;
    let vault_bytes = fs::read(&vault_path).map_err(|err| io_error(&vault_path, err))?;

    let media_dir = vault_dir.join(MEDIA_DIR);
    let included = collect_media(vault, &media_dir)?;
    let missing_media = count_missing_clinical(vault, &media_dir);

    let mut manifest_media = Vec::with_capacity(included.len());
    let mut media_bytes = 0u64;
    for (hash, files) in &included {
        let mut bytes = 0u64;
        for (_, path) in files {
            bytes += fs::metadata(path).map_err(|err| io_error(path, err))?.len();
        }
        manifest_media.push(ManifestMedia {
            hash: hash.clone(),
            bytes,
        });
        media_bytes += bytes;
    }

    let manifest = Manifest {
        manifest_version: 1,
        app: "fichio-ve".to_string(),
        kind: "full".to_string(),
        device_id: vault.device_id.clone(),
        exported_at: now,
        vault_schema_version: vault.schema_version,
        media: manifest_media,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;

    let temp = temp_path(dest)?;
    let result = write_zip(
        &temp,
        &manifest_json,
        &key_bytes,
        &recovery_bytes,
        &vault_bytes,
        &included,
    );

    if let Err(err) = result {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }

    if dest.exists() {
        fs::remove_file(dest).map_err(|err| io_error(dest, err))?;
    }
    fs::rename(&temp, dest).map_err(|err| io_error(dest, err))?;

    let hashes: Vec<String> = included.keys().cloned().collect();
    let exported_marked = mark_exported(dek, &media_dir, &hashes, now).is_ok();

    Ok(ExportSummary {
        media_count: included.len(),
        media_bytes,
        missing_media,
        exported_marked,
    })
}

fn write_zip(
    path: &Path,
    manifest_json: &[u8],
    key_bytes: &[u8],
    recovery_bytes: &[u8],
    vault_bytes: &[u8],
    included: &BTreeMap<String, Vec<(String, PathBuf)>>,
) -> Result<(), SyncError> {
    let file = File::create(path).map_err(|err| io_error(path, err))?;
    let mut writer = ZipWriter::new(file);

    writer.start_file(
        MANIFEST_FILE,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )?;
    writer.write_all(manifest_json)?;

    for (name, bytes) in [
        (KEY_FILE, key_bytes),
        (RECOVERY_FILE, recovery_bytes),
        (VAULT_FILE, vault_bytes),
    ] {
        writer.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        writer.write_all(bytes)?;
    }

    for files in included.values() {
        for (name, source) in files {
            let bytes = fs::read(source).map_err(|err| io_error(source, err))?;
            writer.start_file(
                name.clone(),
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )?;
            writer.write_all(&bytes)?;
        }
    }

    writer.finish()?;
    Ok(())
}

/// Restaura un paquete `full` en un directorio sin bóveda completa.
///
/// Valida el paquete y abre la bóveda con la contraseña **antes** de escribir nada. Luego escribe
/// primero los medios y al final los archivos de bóveda: si se interrumpe, no queda una bóveda
/// completa a medias. Devuelve la DEK para que la app quede desbloqueada.
pub fn restore_package(
    zip_path: &Path,
    vault_dir: &Path,
    password: &str,
) -> Result<(VaultData, EncryptionKey, RestoreSummary), SyncError> {
    let key_path = vault_dir.join(KEY_FILE);
    let recovery_path = vault_dir.join(RECOVERY_FILE);
    let vault_path = vault_dir.join(VAULT_FILE);

    if key_path.exists() && vault_path.exists() {
        return Err(SyncError::AlreadyExists);
    }

    let file = File::open(zip_path).map_err(|err| io_error(zip_path, err))?;
    let mut archive = ZipArchive::new(file)?;
    let entries = validate_entries(&mut archive)?;

    for required in [MANIFEST_FILE, KEY_FILE, RECOVERY_FILE, VAULT_FILE] {
        if !entries.contains_key(required) {
            return Err(SyncError::MissingEntry(required.to_string()));
        }
    }

    let manifest_bytes = read_entry(
        &mut archive,
        entries[MANIFEST_FILE],
        MAX_MANIFEST_BYTES,
        MANIFEST_FILE,
    )?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    validate_manifest(&manifest)?;

    let key_bytes = read_entry(
        &mut archive,
        entries[KEY_FILE],
        MAX_ENVELOPE_BYTES,
        KEY_FILE,
    )?;
    let recovery_bytes = read_entry(
        &mut archive,
        entries[RECOVERY_FILE],
        MAX_ENVELOPE_BYTES,
        RECOVERY_FILE,
    )?;
    let vault_bytes = read_entry(
        &mut archive,
        entries[VAULT_FILE],
        MAX_VAULT_BYTES,
        VAULT_FILE,
    )?;

    let dek = unwrap_with_password(&key_bytes, password)?;
    let vault = read_vault(&dek, &vault_bytes)?;

    if manifest.device_id != vault.device_id {
        return Err(SyncError::InvalidPackage(
            "el manifiesto y la bóveda no pertenecen al mismo dispositivo".to_string(),
        ));
    }

    let manifest_hashes: HashSet<&str> = manifest
        .media
        .iter()
        .map(|media| media.hash.as_str())
        .collect();

    let referenced: HashMap<String, bool> = referenced_hashes(&vault)
        .into_iter()
        .map(|hash| {
            let listed = manifest_hashes.contains(hash.as_str());
            let has_clinical = listed && entries.contains_key(&format!("media/{hash}.enc"));
            (hash, has_clinical)
        })
        .collect();

    let media_dir = vault_dir.join(MEDIA_DIR);
    fs::create_dir_all(&media_dir).map_err(|err| io_error(&media_dir, err))?;
    private_dir(&media_dir)?;

    let mut media_files = 0usize;
    let mut media_bytes = 0u64;

    for hash in referenced.keys() {
        if !manifest_hashes.contains(hash.as_str()) {
            continue;
        }

        for name in [format!("{hash}.enc"), format!("t_{hash}.enc")] {
            let zip_name = format!("media/{name}");
            let Some(&index) = entries.get(&zip_name) else {
                continue;
            };
            let bytes = read_entry(&mut archive, index, MAX_MEDIA_BYTES, &zip_name)?;
            let target = media_dir.join(&name);
            atomic_file::write_atomic(&target, &bytes)?;
            media_files += 1;
            media_bytes += bytes.len() as u64;
        }
    }

    let missing_media = referenced
        .values()
        .filter(|has_clinical| !**has_clinical)
        .count();

    remove_if_exists(&media_dir.join(LOCAL_STATE_FILE))?;
    for path in [&key_path, &recovery_path, &vault_path] {
        remove_if_exists(&backup_path(path))?;
        atomic_file::cleanup_orphans(path)?;
    }

    // Orden deliberado: si se corta antes de key.enc, no existe una bóveda completa y se puede
    // reintentar. key.enc se escribe último.
    atomic_file::write_atomic(&recovery_path, &recovery_bytes)?;
    atomic_file::write_atomic(&vault_path, &vault_bytes)?;
    atomic_file::write_atomic(&key_path, &key_bytes)?;

    Ok((
        vault,
        dek,
        RestoreSummary {
            media_files,
            media_bytes,
            missing_media,
        },
    ))
}

fn validate_entries(archive: &mut ZipArchive<File>) -> Result<HashMap<String, usize>, SyncError> {
    let mut entries = HashMap::with_capacity(archive.len());
    let mut total = 0u64;

    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name().to_string();

        if entry.is_dir() {
            return Err(SyncError::InvalidPackage(format!(
                "no se aceptan directorios: {name}"
            )));
        }
        if !allowed_entry(&name) {
            return Err(SyncError::InvalidPackage(format!(
                "entrada no permitida: {name}"
            )));
        }
        if entries.insert(name.clone(), index).is_some() {
            return Err(SyncError::DuplicateEntry(name));
        }

        total = total
            .checked_add(entry.size())
            .ok_or_else(|| SyncError::TooLarge("el paquete".to_string()))?;
        if total > MAX_TOTAL_BYTES {
            return Err(SyncError::TooLarge("el paquete".to_string()));
        }
        if entry.size() > max_entry_size(&name) {
            return Err(SyncError::TooLarge(name));
        }
    }

    Ok(entries)
}

fn allowed_entry(name: &str) -> bool {
    if matches!(name, MANIFEST_FILE | KEY_FILE | RECOVERY_FILE | VAULT_FILE) {
        return true;
    }

    let Some(rest) = name.strip_prefix("media/") else {
        return false;
    };
    if rest.contains('/') || rest.contains('\\') {
        return false;
    }

    match rest.strip_suffix(".enc") {
        Some(stem) => match stem.strip_prefix("t_") {
            Some(hash) => is_media_hash(hash),
            None => is_media_hash(stem),
        },
        None => false,
    }
}

fn max_entry_size(name: &str) -> u64 {
    match name {
        MANIFEST_FILE => MAX_MANIFEST_BYTES,
        KEY_FILE | RECOVERY_FILE => MAX_ENVELOPE_BYTES,
        VAULT_FILE => MAX_VAULT_BYTES,
        _ => MAX_MEDIA_BYTES,
    }
}

fn validate_manifest(manifest: &Manifest) -> Result<(), SyncError> {
    if manifest.manifest_version != 1 {
        return Err(SyncError::InvalidPackage(format!(
            "versión de manifiesto no soportada: {}",
            manifest.manifest_version
        )));
    }
    if manifest.app != "fichio-ve" {
        return Err(SyncError::InvalidPackage(
            "el paquete no es de Fichio VE".to_string(),
        ));
    }
    if manifest.kind != "full" {
        return Err(SyncError::InvalidPackage(
            "para restaurar en un equipo nuevo necesitás un paquete completo".to_string(),
        ));
    }
    if manifest.vault_schema_version > crate::vault::CURRENT_SCHEMA_VERSION {
        return Err(SyncError::InvalidPackage(
            "el paquete usa un esquema más nuevo; actualizá la app".to_string(),
        ));
    }

    let mut hashes = HashSet::with_capacity(manifest.media.len());
    for media in &manifest.media {
        if !is_media_hash(&media.hash) {
            return Err(SyncError::InvalidPackage(format!(
                "hash inválido en el manifiesto: {}",
                media.hash
            )));
        }
        if !hashes.insert(media.hash.as_str()) {
            return Err(SyncError::DuplicateEntry(media.hash.clone()));
        }
    }

    Ok(())
}

fn read_entry(
    archive: &mut ZipArchive<File>,
    index: usize,
    limit: u64,
    label: &str,
) -> Result<Vec<u8>, SyncError> {
    let mut entry = archive.by_index(index)?;
    let mut bytes = Vec::new();
    entry
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| io_error(Path::new(label), err))?;
    if bytes.len() as u64 > limit {
        return Err(SyncError::TooLarge(label.to_string()));
    }
    Ok(bytes)
}

fn collect_media(
    vault: &VaultData,
    media_dir: &Path,
) -> Result<BTreeMap<String, Vec<(String, PathBuf)>>, SyncError> {
    let mut included: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();

    for session in &vault.sessions {
        for attachment in &session.attachments {
            let hash = &attachment.hash;
            if included.contains_key(hash) {
                continue;
            }

            let clinical = media_dir.join(format!("{hash}.enc"));
            let thumbnail = media_dir.join(format!("t_{hash}.enc"));
            let mut files = Vec::new();

            if clinical.is_file() {
                files.push((format!("media/{hash}.enc"), clinical));
            }
            if thumbnail.is_file() {
                files.push((format!("media/t_{hash}.enc"), thumbnail));
            }

            if !files.is_empty() {
                included.insert(hash.clone(), files);
            }
        }
    }

    Ok(included)
}

fn count_missing_clinical(vault: &VaultData, media_dir: &Path) -> usize {
    referenced_hashes(vault)
        .into_iter()
        .filter(|hash| !media_dir.join(format!("{hash}.enc")).is_file())
        .count()
}

fn referenced_hashes(vault: &VaultData) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut hashes = Vec::new();

    for session in &vault.sessions {
        for attachment in &session.attachments {
            if seen.insert(attachment.hash.as_str()) {
                hashes.push(attachment.hash.clone());
            }
        }
    }

    hashes
}

fn mark_exported(
    dek: &EncryptionKey,
    media_dir: &Path,
    hashes: &[String],
    now: i64,
) -> Result<(), SyncError> {
    let path = media_dir.join(LOCAL_STATE_FILE);
    fs::create_dir_all(media_dir).map_err(|err| io_error(media_dir, err))?;
    private_dir(media_dir)?;

    let mut state = if path.exists() {
        read_local_state_file(&path, dek)?
    } else {
        LocalState::default()
    };

    for hash in hashes {
        match state.exported.iter_mut().find(|entry| entry.hash == *hash) {
            Some(entry) => entry.exported_at = now,
            None => state.exported.push(crate::vault::ExportedMedia {
                hash: hash.clone(),
                exported_at: now,
            }),
        }
    }

    write_local_state_file(&path, dek, &state)?;
    Ok(())
}

fn temp_path(dest: &Path) -> Result<PathBuf, SyncError> {
    let name = dest
        .file_name()
        .ok_or_else(|| SyncError::InvalidPackage("destino sin nombre de archivo".to_string()))?;
    let mut temp = std::ffi::OsString::from(".");
    temp.push(name);
    temp.push(".tmp");
    Ok(dest.with_file_name(temp))
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|value| value.to_os_string())
        .unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

fn remove_if_exists(path: &Path) -> Result<(), SyncError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(io_error(path, err)),
    }
}

#[cfg(unix)]
fn private_dir(path: &Path) -> Result<(), SyncError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|err| io_error(path, err))
}

#[cfg(not(unix))]
fn private_dir(_path: &Path) -> Result<(), SyncError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{KdfConfig, create_vault_keys};
    use crate::vault::model::test_support::sample_vault;
    use crate::vault::{MediaAttachment, write_vault};
    use tempfile::TempDir;

    const PASSWORD: &str = "contraseña de prueba";

    fn test_keys() -> crate::crypto::VaultKeys {
        create_vault_keys(
            PASSWORD,
            KdfConfig {
                m_cost: 8192,
                t_cost: 1,
                p_cost: 1,
            },
        )
        .expect("claves")
    }

    fn write_source(vault: &VaultData, keys: &crate::crypto::VaultKeys, dir: &Path) {
        fs::create_dir_all(dir.join(MEDIA_DIR)).expect("media");
        atomic_file::write_atomic(&dir.join(KEY_FILE), &keys.key_file).expect("key");
        atomic_file::write_atomic(&dir.join(RECOVERY_FILE), &keys.recovery_file).expect("recovery");
        let bytes = write_vault(&keys.dek, vault).expect("vault");
        atomic_file::write_atomic(&dir.join(VAULT_FILE), &bytes).expect("vault file");
    }

    fn write_media(dir: &Path, hash: &str, clinical: Option<&[u8]>, thumb: Option<&[u8]>) {
        let media = dir.join(MEDIA_DIR);
        fs::create_dir_all(&media).expect("media dir");
        if let Some(bytes) = clinical {
            atomic_file::write_atomic(&media.join(format!("{hash}.enc")), bytes).expect("clinical");
        }
        if let Some(bytes) = thumb {
            atomic_file::write_atomic(&media.join(format!("t_{hash}.enc")), bytes).expect("thumb");
        }
    }

    fn exported_zip(
        source: &TempDir,
        dest: &TempDir,
    ) -> (PathBuf, VaultData, crate::crypto::VaultKeys) {
        let keys = test_keys();
        let vault = sample_vault();
        write_source(&vault, &keys, source.path());
        let hash = vault.sessions[0].attachments[0].hash.clone();
        write_media(source.path(), &hash, Some(b"clinica"), Some(b"miniatura"));
        let zip = dest.path().join("boveda.zip");
        export_full(&vault, &keys.dek, source.path(), &zip, 42).expect("exporta");
        (zip, vault, keys)
    }

    #[test]
    fn exporta_un_paquete_full_y_restaura_en_otra_carpeta() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, vault, keys) = exported_zip(&source, &dest);
        let hash = vault.sessions[0].attachments[0].hash.clone();

        let state = read_local_state_file(&source.path().join("media/!estado.local"), &keys.dek)
            .expect("estado");
        assert_eq!(state.exported.len(), 1);
        assert_eq!(state.exported[0].hash, hash);

        let target = tempfile::tempdir().expect("target");
        let (restored, dek, summary) =
            restore_package(&zip, target.path(), PASSWORD).expect("restaura");

        assert_eq!(restored, vault);
        assert_eq!(summary.media_files, 2);
        assert_eq!(summary.missing_media, 0);
        assert!(target.path().join(KEY_FILE).is_file());
        assert!(target.path().join(RECOVERY_FILE).is_file());
        assert!(target.path().join(VAULT_FILE).is_file());
        assert_eq!(
            fs::read(target.path().join(format!("media/{hash}.enc"))).expect("clinica"),
            b"clinica"
        );
        assert_eq!(
            fs::read(target.path().join(format!("media/t_{hash}.enc"))).expect("miniatura"),
            b"miniatura"
        );
        assert!(!target.path().join("media/!estado.local").exists());
        assert_eq!(
            read_vault(
                &dek,
                &fs::read(target.path().join(VAULT_FILE)).expect("vault")
            )
            .expect("lee"),
            vault
        );
    }

    #[test]
    fn no_exporta_el_estado_local() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, _, _) = exported_zip(&source, &dest);

        let mut archive = ZipArchive::new(File::open(zip).expect("zip")).expect("abre");
        for index in 0..archive.len() {
            let name = archive.by_index(index).expect("entrada").name().to_string();
            assert_ne!(name, "media/!estado.local");
        }
    }

    #[test]
    fn rechaza_una_entrada_fuera_del_formato() {
        let dir = tempfile::tempdir().expect("dir");
        let zip = dir.path().join("malo.zip");
        {
            let file = File::create(&zip).expect("zip");
            let mut writer = ZipWriter::new(file);
            writer
                .start_file(
                    "../evil",
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("entrada");
            writer.write_all(b"x").expect("escribe");
            writer.finish().expect("cierra");
        }

        let target = tempfile::tempdir().expect("target");
        let error = restore_package(&zip, target.path(), PASSWORD).expect_err("rechaza");
        assert!(matches!(error, SyncError::InvalidPackage(_)));
        assert!(!target.path().join(KEY_FILE).exists());
        assert!(!target.path().join(VAULT_FILE).exists());
    }

    #[test]
    fn una_contrasena_incorrecta_no_toca_el_destino() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, _, _) = exported_zip(&source, &dest);
        let target = tempfile::tempdir().expect("target");

        let error = restore_package(&zip, target.path(), "otra").expect_err("rechaza");
        assert!(matches!(error, SyncError::CarefulOpen));
        assert!(!target.path().join(KEY_FILE).exists());
        assert!(!target.path().join(VAULT_FILE).exists());
    }

    #[test]
    fn no_restaura_sobre_una_boveda_completa() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, vault, keys) = exported_zip(&source, &dest);

        write_source(&vault, &keys, source.path());
        let error = restore_package(&zip, source.path(), PASSWORD).expect_err("rechaza");
        assert!(matches!(error, SyncError::AlreadyExists));
    }

    #[test]
    fn restaura_e_informa_una_foto_faltante() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let keys = test_keys();
        let mut vault = sample_vault();
        let hash = vault.sessions[0].attachments[0].hash.clone();
        vault.sessions[0]
            .attachments
            .push(MediaAttachment::new("b".repeat(64), 1));
        write_source(&vault, &keys, source.path());
        write_media(source.path(), &hash, Some(b"clinica"), Some(b"miniatura"));

        let zip = dest.path().join("boveda.zip");
        let export = export_full(&vault, &keys.dek, source.path(), &zip, 42).expect("exporta");
        assert_eq!(export.missing_media, 1);

        let target = tempfile::tempdir().expect("target");
        let (restored, _, summary) =
            restore_package(&zip, target.path(), PASSWORD).expect("restaura");
        assert_eq!(restored, vault);
        assert_eq!(summary.missing_media, 1);
    }

    #[test]
    fn un_paquete_inc_no_sirve_para_restaurar_en_equipo_nuevo() {
        let dest = tempfile::tempdir().expect("dest");

        let manifest = Manifest {
            manifest_version: 1,
            app: "fichio-ve".to_string(),
            kind: "inc".to_string(),
            device_id: "00000000-0000-4000-8000-000000000000".to_string(),
            exported_at: 1,
            vault_schema_version: 1,
            media: Vec::new(),
        };
        let manifest_bytes = serde_json::to_vec(&manifest).expect("json");
        let malo = dest.path().join("inc.zip");
        {
            let file = File::create(&malo).expect("zip");
            let mut writer = ZipWriter::new(file);
            for name in [MANIFEST_FILE, KEY_FILE, RECOVERY_FILE, VAULT_FILE] {
                writer
                    .start_file(
                        name,
                        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                    )
                    .expect("entrada");
                if name == MANIFEST_FILE {
                    writer.write_all(&manifest_bytes).expect("manifiesto");
                } else {
                    writer.write_all(b"x").expect("relleno");
                }
            }
            writer.finish().expect("cierra");
        }

        let target = tempfile::tempdir().expect("target");
        let error = restore_package(&malo, target.path(), PASSWORD).expect_err("rechaza");
        assert!(matches!(error, SyncError::InvalidPackage(_)));
    }

    #[test]
    fn el_manifiesto_declara_los_bytes_incluidos() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, _, _) = exported_zip(&source, &dest);

        let manifest = {
            let mut archive = ZipArchive::new(File::open(zip).expect("zip")).expect("abre");
            let mut entry = archive.by_name(MANIFEST_FILE).expect("manifiesto");
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).expect("lee");
            serde_json::from_slice::<Manifest>(&bytes).expect("parse")
        };

        assert_eq!(manifest.kind, "full");
        assert_eq!(manifest.media.len(), 1);
        assert_eq!(manifest.media[0].bytes, 7 + 9);
    }
}
