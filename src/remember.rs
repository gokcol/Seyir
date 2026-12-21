//! Small local preferences and resumable sessions. Never rewrite a partial document.
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
pub(super) fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    read(&crate::path_list::config_path(name)?)
}
pub(super) fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    if fs::metadata(path).ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
pub(super) fn save(name: &str, data: &impl Serialize) -> io::Result<()> {
    if let Some(path) = crate::path_list::config_path(name) {
        write(&path, data)?;
    }
    Ok(())
}
pub(super) fn write(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let bytes = serde_json::to_vec(data)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    temp.write_all(&bytes)?;
    temp.persist(path)?;
    Ok(())
}
