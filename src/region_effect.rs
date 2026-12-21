//! One movable adjustment. The preview and final render sample the same
//! oriented effect, so moving a selection never changes the pixel grid.
use super::{
    light_color::{luminance, shadow_highlight_shift},
    panel_ui::{ActionButton, Glyph},
};
use crate::{canvas, i18n::tr, theme};
use eframe::egui::{self, Color32, Rect, TextureOptions};
use image::{Rgba, RgbaImage, imageops};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Blur,
    Pixelate,
    Light,
    Paste,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Settings {
    mode: Mode,
    strength: i32,
    shadows: i32,
    highlights: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Blur,
            strength: 50,
            shadows: 0,
            highlights: 0,
        }
    }
}

const SOFT_EDGE: f32 = 0.2;

impl Settings {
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

    fn render(self, source: &RgbaImage) -> RgbaImage {
        let strength = (self.strength as f32 / 100.).powi(2);
        let span = source.width().max(source.height()) as f32;
        match self.mode {
            Mode::Blur => imageops::fast_blur(source, 1. + span * 0.042 * strength),
            Mode::Pixelate => {
                let block = 2. + span * 0.12 * strength;
                let count = |n| (n as f32 / block).round().max(1.) as u32;
                imageops::thumbnail(source, count(source.width()), count(source.height()))
            }
            Mode::Paste => RgbaImage::new(1, 1),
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

struct PastedImage {
    pixels: RgbaImage,
    texture: egui::TextureHandle,
    opacity: i32,
}

impl PastedImage {
    fn composite(&self, image: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32) {
        let coordinate = |i, src, dest| {
            ((f64::from(i) + 0.5) * f64::from(src) / f64::from(dest) - 0.5)
                .clamp(0., f64::from(src - 1))
        };
        for row in 0..h {
            let sy = coordinate(row, self.pixels.height(), h);
            for col in 0..w {
                let sx = coordinate(col, self.pixels.width(), w);
                // Interpolate premultiplied color, then attenuate the original alpha.
                let sample = canvas::sample(&self.pixels, sx, sy);
                let alpha = (u32::from(sample[3]) * self.opacity as u32 + 50) / 100;
                if alpha == 0 {
                    continue;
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

pub(crate) struct RegionEffect {
    source: RgbaImage,
    settings: Settings,
    filtered: RgbaImage,
    paste: Option<PastedImage>,
    paste_error: Option<String>,
    texture: egui::TextureHandle,
}

impl RegionEffect {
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
            source,
            settings,
            filtered,
            paste: None,
            paste_error: None,
            texture,
        })
    }

    pub(crate) fn active(&self) -> bool {
        match self.settings.mode {
            Mode::Light => self.settings.shadows != 0 || self.settings.highlights != 0,
            Mode::Paste => self.paste.as_ref().is_some_and(|p| p.opacity > 0),
            Mode::Blur | Mode::Pixelate => true,
        }
    }

    pub(crate) fn paste(&mut self, ctx: &egui::Context, result: Result<RgbaImage, String>) -> bool {
        let pixels = match result {
            Ok(pixels) => pixels,
            Err(error) => {
                self.paste_error = Some(error);
                return false;
            }
        };
        let preview;
        let display = if pixels.width().max(pixels.height()) > 1024 {
            preview = super::scaled(&pixels, 1024);
            &preview
        } else {
            &pixels
        };
        let texture = super::load_texture(ctx, "paste into area", display);
        self.paste = Some(PastedImage {
            pixels,
            texture,
            opacity: 100,
        });
        self.settings.mode = Mode::Paste;
        self.paste_error = None;
        true
    }

    pub(crate) fn paste_ratio(&self) -> Option<f32> {
        if self.settings.mode != Mode::Paste {
            return None;
        }
        let pixels = &self.paste.as_ref()?.pixels;
        Some(pixels.width() as f32 / pixels.height() as f32)
    }

    fn change(&mut self, ctx: &egui::Context, settings: Settings) {
        if settings != self.settings {
            self.settings = settings;
            self.paste_error = None;
            if settings.mode == Mode::Paste {
                return;
            }
            self.filtered = settings.render(&self.source);
            self.texture = settings.texture(ctx, &self.filtered);
        }
    }

    pub(crate) fn reset(&mut self, ctx: &egui::Context) {
        self.paste_error = None;
        if let Some(paste) = &mut self.paste {
            paste.opacity = 100;
        }
        self.change(
            ctx,
            Settings {
                mode: self.settings.mode,
                ..Default::default()
            },
        );
    }

    pub(crate) fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut read_paste = false;
        let mut next = self.settings;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Edit Area"));
            ui.add_space(6.);
            for (mode, icon, title) in [
                (Mode::Blur, Glyph::Blur, "Blur"),
                (Mode::Pixelate, Glyph::Grid, "Pixelate"),
                (Mode::Light, Glyph::Light, "Shadows & Highlights"),
                (Mode::Paste, Glyph::Paste, "Paste Image"),
            ] {
                if ui
                    .add(ActionButton::new(icon, title).toggle(next.mode == mode))
                    .clicked()
                {
                    if mode == Mode::Paste && (self.paste.is_none() || next.mode == Mode::Paste) {
                        read_paste = true;
                    } else {
                        next.mode = mode;
                    }
                }
            }
        });
        ui.add_space(4.);
        let slider = |ui: &mut egui::Ui, label, value: &mut i32, min| {
            ui.horizontal(|ui| {
                let name = ui.label(tr(label));
                let width = (ui.available_width() - 68.).clamp(74., 340.);
                theme::adjustment_slider(
                    ui,
                    egui::Slider::new(value, min..=100).suffix("%"),
                    width,
                )
                .labelled_by(name.id);
            });
        };
        if next.mode == Mode::Light {
            ui.columns(2, |columns| {
                slider(&mut columns[0], "Shadows", &mut next.shadows, -100);
                slider(&mut columns[1], "Highlights", &mut next.highlights, -100);
            });
        } else if next.mode == Mode::Paste {
            if let Some(pasted) = &mut self.paste {
                slider(ui, "Opacity", &mut pasted.opacity, 0);
            }
        } else {
            slider(ui, "Strength", &mut next.strength, 1);
        }
        self.change(ui.ctx(), next);
        if let Some(error) = &self.paste_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        read_paste
    }

    pub(crate) fn paint(&self, painter: &egui::Painter, image: Rect, selection: Rect) {
        if !self.active() {
            return;
        }
        if self.settings.mode == Mode::Paste
            && let Some(paste) = &self.paste
        {
            painter.image(
                paste.texture.id(),
                selection,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE.gamma_multiply(paste.opacity as f32 / 100.),
            );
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
        painter.add(mesh);
    }

    pub(crate) fn apply(&self, image: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32) {
        if self.settings.mode == Mode::Paste {
            if let Some(paste) = &self.paste {
                paste.composite(image, x, y, w, h);
            }
            return;
        }
        let small = &self.filtered;
        let scale = egui::vec2(
            small.width() as f32 / image.width() as f32,
            small.height() as f32 / image.height() as f32,
        );
        let max = egui::vec2((small.width() - 1) as f32, (small.height() - 1) as f32);
        let inset = w.min(h) as f32 * SOFT_EDGE;
        for row in 0..h {
            for col in 0..w {
                let (i, j) = (x + col, y + row);
                let pixel = &mut image[(i, j)];
                if self.settings.mode == Mode::Light {
                    let edge = row.min(h - row - 1).min(col.min(w - col - 1));
                    self.settings
                        .tone(pixel, ((edge as f32 + 0.5) / inset).min(1.));
                    continue;
                }
                let center = (egui::vec2(i as f32, j as f32) + egui::Vec2::splat(0.5)) * scale;
                let color = if self.settings.mode == Mode::Pixelate {
                    let p = center.min(max);
                    small[(p.x as u32, p.y as u32)]
                } else {
                    let p = (center - egui::Vec2::splat(0.5)).clamp(egui::Vec2::ZERO, max);
                    imageops::interpolate_bilinear(small, p.x, p.y).unwrap()
                };
                pixel.0[..3].copy_from_slice(&color.0[..3]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
