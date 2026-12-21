//! Portable FloatMap photographs. Netpbm stores rows from bottom to top.
use image::RgbaImage;
const INVALID: &str = "Invalid Portable FloatMap image.";
pub(super) fn decode(data: &[u8]) -> Result<RgbaImage, String> {
    let mut parts = data.splitn(4, |&b| b == b'\n');
    let mut line = || {
        std::str::from_utf8(parts.next().ok_or(INVALID)?)
            .map(str::trim)
            .map_err(|_| INVALID)
    };
    let channels = match line()? {
        "PF" => 3,
        "Pf" => 1,
        _ => return Err(INVALID.into()),
    };
    let mut dims = line()?.split_whitespace().map(|v| v.parse::<u32>());
    let w = dims.next().and_then(Result::ok).ok_or(INVALID)?;
    let h = dims.next().and_then(Result::ok).ok_or(INVALID)?;
    super::validate_dimensions(w, h)?;
    let scale = line()?.parse::<f32>().map_err(|_| INVALID)?;
    let raster = parts.next().ok_or(INVALID)?;
    if !scale.is_finite()
        || scale == 0.
        || dims.next().is_some()
        || raster.len() != w as usize * h as usize * channels * 4
    {
        return Err(INVALID.into());
    }
    let sample = |chunk: &[u8]| {
        let bytes = chunk[..4].try_into().unwrap();
        let x = if scale < 0. {
            f32::from_le_bytes(bytes)
        } else {
            f32::from_be_bytes(bytes)
        };
        let linear = (x * scale.abs()).clamp(0., 1.);
        let value = if linear <= 0.0031308 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1. / 2.4) - 0.055
        };
        (value * 255.).round() as u8
    };
    Ok(RgbaImage::from_fn(w, h, |x, y| {
        let pixel = &raster[((h - y - 1) * w + x) as usize * channels * 4..];
        let r = sample(pixel);
        if channels == 1 {
            image::Rgba([r, r, r, 255])
        } else {
            image::Rgba([r, sample(&pixel[4..]), sample(&pixel[8..]), 255])
        }
    }))
}

#[test]
fn floatmaps_respect_row_order_byte_order_and_scale() {
    let mut gray = b"Pf\n1 2\n-1.0\n".to_vec();
    gray.extend(0f32.to_le_bytes());
    gray.extend(1f32.to_le_bytes());
    assert_eq!(
        decode(&gray).unwrap().as_raw(),
        &[255, 255, 255, 255, 0, 0, 0, 255]
    );
    let mut rgb = b"PF\n1 1\n2.0\n".to_vec();
    rgb.extend([0.5f32, 0., 0.5].map(f32::to_be_bytes).concat());
    assert_eq!(decode(&rgb).unwrap().as_raw(), &[255, 0, 255, 255]);
    assert!(decode(&rgb[..rgb.len() - 1]).is_err());
}
