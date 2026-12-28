//! Edit the boundary in its own coordinate system. Keep the initial contour
//! for the whole drag so small moves don't accumulate rounding errors.
use super::*;
use crate::viewer::region_effect::Shape;
use egui::emath::Rot2;

#[derive(Default)]
pub(super) struct Modify {
    pub(super) enabled: bool,
    pub(super) eraser: Option<u8>,
    pub(super) last: Option<Pos2>,
    drag: Option<(Pos2, Handle, Rect, Shape)>,
}
#[derive(Clone, Copy)]
enum Handle {
    Box(Vec2),
    Point(usize, usize),
    Edge(usize, usize),
}
fn handles(shape: &Shape, display: Vec2) -> Vec<(Pos2, Handle)> {
    let mut out = vec![];
    if matches!(shape, Shape::Rectangle | Shape::Ellipse) {
        for (x, y) in [
            (-1., -1.),
            (0., -1.),
            (1., -1.),
            (1., 0.),
            (1., 1.),
            (0., 1.),
            (-1., 1.),
            (-1., 0.),
        ] {
            let dir = vec2(x, y);
            let d = if matches!(shape, Shape::Ellipse) {
                dir.normalized()
            } else {
                dir
            };
            out.push((pos2(0.5, 0.5) + d * 0.5, Handle::Box(dir)));
        }
    } else {
        for (r, ring) in shape.contours().iter().enumerate() {
            let mut prev = None;
            for (i, &p) in ring.iter().enumerate() {
                if prev.is_none_or(|q: Pos2| ((q - p) * display).length() > 16.) || ring.len() <= 12
                {
                    out.push((p, Handle::Point(r, i)));
                    prev = Some(p);
                }
                let next = ring[(i + 1) % ring.len()];
                if ((next - p) * display).length() > 36. {
                    out.push((p + (next - p) * 0.5, Handle::Edge(r, i)));
                }
                if out.len() >= 768 {
                    return out;
                }
            }
        }
    }
    out
}
fn adjust(area: &mut Area, size: [u32; 2], rect: Rect, shape: &Shape, handle: Handle, shift: Vec2) {
    let pixels = vec2(size[0] as f32, size[1] as f32);
    let rotation = Rot2::from_angle(area.effect.rotation.to_radians());
    let delta = (rotation.inverse() * (shift * pixels)) / pixels;
    let fixed = area.effect.has_insert() || !area.effect.mask.empty();
    let mut bounds = rect;
    let mut next = shape.clone();
    match handle {
        Handle::Box(dir) => {
            for axis in 0..2 {
                let minimum = 1. / pixels[axis];
                if dir[axis] < 0. {
                    bounds.min[axis] = (rect.min[axis] + delta[axis]).min(rect.max[axis] - minimum);
                }
                if dir[axis] > 0. {
                    bounds.max[axis] = (rect.max[axis] + delta[axis]).max(rect.min[axis] + minimum);
                }
            }
        }
        Handle::Point(r, i) | Handle::Edge(r, i) => {
            let mut rings = shape.contours();
            let ring = &mut rings[r];
            if matches!(handle, Handle::Edge(..)) {
                let a = ring[i];
                let b = ring[(i + 1) % ring.len()];
                ring.insert(i + 1, a + (b - a) * 0.5 + delta / rect.size());
            } else {
                let p = ring[i];
                let radius = (rect.size() * pixels).min_elem() * 0.15;
                let smooth = ring.len() > 24 && !matches!(shape, Shape::Polygon(_));
                for (j, q) in ring.iter_mut().enumerate() {
                    let weight = if j == i {
                        1.
                    } else if smooth {
                        (1. - ((*q - p) * rect.size() * pixels).length() / radius.max(1.)).max(0.)
                    } else {
                        0.
                    };
                    *q += delta / rect.size() * weight;
                }
            }
            if Shape::polygon(ring).is_none() {
                return;
            }
            next = match shape {
                Shape::Polygon(_) => Shape::Polygon(rings.remove(0)),
                Shape::Freehand(_) => Shape::Freehand(rings.remove(0)),
                _ => Shape::Combined(rings.into()),
            };
            if !fixed {
                let relative =
                    Rect::from_points(&next.contours().into_iter().flatten().collect::<Vec<_>>());
                bounds = Rect::from_min_size(
                    rect.min + relative.min.to_vec2() * rect.size(),
                    relative.size() * rect.size(),
                );
                if !bounds.is_positive() {
                    return;
                }
                let remap = |ring: &mut Vec<Pos2>| {
                    for p in ring {
                        *p = ((*p - relative.min) / relative.size()).to_pos2();
                    }
                };
                match &mut next {
                    Shape::Polygon(v) | Shape::Freehand(v) => remap(v),
                    Shape::Combined(v) => std::sync::Arc::make_mut(v).iter_mut().for_each(remap),
                    _ => {}
                }
            }
        }
    }
    if fixed {
        // Edit the mask only. Resizing the underlying insert would stretch it.
        let mut rings = next.contours();
        for p in rings.iter_mut().flatten() {
            *p = ((bounds.min - rect.min + p.to_vec2() * bounds.size()) / rect.size())
                .clamp(Vec2::ZERO, Vec2::splat(1.))
                .to_pos2();
        }
        if rings.iter().all(|r| Shape::polygon(r).is_some()) {
            area.effect.shape = Shape::Combined(rings.into());
        }
        return;
    }
    let center = rect.center() + rotation * ((bounds.center() - rect.center()) * pixels) / pixels;
    let moved = Rect::from_center_size(center, bounds.size());
    if moved.min.x >= -1e-6
        && moved.min.y >= -1e-6
        && moved.max.x <= 1.000001
        && moved.max.y <= 1.000001
    {
        area.rect = moved.intersect(Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)));
        area.effect.shape = next;
    }
}

impl Modify {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub(super) fn stop_drag(&mut self) {
        self.drag = None;
    }
}
impl CropSelection {
    pub(super) fn apply_all_effects(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.areas[self.active].effect.effects() {
            for (i, area) in self.areas.iter_mut().enumerate() {
                if i != self.active && !area.fixed() {
                    area.effect.paste_effects(ctx, &e);
                }
            }
        }
    }
    pub(super) fn nudge(&mut self, ui: &egui::Ui, frame: &CropFrame) {
        if !ui.is_enabled()
            || ui
                .ctx()
                .memory(|m| m.focused())
                .is_some_and(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some())
            || egui::Popup::is_any_open(ui.ctx())
            || self.drawing.is_some()
            || self.ink.is_some()
            || self.drag.is_some()
            || self.vertex.is_some()
            || self.compare
            || self.clean
            || ui.input(|i| i.pointer.any_down())
        {
            return;
        }
        let Some(area) = self.areas.get_mut(self.active) else {
            return;
        };
        if area.fixed()
            || !area.shown()
            || area.effect.unrestricted_healing()
            || area.effect.picking()
        {
            return;
        }
        let offset = ui.input_mut(|i| {
            use egui::Key::*;
            let m = i.modifiers;
            if m.alt || m.command || m.ctrl {
                return Vec2::ZERO;
            }
            let mut down = |k| i.consume_key(m, k) as u8 as f32;
            vec2(
                down(ArrowRight) - down(ArrowLeft),
                down(ArrowDown) - down(ArrowUp),
            ) * if m.shift { 10. } else { 1. }
        });
        if offset != Vec2::ZERO {
            let dims = vec2(frame.size[0] as f32, frame.size[1] as f32);
            let bounds = area.world_bounds(frame.size);
            let shift = (offset / dims).clamp(
                (frame.limit.min - bounds.min).min(Vec2::ZERO),
                (frame.limit.max - bounds.max).max(Vec2::ZERO),
            );
            area.rect = frame.fitted(area.rect.translate(shift));
        }
    }
    pub(super) fn modify_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) {
        let area = &mut self.areas[self.active];
        if area.fixed() || !area.shown() || area.effect.unrestricted_healing() {
            self.modify = Modify::default();
            return;
        }
        if let Some((start, handle, rect, shape)) = &self.modify.drag {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if pos.distance(*start) < 0.25 {
                    if !area.effect.has_insert() && area.effect.mask.empty() {
                        area.rect = *rect;
                    }
                    area.effect.shape = shape.clone();
                } else {
                    adjust(
                        area,
                        size,
                        *rect,
                        shape,
                        *handle,
                        (pos - *start) / image.size(),
                    );
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.modify.drag = None;
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            return;
        }
        let rect = area.fitted(size);
        let pointer = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.hover_pos());
        if let Some(p) = pointer {
            let nearest = handles(&area.effect.shape, rect.size() * image.size())
                .into_iter()
                .map(|(q, h)| {
                    let screen = image.min
                        + area
                            .map_point(size, rect.min + q.to_vec2() * rect.size(), false)
                            .to_vec2()
                            * image.size();
                    (p.distance(screen), h)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, h)) = nearest.filter(|(d, _)| *d <= 12.) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
                if response.drag_started_by(egui::PointerButton::Primary)
                    || (response.is_pointer_button_down_on()
                        && ui.input(|i| i.pointer.primary_pressed()))
                {
                    let shape = area.effect.shape.clone();
                    if let Some(now) = response.interact_pointer_pos()
                        && now.distance(p) >= 0.25
                    {
                        adjust(area, size, rect, &shape, h, (now - p) / image.size());
                    }
                    self.modify.drag = Some((p, h, rect, shape));
                }
            } else if response.clicked() {
                self.modify = Modify::default();
            }
        }
    }
    pub(super) fn draw_handles(&self, ui: &egui::Ui, image: Rect, size: [u32; 2]) {
        let area = &self.areas[self.active];
        let rect = area.fitted(size);
        for (p, h) in handles(&area.effect.shape, rect.size() * image.size()) {
            let point = image.min
                + area
                    .map_point(size, rect.min + p.to_vec2() * rect.size(), false)
                    .to_vec2()
                    * image.size();
            let r = if matches!(h, Handle::Edge(..)) {
                4.
            } else {
                5.
            };
            ui.painter().circle(
                point,
                r + 1.,
                Color32::WHITE,
                (1., Color32::from_black_alpha(175)),
            );
            ui.painter()
                .circle_filled(point, r - 1., ui.visuals().selection.stroke.color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::{Mode, RegionEffect};
    use image::RgbaImage;
    const SIZE: [u32; 2] = [200, 100];
    fn editor(ctx: &egui::Context) -> CropSelection {
        let mut e = CropSelection::new(0.);
        e.set_effect(RegionEffect::new(ctx, &RgbaImage::new(200, 100), 0., Mode::Blur).unwrap());
        e
    }
    #[test]
    fn soft_eraser_drag_is_one_reversible_step_and_locked_areas_ignore_it() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(200., 100.));
        let centre = from_image(rect, e.areas[0].fitted(SIZE)).center();
        e.begin_history();
        let draw = |e: &mut CropSelection, events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let resp = ui.interact(
                            rect,
                            egui::Id::new("eraser-test"),
                            egui::Sense::click_and_drag(),
                        );
                        e.erase_motion(ui, &resp, rect, SIZE, 9);
                    });
                    e.record_history(ctx);
                },
            );
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut e, vec![egui::Event::PointerMoved(centre)]);
        draw(&mut e, vec![press(centre, true)]);
        let end = centre + vec2(24., 0.);
        draw(&mut e, vec![egui::Event::PointerMoved(end)]);
        draw(&mut e, vec![press(end, false)]);
        let size = e.areas[0].effect.mask.bytes();
        assert!(size > 0);
        e.step_area(&ctx, false);
        assert!(e.areas[0].effect.mask.empty());
        assert!(!e.can_step_area(false));
        e.step_area(&ctx, true);
        assert_eq!(e.areas[0].effect.mask.bytes(), size);
        e.areas[0].locked = true;
        draw(&mut e, vec![press(end, true), press(end, false)]);
        assert_eq!(e.areas[0].effect.mask.bytes(), size);
    }

    #[test]
    fn handle_preserves_opposite_edge_after_rotation_and_undo() {
        let ctx = egui::Context::default();
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let mut e = editor(&ctx);
            e.areas[0].effect.rotation = 90.;
            e.areas[0].effect.shape = shape.clone();
            let original = e.areas[0].rect;
            e.begin_history();
            let a = &mut e.areas[0];
            let anchor = a.map_point(SIZE, original.left_center(), false);
            adjust(
                a,
                SIZE,
                original,
                &shape,
                Handle::Box(Vec2::X),
                vec2(0., 0.1),
            );
            assert!(a.rect.width() > original.width());
            assert!(anchor.distance(a.map_point(SIZE, a.rect.left_center(), false)) < 1e-5);
            e.record_history(&ctx);
            e.step_area(&ctx, false);
            assert_eq!(e.areas[0].rect, original);
        }
    }
    #[test]
    fn polygon_edge_inserts_vertex_and_insert_mask_keeps_frame() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        let a = &mut e.areas[0];
        let rect = a.rect;
        let poly = Shape::Polygon(vec![pos2(0., 0.), pos2(1., 0.), pos2(0., 1.)]);
        adjust(a, SIZE, rect, &poly, Handle::Edge(0, 0), vec2(0., 0.04));
        assert_eq!(a.vertices(SIZE).len(), 4);
        a.effect.paste(&ctx, Ok(RgbaImage::new(200, 100)));
        assert!(a.effect.has_insert());
        adjust(
            a,
            SIZE,
            rect,
            &Shape::Rectangle,
            Handle::Box(Vec2::X),
            vec2(-0.1, 0.),
        );
        assert_eq!(a.rect, rect);
        assert!(!a.contains(SIZE, rect.right_center() - vec2(0.02, 0.)));
    }
    #[test]
    fn apply_effects_to_many_preserves_lock_name_and_shape_and_undo() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        e.areas[0].effect.add_step(&ctx, Mode::Pixelate);
        for i in 1..18 {
            e.add_area(false);
            e.areas[i].locked = i % 3 == 0;
            e.areas[i].name = format!("region {i}");
            e.areas[i].effect.shape = Shape::Ellipse;
        }
        e.activate(0);
        e.begin_history();
        e.apply_all_effects(&ctx);
        e.record_history(&ctx);
        for (i, a) in e.areas.iter().enumerate().skip(1) {
            assert_eq!(a.effect.mode() == Mode::Pixelate, i % 3 != 0);
            assert!(a.effect.shape == Shape::Ellipse);
            assert_eq!(a.name, format!("region {i}"));
        }
        e.step_area(&ctx, false);
        assert!(e.areas[1].effect.mode() != Mode::Pixelate);
    }
}
