//! Movable adjustments share immutable source and preview buffers. The preview and final render sample the same
//! oriented effect, so moving a selection never changes the pixel grid.
#[path = "area_adjustments.rs"]
mod adjustments;
#[path = "area_shape.rs"]
mod area_shape;
#[path = "area_creative.rs"]
mod creative;
#[path = "area_emoji.rs"]
mod emoji;
#[path = "healing.rs"]
mod healing;
#[path = "area_stamp.rs"]
mod stamp;
use area_shape::{Coverage, Placement, blend};
pub(crate) use area_shape::{MaskEdit, Shape};
pub(crate) use stamp::StampPreview;

use super::{
    collage::text::Lettering,
    light_color::{Adjustments, detail, luminance, shadow_highlight_shift},
    panel_ui::{ActionButton, Glyph},
};
use crate::{canvas, i18n::tr, theme};
use eframe::egui::{self, Color32, Rect, TextureOptions};
use image::{Rgba, RgbaImage, imageops};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Mode {
    Select,
    Transparent,
    Pop,
    Spotlight,
    Stamp,
    Heal,
    Blur,
    Pixelate,
    Light,
    Color,
    Paste,
    Emoji,
    Text,
    Svg,
    Watermark,
    Replace,
    Mono,
    Sharpen,
    Fill,
    Hsl,
    Balance,
    Grade,
    Dust,
    Smooth,
    Motion,
    RedEye,
    Duotone,
    Invert,
    DodgeBurn,
    Noise,
}

pub(super) const TOOLS: [(Mode, Glyph, &str); 29] = [
    (Mode::Color, Glyph::Color, "Light & Color"),
    (Mode::Blur, Glyph::Blur, "Blur"),
    (Mode::Pixelate, Glyph::Pixelate, "Pixelate"),
    (Mode::Light, Glyph::Light, "Shadows & Highlights"),
    (Mode::Paste, Glyph::Paste, "Paste Image"),
    (Mode::Emoji, Glyph::Smile, "Emoji"),
    (Mode::Text, Glyph::Text, "Add Text"),
    (Mode::Svg, Glyph::Vector, "SVG"),
    (Mode::Watermark, Glyph::Watermark, "Watermark"),
    (Mode::Replace, Glyph::ReplaceColor, "Replace Color"),
    (Mode::Mono, Glyph::Greyscale, "Black & White"),
    (Mode::Sharpen, Glyph::Detail, "Sharpen"),
    (Mode::Fill, Glyph::Fill, "Solid Fill"),
    (Mode::Heal, Glyph::Heal, "Healing Brush"),
    (Mode::Stamp, Glyph::Stamp, "Clone Stamp"),
    (Mode::Pop, Glyph::ColorPop, "Color Pop"),
    (Mode::Spotlight, Glyph::Spotlight, "Spotlight"),
    (Mode::Transparent, Glyph::Transparency, "Make Transparent"),
    (Mode::Hsl, Glyph::Color, "Selective Color"),
    (Mode::Balance, Glyph::ReplaceColor, "White Balance"),
    (Mode::Grade, Glyph::ColorPop, "Color Grading"),
    (Mode::Dust, Glyph::Enhance, "Dust & Scratches"),
    (Mode::Smooth, Glyph::Smile, "Skin Smoothing"),
    (Mode::Motion, Glyph::Blur, "Motion Blur"),
    (Mode::RedEye, Glyph::Eye, "Red-eye Correction"),
    (Mode::Duotone, Glyph::Greyscale, "Duotone"),
    (Mode::Invert, Glyph::Swap, "Negative"),
    (Mode::DodgeBurn, Glyph::Light, "Dodge & Burn"),
    (Mode::Noise, Glyph::Detail, "Noise reduction"),
];
impl Mode {
    pub(crate) fn tool(self) -> (Glyph, &'static str) {
        TOOLS
            .iter()
            .find(|(mode, _, _)| *mode == self)
            .map(|(_, icon, label)| (*icon, *label))
            .unwrap_or((Glyph::NewSelection, "Selection"))
    }

    pub(crate) fn insert(self) -> bool {
        matches!(
            self,
            Self::Paste | Self::Emoji | Self::Text | Self::Svg | Self::Watermark
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Settings {
    #[serde(default)]
    disabled: bool,
    mode: Mode,
    strength: i32,
    #[serde(
        default,
        alias = "local",
        deserialize_with = "read_color",
        skip_serializing_if = "neutral_color"
    )]
    color: Adjustments,
    opacity: i32,
    shadows: i32,
    highlights: i32,
    from: Option<[u8; 3]>,
    target: [u8; 3],
    fill: [u8; 3],
    tolerance: i32,
    #[serde(default, skip_serializing_if = "creative::Details::neutral")]
    detail: creative::Details,
    #[serde(default, skip_serializing_if = "creative::Range::off")]
    range: creative::Range,
}

fn neutral_color(values: &Adjustments) -> bool {
    *values == Adjustments::default()
}

// Versions through 4.3 stored five numbers under "local". Accept that layout
// in editable photos, recovery files, and named selection presets alike.
fn read_color<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Adjustments, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Color {
        Legacy(Vec<i32>),
        Recipe(Adjustments),
    }
    match <Color as serde::Deserialize>::deserialize(source)? {
        Color::Legacy(sliders) => sliders
            .try_into()
            .map(Adjustments::local)
            .map_err(|_| serde::de::Error::custom("Expected five local adjustments")),
        Color::Recipe(values) => Ok(values),
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            disabled: false,
            mode: Mode::Blur,
            strength: 50,
            color: Adjustments::default(),
            opacity: 100,
            shadows: 0,
            highlights: 0,
            from: None,
            target: [54, 126, 228],
            fill: [20, 25, 33],
            tolerance: 15,
            detail: Default::default(),
            range: Default::default(),
        }
    }
}

const SOFT_EDGE: f32 = 0.2;

impl Settings {
    fn weight(self, alpha: u8) -> u8 {
        ((alpha as i32 * self.opacity + 50) / 100) as u8
    }
    fn tone(self, pixel: &mut Rgba<u8>, weight: f32) {
        let [r, g, b, a] = pixel.0;
        if a != 0 {
            let luma = luminance([r, g, b].map(f32::from));
            let shift = weight * shadow_highlight_shift(luma / 255., self.shadows, self.highlights);
            for c in &mut pixel.0[..3] {
                *c = (f32::from(*c) + shift).round() as u8;
            }
        }
    }

    fn adjust(self, pixel: &mut Rgba<u8>, detail: f32) {
        let [r, g, b, alpha] = pixel.0;
        let [red, green, blue] = self.fill;
        if self.mode == Mode::Fill {
            *pixel = Rgba([red, green, blue, 255]);
            return;
        }
        if alpha == 0 {
            return;
        }
        let rgb = [r, g, b].map(f32::from);
        let luma = luminance(rgb);
        let result = match self.mode {
            Mode::Mono => [luma; 3],
            Mode::Sharpen => rgb.map(|v| v + detail * self.strength as f32 / 50.),
            Mode::Replace => {
                let Some(from) = self.from else { return };
                let base = from.map(f32::from);
                let distance = (0..3)
                    .map(|i| (rgb[i] - base[i]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                let limit = self.tolerance as f32 * 2.55 * 3_f32.sqrt();
                if distance > limit {
                    return;
                }
                // Soften the outer fifth of the tolerance range and preserve relative brightness.
                let mix = if limit == 0. {
                    1.
                } else {
                    ((1. - distance / limit) * 5.).clamp(0., 1.)
                };
                let shift = luma - luminance(base);
                std::array::from_fn(|i| rgb[i] + mix * (f32::from(self.target[i]) + shift - rgb[i]))
            }
            _ => return,
        };
        pixel.0[..3].copy_from_slice(&result.map(|v| v.round() as u8));
    }

    fn sharpen_detail(source: &RgbaImage, x: u32, y: u32) -> f32 {
        let [r, g, b, _] = source[(x, y)].0;
        detail(source, x, y, luminance([r, g, b].map(f32::from)))
    }

    fn render(self, source: &RgbaImage) -> RgbaImage {
        let strength = (self.strength as f32 / 100.).powi(2);
        let span = source.width().max(source.height()) as f32;
        match self.mode {
            Mode::Select
            | Mode::Heal
            | Mode::Stamp
            | Mode::Transparent
            | Mode::Pop
            | Mode::Spotlight => RgbaImage::new(1, 1),
            Mode::Blur => imageops::fast_blur(source, 1. + span * 0.042 * strength),
            Mode::Pixelate => {
                let block = 2. + span * 0.12 * strength;
                let count = |n| (n as f32 / block).round().max(1.) as u32;
                imageops::thumbnail(source, count(source.width()), count(source.height()))
            }
            Mode::Paste | Mode::Emoji | Mode::Text | Mode::Svg | Mode::Watermark => {
                RgbaImage::new(1, 1)
            }
            Mode::Mono | Mode::Replace | Mode::Sharpen | Mode::Fill => {
                RgbaImage::from_fn(source.width(), source.height(), |x, y| {
                    let mut pixel = source[(x, y)];
                    let d = if self.mode == Mode::Sharpen {
                        Self::sharpen_detail(source, x, y)
                    } else {
                        0.
                    };
                    self.adjust(&mut pixel, d);
                    pixel
                })
            }
            // The composition renderer must see the current selection and
            // stack input for spatial effects, even for a single Color step.
            Mode::Color
            | Mode::Hsl
            | Mode::Grade
            | Mode::Balance
            | Mode::Smooth
            | Mode::Dust
            | Mode::RedEye
            | Mode::Motion
            | Mode::Duotone
            | Mode::Invert
            | Mode::DodgeBurn
            | Mode::Noise => RgbaImage::new(1, 1),
            Mode::Light => {
                let mut result = source.clone();
                for pixel in result.pixels_mut() {
                    self.tone(pixel, 1.);
                }
                result
            }
        }
    }

    fn texture(self, ctx: &egui::Context, pixels: &RgbaImage) -> egui::TextureHandle {
        ctx.load_texture(
            "area effect",
            egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width() as usize, pixels.height() as usize],
                pixels.as_raw(),
            ),
            if self.mode == Mode::Pixelate {
                TextureOptions::NEAREST
            } else {
                TextureOptions::LINEAR
            },
        )
    }
}

#[derive(Clone)]
struct PastedImage {
    ink: bool,
    pixels: Arc<RgbaImage>,
    crop: Rect,
    angle: f32,
    texture: egui::TextureHandle,
    opacity: i32,
}

impl PartialEq for PastedImage {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
            && self.ink == other.ink
            && self.crop == other.crop
            && self.angle == other.angle
            && self.opacity == other.opacity
    }
}

#[derive(Clone, Default, PartialEq)]
struct Watermark {
    logo: bool,
    tiled: bool,
    label: Lettering,
    text: Option<PastedImage>,
    image: Option<PastedImage>,
}

impl Watermark {
    fn current(&self) -> Option<&PastedImage> {
        if self.logo {
            self.image.as_ref()
        } else {
            self.text.as_ref()
        }
    }
    fn current_mut(&mut self) -> Option<&mut PastedImage> {
        if self.logo {
            self.image.as_mut()
        } else {
            self.text.as_mut()
        }
    }
    fn set(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        let mut next = RegionEffect::replace_overlay(ctx, pixels, self.current());
        if self.current().is_none() {
            next.opacity = 30;
        }
        if self.logo {
            self.image = Some(next);
        } else {
            self.text = Some(next);
        }
    }
    fn position(&self, canvas: Rect, anchor: egui::Vec2) -> Rect {
        if self.tiled {
            return canvas;
        }
        let size = canvas.size() * egui::vec2(0.28, 0.16);
        let margin = canvas.size() * 0.025;
        Rect::from_min_size(
            canvas.min + margin + (canvas.size() - size - margin * 2.) * anchor,
            size,
        )
    }
}

fn mark_coverage(coverage: &mut image::GrayImage, x: u32, y: u32, amount: u8) {
    let old = &mut coverage[(x, y)][0];
    *old = (255 - ((255 - u32::from(*old)) * (255 - u32::from(amount)) + 127) / 255) as u8;
}

impl PastedImage {
    fn tiles(&self, rect: Rect) -> impl Iterator<Item = Rect> {
        let cell = rect.size() / 3.;
        let extent = self.extent();
        let size = extent * (cell / extent).min_elem() * 0.78;
        (0..9).map(move |index| {
            let at = egui::vec2((index % 3) as f32 + 0.5, (index / 3) as f32 + 0.5);
            Rect::from_center_size(rect.min + cell * at, size)
        })
    }

    fn dimensions(&self) -> egui::Vec2 {
        egui::vec2(self.pixels.width() as f32, self.pixels.height() as f32)
    }

    fn extent(&self) -> egui::Vec2 {
        let size = self.crop.size() * self.dimensions();
        let (sin, cos) = self.angle.to_radians().sin_cos();
        size * cos.abs() + egui::vec2(size.y, size.x) * sin.abs()
    }

    fn paint(&self, painter: &egui::Painter, selection: Rect) {
        let mut mesh = egui::Mesh::with_texture(self.texture.id());
        let size = self.crop.size() * self.dimensions();
        mesh.add_rect_with_uv(
            Rect::from_center_size(egui::Pos2::ZERO, size),
            self.crop,
            Color32::WHITE.gamma_multiply(self.opacity as f32 / 100.),
        );
        let rotation = egui::emath::Rot2::from_angle(self.angle.to_radians());
        let scale = (selection.size() / self.extent()).min_elem();
        for vertex in &mut mesh.vertices {
            vertex.pos = selection.center() + (rotation * vertex.pos.to_vec2()) * scale;
        }
        painter.add(mesh);
    }

    fn composite(
        &self,
        image: &mut RgbaImage,
        origin: [u32; 2],
        frame: &Placement,
        mask: &Coverage,
        tiled: bool,
        mut coverage: Option<&mut image::GrayImage>,
    ) {
        // Undo the frame turn and then the independent item turn before
        // sampling once from the original, including after crop and resize.
        let [x, y] = origin;
        let [_, _, w, h] = frame.bounds;
        let size = self.dimensions();
        let origin = (self.crop.min.to_vec2() * size).round();
        let span = (self.crop.size() * size).round().max(egui::Vec2::splat(1.));
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        let (sw, sh) = (f64::from(span.x), f64::from(span.y));
        let cell = if tiled { frame.size / 3. } else { frame.size };
        let extent = self.extent();
        let mut scale = extent / cell;
        if tiled || self.angle != 0. {
            scale = egui::Vec2::splat(scale.max_elem() / if tiled { 0.78 } else { 1. });
        }
        for row in 0..h {
            for col in 0..w {
                let weight = mask.at(col, row);
                if weight == 0 {
                    continue;
                }
                let mut local = frame.local(col, row);
                if tiled {
                    local -= (local / cell).round() * cell;
                }
                let cx = f64::from(local.x) * f64::from(scale.x);
                let cy = f64::from(local.y) * f64::from(scale.y);
                let u = cx * cos + cy * sin + sw * 0.5;
                let v = cy * cos - cx * sin + sh * 0.5;
                if u < 0. || u >= sw || v < 0. || v >= sh {
                    continue;
                }
                let sx = f64::from(origin.x) + (u - 0.5).clamp(0., sw - 1.);
                let sy = f64::from(origin.y) + (v - 0.5).clamp(0., sh - 1.);
                // Interpolate premultiplied color, then attenuate the original alpha.
                let sample = canvas::sample(&self.pixels, sx, sy);
                let alpha = (u32::from(sample[3]) * self.opacity as u32 * u32::from(weight)
                    + 12750)
                    / 25500;
                if alpha == 0 {
                    continue;
                }
                if let Some(c) = coverage.as_deref_mut() {
                    mark_coverage(c, x + col, y + row, alpha as u8);
                }
                // Round source-over once, keeping opaque destinations fully opaque.
                let dst = &mut image[(x + col, y + row)];
                let front = alpha * 255;
                let back = u32::from(dst[3]) * (255 - alpha);
                let total = front + back;
                for channel in 0..3 {
                    let mixed = u32::from(sample[channel]) * front + u32::from(dst[channel]) * back;
                    dst[channel] = ((mixed + total / 2) / total) as u8;
                }
                dst[3] = ((total + 127) / 255) as u8;
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Input {
    pub(crate) mask: area_shape::MaskEdit,
    feather: u8,
    rotation: f32,
    shape: Shape,
    tiled: bool,
    rect: Rect,
    texture: egui::TextureId,
    overlay: Option<(Rect, f32, i32)>,
}

#[derive(Clone)]
pub(crate) struct RegionEffect {
    pub(crate) mask: area_shape::MaskEdit,
    pub(crate) feather: u8,
    pub(crate) rotation: f32,
    item_only: bool,
    pub(crate) shape: Shape,
    clipped: Option<(Input, egui::TextureHandle, Rect)>,
    inputs: Vec<Input>,
    brush: healing::Brush,
    stamp: stamp::Stamp,
    stack: adjustments::Stack,
    watermark: Watermark,
    source: Arc<RgbaImage>,
    settings: Settings,
    filtered: Arc<RgbaImage>,
    paste: Option<PastedImage>,
    label: Lettering,
    text: Option<PastedImage>,
    markup: String,
    svg: Option<PastedImage>,
    sticker: Option<(usize, PastedImage)>,
    picking: bool,
    sampling_range: bool,
    paste_error: Option<String>,
    texture: egui::TextureHandle,
}

// Stable edit parameters only. Texture handles, tooltips and caches are transient.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedEffect {
    #[serde(default)]
    pub(crate) mask: area_shape::MaskEdit,
    #[serde(default)]
    stack: adjustments::Stack,
    #[serde(default)]
    stamp: stamp::Stamp,
    settings: Settings,
    shape: Shape,
    feather: u8,
    rotation: f32,
    item_only: bool,
    brush: healing::Brush,
    label: Lettering,
    markup: String,
    emoji: Option<usize>,
    watermark: (bool, bool, Lettering),
    overlay: Option<(Rect, f32, i32, bool)>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Effects(Settings, adjustments::Stack, u8, Option<i16>);
impl Effects {
    pub(crate) fn valid(&self) -> bool {
        self.1.valid(self.0)
            && self.2 <= 100
            && self.3.is_none_or(|v| (-180..=180).contains(&v))
            && std::iter::once(&self.0)
                .chain(&self.1.others)
                .all(|s| s.mode.stackable() && s.mode != Mode::Stamp)
    }
}

impl RegionEffect {
    pub(crate) fn accepts_effects(&self) -> bool {
        self.steps().all(|s| {
            !s.mode.insert() && !matches!(s.mode, Mode::Stamp | Mode::Heal | Mode::DodgeBurn)
        })
    }
    pub(crate) fn effects(&self) -> Option<Effects> {
        (self.accepts_effects() && self.mode() != Mode::Select).then(|| {
            Effects(
                self.settings,
                self.stack.clone(),
                self.feather,
                self.mask.gradient,
            )
        })
    }
    pub(crate) fn paste_effects(&mut self, ctx: &egui::Context, effects: &Effects) {
        if self.accepts_effects() {
            self.stack = effects.1.clone();
            self.feather = effects.2;
            self.mask.gradient = effects.3;
            self.rebuild(ctx, effects.0);
        }
    }

    pub(crate) fn save_effect(&self) -> (SavedEffect, Option<Arc<RgbaImage>>) {
        let overlay = self.overlay();
        (
            SavedEffect {
                mask: self.mask.clone(),
                stack: self.stack.clone(),
                stamp: self.stamp.clone(),
                settings: self.settings,
                shape: self.shape.clone(),
                feather: self.feather,
                rotation: self.rotation,
                item_only: self.item_only,
                brush: self.brush.clone(),
                label: self.label.clone(),
                markup: self.markup.clone(),
                emoji: self.sticker.as_ref().map(|s| s.0),
                watermark: (
                    self.watermark.logo,
                    self.watermark.tiled,
                    self.watermark.label.clone(),
                ),
                overlay: overlay.map(|p| (p.crop, p.angle, p.opacity, p.ink)),
            },
            overlay.map(|p| p.pixels.clone()),
        )
    }

    pub(crate) fn restore_effect(
        &self,
        ctx: &egui::Context,
        record: SavedEffect,
        pixels: Option<RgbaImage>,
    ) -> Result<Self, String> {
        let invalid = "Invalid editable version";
        let mut e = self.fresh();
        let s = record.settings;
        if !record.stack.valid(s)
            || !record.stamp.valid()
            || record.feather > 100
            || !record.mask.valid()
            || !record.brush.valid()
            || (s.mode.brush() && !record.brush.consistent(s.mode == Mode::DodgeBurn))
            || record.overlay.is_some() != pixels.is_some()
            || record.shape.contours().iter().any(|ring| {
                ring.len() < 3
                    || ring
                        .iter()
                        .any(|p| !p.is_finite() || p.x.abs() > 2. || p.y.abs() > 2.)
            })
        {
            return Err(invalid.into());
        }
        e.feather = record.feather;
        e.mask = record.mask;
        e.rotation = record.rotation;
        e.item_only = record.item_only;
        e.shape = record.shape;
        e.brush = record.brush;
        e.stamp = record.stamp;
        e.stack = record.stack;
        e.label = record.label;
        e.markup = record.markup;
        (e.watermark.logo, e.watermark.tiled, e.watermark.label) = record.watermark;
        if let (Some((crop, angle, opacity, ink)), Some(img)) = (record.overlay, pixels) {
            if !crop.is_positive()
                || !Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)).contains_rect(crop)
                || !(0..=100).contains(&opacity)
            {
                return Err(invalid.into());
            }
            let mut p = Self::new_overlay(ctx, img);
            p.crop = crop;
            p.angle = angle;
            p.opacity = opacity;
            p.ink = ink;
            match s.mode {
                Mode::Watermark => {
                    if e.watermark.logo {
                        e.watermark.image = Some(p)
                    } else {
                        e.watermark.text = Some(p)
                    }
                }
                Mode::Paste => e.paste = Some(p),
                Mode::Text => e.text = Some(p),
                Mode::Svg => e.svg = Some(p),
                Mode::Emoji => {
                    e.sticker = Some((
                        record
                            .emoji
                            .filter(|&i| emoji::valid_index(i))
                            .ok_or(invalid)?,
                        p,
                    ))
                }
                _ => return Err(invalid.into()),
            }
        }
        e.change(ctx, s);
        e.stop_picking();
        Ok(e)
    }

    // Ignore rendering caches and picker state. Rebuilding
    // a preview (including one affected by an earlier area) isn't an edit.
    pub(crate) fn same_edit(&self, other: &Self) -> bool {
        self.steps().eq(other.steps()) && self.same_placement_and_content(other)
    }

    fn same_placement_and_content(&self, other: &Self) -> bool {
        self.stamp == other.stamp
            && self.feather == other.feather
            && self.mask == other.mask
            && self.rotation == other.rotation
            && self.item_only == other.item_only
            && self.shape == other.shape
            && self.brush.same_edit(&other.brush)
            && self.watermark == other.watermark
            && self.paste == other.paste
            && self.label == other.label
            && self.text == other.text
            && self.markup == other.markup
            && self.svg == other.svg
            && self.sticker == other.sticker
    }

    pub(crate) fn history_copy(&self) -> Self {
        let mut copy = self.clone();
        copy.clipped = None;
        copy.paste_error = None;
        copy.stop_picking();
        copy
    }

    // Each immutable bitmap has a matching texture. Count a shared pair once,
    // even when the same insert is moved many times or duplicated.
    pub(crate) fn history_bytes(
        &self,
        seen: &mut std::collections::HashSet<egui::TextureId>,
    ) -> usize {
        let mut bytes = self.markup.len()
            + self.mask.bytes()
            + self.stamp.bytes()
            + self.stack.others.len() * std::mem::size_of::<Settings>();
        if seen.insert(self.texture.id()) {
            bytes += self.texture.byte_size() + self.filtered.as_raw().len();
        }
        for image in [
            self.paste.as_ref(),
            self.text.as_ref(),
            self.svg.as_ref(),
            self.sticker.as_ref().map(|(_, image)| image),
            self.watermark.text.as_ref(),
            self.watermark.image.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if seen.insert(image.texture.id()) {
                bytes += image.texture.byte_size() + image.pixels.as_raw().len();
            }
        }
        bytes
    }

    pub(crate) fn new(
        ctx: &egui::Context,
        pixels: &RgbaImage,
        angle: f32,
        mode: Mode,
    ) -> Result<Self, String> {
        let small = super::scaled(pixels, pixels.width().max(pixels.height()).min(768));
        let source = canvas::oriented_pixels(&small, angle)?;
        let settings = Settings {
            mode,
            ..Default::default()
        };
        let filtered = settings.render(&source);
        let texture = settings.texture(ctx, &filtered);
        Ok(Self {
            mask: Default::default(),
            feather: 0,
            shape: Shape::Rectangle,
            rotation: 0.,
            item_only: false,
            clipped: None,
            inputs: Vec::new(),
            brush: healing::Brush::default(),
            stamp: Default::default(),
            stack: Default::default(),
            watermark: Watermark::default(),
            source: Arc::new(source),
            settings,
            filtered: Arc::new(filtered),
            paste: None,
            label: Lettering::default(),
            text: None,
            markup: String::new(),
            svg: None,
            sticker: None,
            picking: mode == Mode::Balance,
            sampling_range: false,
            paste_error: None,
            texture,
        })
    }

    pub(crate) fn sample_image(&self) -> &RgbaImage {
        &self.source
    }
    pub(crate) fn mode(&self) -> Mode {
        self.settings.mode
    }

    // Switching whole-image tools composes them instead of replacing a
    // previous adjustment. Keep the same behaviour for a local color recipe.
    pub(crate) fn choose_tool(&mut self, ctx: &egui::Context, mode: Mode, full: bool) {
        // Full-image brushes get their own area after this choice. Remember
        // the original target so reopening their settings cannot change it.
        if mode.brush() && mode != self.mode() {
            self.brush = Default::default();
            self.brush.confined = !full;
        }
        if mode == Mode::Color && (self.mode().stackable() || self.mode() == Mode::Select) {
            self.select_color(ctx);
        } else if (full || self.mode() == Mode::Color)
            && self.mode().stackable()
            && mode.stackable()
            && self.active()
            && !self.steps().any(|s| s.mode == mode)
        {
            self.add_step(ctx, mode);
        } else {
            self.quick_tool(ctx, mode);
        }
    }

    // Brushes and inserts cannot join an adjustment stack. Start a fresh
    // area over the original so those tools cannot erase previous edits.
    fn preserve_for_tool(&mut self, mode: Mode, full: bool) -> Option<Self> {
        if self.mode() == mode || (self.mode().stackable() && mode.stackable()) {
            return None;
        }
        // The full-image slot stays available even if the first action is a
        // brush stroke. Its locked geometry isn't suitable for local tools.
        if (full && !mode.stackable())
            || ((full || mode == Mode::Color || mode == Mode::DodgeBurn || self.healing())
                && self.active())
        {
            return Some(self.split_selection());
        }
        self.separate_stack()
    }

    pub(crate) fn quick_tool(&mut self, ctx: &egui::Context, mode: Mode) {
        self.stop_picking();
        if mode != self.mode() {
            if let Some(i) = self.stack.others.iter().position(|s| s.mode == mode) {
                self.select_step(ctx, i + usize::from(i >= self.stack.index));
                return;
            }
            if !self.stack.others.is_empty() && mode.stackable() {
                self.add_step(ctx, mode);
                return;
            }
            if !mode.stackable() {
                self.stack = Default::default();
            }
            if self.mode() == Mode::Stamp || !mode.stackable() {
                self.stamp = Default::default();
            }
        }
        self.change(
            ctx,
            Settings {
                mode,
                disabled: false,
                ..if mode != self.mode()
                    && (mode.creative() || self.mode().creative() || !self.settings.range.off())
                {
                    Settings::default()
                } else {
                    self.settings
                }
            },
        );
    }

    pub(crate) fn active(&self) -> bool {
        (!self.shape.empty() || self.unrestricted_healing())
            && self.steps().any(|s| self.enabled_step(s))
    }

    pub(crate) fn paste(&mut self, ctx: &egui::Context, result: Result<RgbaImage, String>) -> bool {
        let pixels = match result {
            Ok(pixels) => pixels,
            Err(error) => {
                self.paste_error = Some(error);
                return false;
            }
        };
        if self.settings.mode == Mode::Watermark && self.watermark.logo {
            self.watermark.set(ctx, pixels);
            self.paste_error = None;
            return true;
        }
        self.paste = Some(Self::new_overlay(ctx, pixels));
        self.stack = Default::default();
        self.stamp = Default::default();
        self.settings.range = Default::default();
        self.settings.mode = Mode::Paste;
        self.settings.disabled = false;
        self.picking = false;
        self.sampling_range = false;
        self.paste_error = None;
        true
    }

    pub(crate) fn set_ink(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        self.paste(ctx, Ok(pixels));
        if let Some(item) = &mut self.paste {
            item.ink = true;
        }
    }

    fn replace_overlay(
        ctx: &egui::Context,
        pixels: RgbaImage,
        previous: Option<&PastedImage>,
    ) -> PastedImage {
        let mut next = Self::new_overlay(ctx, pixels);
        if let Some(prev) = previous {
            next.angle = prev.angle;
            next.opacity = prev.opacity;
        }
        next
    }

    fn new_overlay(ctx: &egui::Context, pixels: RgbaImage) -> PastedImage {
        let preview;
        let display = if pixels.width().max(pixels.height()) > 1024 {
            preview = super::scaled(&pixels, 1024);
            &preview
        } else {
            &pixels
        };
        let texture = super::load_texture(ctx, "paste into area", display);
        PastedImage {
            ink: false,
            pixels: Arc::new(pixels),
            crop: Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            angle: 0.,
            texture,
            opacity: 100,
        }
    }

    fn overlay(&self) -> Option<&PastedImage> {
        match self.settings.mode {
            Mode::Paste => self.paste.as_ref(),
            Mode::Watermark => self.watermark.current(),
            Mode::Text => self.text.as_ref(),
            Mode::Svg => self.svg.as_ref(),
            Mode::Emoji => self.sticker.as_ref().map(|s| &s.1),
            _ => None,
        }
    }

    fn overlay_mut(&mut self) -> Option<&mut PastedImage> {
        match self.settings.mode {
            Mode::Paste => self.paste.as_mut(),
            Mode::Watermark => self.watermark.current_mut(),
            Mode::Text => self.text.as_mut(),
            Mode::Svg => self.svg.as_mut(),
            Mode::Emoji => self.sticker.as_mut().map(|s| &mut s.1),
            _ => None,
        }
    }

    pub(crate) fn rotating_item(&self) -> bool {
        self.item_only && self.overlay().is_some()
    }

    pub(crate) fn handle_angle(&self) -> f32 {
        self.overlay()
            .filter(|_| self.item_only)
            .map_or(self.rotation, |item| item.angle)
    }

    pub(crate) fn set_handle_angle(&mut self, angle: f32) {
        let angle = (angle + 180.).rem_euclid(360.) - 180.;
        if self.item_only
            && let Some(item) = self.overlay_mut()
        {
            item.angle = angle;
        } else {
            self.rotation = angle;
        }
    }

    fn input(&self, rect: Rect) -> Input {
        let overlay = self.overlay();
        Input {
            mask: self.mask.clone(),
            feather: self.feather,
            shape: self.shape.clone(),
            rotation: self.rotation,
            tiled: self.tiled(),
            rect,
            texture: overlay.map_or_else(|| self.texture.id(), |p| p.texture.id()),
            overlay: overlay.map(|p| (p.crop, p.angle, p.opacity)),
        }
    }

    fn coverage(&self, frame: &Placement) -> Coverage {
        self.shape
            .coverage(frame)
            .soften(frame, self.feather)
            .modulate(frame, &self.mask)
    }
    pub(crate) fn prepare_shape(&mut self, ctx: &egui::Context, rect: Rect) {
        if self.composite()
            || (self.mask.empty()
                && self.feather == 0
                && self.rotation == 0.
                && self.shape == Shape::Rectangle)
            || self.healing()
            || !self.active()
        {
            self.clipped = None;
            return;
        }
        let input = self.input(rect);
        if self
            .clipped
            .as_ref()
            .is_some_and(|(last, _, _)| *last == input)
        {
            return;
        }
        let size = [self.source.width(), self.source.height()];
        let Some(crate::crop::CropAction::Apply {
            x,
            y,
            width: w,
            height: h,
        }) = crate::crop::pixel_bounds(rect, size)
        else {
            return;
        };
        let frame = Placement::new([x, y, w, h], self.rotation, size);
        let [x, y, w, h] = frame.bounds;
        let mask = self.coverage(&frame);
        let mut pixels = RgbaImage::new(w, h);
        if let Some(paste) = self.overlay() {
            paste.composite(&mut pixels, [0, 0], &frame, &mask, self.tiled(), None);
        } else {
            for (i, j, pixel) in pixels.enumerate_pixels_mut() {
                let fx = (x + i) as u64 * 2 + 1;
                let fy = (y + j) as u64 * 2 + 1;
                let sx = (fx * u64::from(self.filtered.width()) / (2 * u64::from(size[0]))) as u32;
                let sy = (fy * u64::from(self.filtered.height()) / (2 * u64::from(size[1]))) as u32;
                *pixel = self.filtered[(sx, sy)];
                let mut alpha = u32::from(mask.at(i, j));
                if self.settings.mode == Mode::Light {
                    alpha = (alpha as f32 * frame.feather(i, j)).round() as u32;
                }
                pixel[3] = ((u32::from(pixel[3]) * alpha + 127) / 255) as u8;
            }
        }
        let dims = egui::vec2(size[0] as f32, size[1] as f32);
        let dst = Rect::from_min_size(
            (egui::vec2(x as f32, y as f32) / dims).to_pos2(),
            egui::vec2(w as f32, h as f32) / dims,
        );
        self.clipped = Some((input, self.settings.texture(ctx, &pixels), dst));
    }

    // When an adjustment covers an earlier insert, filter the composite, not
    // the original pixels underneath. Cache it across idle frames and moves.
    pub(crate) fn prepare<'a>(
        &mut self,
        ctx: &egui::Context,
        prior: impl Iterator<Item = (Rect, &'a Self)>,
    ) {
        if self.composite()
            || !self.active()
            || self.settings.mode.insert()
            || self.settings.mode == Mode::Fill
        {
            return;
        }
        let prior: Vec<_> = prior.collect();
        let inputs: Vec<_> = prior
            .iter()
            .map(|(rect, effect)| effect.input(*rect))
            .collect();
        if self.inputs == inputs && !(self.healing() && self.brush.dirty) {
            return;
        }
        self.inputs = inputs;
        let mut source = self.source.clone();
        for (rect, effect) in prior {
            let size = [source.width(), source.height()];
            if let Some(crate::crop::CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = crate::crop::pixel_bounds(rect, size)
            {
                effect.apply(Arc::make_mut(&mut source), x, y, width, height);
            }
        }
        self.filtered = if self.healing() {
            let mut preview = (*source).clone();
            self.brush.apply(&mut preview);
            for (pixel, original) in preview.pixels_mut().zip(source.pixels()) {
                if pixel == original {
                    *pixel = Rgba([0; 4]);
                }
            }
            self.brush.dirty = false;
            Arc::new(preview)
        } else {
            Arc::new(self.settings.render(&source))
        };
        self.texture = self.settings.texture(ctx, &self.filtered);
    }

    pub(crate) fn description(&self) -> (Glyph, String) {
        if self.shape.empty() && !self.unrestricted_healing() {
            return (Glyph::NewSelection, tr("Empty selection").to_owned());
        }
        if self.settings.mode == Mode::Paste && self.paste.as_ref().is_some_and(|p| p.ink) {
            return (Glyph::Rename, tr("Draw").to_owned());
        }
        if self.settings.mode == Mode::Text && self.label.visible() {
            return (
                Glyph::Text,
                self.label
                    .words
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        if let Some((entry, _)) = &self.sticker
            && self.settings.mode == Mode::Emoji
        {
            return (Glyph::Smile, emoji::description(*entry).to_owned());
        }
        let (icon, label) = self.mode().tool();
        if self.stack.others.is_empty() {
            (icon, tr(label).to_owned())
        } else {
            (icon, format!("{} +{}", tr(label), self.stack.others.len()))
        }
    }

    pub(crate) fn fresh(&self) -> Self {
        let mut fresh = self.clone();
        fresh.settings = Settings {
            mode: Mode::Select,
            ..Default::default()
        };
        fresh.brush = healing::Brush::default();
        fresh.stamp = Default::default();
        fresh.stack = Default::default();
        fresh.inputs.clear();
        fresh.feather = 0;
        fresh.mask = Default::default();
        fresh.shape = Shape::Rectangle;
        fresh.rotation = 0.;
        fresh.item_only = false;
        fresh.clipped = None;
        fresh.stop_picking();
        fresh.paste = None;
        fresh.sticker = None;
        fresh.label = Lettering::default();
        fresh.watermark = Watermark::default();
        fresh.text = None;
        fresh.svg = None;
        fresh.markup.clear();
        fresh.paste_error = None;
        fresh
    }

    pub(crate) fn healing(&self) -> bool {
        self.settings.mode.brush()
    }
    pub(crate) fn unrestricted_healing(&self) -> bool {
        self.healing() && !self.brush.confined
    }
    pub(crate) fn brush_radius(&self) -> f32 {
        self.brush.radius()
    }
    pub(crate) fn bind_healing(&mut self, rect: Rect) {
        self.brush.bind_existing(rect, self.rotation);
    }
    pub(crate) fn stroke_at(&mut self, point: egui::Pos2, start: bool, rect: Rect) {
        let frame = self.brush.confined.then_some((rect, self.rotation));
        let burn = (self.mode() == Mode::DodgeBurn).then_some(self.settings.detail.burn);
        self.brush.dab(point, start, frame, burn);
    }
    #[cfg(test)]
    pub(crate) fn stroke(&mut self, point: egui::Pos2, start: bool) {
        self.brush.dab(point, start, None, None);
    }
    pub(crate) fn picking(&self) -> bool {
        self.picking
    }

    pub(crate) fn stop_picking(&mut self) {
        self.picking = false;
        self.sampling_range = false;
    }

    pub(crate) fn pick(&mut self, ctx: &egui::Context, color: [u8; 3]) {
        let mut next = self.settings;
        if self.sampling_range {
            next.range.sample = Some(color);
        } else {
            next.from = Some(color);
        }
        self.stop_picking();
        self.change(ctx, next);
    }

    // Save only visible parts of the insert. A crop may be hiding private
    // material elsewhere in a pasted screenshot. Never copy the base photo.
    fn sticker_pixels(&self) -> RgbaImage {
        let overlay = self.overlay().expect("visible sticker");
        let size = overlay.crop.size() * overlay.dimensions();
        let scale = (384. / size.max_elem()).min(1.);
        let [w, h] = [size.x, size.y].map(|v| (v * scale).round().max(1.) as u32);
        let mut pixels = RgbaImage::new(w, h);
        let frame = Placement::new([0, 0, w, h], 0., [w, h]);
        let mask = self.coverage(&frame);
        overlay.composite(&mut pixels, [0, 0], &frame, &mask, false, None);
        pixels
    }

    fn tiled(&self) -> bool {
        self.settings.mode == Mode::Watermark && self.watermark.tiled
    }

    pub(crate) fn has_insert(&self) -> bool {
        self.overlay().is_some()
    }

    pub(crate) fn paste_ratio(&self) -> Option<f32> {
        if self.tiled() {
            return None;
        }
        let item = self.overlay()?;
        let size = item.crop.size() * item.dimensions();
        Some(size.x / size.y)
    }

    pub(crate) fn crop_source(&self) -> Option<(egui::TextureId, [u32; 2], Rect)> {
        let paste = self.paste.as_ref()?;
        Some((
            paste.texture.id(),
            [paste.pixels.width(), paste.pixels.height()],
            paste.crop,
        ))
    }

    pub(crate) fn set_crop(&mut self, rect: Rect) {
        if let Some(paste) = &mut self.paste {
            paste.crop = rect;
        }
    }

    fn change(&mut self, ctx: &egui::Context, settings: Settings) {
        if settings != self.settings {
            self.rebuild(ctx, settings);
        }
    }

    fn rebuild(&mut self, ctx: &egui::Context, settings: Settings) {
        self.settings = settings;
        if self.healing() {
            self.brush.dirty = true;
        }
        self.inputs.clear();
        self.paste_error = None;
        self.sampling_range = false;
        self.picking =
            matches!(settings.mode, Mode::Replace | Mode::Balance) && settings.from.is_none();
        self.clipped = None;
        if settings.mode.insert() || self.composite() {
            return;
        }
        self.filtered = Arc::new(settings.render(&self.source));
        self.texture = settings.texture(ctx, &self.filtered);
    }

    pub(crate) fn reset(&mut self, ctx: &egui::Context) {
        self.stack = Default::default();
        self.stamp = Default::default();
        self.feather = 0;
        self.mask = Default::default();
        self.rotation = 0.;
        self.item_only = false;
        if self.healing() {
            let confined = self.brush.confined;
            self.brush = healing::Brush::default();
            self.brush.confined = confined;
        }
        self.paste_error = None;
        self.picking = false;
        let watermark = self.settings.mode == Mode::Watermark;
        let overlay = self.overlay_mut();
        if let Some(paste) = overlay {
            paste.opacity = if watermark { 30 } else { 100 };
            paste.angle = 0.;
            paste.crop = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        }
        self.rebuild(
            ctx,
            Settings {
                mode: self.settings.mode,
                ..Default::default()
            },
        );
    }

    // Reset the active tool without moving, uncropping or unmasking its area.
    pub(crate) fn reset_tool(&mut self, ctx: &egui::Context) {
        let mut next = self.settings;
        let defaults = Settings::default();
        next.opacity = 100;
        next.range = Default::default();
        match self.mode() {
            Mode::Color => next.color = Adjustments::default(),
            Mode::Select => self.feather = 0,
            Mode::Mono | Mode::Pop | Mode::Transparent => {}
            Mode::Blur | Mode::Pixelate | Mode::Sharpen | Mode::Spotlight => {
                next.strength = defaults.strength
            }
            Mode::Light => {
                next.shadows = 0;
                next.highlights = 0;
            }
            Mode::Fill => next.fill = defaults.fill,
            Mode::Replace => {
                next.from = None;
                next.target = defaults.target;
                next.tolerance = defaults.tolerance;
            }
            Mode::Stamp => self.stamp.size = stamp::Stamp::default().size,
            Mode::Heal | Mode::DodgeBurn => {
                self.brush.size = healing::Brush::default().size;
                next.strength = defaults.strength;
                next.detail = Default::default();
            }
            mode if mode.creative() => next = Settings { mode, ..defaults },
            mode => {
                if let Some(overlay) = self.overlay_mut() {
                    overlay.opacity = if mode == Mode::Watermark { 30 } else { 100 };
                }
            }
        }
        self.change(ctx, next);
    }

    pub(crate) fn feather_control(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = ui.label(tr("Feather"));
            let width = (ui.available_width() - 68.).max(64.);
            let feather = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut self.feather, 0..=100).suffix("%"),
                width,
            )
            .labelled_by(label.id);
            if theme::repeat_click(ui, &feather) {
                self.feather = 0;
            }
        });
    }

    pub(crate) fn tool_menu(
        &mut self,
        ui: &mut egui::Ui,
        insert: bool,
        adding: bool,
        rect: &mut Rect,
        canvas: Rect,
        full: bool,
    ) -> (
        bool,
        Option<crate::crop::CropAction>,
        Option<Mode>,
        Option<Self>,
    ) {
        use crate::crop::CropAction;
        let mut preserved = None;
        let current = self.mode();
        let mut selected = None;
        let mut hover = None;
        let mut action = None;
        let mut show_settings = false;
        #[derive(Clone, Copy)]
        enum Entry {
            Tool(Mode),
            File,
            Stickers,
            Draw,
        }
        use Entry::*;
        let entries = if insert {
            vec![
                File,
                Tool(Mode::Paste),
                Tool(Mode::Text),
                Tool(Mode::Emoji),
                Tool(Mode::Watermark),
                Stickers,
                Tool(Mode::Svg),
                Draw,
            ]
        } else {
            self.adjustment_modes(full, adding).map(Tool).collect()
        };
        let label = |entry| match entry {
            File => (Glyph::Image, "Insert from file…"),
            Stickers => (Glyph::Star(true), "My Stickers"),
            Draw => (Glyph::Rename, "Draw"),
            Tool(mode) => mode.tool(),
        };
        let mut tile = |ui: &mut egui::Ui, entry| {
            let (icon, name) = label(entry);
            let button = ActionButton::row(icon, tr(name));
            match entry {
                File | Draw => {
                    if ui.add(button).clicked() {
                        action = Some(if matches!(entry, File) {
                            CropAction::InsertFile
                        } else {
                            CropAction::Draw
                        });
                    }
                }
                Stickers => {
                    let sticker = || self.sticker_pixels();
                    let source = self.overlay().map(|_| &sticker as &dyn Fn() -> RgbaImage);
                    let mut error = None;
                    let pixels = super::stickers::picker(ui, source, &mut error);
                    if error.is_some() {
                        self.paste_error = error;
                    }
                    if let Some(pixels) = pixels {
                        preserved = self.preserve_for_tool(Mode::Paste, full);
                        show_settings = self.paste(ui.ctx(), Ok(pixels));
                    }
                }
                Tool(mode) => {
                    let button = button.toggle(!adding && mode == current);
                    let response = ui.add(
                        if matches!(mode, Mode::Heal | Mode::DodgeBurn | Mode::Stamp) {
                            button.illustrated()
                        } else {
                            button
                        },
                    );
                    let tip = match mode {
                        Mode::Balance => Some("Click a neutral grey or white part of the photo."),
                        Mode::Hsl | Mode::Grade => {
                            Some("Adjust a single color or grade shadows, midtones and highlights.")
                        }
                        Mode::Noise => Some("Smooth grainy areas while preserving edges."),
                        Mode::Text => Some(
                            "Drag text to move. Drag a corner to resize or the round handle to rotate.",
                        ),
                        Mode::Color => Some(
                            "Use the same sliders and presets in both modes. Try Auto Enhance on just the area you select.",
                        ),
                        _ => None,
                    };
                    if let Some(tip) = tip
                        && !theme::touch(ui.ctx())
                    {
                        response.clone().on_hover_text(tr(tip));
                    }
                    if response.clicked() {
                        selected = Some(mode);
                    } else if !insert
                        && (adding || mode != current)
                        && !matches!(
                            mode,
                            Mode::Heal
                                | Mode::DodgeBurn
                                | Mode::Replace
                                | Mode::Balance
                                | Mode::Stamp
                                | Mode::Grade
                                | Mode::Hsl
                        )
                        && response.hovered()
                        && !ui.input(|i| i.pointer.any_down())
                        && !egui::Popup::is_any_open(ui.ctx())
                    {
                        hover = Some(mode);
                    }
                }
            }
        };
        // A short panel already scrolls. Keep pairs aligned where possible
        // and let longer translations borrow space from a shorter neighbour.
        let mut rows = |ui: &mut egui::Ui, entries: Vec<Entry>| {
            let available = (ui.available_width() - ui.spacing().item_spacing.x).floor();
            let mut entries = entries.into_iter().peekable();
            while let Some(entry) = entries.next() {
                let width = |entry| {
                    let (icon, name) = label(entry);
                    ActionButton::new(icon, name).width(ui)
                };
                let first = width(entry);
                if let Some(next) = entries.next_if(|&next| first + width(next) <= available) {
                    let left = (available * 0.5)
                        .floor()
                        .max(first)
                        .min(available - width(next));
                    ui.horizontal_top(|ui| {
                        let layout = egui::Layout::top_down_justified(egui::Align::LEFT);
                        for (item, w) in [(entry, left), (next, available - left)] {
                            ui.allocate_ui_with_layout(egui::vec2(w, 0.), layout, |ui| {
                                tile(ui, item)
                            });
                        }
                    });
                } else {
                    tile(ui, entry);
                }
            }
        };
        if insert {
            rows(ui, entries);
        } else {
            // Keep the four quick commands in place, including in a short panel.
            let tools = |modes: &[Mode]| {
                modes
                    .iter()
                    .filter(|mode| entries.iter().any(|e| matches!(e,Tool(m) if m==*mode)))
                    .copied()
                    .collect::<Vec<_>>()
            };
            rows(ui, tools(&creative::QUICK).into_iter().map(Tool).collect());
            for &(title, icon, modes) in creative::GROUPS {
                let items = tools(modes);
                if !items.is_empty() {
                    creative::group(ui, title, icon, adding, &items, |ui| {
                        rows(ui, items.iter().copied().map(Tool).collect())
                    });
                }
            }
        }
        if !insert
            && !adding
            && self.can_add_step(full)
            && ui
                .add(ActionButton::row(Glyph::Plus, tr("Add adjustment")).active(true))
                .clicked()
        {
            action = Some(CropAction::AddAdjustment);
        }
        if let Some(mode) = selected {
            if mode == Mode::Paste
                && (self.stacked() || self.paste.is_none() || self.mode() == Mode::Paste)
            {
                if self.mode() == Mode::Watermark {
                    self.watermark.logo = false;
                }
                action = Some(CropAction::Paste);
            } else {
                preserved = self.preserve_for_tool(mode, full);
                if mode == Mode::Watermark && self.mode() != mode {
                    *rect = self.watermark.position(canvas, egui::vec2(1., 1.));
                }
                if adding {
                    self.add_step(ui.ctx(), mode);
                } else {
                    self.choose_tool(ui.ctx(), mode, full);
                }
                if mode == Mode::Emoji && self.sticker.is_none() {
                    self.set_emoji(ui.ctx(), 0);
                }
                show_settings = true;
            }
        }
        if let Some(error) = &self.paste_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        (show_settings, action, hover, preserved)
    }

    fn set_emoji(&mut self, ctx: &egui::Context, choice: usize) {
        match emoji::render(choice, 768) {
            Ok(img) => {
                let sticker = Self::replace_overlay(ctx, img, self.sticker.as_ref().map(|s| &s.1));
                self.sticker = Some((choice, sticker));
                self.paste_error = None;
            }
            Err(error) => self.paste_error = Some(error),
        }
    }

    pub(crate) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        rect: &mut Rect,
        canvas: Rect,
        opening: bool,
        full: bool,
    ) -> Option<crate::crop::CropAction> {
        use crate::crop::CropAction;
        let mut action = None;
        let mut next = self.settings;
        let slider = |ui: &mut egui::Ui, label, value: &mut i32, min| {
            ui.horizontal(|ui| {
                let name = ui.label(tr(label));
                let width = (ui.available_width() - 68.).clamp(74., 340.);
                let track = theme::adjustment_slider(
                    ui,
                    egui::Slider::new(value, min..=100).suffix("%"),
                    width,
                )
                .labelled_by(name.id);
                if theme::repeat_click(ui, &track) {
                    *value = match label {
                        "Opacity" => 100,
                        "Strength" => 50,
                        "Tolerance" => 15,
                        _ => 0,
                    };
                }
            });
        };
        if next.mode == Mode::Stamp {
            if self.stamp.controls(ui) {
                action = Some(CropAction::UndoStroke);
            }
        } else if matches!(
            next.mode,
            Mode::Select | Mode::Mono | Mode::Transparent | Mode::Pop
        ) {
            if !full {
                self.feather_control(ui);
            }
        } else if next.mode.brush() {
            if next.mode == Mode::DodgeBurn {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut next.detail.burn, false, tr("Dodge"));
                    ui.selectable_value(&mut next.detail.burn, true, tr("Burn"));
                });
                slider(ui, "Strength", &mut next.strength, 0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Brush size"));
                let width = (ui.available_size_before_wrap().x - 68.).clamp(74., 180.);
                let brush = theme::adjustment_slider(
                    ui,
                    egui::Slider::new(&mut self.brush.size, 3..=100),
                    width,
                );
                if theme::repeat_click(ui, &brush) {
                    self.brush.size = 24;
                }
                if ui
                    .add_enabled(
                        self.brush.active(),
                        ActionButton::new(Glyph::Undo, "Undo stroke"),
                    )
                    .clicked()
                {
                    self.brush.undo();
                    action = Some(CropAction::UndoStroke);
                }
            });
        } else if next.mode.creative() {
            let mut primary = self.picking && !self.sampling_range;
            let previous = primary;
            next.creative_controls(ui, &mut primary);
            if previous != primary {
                self.picking = primary;
                self.sampling_range = false;
            }
        } else if next.mode == Mode::Light {
            slider(ui, "Shadows", &mut next.shadows, -100);
            slider(ui, "Highlights", &mut next.highlights, -100);
        } else if next.mode == Mode::Replace {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        ActionButton::new(Glyph::Color, "Pick Color")
                            .toggle(self.picking && !self.sampling_range),
                    )
                    .clicked()
                {
                    self.picking = self.sampling_range || !self.picking;
                    self.sampling_range = false;
                }
                if let Some(source) = &mut next.from {
                    crate::theme::color_picker(ui, source);
                }
                ui.label("→");
                ui.label(tr("Color"));
                crate::theme::color_picker(ui, &mut next.target);
            });
            slider(ui, "Tolerance", &mut next.tolerance, 0);
        } else if next.mode == Mode::Fill {
            ui.horizontal(|ui| {
                ui.label(tr("Color"));
                crate::theme::color_picker(ui, &mut next.fill);
            });
        } else if matches!(
            next.mode,
            Mode::Paste | Mode::Emoji | Mode::Text | Mode::Svg | Mode::Watermark
        ) {
            let overlay = if next.mode == Mode::Watermark {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.watermark.logo, false, tr("Add Text"));
                    if ui
                        .selectable_label(self.watermark.logo, tr("Paste Logo"))
                        .clicked()
                    {
                        self.watermark.logo = true;
                        action = Some(CropAction::Paste);
                    }
                    if ui.checkbox(&mut self.watermark.tiled, tr("Tile")).changed() {
                        *rect = self.watermark.position(canvas, egui::vec2(1., 1.));
                    }
                    if !self.watermark.tiled {
                        for (label, x, y) in [
                            ("↖", 0., 0.),
                            ("↗", 1., 0.),
                            ("⊙", 0.5, 0.5),
                            ("↙", 0., 1.),
                            ("↘", 1., 1.),
                        ] {
                            if ui.button(label).clicked() {
                                *rect = self.watermark.position(canvas, egui::vec2(x, y));
                            }
                        }
                    }
                });
                if !self.watermark.logo {
                    let before = self.watermark.label.clone();
                    self.watermark.label.area_controls(ui);
                    if before != self.watermark.label {
                        self.paste_error = None;
                        if !self.watermark.label.visible() {
                            self.watermark.text = None;
                        } else {
                            match self.watermark.label.image() {
                                Ok(pixels) => self.watermark.set(ui.ctx(), pixels),
                                Err(e) => {
                                    self.watermark.text = None;
                                    self.paste_error = Some(e);
                                }
                            }
                        }
                    }
                }
                self.watermark.current_mut()
            } else if next.mode == Mode::Svg {
                let response = egui::ScrollArea::vertical()
                    .id_salt("svg-input")
                    .max_height(52.)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.markup)
                                .font(egui::TextStyle::Monospace)
                                .hint_text(tr("Paste SVG code here"))
                                .desired_rows(2)
                                .desired_width(ui.available_width())
                                .char_limit(262_144),
                        )
                    })
                    .inner;
                if opening {
                    response.request_focus();
                }
                if response.changed() {
                    self.paste_error = None;
                    self.svg = if self.markup.trim().is_empty() {
                        None
                    } else {
                        match crate::decode::svg_overlay(self.markup.trim().as_bytes()) {
                            Ok(img) => {
                                Some(Self::replace_overlay(ui.ctx(), img, self.svg.as_ref()))
                            }
                            Err(_) => {
                                self.paste_error = Some(tr("Cannot preview this SVG.").into());
                                None
                            }
                        }
                    };
                }
                self.svg.as_mut()
            } else if next.mode == Mode::Text {
                let before = self.label.clone();
                self.label.area_controls(ui);
                if before != self.label {
                    self.paste_error = None;
                    self.text = if self.label.visible() {
                        match self.label.image() {
                            Ok(img) => {
                                Some(Self::replace_overlay(ui.ctx(), img, self.text.as_ref()))
                            }
                            Err(e) => {
                                self.paste_error = Some(e);
                                None
                            }
                        }
                    } else {
                        None
                    };
                }
                self.text.as_mut()
            } else if next.mode == Mode::Emoji {
                let current = self.sticker.as_ref().map(|s| s.0);
                let choice = emoji::picker(ui, current, opening);
                if current != Some(choice) {
                    self.set_emoji(ui.ctx(), choice);
                }
                self.sticker.as_mut().map(|s| &mut s.1)
            } else {
                self.paste.as_mut()
            };
            if let Some(pasted) = overlay {
                ui.horizontal_wrapped(|ui| {
                    if next.mode == Mode::Paste
                        && ui
                            .add(ActionButton::new(Glyph::Crop, "Crop Pasted Image"))
                            .clicked()
                    {
                        action = Some(CropAction::CropPaste);
                    }
                    ui.checkbox(&mut self.item_only, tr("Item only"))
                        .on_hover_text(format!("{} · {}", tr("Rotation"), tr("Item only")));
                });
                slider(ui, "Opacity", &mut pasted.opacity, 0);
            }
        } else if next.mode != Mode::Color {
            slider(ui, "Strength", &mut next.strength, 1);
        }
        if !next.mode.insert() && next.mode != Mode::Select {
            slider(ui, "Opacity", &mut next.opacity, 0);
        }
        if next.mode.supports_range() {
            next.range
                .controls(ui, &mut self.sampling_range, &mut self.picking);
        }
        self.change(ui.ctx(), next);
        if self.mode().stackable() {
            self.adjustment_controls(ui);
        }
        if self.picking {
            ui.label(tr("Click a color in the photo."));
        }
        if let Some(error) = &self.paste_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        action
    }

    pub(crate) fn paint(&self, painter: &egui::Painter, image: Rect, selection: Rect) {
        if !self.active() {
            return;
        }
        let modulation = if self.mode().insert() {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(self.settings.weight(255))
        };
        if let Some((_, texture, bounds)) = &self.clipped {
            painter.image(
                texture.id(),
                Rect::from_min_size(
                    image.min + bounds.min.to_vec2() * image.size(),
                    bounds.size() * image.size(),
                ),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                modulation,
            );
            return;
        }
        if let Some(paste) = self.overlay() {
            if self.tiled() {
                for tile in paste.tiles(selection) {
                    paste.paint(painter, tile);
                }
            } else {
                paste.paint(painter, selection);
            }
            return;
        }
        let mut mesh = egui::Mesh::with_texture(self.texture.id());
        let uv = |p: egui::Pos2| ((p - image.min) / image.size()).to_pos2();
        if self.settings.mode == Mode::Light {
            // Fade the four sides to the original using the same inset as Apply.
            let inset = selection.size().min_elem() * SOFT_EDGE;
            for (rect, color) in [
                (selection, Color32::TRANSPARENT),
                (selection.shrink(inset), Color32::WHITE),
            ] {
                for pos in [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: uv(pos),
                        color,
                    });
                }
            }
            for i in 0..4 {
                let j = (i + 1) % 4;
                mesh.add_triangle(i, j, j + 4);
                mesh.add_triangle(i, j + 4, i + 4);
            }
            mesh.add_triangle(4, 5, 6);
            mesh.add_triangle(4, 6, 7);
        } else {
            mesh.add_rect_with_uv(
                selection,
                Rect::from_min_max(uv(selection.min), uv(selection.max)),
                Color32::WHITE,
            );
        }
        if modulation != Color32::WHITE {
            for v in &mut mesh.vertices {
                if v.color == Color32::WHITE {
                    v.color = modulation;
                }
            }
        }
        painter.add(mesh);
    }

    pub(crate) fn apply(&self, image: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32) {
        self.apply_ordered(image, [x, y, w, h], false);
    }

    fn apply_healing(&self, image: &mut RgbaImage, rect: [u32; 4]) {
        if !self.brush.confined {
            self.brush
                .paint(image, None, |_, _| 255, self.settings.strength);
            return;
        }
        let frame = Placement::new(rect, self.rotation, [image.width(), image.height()]);
        let [x, y, w, h] = frame.bounds;
        let mask = self.coverage(&frame);
        self.brush.paint(
            image,
            Some(&frame),
            |i, j| {
                if (x..x + w).contains(&i) && (y..y + h).contains(&j) {
                    mask.at(i - x, j - y)
                } else {
                    0
                }
            },
            self.settings.strength,
        );
    }

    pub(crate) fn apply_ordered(&self, image: &mut RgbaImage, bounds: [u32; 4], composite: bool) {
        self.apply_layer(image, bounds, composite, None);
    }

    pub(crate) fn apply_layer(
        &self,
        image: &mut RgbaImage,
        [x, y, w, h]: [u32; 4],
        composite: bool,
        mut coverage: Option<&mut image::GrayImage>,
    ) {
        if !self.active() {
            return;
        }
        if self.healing() {
            if self.settings.opacity == 100 {
                self.apply_healing(image, [x, y, w, h]);
            } else {
                let mut result = image.clone();
                self.apply_healing(&mut result, [x, y, w, h]);
                for (dst, src) in image.pixels_mut().zip(result.pixels()) {
                    *dst = blend(*dst, *src, self.settings.weight(255));
                }
            }
            return;
        }
        let frame = Placement::new([x, y, w, h], self.rotation, [image.width(), image.height()]);
        let [x, y, _, _] = frame.bounds;
        let mask = self.coverage(&frame);
        if self.settings.mode.insert() {
            if let Some(paste) = self.overlay() {
                paste.composite(image, [x, y], &frame, &mask, self.tiled(), coverage);
            }
            return;
        }
        for settings in self.steps().filter(|s| self.enabled_step(*s)) {
            self.render_step(
                image,
                &frame,
                &mask,
                settings,
                composite || self.composite(),
                coverage.as_deref_mut(),
            );
        }
    }

    fn apply_step(
        &self,
        image: &mut RgbaImage,
        frame: &Placement,
        mask: &Coverage,
        settings: Settings,
        composite: bool,
    ) {
        self.render_step(image, frame, mask, settings, composite, None);
    }

    fn render_step(
        &self,
        image: &mut RgbaImage,
        frame: &Placement,
        mask: &Coverage,
        settings: Settings,
        composite: bool,
        coverage: Option<&mut image::GrayImage>,
    ) {
        let [x, y, w, h] = frame.bounds;
        let restricted;
        let mask = if settings.range.off() {
            mask
        } else {
            restricted = mask.restrict(frame, image, settings.range);
            &restricted
        };
        if let Some(c) = coverage
            && !matches!(
                settings.mode,
                Mode::Transparent
                    | Mode::Pop
                    | Mode::Spotlight
                    | Mode::Replace
                    | Mode::Stamp
                    | Mode::RedEye
                    | Mode::Dust
                    | Mode::Smooth
            )
        {
            for j in 0..h {
                for i in 0..w {
                    mark_coverage(c, x + i, y + j, settings.weight(mask.at(i, j)));
                }
            }
        }
        if settings.mode.creative() {
            return settings.apply_creative(image, frame, mask);
        }
        match settings.mode {
            Mode::Stamp => return self.stamp.apply(image, frame, mask, settings),
            Mode::Pop | Mode::Spotlight | Mode::Transparent => {
                return settings.apply_mask(image, frame, mask);
            }
            _ => {}
        }
        if settings.mode == Mode::Color {
            settings.apply_color(image, frame, mask);
            return;
        }
        if matches!(
            settings.mode,
            Mode::Mono | Mode::Replace | Mode::Fill | Mode::Sharpen
        ) {
            // Snapshot just this patch and the one-pixel neighbours needed by the sharpener.
            let (left, top) = (x.saturating_sub(1), y.saturating_sub(1));
            let patch = (settings.mode == Mode::Sharpen).then(|| {
                imageops::crop_imm(
                    image,
                    left,
                    top,
                    (x + w + 1).min(image.width()) - left,
                    (y + h + 1).min(image.height()) - top,
                )
                .to_image()
            });
            for j in y..y + h {
                for i in x..x + w {
                    let d = patch
                        .as_ref()
                        .map_or(0., |p| Settings::sharpen_detail(p, i - left, j - top));
                    let original = image[(i, j)];
                    settings.adjust(&mut image[(i, j)], d);
                    image[(i, j)] = blend(
                        original,
                        image[(i, j)],
                        settings.weight(mask.at(i - x, j - y)),
                    );
                }
            }
            return;
        }
        // In a stack the preceding step may have changed the blur source.
        let rendered;
        let small = if composite && matches!(settings.mode, Mode::Blur | Mode::Pixelate) {
            let preview;
            let base = if image.width().max(image.height()) > 768 {
                preview = super::scaled(image, 768);
                &preview
            } else {
                &*image
            };
            rendered = settings.render(base);
            &rendered
        } else {
            self.filtered.as_ref()
        };
        let scale = egui::vec2(
            small.width() as f32 / image.width() as f32,
            small.height() as f32 / image.height() as f32,
        );
        let max = egui::vec2((small.width() - 1) as f32, (small.height() - 1) as f32);
        for row in 0..h {
            for col in 0..w {
                let (i, j) = (x + col, y + row);
                let weight = settings.weight(mask.at(col, row));
                if weight == 0 {
                    continue;
                }
                let pixel = &mut image[(i, j)];
                let before = *pixel;
                if settings.mode == Mode::Light {
                    settings.tone(pixel, frame.feather(col, row));
                    *pixel = blend(before, *pixel, weight);
                    continue;
                }
                let center = (egui::vec2(i as f32, j as f32) + egui::Vec2::splat(0.5)) * scale;
                let color = if settings.mode == Mode::Pixelate {
                    let p = center.min(max);
                    small[(p.x as u32, p.y as u32)]
                } else {
                    let p = (center - egui::Vec2::splat(0.5)).clamp(egui::Vec2::ZERO, max);
                    imageops::interpolate_bilinear(small, p.x, p.y).unwrap()
                };
                pixel.0[..3].copy_from_slice(&color.0[..3]);
                *pixel = blend(before, *pixel, weight);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healing_crosses_a_cutout_without_painting_it_or_the_surrounding_photo() {
        use egui::pos2;
        let ctx = egui::Context::default();
        let bg = Rgba([60, 94, 150, 255]);
        let spot = Rgba([0, 0, 0, 255]);
        let mut base = RgbaImage::from_pixel(200, 200, bg);
        for x in [50, 100, 150, 181] {
            base[(x, 100)] = spot;
        }
        let mut effect = RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap();
        let ring = |a, b| vec![pos2(a, a), pos2(b, a), pos2(b, b), pos2(a, b)];
        effect.shape = Shape::Combined(vec![ring(0., 1.), ring(0.4, 0.6)].into());
        effect.choose_tool(&ctx, Mode::Heal, false);
        effect.stroke(pos2(0.25, 0.5), true);
        effect.stroke(pos2(0.95, 0.5), false);
        for opacity in [100, 50] {
            effect.settings.opacity = opacity;
            let mut out = base.clone();
            effect.apply(&mut out, 20, 20, 160, 160);
            assert_ne!(out[(50, 100)], spot);
            assert_ne!(out[(150, 100)], spot);
            assert_eq!(out[(100, 100)], spot);
            assert_eq!(out[(181, 100)], spot);
        }
    }

    #[test]
    fn full_image_healing_and_legacy_strokes_stay_unrestricted() {
        let ctx = egui::Context::default();
        let bg = Rgba([60, 94, 150, 255]);
        let mut base = RgbaImage::from_pixel(100, 100, bg);
        base[(10, 10)] = Rgba([0, 0, 0, 255]);
        let mut effect = RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap();
        effect.choose_tool(&ctx, Mode::Heal, true);
        effect.stroke(egui::pos2(0.1, 0.1), true);
        let mut old = serde_json::to_value(effect.save_effect().0).unwrap();
        old["brush"].as_object_mut().unwrap().remove("confined");
        let restored = effect
            .restore_effect(&ctx, serde_json::from_value(old).unwrap(), None)
            .unwrap();
        for mut brush in [effect, restored] {
            brush.choose_tool(&ctx, Mode::Heal, false);
            assert!(brush.unrestricted_healing());
            let mut out = base.clone();
            brush.apply(&mut out, 25, 25, 50, 50);
            assert_eq!(out[(10, 10)], bg);
        }
    }

    #[test]
    fn compact_tool_chooser_paints_complete_translated_names() {
        use crate::i18n::Language;
        let ctx = egui::Context::default();
        let mut effect = RegionEffect::new(&ctx, &RgbaImage::new(40, 40), 0., Mode::Heal).unwrap();
        for &language in Language::ALL {
            language.activate();
            theme::install_ui_font(&ctx, false);
            for (insert, full) in [(false, false), (false, true), (true, false)] {
                for height in [138., 1900.] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(294., height + 16.),
                        )),
                        ..Default::default()
                    };
                    let out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.set_width(278.);
                            ui.spacing_mut().item_spacing = egui::vec2(5., 5.);
                            egui::ScrollArea::vertical()
                                .max_height(height)
                                .show(ui, |ui| {
                                    assert!(ui.available_width() <= 278.);
                                    for (name, _, _) in creative::GROUPS {
                                        let id =
                                            ui.make_persistent_id(("adjust-group", name, false));
                                        ui.data_mut(|d| d.insert_temp(id, height > 1000.));
                                    }
                                    let mut rect = Rect::EVERYTHING;
                                    effect.tool_menu(
                                        ui,
                                        insert,
                                        false,
                                        &mut rect,
                                        ui.max_rect(),
                                        full,
                                    );
                                });
                        });
                    });
                    let mut labels = Vec::new();
                    for shape in &out.shapes {
                        if let egui::Shape::Text(t) = &shape.shape {
                            let name = t.galley.text();
                            assert!(!t.galley.elided, "{language:?} {height}: {name}");
                            labels.push(name);
                        }
                    }
                    assert!(!labels.is_empty());
                    if height > 1000. {
                        for (mode, _, name) in TOOLS {
                            if mode.insert() == insert {
                                let local = matches!(
                                    mode,
                                    Mode::Spotlight
                                        | Mode::Pop
                                        | Mode::Light
                                        | Mode::Fill
                                        | Mode::Stamp
                                        | Mode::Transparent
                                );
                                assert_eq!(
                                    labels.contains(&tr(name)),
                                    !(full && local),
                                    "{language:?}: {name}"
                                );
                            }
                        }
                    }
                }
            }
        }
        Language::English.activate();
    }

    #[test]
    fn saved_sticker_omits_the_hidden_crop_and_mask() {
        let ctx = egui::Context::default();
        let mut effect =
            RegionEffect::new(&ctx, &RgbaImage::new(40, 40), 0., Mode::Select).unwrap();
        effect.paste(
            &ctx,
            Ok(RgbaImage::from_fn(32, 16, |x, _| {
                if x < 16 {
                    Rgba([210, 0, 0, 255])
                } else {
                    Rgba([0, 0, 220, 255])
                }
            })),
        );
        effect.set_crop(Rect::from_min_max(egui::pos2(0.5, 0.), egui::pos2(1., 1.)));
        effect.shape = Shape::Ellipse;
        let sticker = effect.sticker_pixels();
        assert_eq!(sticker.dimensions(), (16, 16));
        assert_eq!(sticker[(0, 0)][3], 0);
        assert_eq!(sticker[(8, 8)][2], 220);
        assert!(sticker.pixels().all(|p| p[0] == 0));
    }
    #[test]
    fn edit_area_masks_crop_concave_polygons_and_ellipses_without_touching_background() {
        use egui::pos2;
        let ctx = egui::Context::default();
        let src = RgbaImage::from_fn(80, 80, |x, y| Rgba([x as u8 * 2, y as u8, 60, 100]));
        let (shape, _) = Shape::polygon(&[
            pos2(0., 0.),
            pos2(1., 0.),
            pos2(1., 0.4),
            pos2(0.4, 0.4),
            pos2(0.4, 1.),
            pos2(0., 1.),
        ])
        .unwrap();
        let bounds = Rect::from_min_max(pos2(0.125, 0.125), pos2(0.875, 0.875));
        assert!(!shape.contains(bounds, pos2(0.65, 0.65)));
        assert!(shape.contains(bounds, pos2(0.3, 0.65)));
        for mode in [Mode::Fill, Mode::Mono, Mode::Pixelate, Mode::Paste] {
            let mut e = RegionEffect::new(&ctx, &src, 0., mode).unwrap();
            if mode == Mode::Paste {
                e.paste(
                    &ctx,
                    Ok(RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 172]))),
                );
            }
            e.shape = shape.clone();
            e.prepare_shape(&ctx, bounds);
            let id = e.clipped.as_ref().unwrap().1.id();
            e.prepare_shape(&ctx, bounds);
            assert_eq!(id, e.clipped.as_ref().unwrap().1.id());
            let mut result = src.clone();
            e.apply(&mut result, 10, 10, 60, 60);
            assert_eq!(result[(54, 58)], src[(54, 58)]);
            assert_ne!(result[(18, 18)], src[(18, 18)]);
            e.shape = Shape::Ellipse;
            e.prepare_shape(&ctx, bounds);
            assert_ne!(id, e.clipped.as_ref().unwrap().1.id());
            let mut ellipse = src.clone();
            e.apply(&mut ellipse, 10, 10, 60, 60);
            assert_eq!(ellipse[(10, 10)], src[(10, 10)]);
            assert_ne!(ellipse[(41, 39)], src[(41, 39)]);
            assert_eq!(ellipse[(73, 30)], src[(73, 30)]);
        }
    }

    #[test]
    fn edit_area_watermark_tiling_opacity_and_bounds() {
        let ctx = egui::Context::default();
        let mut image = RgbaImage::new(110, 110);
        let mut effect = RegionEffect::new(&ctx, &image, 0., Mode::Watermark).unwrap();
        effect.watermark.logo = true;
        assert!(effect.paste(&ctx, Ok(RgbaImage::from_pixel(8, 8, Rgba([255; 4])))));
        effect.watermark.tiled = true;
        effect.apply(&mut image, 10, 10, 90, 90);
        for x in [25, 55, 85] {
            for y in [25, 55, 85] {
                assert_eq!(image[(x, y)][3], 77);
            }
        }
        assert_eq!(image[(5, 5)][3], 0);
        assert_eq!(image[(40, 40)][3], 0);
        assert!(effect.paste_ratio().is_none());
    }

    #[test]
    fn edit_area_color_tolerance_preserves_shading_and_alpha() {
        let src = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(match x {
                0 => [110, 30, 30, 100],
                1 => [120, 40, 40, 254],
                2 => [10, 160, 200, 255],
                _ => [110, 30, 30, 0],
            })
        });
        let ctx = egui::Context::default();
        let mut effect = RegionEffect::new(&ctx, &src, 0., Mode::Replace).unwrap();
        assert!(!effect.active());
        effect.change(
            &ctx,
            Settings {
                from: Some([110, 30, 30]),
                target: [10, 110, 40],
                ..effect.settings
            },
        );
        let mut out = src.clone();
        effect.apply(&mut out, 0, 0, 4, 1);
        assert_eq!(out[(0, 0)], Rgba([10, 110, 40, 100]));
        assert_eq!(out[(1, 0)], Rgba([20, 120, 50, 254]));
        assert_eq!(out[(2, 0)], src[(2, 0)]);
        assert_eq!(out[(3, 0)], src[(3, 0)]);
        effect.change(
            &ctx,
            Settings {
                tolerance: 0,
                ..effect.settings
            },
        );
        assert_eq!(effect.filtered[(1, 0)], src[(1, 0)]);
    }

    #[test]
    fn edit_area_fill_mono_sharpen_stay_in_bounds() {
        let src = RgbaImage::from_fn(8, 8, |x, y| {
            Rgba([
                if x < 4 { 100 } else { 180 },
                40,
                10,
                if y == 2 { 0 } else { 189 },
            ])
        });
        let ctx = egui::Context::default();
        for mode in [Mode::Mono, Mode::Sharpen, Mode::Fill] {
            let effect = RegionEffect::new(&ctx, &src, 0., mode).unwrap();
            let mut out = src.clone();
            effect.apply(&mut out, 2, 2, 4, 4);
            for (x, y, p) in out.enumerate_pixels() {
                if (2..6).contains(&x) && (2..6).contains(&y) {
                    assert_eq!(p, &effect.filtered[(x, y)]);
                } else {
                    assert_eq!(p, &src[(x, y)]);
                }
            }
            match mode {
                Mode::Mono => assert_eq!(out[(3, 3)][0], out[(3, 3)][1]),
                Mode::Sharpen => assert!(out[(3, 3)][0] < 100 && out[(4, 3)][0] > 180),
                Mode::Fill => assert_eq!(out[(3, 2)][3], 255),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn edit_area_rotates_item_and_frame_independently_without_moving_the_mask() {
        let ctx = egui::Context::default();
        let photo = RgbaImage::new(160, 100);
        let pixels = RgbaImage::from_fn(80, 40, |x, _| {
            if x < 40 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut effect = RegionEffect::new(&ctx, &photo, 0., Mode::Paste).unwrap();
        effect.paste(&ctx, Ok(pixels));
        effect.shape = Shape::Ellipse;
        effect.set_handle_angle(90.);
        assert!(!effect.rotating_item());
        let rect = Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2(0.5, 0.4));
        effect.prepare_shape(&ctx, rect);
        let (_, texture, view) = effect.clipped.as_ref().unwrap();
        assert_eq!(texture.size(), [40, 80]);
        let before = (*view, texture.id());
        let mut out = photo.clone();
        effect.apply(&mut out, 40, 30, 80, 40);
        assert_eq!(out[(80, 20)], Rgba([255, 0, 0, 255]));
        assert_eq!(out[(80, 80)], Rgba([0, 0, 255, 255]));
        assert_eq!(out[(52, 50)][3], 0);
        effect.item_only = true;
        effect.set_handle_angle(180.);
        assert_eq!(effect.rotation, 90.);
        assert_eq!(effect.paste_ratio(), Some(2.));
        effect.prepare_shape(&ctx, rect);
        let (_, texture, view) = effect.clipped.as_ref().unwrap();
        assert_eq!(*view, before.0);
        assert_ne!(texture.id(), before.1);
        let mut flipped = photo.clone();
        effect.apply(&mut flipped, 40, 30, 80, 40);
        assert_eq!(flipped[(80, 20)], Rgba([0, 0, 255, 255]));
        assert_eq!(flipped[(80, 80)], Rgba([255, 0, 0, 255]));
        assert!(
            out.pixels()
                .zip(flipped.pixels())
                .all(|(a, b)| a[3] == b[3])
        );
        effect.reset(&ctx);
        assert_eq!(effect.rotation, 0.);
        assert!(!effect.rotating_item());
    }

    #[test]
    fn edit_area_rotated_frames_clip_to_photo_and_match_preview_mask() {
        let ctx = egui::Context::default();
        let src = RgbaImage::from_pixel(124, 64, Rgba([248, 154, 16, 255]));
        for shape in [
            Shape::Rectangle,
            Shape::Ellipse,
            Shape::Polygon(vec![
                egui::pos2(0., 0.),
                egui::pos2(1., 0.),
                egui::pos2(0.5, 1.),
            ]),
        ] {
            for angle in [-137., -90., 45., 90.] {
                let mut effect = RegionEffect::new(&ctx, &src, 0., Mode::Fill).unwrap();
                effect.rotation = angle;
                effect.shape = shape.clone();
                let rect = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(0.5, 0.25));
                effect.prepare_shape(&ctx, rect);
                let frame = Placement::new([0, 0, 62, 16], angle, [124, 64]);
                let [x, y, w, h] = frame.bounds;
                let mask = shape.coverage(&frame);
                let mut out = src.clone();
                effect.apply(&mut out, 0, 0, 62, 16);
                assert_eq!(effect.clipped.unwrap().1.size(), [w as usize, h as usize]);
                assert_ne!(out[(31, 8)], src[(31, 8)]);
                assert_eq!(out[(119, 60)], src[(119, 60)]);
                for (i, j, color) in out.enumerate_pixels() {
                    if *color != src[(i, j)] {
                        assert!((x..x + w).contains(&i) && (y..y + h).contains(&j));
                        assert_ne!(mask.at(i - x, j - y), 0);
                    }
                }
            }
        }
    }

    #[test]
    fn edit_area_paste_crop_and_rotation_keep_original_pixels() {
        let ctx = egui::Context::default();
        let mut out = RgbaImage::new(6, 6);
        let pixels = RgbaImage::from_fn(4, 2, |x, y| Rgba([x as u8, y as u8, 200, 255]));
        let mut effect = RegionEffect::new(&ctx, &out, 0., Mode::Paste).unwrap();
        effect.paste(&ctx, Ok(pixels.clone()));
        effect.set_crop(Rect::from_min_max(egui::pos2(0.25, 0.), egui::pos2(1., 1.)));
        effect.paste.as_mut().unwrap().angle = 90.;
        effect.apply(&mut out, 1, 1, 2, 3);
        for x in 0..2 {
            for y in 0..3 {
                assert_eq!(out[(1 + x, 1 + y)], pixels[(1 + y, 1 - x)]);
            }
        }
        assert_eq!(out[(0, 0)][3], 0);
        effect.reset(&ctx);
        assert_eq!(effect.paste_ratio(), Some(2.));
        assert_eq!(*effect.paste.as_ref().unwrap().pixels, pixels);
    }

    #[test]
    fn edit_area_svg_preview_renders_transparent_shapes_without_external_images() {
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 8"><image href="file:///missing.png" width="16" height="8"/><circle cx="8" cy="4" r="3" fill="red"/></svg>"#;
        let img = crate::decode::svg_overlay(svg).unwrap();
        assert_eq!(img.dimensions(), (1536, 768));
        assert_eq!(img[(0, 0)][3], 0);
        assert_eq!(img[(768, 384)], Rgba([255, 0, 0, 255]));
        assert!(crate::decode::svg_overlay(b"<svg>").is_err());
    }

    #[test]
    fn local_color_bands_preserve_alpha_and_coordinates_across_a_boundary() {
        let ctx = egui::Context::default();
        let source = RgbaImage::from_fn(1030, 280, |x, y| {
            Rgba([x as u8, y as u8, 88, (x + y) as u8])
        });
        let mut e = RegionEffect::new(&ctx, &source, 0., Mode::Color).unwrap();
        let values = [20, 10, 15, -30, 40];
        e.change(
            &ctx,
            Settings {
                color: Adjustments::local(values),
                opacity: 80,
                ..e.settings
            },
        );
        let global = super::super::light_color::Adjustments::local(values).render(&source);
        let mut copy = source.clone();
        e.apply(&mut copy, 3, 7, 1024, 270);
        for (x, y, &pixel) in copy.enumerate_pixels() {
            let old = source[(x, y)];
            let expected = if (3..1027).contains(&x) && (7..277).contains(&y) {
                blend(old, global[(x, y)], e.settings.weight(255))
            } else {
                old
            };
            assert_eq!(pixel, expected, "{x},{y}");
        }
    }

    #[test]
    fn local_color_and_opacity_match_the_global_pipeline_and_respect_shape() {
        let ctx = egui::Context::default();
        let source = RgbaImage::from_pixel(90, 90, Rgba([90, 50, 40, 220]));
        let mut e = RegionEffect::new(&ctx, &source, 0., Mode::Color).unwrap();
        e.shape = Shape::Ellipse;
        let values = [20, 10, 15, -30, 40];
        let global = super::super::light_color::Adjustments::local(values).render(&source);
        for opacity in [0, 50, 100] {
            e.change(
                &ctx,
                Settings {
                    color: Adjustments::local(values),
                    opacity,
                    ..e.settings
                },
            );
            assert_eq!(e.active(), opacity > 0);
            let mut copy = source.clone();
            e.apply(&mut copy, 20, 20, 50, 50);
            assert_eq!(copy[(21, 21)], source[(21, 21)]);
            assert_eq!(
                copy[(45, 45)],
                blend(source[(45, 45)], global[(45, 45)], e.settings.weight(255))
            );
        }
    }

    #[test]
    fn edit_area_strength_increases_blur_and_pixel_block_size() {
        let source = RgbaImage::from_fn(180, 80, |x, _| {
            Rgba([if x < 90 { 20 } else { 235 }, 30, 90, 255])
        });
        let filtered = |mode, strength| {
            Settings {
                mode,
                strength,
                ..Default::default()
            }
            .render(&source)
        };
        assert!(filtered(Mode::Blur, 100)[(85, 40)][0] > filtered(Mode::Blur, 10)[(85, 40)][0]);
        let fine = filtered(Mode::Pixelate, 10);
        let coarse = filtered(Mode::Pixelate, 100);
        assert!(coarse.width() < fine.width() && coarse.height() < fine.height());
    }

    #[test]
    fn edit_area_paste_multiplies_opacity_by_alpha_and_does_not_bleed_hidden_colors() {
        let ctx = egui::Context::default();
        let background = RgbaImage::from_pixel(8, 4, Rgba([80, 100, 130, 0]));
        let mut src = RgbaImage::from_pixel(3, 1, Rgba([255, 0, 0, 255]));
        src[(0, 0)] = Rgba([0, 200, 255, 0]);
        src[(1, 0)] = Rgba([255, 0, 0, 128]);
        let mut effect = RegionEffect::new(&ctx, &background, 0., Mode::Paste).unwrap();
        assert!(!effect.active());
        assert!(effect.paste(&ctx, Ok(src)));
        effect.paste.as_mut().unwrap().opacity = 50;
        let mut output = background.clone();
        effect.apply(&mut output, 1, 1, 5, 2);
        assert_eq!(output[(1, 1)], background[(1, 1)]);
        assert!(output[(2, 1)][3] > 0 && output[(2, 1)][3] < 64);
        assert_eq!(output[(2, 1)][1], 0);
        assert_eq!(output[(3, 1)], Rgba([255, 0, 0, 64]));
        assert_eq!(output[(5, 1)], Rgba([255, 0, 0, 128]));
        assert_eq!(output[(6, 1)], background[(6, 1)]);
        effect.paste.as_mut().unwrap().opacity = 0;
        assert!(!effect.active());
        let mut transparent = background.clone();
        effect.apply(&mut transparent, 1, 1, 5, 2);
        assert_eq!(transparent, background);
    }

    #[test]
    fn presets_keep_effect_settings_but_never_include_brush_marks_or_pasted_pixels() {
        let ctx = egui::Context::default();
        let im = RgbaImage::from_pixel(24, 24, Rgba([66, 66, 66, 255]));
        let mut a = RegionEffect::new(&ctx, &im, 0., Mode::Light).unwrap();
        a.change(
            &ctx,
            Settings {
                shadows: 70,
                ..a.settings
            },
        );
        a.mask.gradient = Some(35);
        a.feather = 24;
        a.mask.dab(egui::pos2(0.5, 0.5), 8);
        let settings: Effects =
            serde_json::from_slice(&serde_json::to_vec(&a.effects().unwrap()).unwrap()).unwrap();
        assert!(settings.valid());
        let mut b = RegionEffect::new(&ctx, &im, 0., Mode::Select).unwrap();
        b.paste_effects(&ctx, &settings);
        assert_eq!(b.settings.shadows, 70);
        assert_eq!(b.feather, 24);
        assert_eq!(b.mask.gradient, Some(35));
        assert_eq!(b.mask.bytes(), 0);
        let insert = RegionEffect::new(&ctx, &im, 0., Mode::Paste).unwrap();
        assert!(insert.effects().is_none());
    }
    #[test]
    fn edit_area_tones_are_independent_feathered_and_preserve_transparency() {
        let ctx = egui::Context::default();
        let source = RgbaImage::from_fn(100, 60, |x, y| {
            let v = if x < 50 { 64 } else { 192 };
            Rgba([v, v, v, if y == 25 { 0 } else { 180 }])
        });
        let mut effect = RegionEffect::new(&ctx, &source, 0., Mode::Light).unwrap();
        assert!(!effect.active());
        effect.change(
            &ctx,
            Settings {
                shadows: 90,
                ..effect.settings
            },
        );
        let mut adjusted = source.clone();
        effect.apply(&mut adjusted, 10, 10, 80, 40);
        assert_eq!(adjusted[(65, 30)], source[(65, 30)]);
        assert!(adjusted[(30, 30)][0] > adjusted[(10, 30)][0]);
        assert!(adjusted[(10, 30)][0] > adjusted[(9, 30)][0]);
        effect.change(
            &ctx,
            Settings {
                highlights: -75,
                ..effect.settings
            },
        );
        let mut both = source.clone();
        effect.apply(&mut both, 10, 10, 80, 40);
        assert!(both[(65, 30)][0] < source[(65, 30)][0]);
        assert_eq!(both[(30, 30)], adjusted[(30, 30)]);
        for (x, y, pixel) in both.enumerate_pixels() {
            assert_eq!(pixel[3], source[(x, y)][3]);
            if y == 25 || !(10..90).contains(&x) || !(10..50).contains(&y) {
                assert_eq!(pixel, &source[(x, y)]);
            }
        }
        effect.reset(&ctx);
        assert!(!effect.active());
    }
}

#[derive(Default)]
pub(crate) struct PresetMenu {
    items: Option<Vec<(String, Effects)>>,
    name: String,
    error: Option<String>,
}
impl PresetMenu {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, effect: &mut RegionEffect) -> bool {
        const FILE: &str = "selection-presets.json";
        let mut applied = false;
        let title = tr("Selection presets");
        let size = crate::theme::caption_size(ui, title, 13., ui.available_width() - 32.);
        ui.collapsing(egui::RichText::new(title).size(size), |ui| {
            let items = self.items.get_or_insert_with(|| {
                let mut rows: Vec<(String, Effects)> =
                    super::remember::load(FILE).unwrap_or_default();
                rows.retain(|(name, e)| !name.trim().is_empty() && e.valid());
                rows
            });
            let mut next = None;
            ui.horizontal_wrapped(|ui| {
                let width = (ui.available_width() - 46.).max(60.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(tr("Preset name"))
                        .char_limit(48)
                        .desired_width(width),
                );
                let label = self.name.trim();
                let enabled = !label.is_empty()
                    && !items.iter().any(|(n, _)| n == label)
                    && effect.effects().is_some();
                if ui
                    .add_enabled(
                        enabled,
                        ActionButton::new(Glyph::Save, "Save preset").compact(true),
                    )
                    .clicked()
                {
                    let mut rows = items.clone();
                    rows.push((label.to_owned(), effect.effects().unwrap()));
                    next = Some(rows);
                }
            });
            for (i, (name, recipe)) in items.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                        .clicked()
                    {
                        let mut rows = items.clone();
                        rows.remove(i);
                        next = Some(rows);
                    }
                    if ui.add(egui::Button::new(name).truncate()).clicked() {
                        effect.paste_effects(ui.ctx(), recipe);
                        applied = true;
                    }
                });
            }
            if let Some(rows) = next {
                match super::remember::save(FILE, &rows) {
                    Ok(()) => {
                        *items = rows;
                        self.name.clear();
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if let Some(msg) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, msg);
            }
        });
        applied
    }
}
