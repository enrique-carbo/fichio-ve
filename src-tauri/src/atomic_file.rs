//! Escritura atómica de archivos de la bóveda.
//!
//! Contrato: `docs/DATA-FORMAT.md` §9. La regla es simple y no negociable: **nunca se escribe
//! sobre el archivo bueno**.
//!
//! 1. Se escribe `<archivo>.tmp` en el mismo directorio.
//! 2. Se hace `fsync` del temporal.
//! 3. Se renombra sobre el destino (el rename es atómico en el mismo sistema de archivos).
//! 4. Se hace `fsync` del directorio (en Linux/Android) para que el rename también sobreviva.
//!
//! Si el proceso muere antes del paso 3, el destino queda intacto y sobra un `.tmp` que
//! `cleanup_orphans` descarta al desbloquear.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Escribe `bytes` en `path` de forma atómica y con permisos privados.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AtomicError> {
    let parent = usable_parent(path)?;
    fs::create_dir_all(parent).map_err(|err| AtomicError::io(parent, err))?;

    let tmp = sibling(path, ".tmp")?;
    write_tmp(&tmp, bytes)?;

    fs::rename(&tmp, path).map_err(|err| AtomicError::io(path, err))?;
    sync_dir(parent)?;
    Ok(())
}

/// Ruta del respaldo de `path`: `<archivo>.bak`.
pub fn backup_path(path: &Path) -> Result<PathBuf, AtomicError> {
    sibling(path, ".bak")
}

/// Copia el archivo actual a `<archivo>.bak` antes de reescribirlo.
///
/// Devuelve `None` si el archivo todavía no existe. El respaldo se escribe con la misma
/// disciplina atómica, así que un corte no deja un `.bak` a medias.
pub fn backup_existing(path: &Path) -> Result<Option<PathBuf>, AtomicError> {
    match fs::metadata(path) {
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(AtomicError::io(path, err)),
    }

    let bytes = fs::read(path).map_err(|err| AtomicError::io(path, err))?;
    let backup = backup_path(path)?;
    write_atomic(&backup, &bytes)?;
    Ok(Some(backup))
}

/// Borra el respaldo si existe. Se llama después de un desbloqueo correcto.
pub fn remove_backup(path: &Path) -> Result<(), AtomicError> {
    remove_if_exists(&backup_path(path)?)
}

/// Descarta temporales huérfanos de `path`: `<archivo>.tmp` y `<archivo>.bak.tmp`.
///
/// Se ejecuta al desbloquear. Nunca toca el archivo bueno.
pub fn cleanup_orphans(path: &Path) -> Result<(), AtomicError> {
    remove_if_exists(&sibling(path, ".tmp")?)?;
    remove_if_exists(&sibling(path, ".bak.tmp")?)?;
    Ok(())
}

fn write_tmp(tmp: &Path, bytes: &[u8]) -> Result<(), AtomicError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(tmp)
        .map_err(|err| AtomicError::io(tmp, err))?;

    set_private_permissions(&file, tmp)?;
    file.write_all(bytes)
        .map_err(|err| AtomicError::io(tmp, err))?;
    file.sync_all().map_err(|err| AtomicError::io(tmp, err))?;
    Ok(())
}

#[cfg(unix)]
fn set_private_permissions(file: &File, path: &Path) -> Result<(), AtomicError> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|err| AtomicError::io(path, err))
}

#[cfg(not(unix))]
fn set_private_permissions(_file: &File, _path: &Path) -> Result<(), AtomicError> {
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn sync_dir(dir: &Path) -> Result<(), AtomicError> {
    let file = File::open(dir).map_err(|err| AtomicError::io(dir, err))?;
    file.sync_all().map_err(|err| AtomicError::io(dir, err))
}

// En Windows y macOS el fsync de directorio no está disponible de forma portable. El rename
// sigue siendo atómico; la durabilidad ante un corte queda a cargo del sistema de archivos.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn sync_dir(_dir: &Path) -> Result<(), AtomicError> {
    Ok(())
}

fn usable_parent(path: &Path) -> Result<&Path, AtomicError> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Ok(parent),
        Some(_) => Ok(Path::new(".")),
        None => Err(AtomicError::InvalidPath(path.to_path_buf())),
    }
}

fn sibling(path: &Path, suffix: &str) -> Result<PathBuf, AtomicError> {
    let name = path
        .file_name()
        .ok_or_else(|| AtomicError::InvalidPath(path.to_path_buf()))?;
    let mut new_name = name.to_os_string();
    new_name.push(suffix);
    Ok(path.with_file_name(new_name))
}

fn remove_if_exists(path: &Path) -> Result<(), AtomicError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AtomicError::io(path, err)),
    }
}

#[derive(Debug)]
pub enum AtomicError {
    Io { path: PathBuf, source: io::Error },
    InvalidPath(PathBuf),
}

impl AtomicError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

impl fmt::Display for AtomicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "error de E/S en {}: {source}", path.display())
            }
            Self::InvalidPath(path) => write!(f, "ruta inválida: {}", path.display()),
        }
    }
}

impl std::error::Error for AtomicError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidPath(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_y_reemplaza_sin_dejar_tmp() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        write_atomic(&path, b"primera version").expect("primera escritura");
        assert_eq!(fs::read(&path).expect("lee"), b"primera version");
        assert!(!dir.path().join("vault.enc.tmp").exists());

        write_atomic(&path, b"segunda version").expect("segunda escritura");
        assert_eq!(fs::read(&path).expect("lee"), b"segunda version");
        assert!(!dir.path().join("vault.enc.tmp").exists());
    }

    #[test]
    fn crea_los_directorios_padre() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("media").join("abc.enc");

        write_atomic(&path, b"foto").expect("escribe en subdirectorio");

        assert_eq!(fs::read(&path).expect("lee"), b"foto");
    }

    #[test]
    fn un_tmp_huerfano_no_toca_el_archivo_bueno() {
        // TESTING 2.2/2.3: el archivo bueno sobrevive y el huérfano se descarta.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let tmp = dir.path().join("vault.enc.tmp");

        fs::write(&path, b"boveda buena").expect("escribe buena");
        fs::write(&tmp, b"resto de una escritura interrumpida").expect("escribe tmp");

        cleanup_orphans(&path).expect("limpia");

        assert_eq!(fs::read(&path).expect("lee"), b"boveda buena");
        assert!(!tmp.exists());
    }

    #[test]
    fn el_respaldo_copia_la_version_actual_y_se_borra() {
        // TESTING 2.4, en su parte mecánica.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        fs::write(&path, b"version anterior").expect("escribe");
        let backup = backup_existing(&path)
            .expect("respalda")
            .expect("existe respaldo");

        assert_eq!(backup, dir.path().join("vault.enc.bak"));
        assert_eq!(fs::read(&backup).expect("lee"), b"version anterior");

        remove_backup(&path).expect("borra respaldo");
        assert!(!backup.exists());
    }

    #[test]
    fn sin_archivo_no_hay_respaldo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        assert!(backup_existing(&path).expect("no falla").is_none());
        assert!(!dir.path().join("vault.enc.bak").exists());
    }

    #[test]
    fn cleanup_descarta_tambien_el_tmp_del_respaldo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");
        let bak_tmp = dir.path().join("vault.enc.bak.tmp");

        fs::write(&path, b"boveda").expect("escribe");
        fs::write(&bak_tmp, b"respaldo interrumpido").expect("escribe bak tmp");

        cleanup_orphans(&path).expect("limpia");
        assert!(!bak_tmp.exists());
        assert_eq!(fs::read(&path).expect("lee"), b"boveda");
    }

    #[test]
    fn una_ruta_sin_nombre_es_invalida() {
        let error = write_atomic(Path::new("/"), b"x").expect_err("ruta raíz");
        assert!(matches!(error, AtomicError::InvalidPath(_)));
    }

    #[cfg(unix)]
    #[test]
    fn permisos_privados_en_unix() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        write_atomic(&path, b"x").expect("escribe");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
