//! Per-user history of successfully opened images.
use crate::path_list;
use std::{
    io,
    path::{Path, PathBuf},
};

const MAX_RECENT_IMAGES: usize = 12;

#[derive(Default)]
pub(super) struct Recents {
    store: Option<PathBuf>,
    paths: Vec<PathBuf>,
    pending: Vec<PathBuf>,
}

impl Recents {
    pub(super) fn load() -> Self {
        path_list::config_path("recent-images")
            .map(Self::at)
            .unwrap_or_default()
    }

    fn at(store: PathBuf) -> Self {
        let paths = match path_list::read_paths(&store, MAX_RECENT_IMAGES) {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("Could not read recent images: {error}");
                Vec::new()
            }
        };
        Self {
            store: Some(store),
            paths,
            pending: Vec::new(),
        }
    }

    pub(super) fn record(&mut self, path: &Path) -> io::Result<()> {
        if !path.is_absolute()
            || (self.pending.is_empty() && self.paths.first().is_some_and(|first| first == path))
        {
            return Ok(());
        }
        move_to_front(&mut self.paths, path);
        if let Some(store) = &self.store {
            move_to_front(&mut self.pending, path);
            self.paths = path_list::update(store, MAX_RECENT_IMAGES, |paths| {
                for path in self.pending.iter().rev() {
                    move_to_front(paths, path);
                }
            })?;
            self.pending.clear();
        }
        Ok(())
    }

    pub(super) fn clear(&mut self) -> io::Result<()> {
        if let Some(store) = &self.store {
            path_list::update(store, MAX_RECENT_IMAGES, Vec::clear)?;
        }
        self.paths.clear();
        self.pending.clear();
        Ok(())
    }
    pub(super) fn forget_group(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) -> io::Result<()> {
        let remove = |paths: &mut Vec<PathBuf>| paths.retain(|p| !changes.contains_key(p));
        remove(&mut self.pending);
        remove(&mut self.paths);
        if let Some(store) = &self.store {
            self.paths = path_list::update(store, MAX_RECENT_IMAGES, remove)?;
        }
        Ok(())
    }
    pub(super) fn forget(&mut self, path: &Path) -> io::Result<()> {
        self.paths.retain(|p| p != path);
        self.pending.retain(|p| p != path);
        if let Some(store) = &self.store {
            self.paths = path_list::update(store, MAX_RECENT_IMAGES, |paths| {
                paths.retain(|p| p != path)
            })?;
        }
        Ok(())
    }

    pub(super) fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub(super) fn available(&self) -> impl Iterator<Item = &Path> {
        self.paths
            .iter()
            .map(PathBuf::as_path)
            .filter(|path| match path.metadata() {
                Ok(metadata) => metadata.is_file(),
                // A saved bookmark is resolved only when the user opens the item.
                Err(e) => cfg!(mac_app_store) && e.kind() == io::ErrorKind::PermissionDenied,
            })
    }
}

fn move_to_front(paths: &mut Vec<PathBuf>, path: &Path) {
    paths.retain(|candidate| candidate != path);
    paths.insert(0, path.to_owned());
    paths.truncate(MAX_RECENT_IMAGES);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    #[test]
    fn preserves_paths_and_merges_history_from_multiple_viewers() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("recent-images");
        let mut main = Recents::at(store.clone());
        let mut another = Recents::at(store.clone());
        let first = directory.path().join("İstanbul 🖼️.png");
        let second = directory.path().join("Çiçek.png");
        fs::write(&first, []).unwrap();
        fs::write(&second, []).unwrap();
        main.record(&first).unwrap();
        another.record(&second).unwrap();
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_IMAGES).unwrap(),
            [second.clone(), first.clone()]
        );
        another.record(&first).unwrap();
        fs::remove_file(&second).unwrap();

        let mut reopened = Recents::at(store.clone());
        assert_eq!(reopened.available().collect::<Vec<_>>(), [first.as_path()]);
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_IMAGES).unwrap(),
            [first, second]
        );
        for i in 0..MAX_RECENT_IMAGES {
            reopened
                .record(&directory.path().join(format!("Image {i}.png")))
                .unwrap();
        }
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_IMAGES)
                .unwrap()
                .len(),
            MAX_RECENT_IMAGES
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_newlines_and_non_unicode_bytes_in_native_paths() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("recent-images");
        let image = directory
            .path()
            .join(OsString::from_vec(b"Line\n\xff name.png".to_vec()));
        Recents::at(store.clone()).record(&image).unwrap();
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_IMAGES).unwrap(),
            [image]
        );
    }
}
