pub mod atomic_file;
pub mod crypto;
pub mod media;
pub mod sync;
pub mod vault;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_fs::{FilePath, FsExt, OpenOptions as FsOpenOptions};
use zeroize::Zeroizing;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;

use crate::crypto::{EncryptionKey, KdfConfig, VaultKeys, create_vault_keys, unwrap_with_password};
use crate::media::{MAX_INPUT_BYTES, MediaStore};
use crate::vault::{
    ClinicalSession, NewRevision, NewSession, Patient, PractitionerProfile, VaultData,
    add_photos_to_existing_patient, add_photos_to_new_session, read_vault_with_backup,
    recover_vault_keys, restore_vault_file, write_vault_file,
};

const KEY_FILE: &str = "key.enc";
const RECOVERY_FILE: &str = "recovery.enc";
const VAULT_FILE: &str = "vault.enc";

const MAX_CAPTURE_BASE64_BYTES: usize = 8 * 1024 * 1024;
const MAX_CAPTURE_DECODED_BYTES: usize = 6 * 1024 * 1024;

struct UnlockedVault {
    dek: Arc<EncryptionKey>,
    vault: VaultData,
    dir: PathBuf,
}

#[cfg(target_os = "android")]
struct SaveFileHandle<R: Runtime>(PluginHandle<R>);

fn save_file_plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("fichio-save")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle =
                    api.register_android_plugin("com.ecarbo.fichio_ve", "SaveFilePlugin")?;
                app.manage(SaveFileHandle(handle));
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = (app, api);
            }
            Ok(())
        })
        .build()
}

#[derive(Default)]
struct AppState {
    unlocked: Mutex<Option<UnlockedVault>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultSummary {
    device_id: String,
    patients: usize,
    sessions: usize,
    recovered_from_backup: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultStatus {
    exists: bool,
    unlocked: bool,
    summary: Option<VaultSummary>,
    /// `true` en Android y en builds de desarrollo de escritorio.
    can_create: bool,
    /// `true` solo en builds de desarrollo de escritorio: la excepción se muestra en la UI.
    dev_create: bool,
    android: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatedVault {
    phrase: String,
    summary: VaultSummary,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestoredVault {
    summary: VaultSummary,
    media_files: usize,
    media_bytes: u64,
    missing_media: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaInfo {
    hash: String,
    width: u32,
    height: u32,
    thumbnail_width: u32,
    thumbnail_height: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PatientSummary {
    id: String,
    code: String,
    full_name: String,
    external_id: Option<String>,
    tags: Vec<String>,
    updated_at: i64,
    sessions: usize,
    photos: usize,
    last_session_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentSummary {
    hash: String,
    label: Option<String>,
    created_at: i64,
    has_clinical: bool,
    has_thumbnail: bool,
    body_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhotoBodyZone {
    hash: String,
    body_zone: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RevisionSummary {
    id: String,
    parent_id: Option<String>,
    created_at: i64,
    text: String,
    is_current: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConflictSummary {
    parent_id: Option<String>,
    revision_ids: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionSummary {
    id: String,
    date: i64,
    updated_at: i64,
    deleted: bool,
    note: Option<String>,
    revisions: Vec<RevisionSummary>,
    conflicts: Vec<ConflictSummary>,
    attachments: Vec<AttachmentSummary>,
    conflict: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PatientDetail {
    patient: PatientSummary,
    sessions: Vec<SessionSummary>,
}

/// ADR 0008: la bóveda se crea en Android. Las builds de desarrollo pueden crear en escritorio
/// para iterar; una build de producción de escritorio no puede.
fn can_create_vault() -> bool {
    cfg!(target_os = "android") || cfg!(debug_assertions)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// En Android el costo completo de Argon2id es demasiado alto para gama media.
fn new_vault_kdf() -> KdfConfig {
    if cfg!(target_os = "android") {
        KdfConfig::mobile()
    } else {
        KdfConfig::default()
    }
}

struct VaultPaths {
    dir: PathBuf,
    key: PathBuf,
    recovery: PathBuf,
    vault: PathBuf,
}

fn vault_paths(app: &AppHandle) -> Result<VaultPaths, String> {
    let dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    set_private_dir(&dir)?;

    Ok(VaultPaths {
        key: dir.join(KEY_FILE),
        recovery: dir.join(RECOVERY_FILE),
        vault: dir.join(VAULT_FILE),
        dir,
    })
}

#[cfg(unix)]
fn set_private_dir(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|err| err.to_string())
}

#[cfg(not(unix))]
fn set_private_dir(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn summarize(vault: &VaultData, recovered_from_backup: bool) -> VaultSummary {
    VaultSummary {
        device_id: vault.device_id.clone(),
        patients: vault.patients.len(),
        sessions: vault.sessions.len(),
        recovered_from_backup,
    }
}

fn state_error() -> String {
    "el estado interno de la bóveda no está disponible".to_string()
}

fn locked_error() -> String {
    "la bóveda está bloqueada".to_string()
}

fn unlocked_snapshot(state: &State<'_, AppState>) -> Result<(Arc<EncryptionKey>, PathBuf), String> {
    let guard = state.unlocked.lock().map_err(|_| state_error())?;
    let unlocked = guard.as_ref().ok_or_else(locked_error)?;
    Ok((unlocked.dek.clone(), unlocked.dir.clone()))
}

fn unlocked_vault_snapshot(
    state: &State<'_, AppState>,
) -> Result<(Arc<EncryptionKey>, PathBuf, VaultData), String> {
    let guard = state.unlocked.lock().map_err(|_| state_error())?;
    let unlocked = guard.as_ref().ok_or_else(locked_error)?;
    Ok((
        unlocked.dek.clone(),
        unlocked.dir.clone(),
        unlocked.vault.clone(),
    ))
}

fn matches_patient(patient: &Patient, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }

    patient.full_name.to_lowercase().contains(needle)
        || patient.code.to_lowercase().contains(needle)
        || patient
            .external_id
            .as_deref()
            .map(|value| value.to_lowercase().contains(needle))
            .unwrap_or(false)
        || patient
            .tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(needle))
}

fn patient_summary(patient: &Patient, vault: &VaultData) -> PatientSummary {
    let sessions: Vec<&ClinicalSession> = vault
        .sessions
        .iter()
        .filter(|session| session.patient_id == patient.id)
        .collect();
    let photos = sessions
        .iter()
        .map(|session| session.attachments.len())
        .sum();
    let last_session_at = sessions.iter().map(|session| session.date).max();

    PatientSummary {
        id: patient.id.clone(),
        code: patient.code.clone(),
        full_name: patient.full_name.clone(),
        external_id: patient.external_id.clone(),
        tags: patient.tags.clone(),
        updated_at: patient.updated_at,
        sessions: sessions.len(),
        photos,
        last_session_at,
    }
}

/// La nota vigente es la revisión de mayor `(createdAt, deviceId)` (DATA-FORMAT §4).
fn current_note(session: &ClinicalSession) -> Option<String> {
    session
        .current_revision()
        .map(|revision| revision.text.clone())
}

fn ingest_loaded(bytes: &[u8], dek: &EncryptionKey, dir: &Path) -> Result<MediaInfo, String> {
    let media_dir = dir.join("media");
    fs::create_dir_all(&media_dir).map_err(|err| err.to_string())?;
    set_private_dir(&media_dir)?;

    let ingested = MediaStore::new(&media_dir, dek)
        .ingest(bytes)
        .map_err(|err| err.to_string())?;

    Ok(MediaInfo {
        hash: ingested.hash,
        width: ingested.width,
        height: ingested.height,
        thumbnail_width: ingested.thumbnail_width,
        thumbnail_height: ingested.thumbnail_height,
    })
}

#[tauri::command]
fn vault_status(app: AppHandle, state: State<'_, AppState>) -> Result<VaultStatus, String> {
    let paths = vault_paths(&app)?;
    let exists = paths.key.exists() && paths.vault.exists();

    let guard = state.unlocked.lock().map_err(|_| state_error())?;
    let summary = guard
        .as_ref()
        .map(|unlocked| summarize(&unlocked.vault, false));

    Ok(VaultStatus {
        exists,
        unlocked: guard.is_some(),
        summary,
        can_create: can_create_vault(),
        dev_create: cfg!(debug_assertions) && !cfg!(target_os = "android"),
        android: cfg!(target_os = "android"),
    })
}

#[tauri::command]
async fn create_vault(
    password: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CreatedVault, String> {
    if !can_create_vault() {
        return Err(
            "en escritorio la bóveda se crea en Android; restaurá un .zip exportado desde el teléfono"
                .to_string(),
        );
    }

    let paths = vault_paths(&app)?;
    if paths.key.exists() || paths.vault.exists() {
        return Err("ya existe una bóveda en este dispositivo".to_string());
    }

    let dir = paths.dir.clone();
    let key_path = paths.key;
    let recovery_path = paths.recovery;
    let vault_path = paths.vault;
    let password = Zeroizing::new(password);

    let result =
        tauri::async_runtime::spawn_blocking(move || -> Result<(VaultKeys, VaultData), String> {
            let keys = create_vault_keys(password.as_str(), new_vault_kdf())
                .map_err(|err| err.to_string())?;

            let vault = VaultData::new(PractitionerProfile {
                full_name: String::new(),
                specialty: String::new(),
                license_number: String::new(),
            });

            atomic_file::write_atomic(&key_path, &keys.key_file).map_err(|err| err.to_string())?;
            atomic_file::write_atomic(&recovery_path, &keys.recovery_file)
                .map_err(|err| err.to_string())?;
            write_vault_file(&vault_path, &keys.dek, &vault).map_err(|err| err.to_string())?;

            Ok((keys, vault))
        })
        .await
        .map_err(|err| err.to_string())?;

    let (keys, vault) = result?;
    let summary = summarize(&vault, false);
    let phrase = keys.phrase.to_string();

    *state.unlocked.lock().map_err(|_| state_error())? = Some(UnlockedVault {
        dek: Arc::new(keys.dek),
        vault,
        dir,
    });

    Ok(CreatedVault { phrase, summary })
}

#[tauri::command]
async fn unlock_vault(
    password: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<VaultSummary, String> {
    let paths = vault_paths(&app)?;
    if !paths.key.exists() || !paths.vault.exists() {
        return Err("no hay una bóveda para abrir".to_string());
    }

    let dir = paths.dir.clone();
    let password = Zeroizing::new(password);

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(EncryptionKey, VaultData, bool), String> {
            let key_file = fs::read(&paths.key).map_err(|err| err.to_string())?;
            let dek = unwrap_with_password(&key_file, password.as_str())
                .map_err(|err| err.to_string())?;

            let recovered =
                read_vault_with_backup(&paths.vault, &dek).map_err(|err| err.to_string())?;
            let recovered_from_backup = recovered.backup.is_some();

            if recovered_from_backup {
                restore_vault_file(&paths.vault, &dek, &recovered.vault)
                    .map_err(|err| err.to_string())?;
            }

            Ok((dek, recovered.vault, recovered_from_backup))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (dek, vault, recovered_from_backup) = result?;
    let summary = summarize(&vault, recovered_from_backup);

    *state.unlocked.lock().map_err(|_| state_error())? = Some(UnlockedVault {
        dek: Arc::new(dek),
        vault,
        dir,
    });

    Ok(summary)
}

#[tauri::command]
fn lock_vault(state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
    *guard = None;
    Ok(())
}

/// Lista inglesa de BIP-39 para el autocompletado de la recuperación.
#[tauri::command]
fn bip39_wordlist() -> Vec<&'static str> {
    bip39::Language::English.word_list().to_vec()
}

/// Recupera la DEK con la frase, valida la bóveda y reescribe `key.enc` con la contraseña nueva.
///
/// No toca `recovery.enc`: la misma frase sigue siendo válida. La contraseña anterior deja de
/// funcionar en cuanto el nuevo `key.enc` se escribe atómicamente.
#[tauri::command]
async fn recover_vault(
    phrase: String,
    new_password: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<VaultSummary, String> {
    let paths = vault_paths(&app)?;
    if !paths.recovery.exists() || !paths.vault.exists() {
        return Err("no hay una bóveda para recuperar".to_string());
    }

    let dir = paths.dir.clone();
    let key_path = paths.key;
    let recovery_path = paths.recovery;
    let vault_path = paths.vault;
    let phrase = Zeroizing::new(phrase);
    let new_password = Zeroizing::new(new_password);

    let result = tauri::async_runtime::spawn_blocking(move || {
        recover_vault_keys(
            &key_path,
            &recovery_path,
            &vault_path,
            phrase.as_str(),
            new_password.as_str(),
            new_vault_kdf(),
        )
        .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?;

    let recovered = result?;
    let summary = summarize(&recovered.vault, recovered.recovered_from_backup);

    *state.unlocked.lock().map_err(|_| state_error())? = Some(UnlockedVault {
        dek: Arc::new(recovered.dek),
        vault: recovered.vault,
        dir,
    });

    Ok(summary)
}

#[tauri::command]
async fn ingest_file(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<MediaInfo, String> {
    let (dek, dir) = unlocked_snapshot(&state)?;

    tauri::async_runtime::spawn_blocking(move || -> Result<MediaInfo, String> {
        // En Android el selector devuelve `content://...`, no una ruta del filesystem. El plugin
        // oficial de fs resuelve ambos casos sin dejar temporales en claro.
        let file_path = FilePath::from_str(&path).map_err(|_| "ruta inválida".to_string())?;
        let mut options = FsOpenOptions::new();
        options.read(true);

        let mut file = app
            .fs()
            .open(file_path, options)
            .map_err(|err| format!("no se pudo abrir la imagen: {err}"))?;

        let length = file
            .metadata()
            .map_err(|err| format!("no se pudo leer la imagen: {err}"))?
            .len();
        if length > MAX_INPUT_BYTES as u64 {
            return Err("la imagen supera el límite de 40 MB".to_string());
        }

        // El archivo se lee, se procesa y se descarta; la ruta no se persiste.
        let mut bytes = Vec::with_capacity(length as usize);
        file.read_to_end(&mut bytes)
            .map_err(|err| format!("no se pudo leer la imagen: {err}"))?;
        let bytes = Zeroizing::new(bytes);
        ingest_loaded(&bytes, &dek, &dir)
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Bytes crudos por IPC. Tauri no soporta `InvokeBody::Raw` en Android: allí el camino es
/// `ingest_file` con el selector nativo. Ver el aviso en `SKILL.md` §3.
#[tauri::command]
async fn ingest_photo(
    request: tauri::ipc::Request<'_>,
    state: State<'_, AppState>,
) -> Result<MediaInfo, String> {
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => Zeroizing::new(bytes.clone()),
        _ => {
            return Err(
                "se esperaban bytes binarios; en Android usá el selector nativo".to_string(),
            );
        }
    };

    let (dek, dir) = unlocked_snapshot(&state)?;

    tauri::async_runtime::spawn_blocking(move || ingest_loaded(&bytes, &dek, &dir))
        .await
        .map_err(|err| err.to_string())?
}

/// Ingesta una captura Android que llega como base64 acotado (ADR 0013).
///
/// La imagen ya viene reducida a 2048 px en el WebView. El límite se valida antes de decodificar
/// y otra vez sobre los bytes decodificados.
#[tauri::command]
async fn ingest_capture_base64(
    data: String,
    state: State<'_, AppState>,
) -> Result<MediaInfo, String> {
    let bytes = decode_capture_base64(&data)?;
    let (dek, dir) = unlocked_snapshot(&state)?;

    tauri::async_runtime::spawn_blocking(move || ingest_loaded(&bytes, &dek, &dir))
        .await
        .map_err(|err| err.to_string())?
}

fn decode_capture_base64(data: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    if data.len() > MAX_CAPTURE_BASE64_BYTES {
        return Err("la captura supera el tamaño máximo permitido".to_string());
    }

    let bytes = BASE64_STANDARD
        .decode(data.as_bytes())
        .map_err(|_| "la captura no es base64 válido".to_string())?;

    if bytes.len() > MAX_CAPTURE_DECODED_BYTES {
        return Err("la captura decodificada supera el tamaño máximo permitido".to_string());
    }

    Ok(Zeroizing::new(bytes))
}

#[tauri::command]
fn read_thumbnail(
    hash: String,
    state: State<'_, AppState>,
) -> Result<tauri::ipc::Response, String> {
    let (dek, dir) = unlocked_snapshot(&state)?;
    let media_dir = dir.join("media");

    let bytes = MediaStore::new(&media_dir, &dek)
        .read_thumbnail(&hash)
        .map_err(|err| err.to_string())?;

    Ok(tauri::ipc::Response::new(bytes.to_vec()))
}

/// Devuelve la foto clínica descifrada y verificada contra su hash.
#[tauri::command]
fn read_clinical(hash: String, state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let (dek, dir) = unlocked_snapshot(&state)?;
    let media_dir = dir.join("media");

    let bytes = MediaStore::new(&media_dir, &dek)
        .read_clinical(&hash)
        .map_err(|err| err.to_string())?;

    Ok(tauri::ipc::Response::new(bytes.to_vec()))
}

/// Directorio de pacientes, filtrado por nombre, código, ID externo o etiqueta.
#[tauri::command]
fn list_patients(
    query: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<PatientSummary>, String> {
    let (_, _, vault) = unlocked_vault_snapshot(&state)?;
    let needle = query.unwrap_or_default().trim().to_lowercase();

    let mut patients: Vec<PatientSummary> = vault
        .patients
        .iter()
        .filter(|patient| matches_patient(patient, &needle))
        .map(|patient| patient_summary(patient, &vault))
        .collect();

    patients.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.full_name.to_lowercase().cmp(&b.full_name.to_lowercase()))
    });

    Ok(patients)
}

/// Expediente mínimo: datos del paciente y sesiones con sus adjuntos.
#[tauri::command]
fn build_patient_detail(
    vault: &VaultData,
    dek: &EncryptionKey,
    dir: &Path,
    patient_id: &str,
    include_archived: bool,
) -> Result<PatientDetail, String> {
    let patient = vault
        .patients
        .iter()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| "paciente no encontrado".to_string())?;

    let media_dir = dir.join("media");
    let media = MediaStore::new(&media_dir, dek);

    let mut sessions: Vec<&ClinicalSession> = vault
        .sessions
        .iter()
        .filter(|session| {
            session.patient_id == patient_id && (include_archived || !session.deleted)
        })
        .collect();
    sessions.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });

    let mut summaries = Vec::with_capacity(sessions.len());
    for session in sessions {
        let mut attachments = Vec::with_capacity(session.attachments.len());
        for attachment in &session.attachments {
            attachments.push(AttachmentSummary {
                hash: attachment.hash.clone(),
                label: attachment.label.clone(),
                created_at: attachment.created_at,
                has_clinical: media
                    .has_clinical(&attachment.hash)
                    .map_err(|err| err.to_string())?,
                has_thumbnail: media
                    .has_thumbnail(&attachment.hash)
                    .map_err(|err| err.to_string())?,
                body_zone: attachment.body_zone.clone(),
            });
        }

        let current_id = session
            .current_revision()
            .map(|revision| revision.id.as_str());
        let mut revisions: Vec<_> = session.revisions.iter().collect();
        revisions.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.device_id.cmp(&b.device_id))
        });
        let revisions = revisions
            .into_iter()
            .map(|revision| RevisionSummary {
                id: revision.id.clone(),
                parent_id: revision.parent_id.clone(),
                created_at: revision.created_at,
                text: revision.text.clone(),
                is_current: Some(revision.id.as_str()) == current_id,
            })
            .collect();

        let conflicts = session
            .conflicts()
            .into_iter()
            .map(|group| ConflictSummary {
                parent_id: group[0].parent_id.clone(),
                revision_ids: group.iter().map(|revision| revision.id.clone()).collect(),
            })
            .collect::<Vec<_>>();

        summaries.push(SessionSummary {
            id: session.id.clone(),
            date: session.date,
            updated_at: session.updated_at,
            deleted: session.deleted,
            note: current_note(session),
            revisions,
            conflicts,
            attachments,
            conflict: session.has_conflict(),
        });
    }

    Ok(PatientDetail {
        patient: patient_summary(patient, vault),
        sessions: summaries,
    })
}

#[tauri::command]
fn get_patient(
    patient_id: String,
    include_archived: bool,
    state: State<'_, AppState>,
) -> Result<PatientDetail, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    build_patient_detail(&vault, &dek, &dir, &patient_id, include_archived)
}

/// Perfil único del profesional; encabeza los informes PDF y Markdown.
#[tauri::command]
fn get_practitioner_profile(state: State<'_, AppState>) -> Result<PractitionerProfile, String> {
    let (_, _, vault) = unlocked_vault_snapshot(&state)?;
    Ok(vault.practitioner)
}

#[tauri::command]
async fn update_practitioner_profile(
    full_name: String,
    specialty: String,
    license_number: String,
    state: State<'_, AppState>,
) -> Result<PractitionerProfile, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, PractitionerProfile), String> {
            let next =
                crate::vault::update_profile(&vault, &full_name, &specialty, &license_number)
                    .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            let profile = next.practitioner.clone();
            Ok((next, profile))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, profile) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(profile)
}

/// Abre el selector nativo de Android y copia el zip al documento elegido.
#[cfg(target_os = "android")]
fn save_android_export(app: &AppHandle, source: &Path, file_name: &str) -> Result<(), String> {
    let handle = app.state::<SaveFileHandle<tauri::Wry>>();
    handle
        .0
        .run_mobile_plugin::<serde_json::Value>(
            "saveFile",
            serde_json::json!({
                "sourcePath": source.to_string_lossy(),
                "fileName": file_name,
            }),
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// Exporta un paquete `.zip`.
///
/// En escritorio se recibe una ruta elegida con el selector. En Android, si no hay ruta, se genera
/// un zip en la caché de la app y un plugin nativo lo copia al documento elegido dentro del
/// callback del selector, donde el permiso temporal del proveedor todavía está vigente.
#[tauri::command]
async fn export_vault_zip(
    path: Option<String>,
    kind: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::sync::ExportSummary, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;

    tauri::async_runtime::spawn_blocking(move || {
        let now = now_ms();

        if let Some(path) = path.filter(|value| !value.trim().is_empty()) {
            let content_uri = path.starts_with("content://");

            if content_uri {
                let file_path = FilePath::from_str(&path)
                    .map_err(|_| "ruta de exportación inválida".to_string())?;
                let mut options = FsOpenOptions::new();
                options.write(true).create(true).truncate(true);
                let file = app
                    .fs()
                    .open(file_path, options)
                    .map_err(|err| format!("no se pudo abrir el destino: {err}"))?;

                let result = match kind.as_str() {
                    "full" => crate::sync::export_full_to_file(&vault, &dek, &dir, file, now),
                    "inc" => crate::sync::export_incremental_to_file(&vault, &dek, &dir, file, now),
                    _ => return Err("tipo de exportación inválido".to_string()),
                };
                return result.map_err(|err| err.to_string());
            }

            let result = match kind.as_str() {
                "full" => crate::sync::export_full(&vault, &dek, &dir, Path::new(&path), now),
                "inc" => crate::sync::export_incremental(&vault, &dek, &dir, Path::new(&path), now),
                _ => return Err("tipo de exportación inválido".to_string()),
            };
            return result.map_err(|err| err.to_string());
        }

        #[cfg(target_os = "android")]
        {
            let cache_dir = app.path().app_cache_dir().map_err(|err| err.to_string())?;
            fs::create_dir_all(&cache_dir).map_err(|err| err.to_string())?;
            let file_name = format!("fichio-ve-{kind}-{now}.zip");
            let temp = cache_dir.join(&file_name);

            let result = match kind.as_str() {
                "full" => crate::sync::export_full(&vault, &dek, &dir, &temp, now),
                "inc" => crate::sync::export_incremental(&vault, &dek, &dir, &temp, now),
                _ => return Err("tipo de exportación inválido".to_string()),
            };

            let summary = match result {
                Ok(summary) => summary,
                Err(err) => {
                    let _ = fs::remove_file(&temp);
                    return Err(err.to_string());
                }
            };

            if let Err(err) = save_android_export(&app, &temp, &file_name) {
                let _ = fs::remove_file(&temp);
                return Err(err);
            }

            let _ = fs::remove_file(&temp);
            return Ok(summary);
        }

        #[cfg(not(target_os = "android"))]
        Err("destino de exportación requerido".to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Importa un paquete `.zip` sobre la bóveda abierta y aplica el merge.
#[tauri::command]
async fn merge_vault_zip(
    path: String,
    state: State<'_, AppState>,
) -> Result<crate::sync::MergeSummary, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, crate::sync::MergeSummary), String> {
            crate::sync::merge_package(Path::new(&path), &dir, &vault, &dek)
                .map_err(|err| err.to_string())
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (merged, summary) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = merged;
        }
    }

    Ok(summary)
}

/// Restaura un paquete `.zip` completo en un equipo sin bóveda y lo deja desbloqueado.
#[tauri::command]
async fn restore_vault_zip(
    path: String,
    password: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RestoredVault, String> {
    {
        let guard = state.unlocked.lock().map_err(|_| state_error())?;
        if guard.is_some() {
            return Err("la bóveda ya está abierta".to_string());
        }
    }

    let paths = vault_paths(&app)?;
    let dir = paths.dir.clone();
    let password = Zeroizing::new(password);

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, EncryptionKey, crate::sync::RestoreSummary), String> {
            crate::sync::restore_package(Path::new(&path), &dir, password.as_str())
                .map_err(|err| err.to_string())
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, dek, restored) = result?;
    let summary = summarize(&vault, false);

    *state.unlocked.lock().map_err(|_| state_error())? = Some(UnlockedVault {
        dek: Arc::new(dek),
        vault,
        dir: paths.dir,
    });

    Ok(RestoredVault {
        summary,
        media_files: restored.media_files,
        media_bytes: restored.media_bytes,
        missing_media: restored.missing_media,
    })
}

/// Crea un paciente o una sesión nueva con las fotos ya ingeridas, y guarda `vault.enc`.
#[tauri::command]
async fn save_photos_to_session(
    hashes: Vec<String>,
    patient_id: Option<String>,
    patient_name: String,
    patient_code: String,
    state: State<'_, AppState>,
) -> Result<NewSession, String> {
    if hashes.is_empty() {
        return Err("no hay fotos para guardar".to_string());
    }

    let (dek, dir, vault) = {
        let guard = state.unlocked.lock().map_err(|_| state_error())?;
        let unlocked = guard.as_ref().ok_or_else(locked_error)?;
        (
            unlocked.dek.clone(),
            unlocked.dir.clone(),
            unlocked.vault.clone(),
        )
    };

    let result =
        tauri::async_runtime::spawn_blocking(move || -> Result<(VaultData, NewSession), String> {
            let media_dir = dir.join("media");
            let media = MediaStore::new(&media_dir, &dek);
            for hash in &hashes {
                if !media.has_clinical(hash).map_err(|err| err.to_string())?
                    || !media.has_thumbnail(hash).map_err(|err| err.to_string())?
                {
                    return Err(format!(
                        "la foto {hash} no está completa en este dispositivo"
                    ));
                }
            }

            let (next, saved) = {
                let now = now_ms();
                match patient_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                {
                    Some(patient_id) => {
                        add_photos_to_existing_patient(&vault, &hashes, patient_id, now)
                    }
                    None => add_photos_to_new_session(
                        &vault,
                        &hashes,
                        &patient_name,
                        &patient_code,
                        now,
                    ),
                }
                .map_err(|err| err.to_string())?
            };

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            Ok((next, saved))
        })
        .await
        .map_err(|err| err.to_string())?;

    let (vault, saved) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(saved)
}

/// Agrega una revisión inmutable a una sesión. Nunca edita ni borra las anteriores.
#[tauri::command]
async fn add_note_revision(
    session_id: String,
    text: String,
    state: State<'_, AppState>,
) -> Result<NewRevision, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    let device_id = vault.device_id.clone();
    let text = Zeroizing::new(text);

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, NewRevision), String> {
            let (next, saved) = crate::vault::add_note_revision(
                &vault,
                &session_id,
                text.as_str(),
                &device_id,
                now_ms(),
            )
            .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            Ok((next, saved))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, saved) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(saved)
}

/// Resuelve un conflicto eligiendo una revisión y agregando una revisión de merge.
#[tauri::command]
async fn resolve_note_conflict(
    session_id: String,
    chosen_revision_id: String,
    state: State<'_, AppState>,
) -> Result<NewRevision, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    let device_id = vault.device_id.clone();

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, NewRevision), String> {
            let (next, saved) = crate::vault::resolve_note_conflict(
                &vault,
                &session_id,
                &chosen_revision_id,
                &device_id,
                now_ms(),
            )
            .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            Ok((next, saved))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, saved) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(saved)
}

/// Agrega una o más fotos ya ingeridas a una sesión existente.
#[tauri::command]
async fn add_photos_to_session(
    session_id: String,
    hashes: Vec<String>,
    include_archived: bool,
    state: State<'_, AppState>,
) -> Result<PatientDetail, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    let patient_id = vault
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .map(|session| session.patient_id.clone())
        .ok_or_else(|| "sesión no encontrada".to_string())?;

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, PatientDetail), String> {
            let media_dir = dir.join("media");
            let media = MediaStore::new(&media_dir, &dek);
            for hash in &hashes {
                if !media.has_clinical(hash).map_err(|err| err.to_string())?
                    || !media.has_thumbnail(hash).map_err(|err| err.to_string())?
                {
                    return Err(format!(
                        "la foto {hash} no está completa en este dispositivo"
                    ));
                }
            }

            let next = crate::vault::add_photos_to_session(&vault, &session_id, &hashes, now_ms())
                .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            let detail = build_patient_detail(&next, &dek, &dir, &patient_id, include_archived)?;

            Ok((next, detail))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, detail) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(detail)
}

/// Asigna o quita la zona corporal de una o varias fotos de una sesión.
#[tauri::command]
async fn set_photo_body_zones(
    session_id: String,
    zones: Vec<PhotoBodyZone>,
    include_archived: bool,
    state: State<'_, AppState>,
) -> Result<PatientDetail, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    let patient_id = vault
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .map(|session| session.patient_id.clone())
        .ok_or_else(|| "sesión no encontrada".to_string())?;

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, PatientDetail), String> {
            let entries: Vec<(String, Option<String>)> = zones
                .into_iter()
                .map(|zone| (zone.hash, zone.body_zone))
                .collect();

            let next = crate::vault::set_photo_body_zones(&vault, &session_id, &entries, now_ms())
                .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            let detail = build_patient_detail(&next, &dek, &dir, &patient_id, include_archived)?;

            Ok((next, detail))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, detail) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(detail)
}

/// Archiva o desarchiva una sesión sin destruir revisiones ni adjuntos.
#[tauri::command]
async fn set_session_archived(
    session_id: String,
    archived: bool,
    include_archived: bool,
    state: State<'_, AppState>,
) -> Result<PatientDetail, String> {
    let (dek, dir, vault) = unlocked_vault_snapshot(&state)?;
    let patient_id = vault
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .map(|session| session.patient_id.clone())
        .ok_or_else(|| "sesión no encontrada".to_string())?;

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(VaultData, PatientDetail), String> {
            let next = crate::vault::set_session_archived(&vault, &session_id, archived, now_ms())
                .map_err(|err| err.to_string())?;

            write_vault_file(&dir.join("vault.enc"), &dek, &next).map_err(|err| err.to_string())?;

            let detail = build_patient_detail(&next, &dek, &dir, &patient_id, include_archived)?;

            Ok((next, detail))
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    let (vault, detail) = result?;
    {
        let mut guard = state.unlocked.lock().map_err(|_| state_error())?;
        if let Some(unlocked) = guard.as_mut() {
            unlocked.vault = vault;
        }
    }

    Ok(detail)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .plugin(save_file_plugin())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            vault_status,
            create_vault,
            unlock_vault,
            lock_vault,
            recover_vault,
            export_vault_zip,
            restore_vault_zip,
            merge_vault_zip,
            bip39_wordlist,
            list_patients,
            get_patient,
            get_practitioner_profile,
            update_practitioner_profile,
            ingest_file,
            ingest_photo,
            ingest_capture_base64,
            read_thumbnail,
            read_clinical,
            save_photos_to_session,
            add_note_revision,
            resolve_note_conflict,
            set_session_archived,
            add_photos_to_session,
            set_photo_body_zones
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::model::test_support::sample_vault;

    #[test]
    fn decodifica_una_captura_base64_valida() {
        let encoded = BASE64_STANDARD.encode(b"captura");
        let bytes = decode_capture_base64(&encoded).expect("decodifica");
        assert_eq!(&*bytes, b"captura");
    }

    #[test]
    fn rechaza_una_captura_que_no_es_base64() {
        assert!(decode_capture_base64("no es base64").is_err());
    }

    #[test]
    fn rechaza_una_captura_demasiado_grande() {
        let encoded = "a".repeat(MAX_CAPTURE_BASE64_BYTES + 1);
        assert!(decode_capture_base64(&encoded).is_err());
    }

    #[test]
    fn el_resumen_del_paciente_cuenta_sesiones_y_fotos() {
        let vault = sample_vault();
        let summary = patient_summary(&vault.patients[0], &vault);

        assert_eq!(summary.sessions, 1);
        assert_eq!(summary.photos, 1);
        assert_eq!(summary.last_session_at, Some(1_765_000_000_000));
        assert_eq!(summary.code, "PAC-0001");
    }

    #[test]
    fn la_busqueda_encuentra_nombre_codigo_id_y_etiqueta() {
        let vault = sample_vault();
        let patient = &vault.patients[0];

        for needle in ["ana", "pac-0001", "dni", "control", "seguimiento"] {
            assert!(
                matches_patient(patient, needle),
                "debería encontrar {needle}"
            );
        }
        assert!(!matches_patient(patient, "no-existe"));
    }

    #[test]
    fn el_detalle_expone_todas_las_revisiones_y_marca_la_vigente() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = EncryptionKey::from_bytes([0x42; 32]);
        let mut vault = sample_vault();
        let original = vault.sessions[0].revisions[0].clone();

        let mut nueva = original.clone();
        nueva.id = uuid::Uuid::new_v4().to_string();
        nueva.parent_id = Some(original.id.clone());
        nueva.created_at += 100;
        nueva.text = "Revisión nueva".to_string();
        vault.sessions[0].revisions.push(nueva);

        let patient_id = vault.patients[0].id.clone();
        let detail =
            build_patient_detail(&vault, &dek, dir.path(), &patient_id, false).expect("detalle");
        let session = &detail.sessions[0];

        assert_eq!(session.revisions.len(), 2);
        assert_eq!(
            session
                .revisions
                .iter()
                .filter(|revision| revision.is_current)
                .count(),
            1
        );
        assert_eq!(session.revisions[0].text, original.text);
        assert_eq!(session.revisions[1].text, "Revisión nueva");
        assert!(session.revisions[1].is_current);
        assert!(!session.conflict);
        assert_eq!(session.note.as_deref(), Some("Revisión nueva"));
    }

    #[test]
    fn el_detalle_marca_una_sesion_con_bifurcacion() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = EncryptionKey::from_bytes([0x42; 32]);
        let mut vault = sample_vault();
        let base = vault.sessions[0].revisions[0].clone();

        let mut first = base.clone();
        first.id = uuid::Uuid::new_v4().to_string();
        first.parent_id = Some(base.id.clone());
        first.created_at += 1;
        first.text = "Rama A".to_string();

        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        second.created_at += 1;
        second.text = "Rama B".to_string();

        vault.sessions[0].revisions.push(first);
        vault.sessions[0].revisions.push(second);

        let patient_id = vault.patients[0].id.clone();
        let detail =
            build_patient_detail(&vault, &dek, dir.path(), &patient_id, false).expect("detalle");
        assert!(detail.sessions[0].conflict);
        assert_eq!(detail.sessions[0].conflicts.len(), 1);
        assert_eq!(detail.sessions[0].conflicts[0].revision_ids.len(), 2);
    }

    #[test]
    fn el_detalle_filtra_las_sesiones_archivadas() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dek = EncryptionKey::from_bytes([0x42; 32]);
        let mut vault = sample_vault();
        vault.sessions[0].deleted = true;
        let patient_id = vault.patients[0].id.clone();

        let activas =
            build_patient_detail(&vault, &dek, dir.path(), &patient_id, false).expect("activas");
        assert!(activas.sessions.is_empty());

        let todas =
            build_patient_detail(&vault, &dek, dir.path(), &patient_id, true).expect("todas");
        assert_eq!(todas.sessions.len(), 1);
        assert!(todas.sessions[0].deleted);
    }

    #[test]
    fn la_nota_vigente_es_la_de_mayor_created_at() {
        let vault = sample_vault();
        let mut session = vault.sessions[0].clone();
        let original = current_note(&session).expect("nota original");

        let mut revision = session.revisions[0].clone();
        revision.id = uuid::Uuid::new_v4().to_string();
        revision.created_at += 1;
        revision.text = "Revisión más reciente".to_string();
        session.revisions.push(revision);

        let vigente = current_note(&session).expect("nota vigente");
        assert_ne!(vigente, original);
        assert_eq!(vigente, "Revisión más reciente");
    }
}
