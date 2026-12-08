//! Modelo y persistencia de la bóveda.

pub mod model;
pub mod profile;
pub mod recovery;
pub mod session;
pub mod store;

pub use model::{
    AuditAction, AuditEntry, CURRENT_SCHEMA_VERSION, ClinicalSession, ExportedMedia, LocalState,
    MediaAttachment, NoteRevision, Patient, PractitionerProfile, PurgedMedia, ValidationError,
    VaultData,
};
pub use profile::{ProfileError, update_profile};
pub use recovery::{RecoveredVaultKeys, RecoveryError, recover_vault_keys};
pub use session::{
    NewRevision, NewSession, SessionError, add_note_revision, add_photo_to_existing_patient,
    add_photo_to_new_session, add_photos_to_existing_patient, add_photos_to_new_session,
    add_photos_to_session, resolve_note_conflict, set_photo_body_zones, set_session_archived,
};
pub use store::{
    RecoveredVault, VaultError, read_local_state, read_local_state_file, read_vault,
    read_vault_file, read_vault_with_backup, restore_vault_file, write_local_state,
    write_local_state_file, write_vault, write_vault_file,
};
