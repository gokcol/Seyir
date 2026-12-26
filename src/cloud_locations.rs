//! Local sync locations. Discovery runs on the Locations worker and never opens
//! a user's photos, enumerates the contents of sync roots, or signs in.
use super::{Path, PathBuf, path_name};

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

pub(super) fn label(path: &Path) -> String {
    let name = path_name(path);
    match name.as_str() {
        "com~apple~CloudDocs" | "iCloudDrive" => return "iCloud Drive".into(),
        "GoogleDrive" => return "Google Drive".into(),
        _ => {}
    }
    #[cfg(windows)]
    if path.parent().is_none() {
        return format!("Google Drive ({})", name.trim_end_matches('\\'));
    }
    for (prefix, provider) in [
        ("GoogleDrive-", "Google Drive"),
        ("OneDrive-", "OneDrive"),
        ("Dropbox-", "Dropbox"),
    ] {
        if let Some(account) = name.strip_prefix(prefix).filter(|s| !s.is_empty()) {
            return format!("{provider} · {account}");
        }
    }
    name
}

fn add(roots: &mut Vec<PathBuf>, path: PathBuf) {
    if !path.is_absolute() || roots.iter().any(|p| same_path(p, &path)) || !path.is_dir() {
        return;
    }
    roots.push(path);
}

#[cfg(any(target_os = "macos", test))]
fn mac_roots(home: &Path) -> Vec<PathBuf> {
    let library = home.join("Library");
    let mut roots = vec![];
    add(
        &mut roots,
        library.join("Mobile Documents/com~apple~CloudDocs"),
    );
    if let Ok(entries) = std::fs::read_dir(library.join("CloudStorage")) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with('.') && !name.ends_with(" (Old)") {
                add(&mut roots, entry.path());
            }
        }
    }
    roots
}

#[cfg(any(windows, test))]
fn windows_roots(
    registered: Vec<PathBuf>,
    fallback: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = vec![];
    for path in registered.into_iter().chain(fallback) {
        add(&mut roots, path);
    }
    roots
}

#[cfg(windows)]
fn registered() -> Vec<PathBuf> {
    use windows::{
        Storage::Provider::StorageProviderSyncRootManager,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };
    // SAFETY: dedicated background thread. All WinRT objects are dropped
    // before balancing the successful initialization on this same thread.
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return vec![];
    }
    let mut paths = Vec::new();
    if let Ok(roots) = StorageProviderSyncRootManager::GetCurrentSyncRoots() {
        for root in roots {
            if let Ok(path) = root.Path().and_then(|folder| folder.Path()) {
                paths.push(PathBuf::from(path.to_os_string()));
            }
        }
    }
    // SAFETY: paired with the successful RoInitialize above.
    unsafe { RoUninitialize() };
    paths
}

#[cfg(any(windows, test))]
fn google_volume(name: &str, filesystem: &str) -> bool {
    filesystem.eq_ignore_ascii_case("DriveFS") || name.eq_ignore_ascii_case("Google Drive")
}

#[cfg(windows)]
fn streamed_drive(path: &Path) -> bool {
    use windows::{
        Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW},
        core::{HSTRING, PCWSTR},
    };
    let root = HSTRING::from(path.as_os_str());
    let ptr = PCWSTR(root.as_ptr());
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: root is a live, NUL-terminated drive root. Skip network drives,
    // empty card readers and optical media before querying volume information.
    if unsafe { GetDriveTypeW(ptr) } != DRIVE_FIXED {
        return false;
    }
    let mut label = [0; 261];
    let mut fs = [0; 261];
    // SAFETY: both writable buffers include space for the terminator.
    if unsafe { GetVolumeInformationW(ptr, Some(&mut label), None, None, None, Some(&mut fs)) }
        .is_err()
    {
        return false;
    }
    let text = |buf: &[u16]| {
        String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
    };
    google_volume(&text(&label), &text(&fs))
}

pub(super) fn detect(drives: &[PathBuf]) -> Vec<PathBuf> {
    let home = directories::UserDirs::new().map(|d| d.home_dir().to_owned());
    #[cfg(target_os = "macos")]
    let mut roots = home.as_deref().map(mac_roots).unwrap_or_default();
    #[cfg(windows)]
    let mut roots = {
        let mut fallback: Vec<_> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect();
        if let Some(home) = home {
            fallback.extend(["iCloudDrive", "Dropbox"].map(|folder| home.join(folder)));
        }
        windows_roots(registered(), fallback)
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut roots: Vec<PathBuf> = vec![];
    for drive in drives {
        #[cfg(windows)]
        if streamed_drive(drive) {
            add(&mut roots, drive.clone());
        }
        #[cfg(target_os = "macos")]
        if drive.starts_with("/Volumes")
            && matches!(
                drive.file_name().and_then(|s| s.to_str()),
                Some("GoogleDrive" | "Google Drive" | "Dropbox" | "OneDrive")
            )
        {
            add(&mut roots, drive.clone());
        }
    }
    roots.sort_by_cached_key(|p| label(p).to_lowercase());
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mac_discovery_keeps_multiple_accounts_and_skips_stale_and_hidden_items() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        assert!(mac_roots(home).is_empty());
        let cloud = home.join("Library/CloudStorage");
        let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
        fs::create_dir_all(&icloud).unwrap();
        for folder in [
            "OneDrive-Home",
            "OneDrive-Team",
            "GoogleDrive-test",
            "Dropbox",
            "Other Provider",
            ".metadata",
            "Dropbox (Old)",
            "Dropbox/Photos",
        ] {
            fs::create_dir_all(cloud.join(folder)).unwrap();
        }
        fs::write(cloud.join("not-a-provider.txt"), b"").unwrap();
        let mut names: Vec<_> = mac_roots(home).iter().map(|p| label(p)).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Dropbox",
                "Google Drive · test",
                "OneDrive · Home",
                "OneDrive · Team",
                "Other Provider",
                "iCloud Drive"
            ]
        );
        fs::remove_dir(cloud.join("OneDrive-Team")).unwrap();
        assert_eq!(mac_roots(home).len(), 5);
    }

    #[test]
    fn windows_discovery_merges_registered_and_fallback_folders_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("OneDrive - Team");
        let personal = dir.path().join("OneDrive");
        let apple = dir.path().join("iCloudDrive");
        for folder in [&work, &personal, &apple] {
            fs::create_dir(folder).unwrap();
        }
        let roots = windows_roots(
            vec![work.clone(), dir.path().join("disconnected"), apple.clone()],
            [
                personal.clone(),
                work.clone(),
                personal.clone(),
                PathBuf::from("relative"),
            ],
        );
        assert_eq!(roots, [work, apple, personal]);
        assert_eq!(label(&roots[1]), "iCloud Drive");
        assert!(google_volume("Work", "DriveFS"));
        assert!(google_volume("Google Drive", "FAT32"));
        assert!(!google_volume("Google Drive Backup", "NTFS"));
    }
}
