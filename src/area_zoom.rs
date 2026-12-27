//! Edit Area navigation belongs to the preview, never the composition or its undo steps.
use super::*;
use egui::{Key, PointerButton};

const MAX_ZOOM: f32 = 64.;

#[derive(Clone, Copy)]
struct Camera {
    zoom: f32,
    // The oriented photo point at the centre of the viewport.
    center: Pos2,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 1.,
            center: pos2(0.5, 0.5),
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    camera: Camera,
    restore: Option<Camera>,
    last_click: Option<(usize, Pos2, f64)>,
    panning: bool,
    pinching: bool,
}

impl View {
    pub(super) fn zoom(&self) -> f32 {
        self.camera.zoom
    }

    pub(super) fn focused(&self) -> bool {
        self.restore.is_some()
    }

    pub(super) fn photo(&self, stage: Rect, fit: Rect) -> Rect {
        if self.camera.zoom == 1. {
            return fit;
        }
        let size = fit.size() * self.camera.zoom;
        let offset = (pos2(0.5, 0.5) - self.camera.center) * size;
        // Stop at each edge independently and centre any axis that still fits.
        let limit = ((size - stage.size()) * 0.5 + Vec2::splat(8.)).max(Vec2::ZERO);
        Rect::from_center_size(stage.center() + offset.clamp(-limit, limit), size)
    }

    pub(super) fn toggle(&mut self, stage: Rect, fit: Rect, bounds: Rect) {
        self.last_click = None;
        if let Some(previous) = self.restore.take() {
            self.camera = previous;
            return;
        }
        let selection = bounds.size() * fit.size();
        if selection.min_elem() <= 0. {
            return;
        }
        // Leave room for the rotation grip, quick bar and an open tool panel.
        // On wide windows fit tall selections beside the panel instead.
        let size = stage.size();
        let stacked = (size - vec2(56., 274.)).max(size * 0.55);
        let beside = size - vec2(404., 190.);
        let scale = |available: Vec2| (available / selection).min_elem();
        let mut zoom = scale(stacked);
        let mut center = bounds.center();
        if scale(beside) > zoom {
            zoom = scale(beside);
            let side = if center.x <= 0.5 { 1. } else { -1. };
            center.x += side * 174. / (fit.width() * zoom);
        }
        self.restore = Some(self.camera);
        self.camera = Camera {
            zoom: zoom.clamp(1., MAX_ZOOM),
            center,
        };
    }

    fn move_around(&mut self, stage: Rect, fit: Rect, factor: f32, before: Pos2, after: Pos2) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let photo = self.photo(stage, fit);
        let point = ((before - photo.min) / photo.size()).to_pos2();
        let zoom = (self.camera.zoom * factor).clamp(1., MAX_ZOOM);
        self.camera = Camera {
            zoom,
            center: point - (after - stage.center()) / (fit.size() * zoom),
        };
        self.last_click = None;
    }

    pub(super) fn navigate(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        stage: Rect,
        fit: Rect,
    ) -> bool {
        let ctx = ui.ctx();
        if !ui.is_enabled() || egui::Popup::is_any_open(ctx) {
            return false;
        }
        let pinch = ui.input(|i| i.multi_touch());
        if let Some(touch) = pinch
            && (self.pinching
                || ui.rect_contains_pointer(response.rect)
                || (response.rect.contains(touch.center_pos)
                    && ctx.layer_id_at(touch.center_pos) == Some(ui.layer_id())))
        {
            self.pinching = true;
            self.move_around(
                stage,
                fit,
                touch.zoom_delta,
                touch.center_pos - touch.translation_delta,
                touch.center_pos,
            );
        }
        if self.pinching {
            // Swallow the remaining contact and final release too.
            self.pinching = ui.input(|i| i.any_touches());
            return true;
        }
        let typing = ctx
            .memory(|m| m.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        let space = !typing && ui.input(|i| i.key_down(Key::Space));
        let start = response.is_pointer_button_down_on()
            && ui.input(|i| {
                i.pointer.button_pressed(PointerButton::Middle)
                    || (space && i.pointer.primary_pressed())
            });
        if self.panning || start {
            self.panning = ui.input(|i| {
                i.pointer.primary_down() || i.pointer.button_down(PointerButton::Middle)
            });
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            if !start && let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                self.move_around(stage, fit, 1., pos - response.drag_delta(), pos);
            }
            return true;
        }
        if ui.input(|i| i.pointer.any_down()) {
            return false;
        }
        if !typing && ui.input(|i| i.key_pressed(Key::Num0) && i.modifiers.is_none()) {
            *self = Self::default();
            return true;
        }
        if let Some(pos) = response.hover_pos() {
            if space {
                ctx.set_cursor_icon(CursorIcon::Grab);
            }
            let factor = ui.input(|i| {
                if i.zoom_delta() != 1. {
                    i.zoom_delta()
                } else {
                    (i.raw_scroll_delta.y * 0.003).exp()
                }
            });
            if factor != 1. {
                self.move_around(stage, fit, factor, pos, pos);
                return true;
            }
        }
        if !typing {
            let factor = ui.input(|i| {
                if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                    1.25
                } else if i.key_pressed(Key::Minus) {
                    0.8
                } else {
                    1.
                }
            });
            if factor != 1. {
                self.move_around(stage, fit, factor, stage.center(), stage.center());
                return true;
            }
        }
        space && response.hovered()
    }
}

impl CropSelection {
    pub(super) fn zoom_click(
        &mut self,
        ui: &egui::Ui,
        stage: Rect,
        fit: Rect,
        image: Rect,
        size: [u32; 2],
        pos: Pos2,
    ) {
        let area = &self.areas[self.active];
        if !self.view.focused() && !area.contains(size, to_image(image, pos)) {
            self.view.last_click = None;
            return;
        }
        // Rapid clicks on different targets also count as double clicks in egui.
        let now = ui.input(|i| i.time);
        let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        if self
            .view
            .last_click
            .replace((self.active, pos, now))
            .is_some_and(|(idx, prev, time)| {
                idx == self.active && now - time < delay && prev.distance(pos) <= 7.
            })
        {
            self.view.toggle(stage, fit, area.world_bounds(size));
            ui.ctx().request_repaint();
        }
    }
}
