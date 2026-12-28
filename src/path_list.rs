//! Atomic storage of lists of native filesystem paths.
use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt, OsStringExt};
#[cfg(windows)]
use std::os::windows::ffi::{OsStrExt, OsStringExt};

const MAX_STORE_BYTES: u64 = 1024 * 1024;

pub(crate) fn config_path(name: &str) -> Option<PathBuf> {
    // Headless viewer tests must never add temporary files to the user's history.
    if cfg!(test) {
        return None;
    }
    // Foundation resolves the app container even when launched by a shell
    // with a HOME environment variable pointing at the user's home directory.
    #[cfg(mac_app_store)]
    return Some(crate::mac_store::support_dir().join(name));
    #[cfg(not(mac_app_store))]
    directories::ProjectDirs::from("io.github", "gokcol", crate::APP_NAME)
        .map(|dirs| dirs.config_dir().join(name))
}

pub(crate) fn update(
    store: &Path,
    limit: usize,
    edit: impl FnOnce(&mut Vec<PathBuf>),
) -> io::Result<Vec<PathBuf>> {
    let parent = store
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing storage directory"))?;
    fs::create_dir_all(parent)?;
    // Lock a separate file so atomically replacing the list keeps the lock valid.
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.with_extension("lock"))?;
    lock.lock()?;
    let mut paths = read_paths(store, limit)?;
    edit(&mut paths);
    let mut replacement = tempfile::NamedTempFile::new_in(parent)?;
    for path in &paths {
        write_path(&mut replacement, path)?;
    }
    if replacement.as_file().metadata()?.len() > MAX_STORE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Path list is too large",
        ));
    }
    replacement.as_file().sync_all()?;
    replacement.persist(store).map_err(|error| error.error)?;
    Ok(paths)
}

pub(crate) fn read_paths(store: &Path, limit: usize) -> io::Result<Vec<PathBuf>> {
    let file = match File::open(store) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut data = Vec::new();
    file.take(MAX_STORE_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_STORE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Path list is too large",
        ));
    }
    #[cfg(unix)]
    let units = data;
    #[cfg(windows)]
    let units = {
        let (words, remainder) = data.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid UTF-16 path list",
            ));
        }
        words
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>()
    };
    if !units.is_empty() && units.last() != Some(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incomplete path list",
        ));
    }
    // Native path units separated by NUL preserve newlines and paths which are not valid UTF-8.
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for units in units
        .split(|unit| *unit == 0)
        .filter(|units| !units.is_empty())
    {
        #[cfg(unix)]
        let path = PathBuf::from(OsString::from_vec(units.to_vec()));
        #[cfg(windows)]
        let path = PathBuf::from(OsString::from_wide(units));
        if path.is_absolute() && seen.insert(path.clone()) {
            paths.push(path);
            if paths.len() == limit {
                break;
            }
        }
    }
    Ok(paths)
}

#[cfg(unix)]
fn write_path(output: &mut impl Write, path: &Path) -> io::Result<()> {
    output.write_all(path.as_os_str().as_bytes())?;
    output.write_all(&[0])
}

#[cfg(windows)]
fn write_path(output: &mut impl Write, path: &Path) -> io::Result<()> {
    let bytes: Vec<u8> = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    output.write_all(&bytes)
}

/// A short retry covers locks briefly inherited during process startup without
/// ever waiting for another editor to finish a session.
pub(crate) fn try_lock(file: &File) -> io::Result<()> {
    for ms in [1, 2, 4, 8] {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
    file.try_lock().map_err(Into::into)
}
