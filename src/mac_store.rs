//! Mac App Store only. Paths are display/history data, never permission grants.
//! Keep scoped URLs alive while background workers may still use their paths.
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{
    NSData, NSFileManager, NSHomeDirectory, NSSearchPathDirectory, NSSearchPathDomainMask, NSURL,
    NSURLBookmarkCreationOptions as Create, NSURLBookmarkResolutionOptions as Resolve,
};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

pub(crate) fn support_dir() -> PathBuf {
    PathBuf::from(NSHomeDirectory().to_string()).join("Library/Application Support/Seyir Store")
}

// The same document is staged for GitHub Pages. The in-app version also
// works without network access and before a public site is available.
pub(crate) fn open_support() -> bool {
    let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/Support/index.html")))
    else {
        return false;
    };
    path.is_file()
        && NSURL::from_file_path(path)
            .is_some_and(|url| objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url))
}

struct ScopedUrl(Retained<NSURL>);

impl Drop for ScopedUrl {
    fn drop(&mut self) {
        // SAFETY: one retained URL per successful start, balanced exactly once.
        unsafe { self.0.stopAccessingSecurityScopedResource() };
    }
}

fn bookmark(url: &NSURL) -> io::Result<Vec<u8>> {
    url.bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
        Create::WithSecurityScope,
        None,
        None,
    )
    .map(|data| data.to_vec())
    .map_err(|e| io::Error::other(e.to_string()))
}

fn resolve(data: &[u8], expected: &Path) -> Option<(ScopedUrl, bool)> {
    let mut stale = Bool::NO;
    // SAFETY: stale is writable throughout resolution. Do not mount offline
    // drives or show system UI in response to opening the history menu.
    let url = unsafe {
        NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            &NSData::with_bytes(data),
            Resolve::WithSecurityScope | Resolve::WithoutUI | Resolve::WithoutMounting,
            None,
            &mut stale,
        )
    }
    .ok()?;
    let resolved = url.to_file_path()?;
    // SAFETY: this URL was resolved with WithSecurityScope and stays retained.
    if !unsafe { url.startAccessingSecurityScopedResource() } {
        return None;
    }
    let scope = ScopedUrl(url);
    // Verify identity while the scope is active. A different path spelling
    // (or a symlink) must resolve to the exact same item.
    if !crate::work::same_path(&resolved, expected)
        && !crate::work::same_path(
            &resolved.canonicalize().ok()?,
            &expected.canonicalize().ok()?,
        )
    {
        return None;
    }
    Some((scope, stale.as_bool()))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Grant {
    path: Vec<u8>,
    data: Vec<u8>,
}

impl Grant {
    fn path(&self) -> &Path {
        Path::new(std::ffi::OsStr::from_bytes(&self.path))
    }

    fn referenced(&self, favourites: &[PathBuf], recents: &[PathBuf]) -> bool {
        let path = self.path();
        favourites.iter().any(|f| crate::work::same_path(f, path))
            || recents.iter().any(|p| {
                crate::work::same_path(p, path)
                    || p.parent()
                        .is_some_and(|folder| crate::work::same_path(folder, path))
            })
    }
}

#[derive(Default)]
pub(crate) struct Access {
    picks: Weak<HashSet<PathBuf>>,
    picked_sources: HashSet<PathBuf>,
    store: Option<PathBuf>,
    grants: Vec<Grant>,
    active: HashMap<PathBuf, ScopedUrl>,
}

impl Access {
    pub(crate) fn load() -> Self {
        Self::at(crate::path_list::config_path("access.json"))
    }

    fn at(store: Option<PathBuf>) -> Self {
        let grants = store
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            store,
            grants,
            ..Self::default()
        }
    }

    fn save(&self) -> io::Result<()> {
        let Some(path) = &self.store else {
            return Ok(());
        };
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing settings folder"))?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(file.as_file_mut(), &self.grants)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    // Called only for successfully opened, non-private history and explicit
    // favourites. Reuse a folder grant when browsing thousands of photographs.
    pub(crate) fn remember(&mut self, path: &Path, folder: bool) -> io::Result<()> {
        if self.store.is_none() || !path.is_absolute() {
            return Ok(());
        }
        let url = if folder {
            NSURL::from_directory_path(path)
        } else {
            NSURL::from_file_path(path)
        }
        .ok_or_else(|| io::Error::other("Invalid bookmark path"))?;
        let data = bookmark(&url)?;
        let grant = Grant {
            path: path.as_os_str().as_bytes().to_vec(),
            data,
        };
        if let Some(previous) = self
            .grants
            .iter_mut()
            .find(|g| crate::work::same_path(g.path(), path))
        {
            *previous = grant;
        } else {
            self.grants.push(grant);
        }
        self.save()
    }

    pub(crate) fn record_image(&mut self, image: &Path) {
        if self.store.is_none()
            || self.grants.iter().any(|g| {
                image
                    .parent()
                    .is_some_and(|folder| crate::work::same_path(g.path(), folder))
            })
        {
            return;
        }
        let folder = image.parent().filter(|p| fs::read_dir(p).is_ok());
        let path = folder.unwrap_or(image);
        if !self
            .grants
            .iter()
            .any(|g| crate::work::same_path(g.path(), path))
            && let Err(e) = self.remember(path, folder.is_some())
        {
            eprintln!("Could not remember image access: {e}");
        }
    }

    // A marked photo can outlive its Recent Images entry. Retain only grants
    // already provided by the user, including the containing archive or folder.
    pub(crate) fn protect_picks(&mut self, picks: &Arc<HashSet<PathBuf>>) {
        let snapshot = Arc::downgrade(picks);
        if self.picks.ptr_eq(&snapshot) {
            return;
        }
        self.picked_sources.clear();
        for path in picks.iter() {
            self.picked_sources.insert(path.clone());
            if let Some(parent) = path.parent() {
                self.picked_sources.insert(parent.to_path_buf());
                if parent
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("cbz"))
                    && let Some(folder) = parent.parent()
                {
                    self.picked_sources.insert(folder.to_path_buf());
                }
            }
        }
        self.picks = snapshot;
    }

    pub(crate) fn prune(&mut self, favourites: &[PathBuf], recents: &[PathBuf]) {
        let before = self.grants.len();
        self.grants.retain(|g| {
            self.picked_sources.contains(g.path()) || g.referenced(favourites, recents)
        });
        // Keep the active scope for the current session. Clearing history
        // must never revoke access in the middle of a decode or export.
        if before != self.grants.len()
            && let Err(e) = self.save()
        {
            eprintln!("Could not clear saved access: {e}");
        }
    }

    pub(crate) fn restore(&mut self, path: &Path) {
        if self.grants.is_empty() {
            return;
        }
        // The user may have granted the parent folder after opening one
        // photo. Prefer that grant so reopening the photo restores browsing.
        for root in path.ancestors().skip(1).chain(std::iter::once(path)) {
            if self.active.contains_key(root) {
                return;
            }
            let Some(grant) = self
                .grants
                .iter_mut()
                .find(|g| crate::work::same_path(g.path(), root))
            else {
                continue;
            };
            if let Some((url, stale)) = resolve(&grant.data, root) {
                if stale && let Ok(data) = bookmark(&url.0) {
                    grant.data = data;
                    if let Err(e) = self.save() {
                        eprintln!("Could not refresh saved access: {e}");
                    }
                }
                self.active.insert(root.to_owned(), url);
                return;
            }
        }
    }
}

// A Save panel can grant access to a single URL, without permission to
// create a neighbouring temp file. Ask Foundation for staging space on
// that volume. Keep atomic publish, collision and revision checks intact.
pub(crate) struct ReplacementDir(PathBuf);

impl Drop for ReplacementDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

pub(crate) fn staging_file(
    target: &Path,
    parent: &Path,
    replace: bool,
) -> io::Result<(Option<ReplacementDir>, tempfile::NamedTempFile)> {
    let stage = |folder: &Path| {
        if replace {
            tempfile::NamedTempFile::new_in(folder)
        } else {
            crate::file_ops::stage_document(folder)
        }
    };
    match stage(parent) {
        Ok(file) => return Ok((None, file)),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
        Err(e) => return Err(e),
    }
    let url = NSURL::from_file_path(target).ok_or_else(|| io::Error::other("Invalid save path"))?;
    let dir = NSFileManager::defaultManager()
        .URLForDirectory_inDomain_appropriateForURL_create_error(
            NSSearchPathDirectory::ItemReplacementDirectory,
            NSSearchPathDomainMask::UserDomainMask,
            Some(&url),
            true,
        )
        .map_err(|e| io::Error::other(e.to_string()))?;
    let dir = ReplacementDir(
        dir.to_file_path()
            .ok_or_else(|| io::Error::other("Invalid staging path"))?,
    );
    let file = stage(&dir.0)?;
    Ok((Some(dir), file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{file_ops, output, work};

    #[test]
    fn clearing_history_retains_favourites_and_explicit_picks() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("grants.json");
        let favourite = PathBuf::from("/Photos/Holiday");
        let recent = PathBuf::from("/Photos/Other/one.png");
        let mut access = Access::at(Some(file.clone()));
        for path in [&favourite, &recent, Path::new("/Photos/Gone")] {
            access.grants.push(Grant {
                path: path.as_os_str().as_bytes().to_vec(),
                data: vec![1],
            });
        }
        access.prune(
            std::slice::from_ref(&favourite),
            std::slice::from_ref(&recent),
        );
        let mut marks = Arc::new(HashSet::from([recent]));
        access.protect_picks(&marks);
        access.prune(std::slice::from_ref(&favourite), &[]);
        assert_eq!(access.grants.len(), 2);
        Arc::make_mut(&mut marks).clear();
        access.protect_picks(&marks);
        assert_eq!(access.grants.len(), 2);
        access.prune(std::slice::from_ref(&favourite), &[]);
        let mut reopened = Access::at(Some(file.clone()));
        assert_eq!(reopened.grants.len(), 1);
        assert_eq!(reopened.grants[0].path(), favourite);
        reopened.prune(&[], &[]);
        assert!(Access::at(Some(file)).grants.is_empty());
    }

    #[test]
    #[ignore = "run via scripts/test-macos-store.sh in a signed App Sandbox"]
    fn signed_container_round_trip() {
        let root = support_dir();
        assert!(
            root.to_string_lossy()
                .contains("/Containers/io.github.gokcol.seyir.store.tests/Data/"),
            "Unexpected container: {root:?}"
        );
        let outside = PathBuf::from(std::env::var_os("SEYIR_TEST_CANARY").unwrap());
        assert_eq!(
            fs::read(&outside).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            fs::OpenOptions::new()
                .write(true)
                .open(&outside)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let fixture = root.join(outside.file_name().unwrap());
        let album = fixture.join("Album");
        let picture = album.join("Gökyüzü.png");
        let store = fixture.join("access.json");
        if std::env::var("SEYIR_TEST_PHASE").unwrap() == "save" {
            assert!(!fixture.exists());
            fs::create_dir_all(&album).unwrap();
            image::RgbaImage::from_pixel(6, 4, image::Rgba([30, 40, 50, 255]))
                .save(&picture)
                .unwrap();
            let mut access = Access::at(Some(store));
            access.remember(&picture, false).unwrap();
            access.remember(&album, true).unwrap();
            access.record_image(&picture);
            assert_eq!(access.grants.len(), 2);
            return;
        }
        let mut access = Access::at(Some(store));
        access.restore(&picture);
        assert!(access.active.contains_key(&album));
        assert_eq!(work::folder(&album).unwrap().len(), 1);
        let original = image::open(&picture).unwrap().into_rgba8();
        let duplicate = file_ops::duplicate(&picture).unwrap();
        let renamed = file_ops::rename(&duplicate, "Edited").unwrap();
        let mut edit = original.clone();
        edit.get_pixel_mut(0, 0).0[0] = 255;
        output::save_original(&renamed, &original, &edit, 0.).unwrap();
        let other = fixture.join("Other");
        fs::create_dir(&other).unwrap();
        let moved = file_ops::Transfer::Move
            .to_folder(&renamed, &other)
            .unwrap();
        let copied = file_ops::Transfer::Copy.to_folder(&moved, &album).unwrap();
        assert_eq!(image::open(&copied).unwrap().into_rgba8(), edit);
        assert_eq!(image::open(&picture).unwrap().into_rgba8(), original);
        assert!(file_ops::Transfer::Copy.to_folder(&moved, &album).is_err());
        drop(access);
        fs::remove_dir_all(fixture).unwrap();
    }
}
