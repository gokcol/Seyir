//! Image inspection, lossless metadata updates and privacy controls.
mod container;
mod headers;
pub(crate) mod privacy;
mod xmp;

use image::ImageDecoder;
use std::{
    fs::{self, File, Metadata},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) const MAX_EDIT_FILE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EditableMetadata {
    pub title: String,
    pub description: String,
    pub author: String,
    pub copyright: String,
    /// Comma-separated subject keywords.
    pub keywords: String,
    pub taken: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ImageMetadata {
    pub byte_len: u64,
    pub modified: Option<SystemTime>,
    pub dimensions: Option<[u32; 2]>,
    pub format: String,
    pub details: Vec<(String, String)>,
    pub editable: Option<EditableMetadata>,
    pub edit_note: Option<String>,
    path: PathBuf,
    revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Revision {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    identity: [u64; 2],
    #[cfg(unix)]
    changed: [i64; 2],
}

impl Revision {
    pub(crate) fn from(metadata: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
            #[cfg(unix)]
            identity: [metadata.dev(), metadata.ino()],
            #[cfg(unix)]
            changed: [metadata.ctime(), metadata.ctime_nsec()],
        }
    }

    fn check(&self, metadata: &Metadata) -> Result<(), String> {
        if self == &Self::from(metadata) {
            Ok(())
        } else {
            Err("The image changed on disk. Reload its information before editing again.".into())
        }
    }
}

pub(crate) fn xmp_for_reencoding(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let kind = container::Format::detect(bytes)
        .ok_or_else(|| "Use Save As to export this image.".to_owned())?;
    let layout = kind.inspect(bytes)?;
    if let Some(reason) = layout.edit_note {
        return Err(format!("{reason} Use Save As to export a copy."));
    }
    Ok(layout.packet)
}

pub(crate) fn write_reencoded_xmp(
    bytes: &[u8],
    packet: &[u8],
    out: &mut impl Write,
) -> Result<(), String> {
    let kind = container::Format::detect(bytes)
        .ok_or_else(|| "Cannot embed XMP in the saved image.".to_owned())?;
    kind.rewrite(bytes, &kind.inspect(bytes)?, packet, out)
}

fn decoder_details(
    reader: Option<image::ImageReader<impl std::io::BufRead + std::io::Seek>>,
) -> (Option<[u32; 2]>, Vec<(String, String)>) {
    let mut dimensions = None;
    let mut details = Vec::new();
    if let Some(mut decoder) = reader.and_then(|mut input| {
        input.limits(crate::decode::decoder_limits());
        input.into_decoder().ok()
    }) {
        let (width, height) = decoder.dimensions();
        dimensions = Some([width, height]);
        details.push((
            "Pixel type".into(),
            format!("{:?}", decoder.original_color_type()),
        ));
        if let Ok(Some(exif)) = decoder.exif_metadata() {
            details.extend(exif_details(&exif));
        }
        if let Ok(Some(icc)) = decoder.icc_profile() {
            details.push((
                "ICC profile".into(),
                format!("Embedded, {} bytes", icc.len()),
            ));
        }
    }

    (dimensions, details)
}

pub(crate) fn read(path: &Path) -> Result<ImageMetadata, String> {
    if let Some(archive) = crate::archive::parent(path) {
        let revision = Revision::from(&fs::metadata(archive).map_err(io_error)?);
        let bytes = crate::archive::read(path)?;
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
            .with_guessed_format()
            .ok();
        let format = reader
            .as_ref()
            .and_then(|r| r.format())
            .map(|f| format!("{f:?}"))
            .unwrap_or_else(|| {
                path.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_uppercase()
            });
        let (dimensions, mut details) = decoder_details(reader);
        if let Some(kind) = container::Format::detect(&bytes)
            && let Ok(layout) = kind.inspect(&bytes)
            && let Some(packet) = layout.packet
            && let Ok(fields) = xmp::properties(&packet, &mut details)
        {
            append_xmp_details(&mut details, &fields);
        }
        return Ok(ImageMetadata {
            byte_len: bytes.len() as u64,
            modified: None,
            dimensions,
            format,
            details,
            editable: None,
            edit_note: Some("Read-only archive · Use Save As to export a copy.".into()),
            path: path.to_owned(),
            revision,
        });
    }
    let path = path.canonicalize().map_err(io_error)?;
    let mut file = File::open(&path).map_err(io_error)?;
    let original = file.metadata().map_err(io_error)?;
    if !original.is_file() {
        return Err("Image information requires a regular file.".into());
    }
    let revision = Revision::from(&original);

    let mut signature = [0; 12];
    let mut signature_length = 0;
    while signature_length < signature.len() {
        let received = file
            .read(&mut signature[signature_length..])
            .map_err(io_error)?;
        if received == 0 {
            break;
        }
        signature_length += received;
    }
    let format = image::guess_format(&signature[..signature_length])
        .ok()
        .map(|format| format!("{format:?}"))
        .or_else(|| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_uppercase)
        })
        .unwrap_or_else(|| "Image".into());

    let reader = File::open(&path).ok().and_then(|input| {
        image::ImageReader::new(BufReader::new(input))
            .with_guessed_format()
            .ok()
    });
    let (dimensions, mut details) = decoder_details(reader);
    let mut editable = None;
    let mut edit_note = None;
    if let Some(kind) = container::Format::detect(&signature[..signature_length]) {
        if revision.len > MAX_EDIT_FILE_BYTES {
            edit_note = Some(privacy::LIMIT.into());
        } else {
            let bytes = read_editable_bytes(&path, &revision)?;
            match kind.inspect(&bytes).and_then(|layout| {
                let mut fields = layout
                    .packet
                    .as_deref()
                    .map(|packet| xmp::properties(packet, &mut details))
                    .transpose()?
                    .unwrap_or_default();
                if let Some((_, date)) = details.iter().find(|(k, _)| k == "Date taken") {
                    fields.taken = date.replacen(':', "-", 2);
                }
                Ok((fields, layout.edit_note))
            }) {
                Ok((fields, restriction)) => {
                    if restriction.is_some() || original.permissions().readonly() {
                        append_xmp_details(&mut details, &fields);
                        edit_note = restriction.or_else(|| Some("This file is read-only.".into()));
                    } else {
                        editable = Some(fields);
                    }
                }
                Err(error) => edit_note = Some(error),
            }
        }
    } else {
        edit_note = Some(privacy::UNSUPPORTED.into());
    }

    revision.check(&fs::metadata(&path).map_err(io_error)?)?;
    Ok(ImageMetadata {
        byte_len: revision.len,
        modified: revision.modified,
        dimensions,
        format,
        details,
        editable,
        edit_note,
        path,
        revision,
    })
}

pub(crate) fn write(
    path: &Path,
    previous: &ImageMetadata,
    updated: &EditableMetadata,
) -> Result<ImageMetadata, String> {
    let path = path.canonicalize().map_err(io_error)?;
    let Some(original_fields) = previous.editable.as_ref().filter(|_| path == previous.path) else {
        return Err("Reload editable image information before saving.".into());
    };
    if original_fields == updated {
        return read(&path);
    }
    let change = privacy::Change::Edit(updated.changes(original_fields));
    let preview = privacy::preview(&path, change.into(), Some(previous))?;
    if preview.summary.changed() {
        preview.save(None)?;
    }
    read(&path)
}

fn read_editable_bytes(path: &Path, revision: &Revision) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(io_error)?;
    revision.check(&file.metadata().map_err(io_error)?)?;
    let mut bytes = Vec::new();
    let mut capped = (&file).take(MAX_EDIT_FILE_BYTES + 1);
    capped.read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() as u64 != revision.len || bytes.len() as u64 > MAX_EDIT_FILE_BYTES {
        return Err("The image size changed or exceeds the metadata editing limit.".into());
    }
    revision.check(&file.metadata().map_err(io_error)?)?;
    Ok(bytes)
}

fn verify_original(path: &Path, revision: &Revision, original: &[u8]) -> Result<(), String> {
    let mut file = File::open(path).map_err(io_error)?;
    revision.check(&file.metadata().map_err(io_error)?)?;
    let mut buffer = [0; 64 * 1024];
    for chunk in original.chunks(buffer.len()) {
        let window = &mut buffer[..chunk.len()];
        file.read_exact(window).map_err(io_error)?;
        if window != chunk {
            return Err(
                "The image changed on disk. Reload its information before editing again.".into(),
            );
        }
    }
    revision.check(&file.metadata().map_err(io_error)?)?;
    revision.check(&fs::metadata(path).map_err(io_error)?)
}

fn append_xmp_details(details: &mut Vec<(String, String)>, fields: &EditableMetadata) {
    for (key, value) in [
        ("Title", &fields.title),
        ("Description", &fields.description),
        ("Author", &fields.author),
        ("Copyright", &fields.copyright),
        ("Keywords", &fields.keywords),
    ] {
        if !value.is_empty() {
            details.push((key.into(), value.clone()));
        }
    }
}

pub(super) fn io_error(error: std::io::Error) -> String {
    error.to_string()
}

/// The browser stores just the searchable text and a presence bit. Never
/// extract coordinates or fall back to scanning the contents of a photo.
pub(crate) fn keyword_location(path: &Path) -> Option<(String, bool)> {
    let info = if crate::archive::parent(path).is_some() {
        headers::inspect(std::io::Cursor::new(crate::archive::read(path).ok()?))?
    } else {
        headers::inspect(BufReader::new(File::open(path).ok()?))?
    };
    let mut keywords = info.keywords;
    if !info.iptc_keywords.is_empty() {
        if !keywords.is_empty() {
            keywords.push_str(", ");
        }
        keywords.push_str(&info.iptc_keywords);
    }
    Some((keywords, info.gps))
}

pub(crate) fn capture_tags(path: &Path) -> Option<Vec<(String, String)>> {
    // Only inspect image headers. Loading editable XMP would read the entire file.
    if crate::archive::parent(path).is_some() {
        return read_tags(std::io::Cursor::new(crate::archive::read(path).ok()?));
    }
    read_tags(BufReader::new(File::open(path).ok()?))
}

fn use_xmp_time(tags: &mut Vec<(String, String)>, taken: &str) {
    if taken.is_empty() || tags.iter().any(|(key, _)| key == "Date taken") {
        return;
    }
    // Filtering and sorting consume the same camera-local format as EXIF.
    tags.push(("Date taken".into(), taken.replacen('-', ":", 2)));
}

fn read_tags(mut file: impl Read + std::io::Seek) -> Option<Vec<(String, String)>> {
    if let Some(mut info) = headers::inspect(&mut file) {
        if let Some(date) = xmp::capture_time(&info.xmp_times) {
            use_xmp_time(&mut info.details, &date);
        }
        return (!info.details.is_empty()).then_some(info.details);
    }
    file.rewind().ok()?;
    let mut reader = image::ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    reader.limits(crate::decode::decoder_limits());
    let exif = reader.into_decoder().ok()?.exif_metadata().ok()??;
    Some(exif_details(&exif))
}
pub(crate) fn date_taken(path: &Path) -> Option<chrono::NaiveDateTime> {
    capture_tags(path)?.into_iter().find_map(|(name, value)| {
        if name != "Date taken" {
            return None;
        }
        chrono::NaiveDateTime::parse_from_str(value.trim(), "%Y:%m:%d %H:%M:%S").ok()
    })
}

fn exif_details(bytes: &[u8]) -> Vec<(String, String)> {
    let bytes = bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes);
    let le = match bytes.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Vec::new(),
    };
    let u16_at = |offset: usize| {
        let word: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(word)
        } else {
            u16::from_be_bytes(word)
        })
    };
    let u32_at = |offset: usize| {
        let word: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(word)
        } else {
            u32::from_be_bytes(word)
        })
    };
    if u16_at(2) != Some(42) {
        return Vec::new();
    }
    let mut entries = Vec::new();
    let mut directory = u32_at(4);
    let mut subdirectory = None;
    for _ in 0..2 {
        let Some(offset) = directory.and_then(|value| usize::try_from(value).ok()) else {
            break;
        };
        let Some(count) = u16_at(offset) else { break };
        for index in 0..usize::from(count.min(4096)) {
            let Some(entry) = offset.checked_add(2 + index * 12) else {
                break;
            };
            let Some(tag) = u16_at(entry) else { break };
            let Some(kind) = u16_at(entry + 2) else { break };
            let Some(count) = u32_at(entry + 4) else {
                break;
            };
            if tag == 0x8769 && kind == 4 && count == 1 {
                subdirectory = u32_at(entry + 8);
                continue;
            }
            if tag == 0x8825 && kind == 4 && count == 1 && u32_at(entry + 8).is_some_and(|p| p != 0)
            {
                entries.push(("Location".into(), "GPS".into()));
                continue;
            }
            if tag == 0x112
                && kind == 3
                && count == 1
                && let Some(value @ 1..=8) = u16_at(entry + 8)
            {
                entries.push(("Orientation".into(), value.to_string()));
                continue;
            }
            if count == 1
                && tag == 0x8827
                && kind == 3
                && let Some(iso) = u16_at(entry + 8)
                && iso > 0
            {
                entries.push(("ISO".into(), format!("ISO {iso}")));
            }
            if count == 1
                && kind == 5
                && matches!(tag, 0x829a | 0x829d | 0x920a)
                && let Some(off) = u32_at(entry + 8).map(|v| v as usize)
                && let (Some(n), Some(d)) = (u32_at(off), off.checked_add(4).and_then(u32_at))
                && n > 0
                && d > 0
            {
                let x = f64::from(n) / f64::from(d);
                let (label, value) = match tag {
                    0x829a if x < 0.5 => ("Exposure", format!("1/{:.0} s", 1. / x)),
                    0x829a => ("Exposure", format!("{x:.2} s")),
                    0x829d => ("Aperture", format!("f/{x:.1}")),
                    _ => ("Focal length", format!("{x:.1} mm")),
                };
                entries.push((label.into(), value));
            }
            let label = match tag {
                0x010f => "Camera make",
                0x0110 => "Camera model",
                0x0131 => "Software",
                0x0132 => "EXIF modified",
                0x013b => "EXIF artist",
                0x8298 => "EXIF copyright",
                0x9003 => "Date taken",
                0xa434 => "Lens model",
                _ => continue,
            };
            if kind != 2 || !(1..=4096).contains(&count) {
                continue;
            }
            let source = if count <= 4 {
                Some(entry + 8)
            } else {
                u32_at(entry + 8).and_then(|offset| usize::try_from(offset).ok())
            };
            if let Some(value) =
                source.and_then(|source| bytes.get(source..source.checked_add(count as usize)?))
            {
                let value = value.split(|byte| *byte == 0).next().unwrap_or_default();
                if !value.is_empty() {
                    entries.push((
                        label.to_owned(),
                        String::from_utf8_lossy(value).into_owned(),
                    ));
                }
            }
        }
        directory = subdirectory.take();
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_tags_require_valid_rational_offsets_and_denominators() {
        let mut tiff=b"II*\x00\x08\0\0\0\x02\0\x27\x88\x03\0\x01\0\0\0\xc8\0\0\0\x9a\x82\x05\0\x01\0\0\0\x26\0\0\0\0\0\0\0\x01\0\0\0\xfa\0\0\0".to_vec();
        assert_eq!(
            exif_details(&tiff),
            [
                ("ISO".into(), "ISO 200".into()),
                ("Exposure".into(), "1/250 s".into())
            ]
        );
        tiff[42] = 0;
        assert_eq!(exif_details(&tiff).len(), 1);
        tiff[30..34].fill(255);
        assert_eq!(exif_details(&tiff).len(), 1);
    }
    #[test]
    fn atomic_save_updates_metadata_without_changing_image_and_rejects_stale_revision() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("example.png");
        let original = image::RgbaImage::from_pixel(32, 24, image::Rgba([13, 64, 208, 140]));
        original.save(&path).unwrap();
        let before = read(&path).unwrap();
        assert_eq!(before.dimensions, Some([32, 24]));
        assert_eq!(before.editable, Some(EditableMetadata::default()));

        let fields = EditableMetadata {
            title: "Sunlight through trees".into(),
            description: "April test photo".into(),
            author: "Orhan".into(),
            copyright: "2026".into(),
            keywords: "trees, test".into(),
            taken: String::new(),
        };
        let after = write(&path, &before, &fields).unwrap();
        assert_eq!(after.editable.as_ref(), Some(&fields));
        assert_eq!(image::open(&path).unwrap().to_rgba8(), original);
        assert_eq!(read(&path).unwrap().editable.as_ref(), Some(&fields));
        assert!(
            write(
                &path,
                &before,
                &EditableMetadata {
                    title: "stale".into(),
                    ..fields.clone()
                }
            )
            .is_err()
        );
        assert_eq!(read(&path).unwrap().editable, Some(fields));
    }
}
