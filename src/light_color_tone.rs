//! Tone analysis and local contrast. All image scans run on the preview or apply worker.
use super::{Adjustments, luminance};
use image::RgbaImage;

impl Adjustments {
    // A look and its manual slider overrides are rendered together. Without
    // the look, transfer only the controls the user explicitly changed.
    pub(in crate::viewer) fn overrides(self, look: Self) -> Self {
        let mut out = Self::default();
        macro_rules! changed {
            ($($field:ident),+) => { $(if self.$field != look.$field { out.$field = self.$field; })+ };
        }
        changed!(
            brightness, contrast, shadows, highlights, exposure, whites, blacks, dehaze, warmth,
            tint, saturation, vibrance, clarity, sharpness, denoise, grain, glow, split_tone,
            vignette, levels, curve, equalize, mixer
        );
        out
    }

    pub(in crate::viewer) fn at_strength(self, percent: i32) -> Self {
        let scale = |value: i32| (value as f32 * percent as f32 / 100.).round() as i32;
        Self {
            brightness: scale(self.brightness),
            contrast: scale(self.contrast),
            shadows: scale(self.shadows),
            highlights: scale(self.highlights),
            exposure: scale(self.exposure),
            whites: scale(self.whites),
            blacks: scale(self.blacks),
            dehaze: scale(self.dehaze),
            warmth: scale(self.warmth),
            tint: scale(self.tint),
            saturation: scale(self.saturation),
            vibrance: scale(self.vibrance),
            clarity: scale(self.clarity),
            sharpness: scale(self.sharpness),
            denoise: scale(self.denoise),
            grain: scale(self.grain),
            glow: scale(self.glow),
            split_tone: scale(self.split_tone),
            vignette: scale(self.vignette),
            levels: self.levels.at_strength(percent),
            curve: self.curve.at_strength(percent),
            equalize: scale(i32::from(self.equalize)).clamp(0, 100) as u8,
            mixer: self.mixer.at_strength(percent),
        }
    }

    /// Use the full-resolution percentile stretch for exposure and contrast.
    /// Estimate scene composition from the smaller working copy.
    pub(super) fn enhance(self, photo: &RgbaImage) -> Self {
        let (mut weight, mut dark, mut bright, mut chroma) = (0., 0., 0., 0.);
        let (mut neutrals, mut red_blue, mut green_bias) = (0., 0., 0.);
        for p in photo.pixels() {
            let [r, g, b, a] = p.0.map(f64::from);
            if a == 0. {
                continue;
            }
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let spread = r.max(g).max(b) - r.min(g).min(b);
            weight += a;
            dark += a * ((100. - y) / 65.).clamp(0., 1.);
            bright += a * ((y - 155.) / 65.).clamp(0., 1.);
            chroma += a * spread;
            // Only near-neutral, well-exposed pixels are evidence for a cast.
            if (54. ..=228.).contains(&y) && spread < 42. {
                let w = a * (1. - spread / 42.);
                neutrals += w;
                red_blue += (r - b) * w;
                green_bias += (g - (r + b) * 0.5) * w;
            }
        }
        if weight == 0. {
            return Self::default();
        }
        let mut result = Self {
            brightness: (self.brightness / 2).clamp(-25, 25),
            contrast: (self.contrast / 2).clamp(0, 20),
            shadows: ((dark / weight - 0.12) * 42.).round().clamp(0., 26.) as i32,
            highlights: -(((bright / weight - 0.12) * 42.).round().clamp(0., 26.) as i32),
            ..Default::default()
        };
        // Preserve true monochrome and avoid boosting already vivid subjects.
        let mean = chroma / weight;
        if mean > 2. {
            result.vibrance = ((62. - mean) * 0.42).round().clamp(0., 20.) as i32;
        }
        if neutrals > weight * 0.12 {
            let correction = |delta: f64| {
                let bias = delta / neutrals;
                if bias.abs() < 3. {
                    0
                } else {
                    (bias * 0.7).round().clamp(-16., 16.) as i32
                }
            };
            result.warmth = correction(-red_blue);
            result.tint = correction(green_bias);
        }
        result
    }
}

// One luminance CDF for all three channels. Count alpha and coverage together
// without rounding faint pixels away or overflowing on large photographs.
pub(super) fn equalized(
    source: &RgbaImage,
    [x, y, w, h]: [u32; 4],
    coverage: impl Fn(u32, u32) -> u8,
) -> [f32; 256] {
    let mut bins = [0_u64; 256];
    for row in 0..h {
        for col in 0..w {
            let [r, g, b, alpha] = source[(x + col, y + row)].0;
            let weight = u64::from(alpha) * u64::from(coverage(col, row));
            if weight > 0 {
                let luma = luminance([r, g, b].map(f32::from)).round() as u8;
                bins[usize::from(luma)] += weight;
            }
        }
    }
    let first = bins.iter().copied().find(|&n| n != 0).unwrap_or(0);
    let span = bins.iter().sum::<u64>() - first;
    if span == 0 {
        // An empty mask or a single tone contains no contrast to stretch.
        return std::array::from_fn(|i| i as f32);
    }
    let mut cumulative = 0_u64;
    std::array::from_fn(|i| {
        cumulative += bins[i];
        (255. * cumulative.saturating_sub(first) as f64 / span as f64) as f32
    })
}

// +/- two stops, applied in linear light. The caller builds a 256-entry LUT.
pub(super) fn exposed(code: f32, stops: i32) -> f32 {
    if stops == 0 {
        return code;
    }
    let c = code / 255.;
    let linear = if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    };
    let v = linear * (stops as f32 / 50.).exp2();
    255. * if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

pub(super) fn falloff(x: u32, y: u32, size: (u32, u32), region: eframe::egui::Rect) -> f32 {
    let coord = |p: u32, len: u32, start: f32, span: f32| {
        start * 2. + (p as f32 * 2. + 1.) / len as f32 * span - 1.
    };
    let r2 = coord(x, size.0, region.left(), region.width()).powi(2)
        + coord(y, size.1, region.top(), region.height()).powi(2);
    let t = ((r2 - 0.12) / 1.88).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A sliding, alpha-weighted neighbourhood mean. Two rows of scratch storage
/// keep clarity linear in pixel count, even on full-resolution photos.
pub(super) struct LocalMean {
    columns: Vec<[f64; 2]>,
    row: Vec<f32>,
    radius: usize,
    left: usize,
    start: usize,
}
impl LocalMean {
    pub(super) fn new(photo: &RgbaImage, x: u32, y: u32, width: u32) -> Self {
        let radius = (photo.width().max(photo.height()) as usize / 100).clamp(2, 128);
        // Include the full neighbourhood at each edge of a 1:1 preview tile.
        let start = y as usize;
        let left = (x as usize).saturating_sub(radius);
        let w = ((x + width) as usize + radius).min(photo.width() as usize) - left;
        let mut mean = Self {
            columns: vec![[0.; 2]; w],
            row: vec![0.; w],
            radius,
            left,
            start,
        };
        for y in start.saturating_sub(radius)..(start + radius).min(photo.height() as usize) {
            mean.accumulate(photo, y, 1.);
        }
        mean
    }
    fn accumulate(&mut self, photo: &RgbaImage, y: usize, sign: f64) {
        for (x, col) in self.columns.iter_mut().enumerate() {
            let [r, g, b, a] = photo[((x + self.left) as u32, y as u32)].0;
            let weight = sign * f64::from(a);
            col[0] += f64::from(luminance([r, g, b].map(f32::from))) * weight;
            col[1] += weight;
        }
    }
    pub(super) fn next_row(&mut self, photo: &RgbaImage, y: usize) {
        let r = self.radius;
        if y > r && y > self.start {
            self.accumulate(photo, y - r - 1, -1.);
        }
        if y + r < photo.height() as usize {
            self.accumulate(photo, y + r, 1.);
        }
        let (mut sum, mut weight) = (0., 0.);
        for [s, w] in self.columns.iter().take(r) {
            sum += s;
            weight += w;
        }
        for (x, mean) in self.row.iter_mut().enumerate() {
            if x > r {
                let [s, w] = self.columns[x - r - 1];
                sum -= s;
                weight -= w;
            }
            if let Some([s, w]) = self.columns.get(x + r) {
                sum += s;
                weight += w;
            }
            *mean = (sum / weight.max(1.)) as f32;
        }
    }
    pub(super) fn contrast(&self, x: u32, luma: f32) -> f32 {
        (luma - self.row[x as usize - self.left]).clamp(-48., 48.)
    }
}

// Estimate the veil in each patch from its darkest colour channel. Interpolate
// between patch centres to avoid block edges and limit the gain to 1.6x.
pub(super) struct Haze {
    cells: Vec<f32>,
    columns: usize,
    patch: f32,
}
impl Haze {
    pub(super) fn new(photo: &RgbaImage) -> Self {
        let patch = (photo.width().max(photo.height()) / 32).max(4);
        let columns = photo.width().div_ceil(patch) as usize;
        let mut cells = vec![1_f32; columns * photo.height().div_ceil(patch) as usize];
        for (x, y, p) in photo.enumerate_pixels() {
            let [r, g, b, a] = p.0;
            if a > 0 {
                let c = &mut cells[(y / patch) as usize * columns + (x / patch) as usize];
                *c = c.min(f32::from(r.min(g).min(b)) / 255.);
            }
        }
        Self {
            cells,
            columns,
            patch: patch as f32,
        }
    }
    pub(super) fn transmission_gain(&self, x: u32, y: u32, amount: i32) -> f32 {
        let pos = |p: u32| ((p as f32 + 0.5) / self.patch - 0.5).max(0.);
        let (u, v) = (pos(x), pos(y));
        let sample = |row: usize| {
            let i = row.min(self.cells.len() / self.columns - 1) * self.columns;
            let a = self.cells[i + u as usize];
            let b = self.cells[i + (u as usize + 1).min(self.columns - 1)];
            a + (b - a) * u.fract()
        };
        let a = sample(v as usize);
        let veil = a + (sample(v as usize + 1) - a) * v.fract();
        let level = if amount < 0 {
            0.22
        } else {
            (veil * 0.68).clamp(0.035, 0.375)
        };
        1. / (1. - level * amount as f32 / 100.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn strength_scales_every_control_from_the_original_recipe() {
        let full = Adjustments {
            brightness: -12,
            exposure: 42,
            contrast: 14,
            blacks: -20,
            whites: 18,
            shadows: 24,
            highlights: -40,
            warmth: 20,
            tint: -24,
            saturation: -100,
            vibrance: 22,
            clarity: 8,
            sharpness: 12,
            denoise: 34,
            vignette: 28,
            dehaze: -14,
            equalize: 72,
            mixer: serde_json::from_str(r#"{"monochrome":[20,60,20]}"#).unwrap(),
            ..Default::default()
        };
        for (_, preset) in Adjustments::presets().into_iter().chain([("custom", full)]) {
            assert_eq!(preset.at_strength(100), preset);
            assert_eq!(preset.at_strength(0), Adjustments::default());
        }
        let half = full.at_strength(50);
        assert_eq!(half.equalize, 36);
        assert_eq!(half.mixer.apply([100., 0., 0.]), [60., 10., 10.]);
        assert_eq!(full.overrides(Adjustments::default()), full);
        assert_eq!(full.overrides(full), Adjustments::default());
        assert_eq!(
            (half.saturation, half.highlights, half.dehaze, half.vignette),
            (-50, -20, -7, 14)
        );
        let legacy: Adjustments = serde_json::from_str(r#"{"warmth":25}"#).unwrap();
        assert_eq!(
            legacy,
            Adjustments {
                warmth: 25,
                ..Default::default()
            }
        );
    }

    #[test]
    fn equalization_weights_alpha_and_mask_and_handles_empty_and_flat_inputs() {
        let source = RgbaImage::from_fn(7, 3, |x, y| match (x, y) {
            (1, 1) => Rgba([50, 50, 50, 255]),
            (2, 1) => Rgba([100, 100, 100, 128]),
            (3, 1) => Rgba([150, 150, 150, 255]),
            (4, 1) => Rgba([255, 255, 255, 0]),
            _ => Rgba([0, 0, 0, 255]),
        });
        // The two upper tones have equal effective weights, one via alpha
        // and one via the mask. Both visible and hidden outliers are excluded.
        let lut = equalized(&source, [1, 1, 5, 1], |x, _| {
            [255, 255, 128, 255, 0][x as usize]
        });
        assert_eq!((lut[50], lut[100], lut[150]), (0., 127.5, 255.));
        assert!(lut.windows(2).all(|pair| pair[0] <= pair[1]));
        let identity = std::array::from_fn(|i| i as f32);
        assert_eq!(equalized(&source, [0, 0, 7, 3], |_, _| 0), identity);
        assert_eq!(equalized(&source, [0, 0, 7, 1], |_, _| 255), identity);
    }

    #[test]
    fn equalization_blends_luminance_without_shifting_hue_or_alpha() {
        let source = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(
                [
                    [80, 80, 80, 255],
                    [95, 115, 135, 192],
                    [160, 160, 160, 255],
                    [190, 200, 210, 0],
                ][x as usize],
            )
        });
        let recipe = Adjustments {
            equalize: 100,
            ..Default::default()
        };
        let full = recipe.render(&source);
        let half = recipe.at_strength(50).render(&source);
        assert_eq!((full[(0, 0)][0], full[(2, 0)][0]), (0, 255));
        assert_eq!((half[(0, 0)][0], half[(2, 0)][0]), (40, 208));
        let [r, g, b, a] = full[(1, 0)].0;
        assert_eq!((g - r, b - g, a), (20, 20, 192));
        assert_eq!(full[(3, 0)], source[(3, 0)]);
        let flat = RgbaImage::from_pixel(6, 8, Rgba([75, 110, 28, 128]));
        assert_eq!(recipe.render(&flat), flat);
    }

    #[test]
    fn strength_and_overrides_preserve_manual_levels_and_curves() {
        let preset: Adjustments = serde_json::from_str(
            r#"{
            "levels":{"black":32,"gamma":164,"white":235},
            "curve":[[0,20],[76,144],[255,247]]
        }"#,
        )
        .unwrap();
        assert_eq!(preset.at_strength(0), Adjustments::default());
        assert_eq!(preset.at_strength(100), preset);
        let half = preset.at_strength(50);
        assert_eq!(
            (half.levels.black, half.levels.gamma, half.levels.white),
            (16, 132, 245)
        );
        assert_eq!(half.curve.points(), &[[0, 10], [76, 110], [255, 251]]);
        let manual = Adjustments {
            levels: half.levels,
            ..preset
        };
        assert_eq!(
            manual.overrides(preset),
            Adjustments {
                levels: half.levels,
                ..Default::default()
            }
        );
        assert_eq!(
            manual.overrides(half),
            Adjustments {
                curve: preset.curve,
                ..Default::default()
            }
        );
    }

    #[test]
    fn auto_enhance_is_scene_dependent_and_ignores_transparent_pixels() {
        let analyze = |photo: &RgbaImage| Adjustments::auto_levels(photo).enhance(photo);
        let gray = |low: u8| {
            RgbaImage::from_fn(80, 1, |x, _| {
                let v = low + x as u8;
                Rgba([v, v, v, 255])
            })
        };
        let dark = analyze(&gray(5));
        let bright = analyze(&gray(170));
        assert!(dark.shadows > 0 && dark.brightness > 0 && dark.highlights == 0);
        assert!(bright.highlights < 0 && bright.brightness < 0 && bright.shadows == 0);
        assert_eq!(bright.vibrance, 0);
        let washed = analyze(&gray(95));
        assert!(washed.contrast > 0);
        let cast = RgbaImage::from_fn(120, 1, |x, _| {
            if x >= 60 {
                return Rgba([0, 0, 255, 0]);
            }
            let v = 100 + x as u8;
            Rgba([v + 16, v + 6, v, 255])
        });
        let fix = analyze(&cast);
        assert!(fix.warmth < 0 && fix.vibrance > 0);
        let adjusted = fix.render(&cast);
        let p = adjusted[(24, 0)];
        assert!(p[0].abs_diff(p[2]) < 16);
        assert_eq!(adjusted[(119, 0)], cast[(119, 0)]);
        let vivid = analyze(&RgbaImage::from_pixel(10, 10, Rgba([240, 50, 80, 255])));
        assert_eq!((vivid.warmth, vivid.tint, vivid.vibrance), (0, 0, 0));
        assert_eq!(analyze(&RgbaImage::new(1, 1)), Adjustments::default());
    }

    #[test]
    fn new_sliders_target_the_expected_pixels_and_keep_alpha() {
        let source = RgbaImage::from_fn(41, 41, |x, y| {
            let v = match (x, y) {
                (1, 0) => 0,
                (2, 0) => 255,
                (21, 20) => 150,
                _ => 128,
            };
            Rgba([v, v, v, if x == 40 && y == 40 { 0 } else { 140 }])
        });
        let base = Adjustments::default();
        let sample = |a: Adjustments| {
            let out = a.render(&source);
            assert_eq!(out[(40, 40)], source[(40, 40)]);
            assert!(out.pixels().zip(source.pixels()).all(|(p, q)| p[3] == q[3]));
            out
        };
        let exp = sample(Adjustments {
            exposure: 50,
            ..base
        });
        assert_eq!(exp[(1, 0)][0], 0);
        assert!((175..=177).contains(&exp[(20, 20)][0]));
        let ends = sample(Adjustments {
            whites: -40,
            blacks: 40,
            ..base
        });
        assert_eq!(
            (ends[(1, 0)][0], ends[(2, 0)][0], ends[(5, 0)][0]),
            (22, 233, 128)
        );
        let vignette = sample(Adjustments {
            vignette: 75,
            ..base
        });
        assert!(vignette[(0, 0)][0] < 100 && vignette[(20, 20)][0] == 128);
        let clear = sample(Adjustments {
            clarity: 60,
            ..base
        });
        assert!(clear[(21, 20)][0] > 150);
        assert_eq!(clear[(8, 10)][0], 128);
        let mist = sample(Adjustments {
            dehaze: -60,
            ..base
        });
        let dehaze = sample(Adjustments { dehaze: 60, ..base });
        assert!(mist[(10, 10)][0] > 128 && dehaze[(10, 10)][0] < 128);
        let tiny = RgbaImage::from_pixel(1, 1, Rgba([50, 50, 50, 255]));
        assert_eq!(
            Adjustments {
                clarity: 90,
                ..base
            }
            .render(&tiny),
            tiny
        );
    }
}
