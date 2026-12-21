//! Optional looks use the same recipes for the palette, collage and final export.
use super::{Adjustments, luminance};
use image::{GrayImage, Luma, Rgba, RgbaImage, imageops};

impl Adjustments {
    pub(super) fn filter_choices() -> impl Iterator<Item = (&'static str, Self)> {
        std::iter::once(("Original", Self::default())).chain(Self::filters())
    }

    pub(in crate::viewer) fn filters() -> [(&'static str, Self); 7] {
        let base = Self::default();
        [
            (
                "Y2K Flash",
                Self {
                    exposure: 18,
                    contrast: 18,
                    warmth: -14,
                    shadows: -25,
                    highlights: 14,
                    vignette: 46,
                    sharpness: 16,
                    ..base
                },
            ),
            (
                "35mm",
                Self {
                    warmth: 20,
                    blacks: 28,
                    contrast: 6,
                    highlights: -20,
                    grain: 64,
                    saturation: -9,
                    ..base
                },
            ),
            (
                "Dream Glow",
                Self {
                    glow: 76,
                    warmth: 9,
                    tint: 14,
                    clarity: -20,
                    contrast: -8,
                    brightness: 6,
                    ..base
                },
            ),
            (
                "Cinematic",
                Self {
                    split_tone: 80,
                    contrast: 14,
                    highlights: -18,
                    saturation: -12,
                    vignette: 24,
                    ..base
                },
            ),
            (
                "Matte",
                Self {
                    blacks: 46,
                    whites: -18,
                    contrast: -6,
                    saturation: -8,
                    ..base
                },
            ),
            (
                "Faded",
                Self {
                    warmth: 12,
                    contrast: -17,
                    saturation: -28,
                    brightness: 9,
                    blacks: 18,
                    ..base
                },
            ),
            (
                "Bold B&W",
                Self {
                    saturation: -100,
                    contrast: 24,
                    clarity: 19,
                    blacks: -8,
                    ..base
                },
            ),
        ]
    }

    pub(super) fn finish_look(
        self,
        pixel: &mut Rgba<u8>,
        x: u32,
        y: u32,
        tone: f32,
        glow: Option<&GrayImage>,
    ) {
        // Stable monochrome grain stays still across slider updates.
        let mut noise = 0.;
        if self.grain > 0 {
            let mut h = x.wrapping_mul(0x45d9f3b) ^ y.wrapping_mul(0x119de1f3);
            h = (h ^ (h >> 16)).wrapping_mul(0x45d9f3b);
            let sample = ((h >> 24) + ((h >> 8) & 255)) as f32 / 255. - 1.;
            noise = sample * self.grain as f32 * 0.28 * (1. - (2. * tone - 1.).powi(2));
        }
        let bloom = glow.map_or(0., |m| m[(x, y)][0] as f32 / 255. * self.glow as f32 / 100.);
        let bias = (tone - 0.5) * 2.;
        let tint = if bias < 0. {
            [-34., 11., 18.]
        } else {
            [27., 9., -23.]
        };
        let amount = self.split_tone as f32 * 0.01 * bias.abs() * (1. - bias.abs().powi(4));
        for (channel, tint) in pixel.0[..3].iter_mut().zip(tint) {
            let value = f32::from(*channel);
            *channel = (value + noise + tint * amount + bloom * (255. - value)).round() as u8;
        }
    }
}

// Blur a small, alpha-weighted highlight mask. Transparent pixels never emit light.
pub(super) fn highlight_mask(source: &RgbaImage) -> GrayImage {
    let (w, h) = source.dimensions();
    let scale = (w.max(h) as f32 / 480.).max(1.);
    let (sw, sh) = (
        (w as f32 / scale).round().max(1.) as u32,
        (h as f32 / scale).round().max(1.) as u32,
    );
    let mask = GrayImage::from_fn(sw, sh, |x, y| {
        let left = x * w / sw;
        let top = y * h / sh;
        let mut sum = 0.;
        let mut count = 0;
        for py in top..(y + 1) * h / sh {
            for px in left..(x + 1) * w / sw {
                let [r, g, b, a] = source[(px, py)].0;
                let l = luminance([r, g, b].map(f32::from));
                sum += ((l - 130.) / 110.).clamp(0., 1.) * f32::from(a);
                count += 1;
            }
        }
        Luma([(sum / count as f32).round() as u8])
    });
    let blurred = imageops::blur(&mask, (sw.max(sh) as f32 * 0.018).max(1.));
    imageops::resize(&blurred, w, h, imageops::FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn looks_are_reproducible_and_scale_to_zero_without_touching_alpha() {
        let source = RgbaImage::from_fn(51, 24, |x, y| {
            Rgba([(x * 5) as u8, 87, 119, (y * 11) as u8])
        });
        for (name, look) in Adjustments::filters() {
            assert_eq!(look.at_strength(0), Adjustments::default());
            assert_eq!(look.at_strength(100), look);
            let pixels = look.render(&source);
            assert_ne!(pixels, source, "{name}");
            assert_eq!(pixels, look.render(&source));
            for (a, b) in source.pixels().zip(pixels.pixels()) {
                assert_eq!(a[3], b[3]);
                if a[3] == 0 {
                    assert_eq!(a, b)
                } else if name == "Bold B&W" {
                    assert_eq!(b[0], b[1]);
                    assert_eq!(b[1], b[2]);
                }
            }
        }
    }
    #[test]
    fn lens_shading_tracks_the_original_photo_after_cropping() {
        let source = RgbaImage::from_pixel(128, 64, Rgba([150, 150, 150, 255]));
        let vignette = Adjustments {
            vignette: 100,
            ..Default::default()
        };
        let whole = vignette.render(&source);
        let region = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(0.25, 0.),
            eframe::egui::pos2(0.5, 0.5),
        );
        let cropped = imageops::crop_imm(&source, 32, 0, 32, 32).to_image();
        assert_eq!(
            vignette.render_region(&cropped, region),
            imageops::crop_imm(&whole, 32, 0, 32, 32).to_image()
        );
    }

    #[test]
    fn glow_spreads_only_from_visible_highlights() {
        let mut source = RgbaImage::from_pixel(65, 65, Rgba([0, 0, 0, 255]));
        source[(32, 32)] = Rgba([255, 255, 255, 0]);
        assert_eq!(highlight_mask(&source)[(33, 32)][0], 0);
        source[(32, 32)][3] = 255;
        assert!(highlight_mask(&source)[(33, 32)][0] > 0);
    }
}
