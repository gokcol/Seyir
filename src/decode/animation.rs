//! Decode composited frames off the UI thread with bounded look-ahead.
use super::{MAX_FILE_BYTES, decoder_limits, read_bounded, validate_animation, validate_file};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, RgbaImage,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    metadata::{LoopCount, Orientation},
};
use std::{
    fs::File,
    io::{Cursor, Read, Seek},
    path::Path,
    time::Duration,
};

#[cfg(test)]
fn stream(
    path: &Path,
    format: &str,
    mut emit: impl FnMut(RgbaImage, Duration) -> bool,
) -> Result<(), String> {
    play(path, format, false, |_, _, image, delay| {
        delay.is_zero() || emit(image, delay)
    })
}

// Count compressed frame records without decompressing their pixels or
// interpreting data inside a compressed block as another frame.
fn count_frames(bytes: &[u8], format: &str) -> Option<usize> {
    let mut count = 0;
    if format == "GIF" {
        let table = |flags: u8| {
            if flags & 128 != 0 {
                6usize << (flags & 7)
            } else {
                0
            }
        };
        let mut i = 13 + table(*bytes.get(10)?);
        loop {
            match *bytes.get(i)? {
                0x3b => return Some(count),
                0x21 => i += 2,
                0x2c => {
                    count += 1;
                    i += 11 + table(*bytes.get(i + 9)?);
                }
                _ => return None,
            }
            loop {
                let n = *bytes.get(i)? as usize;
                i += n + 1;
                if n == 0 {
                    break;
                }
            }
        }
    }
    let png = format == "APNG";
    let mut i = if png { 8 } else { 12 };
    while i < bytes.len() {
        let chunk = bytes.get(i..i + 8)?;
        let size = if png {
            if &chunk[4..] == b"fcTL" {
                count += 1;
            }
            u32::from_be_bytes(chunk[..4].try_into().ok()?) as usize + 12
        } else {
            if &chunk[..4] == b"ANMF" {
                count += 1;
            }
            let n = u32::from_le_bytes(chunk[4..].try_into().ok()?) as usize;
            n + (n & 1) + 8
        };
        i = i.checked_add(size)?;
    }
    Some(count)
}

pub(crate) fn play(
    path: &Path,
    format: &str,
    once: bool,
    mut emit: impl FnMut(usize, usize, RgbaImage, Duration) -> bool,
) -> Result<(), String> {
    let bytes = if crate::archive::parent(path).is_some() {
        crate::archive::read(path)?
    } else {
        let mut file = File::open(path).map_err(super::read_error)?;
        validate_file(file.metadata().map_err(super::read_error)?)?;
        if format == "WebP" {
            // Avoid buffering ordinary WebP photos a second time. Only extended
            // WebP files with the VP8X animation flag can contain ANMF frames.
            let mut header = [0; 21];
            file.read_exact(&mut header).map_err(super::read_error)?;
            if &header[12..16] != b"VP8X" || header[20] & 2 == 0 {
                return Ok(());
            }
            file.rewind().map_err(super::read_error)?;
        }
        read_bounded(file, MAX_FILE_BYTES)?
    };
    let total = count_frames(&bytes, format).unwrap_or(0);
    let mut pass = 0;
    let mut delay = Duration::ZERO;
    // Recreate the decoder for each pass instead of retaining all decoded frames.
    loop {
        let input = Cursor::new(bytes.as_slice());
        let (mut frames, loops, orientation) = if format == "GIF" {
            let mut decoder = GifDecoder::new(input).map_err(|e| e.to_string())?;
            check(&mut decoder)?;
            let loops = decoder.loop_count();
            (decoder.into_frames(), loops, Orientation::NoTransforms)
        } else if format == "APNG" {
            let mut decoder = image::codecs::png::PngDecoder::with_limits(input, decoder_limits())
                .map_err(|e| e.to_string())?;
            let (w, h) = decoder.dimensions();
            super::validate_animation(w, h)?;
            let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
            let decoder = decoder.apng().map_err(|e| e.to_string())?;
            let loops = decoder.loop_count();
            (decoder.into_frames(), loops, orientation)
        } else {
            let mut decoder = WebPDecoder::new(input).map_err(|e| e.to_string())?;
            if !decoder.has_animation() {
                return Ok(());
            }
            check(&mut decoder)?;
            let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
            let loops = decoder.loop_count();
            (decoder.into_frames(), loops, orientation)
        };
        let mut count = 0;
        for frame in &mut frames {
            let frame = frame.map_err(|e| e.to_string())?;
            let next = Duration::from(frame.delay()).max(Duration::from_millis(10));
            {
                let mut image = DynamicImage::ImageRgba8(frame.into_buffer());
                image.apply_orientation(orientation);
                if !emit(count + 1, total, image.into_rgba8(), delay) {
                    return Ok(());
                }
            }
            count += 1;
            delay = next;
        }
        pass += 1;
        if once || count < 2 || matches!(loops, LoopCount::Finite(limit) if pass >= limit.get()) {
            return Ok(());
        }
    }
}

fn check(decoder: &mut impl ImageDecoder) -> Result<(), String> {
    let (w, h) = decoder.dimensions();
    validate_animation(w, h)?;
    decoder
        .set_limits(decoder_limits())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        Delay, Frame, ImageEncoder, Rgba,
        codecs::{
            gif::{GifEncoder, Repeat},
            webp::WebPEncoder,
        },
    };

    #[test]
    fn apng_plays_composited_frames_and_static_png_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("animated.png");
        {
            let mut encoder = png::Encoder::new(File::create(&file).unwrap(), 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(2, 1).unwrap();
            encoder.set_frame_delay(1, 10).unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[1, 2, 3, 255, 1, 2, 3, 255])
                .unwrap();
            writer
                .write_image_data(&[4, 5, 6, 255, 4, 5, 6, 255])
                .unwrap();
            writer.finish().unwrap();
        }
        let first = crate::decode::decode(&file).unwrap();
        assert_eq!(first.format, "APNG");
        assert_eq!(first.pixels.get_pixel(0, 0)[0], 1);
        let mut shown = Vec::new();
        stream(&file, "APNG", |image, delay| {
            shown.push((image.get_pixel(0, 0)[0], delay));
            true
        })
        .unwrap();
        assert_eq!(shown, [(4, Duration::from_millis(100))]);
        first.pixels.save(&file).unwrap();
        assert_eq!(crate::decode::decode(&file).unwrap().format, "PNG");
    }

    #[test]
    fn gif_plays_frame_delays_and_stops_when_the_viewer_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.gif");
        {
            let mut encoder = GifEncoder::new(File::create(&path).unwrap());
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for v in [40, 90] {
                encoder
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(2, 2, Rgba([v, 0, 0, 255])),
                        0,
                        0,
                        Delay::from_numer_denom_ms(v.into(), 1),
                    ))
                    .unwrap();
            }
        }
        assert_eq!(crate::decode::decode(&path).unwrap().pixels[(0, 0)][0], 40);
        let mut frames = Vec::new();
        stream(&path, "GIF", |img, delay| {
            frames.push((img[(0, 0)][0], delay.as_millis()));
            frames.len() < 3
        })
        .unwrap();
        assert_eq!(frames, [(90, 40), (40, 90), (90, 40)]);
    }

    #[test]
    fn webp_plays_exactly_two_passes_and_static_files_do_not_play() {
        fn chunk(dst: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
            dst.extend_from_slice(name);
            dst.extend_from_slice(&(data.len() as u32).to_le_bytes());
            dst.extend_from_slice(data);
            if !data.len().is_multiple_of(2) {
                dst.push(0);
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.webp");
        let mut riff = b"WEBP".to_vec();
        chunk(&mut riff, b"VP8X", &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        chunk(&mut riff, b"ANIM", &[0, 0, 0, 0, 2, 0]);
        for v in [30, 80] {
            let mut encoded = Vec::new();
            WebPEncoder::new_lossless(&mut encoded)
                .write_image(&[v, 0, 0], 1, 1, image::ExtendedColorType::Rgb8)
                .unwrap();
            std::fs::write(&path, &encoded).unwrap();
            stream(&path, "WebP", |_, _| panic!("unexpected animation")).unwrap();
            let mut frame = vec![0; 16];
            frame[12] = v;
            frame[15] = 2; // Replace the canvas without alpha blending.
            frame.extend_from_slice(&encoded[12..]);
            chunk(&mut riff, b"ANMF", &frame);
        }
        let mut bytes = Vec::new();
        chunk(&mut bytes, b"RIFF", &riff);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(crate::decode::decode(&path).unwrap().pixels[(0, 0)][0], 30);
        let mut frames = Vec::new();
        stream(&path, "WebP", |img, delay| {
            frames.push((img[(0, 0)][0], delay.as_millis()));
            frames.len() < 5
        })
        .unwrap();
        assert_eq!(frames, [(80, 30), (30, 80), (80, 30)]);
    }
}
