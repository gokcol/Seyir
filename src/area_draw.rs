//! Lasso and pen tools for touch, mouse and trackpad. A finished drawing becomes an ordinary
//! transparent insert, so all the existing area transforms work on it.
use super::*;
use resvg::tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Transform};

struct StrokePath {
    points: Vec<Pos2>,
    rgb: [u8; 3],
    width: f32,
}

pub(super) struct Ink {
    strokes: Vec<StrokePath>,
    width: f32,
    rgb: [u8; 3],
    down: bool,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            strokes: vec![],
            width: 6.,
            rgb: [237, 79, 61],
            down: false,
        }
    }
}

impl Ink {
    pub(super) fn pending(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub(super) fn input(&mut self, ui: &egui::Ui, response: &egui::Response, image: Rect) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let (start, pos, held, cancel) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.multi_touch().is_some()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
            )
        });
        if cancel {
            if self.down {
                self.strokes.pop();
            }
            self.down = false;
            return;
        }
        if (response.drag_started_by(egui::PointerButton::Primary) || response.clicked())
            && let Some(p) = start.or(response.interact_pointer_pos())
        {
            self.strokes.push(StrokePath {
                points: vec![to_image(image, p)],
                rgb: self.rgb,
                width: self.width / image.size().min_elem().max(1.),
            });
            self.down = true;
        }
        if self.down
            && let Some(pos) = pos
            && let Some(stroke) = self.strokes.last_mut()
        {
            let p = to_image(image, pos);
            if ((p - *stroke.points.last().unwrap()) * image.size()).length_sq() >= 0.25 {
                stroke.points.push(p);
            }
        }
        if !held {
            self.down = false;
        }
    }

    pub(super) fn paint(&self, ui: &egui::Ui, image: Rect) {
        let painter = ui.painter().with_clip_rect(image);
        for stroke in &self.strokes {
            let width = stroke.width * image.size().min_elem();
            let [r, g, b] = stroke.rgb;
            let color = Color32::from_rgb(r, g, b);
            let points: Vec<_> = stroke
                .points
                .iter()
                .map(|p| image.min + p.to_vec2() * image.size())
                .collect();
            painter.circle_filled(points[0], width * 0.5, color);
            if points.len() > 1 {
                painter.circle_filled(*points.last().unwrap(), width * 0.5, color);
                painter.add(egui::Shape::line(points, Stroke::new(width, color)));
            }
        }
    }

    // Draw into a tightly cropped transparent bitmap, never onto the photo.
    fn rasterize(&self, size: [u32; 2]) -> Option<(Rect, image::RgbaImage)> {
        let dims = vec2(size[0] as f32, size[1] as f32);
        let mut bounds = Rect::NOTHING;
        for path in &self.strokes {
            let pad = path.width * dims.min_elem() * 0.5 + 1.;
            let rect = Rect::from_points(&path.points);
            bounds = bounds.union(
                Rect::from_min_max(
                    (rect.min.to_vec2() * dims).to_pos2(),
                    (rect.max.to_vec2() * dims).to_pos2(),
                )
                .expand(pad),
            );
        }
        if !bounds.is_positive() {
            return None;
        }
        let min = bounds.min.to_vec2().floor().max(Vec2::ZERO);
        let max = bounds.max.to_vec2().ceil().min(dims);
        let scale = (4096. / (max - min).max_elem()).min(1.);
        let span = ((max - min) * scale).round().max(Vec2::splat(1.));
        let mut bitmap = Pixmap::new(span.x as u32, span.y as u32)?;
        for path in &self.strokes {
            let mut brush = Paint::default();
            let [r, g, b] = path.rgb;
            brush.set_color_rgba8(r, g, b, 255);
            let mut builder = PathBuilder::new();
            let first = (path.points[0].to_vec2() * dims - min) * scale;
            builder.move_to(first.x, first.y);
            for p in &path.points[1..] {
                let q = (p.to_vec2() * dims - min) * scale;
                builder.line_to(q.x, q.y);
            }
            let width = (path.width * dims.min_elem() * scale).max(1.);
            if path.points.len() == 1 {
                let circle = PathBuilder::from_circle(first.x, first.y, width * 0.5)?;
                bitmap.fill_path(
                    &circle,
                    &brush,
                    resvg::tiny_skia::FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            } else {
                bitmap.stroke_path(
                    &builder.finish()?,
                    &brush,
                    &resvg::tiny_skia::Stroke {
                        width,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        let mut bytes = bitmap.take();
        for px in bytes.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a != 0 && a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some((
            Rect::from_min_max((min / dims).to_pos2(), (max / dims).to_pos2()),
            image::RgbaImage::from_raw(span.x as u32, span.y as u32, bytes)?,
        ))
    }
}

impl CropSelection {
    pub(super) fn pen_controls(&mut self, ui: &mut egui::Ui, size: [u32; 2]) {
        let ink = self.ink.as_mut().unwrap();
        let mut accept = false;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Draw"));
            ui.label(tr("Color"));
            crate::theme::color_picker(ui, &mut ink.rgb);
            ui.label(tr("Brush size"));
            let pen = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut ink.width, 1.0..=48.0).step_by(1.),
                142.,
            );
            if theme::repeat_click(ui, &pen) {
                ink.width = 6.;
            }
            if ui
                .add_enabled(ink.pending(), ActionButton::new(Glyph::Undo, "Undo stroke"))
                .clicked()
            {
                ink.strokes.pop();
            }
            accept = ui
                .add_enabled(ink.pending(), ActionButton::new(Glyph::Check, "Done"))
                .clicked();
            cancel = ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked();
        });
        if cancel {
            self.ink = None;
        } else if accept && let Some((rect, pixels)) = ink.rasterize(size) {
            self.ink = None;
            if self.areas[self.active].effect.active() {
                self.add_area(false);
            }
            let area = &mut self.areas[self.active];
            area.effect = area.effect.fresh();
            area.effect.set_ink(ui.ctx(), pixels);
            area.rect = rect;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::touch_events::primary_touch,
        viewer::region_effect::{Mode, Shape},
    };
    use egui::{Event, TouchPhase};
    use image::{Rgba, RgbaImage};

    struct Editor {
        ctx: egui::Context,
        crop: CropSelection,
    }

    impl Editor {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let mut crop = CropSelection::new(0.);
            let src = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
            crop.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Fill).unwrap());
            Self { ctx, crop }
        }
        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.input(egui::RawInput {
                events,
                ..Default::default()
            })
        }
        fn input(&mut self, input: egui::RawInput) -> egui::FullOutput {
            self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 760.))),
                    ..input
                },
                |ctx| {
                    assert!(
                        self.crop
                            .show(ctx, egui::TextureId::Managed(12345), [400, 300])
                            .is_none()
                    );
                },
            )
        }
        fn label(&mut self, name: &str) -> Option<Pos2> {
            self.frame(vec![]);
            self.frame(vec![])
                .shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
        }
        fn tap(&mut self, name: &str) {
            let p = self.label(name).unwrap_or_else(|| panic!("Missing {name}"));
            for phase in [TouchPhase::Start, TouchPhase::End] {
                self.frame(primary_touch(phase, p));
            }
        }
        fn trace(&mut self, points: &[Pos2]) {
            self.frame(primary_touch(TouchPhase::Start, points[0]));
            for p in &points[1..] {
                self.frame(primary_touch(TouchPhase::Move, *p));
            }
            self.frame(primary_touch(TouchPhase::End, *points.last().unwrap()));
        }
    }

    #[test]
    fn edit_area_touch_trace_and_ink_are_separate_and_can_undo_strokes() {
        let mut ed = Editor::new();
        ed.tap("Select Area");
        ed.tap("Draw");
        assert!(ed.crop.drawing.is_some());
        ed.trace(&[
            pos2(381., 282.),
            pos2(618., 300.),
            pos2(605., 479.),
            pos2(390., 465.),
        ]);
        assert!(ed.crop.drawing.is_none());
        assert!(matches!(ed.crop.areas[0].effect.shape, Shape::Freehand(_)));
        ed.tap("Insert");
        ed.tap("Draw");
        assert!(ed.crop.ink.is_some());
        ed.trace(&[pos2(387., 311.), pos2(581., 413.), pos2(612., 338.)]);
        assert!(ed.crop.ink.as_ref().unwrap().pending());
        ed.tap("Undo stroke");
        assert!(!ed.crop.ink.as_ref().unwrap().pending());
        ed.trace(&[pos2(392., 310.), pos2(530., 418.), pos2(617., 326.)]);
        ed.tap("Done");
        assert!(ed.crop.ink.is_none());
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.areas[1].effect.description().1, "Draw");
        ed.crop.areas[0].visible = false;
        let out = ed.crop.apply_areas(RgbaImage::new(400, 300));
        assert!(out.pixels().any(|p| p[0] == 237 && p[3] > 240));
        assert_eq!(out[(0, 0)][3], 0);
    }

    #[test]
    fn mouse_can_trace_a_selection_and_insert_a_drawing_without_touch() {
        let mut ed = Editor::new();
        fn drag(ed: &mut Editor, points: &[Pos2]) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            ed.frame(vec![
                Event::PointerMoved(points[0]),
                button(points[0], true),
            ]);
            for &p in &points[1..] {
                ed.frame(vec![Event::PointerMoved(p)]);
            }
            ed.frame(vec![button(*points.last().unwrap(), false)]);
        }
        fn click(ed: &mut Editor, name: &str) {
            let pos = ed.label(name).unwrap_or_else(|| panic!("Missing {name}"));
            drag(ed, &[pos]);
        }
        click(&mut ed, "Select Area");
        click(&mut ed, "Draw");
        drag(
            &mut ed,
            &[
                pos2(380., 290.),
                pos2(610., 300.),
                pos2(550., 460.),
                pos2(390., 465.),
            ],
        );
        assert!(matches!(ed.crop.areas[0].effect.shape, Shape::Freehand(_)));
        assert!(ed.crop.drawing.is_none());
        click(&mut ed, "Insert");
        click(&mut ed, "Draw");
        drag(
            &mut ed,
            &[pos2(390., 390.), pos2(500., 430.), pos2(620., 300.)],
        );
        click(&mut ed, "Done");
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.areas[ed.crop.active].effect.description().1, "Draw");
        assert!(!ed.ctx.input(|i| i.has_touch_screen()));
    }

    #[test]
    fn only_the_active_outline_persists_after_lift_and_focus_loss() {
        let mut ed = Editor::new();
        ed.crop.add_area(true);
        for (idx, area) in ed.crop.areas.iter_mut().enumerate() {
            area.rect = Rect::from_center_size(pos2(0.25 + idx as f32 * 0.5, 0.5), vec2(0.3, 0.25));
            area.effect.shape = Shape::Ellipse;
        }
        ed.frame(vec![]);
        let first = ed.frame(vec![]);
        let image = first
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .unwrap();
        let counts = |out: &egui::FullOutput| {
            let mut ellipses = 0;
            for s in &out.shapes {
                match &s.shape {
                    egui::Shape::Ellipse(e) if image.contains(e.center) => ellipses += 1,
                    egui::Shape::Path(path)
                        if path.closed
                            && path.points.len() == 4
                            && image.contains(path.points[0]) =>
                    {
                        panic!("extra selection rectangle")
                    }
                    _ => {}
                }
            }
            ellipses
        };
        // Two contrast strokes on one ellipse. The inactive area has no guide.
        assert_eq!(counts(&first), 2);
        let over = ed.frame(vec![Event::PointerMoved(
            image.center() + vec2(0.25 * image.width(), 0.),
        )]);
        assert_eq!(counts(&over), 2);
        let away = ed.frame(vec![Event::PointerMoved(
            image.center() - vec2(0.25 * image.width(), 0.),
        )]);
        assert_eq!(counts(&away), 2);
        let p = image.center() - vec2(0.25 * image.width(), 0.);
        ed.trace(&[p]);
        assert_eq!(ed.crop.active, 0);
        let idle = ed.input(egui::RawInput {
            time: Some(10.),
            focused: false,
            events: vec![Event::PointerGone, Event::WindowFocused(false)],
            ..Default::default()
        });
        assert_eq!(counts(&idle), 2);
        assert!(idle.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Ellipse(e) if e.center.distance(p) < 1.)));
        ed.crop.areas[0].visible = false;
        assert_eq!(counts(&ed.frame(vec![])), 0);
    }

    #[test]
    fn edit_area_handle_turns_ellipse_and_keeps_photo_coordinates() {
        let mut ed = Editor::new();
        ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.5, 0.5), vec2(0.5, 0.2));
        ed.crop.areas[0].effect.shape = Shape::Ellipse;
        ed.frame(vec![]);
        let image = ed
            .frame(vec![])
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .unwrap();
        let (_, start) = ed.crop.areas[0].knob(image, [400, 300]);
        let end = image.center() + vec2(120., 0.);
        ed.trace(&[start, end]);
        let a = &ed.crop.areas[0];
        assert!(
            (a.effect.rotation - 90.).abs() < 0.2,
            "{}",
            a.effect.rotation
        );
        assert!(a.contains([400, 300], pos2(0.5, 0.28)));
        assert!(!a.contains([400, 300], pos2(0.28, 0.5)));
        let photo = RgbaImage::from_fn(400, 300, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let out = ed.crop.apply_areas(photo.clone());
        assert_eq!(photo[(120, 150)], out[(120, 150)]);
        assert_ne!(photo[(200, 80)], out[(200, 80)]);
    }
}
