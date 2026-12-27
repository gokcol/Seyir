//! Keep the print size read by format-specific viewers in sync with EXIF/XMP.
//! Neither the raster nor an embedded JFIF thumbnail is resampled.
use super::{Change, UNSAFE};
use crate::metadata::fields::{INVALID, Key};

const INCH_METRES: f64 = 0.0254;

pub(super) fn requested(change: &Change) -> Option<&str> {
    match change {
        Change::Sync(edits) => edits.get(&Key::Resolution).map(String::as_str),
        _ => None,
    }
}

fn ratio(mut x: u32, mut y: u32) -> (u32, u32) {
    if x == 0 || y == 0 {
        return (1, 1);
    }
    let (w, h) = (x, y);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    (w / x, h / x)
}

fn jfif(data: &[u8]) -> Option<(u8, u16, u16)> {
    if !data.starts_with(b"JFIF\0") || data.len() < 14 || data[7] > 2 {
        return None;
    }
    let x = u16::from_be_bytes([data[8], data[9]]);
    let y = u16::from_be_bytes([data[10], data[11]]);
    Some((data[7], x, y))
}

pub(in crate::metadata) fn read_jfif(data: &[u8]) -> Option<String> {
    let (unit, x, y) = jfif(data)?;
    if unit == 0 || x == 0 || x != y {
        return None;
    }
    let ppi = if unit == 1 {
        f64::from(x)
    } else {
        f64::from(x) * 2.54
    };
    Some(
        format!("{ppi:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned(),
    )
}

// Only patch an existing JFIF segment. Adding one to a non-JFIF stream can
// change how a decoder interprets its colour components.
pub(super) fn edit_jfif(data: &[u8], value: &str) -> Result<Vec<u8>, String> {
    let (unit, x, y) = jfif(data).ok_or(UNSAFE)?;
    let mut out = data.to_vec();
    let (unit, x, y) = if value.is_empty() {
        if unit == 0 {
            return Ok(out);
        }
        let (x, y) = ratio(x.into(), y.into());
        (0, x as u16, y as u16)
    } else {
        let ppi = value.parse::<f64>().map_err(|_| INVALID)?;
        // Both JFIF axes are unsigned 16-bit integers. Use pixels per
        // centimetre when the nearest ppi would overflow the field.
        let (unit, n) = if ppi.round() > f64::from(u16::MAX) {
            (2, (ppi / 2.54).round())
        } else {
            (1, ppi.round())
        };
        if !(1.0..=f64::from(u16::MAX)).contains(&n) {
            return Err(INVALID.into());
        }
        (unit, n as u16, n as u16)
    };
    out[7] = unit;
    out[8..10].copy_from_slice(&x.to_be_bytes());
    out[10..12].copy_from_slice(&y.to_be_bytes());
    Ok(out)
}

fn phys(data: &[u8]) -> Option<(u8, u32, u32)> {
    if data.len() != 9 || data[8] > 1 {
        return None;
    }
    let x = u32::from_be_bytes(data[..4].try_into().ok()?);
    let y = u32::from_be_bytes(data[4..8].try_into().ok()?);
    Some((data[8], x, y))
}

pub(in crate::metadata) fn read_phys(data: &[u8]) -> Option<String> {
    let (unit, x, y) = phys(data)?;
    if unit == 0 || x == 0 || x != y {
        return None;
    }
    // Prefer the shortest ppi value that converts back to this exact
    // pixels-per-metre count. For example, 11811 ppm represents 300 ppi.
    let ppi = f64::from(x) * INCH_METRES;
    for factor in [1., 10., 100.] {
        let simple = (ppi * factor).round() / factor;
        if (simple / INCH_METRES).round() == f64::from(x) {
            return Some(simple.to_string());
        }
    }
    None
}

pub(super) fn edit_phys(previous: Option<&[u8]>, value: &str) -> Result<Option<[u8; 9]>, String> {
    let old = previous.map(|data| phys(data).ok_or(UNSAFE)).transpose()?;
    let (unit, x, y) = if value.is_empty() {
        match old {
            None => return Ok(None),
            Some((0, x, y)) => (0, x, y),
            Some((_, x, y)) if x == y => return Ok(None),
            Some((_, x, y)) => {
                let (x, y) = ratio(x, y);
                (0, x, y)
            }
        }
    } else {
        let ppm = (value.parse::<f64>().map_err(|_| INVALID)? / INCH_METRES).round();
        if !(1.0..=f64::from(u32::MAX)).contains(&ppm) {
            return Err(INVALID.into());
        }
        (1, ppm as u32, ppm as u32)
    };
    let mut data = [0; 9];
    data[..4].copy_from_slice(&x.to_be_bytes());
    data[4..8].copy_from_slice(&y.to_be_bytes());
    data[8] = unit;
    Ok(Some(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{fields::Values, privacy::transform};
    use image::{ImageFormat, RgbImage};
    use std::io::Cursor;

    fn photo(format: ImageFormat) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        RgbImage::from_fn(27, 19, |x, y| image::Rgb([x as u8, y as u8, 147]))
            .write_to(&mut file, format)
            .unwrap();
        file.into_inner()
    }

    fn patch(bytes: &[u8], key: Key, value: &str) -> Vec<u8> {
        let change = Change::Sync(Values::from([(key, value.to_owned())]));
        transform(bytes, &change).unwrap().0
    }

    fn native(bytes: &[u8], format: ImageFormat) -> Option<&[u8]> {
        match format {
            ImageFormat::Jpeg => {
                let index = bytes.windows(5).position(|v| v == b"JFIF\0")?;
                Some(&bytes[index..index + 14])
            }
            ImageFormat::Png => {
                let index = bytes.windows(4).position(|v| v == b"pHYs")?;
                let first_idat = bytes.windows(4).position(|v| v == b"IDAT").unwrap();
                assert!(index < first_idat);
                let chunk = &bytes[index..index + 13];
                assert_eq!(
                    crc32fast::hash(chunk).to_be_bytes(),
                    bytes[index + 13..index + 17]
                );
                Some(&chunk[4..])
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn print_edits_update_and_clear_native_density_without_resizing_or_recompressing() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            let original = photo(format);
            let edited = patch(&original, Key::Resolution, "300");
            let sources = crate::metadata::headers::sources(&edited).unwrap();
            assert_eq!(sources.exif[&Key::Resolution], "300");
            assert_eq!(sources.xmp[&Key::Resolution], "300");
            assert_eq!(sources.density.unwrap().1, "300");
            let data = native(&edited, format).unwrap();
            if format == ImageFormat::Jpeg {
                assert_eq!(jfif(data), Some((1, 300, 300)));
                assert_eq!(read_jfif(data).as_deref(), Some("300"));
            } else {
                assert_eq!(phys(data), Some((1, 11811, 11811)));
                assert_eq!(read_phys(data).as_deref(), Some("300"));
            }
            let unrelated = patch(&edited, Key::City, "Paris");
            assert_eq!(native(&unrelated, format), Some(data));
            let updated = patch(&unrelated, Key::Resolution, "96");
            let reset = patch(&updated, Key::Resolution, "");
            assert!(
                crate::metadata::headers::sources(&reset)
                    .unwrap()
                    .preferred(Key::Resolution)
                    .is_none()
            );
            if format == ImageFormat::Jpeg {
                assert_eq!(jfif(native(&updated, format).unwrap()), Some((1, 96, 96)));
                assert_eq!(jfif(native(&reset, format).unwrap()), Some((0, 1, 1)));
            } else {
                assert_eq!(
                    phys(native(&updated, format).unwrap()),
                    Some((1, 3780, 3780))
                );
                assert_eq!(native(&reset, format), None);
            }
            // PNG can legitimately store XMP after the last IDAT.
            let stream = |v: &[u8]| {
                if format == ImageFormat::Jpeg {
                    let start = v.windows(2).position(|w| w == [0xff, 0xda]).unwrap();
                    return start..v.len();
                }
                let start = v.windows(4).position(|w| w == b"IDAT").unwrap() - 4;
                let mut end = start;
                while &v[end + 4..end + 8] == b"IDAT" {
                    end += 12 + u32::from_be_bytes(v[end..end + 4].try_into().unwrap()) as usize;
                }
                start..end
            };
            let original_pixels = image::load_from_memory(&original).unwrap().to_rgb8();
            for result in [&edited, &unrelated, &updated, &reset] {
                assert_eq!(result[stream(result)], original[stream(&original)]);
                assert_eq!(
                    image::load_from_memory(result).unwrap().to_rgb8(),
                    original_pixels
                );
            }
        }
    }

    #[test]
    fn header_units_ratios_and_thumbnails_are_preserved_when_applicable() {
        let thumb = b"JFIF\0\x01\x02\x02\0d\0d\x01\x01RGB";
        assert_eq!(read_jfif(thumb).as_deref(), Some("254"));
        let patched = edit_jfif(thumb, "600").unwrap();
        assert_eq!(&patched[12..], &thumb[12..]);
        assert_eq!(jfif(&patched), Some((1, 600, 600)));
        let unequal = b"JFIF\0\x01\x02\x02\0d\x00\x32\0\0";
        assert_eq!(jfif(&edit_jfif(unequal, "").unwrap()), Some((0, 2, 1)));
        let old = [0, 0, 1, 0, 0, 0, 0, 128, 1];
        assert_eq!(
            edit_phys(Some(&old), "").unwrap(),
            Some([0, 0, 0, 2, 0, 0, 0, 1, 0])
        );
        for value in ["72", "96", "150", "300.5", "600", "1200"] {
            let embedded = edit_phys(None, value).unwrap().unwrap();
            assert_eq!(read_phys(&embedded).as_deref(), Some(value));
        }
        assert!(edit_phys(Some(&old[..7]), "100").is_err());
        assert!(edit_jfif(b"JFIF\0", "96").is_err());
    }
}
