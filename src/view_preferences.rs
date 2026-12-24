//! Optional viewing aids. They are painted behind or above the photo and
//! never become part of a sampled pixel, edit, clipboard image or export.
use super::*;
use crate::i18n::tr;
use egui::{pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum Background {
    #[default]
    Theme,
    Checker,
    White,
    Black,
}
#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum Zoom {
    #[default]
    Actual,
    Double,
    Fit,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Preferences {
    background: Background,
    double: Zoom,
    navigator: bool,
    pub(crate) details: bool,
    pub(crate) panorama: bool,
    pub(crate) cache_mb: u32,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            background: Background::Theme,
            double: Zoom::Actual,
            navigator: true,
            details: false,
            panorama: true,
            cache_mb: 0,
        }
    }
}
impl Preferences {
    pub(crate) fn settings(&mut self, ui: &mut egui::Ui, private: bool) -> bool {
        let mut clear = false;
        ui.collapsing(tr("View"), |ui| {
            ui.label(tr("Transparency"));
            ui.horizontal_wrapped(|ui| {
                for (value, label) in [
                    (Background::Theme, "Theme"),
                    (Background::Checker, "Checkerboard"),
                    (Background::White, "White"),
                    (Background::Black, "Black"),
                ] {
                    ui.selectable_value(&mut self.background, value, tr(label));
                }
            });
            ui.label(tr("Double-click zoom"));
            ui.horizontal_wrapped(|ui| {
                for (value, label) in [
                    (Zoom::Actual, "Actual Pixels"),
                    (Zoom::Double, "200%"),
                    (Zoom::Fit, "Fit Image"),
                ] {
                    ui.selectable_value(&mut self.double, value, tr(label));
                }
            });
            ui.checkbox(&mut self.navigator, tr("Zoom navigator"));
            ui.checkbox(&mut self.panorama, tr("Suggest fit for panoramas"));
            ui.checkbox(&mut self.details, tr("Show photo details briefly"));
            ui.separator();
            let mut cache = self.cache_mb > 0;
            if ui
                .add_enabled(
                    !private,
                    egui::Checkbox::new(&mut cache, tr("Save thumbnails on disk")),
                )
                .changed()
            {
                self.cache_mb = if cache { 256 } else { 0 };
            }
            ui.horizontal_wrapped(|ui| {
                if cache && !private {
                    for n in [64, 256, 512, 1024] {
                        ui.selectable_value(&mut self.cache_mb, n, format!("{n} MB"));
                    }
                }
                if private {
                    ui.weak(tr("Private browsing"));
                }
                clear = ui.button(tr("Clear thumbnail cache")).clicked();
            });
        });
        clear
    }
}
#[derive(Default, Clone)]
pub(super) struct Aids {
    until: f64,
    pub(super) prefs: Option<Preferences>,
}
impl Canvas {
    pub(crate) fn preferences(&mut self, prefs: Preferences) {
        self.aids.prefs = Some(prefs);
    }
    pub(super) fn toggle_zoom(&mut self, image: &ImageView, p: Pos2, touch: bool) {
        if self.zoom.is_some() {
            self.fit();
            return;
        }
        match self.aids.prefs.map(|p| p.double) {
            Some(Zoom::Fit) => self.fit(),
            Some(Zoom::Double) => {
                self.zoom_around(2. / self.zoom_ratio(), image.view.center(), p, p)
            }
            None if touch => self.zoom_around(2., image.view.center(), p, p),
            _ => self.actual_at(image, p),
        }
    }
    pub(super) fn background(&self, ui: &egui::Ui, quad: Quad, layer: Layer) {
        let Some(prefs) = self.aids.prefs else {
            return;
        };
        let background = prefs.background;
        if background == Background::Theme {
            return;
        }
        let id = egui::Id::new(("alpha-background", background as u8, ui.visuals().dark_mode));
        let texture = ui
            .ctx()
            .data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let a = match background {
                    Background::White => 255,
                    Background::Black => 0,
                    _ if ui.visuals().dark_mode => 52,
                    _ => 198,
                };
                let b = if background == Background::Checker {
                    a + 38
                } else {
                    a
                };
                let tex = ui.ctx().load_texture(
                    "alpha-background",
                    egui::ColorImage::new([2, 2], [a, b, b, a].map(Color32::from_gray).to_vec()),
                    egui::TextureOptions {
                        wrap_mode: egui::TextureWrapMode::Repeat,
                        ..egui::TextureOptions::NEAREST
                    },
                );
                ui.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
                tex
            });
        quad.draw_uv(
            ui,
            texture.id(),
            layer,
            Rect::from_min_size(Pos2::ZERO, quad.half / 10.),
        );
    }

    fn map_rect(image: &ImageView) -> Rect {
        let scale = (vec2(150., 108.).min(image.view.size() * 0.32) / image.rotated).min_elem();
        let size = image.rotated * scale;
        Rect::from_min_size(image.view.right_bottom() - size - vec2(18., 18.), size)
    }
    pub(super) fn navigator_target(&self, image: &ImageView) -> Option<Rect> {
        if !self.aids.prefs.is_some_and(|p| p.navigator)
            || image.pan_limit(self.zoom_ratio()) == Vec2::ZERO
            || image.view.size().min_elem() < 180.
        {
            return None;
        }
        let map = Self::map_rect(image);
        Some(map.expand2(((Vec2::splat(32.) - map.size()) * 0.5).max(Vec2::splat(5.))))
    }
    pub(super) fn navigator(
        &mut self,
        ui: &mut egui::Ui,
        image: &ImageView,
        texture: egui::TextureId,
    ) {
        let Some(target) = self.navigator_target(image) else {
            return;
        };
        let zoom = self.zoom_ratio();
        let limit = image.pan_limit(zoom);
        let map = Self::map_rect(image);
        let now = ui.input(|i| i.time);

        if self
            .shown
            .is_none_or(|(z, pan)| z != zoom || pan != self.offset)
            || ui.rect_contains_pointer(target)
        {
            self.aids.until = now + 2.;
        }
        if self.aids.until <= now {
            return;
        }
        let response = ui.interact(
            target,
            ui.id().with("zoom-navigator"),
            egui::Sense::click_and_drag(),
        );
        if (response.dragged_by(egui::PointerButton::Primary)
            || response.clicked()
            || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down())))
            && let Some(p) = response.interact_pointer_pos()
        {
            let shift = (map.center() - p) / map.size() * image.rotated * zoom;
            self.offset = shift.clamp(-limit, limit);
            self.aids.until = now + 2.;
            ui.ctx().request_repaint();
        }
        response.on_hover_cursor(egui::CursorIcon::Grab);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(self.aids.until - now));
        let painter = ui.painter();
        painter.rect_filled(target, 6., ui.visuals().window_fill);
        let scale = map.width() / image.rotated.x;
        let miniature = Quad {
            center: map.center(),
            half: image.image * (0.5 * scale),
            sin: image.sin,
            cos: image.cos,
        };
        miniature.draw(ui, texture, Layer::new(map));
        let window = Rect::from_center_size(
            map.center() - self.offset * (scale / zoom),
            image.view.size() * (scale / zoom),
        )
        .intersect(map);
        painter.rect_stroke(
            window.expand(1.),
            1.,
            (3., Color32::from_black_alpha(175)),
            egui::StrokeKind::Middle,
        );
        painter.rect_stroke(
            window.expand(1.),
            1.,
            (1.5, Color32::WHITE),
            egui::StrokeKind::Middle,
        );
    }
    pub(crate) fn suggest_fit(&mut self, ui: &mut egui::Ui, view: Rect, size: [u32; 2], age: f32) {
        if !self.aids.prefs.is_some_and(|p| p.panorama)
            || self.zoom.is_some()
            || age >= 3.
            || view.width() < 250.
        {
            return;
        }
        let (w, h) = oriented_size((size[0], size[1]), self.angle);
        if w.max(h) < w.min(h) * 3 {
            return;
        }
        let width = w < h;
        let label = tr(if width { "Fit Width" } else { "Fit Height" });
        let bounds =
            Rect::from_min_size(pos2(view.right() - 190., view.top() + 12.), vec2(176., 30.));
        let mut overlay = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("panorama")
                .max_rect(bounds)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if overlay.button(label).clicked() {
            self.fit_axis(width);
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(3. - age));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_display_settings_and_pointer_touch_zoom() {
        let prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs.cache_mb, 0);
        let view = Rect::from_min_size(Pos2::ZERO, vec2(600., 400.));
        let image = ImageView::new(view, [2400, 1600], 1., 0.);
        for touch in [false, true] {
            for (double, result) in [
                (Zoom::Actual, Some(1.)),
                (Zoom::Double, Some(2.)),
                (Zoom::Fit, None),
            ] {
                let mut canvas = Canvas {
                    display_zoom: image.fit_zoom(),
                    ..Default::default()
                };
                canvas.preferences(Preferences { double, ..prefs });
                canvas.toggle_zoom(&image, view.center(), touch);
                assert_eq!(canvas.zoom, result);
                canvas.toggle_zoom(&image, view.center(), touch);
                assert!(canvas.zoom.is_none());
            }
        }
    }
    #[test]
    fn rotated_navigator_and_checkerboard_are_bounded_and_do_not_edit_pixels() {
        let ctx = egui::Context::default();
        for dark in [false, true] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut canvas = Canvas::default();
            canvas.preferences(Preferences {
                background: Background::Checker,
                ..Default::default()
            });
            canvas.angle = 90.;
            canvas.set_zoom(2.);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let img =
                        ImageView::new(ui.available_rect_before_wrap(), [21000, 900], 1., 90.);
                    let map = Canvas::map_rect(&img);
                    assert!(img.view.contains_rect(map));
                    assert!(map.width() < map.height());
                    let _ = canvas.paint(
                        ui,
                        egui::TextureId::Managed(500),
                        [21000, 900],
                        None,
                        true,
                        None,
                    );
                    assert_eq!(canvas.zoom, Some(2.));
                });
            });
        }
    }
}
