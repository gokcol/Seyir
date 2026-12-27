//! Optional, disposable thumbnail storage. Keys contain no path text. Workers
//! take a generation at dispatch so private jobs and pre-clear jobs can't write.
use crate::decode;
use image::RgbaImage;
use std::{
    collections::VecDeque,
    fs,
    hash::{Hash, Hasher},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};
// A cloud placeholder is a valid photo, not a failed decode. Only visible
// placeholders need another probe, and only after the retry interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unavailable {
    OnlineOnly(std::time::Instant),
    Failed,
}

pub(super) fn preview(
    online_only: bool,
    load: impl FnOnce() -> Option<RgbaImage>,
) -> Result<RgbaImage, Unavailable> {
    if online_only {
        return Err(Unavailable::OnlineOnly(std::time::Instant::now()));
    }
    load().ok_or(Unavailable::Failed)
}

#[derive(Default)]
struct Index {
    files: VecDeque<(PathBuf, u64)>,
    bytes: u64,
}
impl Index {
    fn load(root: &Path) -> Self {
        let mut files = vec![];
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name
                    .strip_suffix(".syt")
                    .is_some_and(|s| s.len() == 16 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                    && let Ok(m) = path.symlink_metadata()
                    && m.is_file()
                {
                    files.push((m.modified().ok(), path, m.len()));
                }
            }
        }
        files.sort_unstable();
        Self {
            bytes: files.iter().map(|f| f.2).sum(),
            files: files.into_iter().map(|(_, p, n)| (p, n)).collect(),
        }
    }
    fn trim(&mut self, max: u64) {
        while (self.bytes > max || max == 0 || self.files.len() > 16000)
            && let Some((path, size)) = self.files.pop_front()
        {
            let _ = fs::remove_file(path);
            self.bytes -= size;
        }
    }
}
#[derive(Default)]
struct State {
    limit: AtomicUsize,
    epoch: AtomicUsize,
    index: Mutex<Option<Index>>,
}
#[derive(Clone)]
pub(super) struct Cache {
    root: Option<PathBuf>,
    state: Arc<State>,
}
impl Cache {
    pub(super) fn new() -> Self {
        Self {
            root: crate::path_list::config_path("thumbnails-v1"),
            state: Default::default(),
        }
    }
    pub(super) fn configure(&self, mb: u32, private: bool) {
        let limit = if private {
            0
        } else {
            mb.min(1024) as usize * 1_000_000
        };
        if self.state.limit.swap(limit, SeqCst) != limit {
            self.state.epoch.fetch_add(1, SeqCst);
            if limit > 0 {
                self.maintain(false);
            }
        }
    }
    pub(super) fn clear(&self) {
        self.state.epoch.fetch_add(1, SeqCst);
        self.maintain(true);
    }
    fn maintain(&self, clear: bool) {
        let cache = self.clone();
        std::thread::spawn(move || {
            if let Some(root) = &cache.root
                && let Ok(mut slot) = cache.state.index.lock()
            {
                let mut index = Index::load(root);
                let limit = cache.state.limit.load(SeqCst) as u64;
                if clear || limit != 0 {
                    index.trim(if clear { 0 } else { limit });
                }
                *slot = Some(index);
            }
        });
    }
    pub(super) fn ticket(&self, private: bool) -> Option<usize> {
        (!private && self.root.is_some() && self.state.limit.load(SeqCst) > 0)
            .then(|| self.state.epoch.load(SeqCst))
    }
    fn key(&self, path: &Path, edge: u32) -> Option<PathBuf> {
        self.key_for(path, edge, super::external::local_stamp(path)?)
    }

    fn key_for(&self, path: &Path, edge: u32, stamp: crate::work::Stamp) -> Option<PathBuf> {
        if !(1..=512).contains(&edge) {
            return None;
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        stamp.modified?;
        (path, edge, stamp).hash(&mut hash);
        Some(
            self.root
                .as_ref()?
                .join(format!("{:016x}.syt", hash.finish())),
        )
    }
    fn read(file: &Path, edge: u32) -> Option<RgbaImage> {
        let m = file.symlink_metadata().ok()?;
        if !m.is_file() || m.len() > 12 + 4 * edge as u64 * edge as u64 {
            return None;
        }
        let mut bytes = vec![];
        fs::File::open(file)
            .ok()?
            .take(m.len())
            .read_to_end(&mut bytes)
            .ok()?;
        let n = |i| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
        let (w, h, crc) = (n(0)?, n(4)?, n(8)?);
        if w.min(h) == 0
            || w.max(h) > edge
            || bytes.len() != 12 + 4 * (w * h) as usize
            || crc32fast::hash(&bytes[12..]) != crc
        {
            return None;
        }
        RgbaImage::from_raw(w, h, bytes.split_off(12))
    }
    fn save(&self, key: PathBuf, img: &RgbaImage, ticket: usize) -> Option<()> {
        let root = self.root.as_ref()?;
        let mut state = self.state.index.lock().ok()?;
        if self.ticket(false) != Some(ticket) {
            return None;
        }
        fs::create_dir_all(root).ok()?;
        let index = state.get_or_insert_with(|| Index::load(root));
        let mut temp = tempfile::NamedTempFile::new_in(root).ok()?;
        for n in [img.width(), img.height(), crc32fast::hash(img.as_raw())] {
            temp.write_all(&n.to_le_bytes()).ok()?;
        }
        temp.write_all(img.as_raw()).ok()?;
        if self.ticket(false) != Some(ticket) {
            return None;
        }
        let size = temp.persist(&key).ok()?.metadata().ok()?.len();
        if let Some(i) = index.files.iter().position(|(p, _)| p == &key) {
            index.bytes -= index.files.remove(i)?.1;
        }
        index.files.push_back((key, size));
        index.bytes += size;
        let max = self.state.limit.load(SeqCst);
        if max != 0 {
            index.trim(max as u64);
        }
        Some(())
    }
    #[cfg(test)]
    fn load(&self, path: &Path, edge: u32, ticket: Option<usize>) -> Option<RgbaImage> {
        self.load_with(path, edge, ticket, || None).ok()
    }

    #[cfg(test)]
    pub(super) fn load_with(
        &self,
        path: &Path,
        edge: u32,
        ticket: Option<usize>,
        cached: impl FnOnce() -> Option<Arc<decode::Decoded>>,
    ) -> Result<RgbaImage, Unavailable> {
        self.load_stamped(path, edge, ticket, cached).1
    }

    pub(super) fn load_stamped(
        &self,
        path: &Path,
        edge: u32,
        ticket: Option<usize>,
        cached: impl FnOnce() -> Option<Arc<decode::Decoded>>,
    ) -> (Option<crate::work::Stamp>, Result<RgbaImage, Unavailable>) {
        let meta = crate::archive::parent(path)
            .is_none()
            .then(|| path.metadata().ok())
            .flatten();
        let online = meta.as_ref().is_some_and(decode::online_metadata);
        let stamp = meta
            .as_ref()
            .filter(|m| !online && m.is_file())
            .map(crate::work::Stamp::new);
        (
            stamp,
            preview(online, || {
                self.load_local(path, edge, ticket, stamp, cached)
            }),
        )
    }

    fn load_local(
        &self,
        path: &Path,
        edge: u32,
        ticket: Option<usize>,
        stamp: Option<crate::work::Stamp>,
        cached: impl FnOnce() -> Option<Arc<decode::Decoded>>,
    ) -> Option<RgbaImage> {
        let thumbnail = || {
            if let Some(img) = cached() {
                let source = &img.pixels;
                let edge = edge.clamp(1, decode::MAX_THUMBNAIL_SIDE);
                return Some(if source.width().max(source.height()) > edge {
                    super::scaled(source, edge)
                } else {
                    source.clone()
                });
            }
            decode::local_thumbnail(path, edge).ok()
        };
        let Some(ticket) = ticket.filter(|&t| Some(t) == self.ticket(false)) else {
            return thumbnail();
        };
        let key = stamp.and_then(|s| self.key_for(path, edge, s));
        if let Some(file) = &key
            && let Some(img) = Self::read(file, edge)
        {
            return Some(img);
        }
        let img = thumbnail()?;
        if let Some(key) = key
            && Some(&key) == self.key(path, edge).as_ref()
        {
            self.save(key, &img, ticket);
        }
        Some(img)
    }
}

#[test]
fn bounded_cache_skips_private_requests_rejects_corruption_and_observes_source_changes() {
    let d = tempfile::tempdir().unwrap();
    let c = Cache {
        root: Some(d.path().join("cache")),
        state: Default::default(),
    };
    let src = d.path().join("test.png");
    RgbaImage::new(80, 80).save(&src).unwrap();
    assert!(c.ticket(false).is_none());
    c.state.limit.store(6000, SeqCst);
    assert!(c.load(&src, 32, c.ticket(true)).is_some());
    assert!(!c.root.as_ref().unwrap().exists());
    let old = c.ticket(false);
    let key = c.key(&src, 32).unwrap();
    c.load(&src, 32, old).unwrap();
    assert!(Cache::read(&key, 32).is_some());
    fs::write(&key, [0; 20]).unwrap();
    assert!(Cache::read(&key, 32).is_none());
    c.load(&src, 32, old).unwrap();
    assert!(Cache::read(&key, 32).is_some());
    RgbaImage::new(200, 200).save(&src).unwrap();
    assert_ne!(Some(&key), c.key(&src, 32).as_ref());
    c.load(&src, 32, old).unwrap();
    assert!(!key.exists());
    c.configure(0, true);
    assert!(c.ticket(false).is_none());
    assert!(
        c.save(key.clone(), &RgbaImage::new(8, 8), old.unwrap())
            .is_none()
    );
    let root = c.root.as_ref().unwrap();
    fs::write(root.join("other"), b"safe").unwrap();
    Index::load(root).trim(0);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn already_decoded_photos_supply_thumbnails_without_another_file_read() {
    let cache = Cache::new();
    let image = Arc::new(decode::Decoded {
        pixels: RgbaImage::from_pixel(128, 64, image::Rgba([20, 30, 40, 255])),
        format: "PNG".into(),
    });
    let thumbnail = cache
        .load_with(Path::new("missing.png"), 64, None, || Some(image.clone()))
        .unwrap();
    assert_eq!(thumbnail.dimensions(), (64, 32));
    assert_eq!(thumbnail[(40, 17)].0, [20, 30, 40, 255]);
    assert_eq!(Arc::strong_count(&image), 1);
}
