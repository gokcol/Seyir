//! Coalesced workers keep file I/O and decoding out of the UI event loop.
use crate::decode::{self, Decoded};
use std::{
    cmp::Ordering,
    collections::VecDeque,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::SystemTime,
};
use unicode_normalization::{UnicodeNormalization, is_nfc};

// Only for read-only operations. A timed-out OS codec may still be
// unwinding, so never let a string of bad inputs spawn unlimited threads.
pub(crate) fn bounded_read<T: Send + 'static>(
    deadline: std::time::Duration,
    read: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Relaxed);
        }
    }
    ACTIVE
        .fetch_update(Relaxed, Relaxed, |n| (n < 24).then_some(n + 1))
        .map_err(|_| "Image decoders are busy. Try again shortly.")?;
    let slot = Slot;
    let language = crate::i18n::current();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    thread::Builder::new()
        .name("image-read".into())
        .spawn(move || {
            language.activate();
            let _slot = slot;
            let _ = tx.send(read());
        })
        .map_err(|error| error.to_string())?;
    rx.recv_timeout(deadline).map_err(|e| match e {
        std::sync::mpsc::RecvTimeoutError::Timeout => "Image decoding timed out. Try again.",
        _ => "This image decoder stopped unexpectedly.",
    })?
}

type Runner<T> = Box<dyn FnMut(T, &dyn Fn() -> bool) + Send>;

struct Pending<T> {
    // Opening the viewer doesn't need every thumbnail, metadata, collage
    // and export worker. Hand off the runner exactly once, on first use.
    idle: Option<Runner<T>>,
    job: Option<T>,
    closed: bool,
}

/// Each worker keeps only the newest queued request while its current job finishes.
pub struct Latest<T> {
    pending: Arc<(Mutex<Pending<T>>, Condvar)>,
}

impl<T: Send + 'static> Latest<T> {
    pub fn start(mut run: impl FnMut(T) + Send + 'static) -> Self {
        Self::cancellable(move |job, _| run(job))
    }

    pub(crate) fn cancellable(run: impl FnMut(T, &dyn Fn() -> bool) + Send + 'static) -> Self {
        let pending = Arc::new((
            Mutex::new(Pending {
                idle: Some(Box::new(run)),
                job: None,
                closed: false,
            }),
            Condvar::new(),
        ));
        Self { pending }
    }

    pub fn submit(&self, job: T) {
        let Ok(mut state) = self.pending.0.lock() else {
            return;
        };
        state.job = Some(job);
        let Some(mut run) = state.idle.take() else {
            self.pending.1.notify_one();
            return;
        };
        drop(state);
        let thread_pending = Arc::clone(&self.pending);
        thread::spawn(move || {
            let (lock, wake) = &*thread_pending;
            loop {
                let Ok(guard) = lock.lock() else { break };
                let Ok(mut state) =
                    wake.wait_while(guard, |state| !state.closed && state.job.is_none())
                else {
                    break;
                };
                if state.closed {
                    break;
                }
                if let Some(job) = state.job.take() {
                    drop(state);
                    // Isolate one failed job from the rest of the queue.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        run(job, &|| {
                            lock.lock().map_or(true, |s| s.closed || s.job.is_some())
                        });
                    }));
                }
            }
        });
    }
}

impl<T> Drop for Latest<T> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.pending.0.lock() {
            state.closed = true;
            state.job = None;
            self.pending.1.notify_one();
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
}

impl Stamp {
    pub(crate) fn new(meta: &fs::Metadata) -> Self {
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(meta),
        }
    }
}

fn stamp(path: &Path) -> Result<Stamp, String> {
    let metadata = crate::archive::source(path)
        .metadata()
        .map_err(|error| format!("Cannot read image: {error}"))?;
    if !metadata.is_file() {
        return Err("Choose an image file.".into());
    }
    Ok(Stamp::new(&metadata))
}

struct Cached {
    path: PathBuf,
    stamp: Stamp,
    image: Arc<Decoded>,
}

#[derive(Default)]
pub struct ImageCache {
    entries: VecDeque<Cached>,
    // Foreground and speculative workers may request the very same file.
    // Synchronize only that path, never block a different photo behind it.
    in_flight: std::collections::HashMap<PathBuf, std::sync::Weak<Mutex<()>>>,
    bytes: usize,
}

impl ImageCache {
    pub(crate) fn trim_images(&mut self, limit: usize) {
        while self.bytes > limit
            && let Some(item) = self.entries.pop_front()
        {
            self.bytes -= item.image.pixels.as_raw().len();
        }
    }
    const BUDGET: usize = 144 * 1024 * 1024;

    // Check the directory entry outside the lock. Never make other photos
    // wait for a slow volume or for a thumbnail being resampled.
    pub(crate) fn cached(cache: &Mutex<Self>, path: &Path) -> Option<Arc<Decoded>> {
        let (before, image) = {
            let state = cache.lock().ok()?;
            let entry = state.entries.iter().find(|e| e.path == path)?;
            (entry.stamp, entry.image.clone())
        };
        (stamp(path).ok()? == before).then_some(image)
    }

    pub fn load(cache: &Mutex<Self>, path: &Path) -> Result<Arc<Decoded>, String> {
        Self::load_with(cache, path, |_, _| {})
    }
    pub(crate) fn load_with(
        cache: &Mutex<Self>,
        path: &Path,
        mut observed: impl FnMut(Stamp, bool),
    ) -> Result<Arc<Decoded>, String> {
        let ticket = {
            let mut state = cache.lock().map_err(|_| "Image cache unavailable")?;
            state.in_flight.retain(|_, job| job.strong_count() != 0);
            let entry = state.in_flight.entry(path.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let ticket = Arc::new(Mutex::new(()));
                *entry = Arc::downgrade(&ticket);
                ticket
            })
        };
        let _loading = ticket.lock().map_err(|_| "Image load interrupted")?;
        let before = stamp(path)?;
        if let Ok(mut cache) = cache.lock()
            && let Some(index) = cache
                .entries
                .iter()
                .position(|item| item.path == path && item.stamp == before)
            && let Some(item) = cache.entries.remove(index)
        {
            let image = Arc::clone(&item.image);
            cache.entries.push_back(item);
            drop(cache);
            observed(before, false);
            return Ok(image);
        }
        observed(before, true);
        let input = path.to_owned();
        let image = Arc::new(
            bounded_read(std::time::Duration::from_secs(45), move || {
                decode::decode(&input)
            })
            .map_err(|cause| {
                let hint = if decode::online_only(path) {
                    "Download this file to your device and retry."
                } else if !crate::archive::source(path).exists() {
                    "Check that the folder or drive is available."
                } else if cause.contains(crate::i18n::tr(decode::CODEC_HINT)) {
                    return cause;
                } else {
                    "Check that the image is complete and readable."
                };
                format!("{hint}\n{cause}")
            })?,
        );
        if stamp(path)? != before {
            return Err("The image changed while opening. Open it again to refresh.".into());
        }
        let bytes = image.pixels.as_raw().len();
        if bytes > Self::BUDGET {
            if let Ok(mut state) = cache.lock() {
                state.trim_images(0);
            }
        } else if let Ok(mut cache) = cache.lock() {
            if let Some(index) = cache.entries.iter().position(|item| item.path == path)
                && let Some(item) = cache.entries.remove(index)
            {
                cache.bytes -= item.image.pixels.as_raw().len();
            }
            while (cache.bytes + bytes > Self::BUDGET || cache.entries.len() >= 5)
                && let Some(item) = cache.entries.pop_front()
            {
                cache.bytes -= item.image.pixels.as_raw().len();
            }
            cache.bytes += bytes;
            cache.entries.push_back(Cached {
                path: path.to_owned(),
                stamp: before,
                image: image.clone(),
            });
        }
        Ok(image)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Sort {
    #[default]
    Name,
    Modified,
    Taken,
}

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub directory: bool,
    pub(crate) edited: bool,
    pub(crate) archive_member: bool,
    pub(crate) online_only: bool,
    pub(crate) taken: Option<chrono::NaiveDateTime>,
    pub(crate) modified: Option<SystemTime>,
}

impl Entry {
    pub(crate) fn selected(path: PathBuf) -> Self {
        Self {
            name: display_name(path.file_name().unwrap_or_default()),
            path,
            directory: false,
            edited: false,
            archive_member: false,
            online_only: false,
            taken: None,
            modified: None,
        }
    }
}
// The search query is normalized once. Avoid allocating a lowercase String for
// every filename in large camera folders, retaining Unicode casing elsewhere.
pub(crate) fn name_matches(name: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if name.is_ascii() && query.is_ascii() {
        return name
            .as_bytes()
            .windows(query.len())
            .any(|s| s.eq_ignore_ascii_case(query.as_bytes()));
    }
    name.to_lowercase().contains(query)
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    #[cfg(target_os = "macos")]
    if let (Some(a), Some(b)) = (left.to_str(), right.to_str()) {
        if a.is_ascii() && b.is_ascii() {
            return false;
        }
        return a.nfc().eq(b.nfc());
    }
    false
}

pub fn display_name(name: &OsStr) -> String {
    let text = name.to_string_lossy();
    if text.is_ascii() || is_nfc(&text) {
        text.into_owned()
    } else {
        text.nfc().collect()
    }
}

#[cfg(test)]
pub fn folder(path: &Path) -> Result<Vec<Entry>, String> {
    scan_folder(path, Sort::Name, false, || false)
}

/// Scan and sort once on the indexing worker. Superseded jobs never reach the UI.
pub fn scan_folder(
    path: &Path,
    order: Sort,
    show_hidden: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Entry>, String> {
    if crate::archive::is_archive(path) {
        let mut entries = crate::archive::scan(path)?;
        if order == Sort::Taken {
            read_dates(&mut entries, &cancelled);
        }
        sort_entries(&mut entries, order);
        return Ok(entries);
    }
    crate::archive::leave();
    scan_directory(path, order, show_hidden, cancelled)
}

// The switch controls folder visibility only. Keep individual image
// eligibility and explicitly opened paths independent of it.
fn hidden_folder(entry: &fs::DirEntry) -> bool {
    if entry.file_name().as_encoded_bytes().starts_with(b".") {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
        entry
            .metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0)
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        entry
            .metadata()
            .is_ok_and(|m| m.st_flags() & libc::UF_HIDDEN != 0)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

// An independent preview of a favourite must not evict the open archive.
pub(crate) fn scan_directory(
    path: &Path,
    order: Sort,
    show_hidden: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Entry>, String> {
    let folders = fs::read_dir(path).map_err(|error| format!("Cannot open folder: {error}"))?;
    let mut entries = Vec::new();
    for entry in folders.flatten() {
        if cancelled() {
            return Ok(Vec::new());
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Keep folder browsing shallow. Links to files and folders are resolved on demand.
        let directory = kind.is_dir() || (kind.is_symlink() && path.is_dir());
        if directory && !show_hidden && hidden_folder(&entry) {
            continue;
        }
        if !directory && !(decode::recognized_path(&path) && (kind.is_file() || path.is_file())) {
            continue;
        }
        // Resolve placeholder flags and the optional sort date together on
        // the scan worker. Windows caches this information on the DirEntry.
        let metadata = if directory && order != Sort::Modified {
            None
        } else if kind.is_symlink() {
            path.metadata().ok()
        } else {
            entry.metadata().ok()
        };
        entries.push(Entry {
            name: display_name(path.file_name().unwrap_or_default()),
            path,
            taken: None,
            directory,
            edited: false,
            archive_member: false,
            online_only: metadata.as_ref().is_some_and(decode::online_metadata),
            modified: if order == Sort::Modified {
                metadata.and_then(|info| info.modified().ok())
            } else {
                None
            },
        });
    }
    if order == Sort::Taken {
        read_dates(&mut entries, &cancelled);
    }
    if cancelled() {
        return Ok(Vec::new());
    }
    sort_entries(&mut entries, order);
    Ok(entries)
}

pub(crate) fn sort_entries(entries: &mut [Entry], order: Sort) {
    // Keep large recursive searches in place. The full path breaks ties
    // between matching names from different folders in Picks.
    entries.sort_unstable_by(|left, right| {
        right
            .directory
            .cmp(&left.directory)
            .then_with(|| match order {
                Sort::Name => Ordering::Equal,
                Sort::Modified => right.modified.cmp(&left.modified),
                Sort::Taken => right.taken.cmp(&left.taken),
            })
            .then_with(|| natural(&left.name, &right.name))
            .then_with(|| left.path.cmp(&right.path))
    });
}

pub(crate) fn read_dates(entries: &mut [Entry], cancelled: impl Fn() -> bool) {
    for entry in entries.iter_mut().filter(|e| !e.directory) {
        if cancelled() {
            return;
        }
        if !entry.online_only {
            entry.taken = crate::metadata::date_taken(&entry.path);
        }
    }
}

fn natural(left: &str, right: &str) -> Ordering {
    let mut a = left.as_bytes();
    let mut b = right.as_bytes();
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let a_len = a.iter().take_while(|v| v.is_ascii_digit()).count();
            let b_len = b.iter().take_while(|v| v.is_ascii_digit()).count();
            let digits =
                |bytes: &[u8]| bytes.iter().position(|v| *v != b'0').unwrap_or(bytes.len());
            let a_digits = &a[digits(&a[..a_len])..a_len];
            let b_digits = &b[digits(&b[..b_len])..b_len];
            let order = a_digits
                .len()
                .cmp(&b_digits.len())
                .then_with(|| a_digits.cmp(b_digits));
            if order != Ordering::Equal {
                return order;
            }
            a = &a[a_len..];
            b = &b[b_len..];
        } else {
            let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_trims_the_least_recent_photos_first() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Mutex::new(ImageCache::default());
        let paths = ["1.png", "2.png", "3.png"].map(|name| dir.path().join(name));
        for path in &paths {
            image::RgbaImage::new(10, 10).save(path).unwrap();
            ImageCache::load(&cache, path).unwrap();
        }
        ImageCache::load(&cache, &paths[0]).unwrap();
        cache.lock().unwrap().trim_images(800);
        assert!(ImageCache::cached(&cache, &paths[1]).is_none());
        assert!(ImageCache::cached(&cache, &paths[0]).is_some());
        assert!(ImageCache::cached(&cache, &paths[2]).is_some());
        assert_eq!(cache.lock().unwrap().bytes, 800);
    }

    #[test]
    fn preload_and_open_share_one_decode_and_low_memory_releases_cached_images() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("sample.png");
        image::RgbaImage::new(384, 192).save(&photo).unwrap();
        let cache = Mutex::new(ImageCache::default());
        let ready = std::sync::Barrier::new(4);
        let images = std::thread::scope(|scope| {
            let loads = std::array::from_fn::<_, 4, _>(|_| {
                scope.spawn(|| {
                    ready.wait();
                    ImageCache::load(&cache, &photo).unwrap()
                })
            });
            loads.map(|j| j.join().unwrap())
        });
        assert!(images.iter().all(|image| Arc::ptr_eq(image, &images[0])));
        let mut cache = cache.lock().unwrap();
        assert_eq!(cache.entries.len(), 1);
        cache.trim_images(0);
        assert_eq!(cache.bytes, 0);
        assert!(cache.entries.is_empty());
        assert_eq!(images[0].pixels.dimensions(), (384, 192));
    }

    #[test]
    fn normalizes_turkish_labels_and_preserves_folder_paths() {
        let root = tempfile::tempdir().unwrap();
        for label in ["Bahçeşehir Üniversitesi", "Işık ve İstanbul"] {
            let decomposed: String = label.nfd().collect();
            fs::create_dir(root.path().join(&decomposed)).unwrap();
        }
        let entries = folder(root.path()).unwrap();
        assert_eq!(entries.len(), 2);
        for entry in entries {
            assert!(entry.directory && entry.path.is_dir());
            let filename = entry.path.file_name().unwrap();
            assert!(
                fs::read_dir(root.path())
                    .unwrap()
                    .flatten()
                    .any(|actual| actual.file_name() == filename)
            );
            assert!(matches!(
                entry.name.as_str(),
                "Bahçeşehir Üniversitesi" | "Işık ve İstanbul"
            ));
            assert_eq!(entry.name, display_name(filename));
        }
    }

    #[test]
    fn capture_dates_sort_newest_first_with_natural_ties_and_unknowns_last() {
        use image::{ImageEncoder, codecs::jpeg::JpegEncoder};
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        for (name, date) in [
            ("a.jpg", "2020:01:01 13:51:00"),
            ("b10.jpg", "2025:12:21 13:51:00"),
            ("b2.jpg", "2025:12:21 13:51:00"),
            ("0.jpg", "2025:21:21 25:90:00"),
        ] {
            // TIFF IFD0 points to a sub-IFD with DateTimeOriginal at offset 44.
            let mut exif = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0".to_vec();
            exif.extend_from_slice(date.as_bytes());
            exif.push(0);
            let mut encoder = JpegEncoder::new(fs::File::create(dir.path().join(name)).unwrap());
            encoder.set_exif_metadata(exif).unwrap();
            encoder
                .encode(&[0; 3], 1, 1, image::ExtendedColorType::Rgb8)
                .unwrap();
        }
        fs::write(dir.path().join("bad.png"), b"invalid").unwrap();
        let mut entries = folder(dir.path()).unwrap();
        read_dates(&mut entries, || true);
        assert!(entries.iter().all(|e| e.taken.is_none()));
        read_dates(&mut entries, || false);
        sort_entries(&mut entries, Sort::Taken);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["folder", "b2.jpg", "b10.jpg", "a.jpg", "0.jpg", "bad.png"]
        );
    }

    #[test]
    fn indexing_only_reads_requested_dates_and_cancels_old_work() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["z10.png", "z2.png"] {
            fs::write(dir.path().join(name), b"").unwrap();
        }
        let by_name = folder(dir.path()).unwrap();
        assert_eq!(by_name[0].name, "z2.png");
        assert!(by_name.iter().all(|entry| entry.modified.is_none()));
        let by_date = scan_folder(dir.path(), Sort::Modified, false, || false).unwrap();
        assert!(by_date.iter().all(|entry| entry.modified.is_some()));
        assert!(
            scan_folder(dir.path(), Sort::Taken, false, || true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn filenames_sort_numerically_without_overflow() {
        let mut paths = [
            "img-100.png",
            "img-2.png",
            "img-10.png",
            "img-9999999999999999999999999999999999999.png",
        ];
        paths.sort_by(|left, right| natural(left, right));
        assert_eq!(&paths[..3], &["img-2.png", "img-10.png", "img-100.png"]);
    }

    #[test]
    fn large_folder_refresh_cancels_and_reindexes_in_natural_order() {
        use std::cell::Cell;
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("Photo-0.png");
        image::RgbaImage::new(8, 8).save(&photo).unwrap();
        for n in 1..800 {
            fs::copy(&photo, dir.path().join(format!("Photo-{n}.png"))).unwrap();
        }
        let checks = Cell::new(0);
        let cancelled = scan_directory(dir.path(), Sort::Name, false, || {
            checks.set(checks.get() + 1);
            checks.get() >= 37
        })
        .unwrap();
        assert!(cancelled.is_empty() && checks.get() == 37);
        let indexed = scan_directory(dir.path(), Sort::Name, false, || false).unwrap();
        assert_eq!(indexed.len(), 800);
        assert!(
            indexed
                .iter()
                .enumerate()
                .all(|(n, item)| item.name == format!("Photo-{n}.png"))
        );
        assert_eq!(
            indexed
                .iter()
                .filter(|e| name_matches(&e.name, "photo-73"))
                .count(),
            11
        );
    }
    #[test]
    fn dropped_work_finishes_current_and_keeps_newest_request() {
        use std::sync::mpsc;
        let (entered, requests) = mpsc::channel();
        let (resume, proceed) = mpsc::channel();
        let worker = Latest::start(move |number| {
            let _ = entered.send(number);
            if number == 1 {
                let _ = proceed.recv();
            }
        });
        assert!(worker.pending.0.lock().unwrap().idle.is_some());
        worker.submit(1);
        assert!(worker.pending.0.lock().unwrap().idle.is_none());
        assert_eq!(requests.recv().unwrap(), 1);
        worker.submit(2);
        worker.submit(3);
        resume.send(()).unwrap();
        assert_eq!(requests.recv().unwrap(), 3);
    }
}

#[test]
fn a_timed_out_or_panicking_codec_does_not_block_the_next_read() {
    use std::time::Duration;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    assert!(bounded_read(Duration::from_millis(10), move || Ok(rx.recv())).is_err());
    drop(tx);
    assert!(bounded_read::<()>(Duration::from_secs(2), || panic!("codec")).is_err());
    assert_eq!(bounded_read(Duration::from_secs(2), || Ok(9)).unwrap(), 9);
    let (tx, rx) = std::sync::mpsc::channel();
    let q = Latest::start(move |n| {
        tx.send(n).unwrap();
        assert_ne!(n, 0);
    });
    for n in 0..2 {
        q.submit(n);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), n);
    }
}
