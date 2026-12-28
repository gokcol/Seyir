//! Copy and lift use the same visible, oriented composition as Apply. Selection
//! outlines, tool previews and areas outside the final crop stay out of exports.
use super::*;
use image::RgbaImage;

pub(super) struct Notice {
    message: String,
    until: f64,
    preview: Option<egui::TextureHandle>,
}

// Sample a tiny, bounded preview. The checkerboard never touches clipboard pixels.
fn copy_preview(pixels: &RgbaImage, dark: bool) -> egui::ColorImage {
    let (w, h) = pixels.dimensions();
    let scale = (88. / w as f32).min(56. / h as f32);
    let width = (w as f32 * scale).round().max(1.) as usize;
    let height = (h as f32 * scale).round().max(1.) as usize;
    let mut image = egui::ColorImage::filled([width, height], Color32::TRANSPARENT);
    for y in 0..height {
        for x in 0..width {
            let sx = ((2 * x + 1) * w as usize / (2 * width)) as u32;
            let sy = ((2 * y + 1) * h as usize / (2 * height)) as u32;
            let [r, g, b, a] = pixels[(sx, sy)].0;
            let base = if dark { 65_u16 } else { 195 };
            let tile = base + (((x / 8 + y / 8) % 2) as u16) * 35;
            let blend = |c: u8| {
                ((u16::from(c) * u16::from(a) + tile * (255 - u16::from(a)) + 127) / 255) as u8
            };
            image[(x, y)] = Color32::from_rgb(blend(r), blend(g), blend(b));
        }
    }
    image
}

impl CropSelection {
    pub(crate) fn can_extract(&self) -> bool {
        self.accepts_paste()
            && self.areas[self.active].visible
            && !self.areas[self.active].effect.unrestricted_healing()
            && !self.areas[self.active].effect.shape.empty()
    }

    pub(crate) fn extract_selection(&self, base: &RgbaImage) -> Result<(RgbaImage, Rect), String> {
        let empty = || "Empty selection".to_owned();
        if !self.can_extract() {
            return Err(empty());
        }
        let area = &self.areas[self.active];
        let image = self.render_areas(canvas::oriented_pixels(base, self.angle())?, true);
        let size = [image.width(), image.height()];
        let Some(CropAction::Apply {
            x,
            y,
            width,
            height,
        }) = pixel_bounds(area.fitted(size), size)
        else {
            return Err(empty());
        };
        let (mut pixels, [mut x, mut y, w, h]) = area.effect.extract(&image, [x, y, width, height]);
        if let Some(CropAction::Apply {
            x: left,
            y: top,
            width,
            height,
        }) = self.photo_crop.and_then(|r| pixel_bounds(r, size))
        {
            let (right, bottom) = ((x + w).min(left + width), (y + h).min(top + height));
            let (dx, dy) = (left.saturating_sub(x), top.saturating_sub(y));
            x += dx;
            y += dy;
            if x >= right || y >= bottom {
                return Err(empty());
            }
            pixels = image::imageops::crop_imm(&pixels, dx, dy, right - x, bottom - y).to_image();
        }
        if pixels.pixels().all(|p| p[3] == 0) {
            return Err(empty());
        }
        let dims = vec2(size[0] as f32, size[1] as f32);
        let rect = Rect::from_min_size(
            (vec2(x as f32, y as f32) / dims).to_pos2(),
            vec2(pixels.width() as f32, pixels.height() as f32) / dims,
        );
        Ok((pixels, rect))
    }

    pub(crate) fn lift(&mut self, ctx: &egui::Context, pixels: RgbaImage, rect: Rect) {
        self.begin_history();
        let mut effect = self.areas[self.active].effect.fresh();
        effect.paste(ctx, Ok(pixels));
        self.areas.push(Area {
            full: false,
            look: None,
            name: String::new(),
            locked: false,
            visible: true,
            rect,
            effect,
        });
        self.activate(self.areas.len() - 1);
        self.record_history(ctx);
    }

    pub(crate) fn notify(&mut self, ctx: &egui::Context, message: String) {
        self.notice = Some(Notice {
            message,
            until: ctx.input(|i| i.time) + 1.8,
            preview: None,
        });
        ctx.request_repaint();
    }

    pub(crate) fn notify_copy(&mut self, ctx: &egui::Context, pixels: &RgbaImage) {
        let (w, h) = pixels.dimensions();
        let preview = copy_preview(pixels, ctx.style().visuals.dark_mode);
        self.notice = Some(Notice {
            message: format!("{} · {w} × {h} px", tr("Selection copied")),
            until: ctx.input(|i| i.time) + 1.8,
            preview: Some(ctx.load_texture(
                "selection-copy-preview",
                preview,
                egui::TextureOptions::LINEAR,
            )),
        });
        ctx.request_repaint();
    }

    pub(super) fn show_notice(&mut self, ctx: &egui::Context) {
        if let Some(Notice {
            message,
            until,
            preview,
        }) = &self.notice
        {
            let remaining = *until - ctx.input(|i| i.time);
            if remaining <= 0. {
                self.notice = None;
                return;
            }
            egui::Area::new("selection-notice".into())
                .order(egui::Order::Foreground)
                .interactable(false)
                .anchor(egui::Align2::CENTER_TOP, vec2(0., 14.))
                .show(ctx, |ui| {
                    theme::notice(ctx).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if let Some(tex) = preview {
                                ui.image((tex.id(), tex.size_vec2() * 0.5));
                            }
                            ui.label(egui::RichText::new(tr(message)).size(13.))
                        })
                    })
                });
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::{Mode, Shape};
    use image::Rgba;

    #[test]
    fn copy_notice_shows_transparent_edges_and_expires_without_altering_pixels() {
        let pixels = RgbaImage::from_fn(200, 100, |x, _| {
            Rgba([125, 42, 99, if x < 100 { 0 } else { 255 }])
        });
        for dark in [false, true] {
            let image = copy_preview(&pixels, dark);
            assert_eq!(image.size, [88, 44]);
            assert_ne!(image[(0, 0)], image[(8, 0)]);
            assert_eq!(image[(87, 0)], Color32::from_rgb(125, 42, 99));
            assert_eq!(pixels[(0, 0)].0, [125, 42, 99, 0]);
        }
        let mut selection = CropSelection::new(0.);
        let ctx = egui::Context::default();
        selection.notify_copy(&ctx, &pixels);
        for (time, visible) in [(0.1, true), (2., false)] {
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| selection.show_notice(ctx),
            );
            assert_eq!(selection.notice.is_some(), visible);
        }
    }

    #[test]
    fn copy_selection_uses_visible_edits_original_resolution_orientation_and_final_crop() {
        let ctx = egui::Context::default();
        let mut editor = CropSelection::new(90.);
        let src = RgbaImage::from_fn(1200, 100, |x, y| Rgba([x as u8, y as u8, 25, 255]));
        editor.set_effect(RegionEffect::new(&ctx, &src, 90., Mode::Select).unwrap());
        editor.areas[0].rect = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        editor.add_area(false);
        editor.areas[1].effect.quick_tool(&ctx, Mode::Fill);
        editor.activate(0);
        editor.photo_crop = Some(Rect::from_min_max(pos2(0.1, 0.1), pos2(0.9, 0.9)));
        let (visible, rect) = editor.extract_selection(&src).unwrap();
        assert_eq!(visible.dimensions(), (80, 960));
        assert_eq!(rect.min, pos2(0.1, 0.1));
        assert_eq!(
            visible,
            editor.apply_areas(canvas::oriented_pixels(&src, 90.).unwrap())
        );
        editor.areas[1].visible = false;
        let (clean, _) = editor.extract_selection(&src).unwrap();
        assert_ne!(visible[(40, 480)], clean[(40, 480)]);
        assert_eq!(clean[(0, 0)], src[(120, 89)]);
        editor.areas[0].visible = false;
        assert!(editor.extract_selection(&src).is_err());
    }

    #[test]
    fn lift_creates_a_movable_alpha_insert_with_one_undo_step() {
        let ctx = egui::Context::default();
        let src = RgbaImage::from_fn(100, 100, |x, y| Rgba([x as u8, y as u8, 25, 255]));
        let mut editor = CropSelection::new(0.);
        editor.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Select).unwrap());
        editor.areas[0].effect.shape = Shape::Ellipse;
        let (pixels, rect) = editor.extract_selection(&src).unwrap();
        assert_eq!(pixels[(0, 0)].0, [0; 4]);
        assert_eq!(pixels[(20, 20)], src[(50, 50)]);
        assert!(!editor.can_step_area(false));
        editor.lift(&ctx, pixels, rect);
        assert_eq!(editor.active, 1);
        assert!(editor.areas[1].effect.has_insert());
        editor.step_area(&ctx, false);
        assert!(!editor.can_step_area(false));
        assert_eq!(editor.areas.len(), 1);
        editor.step_area(&ctx, true);
        editor.areas[1].rect = rect.translate(vec2(0.3, 0.));
        let result = editor.apply_areas(src.clone());
        assert_eq!(result[(50, 50)], src[(50, 50)]);
        assert_eq!(result[(80, 50)], src[(50, 50)]);
        assert_eq!(result[(60, 30)], src[(60, 30)]);
    }

    #[test]
    fn stacked_edits_clone_and_lift_round_trip_across_overlapping_areas() {
        let ctx = egui::Context::default();
        let src = RgbaImage::from_fn(120, 100, |x, y| Rgba([x as u8, y as u8, 25, 255]));
        let mut editor = CropSelection::new(0.);
        editor.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Fill).unwrap());
        for i in 0..24 {
            if i > 0 {
                editor.add_area(true);
            }
            let area = &mut editor.areas[i];
            area.rect = Rect::from_min_size(pos2(i as f32 * 0.02, 0.3), vec2(0.5, 0.6));
            area.visible = i % 5 != 0;
            area.effect.shape = Shape::Ellipse;
            if i == 0 {
                area.effect.add_step(&ctx, Mode::Mono);
            }
        }
        let e = &mut editor.areas[23].effect;
        e.add_step(&ctx, Mode::Stamp);
        e.sample_stamp(pos2(0.1, 0.1));
        e.stamp_at(pos2(0.5, 0.5), true);
        e.stamp_at(pos2(0.8, 0.5), false);
        e.add_step(&ctx, Mode::Pop);
        let (pixels, rect) = editor.extract_selection(&src).unwrap();
        editor.lift(&ctx, pixels, rect);
        let expected = editor.apply_areas(src.clone());
        let mut bytes = Vec::new();
        editable::write(&mut bytes, &src, &editor).unwrap();
        let (base, mut restored) = editable::read(&bytes[..], &ctx).unwrap();
        assert_eq!(restored.active, 24);
        assert_eq!(restored.apply_areas(base.clone()), expected);
        restored.areas[24].visible = false;
        restored.areas[23].effect.quick_tool(&ctx, Mode::Stamp);
        assert!(restored.areas[23].effect.stamp_source().is_some());
        assert_ne!(restored.apply_areas(base), src);
    }
}
