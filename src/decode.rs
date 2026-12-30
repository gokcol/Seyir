//! Bounded image opening for the viewer. Input pixels stay separate from view transforms.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::{
    fs::{self, File},
    io::{BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

pub(crate) mod animation;
#[cfg(target_os = "macos")]
mod macos;
mod pfm;
mod photoshop;
#[cfg(target_os = "windows")]
mod windows;

pub(crate) const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DECODE_BYTES: u64 = 384 * 1024 * 1024;
const MAX_SIDE: u32 = 32_768;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_THUMBNAIL_SIDE: u32 = 1024;
const MAX_SVG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SVG_PIXELS: u64 = 16 * 1024 * 1024;

pub(crate) struct Decoded {
    pub pixels: RgbaImage,
    pub format: String,
}

pub(crate) const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "apng", "webp", "gif", "tif", "tiff", "bmp", "ico", "pnm", "pbm",
    "pgm", "ppm", "pam", "tga", "dds", "hdr", "ff", "svg", "svgz", "heic", "heif", "heics", "avif",
    "jp2", "j2k", "jpf", "jpx", "psd", "raw", "dng", "arw", "cr2", "cr3", "nef", "raf", "orf",
    "rw2", "jxl", "exr", "qoi", "psb", "pfm", "mpo", "jpe", "jif", "jfi", "hif", "heifs", "avifs",
    "nrw", "pef", "srw", "rwl", "3fr", "iiq", "mos", "x3f", "crw", "erf",
];

/// For folder browsing only. Explicit opens also detect renamed files by signature.
pub(crate) fn recognized_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

pub(crate) fn decode(path: &Path) -> Result<Decoded, String> {
    if crate::archive::parent(path).is_some() {
        return decode_reader(path, Cursor::new(crate::archive::read(path)?));
    }
    validate_file(fs::metadata(path).map_err(read_error)?)?;
    let input = File::open(path).map_err(read_error)?;
    validate_file(input.metadata().map_err(read_error)?)?;
    decode_reader(path, BufReader::new(input))
}

fn decode_reader(path: &Path, mut reader: impl std::io::BufRead + Seek) -> Result<Decoded, String> {
    let mut probe = Vec::with_capacity(512);
    reader
        .by_ref()
        .take(512)
        .read_to_end(&mut probe)
        .map_err(read_error)?;
    reader.seek(SeekFrom::Start(0)).map_err(read_error)?;
    let extension = path.extension().and_then(|ext| ext.to_str());
    if probe.starts_with(b"8BPS") {
        let bytes = read_bounded(reader, MAX_FILE_BYTES)?;
        let pixels = photoshop::composite(&bytes)
            .or_else(|cause| platform_image(&bytes, "Photoshop").map_err(|_| cause))?;
        return Ok(Decoded {
            pixels,
            format: "Photoshop (composite)".into(),
        });
    }
    if matches!(probe.get(..3), Some(b"PF\n" | b"Pf\n" | b"PF\r" | b"Pf\r")) {
        let bytes = read_bounded(reader, MAX_FILE_BYTES)?;
        return Ok(Decoded {
            pixels: pfm::decode(&bytes)?,
            format: "Portable FloatMap".into(),
        });
    }
    let detected = image::guess_format(&probe).ok();
    let exact_format = detected.or_else(|| extension.and_then(ImageFormat::from_extension));
    let native = native_label(&probe, None).or_else(|| match detected {
        Some(ImageFormat::Avif) => Some("AVIF"),
        // TIFF-based RAW images can include a small ordinary TIFF preview.
        Some(ImageFormat::Tiff) => {
            native_label(&probe, extension).filter(|label| *label == "Camera RAW")
        }
        None => native_label(&probe, extension),
        _ => None,
    });
    if let Some(label) = native {
        let bytes = read_bounded(reader, MAX_FILE_BYTES)?;
        let result = platform_image(&bytes, label);
        #[cfg(windows)]
        let result = result.map_err(|error| {
            if let Some(extension) = match label {
                "HEIF" | "HEIC" => Some("HEIF Image Extensions"),
                "Camera RAW" => Some("Raw Image Extension"),
                "AVIF" => Some("AV1 Video Extension"),
                _ => None,
            } {
                return format!("{label} · Microsoft Store → {extension}\n{error}");
            }
            error
        });
        return result.map(|pixels| Decoded {
            pixels,
            format: label.into(),
        });
    }

    if let Some(format) = exact_format {
        return decode_raster(reader, format);
    }

    let gzip = probe.starts_with(&[0x1f, 0x8b]);
    if svg_extension(extension) || looks_like_svg(&probe) || gzip {
        let bytes = if gzip {
            read_bounded(flate2::read::GzDecoder::new(reader), MAX_SVG_BYTES)?
        } else {
            read_bounded(reader, MAX_SVG_BYTES)?
        };
        let pixels = decode_svg(&bytes)?;
        return Ok(Decoded {
            pixels,
            format: "SVG".into(),
        });
    }

    Err("Seyir could not identify a supported image format in this file.".into())
}

// Explorer placeholders must only be hydrated by an explicit open.
#[cfg(any(windows, test))]
fn placeholder(attributes: u32) -> bool {
    attributes & (0x1000 | 0x40000 | 0x400000) != 0
}
pub(crate) fn online_only(path: &Path) -> bool {
    path.metadata().as_ref().is_ok_and(online_metadata)
}
#[cfg(windows)]
pub(crate) fn online_metadata(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    placeholder(m.file_attributes())
}
// SF_DATALESS in <sys/stat.h>. Observe the inode only. Opening the file
// just to test it could ask a File Provider to download the entire photo.
#[cfg(any(target_os = "macos", test))]
fn dataless(flags: u32) -> bool {
    flags & 0x4000_0000 != 0
}
#[cfg(target_os = "macos")]
pub(crate) fn online_metadata(m: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    dataless(m.st_flags())
}
#[test]
fn mac_background_reads_skip_only_dataless_items() {
    assert!(dataless(0x4000_0000));
    assert!(dataless(0x4000_8000));
    assert!(!dataless(0x8000));
    assert!(!dataless(0));
}
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn online_metadata(_: &fs::Metadata) -> bool {
    false
}
#[test]
fn placeholder_flags_exclude_normal_hidden_and_pinned_files() {
    for attr in [0x1000, 0x40020, 0x400000] {
        assert!(placeholder(attr))
    }
    assert!(!placeholder(0x80022));
}
// No fallback to a second full raster decode. A failed preview is harmless.
pub(crate) fn progressive(path: &Path, len: u64) -> Option<([u32; 2], RgbaImage)> {
    if len > MAX_FILE_BYTES || svg_extension(path.extension().and_then(|e| e.to_str())) {
        return None;
    }
    let input = path.to_owned();
    crate::work::bounded_read(std::time::Duration::from_secs(4), move || {
        Ok(early_image(&input, len))
    })
    .ok()
    .flatten()
}
fn preview_size([w, h]: [u32; 2]) -> bool {
    u64::from(w) * u64::from(h) >= 16_000_000 && validate_dimensions(w, h).is_ok()
}

fn early_image(path: &Path, len: u64) -> Option<([u32; 2], RgbaImage)> {
    #[cfg(windows)]
    use self::windows as native;
    #[cfg(target_os = "macos")]
    use macos as native;
    if len > MAX_FILE_BYTES
        || online_only(path)
        || crate::archive::parent(path).is_some()
        || svg_extension(path.extension().and_then(|e| e.to_str()))
    {
        return None;
    }
    // Skip a second trip through the native codec for ordinary small files.
    if len < 512 * 1024 && !preview_size(raster_dimensions(path)?) {
        return None;
    }
    // Query dimensions and scale through a single native decoder instance.
    native::preview(path)
}
pub(crate) fn thumbnail(path: &Path, max_edge: u32) -> Result<RgbaImage, String> {
    if online_only(path) {
        return Err("Online-only file".into());
    }
    local_thumbnail(path, max_edge)
}

// Thumbnail workers already check the placeholder flag before consulting
// either cache. Avoid a second metadata round trip on slow volumes.
pub(crate) fn local_thumbnail(path: &Path, max_edge: u32) -> Result<RgbaImage, String> {
    let path = path.to_owned();
    crate::work::bounded_read(std::time::Duration::from_secs(12), move || {
        render_thumbnail(&path, max_edge)
    })
}
fn render_thumbnail(path: &Path, max_edge: u32) -> Result<RgbaImage, String> {
    let max_edge = max_edge.clamp(1, MAX_THUMBNAIL_SIDE);
    // Use the same bounded SVG renderer for previews and full-size opens.
    #[cfg(any(target_os = "macos", windows))]
    if crate::archive::parent(path).is_none()
        && !svg_extension(path.extension().and_then(|ext| ext.to_str()))
    {
        #[cfg(windows)]
        use self::windows as native;
        #[cfg(target_os = "macos")]
        use macos as native;
        validate_file(fs::metadata(path).map_err(read_error)?)?;
        if let Ok(pixels) = native::thumbnail(path, max_edge) {
            return Ok(pixels);
        }
    }
    let pixels = decode(path)?.pixels;
    if pixels.width().max(pixels.height()) <= max_edge {
        return Ok(pixels);
    }
    Ok(DynamicImage::ImageRgba8(pixels)
        .thumbnail(max_edge, max_edge)
        .into_rgba8())
}

/// A compressed file can still expand to hundreds of megabytes. Only prefetch
/// raster images whose headers predict a modest memory footprint.
pub(crate) fn preload_bytes(path: &Path) -> Option<usize> {
    if online_only(path) || path.metadata().ok()?.len() >= 12 * 1024 * 1024 {
        return None;
    }
    let [w, h] = raster_dimensions(path)?;
    let count = u64::from(w) * u64::from(h);
    (count <= 16 * 1024 * 1024).then(|| count as usize * 4)
}

pub(crate) fn display_dimensions(path: &Path) -> Option<[u32; 2]> {
    if online_only(path) {
        return None;
    }
    raster_dimensions(path).or_else(|| {
        // Never compare the thumbnail size with the original shown in Info Overlay.
        #[cfg(any(target_os = "macos", windows))]
        if crate::archive::parent(path).is_none()
            && !svg_extension(path.extension().and_then(|ext| ext.to_str()))
        {
            #[cfg(windows)]
            use self::windows as native;
            #[cfg(target_os = "macos")]
            use macos as native;
            validate_file(fs::metadata(path).ok()?).ok()?;
            if let Ok(size) = native::dimensions(path) {
                return Some(size);
            }
        }
        let pixels = decode(path).ok()?.pixels;
        Some([pixels.width(), pixels.height()])
    })
}
fn raster_dimensions(path: &Path) -> Option<[u32; 2]> {
    if crate::archive::parent(path).is_some() {
        let data = crate::archive::read(path).ok()?;
        return dimensions(
            ImageReader::new(Cursor::new(data))
                .with_guessed_format()
                .ok()?,
        );
    }
    validate_file(fs::metadata(path).ok()?).ok()?;
    dimensions(ImageReader::open(path).ok()?.with_guessed_format().ok()?)
}
fn dimensions(mut reader: ImageReader<impl std::io::BufRead + Seek>) -> Option<[u32; 2]> {
    reader.limits(decoder_limits());
    if let Ok(mut decoder) = reader.into_decoder() {
        let (w, h) = decoder.dimensions();
        return Some(if decoder.orientation().is_ok_and(|o| o.to_exif() >= 5) {
            [h, w]
        } else {
            [w, h]
        });
    }
    None
}

fn read_error(error: std::io::Error) -> String {
    format!("Could not read the image. {error}")
}

fn validate_file(input: fs::Metadata) -> Result<(), String> {
    if !input.is_file() {
        return Err("Choose an image file.".into());
    }
    if input.len() > MAX_FILE_BYTES {
        return Err("Images larger than 256 MiB exceed the file limit.".into());
    }
    Ok(())
}

fn decode_raster<R: std::io::BufRead + Seek>(
    reader: R,
    format: ImageFormat,
) -> Result<Decoded, String> {
    if format == ImageFormat::WebP {
        let mut decoder =
            image::codecs::webp::WebPDecoder::new(reader).map_err(|e| e.to_string())?;
        if decoder.has_animation() {
            let (w, h) = decoder.dimensions();
            validate_animation(w, h)?;
        }
        decoder
            .set_limits(decoder_limits())
            .map_err(|e| e.to_string())?;
        return decode_pixels(decoder, format);
    }
    if format == ImageFormat::Png {
        let mut decoder = image::codecs::png::PngDecoder::with_limits(reader, decoder_limits())
            .map_err(|e| e.to_string())?;
        if decoder.is_apng().map_err(|e| e.to_string())? {
            use image::AnimationDecoder;
            let (w, h) = decoder.dimensions();
            validate_animation(w, h)?;
            let orientation = decoder
                .orientation()
                .unwrap_or(image::metadata::Orientation::NoTransforms);
            let frame = decoder
                .apng()
                .map_err(|e| e.to_string())?
                .into_frames()
                .next()
                .ok_or("No PNG animation frames")?
                .map_err(|e| e.to_string())?;
            let mut image = DynamicImage::ImageRgba8(frame.into_buffer());
            image.apply_orientation(orientation);
            return Ok(Decoded {
                pixels: image.into_rgba8(),
                format: "APNG".into(),
            });
        }
        return decode_pixels(decoder, format);
    }
    let mut reader = ImageReader::with_format(reader, format);
    reader.limits(decoder_limits());
    let decoder = reader
        .into_decoder()
        .map_err(|error| format!("Could not open the {format:?} image. {error}"))?;
    decode_pixels(decoder, format)
}

fn validate_animation(w: u32, h: u32) -> Result<(), String> {
    validate_dimensions(w, h)?;
    // The APNG compositor uses several canvas-sized buffers in addition to the frame queue.
    if u64::from(w) * u64::from(h) > 16 * 1024 * 1024 {
        return Err("Animation exceeds the frame memory limit.".into());
    }
    Ok(())
}

fn decode_pixels(mut decoder: impl ImageDecoder, format: ImageFormat) -> Result<Decoded, String> {
    let (width, height) = decoder.dimensions();
    validate_dimensions(width, height)?;
    if decoder.total_bytes() > MAX_DECODE_BYTES {
        return Err("The decoded image would exceed Seyir’s memory limit.".into());
    }
    let profile = decoder.icc_profile().ok().flatten();
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| format!("Could not decode the {format:?} image. {error}"))?;
    image.apply_orientation(orientation);
    let mut pixels = display_pixels(image);
    if let Some(bytes) = profile {
        normalize_color(&mut pixels, &bytes)?;
    }
    Ok(Decoded {
        pixels,
        format: raster_name(format).into(),
    })
}

// The canvas and all pixel operations use display-referred sRGB. Floating
// point HDR and OpenEXR decoders give us linear RGB, with linear alpha.
fn display_pixels(image: DynamicImage) -> RgbaImage {
    if !matches!(
        image,
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_)
    ) {
        return image.into_rgba8();
    }
    fn encode(x: f32) -> u8 {
        let x = x.clamp(0., 1.);
        let v = if x <= 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (v * 255.).round() as u8
    }
    let rgba = image.into_rgba32f();
    RgbaImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba[(x, y)].0;
        image::Rgba([
            encode(r),
            encode(g),
            encode(b),
            (a.clamp(0., 1.) * 255.).round() as u8,
        ])
    })
}

// Return true only when the source profile must be replaced on output.
// Non-RGB profiles do not describe the RGB triplets returned by an RGB decoder.
pub(crate) fn normalize_color(pixels: &mut RgbaImage, bytes: &[u8]) -> Result<bool, String> {
    use moxcms::{ColorProfile, Layout};
    if bytes.get(16..20) != Some(b"RGB ") || bytes.len() > 4 * 1024 * 1024 {
        return Ok(false);
    }
    let Ok(profile) = ColorProfile::new_from_slice(bytes) else {
        return Ok(false);
    };
    let transform = profile
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            Default::default(),
        )
        .map_err(|e| format!("Cannot convert the image color profile. {e}"))?;
    let stride = pixels.width() as usize * 4;
    let mut line = vec![0; stride];
    for row in pixels.as_mut().chunks_exact_mut(stride.max(1)) {
        transform
            .transform(row, &mut line)
            .map_err(|e| e.to_string())?;
        for (out, src) in line.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
            out[3] = src[3];
        }
        row.copy_from_slice(&line);
    }
    Ok(true)
}

pub(crate) fn decoder_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    limits
}

pub(crate) fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0
        || height == 0
        || width > MAX_SIDE
        || height > MAX_SIDE
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(format!(
            "Image dimensions {width} × {height} exceed Seyir’s display limits."
        ));
    }
    Ok(())
}

fn read_bounded(reader: impl Read, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read image data. {error}"))?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "Image data exceeds the {} MiB file limit.",
            max >> 20
        ));
    }
    Ok(bytes)
}

fn svg_extension(extension: Option<&str>) -> bool {
    extension.is_some_and(|ext| ext.eq_ignore_ascii_case("svg") || ext.eq_ignore_ascii_case("svgz"))
}

fn looks_like_svg(probe: &[u8]) -> bool {
    let text = String::from_utf8_lossy(probe);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg")
        || text.starts_with("<!DOCTYPE svg")
        || (text.starts_with("<?xml") || text.starts_with("<!--")) && text.contains("<svg")
}

pub(crate) fn camera_raw(extension: &str) -> bool {
    native_label(&[], Some(extension)) == Some("Camera RAW")
}

fn native_label(probe: &[u8], extension: Option<&str>) -> Option<&'static str> {
    // ISO BMFF major brand is at offset 8; skip the minor version at 12.
    if probe.get(4..8) == Some(b"ftyp")
        && let Some(header) = probe.get(..4)
    {
        let header = u32::from_be_bytes(header.try_into().ok()?) as usize;
        let brands = probe.get(..header.min(probe.len()))?;
        let mut brands = brands
            .get(8..12)?
            .as_chunks::<4>()
            .0
            .iter()
            .chain(brands.get(16..).unwrap_or_default().as_chunks::<4>().0);
        if brands
            .clone()
            .any(|brand| matches!(brand, b"avif" | b"avis"))
        {
            return Some("AVIF");
        }
        if brands.any(|brand| {
            matches!(
                brand,
                b"heic"
                    | b"heix"
                    | b"hevc"
                    | b"hevx"
                    | b"heis"
                    | b"heim"
                    | b"hevs"
                    | b"hevm"
                    | b"mif1"
                    | b"msf1"
            )
        }) {
            return Some("HEIF");
        }
    }
    match extension?.to_ascii_lowercase().as_str() {
        "heic" | "heif" | "heics" | "hif" | "heifs" => Some("HEIF"),
        "avif" | "avifs" => Some("AVIF"),
        "jp2" | "j2k" | "jpf" | "jpx" => Some("JPEG 2000"),
        "psd" | "psb" => Some("Photoshop (composite)"),
        "raw" | "dng" | "arw" | "cr2" | "cr3" | "nef" | "raf" | "orf" | "rw2" | "nrw" | "pef"
        | "srw" | "rwl" | "3fr" | "iiq" | "mos" | "x3f" | "crw" | "erf" => Some("Camera RAW"),
        "jxl" => Some("JPEG XL"),

        _ => None,
    }
}

fn raster_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Png => "PNG",
        ImageFormat::WebP => "WebP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Pnm => "PNM",
        ImageFormat::Tga => "TGA",
        ImageFormat::Dds => "DDS",
        ImageFormat::Hdr => "Radiance HDR",
        ImageFormat::Farbfeld => "farbfeld",
        ImageFormat::OpenExr => "OpenEXR",
        ImageFormat::Qoi => "QOI",
        _ => "Image",
    }
}

pub(crate) const CODEC_HINT: &str =
    "Check system support for this format or try a PNG or JPEG copy.";

fn platform_image(bytes: &[u8], format: &str) -> Result<RgbaImage, String> {
    #[cfg(target_os = "macos")]
    let result = macos::decode(bytes);
    #[cfg(target_os = "windows")]
    let result = windows::decode(bytes);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let result = {
        let _ = bytes;
        Err("This platform has no native image decoder.".into())
    };
    result.map_err(|error| format!("{format} · {}\n{error}", crate::i18n::tr(CODEC_HINT)))
}

pub(crate) fn decode_svg(bytes: &[u8]) -> Result<RgbaImage, String> {
    render_svg(bytes, None)
}

pub(crate) fn svg_overlay(bytes: &[u8]) -> Result<RgbaImage, String> {
    render_svg(bytes, Some(1536.))
}

// Bound expansion before building the render tree. Repeated <use> of
// nested groups can turn a tiny SVG into millions of paths.
fn check_svg_cost(document: &roxmltree::Document<'_>) -> Result<(), String> {
    use std::collections::HashMap;
    let too_large = "The SVG is too complex to render.";
    let mut ids = HashMap::new();
    let mut styles = 0usize;
    let mut count = 0usize;
    for node in document.descendants().filter(|n| n.is_element()) {
        count += 1;
        if let Some(id) = node.attribute("id") {
            ids.entry(id).or_insert(node);
        }
        if node.has_tag_name("style") {
            styles += node.text().unwrap_or("").matches(['{', ',']).count();
        }
    }
    if styles.saturating_mul(count) > 4_000_000 {
        return Err(too_large.into());
    }
    let mut budget = 250_000usize;
    let mut stack = vec![(document.root_element(), 0usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth >= 64 || budget == 0 {
            return Err(too_large.into());
        }
        budget -= 1;
        if node.has_tag_name("use")
            && let Some(target) = node
                .attributes()
                .find(|a| a.name() == "href")
                .and_then(|a| a.value().strip_prefix('#'))
                .and_then(|id| ids.get(id))
        {
            stack.push((*target, depth + 1));
        }
        stack.extend(
            node.children()
                .filter(|n| n.is_element())
                .map(|n| (n, depth + 1)),
        );
    }
    Ok(())
}

fn render_svg(bytes: &[u8], overlay_size: Option<f32>) -> Result<RgbaImage, String> {
    use resvg::{tiny_skia, usvg};
    let xml = std::str::from_utf8(bytes).map_err(|_| "This SVG is not UTF-8.".to_owned())?;
    // Accept a conventional SVG doctype without enabling DTD resolution.
    // Internal subsets and entities remain prohibited.
    let stripped;
    let xml = if let Some(start) = xml.find("<!DOCTYPE svg")
        && !xml[..start].contains("<svg")
    {
        let end = start + xml[start..].find('>').ok_or("Invalid SVG doctype.")?;
        let declaration = xml[start + 13..end].trim();
        if declaration.contains(['[', ']', '<'])
            || !(declaration.is_empty()
                || declaration.starts_with("PUBLIC ")
                || declaration.starts_with("SYSTEM "))
        {
            return Err("Unsupported SVG doctype.".into());
        }
        stripped = format!("{}{}", &xml[..start], &xml[end + 1..]);
        stripped.as_str()
    } else {
        xml
    };
    let options = roxmltree::ParsingOptions {
        nodes_limit: 120_000,
        ..Default::default()
    };
    let document = roxmltree::Document::parse_with_options(xml, options)
        .map_err(|error| format!("Could not read SVG. {error}"))?;
    if document.root_element().tag_name().name() != "svg" {
        return Err("The file does not contain an SVG image.".into());
    }
    if document
        .descendants()
        .any(|node| node.ancestors().take(65).count() == 65)
    {
        return Err("The SVG has too many nested elements.".into());
    }

    check_svg_cost(&document)?;
    let embedded_pixels = Mutex::new(MAX_SVG_PIXELS);
    let options = usvg::Options {
        // Vector artwork without lettering skips system font enumeration.
        fontdb: if document.descendants().any(|node| node.has_tag_name("text")) {
            svg_fonts()
        } else {
            Arc::default()
        },
        image_href_resolver: usvg::ImageHrefResolver {
            // Restrict data URLs to supported raster formats. In particular, a
            // nested SVG or an external resource cannot bypass the input limits.
            resolve_data: Box::new(|_, data, _| {
                let format = image::guess_format(&data).ok()?;
                if !matches!(
                    format,
                    ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
                ) {
                    return None;
                }
                let (width, height) = ImageReader::with_format(Cursor::new(data.as_ref()), format)
                    .into_dimensions()
                    .ok()?;
                validate_dimensions(width, height).ok()?;
                let area = u64::from(width) * u64::from(height);
                let mut remaining = embedded_pixels.lock().ok()?;
                *remaining = remaining.checked_sub(area)?;
                match format {
                    ImageFormat::Png => Some(usvg::ImageKind::PNG(data)),
                    ImageFormat::Jpeg => Some(usvg::ImageKind::JPEG(data)),
                    ImageFormat::Gif => Some(usvg::ImageKind::GIF(data)),
                    ImageFormat::WebP => Some(usvg::ImageKind::WEBP(data)),
                    _ => None,
                }
            }),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let scene = usvg::Tree::from_xmltree(&document, &options)
        .map_err(|error| format!("Could not render SVG. {error}"))?;
    let size = scene.size();
    let width = size.width().ceil() as u32;
    let height = size.height().ceil() as u32;
    validate_dimensions(width, height)?;
    if u64::from(width) * u64::from(height) > MAX_SVG_PIXELS {
        return Err("The SVG canvas exceeds Seyir’s 16 megapixel rendering limit.".into());
    }
    let scale = overlay_size.map_or(1., |limit| limit / size.width().max(size.height()));
    if !scale.is_finite() || scale > 1_000_000. {
        return Err("Invalid SVG scale.".into());
    }
    let (width, height) = if overlay_size.is_some() {
        (
            (size.width() * scale).ceil().max(1.) as u32,
            (size.height() * scale).ceil().max(1.) as u32,
        )
    } else {
        (width, height)
    };
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or("Could not allocate the SVG canvas.")?;
    resvg::render(
        &scene,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    straight_pixels(width, height, pixmap.take())
}

pub(crate) fn svg_fonts() -> Arc<resvg::usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        db.set_sans_serif_family("Arial");
        db.set_serif_family("Times New Roman");
        db.set_monospace_family("Courier New");
        Arc::new(db)
    }))
}

/// Both native Apple bitmaps and resvg return premultiplied RGBA. Decode it once
/// into the straight alpha expected by the viewer and clipboard.
fn straight_pixels(width: u32, height: u32, mut pixels: Vec<u8>) -> Result<RgbaImage, String> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for value in &mut pixel[..3] {
                *value = ((u32::from(*value) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "The decoder returned an incomplete image.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qoi_and_openexr_use_the_bundled_decoders() {
        let dir = tempfile::tempdir().unwrap();
        let qoi = dir.path().join("sample.qoi");
        let exr = dir.path().join("sample.exr");
        let image = RgbaImage::from_pixel(31, 17, image::Rgba([12, 34, 56, 230]));
        image.save(&qoi).unwrap();
        assert_eq!(decode(&qoi).unwrap().pixels, image);
        DynamicImage::ImageRgba8(image)
            .into_rgba32f()
            .save(&exr)
            .unwrap();
        assert_eq!(decode(&exr).unwrap().pixels.dimensions(), (31, 17));
        assert!(recognized_path(&qoi) && recognized_path(&exr));
    }

    #[test]
    fn stereo_jpeg_opens_the_first_view_and_extra_raw_types_are_indexed() {
        let dir = tempfile::tempdir().unwrap();
        let mut photos = Vec::new();
        for (width, height) in [(6, 4), (4, 6)] {
            image::codecs::jpeg::JpegEncoder::new(&mut photos)
                .encode_image(&image::RgbImage::new(width, height))
                .unwrap();
        }
        for ext in ["MPO", "jpe", "jfi", "jif"] {
            let path = dir.path().join(format!("stereo.{ext}"));
            std::fs::write(&path, &photos).unwrap();
            assert!(recognized_path(&path));
            assert_eq!(decode(&path).unwrap().pixels.dimensions(), (6, 4));
        }
        for extension in ["PEF", "nrw", "srw", "crw", "3fr"] {
            assert!(recognized_path(
                &dir.path().join(format!("photo.{extension}"))
            ));
            assert_eq!(native_label(&[], Some(extension)), Some("Camera RAW"));
        }
    }

    #[test]
    fn identifies_native_brands_and_prefers_avif() {
        let avif = b"\0\0\0\x1cftypmif1\0\0\0\0mif1heicavif";
        let heif = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";
        assert_eq!(native_label(avif, Some("jpg")), Some("AVIF"));
        assert_eq!(native_label(heif, None), Some("HEIF"));
        assert_eq!(native_label(b"hello world", None), None);
    }

    #[test]
    fn respects_svg_transparency_and_rejects_huge_canvas() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2">
          <rect width="1" height="2" fill="red" opacity="0.5"/>
        </svg>"#;
        let pixels = decode_svg(svg).unwrap();
        assert_eq!(pixels.dimensions(), (3, 2));
        assert_eq!(pixels.get_pixel(0, 0).0, [255, 0, 0, 128]);
        assert_eq!(pixels.get_pixel(2, 0).0, [0, 0, 0, 0]);
        assert!(
            decode_svg(br#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="9000"/>"#)
                .is_err()
        );
    }

    #[test]
    fn orients_jpeg_using_exif() {
        use image::{ExtendedColorType, ImageEncoder};
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(file.as_file());
        let exif = b"II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder
            .write_image(&[255, 0, 0, 0, 0, 255], 1, 2, ExtendedColorType::Rgb8)
            .unwrap();
        let decoded = decode(file.path()).unwrap();
        assert_eq!(decoded.pixels.dimensions(), (2, 1));
    }

    #[test]
    fn follows_content_over_an_incorrect_extension() {
        use image::{ExtendedColorType, ImageEncoder};
        let file = tempfile::Builder::new().suffix(".jpeg").tempfile().unwrap();
        image::codecs::png::PngEncoder::new(file.as_file())
            .write_image(&[8, 16, 32, 128], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        let decoded = decode(file.path()).unwrap();
        assert_eq!(decoded.format, "PNG");
        assert_eq!(decoded.pixels.as_raw(), &[8, 16, 32, 128]);
    }

    #[test]
    fn resolution_uses_original_size_even_for_vector_previews() {
        let file = tempfile::Builder::new().suffix(".svg").tempfile().unwrap();
        std::fs::write(file.path(),r#"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480"><rect width="640" height="480"/></svg>"#).unwrap();
        assert_eq!(display_dimensions(file.path()), Some([640, 480]));
    }

    #[test]
    fn thumbnails_fit_the_edge_and_do_not_upscale() {
        use image::{ExtendedColorType, ImageEncoder};
        let file = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
        image::codecs::png::PngEncoder::new(file.as_file())
            .write_image(&[240; 48 * 24 * 4], 48, 24, ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(thumbnail(file.path(), 16).unwrap().dimensions(), (16, 8));
        assert_eq!(thumbnail(file.path(), 200).unwrap().dimensions(), (48, 24));
    }
}

#[test]
fn linear_midtones_profiles_and_alpha_reach_display_space() {
    let image = DynamicImage::ImageRgba32F(image::ImageBuffer::from_pixel(
        1,
        1,
        image::Rgba([0.18, 0.5, 1.5, 0.5]),
    ));
    assert_eq!(display_pixels(image)[(0, 0)].0, [118, 188, 255, 128]);
    let mut px = RgbaImage::from_pixel(1, 1, image::Rgba([180, 100, 90, 83]));
    let p3 = moxcms::ColorProfile::new_display_p3().encode().unwrap();
    assert!(normalize_color(&mut px, &p3).unwrap());
    assert!(px[(0, 0)][0] > 180);
    assert_eq!(px[(0, 0)][3], 83);
}
#[test]
fn svg_accepts_standard_doctype_and_bounds_expansion() {
    assert!(decode_svg(br#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>"#).is_ok());
    assert!(decode_svg(br#"<!DOCTYPE svg [<!ENTITY a "b">]><svg/>"#).is_err());
    assert!(decode_svg(br##"<svg xmlns="http://www.w3.org/2000/svg"><g id="again"><use href="#again"/></g></svg>"##).is_err());
}
