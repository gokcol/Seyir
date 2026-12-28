//! Image inspection, lossless metadata updates and privacy controls.
mod container;
pub(crate) mod fields;
mod headers;
mod iptc;
pub(crate) mod privacy;
mod xmp;
pub(crate) use privacy::tiff::for_reencoding as exif_for_reencoding;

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
    pub sources: fields::Sources,
    pub edit_note: Option<String>,
    path: PathBuf,
    revision: Revision,
}

impl ImageMetadata {
    pub(crate) fn can_sync(&self) -> bool {
        self.editable.is_some() && self.edit_note.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    layout
        .packet
        .as_deref()
        .map(xmp::without_previews)
        .transpose()
}

pub(crate) fn iptc_for_pixels(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let layout = container::Format::Jpeg.inspect(bytes)?;
    let mut segments = Vec::new();
    for range in layout.iptc_ranges {
        let packet = iptc::sync::for_pixels(&bytes[range])?;
        if !packet.is_empty() {
            segments.extend_from_slice(&[255, 237]);
            segments.extend_from_slice(
                &u16::try_from(packet.len() + 2)
                    .map_err(|e| e.to_string())?
                    .to_be_bytes(),
            );
            segments.extend(packet);
        }
    }
    Ok(segments)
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
        {
            if !layout.iptc_keywords.is_empty() {
                details.push(("IPTC keywords".into(), layout.iptc_keywords));
            }
            if let Some(packet) = layout.packet
                && let Ok(fields) = xmp::properties(&packet, &mut details)
            {
                append_xmp_details(&mut details, &fields);
            }
        }
        return Ok(ImageMetadata {
            byte_len: bytes.len() as u64,
            modified: None,
            dimensions,
            format,
            details,
            editable: None,
            sources: Default::default(),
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
    let mut sources = fields::Sources::default();
    let mut edit_note = None;
    if let Some(kind) = container::Format::detect(&signature[..signature_length]) {
        if revision.len > MAX_EDIT_FILE_BYTES {
            edit_note = Some(privacy::LIMIT.into());
        } else {
            let bytes = read_editable_bytes(&path, &revision)?;
            match headers::sources(&bytes) {
                Ok(data) => sources = data,
                Err(reason) => edit_note = Some(reason),
            }
            match kind.inspect(&bytes).and_then(|layout| {
                if !layout.iptc_keywords.is_empty() {
                    details.push(("IPTC keywords".into(), layout.iptc_keywords));
                }
                let mut fields = layout
                    .packet
                    .as_deref()
                    .map(|packet| xmp::properties(packet, &mut details))
                    .transpose()?
                    .unwrap_or_default();
                if let Some(taken) = sources.iptc.get(&fields::Key::Taken) {
                    use_capture_time(&mut details, taken);
                }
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
        sources,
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

/// Inspect the proof itself. An incomplete parse is never a clean bill of health.
pub(crate) fn export_privacy(bytes: &[u8]) -> Option<[bool; 4]> {
    use fields::Key::*;
    let h = headers::inspect(std::io::Cursor::new(bytes))?;
    if h.inconsistent {
        return None;
    }
    let data = headers::sources(bytes).ok()?;
    let has = |fields: &[fields::Key]| {
        data.entries().iter().any(|(_, map)| {
            fields
                .iter()
                .any(|key| map.get(key).is_some_and(|v| !v.is_empty()))
        })
    };
    let location = h.gps || h.location || has(&[Latitude, Longitude, Altitude, City, Country]);
    let camera = has(&[Make, Model, Lens, Iso, Aperture, Exposure, Focal]);
    let personal = has(&[
        Title,
        Author,
        Artist,
        Copyright,
        Description,
        Keywords,
        Comment,
    ]);
    // Reencoding drops the EXIF preview directory, Photoshop thumbnails and
    // embedded XMP previews. Verify the XMP packet is already sanitized.
    let layout = container::Format::detect(bytes)?.inspect(bytes).ok()?;
    let mut previews = h.preview;
    if let Some(xmp) = layout.packet {
        previews |= xmp::without_previews(&xmp).ok()? != xmp;
    }
    Some([location, camera, personal, previews])
}

/// The browser stores just the searchable text and a presence bit. Never
/// extract coordinates or fall back to scanning the contents of a photo.
pub(crate) fn keyword_location(path: &Path) -> Option<(String, bool)> {
    let info = if crate::archive::parent(path).is_some() {
        headers::inspect(std::io::Cursor::new(crate::archive::read(path).ok()?))?
    } else {
        headers::inspect(BufReader::new(File::open(path).ok()?))?
    };
    if info.iptc_keywords.is_empty() || info.iptc_keywords == info.keywords {
        return Some((info.keywords, info.gps));
    }
    let mut seen = std::collections::HashSet::new();
    let keywords = info
        .keywords
        .split(',')
        .chain(info.iptc_keywords.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .collect::<Vec<_>>()
        .join(", ");
    Some((keywords, info.gps))
}

pub(crate) fn capture_tags(path: &Path) -> Option<Vec<(String, String)>> {
    // Only inspect image headers. Loading editable XMP would read the entire file.
    if crate::archive::parent(path).is_some() {
        return read_tags(std::io::Cursor::new(crate::archive::read(path).ok()?));
    }
    read_tags(BufReader::new(File::open(path).ok()?))
}

fn use_capture_time(tags: &mut Vec<(String, String)>, taken: &str) {
    if taken.is_empty() || tags.iter().any(|(key, _)| key == "Date taken") {
        return;
    }
    // Filtering and sorting consume the same camera-local format as EXIF.
    tags.push(("Date taken".into(), taken.replacen('-', ":", 2)));
}

fn read_tags(mut file: impl Read + std::io::Seek) -> Option<Vec<(String, String)>> {
    if let Some(mut info) = headers::inspect(&mut file) {
        if let Some(date) = xmp::capture_time(&info.xmp_times).or(info.iptc_taken) {
            use_capture_time(&mut info.details, &date);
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
    let mut resolution = [None, None];
    let mut resolution_unit = None;
    for level in 0..2 {
        let Some(offset) = directory.and_then(|value| usize::try_from(value).ok()) else {
            break;
        };
        let Some(count) = u16_at(offset) else { break };
        for index in 0..usize::from(count.min(4096)) {
            let Some(entry) = offset.checked_add(2 + index * 12) else {
                break;
            };
            if bytes.len().saturating_sub(entry) < 12 {
                break;
            }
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
            if kind == 3
                && count == 1
                && let Some(value) = u16_at(entry + 8)
            {
                let (label, value) = match (tag, value) {
                    (0x0112, 1..=8) => ("Orientation", value.to_string()),
                    (0x0128, 2 | 3) if level == 0 => {
                        resolution_unit = Some(if value == 2 { "ppi" } else { "px/cm" });
                        continue;
                    }
                    (0x8827, 1..) => ("ISO", format!("ISO {value}")),
                    // Bit zero says whether the flash fired. The other defined
                    // bits describe mode, red-eye reduction and return status.
                    (0x9209, 0..=127) => (
                        "Flash fired",
                        if value & 1 == 1 { "Yes" } else { "No" }.into(),
                    ),
                    (0xa001, 1) => ("Color space", "sRGB".into()),
                    (0xa001, 2) => ("Color space", "Adobe RGB".into()),
                    (0xa403, 0) => ("White balance", "Auto".into()),
                    (0xa403, 1) => ("White balance", "Manual".into()),
                    (0xa405, 1..) => ("35 mm equivalent", format!("{value} mm")),
                    _ => continue,
                };
                entries.push((label.into(), value));
                continue;
            }
            if count == 1
                && matches!(
                    (tag, kind),
                    (0x011a | 0x011b | 0x829a | 0x829d | 0x920a, 5) | (0x9204, 10)
                )
                && let Some(off @ 8..) = u32_at(entry + 8).map(|v| v as usize)
                && let (Some(n), Some(d)) = (u32_at(off), off.checked_add(4).and_then(u32_at))
                && d > 0
            {
                if tag == 0x9204 {
                    // Exposure bias is a signed rational, including zero EV.
                    if (d as i32) > 0 {
                        let ev = f64::from(n as i32) / f64::from(d);
                        let value = if n == 0 {
                            "0 EV".into()
                        } else {
                            format!("{ev:+.2} EV")
                        };
                        entries.push(("Exposure compensation".into(), value));
                    }
                    continue;
                }
                if n == 0 {
                    continue;
                }
                let x = f64::from(n) / f64::from(d);
                let (label, value) = match tag {
                    0x011a | 0x011b => {
                        if level == 0 {
                            resolution[usize::from(tag - 0x011a)] = Some(x);
                        }
                        continue;
                    }
                    0x829a if x < 0.5 => ("Exposure", format!("1/{:.0} s", 1. / x)),
                    0x829a => ("Exposure", format!("{x:.2} s")),
                    0x829d => ("Aperture", format!("f/{x:.1}")),
                    _ => ("Focal length", format!("{x:.1} mm")),
                };
                entries.push((label.into(), value));
            }
            let label = match tag {
                0x010e => "EXIF description",
                0x010f => "Camera make",
                0x0110 => "Camera model",
                0x0131 => "Software",
                0x0132 => "EXIF modified",
                0x013b => "EXIF artist",
                0x8298 => "EXIF copyright",
                0x9003 => "Date taken",
                0x9004 => "Date digitized",
                0xa434 => "Lens model",
                _ => continue,
            };
            if kind != 2
                || !(1..=4096).contains(&count)
                || entries.iter().any(|(key, _)| key == label)
            {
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
                let text = String::from_utf8_lossy(value);
                if tag == 0x9004
                    && chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y:%m:%d %H:%M:%S")
                        .is_err()
                {
                    continue;
                }
                if !text.trim().is_empty() {
                    entries.push((label.to_owned(), text.into_owned()));
                }
            }
        }
        directory = subdirectory.take();
    }
    // Report print density only when the file supplies both axes and a unit.
    if let ([Some(x), Some(y)], Some(unit)) = (resolution, resolution_unit) {
        let density = |v: f64| {
            format!("{v:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        entries.push((
            "Print resolution".into(),
            format!("{} × {} {unit}", density(x), density(y)),
        ));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera_and_scan_tags(little: bool) -> Vec<u8> {
        let short = |v: u16| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let long = |v: u32| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let inline = |v| {
            let [a, b] = short(v);
            [a, b, 0, 0]
        };
        let mut data = if little {
            b"II".to_vec()
        } else {
            b"MM".to_vec()
        };
        data.extend(short(42));
        data.extend(long(8));
        let main = [
            (0x010e, 2, 4, *b"Art\0"),
            (0x011a, 5, 1, long(164)),
            (0x011b, 5, 1, long(172)),
            (0x0128, 3, 1, inline(2)),
            (0x8769, 4, 1, long(74)),
        ];
        let sub = [
            (0x9004, 2, 20, long(180)),
            (0x9204, 10, 1, long(200)),
            (0x9209, 3, 1, inline(0x19)),
            (0xa001, 3, 1, inline(1)),
            (0xa403, 3, 1, inline(0)),
            (0xa405, 3, 1, inline(50)),
            (0xa431, 2, 4, *b"Sec\0"), // Serial numbers are private.
        ];
        for dir in [&main[..], &sub[..]] {
            data.extend(short(dir.len() as u16));
            for &(tag, kind, count, bytes) in dir {
                data.extend(short(tag));
                data.extend(short(kind));
                data.extend(long(count));
                data.extend(bytes);
            }
            data.extend(long(0));
        }
        assert_eq!(data.len(), 164);
        for v in [300, 1, 300, 2] {
            data.extend(long(v));
        }
        data.extend(b"2024:02:29 01:02:03\0");
        data.extend(long((-1_i32) as u32));
        data.extend(long(3));
        data
    }

    #[test]
    fn scan_details_and_camera_values_preserve_units_and_privacy() {
        for little in [false, true] {
            let data = camera_and_scan_tags(little);
            let fields = exif_details(&data);
            assert_eq!(
                fields,
                [
                    ("EXIF description", "Art"),
                    ("Date digitized", "2024:02:29 01:02:03"),
                    ("Exposure compensation", "-0.33 EV"),
                    ("Flash fired", "Yes"),
                    ("Color space", "sRGB"),
                    ("White balance", "Auto"),
                    ("35 mm equivalent", "50 mm"),
                    ("Print resolution", "300 × 150 ppi"),
                ]
                .map(|(k, v)| (k.to_string(), v.to_string()))
            );
        }
    }

    #[test]
    fn invalid_or_absent_tags_never_infer_camera_settings() {
        let mut data = camera_and_scan_tags(true);
        for end in 0..data.len() {
            let _ = exif_details(&data[..end]);
        }
        data[54] = 3;
        data[108] = 0x10;
        data[132] = 1;
        data[200..204].fill(0);
        let fields = exif_details(&data);
        for (label, value) in [
            ("Print resolution", "300 × 150 px/cm"),
            ("Flash fired", "No"),
            ("White balance", "Manual"),
            ("Exposure compensation", "0 EV"),
        ] {
            assert!(fields.contains(&(label.into(), value.into())));
        }
        data[30..34].fill(255); // invalid horizontal resolution offset
        data[180..199].fill(b' ');
        data[204..208].fill(0); // invalid EV denominator
        for i in [108, 120, 132, 144] {
            data[i..i + 2].fill(255);
        }
        data[144..146].fill(0); // focal length unknown
        assert_eq!(
            exif_details(&data),
            [("EXIF description".into(), "Art".into())]
        );
    }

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
