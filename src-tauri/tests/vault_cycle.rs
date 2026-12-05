//! Ciclo completo de la bóveda por la API pública: crear, abrir, recuperar, cambiar contraseña
//! y restaurar desde el respaldo. Es la salida de la Fase 2 de `docs/PLAN.md`.

use std::fs;

use fichio_ve_lib::crypto::{
    KdfConfig, create_vault_keys, rewrap_password, unwrap_with_mnemonic, unwrap_with_password,
};
use fichio_ve_lib::vault::{
    PractitionerProfile, VaultData, read_vault_file, read_vault_with_backup, write_vault_file,
};

fn fast_config() -> KdfConfig {
    KdfConfig {
        m_cost: 8 * 1024,
        t_cost: 1,
        p_cost: 1,
    }
}

fn practitioner() -> PractitionerProfile {
    PractitionerProfile {
        full_name: "Dra. José Ñandú".to_string(),
        specialty: "Dermatología".to_string(),
        license_number: "MP 1234".to_string(),
    }
}

#[test]
fn ciclo_completo_crear_abrir_recuperar_y_restaurar() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault_path = dir.path().join("vault.enc");
    let password = "contraseña del consultorio";

    let keys = create_vault_keys(password, fast_config()).expect("crea la DEK y las envolturas");
    let vault = VaultData::new(practitioner());

    write_vault_file(&vault_path, &keys.dek, &vault).expect("escribe vault.enc");

    // Abrir con la contraseña diaria.
    let dek = unwrap_with_password(&keys.key_file, password).expect("la contraseña abre");
    assert_eq!(
        read_vault_file(&vault_path, &dek).expect("lee la bóveda"),
        vault
    );

    // Recuperar la misma DEK con las 12 palabras.
    let dek_frase =
        unwrap_with_mnemonic(&keys.recovery_file, keys.phrase.as_str()).expect("la frase abre");
    assert_eq!(dek_frase.as_bytes(), dek.as_bytes());

    // Cambiar la contraseña: se reescribe key.enc, la DEK y la bóveda no cambian.
    let key_nuevo =
        rewrap_password(&dek, "nueva contraseña", fast_config()).expect("reescribe key.enc");
    assert!(
        unwrap_with_password(&key_nuevo, password).is_err(),
        "la contraseña vieja ya no abre"
    );
    let dek_nuevo =
        unwrap_with_password(&key_nuevo, "nueva contraseña").expect("la nueva contraseña abre");
    assert_eq!(dek_nuevo.as_bytes(), dek.as_bytes());
    assert_eq!(
        read_vault_file(&vault_path, &dek_nuevo).expect("lee con la DEK recuperada"),
        vault
    );

    // Escribir una segunda versión deja la primera en .bak.
    let mut segunda = vault.clone();
    segunda.practitioner.specialty = "Dermatología pediátrica".to_string();
    write_vault_file(&vault_path, &dek, &segunda).expect("segunda escritura");

    // Corromper la bóveda principal: la recuperación usa el respaldo, no la clave equivocada.
    let mut bytes = fs::read(&vault_path).expect("lee bytes");
    let ultimo = bytes.len() - 1;
    bytes[ultimo] ^= 0x01;
    fs::write(&vault_path, bytes).expect("corrompe");

    let recuperada = read_vault_with_backup(&vault_path, &dek).expect("recupera del respaldo");
    assert_eq!(recuperada.vault, vault);
    assert!(recuperada.backup.is_some());
}
