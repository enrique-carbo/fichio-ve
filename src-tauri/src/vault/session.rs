//! Creación de paciente y sesión para una foto ya ingerida.
//!
//! La función no toca el disco: recibe una bóveda, devuelve una **copia nueva** válida o un
//! error. Si algo falla, la bóveda original queda intacta.

use std::collections::HashSet;
use std::fmt;

use serde::Serialize;
use uuid::Uuid;

use super::model::{
    ClinicalSession, MediaAttachment, NoteRevision, Patient, ValidationError, VaultData,
    revision_group_is_resolved,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NewSession {
    pub patient_id: String,
    pub session_id: String,
    pub patient_name: String,
    pub patient_code: String,
    pub patients: usize,
    pub sessions: usize,
}

/// Crea un paciente y una sesión con todas las fotos indicadas.
pub fn add_photos_to_new_session(
    vault: &VaultData,
    hashes: &[String],
    patient_name: &str,
    patient_code: &str,
    now: i64,
) -> Result<(VaultData, NewSession), SessionError> {
    let full_name = patient_name.trim();
    if full_name.is_empty() {
        return Err(SessionError::EmptyName);
    }

    let attachments = attachments_from_hashes(hashes, now)?;

    let requested_code = patient_code.trim();
    let mut next = vault.clone();
    let code = if requested_code.is_empty() {
        next_patient_code(&next)
    } else {
        if next
            .patients
            .iter()
            .any(|patient| patient.code == requested_code)
        {
            return Err(SessionError::DuplicateCode(requested_code.to_string()));
        }
        requested_code.to_string()
    };

    let patient_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();

    next.patients.push(Patient {
        id: patient_id.clone(),
        code: code.clone(),
        external_id: None,
        full_name: full_name.to_string(),
        tags: Vec::new(),
        meta: None,
        updated_at: now,
        deleted: false,
    });

    next.sessions.push(ClinicalSession {
        id: session_id.clone(),
        patient_id: patient_id.clone(),
        date: now,
        revisions: Vec::new(),
        attachments,
        meta: None,
        updated_at: now,
        deleted: false,
    });

    next.validate()?;

    let info = NewSession {
        patient_id,
        session_id,
        patient_name: full_name.to_string(),
        patient_code: code,
        patients: next.patients.len(),
        sessions: next.sessions.len(),
    };

    Ok((next, info))
}

/// Crea una sesión nueva para un paciente existente con todas las fotos indicadas.
pub fn add_photos_to_existing_patient(
    vault: &VaultData,
    hashes: &[String],
    patient_id: &str,
    now: i64,
) -> Result<(VaultData, NewSession), SessionError> {
    let attachments = attachments_from_hashes(hashes, now)?;
    let mut next = vault.clone();

    let (patient_name, patient_code) = {
        let patient = next
            .patients
            .iter_mut()
            .find(|patient| patient.id == patient_id)
            .ok_or_else(|| SessionError::PatientNotFound(patient_id.to_string()))?;
        patient.updated_at = now;
        (patient.full_name.clone(), patient.code.clone())
    };

    let session_id = Uuid::new_v4().to_string();
    next.sessions.push(ClinicalSession {
        id: session_id.clone(),
        patient_id: patient_id.to_string(),
        date: now,
        revisions: Vec::new(),
        attachments,
        meta: None,
        updated_at: now,
        deleted: false,
    });

    next.validate()?;

    let info = NewSession {
        patient_id: patient_id.to_string(),
        session_id,
        patient_name,
        patient_code,
        patients: next.patients.len(),
        sessions: next.sessions.len(),
    };

    Ok((next, info))
}

/// Compatibilidad con el camino de una sola foto.
pub fn add_photo_to_new_session(
    vault: &VaultData,
    hash: String,
    patient_name: &str,
    patient_code: &str,
    now: i64,
) -> Result<(VaultData, NewSession), SessionError> {
    add_photos_to_new_session(vault, &[hash], patient_name, patient_code, now)
}

/// Compatibilidad con el camino de una sola foto hacia un paciente existente.
pub fn add_photo_to_existing_patient(
    vault: &VaultData,
    hash: String,
    patient_id: &str,
    now: i64,
) -> Result<(VaultData, NewSession), SessionError> {
    add_photos_to_existing_patient(vault, &[hash], patient_id, now)
}

/// Deduplica por hash y rechaza una lista vacía.
fn attachments_from_hashes(
    hashes: &[String],
    now: i64,
) -> Result<Vec<MediaAttachment>, SessionError> {
    let mut seen = HashSet::new();
    let mut attachments = Vec::new();

    for hash in hashes {
        if seen.insert(hash.clone()) {
            attachments.push(MediaAttachment::new(hash.clone(), now));
        }
    }

    if attachments.is_empty() {
        return Err(SessionError::NoPhotos);
    }

    Ok(attachments)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NewRevision {
    pub patient_id: String,
    pub session_id: String,
    pub revision_id: String,
}

pub fn add_note_revision(
    vault: &VaultData,
    session_id: &str,
    text: &str,
    device_id: &str,
    now: i64,
) -> Result<(VaultData, NewRevision), SessionError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(SessionError::EmptyNote);
    }

    let mut next = vault.clone();
    let session_index = next
        .sessions
        .iter()
        .position(|session| session.id == session_id)
        .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

    let parent_id = next.sessions[session_index]
        .current_revision()
        .map(|revision| revision.id.clone());
    let revision_id = Uuid::new_v4().to_string();

    let session = &mut next.sessions[session_index];
    session.revisions.push(NoteRevision {
        id: revision_id.clone(),
        parent_id,
        device_id: device_id.to_string(),
        created_at: now,
        text: trimmed.to_string(),
        merged_from: None,
    });
    session.updated_at = now;
    let patient_id = session.patient_id.clone();

    let patient = next
        .patients
        .iter_mut()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| SessionError::PatientNotFound(patient_id.clone()))?;
    patient.updated_at = now;

    next.validate()?;

    Ok((
        next,
        NewRevision {
            patient_id,
            session_id: session_id.to_string(),
            revision_id,
        },
    ))
}

pub fn resolve_note_conflict(
    vault: &VaultData,
    session_id: &str,
    chosen_revision_id: &str,
    device_id: &str,
    now: i64,
) -> Result<(VaultData, NewRevision), SessionError> {
    let mut next = vault.clone();
    let session_index = next
        .sessions
        .iter()
        .position(|session| session.id == session_id)
        .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

    let (parent_id, text, created_at) = {
        let session = &next.sessions[session_index];
        let chosen = session
            .revisions
            .iter()
            .find(|revision| revision.id == chosen_revision_id)
            .ok_or_else(|| SessionError::RevisionNotFound(chosen_revision_id.to_string()))?;

        let parent_id = chosen.parent_id.clone();
        let children: Vec<&NoteRevision> = session
            .revisions
            .iter()
            .filter(|revision| revision.parent_id == parent_id)
            .collect();

        if children.len() < 2 || revision_group_is_resolved(&children) {
            return Err(SessionError::NoConflict);
        }

        let max_created_at = session
            .revisions
            .iter()
            .map(|revision| revision.created_at)
            .max()
            .unwrap_or(now);
        let created_at = if now > max_created_at {
            now
        } else {
            max_created_at.saturating_add(1)
        };

        (parent_id, chosen.text.clone(), created_at)
    };

    let merged_from: Vec<String> = {
        let session = &next.sessions[session_index];
        let mut ids: Vec<String> = session
            .revisions
            .iter()
            .filter(|revision| revision.parent_id == parent_id)
            .map(|revision| revision.id.clone())
            .collect();
        ids.sort();
        ids
    };
    let revision_id = Uuid::new_v4().to_string();

    let session = &mut next.sessions[session_index];
    session.revisions.push(NoteRevision {
        id: revision_id.clone(),
        parent_id,
        device_id: device_id.to_string(),
        created_at,
        text,
        merged_from: Some(merged_from),
    });
    session.updated_at = created_at;
    let patient_id = session.patient_id.clone();

    let patient = next
        .patients
        .iter_mut()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| SessionError::PatientNotFound(patient_id.clone()))?;
    patient.updated_at = created_at;

    next.validate()?;

    Ok((
        next,
        NewRevision {
            patient_id,
            session_id: session_id.to_string(),
            revision_id,
        },
    ))
}

pub fn set_session_archived(
    vault: &VaultData,
    session_id: &str,
    archived: bool,
    now: i64,
) -> Result<VaultData, SessionError> {
    let mut next = vault.clone();
    let session = next
        .sessions
        .iter_mut()
        .find(|session| session.id == session_id)
        .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

    session.deleted = archived;
    session.updated_at = now;
    let patient_id = session.patient_id.clone();

    let patient = next
        .patients
        .iter_mut()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| SessionError::PatientNotFound(patient_id.clone()))?;
    patient.updated_at = now;

    next.validate()?;
    Ok(next)
}

pub fn add_photos_to_session(
    vault: &VaultData,
    session_id: &str,
    hashes: &[String],
    now: i64,
) -> Result<VaultData, SessionError> {
    if hashes.is_empty() {
        return Err(SessionError::NoPhotos);
    }

    let mut next = vault.clone();
    let session = next
        .sessions
        .iter_mut()
        .find(|session| session.id == session_id)
        .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

    let mut seen: HashSet<String> = session
        .attachments
        .iter()
        .map(|attachment| attachment.hash.clone())
        .collect();

    for hash in hashes {
        if seen.insert(hash.clone()) {
            session
                .attachments
                .push(MediaAttachment::new(hash.clone(), now));
        }
    }

    session.updated_at = now;
    let patient_id = session.patient_id.clone();

    let patient = next
        .patients
        .iter_mut()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| SessionError::PatientNotFound(patient_id.clone()))?;
    patient.updated_at = now;

    next.validate()?;
    Ok(next)
}

pub fn set_photo_body_zones(
    vault: &VaultData,
    session_id: &str,
    zones: &[(String, Option<String>)],
    now: i64,
) -> Result<VaultData, SessionError> {
    let mut next = vault.clone();
    let session = next
        .sessions
        .iter_mut()
        .find(|session| session.id == session_id)
        .ok_or_else(|| SessionError::SessionNotFound(session_id.to_string()))?;

    for (hash, zone) in zones {
        let attachment = session
            .attachments
            .iter_mut()
            .find(|attachment| &attachment.hash == hash)
            .ok_or_else(|| SessionError::AttachmentNotFound(hash.clone()))?;
        attachment.body_zone = zone
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
    }

    session.updated_at = now;
    let patient_id = session.patient_id.clone();

    let patient = next
        .patients
        .iter_mut()
        .find(|patient| patient.id == patient_id)
        .ok_or_else(|| SessionError::PatientNotFound(patient_id.clone()))?;
    patient.updated_at = now;

    next.validate()?;
    Ok(next)
}

fn next_patient_code(vault: &VaultData) -> String {
    let mut number = vault.patients.len() + 1;
    loop {
        let code = format!("PAC-{number:04}");
        if !vault.patients.iter().any(|patient| patient.code == code) {
            return code;
        }
        number += 1;
    }
}

#[derive(Debug)]
pub enum SessionError {
    EmptyName,
    EmptyNote,
    NoPhotos,
    NoConflict,
    DuplicateCode(String),
    PatientNotFound(String),
    SessionNotFound(String),
    RevisionNotFound(String),
    AttachmentNotFound(String),
    Validation(ValidationError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => write!(f, "ingresá el nombre del paciente"),
            Self::EmptyNote => write!(f, "la evolución no puede estar vacía"),
            Self::NoPhotos => write!(f, "no hay fotos para agregar"),
            Self::NoConflict => write!(f, "la sesión no tiene un conflicto pendiente"),
            Self::DuplicateCode(code) => {
                write!(f, "ya existe un paciente con el código {code}")
            }
            Self::PatientNotFound(id) => {
                write!(f, "no existe un paciente con el id {id}")
            }
            Self::SessionNotFound(id) => {
                write!(f, "no existe una sesión con el id {id}")
            }
            Self::RevisionNotFound(id) => {
                write!(f, "no existe una revisión con el id {id}")
            }
            Self::AttachmentNotFound(hash) => {
                write!(f, "no existe una foto con el hash {hash}")
            }
            Self::Validation(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Validation(err) => Some(err),
            _ => None,
        }
    }
}

impl From<ValidationError> for SessionError {
    fn from(value: ValidationError) -> Self {
        Self::Validation(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::model::test_support::sample_vault;

    fn hash() -> String {
        "a".repeat(64)
    }

    fn push_revision(
        session: &mut ClinicalSession,
        parent_id: Option<String>,
        device_id: &str,
        created_at: i64,
        text: &str,
    ) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        session.revisions.push(NoteRevision {
            id: id.clone(),
            parent_id,
            device_id: device_id.to_string(),
            created_at,
            text: text.to_string(),
            merged_from: None,
        });
        id
    }

    #[test]
    fn crea_paciente_y_sesion_con_el_adjunto() {
        let vault = sample_vault();
        let pacientes_antes = vault.patients.len();
        let sesiones_antes = vault.sessions.len();

        let (nueva, info) =
            add_photo_to_new_session(&vault, hash(), "Ana Gómez", "", 1_765_000_000_000)
                .expect("crea");

        assert_eq!(info.patient_name, "Ana Gómez");
        assert_eq!(info.patient_code, format!("PAC-{:04}", pacientes_antes + 1));
        assert_eq!(nueva.patients.len(), pacientes_antes + 1);
        assert_eq!(nueva.sessions.len(), sesiones_antes + 1);
        assert_eq!(vault.patients.len(), pacientes_antes, "original intacta");

        let sesion = nueva.sessions.last().expect("sesión");
        assert_eq!(sesion.patient_id, info.patient_id);
        assert_eq!(sesion.attachments.len(), 1);
        assert_eq!(sesion.attachments[0].hash, hash());
        assert_eq!(sesion.attachments[0].thumb_hash, hash());
        nueva.validate().expect("válida");
    }

    #[test]
    fn agrega_una_sesion_al_paciente_existente() {
        let vault = sample_vault();
        let patient = &vault.patients[0];
        let patients_antes = vault.patients.len();
        let sessions_antes = vault.sessions.len();
        let updated_antes = patient.updated_at;
        let ahora = updated_antes + 10;

        let (nueva, info) =
            add_photo_to_existing_patient(&vault, hash(), &patient.id, ahora).expect("agrega");

        assert_eq!(info.patient_id, patient.id);
        assert_eq!(info.patient_name, patient.full_name);
        assert_eq!(info.patient_code, patient.code);
        assert_eq!(nueva.patients.len(), patients_antes);
        assert_eq!(nueva.sessions.len(), sessions_antes + 1);
        assert_eq!(nueva.patients[0].updated_at, ahora);
        assert_eq!(
            nueva.sessions.last().expect("sesión").patient_id,
            patient.id
        );
        assert_eq!(vault.sessions.len(), sessions_antes, "original intacta");
        nueva.validate().expect("válida");
    }

    #[test]
    fn crea_una_sesion_con_varias_fotos() {
        let vault = sample_vault();
        let hashes = vec!["b".repeat(64), "c".repeat(64), "b".repeat(64)];
        let sesiones_antes = vault.sessions.len();

        let (nueva, info) =
            add_photos_to_new_session(&vault, &hashes, "Ana Gómez", "", 1).expect("crea");

        let sesion = nueva.sessions.last().expect("sesión");
        assert_eq!(nueva.sessions.len(), sesiones_antes + 1);
        assert_eq!(sesion.id, info.session_id);
        assert_eq!(sesion.attachments.len(), 2, "deduplica por hash");
        assert_eq!(sesion.attachments[0].hash, hashes[0]);
        assert_eq!(sesion.attachments[1].hash, hashes[1]);
        assert_eq!(sesion.attachments[0].thumb_hash, hashes[0]);
        assert_eq!(vault.sessions.len(), sesiones_antes, "original intacta");
        nueva.validate().expect("válida");
    }

    #[test]
    fn agrega_varias_fotos_a_una_sesion_nueva_de_un_paciente_existente() {
        let vault = sample_vault();
        let patient = &vault.patients[0];
        let patients_antes = vault.patients.len();
        let sessions_antes = vault.sessions.len();
        let hashes = vec!["b".repeat(64), "c".repeat(64)];

        let (nueva, info) =
            add_photos_to_existing_patient(&vault, &hashes, &patient.id, 10).expect("agrega");

        assert_eq!(info.patient_id, patient.id);
        assert_eq!(nueva.patients.len(), patients_antes);
        assert_eq!(nueva.sessions.len(), sessions_antes + 1);
        assert_eq!(nueva.sessions.last().expect("sesión").attachments.len(), 2);
        nueva.validate().expect("válida");
    }

    #[test]
    fn sin_fotos_no_crea_una_sesion() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_photos_to_new_session(&vault, &[], "Ana", "", 1).expect_err("sin fotos");

        assert!(matches!(error, SessionError::NoPhotos));
        assert_eq!(vault, antes);
    }

    #[test]
    fn un_paciente_inexistente_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_photo_to_existing_patient(&vault, hash(), "no-existe", 1)
            .expect_err("paciente inexistente");

        assert!(matches!(error, SessionError::PatientNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn agrega_una_revision_sobre_la_vigente() {
        let vault = sample_vault();
        let session = vault.sessions[0].clone();
        let vigente = session.current_revision().expect("revisión vigente");
        let vigente_id = vigente.id.clone();
        let updated_antes = vault.patients[0].updated_at;
        let ahora = updated_antes + 100;
        let device = uuid::Uuid::new_v4().to_string();

        let (nueva, info) =
            add_note_revision(&vault, &session.id, "  Evolución nueva  ", &device, ahora)
                .expect("agrega");

        let sesion = nueva
            .sessions
            .iter()
            .find(|candidate| candidate.id == session.id)
            .expect("sesión");
        let revision = sesion.revisions.last().expect("revisión");

        assert_eq!(revision.id, info.revision_id);
        assert_eq!(revision.parent_id.as_deref(), Some(vigente_id.as_str()));
        assert_eq!(revision.text, "Evolución nueva");
        assert_eq!(revision.device_id, device);
        assert_eq!(revision.created_at, ahora);
        assert_eq!(
            sesion.current_revision().expect("vigente").id,
            info.revision_id
        );
        assert_eq!(sesion.updated_at, ahora);
        assert_eq!(nueva.patients[0].updated_at, ahora);
        assert_eq!(
            vault.sessions[0].revisions.len(),
            1,
            "la bóveda original queda intacta"
        );
        nueva.validate().expect("válida");
    }

    #[test]
    fn la_primera_revision_no_tiene_parent() {
        let mut vault = sample_vault();
        vault.sessions[0].revisions.clear();
        let device = uuid::Uuid::new_v4().to_string();

        let (nueva, info) = add_note_revision(&vault, &vault.sessions[0].id, "Primera", &device, 1)
            .expect("agrega");

        let revision = nueva.sessions[0].revisions.last().expect("revisión");
        assert_eq!(revision.id, info.revision_id);
        assert_eq!(revision.parent_id, None);
        assert_eq!(
            nueva.sessions[0].current_revision().unwrap().text,
            "Primera"
        );
    }

    #[test]
    fn resuelve_un_conflicto_eligiendo_una_rama() {
        let mut vault = sample_vault();
        let session_id = vault.sessions[0].id.clone();
        let parent = vault.sessions[0].revisions[0].id.clone();
        let device = uuid::Uuid::new_v4().to_string();
        let now = vault.sessions[0].revisions[0].created_at + 100;

        let chosen = push_revision(
            &mut vault.sessions[0],
            Some(parent.clone()),
            &device,
            now - 10,
            "Rama elegida",
        );
        let other = push_revision(
            &mut vault.sessions[0],
            Some(parent.clone()),
            &device,
            now - 5,
            "Otra rama",
        );

        let (nueva, info) =
            resolve_note_conflict(&vault, &session_id, &chosen, &device, now).expect("resuelve");

        let session = &nueva.sessions[0];
        let revision = session.revisions.last().expect("revisión de merge");
        assert_eq!(revision.id, info.revision_id);
        assert_eq!(revision.parent_id, Some(parent));
        assert_eq!(revision.text, "Rama elegida");
        assert_eq!(revision.created_at, now);
        let mut expected = vec![chosen, other];
        expected.sort();
        assert_eq!(revision.merged_from.as_ref(), Some(&expected));
        assert!(!session.has_conflict());
        assert_eq!(session.revisions.len(), 4);
        assert_eq!(session.updated_at, now);
        assert_eq!(nueva.patients[0].updated_at, now);
        assert_eq!(vault.sessions[0].revisions.len(), 3, "original intacta");
    }

    #[test]
    fn resolver_sin_conflicto_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();
        let chosen = vault.sessions[0].revisions[0].id.clone();
        let device = uuid::Uuid::new_v4().to_string();

        let error = resolve_note_conflict(&vault, &vault.sessions[0].id, &chosen, &device, 1)
            .expect_err("sin conflicto");

        assert!(matches!(error, SessionError::NoConflict));
        assert_eq!(vault, antes);
    }

    #[test]
    fn resolver_una_revision_inexistente_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();
        let device = uuid::Uuid::new_v4().to_string();

        let error = resolve_note_conflict(&vault, &vault.sessions[0].id, "no-existe", &device, 1)
            .expect_err("revisión inexistente");

        assert!(matches!(error, SessionError::RevisionNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn resolver_un_conflicto_deja_los_demas() {
        let mut vault = sample_vault();
        let session_id = vault.sessions[0].id.clone();
        let root = vault.sessions[0].revisions[0].id.clone();
        let device = uuid::Uuid::new_v4().to_string();
        let now = vault.sessions[0].revisions[0].created_at + 100;

        let a = push_revision(
            &mut vault.sessions[0],
            Some(root.clone()),
            &device,
            now - 20,
            "A",
        );
        let _b = push_revision(
            &mut vault.sessions[0],
            Some(root.clone()),
            &device,
            now - 10,
            "B",
        );
        let _c = push_revision(
            &mut vault.sessions[0],
            Some(a.clone()),
            &device,
            now - 5,
            "C",
        );
        let _d = push_revision(
            &mut vault.sessions[0],
            Some(a.clone()),
            &device,
            now - 4,
            "D",
        );

        let (nueva, _) =
            resolve_note_conflict(&vault, &session_id, &a, &device, now).expect("resuelve uno");
        assert!(nueva.sessions[0].has_conflict());
        assert_eq!(nueva.sessions[0].conflicts().len(), 1);
    }

    #[test]
    fn una_evolucion_vacia_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_note_revision(&vault, &vault.sessions[0].id, "   ", "dev", 1)
            .expect_err("texto vacío");

        assert!(matches!(error, SessionError::EmptyNote));
        assert_eq!(vault, antes);
    }

    #[test]
    fn una_sesion_inexistente_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_note_revision(&vault, "no-existe", "Evolución", "dev", 1)
            .expect_err("sesión inexistente");

        assert!(matches!(error, SessionError::SessionNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn asigna_y_quita_la_zona_corporal_de_una_foto() {
        let vault = sample_vault();
        let session = vault.sessions[0].clone();
        let hash = session.attachments[0].hash.clone();
        let ahora = session.updated_at + 10;

        let con_zona = set_photo_body_zones(
            &vault,
            &session.id,
            &[(
                hash.clone(),
                Some("  Pectoral derecho (ant.)  ".to_string()),
            )],
            ahora,
        )
        .expect("asigna");

        let attachment = &con_zona.sessions[0].attachments[0];
        assert_eq!(
            attachment.body_zone.as_deref(),
            Some("Pectoral derecho (ant.)")
        );
        assert_eq!(con_zona.sessions[0].updated_at, ahora);
        assert_eq!(con_zona.patients[0].updated_at, ahora);
        assert_eq!(vault.sessions[0].attachments[0].body_zone, None);

        let sin_zona = set_photo_body_zones(&con_zona, &session.id, &[(hash, None)], ahora + 1)
            .expect("quita");
        assert_eq!(sin_zona.sessions[0].attachments[0].body_zone, None);
    }

    #[test]
    fn una_foto_inexistente_no_muta_la_zona() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = set_photo_body_zones(
            &vault,
            &vault.sessions[0].id,
            &[("no-existe".to_string(), Some("Cabeza".to_string()))],
            1,
        )
        .expect_err("foto inexistente");

        assert!(matches!(error, SessionError::AttachmentNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn agrega_varias_fotos_a_la_sesion() {
        let vault = sample_vault();
        let session = vault.sessions[0].clone();
        let antes = session.attachments.len();
        let hashes = vec!["b".repeat(64), "c".repeat(64)];
        let ahora = 1_765_000_000_100;

        let nueva = add_photos_to_session(&vault, &session.id, &hashes, ahora).expect("agrega");

        let sesion = nueva
            .sessions
            .iter()
            .find(|candidate| candidate.id == session.id)
            .expect("sesión");
        assert_eq!(sesion.attachments.len(), antes + 2);
        assert_eq!(
            sesion
                .attachments
                .iter()
                .filter(|attachment| attachment.hash == hashes[0])
                .count(),
            1
        );
        assert_eq!(sesion.updated_at, ahora);
        assert_eq!(nueva.patients[0].updated_at, ahora);
        assert_eq!(sesion.revisions, session.revisions, "no toca notas");
        assert_eq!(
            vault.sessions[0].attachments.len(),
            antes,
            "la original queda intacta"
        );
        nueva.validate().expect("válida");
    }

    #[test]
    fn deduplica_fotos_ya_presentes() {
        let vault = sample_vault();
        let session = vault.sessions[0].clone();
        let existente = session.attachments[0].hash.clone();
        let antes = session.attachments.len();
        let hashes = vec![existente, "d".repeat(64)];

        let nueva = add_photos_to_session(&vault, &session.id, &hashes, 1).expect("agrega");

        let sesion = nueva
            .sessions
            .iter()
            .find(|candidate| candidate.id == session.id)
            .expect("sesión");
        assert_eq!(sesion.attachments.len(), antes + 1);
    }

    #[test]
    fn sin_fotos_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error =
            add_photos_to_session(&vault, &vault.sessions[0].id, &[], 1).expect_err("sin fotos");

        assert!(matches!(error, SessionError::NoPhotos));
        assert_eq!(vault, antes);
    }

    #[test]
    fn una_sesion_inexistente_no_muta_al_agregar_fotos() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_photos_to_session(&vault, "no-existe", &["e".repeat(64)], 1)
            .expect_err("sesión inexistente");

        assert!(matches!(error, SessionError::SessionNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn archiva_y_desarchiva_sin_borrar_nada() {
        let vault = sample_vault();
        let session = vault.sessions[0].clone();
        let updated_antes = vault.patients[0].updated_at;
        let ahora = updated_antes + 50;

        let archivada = set_session_archived(&vault, &session.id, true, ahora).expect("archiva");

        let sesion = archivada
            .sessions
            .iter()
            .find(|candidate| candidate.id == session.id)
            .expect("sesión");
        assert!(sesion.deleted);
        assert_eq!(sesion.updated_at, ahora);
        assert_eq!(sesion.revisions, session.revisions, "no borra notas");
        assert_eq!(sesion.attachments, session.attachments, "no borra adjuntos");
        assert_eq!(archivada.patients[0].updated_at, ahora);
        assert!(!vault.sessions[0].deleted, "la original queda intacta");

        let restaurada =
            set_session_archived(&archivada, &session.id, false, ahora + 1).expect("desarchiva");
        assert!(!restaurada.sessions[0].deleted);
    }

    #[test]
    fn una_sesion_inexistente_no_muta_al_archivar() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error =
            set_session_archived(&vault, "no-existe", true, 1).expect_err("sesión inexistente");

        assert!(matches!(error, SessionError::SessionNotFound(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn un_codigo_duplicado_no_muta_la_boveda() {
        let vault = sample_vault();
        let existente = vault.patients[0].code.clone();
        let antes = vault.clone();

        let error = add_photo_to_new_session(&vault, hash(), "Otra", &existente, 1)
            .expect_err("código duplicado");

        assert!(matches!(error, SessionError::DuplicateCode(_)));
        assert_eq!(vault, antes);
    }

    #[test]
    fn un_nombre_vacio_falla() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error =
            add_photo_to_new_session(&vault, hash(), "   ", "", 1).expect_err("nombre vacío");

        assert!(matches!(error, SessionError::EmptyName));
        assert_eq!(vault, antes);
    }

    #[test]
    fn un_hash_invalido_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error = add_photo_to_new_session(&vault, "no-es-un-hash".to_string(), "Ana", "", 1)
            .expect_err("hash inválido");

        assert!(matches!(
            error,
            SessionError::Validation(ValidationError::InvalidAttachmentHash { .. })
        ));
        assert_eq!(vault, antes);
    }

    #[test]
    fn el_codigo_automatico_evita_colisiones() {
        let vault = sample_vault();
        let (primera, _) = add_photo_to_new_session(&vault, hash(), "Ana", "", 1).expect("primera");
        let (segunda, info) =
            add_photo_to_new_session(&primera, hash(), "Beto", "", 2).expect("segunda");

        assert_eq!(
            info.patient_code,
            format!("PAC-{:04}", primera.patients.len() + 1)
        );
        assert_ne!(primera.patients[0].code, info.patient_code);
        assert_eq!(segunda.patients.len(), primera.patients.len() + 1);
    }
}
