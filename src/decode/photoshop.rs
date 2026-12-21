//! Read the merged image saved at the end of a PSD/PSB. Never interpret layer
//! records, embedded objects or scripts. See Adobe's Photoshop File Formats
//! Specification, "Image Data Section".
use super::validate_dimensions;
use image::RgbaImage;
use std::io::Read;

const INVALID: &str = "Incomplete or invalid Photoshop composite.";
const UNSUPPORTED: &str = "This Photoshop file needs a compatible merged RGB or grayscale preview.";

fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
    bytes.split_off(..n).ok_or(INVALID)
}

fn word(bytes: &mut &[u8]) -> Result<u16, &'static str> {
    Ok(u16::from_be_bytes(take(bytes, 2)?.try_into().unwrap()))
}

fn size(bytes: &mut &[u8], large: bool) -> Result<usize, &'static str> {
    if large {
        usize::try_from(u64::from_be_bytes(take(bytes, 8)?.try_into().unwrap()))
            .map_err(|_| INVALID)
    } else {
        Ok(u32::from_be_bytes(take(bytes, 4)?.try_into().unwrap()) as usize)
    }
}

fn unpack(mut data: &[u8], mut row: &mut [u8]) -> Result<(), &'static str> {
    while !data.is_empty() {
        let code = take(&mut data, 1)?[0];
        if code == 128 {
            continue;
        }
        let count = if code < 128 {
            code as usize + 1
        } else {
            257 - code as usize
        };
        let pixels = row.split_off_mut(..count).ok_or(INVALID)?;
        if code < 128 {
            pixels.copy_from_slice(take(&mut data, count)?);
        } else {
            pixels.fill(take(&mut data, 1)?[0]);
        }
    }
    if row.is_empty() { Ok(()) } else { Err(INVALID) }
}

pub(super) fn composite(mut data: &[u8]) -> Result<RgbaImage, String> {
    if take(&mut data, 4)? != b"8BPS" {
        return Err(INVALID.into());
    }
    let large = match word(&mut data)? {
        1 => false,
        2 => true,
        _ => return Err(UNSUPPORTED.into()),
    };
    take(&mut data, 6)?;
    let channels = word(&mut data)? as usize;
    let height = size(&mut data, false)? as u32;
    let width = size(&mut data, false)? as u32;
    validate_dimensions(width, height)?;
    let bytes = match word(&mut data)? {
        8 => 1,
        16 => 2,
        _ => return Err(UNSUPPORTED.into()),
    };
    let colors = match word(&mut data)? {
        1 => 1,
        3 => 3,
        _ => return Err(UNSUPPORTED.into()),
    };
    if !(colors..=56).contains(&channels) {
        return Err(INVALID.into());
    }
    for _ in 0..2 {
        let len = size(&mut data, false)?;
        take(&mut data, len)?;
    }
    let len = size(&mut data, large)?;
    let mut layers = take(&mut data, len)?;
    // A negative layer count identifies merged transparency. Extra spot and
    // selection channels must not make otherwise opaque photos transparent.
    let alpha = channels > colors
        && !layers.is_empty()
        && size(&mut layers, large)? >= 2
        && (word(&mut layers)? as i16) < 0;
    let planes = colors + usize::from(alpha);
    let compression = word(&mut data)?;
    let stride = width as usize * bytes;
    let rows = height as usize * planes;
    let mut lengths = if compression == 1 {
        take(
            &mut data,
            height as usize * channels * if large { 4 } else { 2 },
        )?
    } else {
        &[][..]
    };
    if compression > 3 {
        return Err(UNSUPPORTED.into());
    }
    if data.is_empty() || (compression == 0 && data.len() < rows * stride) {
        return Err(INVALID.into());
    }
    let mut compressed = flate2::read::ZlibDecoder::new(data);
    let mut pixels = RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 255]));
    let mut row = vec![0u8; stride];
    for plane in 0..planes {
        for line in pixels.rows_mut() {
            match compression {
                0 => row.copy_from_slice(take(&mut data, stride)?),
                1 => {
                    let count = if large {
                        size(&mut lengths, false)?
                    } else {
                        word(&mut lengths)? as usize
                    };
                    unpack(take(&mut data, count)?, &mut row)?;
                }
                _ => {
                    compressed.read_exact(&mut row).map_err(|_| INVALID)?;
                    if compression == 3 {
                        if bytes == 1 {
                            for i in 1..row.len() {
                                row[i] = row[i].wrapping_add(row[i - 1]);
                            }
                        } else {
                            let mut sample = 0u16;
                            for pair in row.as_chunks_mut::<2>().0 {
                                sample =
                                    sample.wrapping_add(u16::from_be_bytes([pair[0], pair[1]]));
                                pair.copy_from_slice(&sample.to_be_bytes());
                            }
                        }
                    }
                }
            }
            for (pixel, value) in line.zip(row.iter().step_by(bytes)) {
                if plane == colors {
                    pixel[3] = *value;
                } else if colors == 1 {
                    pixel.0[..3].fill(*value);
                } else {
                    pixel[plane] = *value;
                }
            }
        }
    }
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(depth: u16, mode: u16, compression: u16, raster: &[u8]) -> Vec<u8> {
        let mut data = b"8BPS\0\x01".to_vec();
        data.extend([0; 6]);
        data.extend(if mode == 1 { 1u16 } else { 3u16 }.to_be_bytes());
        data.extend(1u32.to_be_bytes());
        data.extend(2u32.to_be_bytes());
        data.extend(depth.to_be_bytes());
        data.extend(mode.to_be_bytes());
        data.extend([0; 12]);
        data.extend(compression.to_be_bytes());
        data.extend(raster);
        data
    }
    #[test]
    fn merged_preview_reads_planar_rgb_gray_and_packbits() {
        let raw = sample(8, 3, 0, &[1, 2, 3, 4, 5, 5]);
        let rle = sample(8, 3, 1, &[0, 3, 0, 3, 0, 2, 1, 1, 2, 1, 3, 4, 255, 5]);
        for data in [raw, rle] {
            assert_eq!(
                composite(&data).unwrap().as_raw(),
                &[1, 3, 5, 255, 2, 4, 5, 255]
            );
            for end in 0..data.len() {
                assert!(composite(&data[..end]).is_err());
            }
        }
        let gray = sample(16, 1, 0, &[9, 0, 34, 255]);
        assert_eq!(
            composite(&gray).unwrap().as_raw(),
            &[9, 9, 9, 255, 34, 34, 34, 255]
        );
        assert!(composite(&sample(8, 1, 1, &[0, 2, 129, 5])).is_err());
    }
    #[test]
    fn psd_and_psb_previews_open_through_the_viewer() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = sample(8, 3, 0, &[18, 32, 22, 42, 63, 39]);
        for extension in ["PSD", "psb"] {
            if extension == "psb" {
                bytes[5] = 2;
                bytes.splice(34..34, [0; 4]);
            }
            let path = dir.path().join(format!("photo.{extension}"));
            std::fs::write(&path, &bytes).unwrap();
            assert!(super::super::recognized_path(&path));
            let image = super::super::decode(&path).unwrap();
            assert_eq!(image.format, "Photoshop (composite)");
            assert_eq!(image.pixels.as_raw(), &[18, 22, 63, 255, 32, 42, 39, 255]);
            assert_eq!(
                super::super::thumbnail(&path, 1).unwrap().dimensions(),
                (1, 1)
            );
        }
    }

    #[test]
    fn predicted_zip_preview_resets_each_channel() {
        use std::io::Write;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        z.write_all(&[100, 30, 4, 255, 0, 2]).unwrap();
        let data = sample(8, 3, 3, &z.finish().unwrap());
        assert_eq!(
            composite(&data).unwrap().as_raw(),
            &[100, 4, 0, 255, 130, 3, 2, 255]
        );
    }
}
