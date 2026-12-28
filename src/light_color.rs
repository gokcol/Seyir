//! Preview non-destructive adjustments and commit them to the working image on Apply.
use super::{Decoded, Viewer, scaled};
use crate::work::Latest;
#[path = "light_color_palette.rs"]
mod palette;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;
pub(super) use palette::preset_label;
use std::sync::Arc;
use std::sync::mpsc;

#[path = "photo_filters.rs"]
mod filters;
#[path = "light_color_guide.rs"]
mod guide;
#[path = "light_color_histogram.rs"]
mod histogram;
use histogram::Histogram;
#[path = "light_color_inspect.rs"]
mod inspect;
#[path = "light_color_mapping.rs"]
mod mapping;
#[path = "light_color_mixer.rs"]
mod mixer;
#[path = "light_color_tonal_ui.rs"]
mod tonal_ui;
pub(super) use inspect::Tile;
#[path = "adjustment_presets.rs"]
mod presets;
#[path = "light_color_tone.rs"]
mod tone;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Adjustments {
    #[serde(skip_serializing_if = "mapping::Levels::is_identity")]
    levels: mapping::Levels,
    #[serde(skip_serializing_if = "mapping::Curve::is_identity")]
    curve: mapping::Curve,
    equalize: u8,
    #[serde(skip_serializing_if = "mixer::Mixer::is_identity")]
    mixer: mixer::Mixer,
    exposure: i32,
    whites: i32,
    blacks: i32,
    clarity: i32,
    vignette: i32,
    dehaze: i32,
    brightness: i32,
    contrast: i32,
    shadows: i32,
    highlights: i32,
    warmth: i32,
    saturation: i32,
    tint: i32,
    vibrance: i32,
    sharpness: i32,
    denoise: i32,
    grain: i32,
    glow: i32,
    split_tone: i32,
}

// Both whole-image and selected-area adjustments taper to zero at black,
// middle grey and white.
pub(super) fn shadow_highlight_shift(tone: f32, shadows: i32, highlights: i32) -> f32 {
    let (strength, center) = if tone < 0.5 {
        (shadows, 0.25)
    } else {
        (highlights, 0.75)
    };
    let distance = 4. * (tone - center);
    strength as f32 * 0.30 * (1. - distance * distance)
}

pub(super) fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// Use luminance detail to avoid adding color fringes along edges.
pub(super) fn detail(source: &RgbaImage, x: u32, y: u32, center: f32) -> f32 {
    let mut sum = 0.;
    let mut weight = 0.;
    for (nx, ny) in [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ] {
        if let Some(pixel) = source.get_pixel_checked(nx, ny) {
            let [r, g, b, a] = pixel.0;
            weight += f32::from(a);
            sum += f32::from(a) * luminance([r, g, b].map(f32::from));
        }
    }
    if weight == 0. {
        0.
    } else {
        center - sum / weight
    }
}

// Range-weighted 3x3 smoothing. Ignore transparent pixels and strong colour edges.
fn smooth(image: &RgbaImage, x: u32, y: u32, center: [u8; 3], strength: i32) -> [u8; 3] {
    let amount = strength as f32 / 100.;
    let cutoff = 16. + 44. * amount;
    let mut total = 0.;
    let mut sum = [0.; 3];
    for ny in y.saturating_sub(1)..=(y + 1).min(image.height() - 1) {
        for nx in x.saturating_sub(1)..=(x + 1).min(image.width() - 1) {
            let other = image[(nx, ny)].0;
            let diff = (0..3).map(|i| other[i].abs_diff(center[i])).max().unwrap();
            let weight = (1. - f32::from(diff) / cutoff).max(0.) * f32::from(other[3]);
            for i in 0..3 {
                sum[i] += weight * f32::from(other[i]);
            }
            total += weight;
        }
    }
    std::array::from_fn(|i| {
        (f32::from(center[i]) * (1. - amount) + amount * sum[i] / total).round() as u8
    })
}

impl Adjustments {
    pub(crate) fn pixel_detail(&self) -> bool {
        self.sharpness != 0
            || self.clarity != 0
            || self.denoise != 0
            || self.grain != 0
            || self.glow != 0
    }

    // These settings form one operation. List only the controls that change
    // the result, using the same names and units as the palette.
    pub(super) fn inventory_note(self) -> String {
        use crate::i18n::tr;
        let mut parts = Vec::new();
        if let Some((name, _)) = Self::presets()
            .into_iter()
            .chain(Self::filters())
            .find(|(_, values)| *values == self)
        {
            parts.push(preset_label(name).to_owned());
        }
        if !self.levels.is_identity() {
            parts.push(tr("Levels").to_owned());
        }
        if !self.curve.is_identity() {
            parts.push(tr("Curves").to_owned());
        }
        if self.equalize != 0 {
            parts.push(format!("{} {}%", tr("Equalize"), self.equalize));
        }
        if !self.mixer.is_identity() {
            parts.push(tr("Channel Mixer").to_owned());
        }
        for (label, value) in [
            ("Exposure", self.exposure),
            ("Brightness", self.brightness),
            ("Contrast", self.contrast),
            ("Shadows", self.shadows),
            ("Highlights", self.highlights),
            ("Whites", self.whites),
            ("Blacks", self.blacks),
            ("Warmth", self.warmth),
            ("Tint", self.tint),
            ("Saturation", self.saturation),
            ("Vibrance", self.vibrance),
            ("Clarity", self.clarity),
            ("Dehaze", self.dehaze),
            ("Vignette", self.vignette),
            ("Film grain", self.grain),
            ("Sharpness", self.sharpness),
            ("Noise reduction", self.denoise),
        ] {
            if value != 0 {
                let detail = format!("{} {value:+}", tr(label));
                // Narrow panels may show only the first detail. Make it clear
                // when this step alone removes all color from the photo.
                if label == "Saturation" && value == -100 {
                    parts.insert(0, detail);
                } else {
                    parts.push(detail);
                }
            }
        }
        parts.join(" · ")
    }

    pub(super) fn local([exposure, brightness, contrast, warmth, saturation]: [i32; 5]) -> Self {
        Self {
            exposure,
            brightness,
            contrast,
            warmth,
            saturation,
            ..Default::default()
        }
    }

    pub(super) fn export_choices() -> Vec<(String, Self)> {
        let mut choices = vec![(crate::i18n::tr("Original").to_owned(), Self::default())];
        choices.extend(
            Self::filters()
                .into_iter()
                .chain(Self::presets())
                .map(|(label, a)| (preset_label(label).to_owned(), a)),
        );
        choices.extend(
            presets::Presets::load()
                .entries
                .into_iter()
                .map(|(name, a)| (format!("★ {name}"), a)),
        );
        choices
    }

    pub(super) fn presets() -> [(&'static str, Self); 10] {
        let base = Self::default();
        [
            (
                "Natural",
                Self {
                    contrast: 4,
                    vibrance: 10,
                    sharpness: 10,
                    ..base
                },
            ),
            (
                "Vivid",
                Self {
                    contrast: 10,
                    vibrance: 32,
                    saturation: 8,
                    ..base
                },
            ),
            (
                "Warm",
                Self {
                    warmth: 32,
                    tint: 5,
                    ..base
                },
            ),
            (
                "Cool",
                Self {
                    warmth: -28,
                    tint: -4,
                    ..base
                },
            ),
            (
                "Mono",
                Self {
                    contrast: 10,
                    saturation: -100,
                    ..base
                },
            ),
            (
                "Portrait",
                Self {
                    contrast: -8,
                    warmth: 11,
                    shadows: 14,
                    clarity: -12,
                    highlights: -9,
                    ..base
                },
            ),
            (
                "Landscape",
                Self {
                    contrast: 12,
                    clarity: 20,
                    vibrance: 28,
                    dehaze: 10,
                    sharpness: 12,
                    ..base
                },
            ),
            (
                "Golden Hour",
                Self {
                    warmth: 42,
                    tint: 9,
                    brightness: 4,
                    highlights: -16,
                    vibrance: 12,
                    ..base
                },
            ),
            (
                "Vintage",
                Self {
                    warmth: 18,
                    contrast: -8,
                    saturation: -22,
                    blacks: 28,
                    vignette: 18,
                    ..base
                },
            ),
            (
                "Dramatic",
                Self {
                    contrast: 30,
                    shadows: -18,
                    highlights: -15,
                    clarity: 24,
                    vignette: 28,
                    ..base
                },
            ),
        ]
    }

    fn auto_levels(source: &RgbaImage) -> Self {
        let mut preset = Self::default();
        let mut histogram = [0_u64; 256];
        for pixel in source.pixels() {
            let [r, g, b, alpha] = pixel.0;
            let luma = luminance([r, g, b].map(f32::from)).round();
            histogram[luma as usize] += u64::from(alpha);
        }

        // Ignore the outer 1% at each end so isolated bright or dark pixels
        // don't dictate the exposure. Flat and transparent images need no stretch.
        let mut total = 0;
        for bin in &mut histogram {
            total += *bin;
            *bin = total;
        }
        if total == 0 {
            return preset;
        }
        let tail = total / 100;
        let low = histogram.partition_point(|&count| count <= tail);
        let high = histogram.partition_point(|&count| count < total - tail);
        let range = (high - low) as f32;
        if range < 4. {
            return preset;
        }

        // Express the stretch using the existing slider transfer functions.
        // Leave headroom and cap the gain to avoid amplifying noise in flat photos.
        let shift = 127.5 - (low + high) as f32 * 0.5;
        let gain = (240. / range).clamp(1., 3.).min(127.5 / shift.abs());
        preset.contrast = (50. * gain.log2()).round() as i32;
        let gain = 2.0_f32.powf(preset.contrast as f32 / 50.);
        preset.brightness = (shift * gain / 1.275).round().clamp(-100., 100.) as i32;
        preset
    }

    fn greyscale(self) -> Self {
        Self {
            saturation: -100,
            ..self
        }
    }

    pub(super) fn render(self, source: &RgbaImage) -> RgbaImage {
        self.render_region(
            source,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        )
    }

    // A collage may render just one crop. Keep lens effects centred on the
    // original photograph, as they are in the interactive template previews.
    pub(super) fn render_region(self, source: &RgbaImage, region: egui::Rect) -> RgbaImage {
        self.render_patch(
            source,
            region,
            [0, 0, source.width(), source.height()],
            &mut Default::default(),
        )
    }

    // Render the loupe with the same pixel coordinates and neighbourhoods as Apply.
    pub(super) fn render_patch(
        self,
        source: &RgbaImage,
        region: egui::Rect,
        [x0, y0, w, h]: [u32; 4],
        maps: &mut inspect::Maps,
    ) -> RgbaImage {
        let mut output = if source.dimensions() == (w, h) {
            source.clone()
        } else {
            image::imageops::crop_imm(source, x0, y0, w, h).to_image()
        };
        if self == Self::default() {
            return output;
        }

        let contrast = 2.0_f32.powf(self.contrast as f32 / 50.);
        let brightness = self.brightness as f32 * 1.275;
        let warmth = self.warmth as f32 * 0.45;
        let tint = self.tint as f32 * 0.3;
        let vibrance = self.vibrance as f32 / 100.;
        let sharpness = self.sharpness as f32 / 100.;
        let saturation = 1. + self.saturation as f32 / 100.;
        // Fold Levels and the master curve into the existing per-channel
        // lookup. No extra full-resolution passes or per-pixel interpolation.
        let levels: [[f32; 3]; 256] = std::array::from_fn(|i| {
            let midtone = (i as f32 - 127.5) / 127.5;
            let weight = 1. - midtone * midtone;
            let value =
                (tone::exposed(i as f32, self.exposure) - 127.5) * contrast + 127.5 + brightness;
            let value = self.curve.map(self.levels.map(value));
            // Tint midtones most strongly so neutral black and white stay neutral.
            [
                value + weight * (warmth + tint),
                value - weight * tint,
                value + weight * (tint - warmth),
            ]
        });
        let equalized = (self.equalize > 0).then(|| *maps.equalized(source));
        let glow = (self.glow > 0).then(|| {
            maps.glow
                .get_or_insert_with(|| filters::highlight_mask(source))
        });
        let mut local = (self.clarity != 0).then(|| tone::LocalMean::new(source, x0, y0, w));
        let haze =
            (self.dehaze != 0).then(|| maps.haze.get_or_insert_with(|| tone::Haze::new(source)));
        for (dx, dy, pixel) in output.enumerate_pixels_mut() {
            let (x, y) = (x0 + dx, y0 + dy);
            if dx == 0
                && let Some(local) = &mut local
            {
                local.next_row(source, y as usize);
            }
            let [r, g, b, a] = pixel.0;
            if a == 0 {
                continue;
            }
            // Match the original luminance used to build the histogram. Give
            // every channel the same offset, stopping before any channel clips.
            let equalize_shift = if let Some(table) = &equalized {
                let i = luminance([r, g, b].map(f32::from)).round() as usize;
                let delta = table[i] - i as f32;
                delta.clamp(
                    -f32::from(r.min(g).min(b)),
                    255. - f32::from(r.max(g).max(b)),
                ) * f32::from(self.equalize)
                    * 0.01
            } else {
                0.
            };
            let [r, g, b] = if self.denoise > 0 {
                smooth(source, x, y, [r, g, b], self.denoise)
            } else {
                [r, g, b]
            };
            let rgb = [
                levels[r as usize][0],
                levels[g as usize][1],
                levels[b as usize][2],
            ];
            let rgb = self.mixer.apply(rgb);
            let rgb = if let Some(haze) = &haze {
                let gain = haze.transmission_gain(x, y, self.dehaze);
                rgb.map(|c| 245. + (c - 245.) * gain)
            } else {
                rgb
            };
            let luma = luminance(rgb);
            let tone = luma.clamp(0., 255.) / 255.;
            let mut shift =
                equalize_shift + shadow_highlight_shift(tone, self.shadows, self.highlights);
            // End-point controls retain influence at pure black and white,
            // where Shadows and Highlights taper to zero.
            let endpoint = (2. * tone - 1.).abs().powi(3);
            shift += (if tone < 0.5 { self.blacks } else { self.whites }) as f32 * 0.55 * endpoint;
            if let Some(local) = &local {
                let original = luminance([r, g, b].map(f32::from));
                shift += local.contrast(x, original)
                    * (self.clarity as f32 * 0.009)
                    * (4. * tone * (1. - tone));
            }
            if sharpness > 0. {
                shift += sharpness * detail(source, x, y, luminance([r, g, b].map(f32::from)));
            }
            // Boost muted colors more than already saturated ones.
            let saturation = if vibrance != 0. {
                let [r, g, b] = rgb;
                let chroma = (r.max(g).max(b) - r.min(g).min(b)).min(255.);
                saturation * (1. + vibrance * (1. - chroma / 255.))
            } else {
                saturation
            };
            let falloff = if self.vignette != 0 {
                1. - self.vignette as f32 * 0.007 * tone::falloff(x, y, source.dimensions(), region)
            } else {
                1.
            };
            let [r, g, b] = rgb.map(|channel| {
                ((luma + shift + saturation * (channel - luma)) * falloff).round() as u8
            });
            pixel.0 = [r, g, b, a];
            if self.grain != 0 || self.split_tone != 0 || glow.is_some() {
                self.finish_look(pixel, x, y, tone, glow.as_deref());
            }
        }
        output
    }
}

/// Retain the underlying preset, so returning to a scope restores its strength
/// slider without baking it into the other scope or scaling it twice.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Look {
    recipe: Adjustments,
    filter: Option<Adjustments>,
    strength: i32,
}

impl Look {
    pub(crate) fn matches(self, values: Adjustments) -> bool {
        (0..=100).contains(&self.strength)
            && self.recipe.valid()
            && self.filter.is_none_or(Adjustments::valid)
            && self.recipe.at_strength(self.strength) == values
    }

    pub(crate) fn filter(self) -> Option<Adjustments> {
        self.filter
            .map(|look| look.at_strength(self.strength))
            .filter(|a| *a != Adjustments::default())
    }
}

// A preview worker owns one fixed full-image proxy for its entire lifetime.
// Reuse the source-dependent maps while the user drags the sliders.
#[derive(Default)]
pub(crate) struct PreviewMaps(inspect::Maps);

impl PreviewMaps {
    pub(crate) fn render(&mut self, source: &RgbaImage, values: Adjustments) -> RgbaImage {
        values.render_patch(
            source,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            [0, 0, source.width(), source.height()],
            &mut self.0,
        )
    }
}

pub(crate) struct Analysis {
    thumb: RgbaImage,
    thumbnails: Vec<ColorImage>,
    levels: Adjustments,
    enhance: Adjustments,
}

impl Analysis {
    pub(crate) fn new(sample: &RgbaImage, original: Option<&RgbaImage>) -> Self {
        let levels = Adjustments::auto_levels(original.unwrap_or(sample));
        let enhance = levels.enhance(sample);
        // Crop to the visible subject for preset thumbnails. A small or
        // off-centre selection should not yield a strip of empty thumbnails.
        let (w, h) = sample.dimensions();
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (x, y, p) in sample.enumerate_pixels() {
            if p[3] != 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
        let small = if right > left && bottom > top {
            let part = image::imageops::crop_imm(sample, left, top, right - left, bottom - top);
            let scale = 180. / (right - left).max(bottom - top) as f32;
            image::imageops::thumbnail(
                &*part,
                ((right - left) as f32 * scale).round().max(1.) as u32,
                ((bottom - top) as f32 * scale).round().max(1.) as u32,
            )
        } else {
            scaled(sample, 180)
        };
        let thumb = image::DynamicImage::ImageRgba8(small)
            .resize_to_fill(110, 84, image::imageops::FilterType::Triangle)
            .into_rgba8();
        let thumbnails = Adjustments::presets()
            .into_iter()
            .chain(Adjustments::filter_choices())
            .map(|(_, preset)| {
                ColorImage::from_rgba_unmultiplied([110, 84], preset.render(&thumb).as_raw())
            })
            .collect();
        Self {
            thumb,
            thumbnails,
            levels,
            enhance,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Guides {
    histogram: bool,
    clipping: bool,
}
pub(crate) struct Readout {
    source: Option<Box<Histogram>>,
    histogram: Option<Box<Histogram>>,
    warning: Option<inspect::Warning>,
}

impl Guides {
    pub(crate) fn measure(self, before: &RgbaImage, after: &RgbaImage) -> Readout {
        Readout {
            source: self.histogram.then(|| Box::new(Histogram::new(before))),
            histogram: self.histogram.then(|| Box::new(Histogram::new(after))),
            warning: self.clipping.then(|| inspect::warnings(after)),
        }
    }
}

pub(crate) struct Session {
    presets: presets::Presets,
    levels: Option<Adjustments>,
    enhance: Option<Adjustments>,
    recipe: Option<Adjustments>,
    filter: Option<Adjustments>,
    strength: i32,
    histogram_open: bool,
    tonal_editor: tonal_ui::Editor,
    mixer_editor: mixer::Editor,
    clipping: bool,
    clip_mask: Option<(Adjustments, TextureHandle, [f32; 2])>,
    guide: guide::Guide,
    pub(crate) magnifier: super::magnifier::Magnifier,
    source_histogram: Option<Box<Histogram>>,
    histogram: Option<Box<Histogram>>,
    split: Option<f32>,
    dragging_split: bool,
    pub(crate) panel: egui::Rect,
    values: Adjustments,
    thumbnails: Vec<TextureHandle>,
    tab: palette::Tab,
    pub(crate) comparing: bool,
}

impl Session {
    pub(crate) fn new() -> Self {
        Self {
            values: Adjustments::default(),
            thumbnails: Vec::new(),
            tab: palette::Tab::Light,
            comparing: false,
            levels: None,
            enhance: None,
            recipe: None,
            filter: None,
            strength: 100,
            histogram_open: false,
            tonal_editor: Default::default(),
            mixer_editor: Default::default(),
            clipping: false,
            clip_mask: None,
            guide: Default::default(),
            magnifier: Default::default(),
            source_histogram: None,
            histogram: None,
            split: None,
            dragging_split: false,
            panel: egui::Rect::NOTHING,
            presets: presets::Presets::load(),
        }
    }

    pub(crate) fn adjustments(&self) -> Adjustments {
        self.values
    }
    pub(crate) fn look(&self) -> Option<Look> {
        self.recipe.map(|recipe| Look {
            recipe,
            filter: self.filter,
            strength: self.strength,
        })
    }

    pub(crate) fn sync(&mut self, values: Adjustments, look: Option<Look>) {
        let look = look.filter(|l| l.matches(values));
        if self.values == values && self.look() == look {
            return;
        }
        self.values = values;
        self.filter = look.and_then(|l| l.filter);
        self.strength = look.map_or(100, |l| l.strength);
        self.recipe = look.map(|l| l.recipe);
    }

    pub(crate) fn guides(&self) -> Guides {
        Guides {
            histogram: self.histogram_open,
            clipping: self.clipping,
        }
    }

    pub(crate) fn clear_analysis(&mut self) {
        self.levels = None;
        self.enhance = None;
        self.clip_mask = None;
        self.source_histogram = None;
        self.histogram = None;
        self.guide = Default::default();
        self.thumbnails.clear();
    }

    pub(crate) fn set_analysis(&mut self, ctx: &egui::Context, data: Analysis) {
        self.levels = Some(data.levels);
        self.enhance = Some(data.enhance);
        self.guide.thumb = Some(data.thumb);
        self.thumbnails = data
            .thumbnails
            .into_iter()
            .map(|t| ctx.load_texture("Light & Color preset", t, TextureOptions::LINEAR))
            .collect();
    }

    pub(crate) fn set_readout(&mut self, ctx: &egui::Context, data: Readout) {
        self.source_histogram = data.source;
        self.histogram = data.histogram;
        self.clip_mask = data.warning.map(|w| {
            (
                self.values,
                ctx.load_texture("Exposure warning", w.mask, TextureOptions::NEAREST),
                w.percentages,
            )
        });
    }

    pub(crate) fn paint_guides(&self, ui: &egui::Ui, image: egui::Rect) {
        if self.clipping
            && let Some((v, texture, _)) = &self.clip_mask
            && *v == self.values
        {
            ui.painter().image(
                texture.id(),
                image,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        }
    }

    pub(crate) fn divider_input(&mut self, ui: &egui::Ui, view: egui::Rect) -> bool {
        use egui::{Rect, pos2, vec2};
        let Some(fraction) = &mut self.split else {
            return false;
        };
        let x = |f: f32| view.left() + view.width() * f;
        let hit = Rect::from_center_size(
            pos2(x(*fraction), view.center().y),
            vec2(28., view.height()),
        )
        .intersect(view);
        // The palette is modal. Admit just the divider gesture on the canvas,
        // excluding presses on the palette itself and its floating menus.
        let blocked = !ui.is_enabled() || egui::Popup::is_any_open(ui.ctx());
        let resize = ui.input(|input| {
            let p = &input.pointer;
            let Some(pos) = p.interact_pos().filter(|_| input.focused && !blocked) else {
                self.dragging_split = false;
                return false;
            };
            let over = hit.contains(pos) && !self.panel.contains(pos);
            if p.primary_pressed() {
                self.dragging_split = over;
            }
            if self.dragging_split {
                *fraction = ((pos.x - view.left()) / view.width()).clamp(0.02, 0.98);
                if p.button_double_clicked(egui::PointerButton::Primary) {
                    *fraction = 0.5;
                }
                self.dragging_split = p.primary_down();
            }
            over || self.dragging_split
        });
        if resize {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        resize
    }

    pub(crate) fn split_edge(&self, stage: egui::Rect) -> Option<f32> {
        self.split.map(|t| stage.left() + t * stage.width())
    }
    pub(crate) fn paint_split(ui: &egui::Ui, stage: egui::Rect, edge: f32) {
        super::split_view::divider(ui, stage, edge, false);
    }
    pub(crate) fn dismiss_guides(&mut self) {
        self.magnifier.close();
        self.comparing = false;
        self.clipping = false;
        self.split = None;
        self.dragging_split = false;
        self.clip_mask = None;
    }
}

pub(crate) fn original_hint(ui: &egui::Ui, view: egui::Rect) {
    super::view_tools::pill(
        ui,
        view.left_top() + egui::vec2(66., 26.),
        crate::i18n::tr("Original"),
        1.,
    );
}

impl Viewer {
    pub(super) fn start_light_color(&mut self, ctx: &egui::Context) {
        self.start_adjust(ctx, true);
    }
    #[cfg(test)]
    pub(super) fn color_session(&self) -> Option<&Session> {
        self.crop.as_ref()?.selection.color_session()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;
    use egui::{Event, Pos2, Rect, Shape, TextureId, pos2, vec2};
    use image::Rgba;
    use std::time::{Duration, Instant};

    #[test]
    fn noise_reduction_smooths_flat_areas_without_bleeding_across_edges() {
        let mut p = RgbaImage::from_pixel(5, 3, Rgba([105, 105, 105, 255]));
        p[(1, 1)] = Rgba([120, 120, 120, 200]);
        for y in 0..3 {
            p[(3, y)] = Rgba([255, 0, 0, 255]);
            p[(4, y)] = Rgba([255, 99, 99, 0]);
        }
        let adjusted = Adjustments {
            denoise: 80,
            ..Default::default()
        }
        .render(&p);
        assert!((105..120).contains(&adjusted[(1, 1)][0]));
        assert_eq!(adjusted[(1, 1)][3], 200);
        for x in [3, 4] {
            assert_eq!(adjusted[(x, 1)], p[(x, 1)]);
        }
    }
    #[test]
    fn color_and_detail_controls_preserve_alpha_and_respect_edges() {
        let source = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(
                [
                    [110, 110, 110, 255],
                    [140, 140, 140, 225],
                    [0, 0, 0, 0],
                    [128, 128, 128, 128],
                ][x as usize],
            )
        });
        let sharp = Adjustments {
            sharpness: 100,
            ..Default::default()
        }
        .render(&source);
        assert_eq!(sharp[(1, 0)], Rgba([170, 170, 170, 225]));
        assert_eq!(sharp[(2, 0)], source[(2, 0)]);
        assert_eq!(sharp[(3, 0)], source[(3, 0)]);
        let tinted = Adjustments {
            tint: 50,
            ..Default::default()
        }
        .render(&source);
        assert!(tinted[(0, 0)][0] > tinted[(0, 0)][1]);
        assert_eq!(tinted[(0, 0)][0], tinted[(0, 0)][2]);
        let colors = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([145, 120, 120, 255])
            } else {
                Rgba([255, 0, 0, 255])
            }
        });
        let vivid = Adjustments {
            vibrance: 100,
            ..Default::default()
        }
        .render(&colors);
        assert!(vivid[(0, 0)][0] > 145);
        assert_eq!(vivid[(1, 0)], colors[(1, 0)]);
        for (name, preset) in Adjustments::presets() {
            let adjusted = preset.render(&colors);
            assert_ne!(adjusted, colors, "{name}");
            if name == "Mono" {
                assert!(adjusted.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
            }
        }
    }

    #[test]
    fn adjustments_are_neutral_at_zero_and_preserve_transparency() {
        let gray = Rgba([96, 96, 96, 75]);
        let color = Rgba([180, 90, 50, 255]);
        let clear = Rgba([10, 20, 30, 0]);
        let pixels = RgbaImage::from_fn(3, 1, |x, _| [gray, color, clear][x as usize]);
        assert_eq!(Adjustments::default().render(&pixels), pixels);
        let sample = |settings: Adjustments| {
            let result = settings.render(&pixels);
            assert_eq!(result.get_pixel(0, 0)[3], 75);
            assert_eq!(*result.get_pixel(2, 0), clear);
            [*result.get_pixel(0, 0), *result.get_pixel(1, 0)]
        };
        let brighter = sample(Adjustments {
            brightness: 30,
            ..Default::default()
        });
        assert!(brighter[0][0] > gray[0]);
        let contrast = sample(Adjustments {
            contrast: 50,
            ..Default::default()
        });
        assert!(contrast[1][0] > color[0] && contrast[1][2] < color[2]);
        let warm = sample(Adjustments {
            warmth: 50,
            ..Default::default()
        });
        let cool = sample(Adjustments {
            warmth: -50,
            ..Default::default()
        });
        assert!(warm[0][0] > warm[0][2] && cool[0][0] < cool[0][2]);
        let grayscale = sample(Adjustments {
            saturation: -100,
            ..Default::default()
        });
        assert_eq!(grayscale[1][0], grayscale[1][1]);
        assert_eq!(grayscale[1][0], grayscale[1][2]);
    }

    #[test]
    fn shadows_and_highlights_adjust_separate_tonal_ranges() {
        let tones = [0, 64, 128, 192, 255];
        let pixels = RgbaImage::from_fn(5, 1, |x, _| {
            let v = tones[x as usize];
            Rgba([v, v, v, 180])
        });
        for strength in [-100, 100] {
            for (shadows, highlights, affected) in [(strength, 0, 1), (0, strength, 3)] {
                let result = Adjustments {
                    shadows,
                    highlights,
                    ..Default::default()
                }
                .render(&pixels);
                for (i, (before, after)) in pixels.pixels().zip(result.pixels()).enumerate() {
                    if i == affected {
                        assert_eq!(
                            (i32::from(after[0]) - i32::from(before[0])).signum(),
                            strength.signum()
                        );
                        assert_eq!(after[3], before[3]);
                    } else {
                        assert_eq!(before, after);
                    }
                }
            }
        }
    }

    #[test]
    fn auto_greyscale_balances_tones_and_ignores_outliers_and_transparency() {
        let gray = |v, a| Rgba([v, v, v, a]);
        for (start, direction) in [(25, 1), (160, -1)] {
            let pixels = RgbaImage::from_fn(301, 1, |x, _| match x {
                0 => gray(255, 255),
                1..=200 => gray(start + (x % 60) as u8, 255),
                _ => gray(0, 0),
            });
            let preset = Adjustments::auto_levels(&pixels).greyscale();
            assert_eq!(preset.saturation, -100);
            assert_eq!(preset.brightness.signum(), direction);
            assert!(preset.contrast > 0);
            let result = preset.render(&pixels);
            assert!(result.get_pixel(59, 0)[0] - result.get_pixel(60, 0)[0] > 59);
            assert_eq!(result.get_pixel(300, 0)[3], 0);
        }
        for alpha in [0, 255] {
            let preset =
                Adjustments::auto_levels(&RgbaImage::from_pixel(4, 4, gray(60, alpha))).greyscale();
            assert_eq!(
                preset,
                Adjustments {
                    saturation: -100,
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn palette_fits_the_minimum_window_in_every_layout_and_theme() {
        use crate::layout::Layout;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_pixel(180, 120, Rgba([180, 90, 10, 255])),
            format: "PNG".into(),
        });
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        viewer.original = Some(source);
        viewer.browser = false;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let mut app = eframe::Frame::_new_kittest();
        let mut frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| eframe::App::update(v, ctx, &mut app),
            )
        };
        for layout in [
            Layout::StudioDesk,
            Layout::Filmstrip,
            Layout::ContactSheet,
            Layout::ToolRail,
            Layout::FocusMode,
            Layout::FloatingControls,
        ] {
            viewer.layout = layout;
            theme::apply(&ctx, layout);
            for mode in [egui::Theme::Light, egui::Theme::Dark] {
                ctx.set_theme(mode);
                frame(&mut viewer, vec![]);
                viewer.start_light_color(&ctx);
                frame(&mut viewer, vec![]);
                frame(&mut viewer, vec![]);
                let out = frame(&mut viewer, vec![]);
                // The body scrolls at this height. The target and actions stay visible.
                let visible = |out: &egui::FullOutput, label: &str| {
                    let (rect, clip) = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.job.text == label => {
                                Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} in {layout:?} {mode:?}"));
                    assert!(
                        screen.contains_rect(rect) && clip.expand(1.).contains_rect(rect),
                        "{layout:?} {mode:?} {label} {rect:?} clipped by {clip:?}"
                    );
                    rect.center()
                };
                for label in [
                    "Light & Color",
                    "Compare",
                    "Auto Enhance",
                    "Auto Greyscale",
                    "Apply",
                    "Cancel",
                ] {
                    visible(&out, label);
                }
                let palette = viewer.color_session().unwrap();
                assert!(!palette.histogram_open);
                assert!(!palette.panel.contains(visible(&out, "Apply")));
                let check_header = |out: &egui::FullOutput, panel: Rect, expected: &str| {
                    let title = visible(out, "Light & Color");
                    let apply = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t)
                                if panel.contains(t.pos) && t.galley.text() == "Apply" =>
                            {
                                let rect = Rect::from_min_size(t.pos, t.galley.size());
                                assert!(
                                    panel.contains_rect(rect)
                                        && s.clip_rect.expand(1.).contains_rect(rect)
                                );
                                Some(rect.center())
                            }
                            _ => None,
                        })
                        .expect("Apply in the settings header");
                    assert!(title.x < apply.x && apply.y < visible(out, "Compare").y);
                    let mut captions = out.shapes.iter().filter_map(|s| {
                        let Shape::Text(t) = &s.shape else {
                            return None;
                        };
                        let name = t.galley.job.text.as_str();
                        if !panel.contains(t.pos) || !matches!(name, "Full Image" | "Selected Area")
                        {
                            return None;
                        }
                        let rect = Rect::from_min_size(t.pos, t.galley.size());
                        assert!(
                            panel.contains_rect(rect) && s.clip_rect.expand(1.).contains_rect(rect)
                        );
                        assert!(rect.top() > title.y && rect.bottom() < visible(out, "Compare").y);
                        Some(name)
                    });
                    assert_eq!(captions.next(), Some(expected));
                    assert!(captions.next().is_none());
                    // The bottom area strip has its own Full Image entry.
                    // Within the palette neither target should be clickable.
                    for (_, node) in &out.platform_output.accesskit_update.as_ref().unwrap().nodes {
                        if matches!(node.label(), Some("Full Image" | "Selected Area"))
                            && let Some(b) = node.bounds()
                            && panel.contains(pos2(b.x0 as f32, b.y0 as f32))
                        {
                            assert!(!node.supports_action(egui::accesskit::Action::Click));
                        }
                    }
                };
                check_header(&out, palette.panel, "Full Image");
                let mut click = |v: &mut Viewer, out: &egui::FullOutput, label: &str| {
                    let pos = crate::crop::command_position(out, label)
                        .unwrap_or_else(|| visible(out, label));
                    frame(v, vec![Event::PointerMoved(pos)]);
                    for pressed in [true, false] {
                        frame(
                            v,
                            vec![Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            }],
                        );
                    }
                    frame(v, vec![]);
                    frame(v, vec![])
                };
                let expanded = click(&mut viewer, &out, "RGB histogram");
                assert!(viewer.color_session().unwrap().histogram_open);
                check_header(
                    &expanded,
                    viewer.color_session().unwrap().panel,
                    "Full Image",
                );
                let chooser = click(&mut viewer, &expanded, "Adjust");
                let selected = click(&mut viewer, &chooser, "Selected Area");
                assert!(!viewer.crop.as_ref().unwrap().selection.full_image());
                let local = click(&mut viewer, &selected, "Light & Color");
                assert!(viewer.color_session().unwrap().histogram_open);
                check_header(
                    &local,
                    viewer.color_session().unwrap().panel,
                    "Selected Area",
                );
                for label in ["Compare", "Apply", "Cancel"] {
                    visible(&expanded, label);
                    visible(&local, label);
                }
                let pos = pos2(35., 130.);
                for pressed in [true, false] {
                    frame(
                        &mut viewer,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                assert!(viewer.color_session().is_some());
                // Opening the histogram and changing target are both navigation.
                for pressed in [true, false] {
                    frame(
                        &mut viewer,
                        vec![Event::Key {
                            key: egui::Key::Escape,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                }
                assert!(viewer.color_session().is_none() && !viewer.editing_image);
            }
        }
    }

    #[test]
    fn live_comparison_cancel_and_full_resolution_apply_use_one_edit() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_fn(1350, 60, |x, _| Rgba([(x % 190) as u8, 80, 60, 200])),
            format: "PNG".into(),
        });
        viewer.original = Some(source.clone());
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        viewer.canvas.rotate_by(90.);
        viewer.canvas.set_zoom(2.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1080., 1010.));
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    v.show_crop(ctx);
                },
            )
        };
        let label = |out: &egui::FullOutput, name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == name => {
                        let center = t.pos + t.galley.size() * 0.5;
                        assert!(screen.contains(center), "{name} outside the window");
                        Some(center)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let track = |out: &egui::FullOutput, name: &str| {
            let pos = label(out, name);
            out.shapes
                .iter()
                .find_map(|s| {
                    let rect = match &s.shape {
                        Shape::Rect(r) if r.fill != ctx.style().visuals.window_fill => r.rect,
                        Shape::Mesh(m) if m.texture_id == TextureId::default() => m.calc_bounds(),
                        _ => return None,
                    };
                    (rect.width() > 150.
                        && rect.height() < 10.
                        && rect.center().y > pos.y
                        && rect.center().y < pos.y + 35.)
                        .then_some(rect)
                })
                .unwrap_or_else(|| panic!("missing {name} track"))
        };
        // Check the painted knob and the number next to its label, not just the recipe.
        let check_slider = |out: &egui::FullOutput, name: &str, value: i32| {
            let rail = track(out, name);
            let knob = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c)
                        if (c.center.y - rail.center().y).abs() < 0.5 && c.radius >= 5. =>
                    {
                        Some(c.center.x)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name} knob"));
            let min = match name {
                "Sharpness" | "Noise reduction" | "Film grain" => 0.,
                _ => -100.,
            };
            let x = egui::remap(value as f32, min..=100., rail.x_range());
            assert!(
                (knob - x).abs() < 1.,
                "{name} {value} expected {x}, got {knob}"
            );
            let row = label(out, name);
            let number = if value == 0 {
                "0".into()
            } else {
                format!("{value:+}")
            };
            let displayed = out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Text(t)
                    if t.galley.job.text == number
                        && t.pos.x > row.x
                        && (t.pos.y + t.galley.size().y * 0.5 - row.y).abs() < 3.)
            });
            assert!(displayed, "{name} should show {number}");
        };
        let marked_tabs = |out: &egui::FullOutput| {
            out.shapes.iter().filter(|s| {
                matches!(&s.shape, Shape::Circle(c) if c.radius == 2.4 && c.fill == ctx.style().visuals.selection.stroke.color)
            }).count()
        };
        let painted = |out: &egui::FullOutput, id: TextureId| -> bool {
            out.shapes.iter().any(|s|matches!(&s.shape, Shape::Mesh(m) if m.texture_id==id && m.calc_bounds().height() > 100.))
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |v: &mut Viewer, p| {
            frame(v, vec![Event::PointerMoved(p)]);
            frame(v, vec![button(p, true)]);
            frame(v, vec![button(p, false)]);
        };

        // Open and cancel a changed preview, then repeat and apply it.
        theme::apply(&ctx, crate::layout::Layout::FloatingControls);
        ctx.enable_accesskit();
        for apply in [false, true] {
            ctx.set_theme(if apply {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            viewer.start_light_color(&ctx);
            frame(&mut viewer, vec![]);
            let mut out = frame(&mut viewer, vec![]);
            let title = label(&out, "Light & Color");
            let dest = title + vec2(-90., 32.);
            frame(&mut viewer, vec![Event::PointerMoved(title)]);
            frame(&mut viewer, vec![button(title, true)]);
            frame(&mut viewer, vec![Event::PointerMoved(dest)]);
            frame(&mut viewer, vec![button(dest, false)]);
            out = frame(&mut viewer, vec![]);
            assert!(label(&out, "Light & Color").distance(dest) < 3.);
            let menu = |v: &mut Viewer, out: &egui::FullOutput, item: &str| {
                click(v, label(out, "…"));
                frame(v, vec![]);
                let opened = frame(v, vec![]);
                click(v, label(&opened, item));
                frame(v, vec![]);
            };
            if apply {
                // A copied recipe survives Cancel and a fresh session.
                assert_eq!(
                    viewer.color_session().unwrap().values,
                    Adjustments::default()
                );
                menu(&mut viewer, &out, "Paste adjustments");
                assert_eq!(
                    viewer.color_session().unwrap().values,
                    Adjustments::auto_levels(&source.pixels).greyscale()
                );
            }
            for (i, (name, expected)) in Adjustments::presets().into_iter().enumerate() {
                if i == 5 {
                    click(&mut viewer, label(&out, "›"));
                    out = frame(&mut viewer, vec![]);
                }
                click(&mut viewer, label(&out, name));
                assert_eq!(viewer.color_session().unwrap().values, expected);
                out = frame(&mut viewer, vec![]);
                let focus = match name {
                    "Portrait" | "Vintage" | "Dramatic" => "Exposure",
                    _ => "Warmth",
                };
                label(&out, focus);
                if focus != "Warmth" {
                    click(&mut viewer, label(&out, "Color"));
                    out = frame(&mut viewer, vec![]);
                }
                check_slider(&out, "Warmth", expected.warmth);
                check_slider(&out, "Tint", expected.tint);
                check_slider(&out, "Saturation", expected.saturation);
                check_slider(&out, "Vibrance", expected.vibrance);
                let count = match name {
                    "Natural" | "Landscape" | "Portrait" | "Vintage" => 3,
                    "Warm" | "Cool" => 1,
                    _ => 2,
                };
                assert_eq!(marked_tabs(&out), count, "{name}");
                click(&mut viewer, label(&out, "Detail"));
                out = frame(&mut viewer, vec![]);
                check_slider(&out, "Sharpness", expected.sharpness);
                check_slider(&out, "Clarity", expected.clarity);
                check_slider(&out, "Dehaze", expected.dehaze);
                check_slider(&out, "Vignette", expected.vignette);
                check_slider(&out, "Noise reduction", expected.denoise);
                click(&mut viewer, label(&out, "Light"));
                out = frame(&mut viewer, vec![]);
                check_slider(&out, "Contrast", expected.contrast);
                check_slider(&out, "Brightness", expected.brightness);
                check_slider(&out, "Shadows", expected.shadows);
                check_slider(&out, "Highlights", expected.highlights);
                check_slider(&out, "Exposure", expected.exposure);
                check_slider(&out, "Whites", expected.whites);
                check_slider(&out, "Blacks", expected.blacks);
            }
            click(&mut viewer, label(&out, "‹"));
            out = frame(&mut viewer, vec![]);
            click(
                &mut viewer,
                crate::crop::command_position(&out, "Reset").unwrap(),
            );
            out = frame(&mut viewer, vec![]);
            assert_eq!(marked_tabs(&out), 0);
            assert_eq!(
                viewer.color_session().unwrap().values,
                Adjustments::default()
            );
            for (tab, sliders) in [
                (
                    "Light",
                    &["Brightness", "Contrast", "Shadows", "Highlights"][..],
                ),
                ("Color", &["Warmth", "Tint", "Saturation", "Vibrance"][..]),
                ("Detail", &["Sharpness"][..]),
            ] {
                click(&mut viewer, label(&out, tab));
                out = frame(&mut viewer, vec![]);
                for name in sliders {
                    let rail = track(&out, name);
                    let old = viewer.color_session().unwrap().values;
                    click(
                        &mut viewer,
                        pos2(rail.left() + rail.width() * 0.7, rail.center().y),
                    );
                    assert_ne!(viewer.color_session().unwrap().values, old, "{name}");
                }
            }
            click(&mut viewer, label(&out, "Light"));
            out = frame(&mut viewer, vec![]);
            let start = Instant::now();
            while viewer.color_session().unwrap().levels.is_none() {
                frame(&mut viewer, vec![]);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            assert_eq!(
                viewer.color_session().unwrap().thumbnails.len(),
                Adjustments::presets().len() + Adjustments::filter_choices().count()
            );
            let levels = Adjustments::auto_levels(&source.pixels);
            let (button_name, preset) = if apply {
                ("Auto Enhance", levels.enhance(&source.pixels))
            } else {
                ("Auto Greyscale", levels.greyscale())
            };
            if apply {
                click(&mut viewer, label(&out, "Color"));
            }
            click(&mut viewer, label(&out, button_name));
            assert_eq!(viewer.color_session().unwrap().values, preset);
            out = frame(&mut viewer, vec![]);
            if !apply {
                check_slider(&out, "Saturation", -100);
                click(&mut viewer, label(&out, "Light"));
                out = frame(&mut viewer, vec![]);
            }
            check_slider(&out, "Brightness", preset.brightness);
            check_slider(&out, "Contrast", preset.contrast);
            let start = Instant::now();
            let adjusted = loop {
                let out = frame(&mut viewer, vec![]);
                if let Some(texture) = viewer.crop.as_ref().unwrap().selection.color_texture() {
                    assert!(painted(&out, texture));
                    break texture;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            };
            let compare = label(&out, "Compare");
            frame(&mut viewer, vec![Event::PointerMoved(compare)]);
            let held = frame(&mut viewer, vec![button(compare, true)]);
            assert!(painted(&held, viewer.picture.as_ref().unwrap().1.id()));
            assert!(!painted(&held, adjusted));
            label(&held, "Original");
            let released = frame(&mut viewer, vec![button(compare, false)]);
            assert!(painted(
                &released,
                viewer
                    .crop
                    .as_ref()
                    .unwrap()
                    .selection
                    .color_texture()
                    .unwrap()
            ));
            assert!(!viewer.edit_history.can_undo());
            assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));

            if !apply {
                menu(&mut viewer, &out, "Copy adjustments");
                assert_eq!(viewer.copied_adjustments, Some(preset));
            }
            let expected =
                preset.render(&crate::canvas::oriented_pixels(&source.pixels, 90.).unwrap());
            if apply {
                click(&mut viewer, label(&out, "Apply"));
            } else {
                frame(
                    &mut viewer,
                    vec![Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
            if !apply {
                assert!(viewer.confirming_preview());
                let prompt = frame(&mut viewer, vec![]);
                click(&mut viewer, label(&prompt, "Discard"));
                assert!(viewer.color_session().is_none());
                assert!(!viewer.edit_history.can_undo());
                continue;
            }
            let start = Instant::now();
            while viewer.editing_image {
                viewer.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
            assert_eq!(viewer.canvas.angle, 0.);
            assert_eq!(viewer.canvas.zoom_ratio(), 2.);
            viewer.step_edit_history(false);
            assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));
            assert!(!viewer.edit_history.can_undo());
            viewer.step_edit_history(true);
            assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
        }
    }
}
