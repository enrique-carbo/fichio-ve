//! Modelo de datos de la bóveda, espejo de `docs/DATA-FORMAT.md` §4 y §5.
//!
//! Los nombres de campo en Rust son `snake_case`; en JSON viajan en `camelCase` por
//! `#[serde(rename_all = "camelCase")]`. La validación es explícita porque JSON no tiene claves
//! foráneas ni unicidad: lo que el esquema no impone, lo impone `validate`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::crypto::is_media_hash;

/// Única versión de esquema que entiende esta compilación.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultData {
    pub schema_version: u32,
    pub device_id: String,
    pub practitioner: PractitionerProfile,
    pub patients: Vec<Patient>,
    pub sessions: Vec<ClinicalSession>,
    /// Reservado para v1.1. En v1.0 no se escribe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_log: Option<Vec<AuditEntry>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PractitionerProfile {
    pub full_name: String,
    pub specialty: String,
    pub license_number: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patient {
    pub id: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    pub full_name: String,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BTreeMap<String, String>>,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClinicalSession {
    pub id: String,
    pub patient_id: String,
    pub date: i64,
    pub revisions: Vec<NoteRevision>,
    pub attachments: Vec<MediaAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BTreeMap<String, String>>,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRevision {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub device_id: String,
    pub created_at: i64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_from: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAttachment {
    pub hash: String,
    /// Igual a `hash`: la miniatura no tiene hash propio (ADR 0004).
    pub thumb_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_revision_id: Option<String>,
    /// Zona corporal elegida por el usuario, si la hay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_zone: Option<String>,
}

impl MediaAttachment {
    /// Crea un adjunto con `thumbHash = hash`, que es la única combinación válida.
    pub fn new(hash: impl Into<String>, created_at: i64) -> Self {
        let hash = hash.into();
        Self {
            thumb_hash: hash.clone(),
            hash,
            label: None,
            created_at,
            detached_revision_id: None,
            body_zone: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub at: i64,
    pub device_id: String,
    pub action: AuditAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditAction {
    Unlock,
    View,
    Edit,
    Export,
    Import,
    Lock,
}

/// Estado local del dispositivo (`media/!estado.local`). No se sincroniza.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalState {
    #[serde(default)]
    pub purged: Vec<PurgedMedia>,
    #[serde(default)]
    pub exported: Vec<ExportedMedia>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgedMedia {
    pub hash: String,
    pub freed_at: i64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedMedia {
    pub hash: String,
    pub exported_at: i64,
}

impl ClinicalSession {
    /// Revisión vigente: la de mayor `(createdAt, deviceId)` (DATA-FORMAT §4).
    pub fn current_revision(&self) -> Option<&NoteRevision> {
        self.revisions.iter().max_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.device_id.cmp(&b.device_id))
        })
    }

    /// `true` si dos revisiones comparten el mismo `parentId` (incluido el caso raíz).
    pub fn has_conflict(&self) -> bool {
        !self.conflicts().is_empty()
    }

    /// Grupos de revisiones que comparten `parentId` y todavía no fueron resueltos.
    pub fn conflicts(&self) -> Vec<Vec<&NoteRevision>> {
        let mut groups: HashMap<Option<&str>, Vec<&NoteRevision>> = HashMap::new();
        for revision in &self.revisions {
            groups
                .entry(revision.parent_id.as_deref())
                .or_default()
                .push(revision);
        }

        let mut conflicts: Vec<Vec<&NoteRevision>> = groups
            .into_values()
            .filter(|group| group.len() > 1 && !revision_group_is_resolved(group))
            .collect();

        conflicts.sort_by(|a, b| {
            let a_parent = a[0].parent_id.as_deref().unwrap_or("");
            let b_parent = b[0].parent_id.as_deref().unwrap_or("");
            a_parent.cmp(b_parent)
        });
        for group in &mut conflicts {
            group.sort_by(|a, b| {
                a.created_at
                    .cmp(&b.created_at)
                    .then_with(|| a.device_id.cmp(&b.device_id))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }

        conflicts
    }
}

/// Un grupo está resuelto si alguna revisión declara en `mergedFrom` a todas las demás.
pub(crate) fn revision_group_is_resolved(group: &[&NoteRevision]) -> bool {
    group.iter().any(|candidate| {
        let Some(merged_from) = &candidate.merged_from else {
            return false;
        };
        let merged: HashSet<&str> = merged_from.iter().map(String::as_str).collect();
        group
            .iter()
            .filter(|revision| revision.id != candidate.id)
            .all(|revision| merged.contains(revision.id.as_str()))
    })
}

impl VaultData {
    /// Bóveda vacía con un `deviceId` nuevo, para el primer inicio o una restauración.
    pub fn new(practitioner: PractitionerProfile) -> Self {
        Self::with_device_id(Uuid::new_v4().to_string(), practitioner)
    }

    /// Igual que `new` pero con un `deviceId` explícito (tests o restauración controlada).
    pub fn with_device_id(device_id: impl Into<String>, practitioner: PractitionerProfile) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            device_id: device_id.into(),
            practitioner,
            patients: Vec::new(),
            sessions: Vec::new(),
            audit_log: None,
        }
    }

    /// Validación semántica de lo que el JSON no puede garantizar.
    ///
    /// Los errores son duros: si una referencia o un ID está mal, la bóveda no se usa. Las
    /// inconsistencias recuperables (por ejemplo, una revisión cuyo `parentId` no llegó en un
    /// paquete parcial) se dejan para una validación con advertencias en la fase de sync.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ValidationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }

        validate_id("vault.deviceId", &self.device_id)?;

        let mut patient_ids = HashSet::new();
        for patient in &self.patients {
            validate_id("patient.id", &patient.id)?;
            if !patient_ids.insert(patient.id.as_str()) {
                return Err(ValidationError::DuplicatePatientId(patient.id.clone()));
            }
        }

        let mut session_ids = HashSet::new();
        let mut revision_ids = HashSet::new();

        for session in &self.sessions {
            validate_id("session.id", &session.id)?;
            validate_id("session.patientId", &session.patient_id)?;

            if !session_ids.insert(session.id.as_str()) {
                return Err(ValidationError::DuplicateSessionId(session.id.clone()));
            }
            if !patient_ids.contains(session.patient_id.as_str()) {
                return Err(ValidationError::UnknownPatientId {
                    session_id: session.id.clone(),
                    patient_id: session.patient_id.clone(),
                });
            }

            for revision in &session.revisions {
                validate_id("revision.id", &revision.id)?;
                validate_id("revision.deviceId", &revision.device_id)?;

                if !revision_ids.insert(revision.id.as_str()) {
                    return Err(ValidationError::DuplicateRevisionId {
                        session_id: session.id.clone(),
                        revision_id: revision.id.clone(),
                    });
                }

                if let Some(parent_id) = &revision.parent_id {
                    validate_id("revision.parentId", parent_id)?;
                }
                if let Some(merged_from) = &revision.merged_from {
                    for merged_id in merged_from {
                        validate_id("revision.mergedFrom", merged_id)?;
                    }
                }
            }

            for attachment in &session.attachments {
                if !is_media_hash(&attachment.hash) {
                    return Err(ValidationError::InvalidAttachmentHash {
                        session_id: session.id.clone(),
                        hash: attachment.hash.clone(),
                    });
                }
                if !is_media_hash(&attachment.thumb_hash) {
                    return Err(ValidationError::InvalidAttachmentHash {
                        session_id: session.id.clone(),
                        hash: attachment.thumb_hash.clone(),
                    });
                }
                if attachment.thumb_hash != attachment.hash {
                    return Err(ValidationError::ThumbHashMismatch {
                        session_id: session.id.clone(),
                        hash: attachment.hash.clone(),
                        thumb_hash: attachment.thumb_hash.clone(),
                    });
                }
                if let Some(revision_id) = &attachment.detached_revision_id {
                    validate_id("attachment.detachedRevisionId", revision_id)?;
                }
            }
        }

        if let Some(audit_log) = &self.audit_log {
            for entry in audit_log {
                validate_id("audit.deviceId", &entry.device_id)?;
            }
        }

        Ok(())
    }
}

impl LocalState {
    pub fn validate(&self) -> Result<(), ValidationError> {
        for entry in &self.purged {
            if !is_media_hash(&entry.hash) {
                return Err(ValidationError::InvalidLocalHash {
                    hash: entry.hash.clone(),
                });
            }
        }
        for entry in &self.exported {
            if !is_media_hash(&entry.hash) {
                return Err(ValidationError::InvalidLocalHash {
                    hash: entry.hash.clone(),
                });
            }
        }
        Ok(())
    }
}

fn validate_id(field: &'static str, value: &str) -> Result<(), ValidationError> {
    Uuid::parse_str(value)
        .map(|_| ())
        .map_err(|_| ValidationError::InvalidId {
            field,
            value: value.to_string(),
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    UnsupportedSchemaVersion(u32),
    InvalidId {
        field: &'static str,
        value: String,
    },
    DuplicatePatientId(String),
    DuplicateSessionId(String),
    UnknownPatientId {
        session_id: String,
        patient_id: String,
    },
    DuplicateRevisionId {
        session_id: String,
        revision_id: String,
    },
    InvalidAttachmentHash {
        session_id: String,
        hash: String,
    },
    ThumbHashMismatch {
        session_id: String,
        hash: String,
        thumb_hash: String,
    },
    InvalidLocalHash {
        hash: String,
    },
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(version) => {
                write!(f, "schemaVersion {version} no soportado")
            }
            Self::InvalidId { field, value } => {
                write!(f, "{field} no es un UUID válido: {value}")
            }
            Self::DuplicatePatientId(id) => write!(f, "patient.id duplicado: {id}"),
            Self::DuplicateSessionId(id) => write!(f, "session.id duplicado: {id}"),
            Self::UnknownPatientId {
                session_id,
                patient_id,
            } => write!(
                f,
                "la sesión {session_id} referencia un paciente inexistente: {patient_id}"
            ),
            Self::DuplicateRevisionId {
                session_id,
                revision_id,
            } => write!(
                f,
                "revision.id duplicado en la sesión {session_id}: {revision_id}"
            ),
            Self::InvalidAttachmentHash { session_id, hash } => write!(
                f,
                "hash de medio inválido en la sesión {session_id}: {hash}"
            ),
            Self::ThumbHashMismatch {
                session_id,
                hash,
                thumb_hash,
            } => write!(
                f,
                "thumbHash distinto de hash en la sesión {session_id}: {thumb_hash} != {hash}"
            ),
            Self::InvalidLocalHash { hash } => {
                write!(f, "hash de medio inválido en !estado.local: {hash}")
            }
        }
    }
}

impl std::error::Error for ValidationError {}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub fn practitioner() -> PractitionerProfile {
        PractitionerProfile {
            full_name: "Dra. José Ñandú".to_string(),
            specialty: "Dermatología".to_string(),
            license_number: "MP 1234".to_string(),
        }
    }

    pub fn sample_vault() -> VaultData {
        let device_id = Uuid::new_v4().to_string();
        let patient_id = Uuid::new_v4().to_string();
        let session_id = Uuid::new_v4().to_string();
        let revision_id = Uuid::new_v4().to_string();

        let mut vault = VaultData::with_device_id(device_id.clone(), practitioner());

        vault.patients.push(Patient {
            id: patient_id.clone(),
            code: "PAC-0001".to_string(),
            external_id: Some("DNI 12345678".to_string()),
            full_name: "Ana Gómez 😀".to_string(),
            tags: vec!["control".to_string(), "seguimiento".to_string()],
            meta: None,
            updated_at: 1_765_000_000_000,
            deleted: false,
        });

        vault.sessions.push(ClinicalSession {
            id: session_id,
            patient_id,
            date: 1_765_000_000_000,
            revisions: vec![NoteRevision {
                id: revision_id,
                parent_id: None,
                device_id,
                created_at: 1_765_000_000_000,
                text: "Lesión en mejoría 🩺".to_string(),
                merged_from: None,
            }],
            attachments: vec![{
                let mut attachment = MediaAttachment::new("a".repeat(64), 1_765_000_000_000);
                attachment.label = Some("frente".to_string());
                attachment
            }],
            meta: None,
            updated_at: 1_765_000_000_000,
            deleted: false,
        });

        vault
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::sample_vault;
    use super::*;
    use serde_json::Value;

    #[test]
    fn una_boveda_valida_pasa() {
        sample_vault().validate().expect("válida");
    }

    #[test]
    fn schema_futuro_se_rechaza() {
        let mut vault = sample_vault();
        vault.schema_version = 2;

        assert_eq!(
            vault.validate(),
            Err(ValidationError::UnsupportedSchemaVersion(2))
        );
    }

    #[test]
    fn schema_cero_se_rechaza() {
        let mut vault = sample_vault();
        vault.schema_version = 0;

        assert_eq!(
            vault.validate(),
            Err(ValidationError::UnsupportedSchemaVersion(0))
        );
    }

    #[test]
    fn device_id_invalido_se_rechaza() {
        let mut vault = sample_vault();
        vault.device_id = "no-es-un-uuid".to_string();

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::InvalidId {
                field: "vault.deviceId",
                ..
            })
        ));
    }

    #[test]
    fn paciente_duplicado_se_rechaza() {
        let mut vault = sample_vault();
        let duplicado = vault.patients[0].clone();
        vault.patients.push(duplicado);

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::DuplicatePatientId(_))
        ));
    }

    #[test]
    fn sesion_duplicada_se_rechaza() {
        let mut vault = sample_vault();
        let duplicada = vault.sessions[0].clone();
        vault.sessions.push(duplicada);

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::DuplicateSessionId(_))
        ));
    }

    #[test]
    fn sesion_con_paciente_inexistente_se_rechaza() {
        let mut vault = sample_vault();
        vault.sessions[0].patient_id = Uuid::new_v4().to_string();

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::UnknownPatientId { .. })
        ));
    }

    #[test]
    fn revision_duplicada_se_rechaza() {
        let mut vault = sample_vault();
        let duplicada = vault.sessions[0].revisions[0].clone();
        vault.sessions[0].revisions.push(duplicada);

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::DuplicateRevisionId { .. })
        ));
    }

    #[test]
    fn hash_de_adjunto_invalido_se_rechaza() {
        let mut vault = sample_vault();
        vault.sessions[0].attachments[0].hash = "A".repeat(64);

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::InvalidAttachmentHash { .. })
        ));
    }

    #[test]
    fn thumb_hash_distinto_se_rechaza() {
        let mut vault = sample_vault();
        vault.sessions[0].attachments[0].thumb_hash = "c".repeat(64);

        assert!(matches!(
            vault.validate(),
            Err(ValidationError::ThumbHashMismatch { .. })
        ));
    }

    #[test]
    fn media_attachment_new_iguala_los_hashes() {
        let attachment = MediaAttachment::new("d".repeat(64), 123);

        assert_eq!(attachment.hash, attachment.thumb_hash);
        assert_eq!(attachment.created_at, 123);
    }

    #[test]
    fn hash_de_estado_local_invalido_se_rechaza() {
        let mut estado = LocalState::default();
        estado.purged.push(PurgedMedia {
            hash: "no-es-un-hash".to_string(),
            freed_at: 1,
            bytes: 10,
        });

        assert!(matches!(
            estado.validate(),
            Err(ValidationError::InvalidLocalHash { .. })
        ));
    }

    #[test]
    fn el_json_usa_camel_case() {
        let value: Value = serde_json::to_value(sample_vault()).expect("serializa");

        assert!(value.get("schemaVersion").is_some());
        assert!(value.get("deviceId").is_some());
        assert!(value["practitioner"].get("fullName").is_some());
        assert!(value["practitioner"].get("licenseNumber").is_some());
        assert!(value["patients"][0].get("externalId").is_some());
        assert!(value["patients"][0].get("updatedAt").is_some());
        assert!(value["sessions"][0].get("patientId").is_some());
        assert!(
            value["sessions"][0]["revisions"][0]
                .get("deviceId")
                .is_some()
        );
        assert!(
            value["sessions"][0]["attachments"][0]
                .get("thumbHash")
                .is_some()
        );
        assert!(
            value["sessions"][0]["attachments"][0]
                .get("createdAt")
                .is_some()
        );
    }

    #[test]
    fn los_opcionales_ausentes_no_se_serializan_como_null() {
        let mut vault = sample_vault();
        vault.patients[0].external_id = None;
        vault.patients[0].meta = None;
        vault.sessions[0].revisions[0].parent_id = None;
        vault.sessions[0].revisions[0].merged_from = None;
        vault.sessions[0].attachments[0].label = None;
        vault.sessions[0].attachments[0].detached_revision_id = None;

        let value: Value = serde_json::to_value(vault).expect("serializa");

        assert!(value["patients"][0].get("externalId").is_none());
        assert!(value["patients"][0].get("meta").is_none());
        assert!(
            value["sessions"][0]["revisions"][0]
                .get("parentId")
                .is_none()
        );
        assert!(
            value["sessions"][0]["revisions"][0]
                .get("mergedFrom")
                .is_none()
        );
        assert!(
            value["sessions"][0]["attachments"][0]
                .get("label")
                .is_none()
        );
        assert!(
            value["sessions"][0]["attachments"][0]
                .get("detachedRevisionId")
                .is_none()
        );
        assert!(value.get("auditLog").is_none());
    }

    #[test]
    fn acentos_y_emojis_sobreviven_al_json() {
        // TESTING 2.6.
        let original = sample_vault();
        let json = serde_json::to_string(&original).expect("serializa");
        let leido: VaultData = serde_json::from_str(&json).expect("deserializa");

        assert_eq!(leido, original);
        assert!(json.contains("Ñandú"));
        assert!(json.contains("🩺"));
    }

    #[test]
    fn audit_log_serializa_las_acciones() {
        let mut vault = sample_vault();
        vault.audit_log = Some(vec![AuditEntry {
            at: 1_765_000_000_000,
            device_id: vault.device_id.clone(),
            action: AuditAction::Export,
            target_id: None,
        }]);

        let value: Value = serde_json::to_value(&vault).expect("serializa");
        assert_eq!(value["auditLog"][0]["action"], "export");

        let leido: VaultData = serde_json::from_value(value).expect("deserializa");
        assert_eq!(
            leido.audit_log.expect("auditLog")[0].action,
            AuditAction::Export
        );
    }

    #[test]
    fn local_state_serializa_exported_y_usa_default() {
        let estado = LocalState {
            purged: vec![PurgedMedia {
                hash: "c".repeat(64),
                freed_at: 10,
                bytes: 100,
            }],
            exported: vec![ExportedMedia {
                hash: "d".repeat(64),
                exported_at: 20,
            }],
        };

        let value: Value = serde_json::to_value(&estado).expect("serializa");
        assert!(value["purged"][0].get("freedAt").is_some());
        assert!(value["exported"][0].get("exportedAt").is_some());

        // Un estado viejo sin `exported` se lee como lista vacía.
        let viejo: LocalState = serde_json::from_str(r#"{"purged":[]}"#).expect("deserializa");
        assert_eq!(viejo, LocalState::default());
    }
}
