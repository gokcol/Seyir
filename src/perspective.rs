//! Four-point perspective correction. The preview and final edit share one
//! inverse mapping so a pending canvas rotation never costs a second resample.
use super::{Viewer, canvas, egui, load_texture, output, panel_memory, panel_ui};
use crate::{i18n::tr, theme};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use image::RgbaImage;
use panel_ui::{ActionButton, Glyph};

const FULL: [Pos2; 4] = [pos2(0., 0.), pos2(1., 0.), pos2(1., 1.), pos2(0., 1.)];

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Correction {
    // Clockwise from top left in the rotated image's unit rectangle.
    points: [Pos2; 4],
    angle: f32,
}

// Map the unit output rectangle to the selected quadrilateral. Unlike a
// bilinear warp, this keeps straight lines straight throughout the image.
struct Projection {
    x: [f64; 3],
    y: [f64; 3],
    g: f64,
    h: f64,
}

impl Projection {
    fn new(points: [Pos2; 4]) -> Self {
        let [a, b, c, d] = points.map(|p| [f64::from(p.x), f64::from(p.y)]);
        let cross = |x: [f64; 2], y: [f64; 2]| x[0] * y[1] - x[1] * y[0];
        let u = [b[0] - c[0], b[1] - c[1]];
        let v = [d[0] - c[0], d[1] - c[1]];
        let w = [a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]];
        let det = cross(u, v);
        let g = cross(w, v) / det;
        let h = cross(u, w) / det;
        let axis = |i: usize| [(1. + g) * b[i] - a[i], (1. + h) * d[i] - a[i], a[i]];
        Self {
            x: axis(0),
            y: axis(1),
            g,
            h,
        }
    }

    fn at(&self, u: f64, v: f64) -> (f64, f64) {
        let z = 1. + self.g * u + self.h * v;
        let axis = |[a, b, c]: [f64; 3]| (a * u + b * v + c) / z;
        (axis(self.x), axis(self.y))
    }
}

impl Correction {
    pub(super) fn valid(&self) -> bool {
        self.angle.is_finite()
            && self.angle.abs() <= 360.
            && self
                .points
                .iter()
                .all(|p| Rect::from_min_max(FULL[0], FULL[2]).contains(*p))
            && Self::convex(&self.points)
    }

    fn convex(points: &[Pos2; 4]) -> bool {
        (0..4).all(|i| {
            let u = points[(i + 1) % 4] - points[i];
            let v = points[(i + 2) % 4] - points[i];
            u.x * v.y - u.y * v.x > 0.0001
        })
    }
    fn move_corner(&mut self, index: usize, to: Pos2) {
        let mut points = self.points;
        points[index] = to.clamp(Pos2::ZERO, pos2(1., 1.));
        // Never let an edge collapse or fold over the opposite edge.
        if Self::convex(&points) {
            self.points = points;
        }
    }

    pub(super) fn dimensions(self, source: (u32, u32)) -> (u32, u32) {
        let (w, h) = canvas::oriented_size(source, self.angle);
        let [a, b, c, d] = self.points.map(|p| p.to_vec2() * vec2(w as f32, h as f32));
        // Keep detail on the nearer (longer) edges without exceeding Seyir's
        // normal pixel budget on heavily skewed or panoramic selections.
        let side = |a: Vec2, b: Vec2| a.length().max(b.length()).round().max(1.) as u32;
        let dims = (side(b - a, c - d), side(d - a, c - b));
        bounded(dims, output::max_long_edge(dims))
    }

    pub(super) fn render(self, source: &RgbaImage) -> Result<RgbaImage, String> {
        let size = self.dimensions(source.dimensions());
        crate::decode::validate_dimensions(size.0, size.1)?;
        Ok(self.sample(source, size))
    }

    fn sample(self, source: &RgbaImage, (width, height): (u32, u32)) -> RgbaImage {
        let mapping = Projection::new(self.points);
        let (w, h) = canvas::oriented_size(source.dimensions(), self.angle);
        let (w, h) = (f64::from(w), f64::from(h));
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        let cx = (f64::from(source.width()) - 1.) / 2.;
        let cy = (f64::from(source.height()) - 1.) / 2.;
        RgbaImage::from_fn(width, height, |x, y| {
            let u = (f64::from(x) + 0.5) / f64::from(width);
            let v = (f64::from(y) + 0.5) / f64::from(height);
            let (x, y) = mapping.at(u, v);
            let x = (x * w).clamp(0.5, w - 0.5) - w / 2.;
            let y = (y * h).clamp(0.5, h - 0.5) - h / 2.;
            canvas::sample(source, x * cos + y * sin + cx, -x * sin + y * cos + cy)
        })
    }
}

fn bounded(dims: (u32, u32), limit: u32) -> (u32, u32) {
    if dims.0.max(dims.1) <= limit {
        return dims;
    }
    output::scaled_dimensions(
        dims,
        output::Size::Fit {
            width: limit,
            height: limit,
        },
    )
    .expect("positive bounds")
}

pub(super) struct Session {
    revision: Option<(
        super::image_edit::steps::Revision,
        (std::sync::Arc<super::Decoded>, egui::TextureHandle),
    )>,
    edit: Correction,
    preview: Option<(Correction, egui::TextureHandle)>,
    grab_offset: Vec2,
}

impl Session {
    fn stage_size(ctx: &egui::Context) -> Vec2 {
        let screen = ctx.content_rect().size();
        vec2(
            (screen.x - 52.).clamp(340., 1120.),
            (screen.y - 162.).clamp(130., 740.),
        )
    }

    pub(super) fn changed(&self) -> bool {
        self.edit.points != FULL
    }

    fn handles(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let size = if theme::touch(ui.ctx()) { 44. } else { 32. };
        let screen = |p: Pos2| rect.min + p.to_vec2() * rect.size();
        let mut active = None;
        for (i, point) in self.edit.points.into_iter().enumerate() {
            let center = screen(point);
            let response = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(size)),
                    ui.id().with(("perspective-corner", i)),
                    Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab);
            if response.hovered() || response.dragged() {
                active = Some(i);
            }
            if response.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(center);
                self.grab_offset = center - origin;
            }
            if (response.dragged() || response.drag_stopped())
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let p = (pointer + self.grab_offset - rect.min) / rect.size();
                self.edit.move_corner(i, p.to_pos2());
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        let painter = ui.painter();
        let accent = ui.visuals().selection.stroke.color;
        let corners = self.edit.points.map(screen);
        painter.add(egui::Shape::convex_polygon(
            corners.to_vec(),
            Color32::TRANSPARENT,
            Stroke::new(3_f32, Color32::from_black_alpha(180)),
        ));
        painter.add(egui::Shape::closed_line(
            corners.to_vec(),
            Stroke::new(1.5_f32, Color32::WHITE),
        ));
        let projection = Projection::new(self.edit.points);
        let at = |u, v| {
            let (x, y) = projection.at(u, v);
            screen(pos2(x as f32, y as f32))
        };
        for t in [1. / 3., 2. / 3.] {
            for line in [[at(t, 0.), at(t, 1.)], [at(0., t), at(1., t)]] {
                painter.line_segment(line, Stroke::new(2_f32, Color32::from_black_alpha(110)));
                painter.line_segment(line, Stroke::new(1_f32, Color32::from_white_alpha(200)));
            }
        }
        for (i, corner) in corners.into_iter().enumerate() {
            let radius = if active == Some(i) { 9. } else { 7. };
            painter.circle_filled(corner, radius + 1., Color32::from_black_alpha(160));
            painter.circle_filled(corner, radius, Color32::WHITE);
            painter.circle_filled(corner, radius - 2.5, accent);
        }
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &RgbaImage,
        texture: &egui::TextureHandle,
    ) -> bool {
        let size = Self::stage_size(ui.ctx());
        ui.set_width(size.x);
        ui.spacing_mut().item_spacing.y = 9.;
        panel_ui::dialog_title(
            ui,
            Glyph::Polygon,
            "Perspective",
            Some(tr(
                "Drag the four corners to straighten a document or photo.",
            )),
        );
        let (stage, _) = ui.allocate_exact_size(size, Sense::hover());
        let split = stage.left() + stage.width() * 0.66;
        let left = stage.with_max_x(split - 5.);
        let right = stage.with_min_x(split + 5.);
        ui.painter().rect_filled(left, 9, theme::canvas(ui.ctx()));
        ui.painter()
            .rect_filled(right, 9, ui.visuals().selection.bg_fill);
        let (w, h) = canvas::oriented_size(source.dimensions(), self.edit.angle);
        let oriented = vec2(w as f32, h as f32);
        let inset = if theme::touch(ui.ctx()) { 22. } else { 16. };
        let scale = (left.shrink(inset).size() / oriented).min_elem();
        let pixels = vec2(source.width() as f32, source.height() as f32);
        egui::Image::new(texture)
            .rotate(self.edit.angle.to_radians(), Vec2::splat(0.5))
            .paint_at(ui, Rect::from_center_size(left.center(), pixels * scale));
        self.handles(ui, Rect::from_center_size(left.center(), oriented * scale));

        let dims = self.edit.dimensions(source.dimensions());
        if self
            .preview
            .as_ref()
            .is_none_or(|(old, _)| *old != self.edit)
        {
            let image = self.edit.sample(source, bounded(dims, 352));
            self.preview = Some((
                self.edit,
                load_texture(ui.ctx(), "perspective-preview", &image),
            ));
        }
        let (_, preview) = self.preview.as_ref().expect("initial preview");
        let fit = right.shrink2(vec2(12., 35.));
        let target = vec2(dims.0 as f32, dims.1 as f32);
        let target = target * (fit.size() / target).min_elem();
        egui::Image::new(preview).paint_at(ui, Rect::from_center_size(fit.center(), target));
        for (center, text) in [
            (right.center_top() + vec2(0., 18.), tr("Preview").to_owned()),
            (
                right.center_bottom() - vec2(0., 18.),
                format!("{} × {} px", dims.0, dims.1),
            ),
        ] {
            let font = FontId::proportional(theme::caption_size(ui, &text, 13., fit.width()));
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                text,
                font,
                ui.visuals().text_color(),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.changed(), ActionButton::new(Glyph::Refresh, "Reset"))
                .clicked()
            {
                self.edit.points = FULL;
                ui.ctx().request_repaint();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply = ui
                    .add_enabled(
                        self.changed(),
                        ActionButton::new(Glyph::Check, "Apply").active(true),
                    )
                    .clicked();
                if panel_ui::dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                    ui.close();
                }
                apply
            })
            .inner
        })
        .inner
    }
}

impl Viewer {
    pub(super) fn start_perspective(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() {
            return;
        }
        self.stop_slideshow(ctx);
        self.editing_image = true;
        self.perspective = Some(Session {
            revision: None,
            edit: Correction {
                points: FULL,
                angle: self.canvas.angle,
            },
            preview: None,
            grab_offset: Vec2::ZERO,
        });
    }

    pub(super) fn revise_perspective(
        &mut self,
        revision: super::image_edit::steps::Revision,
        photo: (std::sync::Arc<super::Decoded>, egui::TextureHandle),
        edit: Correction,
    ) {
        self.perspective = Some(Session {
            revision: Some((revision, photo)),
            edit,
            preview: None,
            grab_offset: Vec2::ZERO,
        });
    }

    pub(super) fn show_perspective(&mut self, ctx: &egui::Context) {
        let confirming = self.confirming_preview();
        let (Some(session), Some((source, texture))) = (&mut self.perspective, &self.picture)
        else {
            return;
        };
        let anchor = panel_memory::Movable::new(ctx, "floating-perspective.json");
        let modal = egui::Modal::new("perspective".into())
            .area(
                anchor
                    .area("perspective")
                    .default_size(Session::stage_size(ctx) + vec2(30., 118.)),
            )
            .frame(theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                let source = session
                    .revision
                    .as_ref()
                    .map_or_else(|| (source.clone(), texture.clone()), |(_, p)| p.clone());
                let apply = session.show(ui, &source.0.pixels, &source.1);
                anchor.handle(ui);
                apply
            });
        anchor.remember(ctx, modal.response.rect);
        let changed = session.changed();
        if confirming || modal.should_close() {
            if !self.confirm_preview_exit(ctx, "Perspective", changed, changed) {
                return;
            }
        } else if !modal.inner {
            return;
        }
        let session = self.perspective.take().expect("open perspective");
        if let Some((revision, _)) = session.revision {
            let step = crate::crop::editable::Step::transform(
                super::image_edit::Operation::Perspective(session.edit),
            );
            self.revise_project(ctx, revision.replace(vec![step]));
        } else {
            self.apply_perspective(ctx, session.edit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Decoded, image_edit::click_dialog};
    use std::{sync::Arc, time::Instant};

    fn photo(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 180, 255]))
    }

    #[test]
    fn perspective_maps_all_corners_and_keeps_lines_straight() {
        let points = [
            pos2(0.22, 0.1),
            pos2(0.75, 0.04),
            pos2(1., 1.),
            pos2(0., 0.85),
        ];
        let map = Projection::new(points);
        for (p, expected) in FULL.into_iter().zip(points) {
            let (x, y) = map.at(p.x.into(), p.y.into());
            assert!((x - f64::from(expected.x)).abs() < 1e-9);
            assert!((y - f64::from(expected.y)).abs() < 1e-9);
        }
        let a = map.at(0., 0.);
        let b = map.at(0.65, 0.65);
        let c = map.at(1., 1.);
        assert!(((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() < 1e-9);
    }

    #[test]
    fn perspective_rejects_foldovers_and_limits_extreme_projections() {
        let mut edit = Correction {
            points: FULL,
            angle: 0.,
        };
        edit.move_corner(0, pos2(0.9, 0.9));
        edit.move_corner(1, FULL[2]);
        assert_eq!(edit.points, FULL);
        edit.move_corner(0, pos2(-2., 0.95));
        assert_eq!(edit.points[0], pos2(0., 0.95));
        for size in [(32768, 2000), (8192, 8192), (1, 1)] {
            let dims = edit.dimensions(size);
            crate::decode::validate_dimensions(dims.0, dims.1).unwrap();
        }
    }

    #[test]
    fn perspective_samples_rotated_pixels_once_and_respects_transparency() {
        let image = photo(8, 6);
        for angle in [0., 90., -90., 180., 31.] {
            let edit = Correction {
                points: FULL,
                angle,
            };
            assert_eq!(
                edit.render(&image).unwrap(),
                canvas::oriented_pixels(&image, angle).unwrap()
            );
        }
        let mut edit = Correction {
            points: FULL,
            angle: 90.,
        };
        edit.move_corner(0, pos2(0., 0.25));
        edit.move_corner(1, pos2(1., 0.25));
        let rotated = image::imageops::rotate90(&image);
        assert_eq!(
            edit.render(&image).unwrap(),
            image::imageops::crop_imm(&rotated, 0, 2, 6, 6).to_image()
        );
        let image = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                image::Rgba([255, 0, 0, 0])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let edit = Correction {
            points: FULL,
            angle: 0.,
        };
        assert_eq!(edit.sample(&image, (1, 1))[(0, 0)].0, [0, 0, 255, 128]);
    }

    fn setup(ctx: &egui::Context) -> Viewer {
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: photo(480, 320),
            format: "PNG".into(),
        });
        // The viewer texture is intentionally lower resolution than the source.
        viewer.picture = Some((
            source.clone(),
            load_texture(ctx, "thumbnail", &photo(48, 32)),
        ));
        viewer.original = Some(source);
        viewer.start_perspective(ctx);
        viewer
    }

    fn frame(
        viewer: &mut Viewer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| viewer.show_perspective(ctx),
        );
        // A new egui Area is measured invisibly before its first visible frame.
        if out
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
        {
            let dialog = ctx.read_response("perspective".into()).unwrap();
            assert!(
                screen.expand(1.).contains_rect(dialog.rect),
                "{:?}",
                dialog.rect
            );
        }
        out
    }

    #[test]
    fn perspective_drag_updates_preview_and_apply_is_a_single_full_size_undo() {
        let ctx = egui::Context::default();
        let mut viewer = setup(&ctx);
        let original = viewer.original.clone().unwrap();
        for style in [egui::Visuals::light(), egui::Visuals::dark()] {
            ctx.set_visuals(style);
            frame(&mut viewer, &ctx, vec![]);
        }
        let out = frame(&mut viewer, &ctx, vec![]);
        let corners: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle) if circle.radius == 7. => Some(circle.center),
                _ => None,
            })
            .collect();
        assert_eq!(corners.len(), 4);
        let preview = |v: &Viewer| {
            v.perspective
                .as_ref()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .1
                .id()
        };
        let before = preview(&viewer);
        let start = corners[0];
        let end = start + vec2(38., 44.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut viewer, &ctx, vec![egui::Event::PointerMoved(start)]);
        frame(&mut viewer, &ctx, vec![button(start, true)]);
        frame(&mut viewer, &ctx, vec![egui::Event::PointerMoved(end)]);
        let after = preview(&viewer);
        assert_ne!(before, after);
        frame(&mut viewer, &ctx, vec![button(end, false)]);
        assert_eq!(preview(&viewer), after);
        assert!(!viewer.has_pixel_edits());
        let edit = viewer.perspective.as_ref().unwrap().edit;
        let expected = edit.render(&original.pixels).unwrap();
        assert!(expected.width() > 352);
        click_dialog(&mut viewer, &ctx, Viewer::show_perspective, "Apply");
        assert!(viewer.perspective.is_none());
        let start = Instant::now();
        while viewer.editing_image {
            viewer.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
        viewer.step_edit_history(false);
        assert!(!viewer.edit_history.can_undo());
        assert!(Arc::ptr_eq(&original, &viewer.picture.as_ref().unwrap().0));
        viewer.step_edit_history(true);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
    }

    #[test]
    fn perspective_reset_and_cancel_leave_original_untouched() {
        let ctx = egui::Context::default();
        let mut viewer = setup(&ctx);
        viewer
            .perspective
            .as_mut()
            .unwrap()
            .edit
            .move_corner(1, pos2(0.75, 0.05));
        click_dialog(&mut viewer, &ctx, Viewer::show_perspective, "Cancel");
        assert!(viewer.confirming_preview());
        click_dialog(&mut viewer, &ctx, Viewer::show_perspective, "Keep editing");
        assert!(viewer.perspective.as_ref().unwrap().changed());
        click_dialog(&mut viewer, &ctx, Viewer::show_perspective, "Reset");
        assert!(!viewer.perspective.as_ref().unwrap().changed());
        click_dialog(&mut viewer, &ctx, Viewer::show_perspective, "Cancel");
        assert!(viewer.perspective.is_none() && !viewer.editing_image);
        assert!(!viewer.edit_history.can_undo() && !viewer.has_pixel_edits());
    }
}
