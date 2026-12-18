//! Draw only the visible full-resolution tiles when the canvas has a reduced preview.
//! One source-pixel gutter keeps bilinear filtering continuous at tile boundaries.
use super::{Layer, Quad};
use eframe::egui::{self, Pos2, Rect, Vec2, vec2};
use image::RgbaImage;
use std::collections::HashMap;

const SIDE: u32 = 512;
const LIMIT: u32 = 64; // up to 16 MP of detail per visible pane

#[derive(Default)]
pub(super) struct Tiles {
    texture: Option<egui::TextureId>,
    visible: HashMap<(u32, u32), egui::TextureHandle>,
}

impl Quad {
    fn source_point(&self, point: Pos2, scale: Vec2) -> Pos2 {
        let delta = point - self.center;
        let x = delta.x * self.cos + delta.y * self.sin;
        let y = delta.y * self.cos - delta.x * self.sin;
        ((vec2(x, y) + self.half) / scale).to_pos2()
    }
    fn tile(&self, pixels: Rect, scale: Vec2) -> Quad {
        let delta = pixels.center().to_vec2() * scale - self.half;
        Quad {
            center: self.center
                + vec2(
                    delta.x * self.cos - delta.y * self.sin,
                    delta.x * self.sin + delta.y * self.cos,
                ),
            half: pixels.size() * scale * 0.5,
            sin: self.sin,
            cos: self.cos,
        }
    }
}

impl Tiles {
    pub(super) fn paint(
        &mut self,
        ui: &egui::Ui,
        quad: &Quad,
        layer: Layer,
        texture: egui::TextureId,
        detail: Option<(&RgbaImage, usize)>,
    ) {
        if self.texture != Some(texture) {
            self.visible.clear();
            self.texture = Some(texture);
        }
        let Some((pixels, preview_width)) = detail else {
            self.visible.clear();
            quad.draw(ui, texture, layer);
            return;
        };
        let (w, h) = pixels.dimensions();
        let scale = quad.half * 2. / vec2(w as f32, h as f32);
        if quad.half.x * 2. * ui.ctx().pixels_per_point() <= preview_width as f32
            || layer.opacity < 1.
        {
            self.visible.clear();
            quad.draw(ui, texture, layer);
            return;
        }
        let clip = layer.clip;
        let bounds = Rect::from_points(
            &[
                clip.left_top(),
                clip.right_top(),
                clip.left_bottom(),
                clip.right_bottom(),
            ]
            .map(|p| quad.source_point(p, scale)),
        );
        let range = |min: f32, max: f32, n: u32| {
            (min.max(0.) as u32).min(n) / SIDE..(max.ceil() as u32).min(n).div_ceil(SIDE)
        };
        let cols = range(bounds.min.x, bounds.max.x, w);
        let rows = range(bounds.min.y, bounds.max.y, h);
        if rows.len() * cols.len() > LIMIT as usize {
            self.visible.clear();
            quad.draw(ui, texture, layer);
            return;
        }
        self.visible
            .retain(|(x, y), _| cols.contains(x) && rows.contains(y));
        for y in rows {
            for x in cols.clone() {
                let (left, top) = (x * SIDE, y * SIDE);
                let (right, bottom) = ((left + SIDE).min(w), (top + SIDE).min(h));
                let (sx, sy) = (left.saturating_sub(1), top.saturating_sub(1));
                let (tw, th) = ((right + 1).min(w) - sx, (bottom + 1).min(h) - sy);
                let piece = self.visible.entry((x, y)).or_insert_with(|| {
                    let cropped = image::imageops::crop_imm(pixels, sx, sy, tw, th).to_image();
                    ui.ctx().load_texture(
                        "Seyir detail",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [tw as usize, th as usize],
                            cropped.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    )
                });
                let uv =
                    |x, y| egui::pos2((x - sx) as f32 / tw as f32, (y - sy) as f32 / th as f32);
                let part = Rect::from_min_max(
                    egui::pos2(left as f32, top as f32),
                    egui::pos2(right as f32, bottom as f32),
                );
                quad.tile(part, scale).draw_uv(
                    ui,
                    piece.id(),
                    layer,
                    Rect::from_min_max(uv(left, top), uv(right, bottom)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_panorama_tiles_stay_aligned_and_reuse_textures() {
        let mut cache = Tiles::default();
        let image = RgbaImage::new(12000, 88);
        let ctx = egui::Context::default();
        let view = Rect::from_min_size(Pos2::ZERO, vec2(640., 480.));
        let (sin, cos) = 0.41_f32.sin_cos();
        let quad = Quad {
            center: view.center(),
            half: vec2(6000., 44.),
            sin,
            cos,
        };
        let part = Rect::from_min_max(egui::pos2(5500., 0.), egui::pos2(6012., 88.));
        let tile = quad.tile(part, Vec2::splat(1.));
        assert!(
            quad.source_point(tile.center, Vec2::splat(1.))
                .distance(part.center())
                < 0.01
        );
        let draw = |cache: &mut Tiles, id| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    cache.paint(
                        ui,
                        &quad,
                        Layer::new(view),
                        egui::TextureId::User(id),
                        Some((&image, 1024)),
                    );
                });
            });
            cache.visible.values().map(|t| t.id()).collect::<Vec<_>>()
        };
        let ids = draw(&mut cache, 99);
        assert!((1..=4).contains(&ids.len()));
        assert_eq!(ids, draw(&mut cache, 99));
        assert!(draw(&mut cache, 100).iter().all(|id| !ids.contains(id)));
    }
}
