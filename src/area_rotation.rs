//! Frame manipulation in display coordinates. The image may be non-square.
use super::*;
use crate::viewer::{panel_ui::glyph, region_effect::Shape};
use egui::emath::Rot2;

pub(super) fn turned(rect: Rect, angle: f32) -> [Pos2; 4] {
    let rot = Rot2::from_angle(angle.to_radians());
    corners(rect).map(|p| rect.center() + rot * (p - rect.center()))
}

pub(super) fn rotate_point(p: Pos2, center: Pos2, scale: Vec2, angle: f32) -> Pos2 {
    center + (Rot2::from_angle(angle.to_radians()) * ((p - center) * scale)) / scale
}

impl Area {
    pub(super) fn map_point(&self, size: [u32; 2], p: Pos2, inverse: bool) -> Pos2 {
        let angle = self.effect.rotation;
        rotate_point(
            p,
            self.fitted(size).center(),
            vec2(size[0] as f32, size[1] as f32),
            if inverse { -angle } else { angle },
        )
    }

    pub(super) fn world_bounds(&self, size: [u32; 2]) -> Rect {
        let rect = self.fitted(size);
        if self.effect.rotation == 0. || self.effect.healing() {
            return rect;
        }
        Rect::from_points(&corners(rect).map(|p| self.map_point(size, p, false)))
    }

    pub(super) fn draw_outline(&self, painter: &egui::Painter, rect: Rect, stroke: Stroke) {
        let angle = self.effect.rotation;
        if angle == 0. {
            self.effect.shape.outline(painter, rect, stroke);
            return;
        }
        let rot = Rot2::from_angle(angle.to_radians());
        let points = match &self.effect.shape {
            Shape::Rectangle => turned(rect, angle).to_vec(),
            Shape::Ellipse => (0..96)
                .map(|n| {
                    let offset =
                        Vec2::angled(n as f32 * std::f32::consts::TAU / 96.) * rect.size() * 0.5;
                    rect.center() + rot * offset
                })
                .collect(),
            Shape::Polygon(points) | Shape::Freehand(points) => points
                .iter()
                .map(|p| rect.center() + rot * ((p.to_vec2() - Vec2::splat(0.5)) * rect.size()))
                .collect(),
        };
        painter.add(egui::Shape::closed_line(points, stroke));
    }

    pub(super) fn knob(&self, image: Rect, size: [u32; 2]) -> (Pos2, Pos2) {
        let rect = from_image(image, self.fitted(size));
        let rotation = Rot2::from_angle(self.effect.rotation.to_radians());
        let safe = image.shrink(image.size().min_elem().min(24.) * 0.5);
        // Prefer the top edge but keep the control reachable at a photo edge.
        let mut best = (rect.center(), rect.center(), f32::INFINITY);
        for dir in [-Vec2::Y, Vec2::Y, Vec2::X, -Vec2::X] {
            let stem = rect.center() + rotation * (dir * rect.size() * 0.5);
            let end = stem + rotation * dir * 26.;
            let knob = safe.clamp(end);
            let loss = end.distance_sq(knob);
            if loss < best.2 {
                best = (stem, knob, loss);
            }
            if loss == 0. {
                break;
            }
        }
        (best.0, best.1)
    }
}

impl CropSelection {
    pub(super) fn rotation_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) -> bool {
        let area = &mut self.areas[self.active];
        if !area.visible || self.drawing.is_some() || self.compare {
            return false;
        }
        let (_, handle) = area.knob(image, size);
        let pivot = from_image(image, area.fitted(size)).center();
        let hit = |p: Pos2| p.distance(handle) <= 13.;
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(start) = ui.input(|i| i.pointer.press_origin()).filter(|p| hit(*p))
        {
            self.drag = Some(Drag::Rotate {
                offset: area.effect.handle_angle() - (start - pivot).angle().to_degrees(),
            });
        }
        if let Some(Drag::Rotate { offset }) = self.drag {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && pos.distance(pivot) > 2.
            {
                let angle = (pos - pivot).angle().to_degrees() + offset;
                let step = if ui.input(|i| i.modifiers.shift) {
                    15.
                } else {
                    0.1
                };
                area.effect.set_handle_angle((angle / step).round() * step);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
            return true;
        }
        if self.drag.is_none() && self.vertex.is_none() && response.hover_pos().is_some_and(hit) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
            if response.double_clicked() {
                area.effect.set_handle_angle(0.);
            }
            return true;
        }
        false
    }

    pub(super) fn draw_knob(&self, ui: &egui::Ui, image: Rect, size: [u32; 2]) {
        let area = &self.areas[self.active];
        let (stem, handle) = area.knob(image, size);
        let painter = ui.painter().with_clip_rect(image);
        let accent = ui.visuals().selection.stroke.color;
        let bg = ui.visuals().window_fill();
        painter.line_segment([stem, handle], (3., Color32::from_black_alpha(155)));
        painter.line_segment([stem, handle], (1.4, Color32::WHITE));
        painter.circle(handle, 10., bg, (1.5, accent));
        glyph(
            ui,
            Rect::from_center_size(handle, Vec2::splat(16.)),
            Glyph::TurnRight,
            accent,
        );
        if matches!(self.drag, Some(Drag::Rotate { .. })) {
            let label = if area.effect.rotating_item() {
                tr("Item only")
            } else {
                tr("Rotation")
            };
            let angle = area.effect.handle_angle();
            let galley = painter.layout_no_wrap(
                format!("{label}  {angle:.1}°"),
                egui::FontId::proportional(12.),
                ui.visuals().text_color(),
            );
            let rect = Rect::from_center_size(
                image.center_top() + vec2(0., 18.),
                galley.size() + vec2(16., 8.),
            );
            painter.rect_filled(rect, 7., bg);
            painter.galley(rect.min + vec2(8., 4.), galley, accent);
        }
    }
}
