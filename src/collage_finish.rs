use super::*;
use image::{Pixel, Rgba, RgbaImage};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct FrameStyle {
    border: u8,
    rgb: [u8; 3],
    shadow: u8,
}
impl Default for FrameStyle {
    fn default() -> Self {
        Self {
            border: 0,
            rgb: [255; 3],
            shadow: 0,
        }
    }
}
impl FrameStyle {
    pub(super) fn valid(self) -> bool {
        self.border <= 12 && self.shadow <= 100
    }
    fn layers(self, r: Rect) -> impl Iterator<Item = (Rect, u8)> {
        let blur = r.size().min_elem() * 0.055;
        (0..8).filter(move |_| self.shadow > 0).map(move |n| {
            let rect = r
                .translate(vec2(0., blur * 0.55))
                .expand(blur * n as f32 / 8.);
            (rect, ((self.shadow as f32 * 0.26).round() as u8).max(1))
        })
    }
    pub(super) fn paint_shadow(
        self,
        p: &egui::Painter,
        r: Rect,
        c: egui::CornerRadius,
        tilt: Option<usize>,
    ) {
        for (rect, a) in self.layers(r) {
            if let Some(i) = tilt {
                p.add(egui::Shape::convex_polygon(
                    shapes::outline(rect, i, false),
                    Color32::from_black_alpha(a),
                    egui::Stroke::NONE,
                ));
            } else {
                p.rect_filled(rect, c, Color32::from_black_alpha(a));
            }
        }
    }
    pub(super) fn paint_border(
        self,
        p: &egui::Painter,
        r: Rect,
        c: egui::CornerRadius,
        tilt: Option<usize>,
    ) {
        if self.border == 0 {
            return;
        }
        let [red, g, b] = self.rgb;
        let w = r.size().min_elem() * f32::from(self.border) / 100.;
        let stroke = egui::Stroke::new(w, Color32::from_rgb(red, g, b));
        if let Some(i) = tilt {
            p.add(egui::Shape::closed_line(
                shapes::outline(r.shrink(w * 0.5), i, false),
                stroke,
            ));
        } else {
            p.rect_stroke(r, c, stroke, StrokeKind::Inside);
        }
    }
    pub(super) fn draw(
        self,
        out: &mut RgbaImage,
        pixels: &mut RgbaImage,
        r: Rect,
        radii: [f32; 2],
        tilt: Option<usize>,
    ) {
        let v = r.size();
        let distance = |p: Vec2, size: Vec2| {
            let radius = radii[usize::from(p.y > 0.)];
            let q = p.abs() - size * 0.5 + Vec2::splat(radius);
            q.max(Vec2::ZERO).length() + q.max_elem().min(0.) - radius
        };
        if self.border > 0 {
            let w = v.min_elem() * f32::from(self.border) / 100.;
            for (x, y, p) in pixels.enumerate_pixels_mut() {
                let point = vec2(x as f32 + 0.5, y as f32 + 0.5) - v * 0.5;
                if distance(point, v) >= -w {
                    let [r, g, b] = self.rgb;
                    *p = Rgba([r, g, b, 255]);
                }
            }
        }
        let rot = egui::emath::Rot2::from_angle(-tilt.map_or(0., shapes::tilt));
        for (rect, a) in self.layers(r) {
            let bounds = tilt.map_or(rect, |i| {
                Rect::from_points(&shapes::outline(rect, i, false))
            });
            for y in bounds.top() as u32..(bounds.bottom().ceil() as u32).min(out.height()) {
                for x in bounds.left() as u32..(bounds.right().ceil() as u32).min(out.width()) {
                    let point = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if distance(rot * (point - rect.center()), rect.size()) <= 0. {
                        out[(x, y)].blend(&Rgba([0, 0, 0, a]));
                    }
                }
            }
        }
    }
}
impl Editor {
    pub(super) fn frame_controls(&mut self, ui: &mut Ui) {
        let old = self.plan.photos[self.selected].style;
        let mut style = old;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Border"));
            theme::color_picker(ui, &mut style.rgb);
        });
        let width = (ui.available_width() - 58.).max(64.);
        let slider = theme::adjustment_slider(
            ui,
            egui::Slider::new(&mut style.border, 0..=12).suffix("%"),
            width,
        );
        if crate::theme::repeat_click(ui, &slider) {
            style.border = 0;
        }
        ui.label(tr("Shadow"));
        let slider = theme::adjustment_slider(
            ui,
            egui::Slider::new(&mut style.shadow, 0..=100).suffix("%"),
            width,
        );
        if crate::theme::repeat_click(ui, &slider) {
            style.shadow = 0;
        }
        if style != old {
            for i in 0..self.plan.photos.len() {
                if self.marked(i) {
                    self.plan.photos[i].style = style;
                }
            }
        }
    }
    pub(in crate::viewer) fn duplicate_design(&mut self, paths: Vec<PathBuf>) {
        let n = self.plan.photos.len();
        if n == 0 || paths.len() != n || paths.iter().any(|p| !decode::recognized_path(p)) {
            self.message = Some(Err(format!("{} · {n}", tr("Choose photos"))));
            return;
        }
        self.history.push(self.plan.clone());
        for (photo, path) in self.plan.photos.iter_mut().zip(paths) {
            photo.path = path;
            photo.zoom = 1.;
            photo.focus = Vec2::splat(0.5);
        }
        self.document = None;
        self.select_one(0);
        self.message = None;
        self.sync();
    }
}
