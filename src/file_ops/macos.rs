use objc2_foundation::{NSFileManager, NSURL};
use std::{
    ffi::CString,
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(super) struct TrashId {
    path: PathBuf,
    identity: (u64, u64),
}

pub(super) fn trash(path: &Path) -> Result<TrashId, String> {
    let source = path.symlink_metadata().map_err(|e| e.to_string())?;
    let url = NSURL::from_file_path(path).ok_or("Invalid image path.")?;
    let mut result = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut result))
        .map_err(|e| e.localizedDescription().to_string())?;
    let path = result
        .and_then(|url| url.to_file_path())
        .ok_or("The image was moved to Trash. Use Finder to put it back.")?;
    Ok(TrashId {
        path,
        identity: (source.dev(), source.ino()),
    })
}

pub(super) fn restore(item: &TrashId, target: &Path) -> Result<(), String> {
    let m = item.path.symlink_metadata().map_err(|e| e.to_string())?;
    if (m.dev(), m.ino()) != item.identity {
        return Err("The original item is no longer in Trash.".into());
    }
    move_exclusive(&item.path, target).map_err(|e| e.to_string())
}

pub(super) fn unsupported(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Unsupported
        || matches!(
            e.raw_os_error(),
            Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::ENOSYS)
        )
}
pub(super) fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    match rename_exclusive(from, to) {
        Err(e) if unsupported(&e) => {
            let initial = from.symlink_metadata()?;
            if !initial.is_file() {
                return Err(e);
            }
            copy_file(from, to, false)?;
            let current = from.symlink_metadata()?;
            if (
                initial.dev(),
                initial.ino(),
                initial.len(),
                initial.modified()?,
            ) != (
                current.dev(),
                current.ino(),
                current.len(),
                current.modified()?,
            ) || to.metadata()?.len() != initial.len()
            {
                return Err(io::Error::other(
                    "The file changed during the move. Both copies were kept.",
                ));
            }
            std::fs::remove_file(from)
        }
        result => result,
    }
}
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // Both paths are live C strings. RENAME_EXCL rejects destination collisions atomically.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(super) fn copy_file(from: &Path, to: &Path, preserve_link: bool) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    let mut flags = libc::COPYFILE_DATA | libc::COPYFILE_METADATA | libc::COPYFILE_EXCL;
    if preserve_link {
        flags |= libc::COPYFILE_NOFOLLOW_SRC;
    }
    // copyfile transfers the file data, extended attributes and resource forks together.
    if unsafe { libc::copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), flags) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
