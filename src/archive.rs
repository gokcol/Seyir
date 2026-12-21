//! A ZIP/CBZ is a read-only folder. Member paths are virtual, always one
//! component below the archive. No archive entry is extracted to disk.
use crate::{decode, metadata::Revision, work::Entry};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};
use zip::{CompressionMethod, ZipArchive};

pub(crate) fn is_archive(path: &Path) -> bool {
    path.extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("zip") || v.eq_ignore_ascii_case("cbz"))
        && path.is_file()
}

pub(crate) fn parent(path: &Path) -> Option<&Path> {
    path.parent().filter(|p| is_archive(p))
}

pub(crate) fn source(path: &Path) -> &Path {
    parent(path).unwrap_or(path)
}

// Limit work even before the ZIP library can report the number of entries.
// Once indexing finishes, the separate per-image limit applies to each read.
pub(crate) struct Source {
    file: BufReader<File>,
    indexing: Arc<AtomicBool>,
    remaining: usize,
}
impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.indexing.load(Ordering::Relaxed) {
            return self.file.read(buf);
        }
        if self.remaining == 0 {
            return Err(io::Error::other(
                "ZIP directory exceeds the indexing limit.",
            ));
        }
        let len = buf.len().min(self.remaining);
        let n = self.file.read(&mut buf[..len])?;
        self.remaining -= n;
        Ok(n)
    }
}
impl Seek for Source {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

pub(crate) fn open_zip(file: File) -> zip::result::ZipResult<ZipArchive<Source>> {
    let indexing = Arc::new(AtomicBool::new(true));
    let zip = ZipArchive::new(Source {
        file: BufReader::new(file),
        indexing: indexing.clone(),
        remaining: 32 * 1024 * 1024,
    })?;
    indexing.store(false, Ordering::Relaxed);
    Ok(zip)
}

fn modified(date: zip::DateTime) -> Option<SystemTime> {
    let day = chrono::NaiveDate::from_ymd_opt(
        date.year().into(),
        date.month().into(),
        date.day().into(),
    )?;
    let time = day.and_hms_opt(
        date.hour().into(),
        date.minute().into(),
        date.second().into(),
    )?;
    time.and_local_timezone(chrono::Local)
        .earliest()
        .map(Into::into)
}

struct Catalog {
    path: PathBuf,
    revision: Revision,
    zip: ZipArchive<Source>,
    members: BTreeMap<String, usize>,
}

// Reuse the central directory between the thumbnail and full-size workers.
// Only one open archive is retained. No decoded pixels are cached here.
static CURRENT: Mutex<Option<Catalog>> = Mutex::new(None);
const EMPTY: &str = "No supported images in this archive.";
const MAX_ENTRIES: usize = 50_000;

impl Catalog {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > 4 * 1024 * 1024 * 1024 {
            return Err("Choose a ZIP or CBZ up to 4 GiB.".into());
        }
        let zip = open_zip(file).map_err(|e| format!("Cannot open ZIP: {e}"))?;
        if zip.len() > MAX_ENTRIES {
            return Err("Too many files in this ZIP.".into());
        }
        let mut members = BTreeMap::new();
        let mut encrypted = false;
        for index in 0..zip.len() {
            let Ok(item) = zip.by_index_data(index) else {
                continue;
            };
            if !item.is_file() || item.size() == 0 || item.size() > decode::MAX_FILE_BYTES {
                continue;
            }
            let Ok(name) = item.name() else { continue };
            let name = name.trim_start_matches("./");
            // Do not let paths, drive prefixes, alternate streams, symlinks,
            // nested archives, or macOS resource forks become image sources.
            if name.len() > 1024
                || name.contains(['\\', ':'])
                || name.chars().any(char::is_control)
                || name
                    .split('/')
                    .any(|s| s.is_empty() || s.starts_with('.') || s == "__MACOSX")
                || !decode::recognized_path(Path::new(name))
            {
                continue;
            }
            if item.encrypted() {
                encrypted = true;
                continue;
            }
            if !matches!(
                item.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            ) {
                continue;
            }
            let mut key = name.replace('/', " · ");
            if members.contains_key(&key) {
                key = format!("{index} · {key}");
            }
            members.entry(key).or_insert(index);
        }
        if members.is_empty() {
            return Err(if encrypted {
                "Password-protected ZIP files are not supported."
            } else {
                EMPTY
            }
            .into());
        }
        Ok(Self {
            path: path.to_owned(),
            revision: Revision::from(&meta),
            zip,
            members,
        })
    }
}

fn with_catalog<T>(
    path: &Path,
    action: impl FnOnce(&mut Catalog) -> Result<T, String>,
) -> Result<T, String> {
    let mut current = CURRENT.lock().map_err(|_| "Cannot read ZIP.")?;
    let revision = Revision::from(&fs::metadata(path).map_err(|e| e.to_string())?);
    if current
        .as_ref()
        .is_none_or(|c| c.path != path || c.revision != revision)
    {
        *current = Some(Catalog::open(path)?);
    }
    action(current.as_mut().unwrap())
}

pub(crate) fn leave() {
    // Release the handle when browsing elsewhere, including on removable drives.
    if let Ok(mut current) = CURRENT.try_lock() {
        current.take();
    }
}

pub(crate) fn scan(path: &Path) -> Result<Vec<Entry>, String> {
    with_catalog(path, |c| {
        Ok(c.members
            .iter()
            .map(|(key, &index)| {
                let mut entry = Entry::selected(path.join(key));
                entry.archive_member = true;
                entry.modified = c
                    .zip
                    .by_index_data(index)
                    .ok()
                    .and_then(|item| item.last_modified())
                    .and_then(modified);
                entry
            })
            .collect())
    })
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let root = path.parent().ok_or(EMPTY)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(EMPTY)?;
    with_catalog(root, |c| {
        let index = *c.members.get(name).ok_or(EMPTY)?;
        let item = c.zip.by_index(index).map_err(|e| e.to_string())?;
        let size = item.size();
        if size > decode::MAX_FILE_BYTES {
            return Err("Image in ZIP exceeds 256 MiB.".into());
        }
        let mut data = Vec::new();
        item.take(size + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 != size {
            return Err("Incomplete image in ZIP.".into());
        }
        Ok(data)
    })
}

pub(crate) fn byte_len(path: &Path) -> Option<u64> {
    if let Some(root) = parent(path) {
        let name = path.file_name()?.to_str()?;
        with_catalog(root, |c| {
            let index = *c.members.get(name).ok_or(EMPTY)?;
            c.zip
                .by_index_data(index)
                .map(|item| item.size())
                .map_err(|e| e.to_string())
        })
        .ok()
    } else {
        fs::metadata(path).ok().map(|m| m.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn nested_images_open_without_extracting_or_following_links() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Album.CBZ");
        let mut archive = ZipWriter::new(File::create(&file).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let pixels = image::RgbaImage::from_pixel(13, 5, image::Rgba([9, 77, 53, 255]));
        let mut image = Cursor::new(Vec::new());
        pixels
            .write_to(&mut image, image::ImageFormat::Png)
            .unwrap();
        for name in [
            "./Trip/10.png",
            "Trip/2.png",
            "../outside.png",
            "__MACOSX/photo.png",
            "album.zip",
            "Readme.txt",
            "/absolute.jpg",
            "C:/temp/sneaky.jpg",
        ] {
            archive.start_file(name, options).unwrap();
            archive.write_all(image.get_ref()).unwrap();
        }
        archive
            .add_symlink("link.jpg", "outside.png", options)
            .unwrap();
        archive.finish().unwrap();
        let entries = crate::work::folder(&file).unwrap();
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Trip · 2.png", "Trip · 10.png"]
        );
        let photo = &entries[0].path;
        assert_eq!(byte_len(photo), Some(image.get_ref().len() as u64));
        assert_eq!(decode::decode(photo).unwrap().pixels, pixels);
        assert_eq!(decode::thumbnail(photo, 6).unwrap().width(), 6);
        let info = crate::metadata::read(photo).unwrap();
        assert_eq!(info.dimensions, Some([13, 5]));
        assert!(info.editable.is_none());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(!photo.exists());
        let copies = tempfile::tempdir().unwrap();
        let copy = crate::file_ops::Transfer::Copy
            .to_folder(photo, copies.path())
            .unwrap();
        assert_eq!(fs::read(copy).unwrap(), *image.get_ref());
        assert!(
            crate::file_ops::Transfer::Copy
                .to_folder(photo, copies.path())
                .is_err()
        );
        assert!(
            crate::file_ops::Transfer::Move
                .to_folder(photo, copies.path())
                .is_err()
        );
        assert_eq!(read(photo).unwrap(), *image.get_ref());
    }

    #[test]
    fn empty_broken_and_real_zip_named_directories_are_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.zip");
        fs::create_dir(&file).unwrap();
        assert!(!is_archive(&file));
        let empty = dir.path().join("empty.zip");
        ZipWriter::new(File::create(&empty).unwrap())
            .finish()
            .unwrap();
        assert!(matches!(scan(&empty),Err(message) if message==EMPTY));
        fs::write(&empty, b"not a zip").unwrap();
        assert!(scan(&empty).is_err());
    }
}
