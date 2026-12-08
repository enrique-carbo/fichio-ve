//! Exportación y restauración de la bóveda como paquete `.zip`.
//!
//! Contrato: `docs/DATA-FORMAT.md` §6–§8 y `docs/adr/0002-sincronizacion-zip.md`.
//! Esta primera entrega solo genera paquetes `full` y restaura en una bóveda nueva; el paquete
//! `inc` y el merge quedan para la siguiente iteración.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::atomic_file::{self, AtomicError};
use crate::crypto::{EncryptionKey, EnvelopeError, is_media_hash, unwrap_with_password};
use crate::vault::{
    LocalState, VaultData, VaultError, read_local_state_file, read_vault, write_local_state_file,
    write_vault_file,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Full,
    Incremental,
}

impl ExportKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Incremental => "inc",
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub kind: String,
    pub media_count: usize,
    pub media_bytes: u64,
    pub missing_media: usize,
    /// `false` si el `.zip` se escribió pero no se pudo registrar `exported`.
    pub exported_marked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MergeStats {
    patients_added: usize,
    patients_updated: usize,
    sessions_added: usize,
    sessions_updated: usize,
    revisions_added: usize,
    attachments_added: usize,
    conflicts: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergeSummary {
    pub patients_added: usize,
    pub patients_updated: usize,
    pub sessions_added: usize,
    pub sessions_updated: usize,
    pub revisions_added: usize,
    pub attachments_added: usize,
    pub media_files: usize,
    pub media_bytes: u64,
    pub missing_media: usize,
    pub conflicts: usize,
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
    ForeignVault,
    ConflictingRevision(String),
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
            Self::ForeignVault => write!(f, "este paquete pertenece a otra bóveda o está dañado"),
            Self::ConflictingRevision(id) => write!(
                f,
                "el paquete trae dos revisiones distintas con el mismo id: {id}"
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
    export_package(vault, dek, vault_dir, dest, now, ExportKind::Full)
}

/// Exporta un paquete `inc`: bóveda completa y solo los medios presentes que todavía no salieron
/// de este dispositivo según `exported`.
pub fn export_incremental(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    dest: &Path,
    now: i64,
) -> Result<ExportSummary, SyncError> {
    export_package(vault, dek, vault_dir, dest, now, ExportKind::Incremental)
}

struct PreparedExport {
    kind: ExportKind,
    manifest_json: Vec<u8>,
    key_bytes: Option<Vec<u8>>,
    recovery_bytes: Option<Vec<u8>>,
    vault_bytes: Vec<u8>,
    included: BTreeMap<String, Vec<(String, PathBuf)>>,
    media_bytes: u64,
    missing_media: usize,
    hashes: Vec<String>,
}

fn prepare_export(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    now: i64,
    kind: ExportKind,
) -> Result<PreparedExport, SyncError> {
    vault.validate()?;

    let vault_path = vault_dir.join(VAULT_FILE);
    let vault_bytes = fs::read(&vault_path).map_err(|err| io_error(&vault_path, err))?;

    let key_bytes = if kind == ExportKind::Full {
        let path = vault_dir.join(KEY_FILE);
        Some(fs::read(&path).map_err(|err| io_error(&path, err))?)
    } else {
        None
    };
    let recovery_bytes = if kind == ExportKind::Full {
        let path = vault_dir.join(RECOVERY_FILE);
        Some(fs::read(&path).map_err(|err| io_error(&path, err))?)
    } else {
        None
    };

    let media_dir = vault_dir.join(MEDIA_DIR);
    let skip = if kind == ExportKind::Incremental {
        Some(read_exported(dek, &media_dir))
    } else {
        None
    };
    let included = collect_media(vault, &media_dir, skip.as_ref())?;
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
        kind: kind.as_str().to_string(),
        device_id: vault.device_id.clone(),
        exported_at: now,
        vault_schema_version: vault.schema_version,
        media: manifest_media,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    let hashes = included.keys().cloned().collect();

    Ok(PreparedExport {
        kind,
        manifest_json,
        key_bytes,
        recovery_bytes,
        vault_bytes,
        included,
        media_bytes,
        missing_media,
        hashes,
    })
}

fn export_package(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    dest: &Path,
    now: i64,
    kind: ExportKind,
) -> Result<ExportSummary, SyncError> {
    let prepared = prepare_export(vault, dek, vault_dir, now, kind)?;

    let temp = temp_path(dest)?;
    let result = (|| -> Result<(), SyncError> {
        let file = File::create(&temp).map_err(|err| io_error(&temp, err))?;
        write_zip(file, &prepared)
    })();

    if let Err(err) = result {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }

    if dest.exists() {
        fs::remove_file(dest).map_err(|err| io_error(dest, err))?;
    }
    fs::rename(&temp, dest).map_err(|err| io_error(dest, err))?;

    finish_export(dek, vault_dir, prepared, now)
}

pub fn export_full_to_file(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    file: File,
    now: i64,
) -> Result<ExportSummary, SyncError> {
    export_file_package(vault, dek, vault_dir, file, now, ExportKind::Full)
}

pub fn export_incremental_to_file(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    file: File,
    now: i64,
) -> Result<ExportSummary, SyncError> {
    export_file_package(vault, dek, vault_dir, file, now, ExportKind::Incremental)
}

fn export_file_package(
    vault: &VaultData,
    dek: &EncryptionKey,
    vault_dir: &Path,
    file: File,
    now: i64,
    kind: ExportKind,
) -> Result<ExportSummary, SyncError> {
    let prepared = prepare_export(vault, dek, vault_dir, now, kind)?;
    write_zip(file, &prepared)?;
    finish_export(dek, vault_dir, prepared, now)
}

fn finish_export(
    dek: &EncryptionKey,
    vault_dir: &Path,
    prepared: PreparedExport,
    now: i64,
) -> Result<ExportSummary, SyncError> {
    let media_dir = vault_dir.join(MEDIA_DIR);
    let exported_marked = mark_exported(dek, &media_dir, &prepared.hashes, now).is_ok();

    Ok(ExportSummary {
        kind: prepared.kind.as_str().to_string(),
        media_count: prepared.included.len(),
        media_bytes: prepared.media_bytes,
        missing_media: prepared.missing_media,
        exported_marked,
    })
}

fn read_exported(dek: &EncryptionKey, media_dir: &Path) -> HashSet<String> {
    let path = media_dir.join(LOCAL_STATE_FILE);
    if !path.exists() {
        return HashSet::new();
    }

    read_local_state_file(&path, dek)
        .map(|state| state.exported.into_iter().map(|entry| entry.hash).collect())
        .unwrap_or_default()
}

fn write_zip<W: Write + Seek>(writer: W, prepared: &PreparedExport) -> Result<(), SyncError> {
    let mut zip = ZipWriter::new(writer);

    zip.start_file(
        MANIFEST_FILE,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )?;
    zip.write_all(&prepared.manifest_json)?;

    for (name, bytes) in [
        (KEY_FILE, prepared.key_bytes.as_deref()),
        (RECOVERY_FILE, prepared.recovery_bytes.as_deref()),
        (VAULT_FILE, Some(prepared.vault_bytes.as_slice())),
    ] {
        let Some(bytes) = bytes else {
            continue;
        };
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        zip.write_all(bytes)?;
    }

    for files in prepared.included.values() {
        for (name, source) in files {
            let bytes = fs::read(source).map_err(|err| io_error(source, err))?;
            zip.start_file(
                name.clone(),
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )?;
            zip.write_all(&bytes)?;
        }
    }

    zip.finish()?;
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

    for required in [MANIFEST_FILE, VAULT_FILE] {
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
    if manifest.kind != "full" {
        return Err(SyncError::InvalidPackage(
            "para restaurar en un equipo nuevo necesitás un paquete completo".to_string(),
        ));
    }

    for required in [KEY_FILE, RECOVERY_FILE] {
        if !entries.contains_key(required) {
            return Err(SyncError::MissingEntry(required.to_string()));
        }
    }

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

    let media_dir = vault_dir.join(MEDIA_DIR);
    let (media_files, media_bytes) =
        import_media(&mut archive, &entries, &vault, &manifest_hashes, &media_dir)?;
    let missing_media = count_missing_clinical(&vault, &media_dir);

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

/// Importa un paquete `full` o `inc` sobre una bóveda ya desbloqueada.
///
/// El paquete se abre con la DEK local: si es de otra bóveda, la autenticación falla y no se
/// escribe nada. Primero se mergea en memoria, después se escriben los medios y por último
/// `vault.enc` de forma atómica. El estado local `!estado.local` no se toca.
pub fn merge_package(
    zip_path: &Path,
    vault_dir: &Path,
    local_vault: &VaultData,
    dek: &EncryptionKey,
) -> Result<(VaultData, MergeSummary), SyncError> {
    local_vault.validate()?;

    let file = File::open(zip_path).map_err(|err| io_error(zip_path, err))?;
    let mut archive = ZipArchive::new(file)?;
    let entries = validate_entries(&mut archive)?;

    for required in [MANIFEST_FILE, VAULT_FILE] {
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

    let vault_bytes = read_entry(
        &mut archive,
        entries[VAULT_FILE],
        MAX_VAULT_BYTES,
        VAULT_FILE,
    )?;
    let remote = read_vault(dek, &vault_bytes).map_err(|_| SyncError::ForeignVault)?;

    if manifest.device_id != remote.device_id {
        return Err(SyncError::InvalidPackage(
            "el manifiesto y la bóveda no pertenecen al mismo dispositivo".to_string(),
        ));
    }

    let (merged, mut stats) = merge_vaults(local_vault, &remote)?;

    let manifest_hashes: HashSet<&str> = manifest
        .media
        .iter()
        .map(|media| media.hash.as_str())
        .collect();
    let media_dir = vault_dir.join(MEDIA_DIR);
    let (media_files, media_bytes) = import_media(
        &mut archive,
        &entries,
        &remote,
        &manifest_hashes,
        &media_dir,
    )?;
    let missing_media = count_missing_clinical(&merged, &media_dir);

    let vault_path = vault_dir.join(VAULT_FILE);
    write_vault_file(&vault_path, dek, &merged)?;

    stats.conflicts = merged
        .sessions
        .iter()
        .filter(|session| session.has_conflict())
        .count();

    Ok((
        merged,
        MergeSummary {
            patients_added: stats.patients_added,
            patients_updated: stats.patients_updated,
            sessions_added: stats.sessions_added,
            sessions_updated: stats.sessions_updated,
            revisions_added: stats.revisions_added,
            attachments_added: stats.attachments_added,
            media_files,
            media_bytes,
            missing_media,
            conflicts: stats.conflicts,
        },
    ))
}

/// Merge puro en memoria. Es conmutativo e idempotente para paquetes con distinto `deviceId`.
fn merge_vaults(
    local: &VaultData,
    remote: &VaultData,
) -> Result<(VaultData, MergeStats), SyncError> {
    local.validate()?;
    remote.validate()?;

    let mut merged = local.clone();
    let mut stats = MergeStats::default();
    let local_device = local.device_id.as_str();
    let remote_device = remote.device_id.as_str();

    let mut patient_index: HashMap<String, usize> = merged
        .patients
        .iter()
        .enumerate()
        .map(|(index, patient)| (patient.id.clone(), index))
        .collect();

    for remote_patient in &remote.patients {
        match patient_index.get(&remote_patient.id) {
            Some(&index) => {
                let local_patient = &mut merged.patients[index];
                if remote_wins(
                    local_patient.updated_at,
                    remote_patient.updated_at,
                    local_device,
                    remote_device,
                ) {
                    *local_patient = remote_patient.clone();
                    stats.patients_updated += 1;
                }
            }
            None => {
                patient_index.insert(remote_patient.id.clone(), merged.patients.len());
                merged.patients.push(remote_patient.clone());
                stats.patients_added += 1;
            }
        }
    }

    let mut session_index: HashMap<String, usize> = merged
        .sessions
        .iter()
        .enumerate()
        .map(|(index, session)| (session.id.clone(), index))
        .collect();

    for remote_session in &remote.sessions {
        match session_index.get(&remote_session.id) {
            Some(&index) => {
                let local_session = &mut merged.sessions[index];
                if local_session.patient_id != remote_session.patient_id {
                    return Err(SyncError::InvalidPackage(format!(
                        "la sesión {} pertenece a otro paciente",
                        remote_session.id
                    )));
                }
                let mut changed = false;

                if remote_wins(
                    local_session.updated_at,
                    remote_session.updated_at,
                    local_device,
                    remote_device,
                ) {
                    local_session.date = remote_session.date;
                    local_session.meta = remote_session.meta.clone();
                    local_session.deleted = remote_session.deleted;
                    local_session.updated_at = remote_session.updated_at;
                    changed = true;
                }

                let mut revision_ids: HashSet<String> = local_session
                    .revisions
                    .iter()
                    .map(|revision| revision.id.clone())
                    .collect();

                for revision in &remote_session.revisions {
                    if revision_ids.insert(revision.id.clone()) {
                        local_session.revisions.push(revision.clone());
                        stats.revisions_added += 1;
                        changed = true;
                    } else if let Some(existing) = local_session
                        .revisions
                        .iter()
                        .find(|candidate| candidate.id == revision.id)
                        && existing != revision
                    {
                        return Err(SyncError::ConflictingRevision(revision.id.clone()));
                    }
                }

                let mut attachment_hashes: HashSet<String> = local_session
                    .attachments
                    .iter()
                    .map(|attachment| attachment.hash.clone())
                    .collect();

                for attachment in &remote_session.attachments {
                    if attachment_hashes.insert(attachment.hash.clone()) {
                        local_session.attachments.push(attachment.clone());
                        stats.attachments_added += 1;
                        changed = true;
                    } else if let Some(existing) = local_session
                        .attachments
                        .iter_mut()
                        .find(|candidate| candidate.hash == attachment.hash)
                        && existing.body_zone.is_none()
                        && attachment.body_zone.is_some()
                    {
                        existing.body_zone = attachment.body_zone.clone();
                        changed = true;
                    }
                }

                if changed {
                    stats.sessions_updated += 1;
                }
            }
            None => {
                session_index.insert(remote_session.id.clone(), merged.sessions.len());
                merged.sessions.push(remote_session.clone());
                stats.sessions_added += 1;
                stats.revisions_added += remote_session.revisions.len();
                stats.attachments_added += remote_session.attachments.len();
            }
        }
    }

    if merged.practitioner.full_name.is_empty() && !remote.practitioner.full_name.is_empty() {
        merged.practitioner = remote.practitioner.clone();
    }

    merged.patients.sort_by(|a, b| a.id.cmp(&b.id));
    merged.sessions.sort_by(|a, b| a.id.cmp(&b.id));
    for session in &mut merged.sessions {
        session.revisions.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.device_id.cmp(&b.device_id))
                .then_with(|| a.id.cmp(&b.id))
        });
        session.attachments.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.hash.cmp(&b.hash))
        });
    }

    merged.validate()?;
    stats.conflicts = merged
        .sessions
        .iter()
        .filter(|session| session.has_conflict())
        .count();

    Ok((merged, stats))
}

fn remote_wins(
    local_updated_at: i64,
    remote_updated_at: i64,
    local_device: &str,
    remote_device: &str,
) -> bool {
    remote_updated_at > local_updated_at
        || (remote_updated_at == local_updated_at && remote_device > local_device)
}

fn import_media(
    archive: &mut ZipArchive<File>,
    entries: &HashMap<String, usize>,
    vault: &VaultData,
    manifest_hashes: &HashSet<&str>,
    media_dir: &Path,
) -> Result<(usize, u64), SyncError> {
    fs::create_dir_all(media_dir).map_err(|err| io_error(media_dir, err))?;
    private_dir(media_dir)?;

    let mut media_files = 0usize;
    let mut media_bytes = 0u64;

    for hash in referenced_hashes(vault) {
        if !manifest_hashes.contains(hash.as_str()) {
            continue;
        }

        for name in [format!("{hash}.enc"), format!("t_{hash}.enc")] {
            let zip_name = format!("media/{name}");
            let Some(&index) = entries.get(&zip_name) else {
                continue;
            };
            let bytes = read_entry(archive, index, MAX_MEDIA_BYTES, &zip_name)?;
            atomic_file::write_atomic(&media_dir.join(&name), &bytes)?;
            media_files += 1;
            media_bytes += bytes.len() as u64;
        }
    }

    Ok((media_files, media_bytes))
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
    if !matches!(manifest.kind.as_str(), "full" | "inc") {
        return Err(SyncError::InvalidPackage(format!(
            "tipo de paquete desconocido: {}",
            manifest.kind
        )));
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
    skip: Option<&HashSet<String>>,
) -> Result<BTreeMap<String, Vec<(String, PathBuf)>>, SyncError> {
    let mut included: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();

    for session in &vault.sessions {
        for attachment in &session.attachments {
            let hash = &attachment.hash;
            if included.contains_key(hash) {
                continue;
            }
            if skip.is_some_and(|hashes| hashes.contains(hash)) {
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
    use crate::vault::{MediaAttachment, NoteRevision, read_vault_file, write_vault};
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

    fn add_revision(
        vault: &mut VaultData,
        device_id: &str,
        created_at: i64,
        text: &str,
        parent_id: Option<String>,
    ) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let session = &mut vault.sessions[0];
        session.revisions.push(NoteRevision {
            id: id.clone(),
            parent_id,
            device_id: device_id.to_string(),
            created_at,
            text: text.to_string(),
            merged_from: None,
        });
        session.updated_at = created_at;
        id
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

    const DEVICE_A: &str = "00000000-0000-4000-8000-000000000001";
    const DEVICE_B: &str = "00000000-0000-4000-8000-000000000002";

    fn manifest_and_names(path: &Path) -> (Manifest, Vec<String>) {
        let mut archive = ZipArchive::new(File::open(path).expect("zip")).expect("abre");
        let mut names = Vec::new();
        for index in 0..archive.len() {
            names.push(archive.by_index(index).expect("entrada").name().to_string());
        }

        let manifest = {
            let mut entry = archive.by_name(MANIFEST_FILE).expect("manifiesto");
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).expect("lee");
            serde_json::from_slice::<Manifest>(&bytes).expect("parse")
        };

        (manifest, names)
    }

    #[test]
    fn exporta_directo_a_un_archivo_sin_temporal() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let keys = test_keys();
        let vault = sample_vault();
        let hash = vault.sessions[0].attachments[0].hash.clone();
        write_source(&vault, &keys, source.path());
        write_media(source.path(), &hash, Some(b"clinica"), Some(b"miniatura"));

        let zip = dest.path().join("directo.zip");
        let file = File::create(&zip).expect("archivo");
        let summary =
            export_full_to_file(&vault, &keys.dek, source.path(), file, 42).expect("exporta");

        assert_eq!(summary.kind, "full");
        assert_eq!(summary.media_count, 1);

        let target = tempfile::tempdir().expect("target");
        let (restored, _, restored_summary) =
            restore_package(&zip, target.path(), PASSWORD).expect("restaura");
        assert_eq!(restored, vault);
        assert_eq!(restored_summary.media_files, 2);
    }

    #[test]
    fn exporta_incremental_solo_los_medios_nuevos() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let keys = test_keys();
        let base = sample_vault();
        let mut vault = base.clone();
        vault.device_id = DEVICE_A.to_string();
        let hash_a = vault.sessions[0].attachments[0].hash.clone();

        write_source(&vault, &keys, source.path());
        write_media(source.path(), &hash_a, Some(b"clinica-a"), Some(b"thumb-a"));
        let full_zip = dest.path().join("full.zip");
        let full = export_full(&vault, &keys.dek, source.path(), &full_zip, 42).expect("full");
        assert_eq!(full.kind, "full");

        let hash_b = "b".repeat(64);
        vault.sessions[0]
            .attachments
            .push(MediaAttachment::new(hash_b.clone(), 2));
        vault.sessions[0].updated_at = 2;
        write_source(&vault, &keys, source.path());
        write_media(source.path(), &hash_b, Some(b"clinica-b"), Some(b"thumb-b"));

        let inc_zip = dest.path().join("inc.zip");
        let inc = export_incremental(&vault, &keys.dek, source.path(), &inc_zip, 43).expect("inc");
        assert_eq!(inc.kind, "inc");
        assert_eq!(inc.media_count, 1);

        let (manifest, names) = manifest_and_names(&inc_zip);
        assert_eq!(manifest.kind, "inc");
        assert_eq!(manifest.media.len(), 1);
        assert_eq!(manifest.media[0].hash, hash_b);
        assert!(names.contains(&"vault.enc".to_string()));
        assert!(!names.contains(&"key.enc".to_string()));
        assert!(!names.contains(&"recovery.enc".to_string()));
        assert!(names.contains(&format!("media/{hash_b}.enc")));
        assert!(!names.contains(&format!("media/{hash_a}.enc")));

        let target = tempfile::tempdir().expect("target");
        let target_vault = {
            let mut value = base;
            value.device_id = DEVICE_B.to_string();
            value
        };
        let (merged, summary) =
            merge_package(&inc_zip, target.path(), &target_vault, &keys.dek).expect("merge inc");

        assert_eq!(merged.sessions[0].attachments.len(), 2);
        assert_eq!(summary.attachments_added, 1);
        assert_eq!(summary.missing_media, 1, "falta la foto a en el destino");
    }

    #[test]
    fn el_merge_es_conmutativo_e_idempotente() {
        let base = sample_vault();
        let mut a = base.clone();
        a.device_id = DEVICE_A.to_string();
        let mut b = base.clone();
        b.device_id = DEVICE_B.to_string();

        let parent = a.sessions[0]
            .current_revision()
            .expect("revision base")
            .id
            .clone();
        add_revision(&mut b, DEVICE_B, 1_765_000_000_100, "B", Some(parent));
        b.sessions[0]
            .attachments
            .push(MediaAttachment::new("b".repeat(64), 2));
        b.sessions[0].attachments[0].body_zone = Some("Pectoral derecho (ant.)".to_string());

        let (ab, _) = merge_vaults(&a, &b).expect("merge A+B");
        let (ba, _) = merge_vaults(&b, &a).expect("merge B+A");
        // El `deviceId` resultante es el del dispositivo local; el contenido debe coincidir.
        let mut ab_cmp = ab.clone();
        ab_cmp.device_id = ba.device_id.clone();
        assert_eq!(ab_cmp, ba);

        let (ab2, _) = merge_vaults(&ab, &b).expect("merge idempotente");
        assert_eq!(ab, ab2);
        assert_eq!(ab.sessions[0].revisions.len(), 2);
        assert_eq!(ab.sessions[0].attachments.len(), 2);
        let base_hash = "a".repeat(64);
        assert_eq!(
            ab.sessions[0]
                .attachments
                .iter()
                .find(|attachment| attachment.hash == base_hash)
                .and_then(|attachment| attachment.body_zone.as_deref()),
            Some("Pectoral derecho (ant.)")
        );
    }

    #[test]
    fn el_lww_usa_el_device_id_mayor_en_empate() {
        let base = sample_vault();
        let mut a = base.clone();
        a.device_id = DEVICE_A.to_string();
        a.patients[0].full_name = "Paciente A".to_string();
        let mut b = base;
        b.device_id = DEVICE_B.to_string();
        b.patients[0].full_name = "Paciente B".to_string();

        let (ab, _) = merge_vaults(&a, &b).expect("A+B");
        let (ba, _) = merge_vaults(&b, &a).expect("B+A");

        assert_eq!(ab.patients[0].full_name, "Paciente B");
        assert_eq!(ba.patients[0].full_name, "Paciente B");
    }

    #[test]
    fn detecta_bifurcaciones_de_evolucion() {
        let base = sample_vault();
        let mut a = base.clone();
        a.device_id = DEVICE_A.to_string();
        let mut b = base.clone();
        b.device_id = DEVICE_B.to_string();
        let parent = a.sessions[0].revisions[0].id.clone();

        add_revision(
            &mut a,
            DEVICE_A,
            1_765_000_000_100,
            "A",
            Some(parent.clone()),
        );
        add_revision(&mut b, DEVICE_B, 1_765_000_000_101, "B", Some(parent));

        let (merged, stats) = merge_vaults(&a, &b).expect("merge");
        assert_eq!(stats.conflicts, 1);
        assert!(merged.sessions[0].has_conflict());
    }

    #[test]
    fn mergea_un_paquete_y_escribe_la_boveda() {
        let source_dir = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let target = tempfile::tempdir().expect("target");
        let keys = test_keys();
        let base = sample_vault();
        let mut source_vault = base.clone();
        source_vault.device_id = DEVICE_A.to_string();
        let parent = source_vault.sessions[0].revisions[0].id.clone();
        add_revision(
            &mut source_vault,
            DEVICE_A,
            1_765_000_000_100,
            "Nueva evolución",
            Some(parent),
        );
        let hash = source_vault.sessions[0].attachments[0].hash.clone();
        write_source(&source_vault, &keys, source_dir.path());
        write_media(
            source_dir.path(),
            &hash,
            Some(b"clinica"),
            Some(b"miniatura"),
        );

        let zip = dest.path().join("merge.zip");
        export_full(&source_vault, &keys.dek, source_dir.path(), &zip, 42).expect("exporta");

        let target_vault = {
            let mut value = base;
            value.device_id = DEVICE_B.to_string();
            value
        };
        let (merged, summary) =
            merge_package(&zip, target.path(), &target_vault, &keys.dek).expect("merge");

        assert_eq!(merged.sessions[0].revisions.len(), 2);
        assert_eq!(summary.revisions_added, 1);
        assert_eq!(summary.media_files, 2);
        assert_eq!(summary.missing_media, 0);
        assert_eq!(summary.conflicts, 0);
        assert_eq!(
            read_vault_file(&target.path().join(VAULT_FILE), &keys.dek).expect("en disco"),
            merged
        );
    }

    #[test]
    fn rechaza_un_paquete_de_otra_boveda_al_mergear() {
        let source = tempfile::tempdir().expect("source");
        let dest = tempfile::tempdir().expect("dest");
        let (zip, _, _) = exported_zip(&source, &dest);
        let other_keys = test_keys();
        let target = tempfile::tempdir().expect("target");
        let target_vault = sample_vault();

        let error = merge_package(&zip, target.path(), &target_vault, &other_keys.dek)
            .expect_err("otra bóveda");
        assert!(matches!(error, SyncError::ForeignVault));
        assert!(!target.path().join(VAULT_FILE).exists());
    }
}
