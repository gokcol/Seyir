//! Direct manipulation of lettering in the collage preview. All geometry
//! here is in screen points. The project stores only photo-relative values.
use super::{
    text::{self, Lettering},
    *,
};
use egui::{CursorIcon, Pos2, Stroke, emath::Rot2};

#[derive(Clone, Copy)]
pub(super) struct Caption {
    pub index: usize,
    area: Rect,
    texture: Vec2,
    tilt: f32,
    angle: f32,
    rect: Rect,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Move,
    Resize(usize),
    Rotate,
}

impl Caption {
    pub(super) fn new(
        index: usize,
        area: Rect,
        texture: Vec2,
        text: &Lettering,
        tilt: f32,
        pivot: Pos2,
    ) -> Self {
        // Rotate the frame around the print first. The caption then turns
        // around its own centre, independent of the clothesline's tilt.
        let offset = area.center() - pivot;
        let area = area.translate(Rot2::from_angle(tilt) * offset - offset);
        let local = text.placement(area, texture);
        let shift = local.center() - area.center();
        let rect = local.translate(Rot2::from_angle(tilt) * shift - shift);
        Self {
            index,
            area,
            texture,
            tilt,
            angle: text.radians() + tilt,
            rect,
        }
    }

    pub(super) fn paint(self, ui: &Ui, texture: &TextureHandle) {
        egui::Image::new(texture)
            .rotate(self.angle, Vec2::splat(0.5))
            .paint_at(ui, self.rect);
    }

    fn corners(self) -> [Pos2; 4] {
        // Keep even a small caption grabbable on a dense wall.
        let r = Rect::from_center_size(self.rect.center(), self.rect.size().max(vec2(22., 16.)));
        let rotation = Rot2::from_angle(self.angle);
        [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
        .map(|p| r.center() + rotation * (p - r.center()))
    }

    fn knob(self, canvas: Rect) -> (Pos2, Pos2) {
        let c = self.rect.center();
        let rot = Rot2::from_angle(self.angle);
        let half = self.rect.size().max(vec2(22., 16.)) * 0.5;
        let mut best = None;
        for axis in [-Vec2::Y, Vec2::Y, Vec2::X, -Vec2::X] {
            let stem = c + rot * (axis * half);
            let end = stem + rot * axis * 23.;
            let clamped = canvas.shrink(10.).clamp(end);
            let loss = clamped.distance_sq(end);
            if best.is_none_or(|(_, _, prev)| loss < prev) {
                best = Some((stem, clamped, loss));
            }
            if loss == 0. {
                break;
            }
        }
        let (stem, end, _) = best.unwrap();
        (stem, end)
    }

    pub(super) fn hit(self, point: Pos2, canvas: Rect, selected: bool) -> Option<Part> {
        if selected {
            if self.knob(canvas).1.distance(point) <= 11. {
                return Some(Part::Rotate);
            }
            if let Some(i) = self.corners().iter().position(|p| p.distance(point) <= 8.) {
                return Some(Part::Resize(i));
            }
        }
        let local = Rot2::from_angle(-self.angle) * (point - self.rect.center());
        let half = self.rect.size().max(vec2(12., 12.)) * 0.5;
        (local.x.abs() <= half.x && local.y.abs() <= half.y).then_some(Part::Move)
    }

    pub(super) fn cursor(self, part: Part) -> CursorIcon {
        match part {
            Part::Move => CursorIcon::Move,
            Part::Rotate => CursorIcon::Grab,
            Part::Resize(i) => {
                let v = self.corners()[i] - self.rect.center();
                if v.x.abs() > 2.4 * v.y.abs() {
                    CursorIcon::ResizeHorizontal
                } else if v.y.abs() > 2.4 * v.x.abs() {
                    CursorIcon::ResizeVertical
                } else if v.x * v.y >= 0. {
                    CursorIcon::ResizeNwSe
                } else {
                    CursorIcon::ResizeNeSw
                }
            }
        }
    }

    pub(super) fn outline(self, ui: &Ui, canvas: Rect, selected: bool) {
        let painter = ui.painter().with_clip_rect(canvas);
        let accent = ui.visuals().selection.stroke.color;
        let shade = Color32::from_black_alpha(155);
        let corners = self.corners();
        painter.add(egui::Shape::closed_line(
            corners.into(),
            Stroke::new(3_f32, shade),
        ));
        painter.add(egui::Shape::closed_line(
            corners.into(),
            Stroke::new(1.4_f32, Color32::WHITE),
        ));
        if !selected {
            return;
        }
        let (stem, end) = self.knob(canvas);
        painter.line_segment([stem, end], (3., shade));
        painter.line_segment([stem, end], (1.4, Color32::WHITE));
        for p in corners {
            painter.circle_filled(p, 5.6, shade);
            painter.circle(p, 4.1, Color32::WHITE, (1.6, accent));
        }
        painter.circle_filled(end, 10., shade);
        painter.circle(end, 8.6, ui.visuals().window_fill, (1.3, Color32::WHITE));
        let arc = (0..=20)
            .map(|i| end + Vec2::angled(0.8 + i as f32 * 0.24) * 4.6)
            .collect();
        painter.line(arc, (1.6, accent));
        painter.line(
            vec![
                end + vec2(3.6, -6.),
                end + vec2(3.6, -2.5),
                end + vec2(0., -2.5),
            ],
            (1.6, accent),
        );
    }
}

// Measure every event from the press, so rounding to whole degrees and
// percentages never accumulates and reversing a gesture remains predictable.
#[derive(Clone, Copy)]
pub(super) struct Drag {
    pub caption: Caption,
    pub part: Part,
    pub start: Pos2,
}

impl Drag {
    pub(super) fn update(self, text: &mut Lettering, pointer: Pos2, snap: bool) {
        let c = self.caption;
        let center = c.rect.center();
        let delta = pointer - self.start;
        let mut next = center;
        let resize = |size: Vec2, radians: f32| {
            let fraction = (text::footprint(size, radians) / c.area.size()).max_elem();
            (fraction * 100.).round().clamp(10., 100.) as u8
        };
        match self.part {
            Part::Move => next += delta,
            Part::Resize(i) => {
                let arm = c.corners()[i] - center;
                let factor = (1. + delta.dot(arm) / (2. * arm.length_sq())).max(0.);
                text.size = resize(c.rect.size() * factor, text.radians());
                // Keep the opposite corner fixed until a photo edge is reached.
                let signs = [vec2(-1., -1.), vec2(1., -1.), vec2(1., 1.), vec2(-1., 1.)];
                let actual = text.placement(c.area, c.texture).size();
                next += Rot2::from_angle(c.angle) * ((actual - c.rect.size()) * signs[i] * 0.5);
            }
            Part::Rotate => {
                let v = pointer - center;
                if v.length_sq() < 4. {
                    return;
                }
                let angle = c.angle - c.tilt + v.angle() - (self.start - center).angle();
                text.angle =
                    ((angle.to_degrees().round() as i32 + 180).rem_euclid(360) - 180) as i16;
                // Preserve the type's physical size while the projected width changes.
                text.size = resize(c.rect.size(), text.radians());
            }
        }
        let mut local = c.area.center() + Rot2::from_angle(-c.tilt) * (next - c.area.center());
        if snap && matches!(self.part, Part::Move) {
            for axis in 0..2 {
                if (local[axis] - c.area.center()[axis]).abs()
                    < (c.area.size()[axis] * 0.06).min(5.)
                {
                    local[axis] = c.area.center()[axis];
                }
            }
        }
        text.place_center(c.area, c.texture, local);
    }
}

impl Caption {
    pub(super) fn nudge(self, text: &mut Lettering, delta: Vec2) {
        let c = self.area.center();
        text.place_center(
            self.area,
            self.texture,
            c + Rot2::from_angle(-self.tilt) * (self.rect.center() - c + delta),
        );
    }
    pub(super) fn guides(self, ui: &Ui) {
        let c = self.area.center();
        let rot = Rot2::from_angle(self.tilt);
        let offset = Rot2::from_angle(-self.tilt) * (self.rect.center() - c);
        for axis in 0..2 {
            if offset[axis].abs() < 0.12 {
                let mut d = Vec2::ZERO;
                d[1 - axis] = self.area.size()[1 - axis] * 0.5;
                let line = [c - rot * d, c + rot * d];
                ui.painter()
                    .line_segment(line, (3., Color32::from_black_alpha(95)));
                ui.painter()
                    .line_segment(line, (1.25, Color32::from_rgb(92, 240, 212)));
            }
        }
    }
}
