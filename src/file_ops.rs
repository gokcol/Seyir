//! Reversible, native file operations for the displayed source image.
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
#[path = "file_ops/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "file_ops/windows.rs"]
mod platform;

/// New user documents inherit the normal umask. Private state and recovery
/// files continue to use tempfile's owner-only default.
pub(crate) fn stage_document(parent: &Path) -> io::Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder.prefix(".seyir-").tempfile_in(parent)
}

pub(crate) fn publish(
    temp: tempfile::NamedTempFile,
    target: &Path,
) -> Result<(), tempfile::PersistError> {
    match temp.persist_noclobber(target) {
        Ok(_) => Ok(()),
        #[cfg(target_os = "macos")]
        Err(mut e) if platform::unsupported(&e.error) => {
            // exFAT lacks exclusive rename and hard links. COPYFILE_EXCL
            // still prevents a concurrent save from overwriting another file.
            platform::copy_file(e.file.path(), target, false).map_err(|error| {
                e.error = error;
                e
            })
        }
        Err(e) => Err(e),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transfer {
    Copy,
    Move,
}

impl Transfer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy File to Folder…",
            Self::Move => "Move to…",
        }
    }

    pub fn to_folder(self, source: &Path, folder: &Path) -> Result<PathBuf, String> {
        let target = folder.join(source.file_name().ok_or("Missing source file name.")?);
        if self == Self::Copy && crate::archive::parent(source).is_some() {
            use std::io::Write;
            let bytes = crate::archive::read(source)?;
            let mut staged = stage_document(folder).map_err(|e| e.to_string())?;
            staged.write_all(&bytes).map_err(|e| e.to_string())?;
            publish(staged, &target).map_err(|e| e.error.to_string())?;
            return Ok(target);
        }
        ensure_file(source)?;
        if source == target {
            return Err("This image is already in that folder.".into());
        }
        self.transfer(source, folder, &target).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                format!(
                    "{} already contains an item with this name. Choose another folder.",
                    folder.display()
                )
            } else {
                e.to_string()
            }
        })?;
        Ok(target)
    }

    fn transfer(self, source: &Path, folder: &Path, target: &Path) -> io::Result<()> {
        match target.symlink_metadata() {
            Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if self == Self::Move {
            match platform::move_exclusive(source, target) {
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
                result => return result,
            }
        }
        self.copy_then_publish(source, folder, target)
    }

    fn stage_copy(
        self,
        source: &Path,
        folder: &Path,
    ) -> io::Result<(tempfile::TempDir, crate::metadata::Revision)> {
        let version = || {
            let metadata = match self {
                Self::Copy => source.metadata(),
                Self::Move => source.symlink_metadata(),
            };
            metadata.map(|m| crate::metadata::Revision::from(&m))
        };
        let before = version()?;
        // Stage on the destination volume so publishing the complete file is an exclusive rename.
        let staging = tempfile::Builder::new()
            .prefix(".seyir-transfer-")
            .tempdir_in(folder)?;
        platform::copy_file(source, &staging.path().join("image"), self == Self::Move)?;
        if version()? != before {
            return Err(io::Error::other(
                "The source changed while it was being copied. Try again.",
            ));
        }
        Ok((staging, before))
    }

    fn copy_then_publish(self, source: &Path, folder: &Path, target: &Path) -> io::Result<()> {
        let (staging, before) = self.stage_copy(source, folder)?;
        let staged = staging.path().join("image");
        platform::move_exclusive(&staged, target)?;
        if self == Self::Move {
            let remove_original = || {
                if crate::metadata::Revision::from(&source.symlink_metadata()?) != before {
                    return Err(io::Error::other("The source changed during the move."));
                }
                fs::remove_file(source)
            };
            remove_original().map_err(|e| {
                io::Error::other(format!(
                    "The copy is at {}. The source could not be removed: {e}",
                    target.display()
                ))
            })?;
        }
        Ok(())
    }
}

/// Make an independent file alongside the source, keeping the original extension.
pub(crate) fn duplicate(source: &Path) -> io::Result<PathBuf> {
    if !source.metadata()?.is_file() {
        return Err(io::Error::other("The source is no longer an image file."));
    }
    let folder = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let stem = source.file_stem().ok_or(io::ErrorKind::InvalidInput)?;
    let (staging, _) = Transfer::Copy.stage_copy(source, folder)?;
    let staged = staging.path().join("image");
    let mut permissions = staged.metadata()?.permissions();
    if permissions.readonly() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(permissions.mode() | 0o200);
        }
        #[cfg(windows)]
        {
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "This clears the Windows read-only attribute on the new copy."
            )]
            permissions.set_readonly(false);
        }
        fs::set_permissions(&staged, permissions)?;
    }
    let (base, first) = duplicate_series(stem);
    for number in first..=u64::MAX {
        let mut name = base.to_owned();
        name.push(" copy");
        if number > 1 {
            name.push(format!(" {number}"));
        }
        if let Some(ext) = source.extension() {
            name.push(".");
            name.push(ext);
        }
        let target = folder.join(name);
        if target.symlink_metadata().is_ok() {
            continue;
        }
        match platform::move_exclusive(&staged, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("No available name for the duplicate."))
}

fn duplicate_series(stem: &OsStr) -> (&OsStr, u64) {
    if let Some(text) = stem.to_str() {
        if let Some(base) = text.strip_suffix(" copy") {
            return (OsStr::new(base), 2);
        }
        if let Some((base, suffix)) = text.rsplit_once(" copy ")
            && let Ok(number) = suffix.parse::<u64>()
            && let Some(next) = number.checked_add(1)
        {
            return (OsStr::new(base), next);
        }
    }
    (stem, 1)
}

#[derive(Clone)]
pub(crate) struct Trashed {
    pub original: PathBuf,
    item: platform::TrashId,
}

pub(crate) fn trash(path: &Path) -> Result<Trashed, String> {
    ensure_file(path)?;
    let item = platform::trash(path)?;
    Ok(Trashed {
        original: path.to_owned(),
        item,
    })
}

impl Trashed {
    pub fn restore(&self) -> Result<(), String> {
        match self.original.symlink_metadata() {
            Ok(_) => {
                return Err(
                    "Another item already uses this name. Rename it before trying Undo again."
                        .into(),
                );
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        platform::restore(&self.item, &self.original)
    }
}

fn ensure_file(path: &Path) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err("The image is no longer available at this location.".into())
    }
}

pub(crate) fn valid_stem(stem: &str) -> bool {
    let reserved = cfg!(windows) && stem.contains(['\\', ':', '*', '?', '"', '<', '>', '|']);
    !(stem.trim().is_empty()
        || matches!(stem, "." | "..")
        || stem.contains(['/', '\0'])
        || reserved)
}

/// Edit only the stem so a rename preserves the original file format and extension.
pub(crate) fn rename(path: &Path, stem: &str) -> Result<PathBuf, String> {
    if !valid_stem(stem) {
        return Err("Enter a file name without path separators or reserved characters.".into());
    }
    let mut name = std::ffi::OsString::from(stem);
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    let target = path.with_file_name(name);
    ensure_file(path)?;
    if path != target {
        platform::move_exclusive(path, &target).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                "An item with that name already exists.".into()
            } else {
                e.to_string()
            }
        })?;
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn concurrent_duplicates_skip_occupied_names_and_are_independently_editable() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("İstanbul.final.PNG");
        let occupied = folder.path().join("İstanbul.final copy.PNG");
        fs::write(&source, b"source with embedded metadata").unwrap();
        fs::create_dir(&occupied).unwrap();
        let permissions = source.metadata().unwrap().permissions();
        let mut read_only = permissions.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&source, read_only).unwrap();

        let mut copies = std::thread::scope(|scope| {
            let other = scope.spawn(|| duplicate(&source).unwrap());
            [duplicate(&source).unwrap(), other.join().unwrap()]
        });
        copies.sort();
        assert_eq!(
            copies,
            [
                folder.path().join("İstanbul.final copy 2.PNG"),
                folder.path().join("İstanbul.final copy 3.PNG")
            ]
        );
        assert!(source.metadata().unwrap().permissions().readonly());
        fs::set_permissions(&source, permissions).unwrap();
        assert_eq!(fs::read(&copies[0]).unwrap(), fs::read(&source).unwrap());
        fs::write(&copies[0], b"edited").unwrap();
        assert_eq!(fs::read(&copies[1]).unwrap(), fs::read(&source).unwrap());
        let next = duplicate(&copies[0]).unwrap();
        assert_eq!(next, folder.path().join("İstanbul.final copy 4.PNG"));
        assert_eq!(fs::read(next).unwrap(), b"edited");
        assert!(occupied.is_dir());
    }

    #[test]
    fn copying_and_moving_keep_original_bytes_and_protect_occupied_destinations() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("Favourite");
        fs::create_dir(&destination).unwrap();
        let name = "İstanbul 01.PNG";
        let source = root.path().join(name);
        let target = destination.join(name);
        let bytes = b"original file with embedded metadata";
        fs::write(&source, bytes).unwrap();

        assert_eq!(
            Transfer::Copy.to_folder(&source, &destination).unwrap(),
            target
        );
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&target).unwrap(), bytes);
        fs::write(&target, b"existing").unwrap();
        for action in [Transfer::Copy, Transfer::Move] {
            assert!(action.to_folder(&source, root.path()).is_err());
            assert!(action.to_folder(&source, &destination).is_err());
            assert!(
                action
                    .to_folder(&source, &root.path().join("gone"))
                    .is_err()
            );
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert_eq!(fs::read(&target).unwrap(), b"existing");
        }
        fs::remove_file(&target).unwrap();
        assert_eq!(
            Transfer::Move.to_folder(&source, &destination).unwrap(),
            target
        );
        assert!(!source.exists());
        assert_eq!(fs::read(&target).unwrap(), bytes);
    }

    #[test]
    fn cross_volume_move_publishes_before_removing_the_source() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("volume");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("one.jpg");
        let target = folder.join("one.jpg");
        fs::write(&source, b"source").unwrap();
        fs::write(&target, b"existing").unwrap();
        assert!(
            Transfer::Move
                .copy_then_publish(&source, &folder, &target)
                .is_err()
        );
        assert_eq!(fs::read(&source).unwrap(), b"source");
        assert_eq!(fs::read(&target).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_file(&target).unwrap();
        Transfer::Move
            .copy_then_publish(&source, &folder, &target)
            .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"source");
        assert!(!source.exists());
    }

    #[test]
    fn rename_preserves_extension_and_rejects_collisions_and_paths() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("old.name.PNG");
        let taken = dir.path().join("taken.PNG");
        fs::write(&image, b"source").unwrap();
        fs::write(&taken, b"other").unwrap();
        for stem in ["taken", "../escape", ".", "  "] {
            assert!(rename(&image, stem).is_err());
            assert_eq!(fs::read(&image).unwrap(), b"source");
        }
        let new = rename(&image, "İstanbul 2").unwrap();
        assert_eq!(new.file_name().unwrap(), "İstanbul 2.PNG");
        let case_change = rename(&new, "İSTANBUL 2").unwrap();
        assert_eq!(fs::read(case_change).unwrap(), b"source");
        assert!(!image.exists());
        assert_eq!(fs::read(taken).unwrap(), b"other");
    }

    #[test]
    #[ignore = "uses the desktop user's native Trash"]
    fn native_trash_and_undo_preserve_file_and_refuse_collision() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!(
            "Seyir Undo test {}.png",
            dir.path().file_name().unwrap().to_string_lossy()
        );
        let image = dir.path().join(name);
        fs::write(&image, b"original").unwrap();
        let receipt = trash(&image).unwrap();
        assert!(!image.exists());
        fs::write(&image, b"replacement").unwrap();
        assert!(receipt.restore().is_err());
        assert_eq!(fs::read(&image).unwrap(), b"replacement");
        fs::rename(&image, dir.path().join("replacement.png")).unwrap();
        receipt.restore().unwrap();
        assert_eq!(fs::read(image).unwrap(), b"original");
    }
}
