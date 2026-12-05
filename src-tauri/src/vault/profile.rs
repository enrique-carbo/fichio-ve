//! Datos del profesional que encabezan los informes.
//!
//! La app es de un solo usuario: hay un único perfil por bóveda. La función no toca el disco:
//! recibe una bóveda, devuelve una **copia nueva** válida o un error. Si falla, la original queda
//! intacta.

use std::fmt;

use super::model::{PractitionerProfile, VaultData};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    EmptyName,
    EmptyLicense,
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => write!(f, "ingresá el nombre del profesional"),
            Self::EmptyLicense => write!(f, "ingresá la matrícula del profesional"),
        }
    }
}

impl std::error::Error for ProfileError {}

/// Actualiza el perfil profesional. Nombre y matrícula son obligatorios para los informes;
/// la especialidad es opcional. Los campos se guardan recortados.
pub fn update_profile(
    vault: &VaultData,
    full_name: &str,
    specialty: &str,
    license_number: &str,
) -> Result<VaultData, ProfileError> {
    let full_name = full_name.trim();
    if full_name.is_empty() {
        return Err(ProfileError::EmptyName);
    }

    let license_number = license_number.trim();
    if license_number.is_empty() {
        return Err(ProfileError::EmptyLicense);
    }

    let mut next = vault.clone();
    next.practitioner = PractitionerProfile {
        full_name: full_name.to_string(),
        specialty: specialty.trim().to_string(),
        license_number: license_number.to_string(),
    };

    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::model::test_support::sample_vault;

    #[test]
    fn actualiza_y_recorta_los_datos_del_profesional() {
        let vault = sample_vault();
        let antes = vault.practitioner.clone();

        let nueva = update_profile(
            &vault,
            "  Dra. María Paz  ",
            "  Dermatología clínica  ",
            "  MP 98765  ",
        )
        .expect("actualiza");

        assert_eq!(nueva.practitioner.full_name, "Dra. María Paz");
        assert_eq!(nueva.practitioner.specialty, "Dermatología clínica");
        assert_eq!(nueva.practitioner.license_number, "MP 98765");
        assert_eq!(vault.practitioner, antes, "la original queda intacta");
        assert_eq!(
            vault.patients, nueva.patients,
            "no toca pacientes ni sesiones"
        );
    }

    #[test]
    fn la_especialidad_es_opcional() {
        let vault = sample_vault();
        let nueva = update_profile(&vault, "Dra. María Paz", "   ", "MP 98765").expect("actualiza");

        assert!(nueva.practitioner.specialty.is_empty());
    }

    #[test]
    fn un_nombre_vacio_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error =
            update_profile(&vault, "   ", "Dermatología", "MP 98765").expect_err("nombre vacío");

        assert!(matches!(error, ProfileError::EmptyName));
        assert_eq!(vault, antes);
    }

    #[test]
    fn una_matricula_vacia_no_muta_la_boveda() {
        let vault = sample_vault();
        let antes = vault.clone();

        let error =
            update_profile(&vault, "Dra. María Paz", "Dermatología", "   ").expect_err("matrícula");

        assert!(matches!(error, ProfileError::EmptyLicense));
        assert_eq!(vault, antes);
    }
}
