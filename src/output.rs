//! Size-aware image transfer and atomic file output.
use crate::{canvas, metadata};
use image::{
    ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, RgbaImage,
    codecs::{
        jpeg::{JpegDecoder, JpegEncoder},
        png::{PngDecoder, PngEncoder},
        webp::{WebPDecoder, WebPEncoder},
    },
    imageops::{self, FilterType},
};
use std::{
    fs::{self, File, Metadata},
    io::{self, Cursor, Read, Write},
    path::Path,
};

pub(crate) const MAX_SIDE: u32 = 32_768;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Size {
    #[default]
    Original,
    Percent(u32),
    Fit {
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Jpeg,
    WebP,
}

impl Format {
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        match ImageFormat::from_extension(ext)? {
            ImageFormat::Png if ext.eq_ignore_ascii_case("png") => Some(Self::Png),
            ImageFormat::Jpeg => Some(Self::Jpeg),
            ImageFormat::WebP => Some(Self::WebP),
            _ => None,
        }
    }

    fn image_format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::WebP => ImageFormat::WebP,
        }
    }
}

pub(crate) fn preview_dimensions(
    source: &RgbaImage,
    angle: f32,
    size: Size,
) -> Result<(u32, u32), String> {
    let (width, height) = canvas::oriented_size(source.dimensions(), angle);
    let (w, h) = (u64::from(width), u64::from(height));
    if w * h > 100_000_000 {
        return Err("The rotated result is too large. Reset rotation and try again.".into());
    }
    let (w, h) = scaled_dimensions((width, height), size)?;
    if size != Size::Original
        && (w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS)
    {
        return Err("The output is too large. Choose a smaller size.".into());
    }
    Ok((w, h))
}

/// Also used to keep the linked dimension fields editable above the pixel budget.
pub(crate) fn scaled_dimensions(
    (width, height): (u32, u32),
    size: Size,
) -> Result<(u32, u32), String> {
    if width == 0 || height == 0 {
        return Err("Cannot output an empty image.".into());
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let dims = match size {
        Size::Original => return Ok((width, height)),
        Size::Percent(percent) if percent > 0 => {
            let factor = u64::from(percent);
            ((w * factor + 50) / 100, (h * factor + 50) / 100)
        }
        Size::Fit { width, height } if width > 0 && height > 0 => {
            let (max_w, max_h) = (u64::from(width), u64::from(height));
            if max_w * h <= max_h * w {
                (max_w, (h * max_w + w / 2) / w)
            } else {
                ((w * max_h + h / 2) / h, max_h)
            }
        }
        _ => return Err("Enter a size greater than zero.".into()),
    };
    let side = |value: u64| value.clamp(1, u64::from(u32::MAX)) as u32;
    Ok((side(dims.0), side(dims.1)))
}

/// Largest proportional slider position that respects both export limits,
/// including rounding the short side to a whole pixel.
pub(crate) fn max_long_edge(current: (u32, u32)) -> u32 {
    let (mut lo, mut hi) = (1_u32, MAX_SIDE);
    while lo < hi {
        let edge = (lo + hi).div_ceil(2);
        let size = Size::Fit {
            width: edge,
            height: edge,
        };
        if scaled_dimensions(current, size)
            .is_ok_and(|(w, h)| u64::from(w) * u64::from(h) <= MAX_PIXELS)
        {
            lo = edge;
        } else {
            hi = edge - 1;
        }
    }
    lo
}

pub(crate) fn render(source: &RgbaImage, angle: f32, size: Size) -> Result<RgbaImage, String> {
    let dimensions = preview_dimensions(source, angle, size)?;
    let mut image = oriented_source(source, angle)?;
    if image.dimensions() == dimensions {
        return Ok(image.into_owned());
    }

    prepare_resize(&mut image);
    Ok(resize_premultiplied(&image, dimensions))
}

// Borrow the original for the common, unrotated case. An opaque photo is
// already premultiplied, so even a sequence of file-size probes needs no copy.
fn oriented_source(
    source: &RgbaImage,
    angle: f32,
) -> Result<std::borrow::Cow<'_, RgbaImage>, String> {
    if angle == 0. {
        Ok(std::borrow::Cow::Borrowed(source))
    } else {
        canvas::oriented_pixels(source, angle).map(std::borrow::Cow::Owned)
    }
}

fn prepare_resize(image: &mut std::borrow::Cow<'_, RgbaImage>) {
    if image.pixels().any(|pixel| pixel[3] != 255) {
        premultiply(image.to_mut());
    }
}

// Filter premultiplied color so transparent borders cannot bleed into visible pixels.
fn premultiply(image: &mut RgbaImage) {
    for pixel in image.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

fn resize_premultiplied(image: &RgbaImage, dimensions: (u32, u32)) -> RgbaImage {
    let mut scaled = imageops::resize(image, dimensions.0, dimensions.1, FilterType::Lanczos3);
    for pixel in scaled.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            let unscaled = u16::from(*channel) * 255 + alpha / 2;
            *channel = unscaled.checked_div(alpha).unwrap_or(0).min(255) as u8;
        }
    }
    scaled
}

/// Find a proportional, undoable resize for a normal Save As in the indicated
/// format. Every candidate uses the same original pixels and codec as Apply.
/// Unlike a sharing export, this never changes JPEG quality or flattens PNGs.
pub(crate) fn fit_file_size(
    source: &RgbaImage,
    angle: f32,
    format: Format,
    limit: u64,
    cancelled: impl Fn() -> bool,
) -> Result<(Size, u64), String> {
    preview_dimensions(source, angle, Size::Original)?;
    let mut image = oriented_source(source, angle)?;
    let edge = image.width().max(image.height());
    let mut high = edge.min(MAX_SIDE);
    let mut low = 1;
    let mut next = high;
    let mut best = None;
    let mut prepared = false;
    // Size on disk is not linear in the number of pixels. Use the last
    // measurement to predict the next edge, then refine within known bounds.
    // Keep only verified fits, even for images with non-monotone compression.
    let mut refinements = 0;
    while low <= high {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let size = Sharing::preset(next, image.dimensions());
        let Ok(dims) = preview_dimensions(&image, 0., size) else {
            high = next - 1;
            next = low.midpoint(high);
            continue;
        };
        let bytes = if size == Size::Original {
            encoded_len(&image, format)?
        } else {
            if !prepared {
                prepare_resize(&mut image);
                prepared = true;
            }
            let scaled = resize_premultiplied(&image, dims);
            if cancelled() {
                return Err("Cancelled".into());
            }
            encoded_len(&scaled, format)?
        };
        if bytes <= limit {
            best = Some((size, bytes));
            low = next + 1;
            if bytes as f64 >= limit as f64 * 0.97 {
                break;
            }
        } else {
            high = next - 1;
        }
        if low > high {
            break;
        }
        let predicted = (next as f64 * (limit as f64 / bytes as f64).sqrt()) as u32;
        if best.is_some() {
            refinements += 1;
            if refinements > 2 {
                break;
            }
            next = if (low..=high).contains(&predicted) {
                predicted
            } else {
                low.midpoint(high)
            };
        } else {
            next = predicted.clamp(1, (next * 9 / 10).max(1));
        }
    }
    best.ok_or_else(|| "Increase the target size.".into())
}

/// Count the same encoded stream as Save As without retaining it or writing a file.
pub(crate) fn encoded_len(image: &RgbaImage, format: Format) -> Result<u64, String> {
    struct Counter(u64);
    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len() as u64;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    encode(format, image, Embedded::default(), &mut count)?;
    Ok(count.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Sharing {
    /// Decimal KB, applied to the complete JPEG including embedded metadata.
    pub target_kb: Option<u32>,
    pub keep_metadata: bool,
}
impl Sharing {
    pub(crate) fn preset(long_edge: u32, current: (u32, u32)) -> Size {
        if current.0.max(current.1) <= long_edge {
            Size::Original
        } else {
            Size::Fit {
                width: long_edge,
                height: long_edge,
            }
        }
    }

    pub(crate) fn export(
        self,
        target: &Path,
        source: &RgbaImage,
        angle: f32,
        size: Size,
        replace: bool,
        original: (&Path, &RgbaImage),
    ) -> Result<(), String> {
        if self == Self::default() {
            return save_as(target, source, angle, size, replace);
        }
        let format = output_format(target)?;
        let existing = target_metadata(target)?;
        if existing.is_some() && !replace {
            return Err("An image already exists there.".into());
        }
        let bytes = self.encoded(format, source, angle, size, original)?;
        write_file(target, existing, |out| {
            out.write_all(&bytes).map_err(file_error)
        })
    }

    // Same codec, colour handling, metadata and byte budget for proof and file.
    pub(crate) fn encoded(
        self,
        format: Format,
        source: &RgbaImage,
        angle: f32,
        size: Size,
        original: (&Path, &RgbaImage),
    ) -> Result<Vec<u8>, String> {
        if self.target_kb.is_some() && format != Format::Jpeg {
            return Err("Choose a .jpg filename for a target file size.".into());
        }
        let (embedded, packet) = if self.keep_metadata {
            let (path, pixels) = original;
            let source_format = output_format(path)?;
            let (mut data, packet) = if crate::archive::parent(path).is_some() {
                inspect_bytes(crate::archive::read(path)?, source_format, pixels)?
            } else {
                let stamp = fs::metadata(path).map_err(file_error)?;
                inspect_original(path, &stamp, source_format, pixels)?
            };
            // Exports are RGBA. Never force edits back to the original greyscale.
            data.grayscale = false;
            if data
                .icc
                .as_deref()
                .is_some_and(|p| p.get(16..20) != Some(b"RGB "))
            {
                data.icc = None;
            }
            (data, packet)
        } else {
            (Embedded::default(), None)
        };
        let image = render(source, angle, size)?;
        let mut encode_copy = |pixels: &RgbaImage, quality: u8| -> Result<Vec<u8>, String> {
            let mut encoded = Vec::new();
            encode(
                format,
                pixels,
                Embedded {
                    quality: Some(quality),
                    ..embedded.clone()
                },
                &mut encoded,
            )?;
            if let Some(xmp) = &packet {
                let mut out = Vec::new();
                metadata::write_reencoded_xmp(&encoded, xmp, &mut out)?;
                Ok(out)
            } else {
                Ok(encoded)
            }
        };
        let bytes = if let Some(kb) = self.target_kb {
            fit_jpeg(image, kb as usize * 1000, &mut encode_copy)?
        } else {
            encode_copy(&image, 92)?
        };
        Ok(bytes)
    }
}

/// At each resolution keep the highest tested quality under the exact byte
/// ceiling. Only reduce dimensions if the quality floor still misses it.
fn fit_jpeg(
    mut pixels: RgbaImage,
    limit: usize,
    encode: &mut impl FnMut(&RgbaImage, u8) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    loop {
        let mut best = None;
        let mut low = 45u8;
        let mut high = 94u8;
        let mut q = high;
        let mut last_len = 0;
        while low <= high {
            let bytes = encode(&pixels, q)?;
            last_len = bytes.len();
            if bytes.len() <= limit {
                best = Some(bytes);
                low = q + 1;
            } else {
                high = q - 1;
            }
            q = low + (high.saturating_sub(low)) / 2;
        }
        if let Some(bytes) = best {
            return Ok(bytes);
        }
        let edge = pixels.width().max(pixels.height());
        if edge <= 32 {
            return Err("The target is too small. Increase it or remove metadata.".into());
        }
        let ratio = ((limit as f64 / last_len as f64).sqrt() * 0.93).clamp(0.25, 0.85);
        let side = ((edge as f64 * ratio) as u32).max(32);
        pixels = render(
            &pixels,
            0.,
            Size::Fit {
                width: side,
                height: side,
            },
        )?;
    }
}

pub(crate) fn save_as(
    target: &Path,
    source: &RgbaImage,
    angle: f32,
    size: Size,
    replace: bool,
) -> Result<(), String> {
    let format = output_format(target)?;
    let original = target_metadata(target)?;
    if original.is_some() && !replace {
        return Err(
            "An image already exists there. Choose a new name or confirm replacement.".into(),
        );
    }
    let image = render(source, angle, size)?;
    write_file(target, original, |out| {
        encode(format, &image, Embedded::default(), out)
    })
}

pub(crate) fn save_original(
    target: &Path,
    source: &RgbaImage,
    edited: &RgbaImage,
    angle: f32,
) -> Result<(), String> {
    let format = output_format(target)?;
    let original = target_metadata(target)?.ok_or("The source image was removed.")?;
    let (embedded, packet) = inspect_original(target, &original, format, source)?;
    let image = render(edited, angle, Size::Original)?;
    write_file(target, Some(original), |out| match packet {
        Some(packet) => {
            let mut encoded = Vec::new();
            encode(format, &image, embedded, &mut encoded)?;
            metadata::write_reencoded_xmp(&encoded, &packet, out)
        }
        None => encode(format, &image, embedded, out),
    })
}

fn output_format(path: &Path) -> Result<Format, String> {
    Format::from_path(path).ok_or_else(|| "Choose a PNG, JPEG, or WebP filename in Save As.".into())
}

pub(crate) fn target_metadata(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            Err("Choose a regular image file. Linked files cannot be replaced.".into())
        }
        Ok(metadata) if metadata.permissions().readonly() => Err("This image is read-only.".into()),
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_error(error)),
    }
}

pub(crate) fn write_file(
    target: &Path,
    original: Option<Metadata>,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    #[cfg(mac_app_store)]
    let (_staging, mut tmp) = crate::mac_store::staging_file(target, parent).map_err(file_error)?;
    #[cfg(not(mac_app_store))]
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(file_error)?;
    write(tmp.as_file_mut())?;
    tmp.as_file_mut().flush().map_err(file_error)?;
    if let Some(original) = &original {
        tmp.as_file()
            .set_permissions(original.permissions())
            .map_err(file_error)?;
    }
    tmp.as_file().sync_all().map_err(file_error)?;
    if let Some(original) = original {
        let current = target_metadata(target)?.ok_or("The image was removed before saving.")?;
        if metadata::Revision::from(&current) != metadata::Revision::from(&original) {
            return Err("The image changed on disk. Open it again before saving.".into());
        }
        tmp.persist(target)
            .map_err(|error| file_error(error.error))?;
    } else {
        tmp.persist_noclobber(target)
            .map_err(|error| file_error(error.error))?;
    }
    Ok(())
}

#[derive(Default, Clone)]
struct Embedded {
    quality: Option<u8>,
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
    grayscale: bool,
}

fn inspect_original(
    target: &Path,
    original: &Metadata,
    format: Format,
    source: &RgbaImage,
) -> Result<(Embedded, Option<Vec<u8>>), String> {
    const MAX_IMAGE_BYTES: u64 = 256 * 1024 * 1024;
    let file = File::open(target).map_err(file_error)?;
    if metadata::Revision::from(&file.metadata().map_err(file_error)?)
        != metadata::Revision::from(original)
    {
        return Err("The image changed on disk. Open it again before saving.".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(file_error)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("This source is too large to replace. Use Save As.".into());
    }
    inspect_bytes(bytes, format, source)
}

fn inspect_bytes(
    bytes: Vec<u8>,
    format: Format,
    source: &RgbaImage,
) -> Result<(Embedded, Option<Vec<u8>>), String> {
    if image::guess_format(&bytes).ok() != Some(format.image_format()) {
        return Err("The source format and extension do not match. Use Save As.".into());
    }
    let packet = metadata::xmp_for_reencoding(&bytes)?;
    let input = Cursor::new(bytes.as_slice());
    let animated = "This source has multiple frames. Use Save As to export the displayed frame.";
    let mut decoder: Box<dyn ImageDecoder> = match format {
        Format::Png => {
            let decoder = PngDecoder::new(input).map_err(encode_error)?;
            if decoder.is_apng().map_err(encode_error)? {
                return Err(animated.into());
            }
            Box::new(decoder)
        }
        Format::Jpeg => Box::new(JpegDecoder::new(input).map_err(encode_error)?),
        Format::WebP => {
            let decoder = WebPDecoder::new(input).map_err(encode_error)?;
            if decoder.has_animation() {
                return Err(animated.into());
            }
            Box::new(decoder)
        }
    };
    if !matches!(
        decoder.color_type(),
        ColorType::Rgb8 | ColorType::Rgba8 | ColorType::L8 | ColorType::La8
    ) {
        return Err("This source uses a higher bit depth. Use Save As to export a copy.".into());
    }
    let grayscale = matches!(decoder.color_type(), ColorType::L8 | ColorType::La8);
    let (width, height) = decoder.dimensions();
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("The source changed dimensions. Open it again before saving.".into());
    }
    let icc = decoder.icc_profile().map_err(encode_error)?;
    let expected_color = if grayscale { b"GRAY" } else { b"RGB " };
    if icc
        .as_ref()
        .is_some_and(|icc| icc.get(16..20) != Some(expected_color))
    {
        return Err(
            "This source uses a different color space. Use Save As to export a copy.".into(),
        );
    }
    let mut exif = decoder.exif_metadata().map_err(encode_error)?;
    let orientation = decoder.orientation().map_err(encode_error)?;
    if let Some(exif) = exif.as_mut() {
        let _ = image::metadata::Orientation::remove_from_exif_chunk(exif);
    }
    let mut current = DynamicImage::from_decoder(decoder).map_err(encode_error)?;
    current.apply_orientation(orientation);
    if &current.into_rgba8() != source {
        return Err("The image changed on disk. Open it again before saving.".into());
    }
    Ok((
        Embedded {
            quality: None,
            icc,
            exif,
            grayscale,
        },
        packet,
    ))
}

fn encode(
    format: Format,
    image: &RgbaImage,
    embedded: Embedded,
    output: impl Write,
) -> Result<(), String> {
    let (width, height) = image.dimensions();
    match format {
        Format::Png if embedded.grayscale => {
            let gray: Vec<u8> = image.pixels().flat_map(|p| [p[0], p[3]]).collect();
            write_pixels(
                PngEncoder::new(output),
                &gray,
                (width, height),
                ColorType::La8,
                embedded,
            )
        }
        Format::Png => write_pixels(
            PngEncoder::new(output),
            image.as_raw(),
            (width, height),
            ColorType::Rgba8,
            embedded,
        ),
        Format::WebP => write_pixels(
            WebPEncoder::new_lossless(output),
            image.as_raw(),
            (width, height),
            ColorType::Rgba8,
            embedded,
        ),
        Format::Jpeg => {
            let white_background = |color: u8, alpha: u8| {
                let alpha = u16::from(alpha);
                ((u16::from(color) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            };
            let (bytes, color_type) = if embedded.grayscale {
                (
                    image
                        .pixels()
                        .map(|p| white_background(p[0], p[3]))
                        .collect::<Vec<_>>(),
                    ColorType::L8,
                )
            } else {
                (
                    image
                        .pixels()
                        .flat_map(|p| {
                            [p[0], p[1], p[2]].map(|channel| white_background(channel, p[3]))
                        })
                        .collect(),
                    ColorType::Rgb8,
                )
            };
            write_pixels(
                JpegEncoder::new_with_quality(output, embedded.quality.unwrap_or(92)),
                &bytes,
                (width, height),
                color_type,
                embedded,
            )
        }
    }
}

fn write_pixels(
    mut encoder: impl ImageEncoder,
    bytes: &[u8],
    (width, height): (u32, u32),
    color_type: ColorType,
    embedded: Embedded,
) -> Result<(), String> {
    if let Some(icc) = embedded.icc {
        encoder.set_icc_profile(icc).map_err(encode_error)?;
    }
    if let Some(exif) = embedded.exif {
        encoder.set_exif_metadata(exif).map_err(encode_error)?;
    }
    encoder
        .write_image(bytes, width, height, color_type.into())
        .map_err(encode_error)
}

fn file_error(error: io::Error) -> String {
    format!("Could not save the image. {error}")
}

fn encode_error(error: impl std::fmt::Display) -> String {
    format!("Could not process the image. {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_resize_reuses_source_while_alpha_preparation_owns_a_copy() {
        let mut photo = image::RgbaImage::from_pixel(7, 8, image::Rgba([30, 40, 50, 255]));
        let mut source = oriented_source(&photo, 0.).unwrap();
        prepare_resize(&mut source);
        assert!(matches!(source, std::borrow::Cow::Borrowed(_)));
        photo[(2, 4)].0[3] = 0;
        let mut source = oriented_source(&photo, 0.).unwrap();
        prepare_resize(&mut source);
        assert!(matches!(source, std::borrow::Cow::Owned(_)));
        assert_eq!(photo[(2, 4)].0, [30, 40, 50, 0]);
    }

    #[test]
    fn resize_byte_limit_matches_real_exports_in_each_format() {
        let temp = tempfile::tempdir().unwrap();
        let mut rng = fastrand::Rng::with_seed(1234);
        let source = RgbaImage::from_fn(160, 108, |_, _| {
            image::Rgba([rng.u8(..), rng.u8(..), rng.u8(..), rng.u8(..)])
        });
        for (ext, format, angle) in [
            ("png", Format::Png, 90.),
            ("jpg", Format::Jpeg, 0.),
            ("webp", Format::WebP, 17.),
        ] {
            let oriented = canvas::oriented_size(source.dimensions(), angle);
            let full = render(&source, angle, Size::Original).unwrap();
            let full_len = encoded_len(&full, format).unwrap();
            assert_eq!(
                fit_file_size(&source, angle, format, full_len, || false).unwrap(),
                (Size::Original, full_len),
            );
            let limit = 6_000;
            let (size, bytes) = fit_file_size(&source, angle, format, limit, || false).unwrap();
            let resized = render(&source, angle, size).unwrap();
            assert!(bytes <= limit && bytes > limit / 2, "{ext}: {bytes}");
            assert!(resized.width() < oriented.0 && resized.height() < oriented.1);
            let ratio = oriented.0 as f32 / oriented.1 as f32;
            assert!((resized.width() as f32 - resized.height() as f32 * ratio).abs() <= 1.);
            let copy = temp.path().join(format!("copy.{ext}"));
            save_as(&copy, &resized, 0., Size::Original, false).unwrap();
            assert_eq!(copy.metadata().unwrap().len(), bytes);
            if format != Format::Jpeg {
                assert!(
                    image::open(copy)
                        .unwrap()
                        .to_rgba8()
                        .pixels()
                        .any(|px| px[3] < 255)
                );
            }
        }
        assert!(fit_file_size(&source, 0., Format::Png, 1, || false).is_err());
        assert!(fit_file_size(&source, 0., Format::Png, 1000, || true).is_err());
    }

    #[test]
    fn resize_uses_rotated_dimensions_and_does_not_bleed_transparent_rgb() {
        let image = RgbaImage::from_fn(6, 4, |x, _| {
            image::Rgba(if x < 3 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 0]
            })
        });
        assert_eq!(
            preview_dimensions(
                &image,
                90.,
                Size::Fit {
                    width: 2,
                    height: 9
                }
            )
            .unwrap(),
            (2, 3)
        );
        let result = render(&image, 90., Size::Percent(50)).unwrap();
        assert_eq!(result.dimensions(), (2, 3));
        assert!(result.pixels().all(|p| p[2] == 0));
        assert_eq!(image.dimensions(), (6, 4));
    }

    #[test]
    fn saving_checks_replacement_and_preserves_source_xmp() {
        let folder = tempfile::tempdir().unwrap();
        let dst = folder.path().join("original.png");
        let image = RgbaImage::from_pixel(8, 4, image::Rgba([7, 16, 99, 255]));
        save_as(&dst, &image, 0., Size::Original, false).unwrap();
        assert!(save_as(&dst, &image, 90., Size::Original, false).is_err());
        let edited = imageops::crop_imm(&image, 1, 1, 5, 2).to_image();
        assert!(save_original(&dst, &RgbaImage::new(8, 4), &edited, 90.).is_err());
        let packet = b"<xmp>keep this data</xmp>";
        let original = fs::read(&dst).unwrap();
        metadata::write_reencoded_xmp(&original, packet, &mut File::create(&dst).unwrap()).unwrap();
        for keep_metadata in [false, true] {
            let copy = folder.path().join(format!("{keep_metadata}.jpg"));
            Sharing {
                target_kb: Some(10),
                keep_metadata,
            }
            .export(&copy, &image, 90., Size::Original, false, (&dst, &image))
            .unwrap();
            let bytes = fs::read(&copy).unwrap();
            assert!(bytes.len() <= 10000);
            assert_eq!(
                metadata::xmp_for_reencoding(&bytes).unwrap().as_deref(),
                keep_metadata.then_some(packet.as_slice())
            );
        }
        save_original(&dst, &image, &edited, 90.).unwrap();
        assert_eq!(
            image::open(&dst).unwrap().into_rgba8(),
            imageops::rotate90(&edited)
        );
        assert_eq!(
            metadata::xmp_for_reencoding(&fs::read(&dst).unwrap())
                .unwrap()
                .as_deref(),
            Some(packet.as_slice())
        );
    }

    #[test]
    fn save_as_writes_jpeg_on_white_and_lossless_webp_with_alpha() {
        let folder = tempfile::tempdir().unwrap();
        let image = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 0]));
        let jpeg = folder.path().join("photo.jpg");
        let webp = folder.path().join("image.webp");
        save_as(&jpeg, &image, 0., Size::Original, false).unwrap();
        save_as(&webp, &image, 0., Size::Original, false).unwrap();
        assert_eq!(
            image::open(jpeg).unwrap().into_rgb8().get_pixel(0, 0).0,
            [255, 255, 255]
        );
        assert_eq!(
            image::open(webp).unwrap().into_rgba8().get_pixel(0, 0)[3],
            0
        );
    }
}
