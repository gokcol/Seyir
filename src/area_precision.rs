//! Refinements use the oriented preview for colour sampling. Only normalized
//! vector outlines and brush marks go into history and editable versions.
use super::*;
use crate::viewer::region_effect::Shape;

fn smooth(ring: &[Pos2]) -> Vec<Pos2> {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let mid = ring[(i + n - 1) % n].lerp(ring[(i + 1) % n], 0.5);
            ring[i].lerp(mid, 0.42)
        })
        .collect()
}

// Sample across the normal, favouring the nearest strong change rather than a
// distant high-contrast object. Flat regions keep their original positions.
fn edge(point: Pos2, normal: Vec2, source: &image::RgbaImage) -> Pos2 {
    let sample = |p: Pos2| {
        source
            .get_pixel(
                (p.x as u32).min(source.width() - 1),
                (p.y as u32).min(source.height() - 1),
            )
            .0
    };
    let mut best = 34;
    let mut result = point;
    for distance in -5_i32..=5 {
        let q = point + normal * distance as f32;
        let (a, b) = (sample(q - normal), sample(q + normal));
        let score = a
            .iter()
            .zip(b)
            .map(|(l, r)| i32::from(l.abs_diff(r)))
            .sum::<i32>()
            - distance.abs() * 9;
        if score > best {
            best = score;
            result = q;
        }
    }
    result
}

impl Area {
    fn refine_edge(&mut self, size: [u32; 2]) {
        let src = self.effect.sample_image();
        let dim = vec2(src.width() as f32, src.height() as f32);
        let frame = self.fitted(size);
        let map = |p: Pos2| {
            (self
                .map_point(size, frame.min + p.to_vec2() * frame.size(), false)
                .to_vec2()
                * dim)
                .to_pos2()
        };
        let fixed =
            self.effect.has_insert() || self.effect.rotation != 0. || !self.effect.mask.empty();
        let mut paths = Vec::new();
        for ring in self.effect.shape.contours() {
            if ring.len() < 3 {
                continue;
            }
            let mut points = vec![];
            for (i, &p) in ring.iter().enumerate() {
                let (a, b) = (map(p), map(ring[(i + 1) % ring.len()]));
                let count = (a.distance(b) / 5.).ceil().clamp(1., 180.) as usize;
                points.extend((0..count).map(|j| a.lerp(b, j as f32 / count as f32)));
            }
            let n = points.len();
            let mut refined = Vec::with_capacity(n);
            for (i, &p) in points.iter().enumerate() {
                let normal = (points[(i + 1) % n] - points[(i + n - 1) % n])
                    .normalized()
                    .rot90();
                let q = edge(p, normal, src);
                let world = (q.to_vec2() / dim)
                    .clamp(Vec2::ZERO, Vec2::splat(1.))
                    .to_pos2();
                let pos = if fixed {
                    ((self.map_point(size, world, true) - frame.min) / frame.size())
                        .clamp(Vec2::ZERO, Vec2::splat(1.))
                        .to_pos2()
                } else {
                    world
                };
                refined.push([f64::from(pos.x), f64::from(pos.y)]);
            }
            paths.push(refined);
        }
        if !paths.is_empty() {
            area_selection::set_paths(self, paths, fixed);
        }
    }

    pub(super) fn precision_controls(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        tool: &mut area_modify::Modify,
    ) -> bool {
        let mut erase = false;
        if self.effect.unrestricted_healing() || self.effect.shape.empty() {
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !matches!(self.effect.shape, Shape::Ellipse | Shape::Rectangle),
                    ActionButton::new(Glyph::Blur, "Smooth selection"),
                )
                .clicked()
            {
                self.effect.shape = Shape::Combined(
                    self.effect
                        .shape
                        .contours()
                        .iter()
                        .map(|r| smooth(r))
                        .collect::<Vec<_>>()
                        .into(),
                );
            }
            if ui
                .add(ActionButton::new(Glyph::Detail, "Refine edge"))
                .clicked()
            {
                self.refine_edge(size);
            }
        });
        let mask = &mut self.effect.mask;
        let mut gradient = mask.gradient.is_some();
        if ui
            .checkbox(&mut gradient, tr("Gradient selection"))
            .changed()
        {
            mask.gradient = gradient.then_some(90);
        }
        if let Some(angle) = &mut mask.gradient {
            theme::adjustment_slider(
                ui,
                egui::Slider::new(angle, -180..=180).suffix("°"),
                (ui.available_width() - 65.).max(55.),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(ActionButton::new(Glyph::SubtractSelection, "Soft eraser"))
                .clicked()
            {
                *tool = Default::default();
                tool.enabled = true;
                tool.eraser = Some(9);
                erase = true;
            }
            if mask.bytes() > 0
                && ui
                    .add(ActionButton::new(Glyph::Refresh, "Reset").compact(true))
                    .clicked()
            {
                mask.clear_erasing();
            }
        });
        erase
    }
}
impl CropSelection {
    pub(super) fn erase_motion(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
        radius: u8,
    ) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let drawing = (response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_down()))
            || response.dragged_by(egui::PointerButton::Primary)
            || response.clicked_by(egui::PointerButton::Primary)
            || response.drag_stopped_by(egui::PointerButton::Primary);
        let Some(p) = response.interact_pointer_pos().filter(|_| drawing) else {
            self.modify.last = None;
            return;
        };
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.modify.last = None
        }
        let a = &mut self.areas[self.active];
        if a.fixed() || !a.shown() || a.effect.unrestricted_healing() {
            self.modify.last = None;
            return;
        }
        let rect = a.fitted(size);
        let local =
            ((a.map_point(size, to_image(image, p), true) - rect.min) / rect.size()).to_pos2();
        let span = rect.size() * image.size();
        let spacing = (span.min_elem() * f32::from(radius) * 0.004).max(0.75);
        if let Some(last) = self.modify.last {
            let count = (((local - last) * span).length() / spacing)
                .floor()
                .min(256.) as usize;
            if count == 0 {
                return;
            }
            for i in 1..=count {
                a.effect
                    .mask
                    .dab(last.lerp(local, i as f32 / count as f32), radius);
            }
        } else {
            a.effect.mask.dab(local, radius);
        }
        self.modify.last = Some(local);
    }

    pub(super) fn precision_loupe(
        &self,
        ui: &egui::Ui,
        image: Rect,
        size: [u32; 2],
        texture: egui::TextureId,
        source_size: Vec2,
    ) {
        if !self.modify.dragging() {
            return;
        }
        let Some(pt) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let stage = ui.clip_rect().shrink(5.);
        let side = stage.size().min_elem().min(122.);
        if side < 56. {
            return;
        }
        let mut centre = pt + vec2(if pt.x > stage.center().x { -92. } else { 92. }, -78.);
        let pad = Vec2::splat(side * 0.5);
        centre = centre.clamp(stage.min + pad, (stage.max - pad).max(stage.min + pad));
        let glass = Rect::from_center_size(centre, Vec2::splat(side));
        let painter = ui.painter().with_clip_rect(glass);
        painter.rect_filled(glass, 0, theme::canvas(ui.ctx()));
        let zoomed = Rect::from_center_size(centre + (image.center() - pt) * 3., image.size() * 3.);
        let mut mesh = egui::Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            Rect::from_center_size(zoomed.center(), source_size * 3.),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        let rot = egui::emath::Rot2::from_angle(self.angle().to_radians());
        for vertex in &mut mesh.vertices {
            vertex.pos = zoomed.center() + rot * (vertex.pos - zoomed.center());
        }
        painter.add(mesh);
        let area = &self.areas[self.active];
        let rect = from_image(zoomed, area.fitted(size));
        area.draw_outline(&painter, rect, Stroke::new(3_f32, Color32::BLACK));
        area.draw_outline(&painter, rect, Stroke::new(1.4_f32, Color32::WHITE));
        painter.circle(centre, 3., Color32::WHITE, (1., Color32::BLACK));
        painter.rect_stroke(
            glass,
            0,
            (2., ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
}

#[test]
fn precision_finds_nearby_edges_and_leaves_flat_areas_in_place() {
    let pixels = image::RgbaImage::from_fn(90, 40, |x, _| {
        image::Rgba([if x < 45 { 12 } else { 230 }, 40, 30, 255])
    });
    let near = pos2(42., 20.);
    let flat = pos2(15., 20.);
    assert!((edge(near, Vec2::X, &pixels).x - 45.).abs() <= 1.);
    assert_eq!(edge(flat, Vec2::X, &pixels), flat);
    let ring = [pos2(0., 0.), pos2(0.5, 1.), pos2(1., 0.)];
    let smoothed = smooth(&ring);
    assert!(smoothed[1].y < 1. && smoothed[0].y > 0.);
    assert_eq!(smoothed.len(), ring.len());
}
