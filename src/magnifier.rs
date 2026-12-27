//! The viewer and Light & Color share the same source-pixel inspection tool.
//! A lens never changes the canvas transform or participates in edit history.
use super::{
    Canvas, Decoded, Preferences,
    light_color::{Adjustments, Tile},
};
use eframe::egui::{self, CursorIcon, Key, Pos2, Rect, Ui, Vec2, vec2};
use std::sync::Arc;

#[path = "magnifier_controls.rs"]
mod controls;
use controls::{Button, Controls};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Options {
    pub percent: u16,
    pub size: u16,
    pub grid: bool,
}

impl From<Preferences> for Options {
    fn from(p: Preferences) -> Self {
        Self {
            percent: p.magnifier_percent,
            size: p.magnifier_size,
            grid: p.magnifier_grid,
        }
    }
}
impl Default for Options {
    fn default() -> Self {
        Preferences::default().into()
    }
}

impl Options {
    fn step(&mut self, up: bool) {
        let stops = [100, 200, 400, 800];
        self.percent = if up {
            stops.into_iter().find(|&v| v > self.percent).unwrap_or(800)
        } else {
            stops
                .into_iter()
                .rev()
                .find(|&v| v < self.percent)
                .unwrap_or(100)
        };
    }
}

enum Drag {
    Move(Vec2),
    Resize { start: Pos2, side: f32, sign: Vec2 },
    Press(Button),
    Pinch,
}

#[derive(Default)]
pub(crate) struct Magnifier {
    pub options: Options,
    enabled: bool,
    held_since: Option<f64>,
    pub center: Option<Pos2>,
    pub(super) tile: Option<Tile>,
    drag: Option<Drag>,
    controls_until: f64,
    zoom_fraction: f32,
}

// The viewer draws a rotated source quad. The adjustment workspace has already
// rotated the pixels and maps the resulting bitmap to a zoomable rectangle.
pub(crate) enum Surface<'a> {
    Viewer(&'a Canvas),
    Workspace(Rect),
}

impl Surface<'_> {
    fn pixel_at(&self, p: Pos2, size: (u32, u32)) -> Option<(u32, u32)> {
        match self {
            Self::Viewer(canvas) => canvas.pixel_at(p, size),
            Self::Workspace(image) => {
                let (w, h) = size;
                if !image.is_positive() || !image.contains(p) || w == 0 || h == 0 {
                    return None;
                }
                let uv = (p - image.min) / image.size();
                Some((
                    ((uv.x * w as f32) as u32).min(w - 1),
                    ((uv.y * h as f32) as u32).min(h - 1),
                ))
            }
        }
    }
}

impl Magnifier {
    pub fn active(&self) -> bool {
        self.enabled || self.temporary()
    }

    pub fn temporary(&self) -> bool {
        self.held_since.is_some()
    }

    pub fn cancel_hold(&mut self) {
        self.held_since = None;
        if !self.enabled {
            self.close();
        }
    }

    pub fn close(&mut self) {
        *self = Self {
            options: self.options,
            ..Default::default()
        };
    }

    pub fn toggle(&mut self) {
        if self.active() {
            self.close();
        } else {
            self.enabled = true;
        }
    }

    pub fn place_at(&mut self, position: Pos2) {
        self.center = Some(position);
    }

    // Show immediately on key-down. Only a short tap changes the latched state.
    // A hold over a pinned lens temporarily follows the pointer, then returns.
    pub fn key_input(&mut self, ctx: &egui::Context, key: Key) -> bool {
        let (now, focused, down, release) =
            ctx.input(|i| (i.time, i.focused, i.key_down(key), i.key_released(key)));
        if !focused {
            if self.temporary() {
                self.cancel_hold();
            }
            return false;
        }
        let press = super::view_tools::tapped(ctx, key);
        if press && !self.temporary() {
            self.held_since = Some(now);
            if !self.enabled {
                self.center = ctx.input(|i| i.pointer.hover_pos());
            }
        }
        if let Some(start) = self.held_since
            && (!down || release)
        {
            self.held_since = None;
            if release && now - start < 0.35 {
                self.toggle();
            } else if !self.enabled {
                self.close();
            }
            return true;
        }
        press
    }

    fn button(&mut self, action: Button) {
        self.zoom_fraction = 0.;
        match action {
            Button::Minus => self.options.step(false),
            Button::Plus => self.options.step(true),
            Button::Reset => self.options.percent = 100,
            Button::Grid => self.options.grid = !self.options.grid,
            Button::Close => self.close(),
        }
    }

    fn zoom(&mut self, factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let value = ((self.options.percent as f32 + self.zoom_fraction) * factor).clamp(100., 800.);
        self.options.percent = value.round() as u16;
        self.zoom_fraction = value - self.options.percent as f32;
    }

    fn geometry(&self, view: Rect, origin: Pos2) -> Rect {
        let side = (self.options.size as f32).min(view.size().min_elem() - 10.);
        let center = view.shrink(side * 0.5 + 5.).clamp(origin);
        Rect::from_center_size(center, Vec2::splat(side))
    }

    fn reveal(&mut self, now: f64) {
        self.controls_until = now + 1.6;
    }

    fn interact(
        &mut self,
        ui: &Ui,
        glass: Rect,
        origin: Pos2,
        panel: Rect,
        on_photo: impl Fn(Pos2) -> bool,
    ) {
        let ctx = ui.ctx();
        let (now, pointer, pinch, focused) =
            ui.input(|i| (i.time, i.pointer.interact_pos(), i.multi_touch(), i.focused));
        if !focused || egui::Popup::is_any_open(ctx) {
            self.drag = None;
            return;
        }
        let available = |p| {
            !panel.contains(p)
                && ctx
                    .layer_id_at(p)
                    .is_none_or(|layer| layer == ui.layer_id())
        };
        if let Some(touch) = pinch
            && (matches!(self.drag, Some(Drag::Pinch))
                || (glass.contains(touch.center_pos) && available(touch.center_pos)))
        {
            self.drag = Some(Drag::Pinch);
            self.zoom(touch.zoom_delta);
            self.reveal(now);
            return;
        }
        if matches!(self.drag, Some(Drag::Pinch)) {
            if !ui.input(|i| i.any_touches() || i.pointer.primary_down()) {
                self.drag = None;
            }
            return;
        }
        let Some(pos) = pointer else {
            self.drag = None;
            return;
        };
        let (pressed, down, released, double, moved, delta) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary),
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::PointerMoved(_))),
                if i.zoom_delta() != 1. {
                    i.zoom_delta()
                } else {
                    (i.raw_scroll_delta.y * 0.004).exp()
                },
            )
        });
        if !available(pos) {
            if !down {
                self.drag = None;
            }
            return;
        }
        let inside = glass.contains(pos);
        let controls = Controls::new(ui, glass, self.options);
        let corner = controls.corner(pos);
        let over = inside || corner.is_some();
        let show = now < self.controls_until;
        if over && (moved || pressed || delta != 1.) {
            self.reveal(now);
        }
        if inside && !down && delta != 1. {
            self.zoom(delta);
        }
        if self.temporary() {
            return;
        }
        let button = show.then(|| controls.at(pos)).flatten();
        if let Some(sign) = corner {
            ctx.set_cursor_icon(if sign.x == sign.y {
                CursorIcon::ResizeNwSe
            } else {
                CursorIcon::ResizeNeSw
            });
        } else if button.is_some() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        } else if inside || on_photo(pos) {
            ctx.set_cursor_icon(if down {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        if pressed {
            self.drag = if let Some(action) = button {
                Some(Drag::Press(action))
            } else if let Some(sign) = corner {
                Some(Drag::Resize {
                    start: pos,
                    side: glass.width(),
                    sign,
                })
            } else if inside {
                Some(Drag::Move(origin - pos))
            } else if on_photo(pos) {
                Some(Drag::Move(Vec2::ZERO))
            } else {
                None
            };
        }
        if down || released {
            match self.drag {
                Some(Drag::Press(action)) if released && button == Some(action) => {
                    self.button(action)
                }
                Some(Drag::Move(offset)) => {
                    if on_photo(pos + offset) {
                        self.center = Some(pos + offset);
                    }
                    if double {
                        self.button(Button::Reset);
                    }
                }
                Some(Drag::Resize { start, side, sign }) => {
                    // Opposite sides move equally, preserving the inspected pixel.
                    self.options.size =
                        (side + (pos - start).dot(sign)).round().clamp(156., 420.) as u16;
                    self.reveal(now);
                }
                _ => {}
            }
        }
        if !down {
            self.drag = None;
        }
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut Ui,
        canvas: &Canvas,
        view: Rect,
        panel: Rect,
        photo: &Arc<Decoded>,
        values: Adjustments,
    ) {
        self.paint_on(
            ui,
            Surface::Viewer(canvas),
            view,
            panel,
            Some(photo),
            values,
        );
    }

    pub(crate) fn paint_on(
        &mut self,
        ui: &mut Ui,
        surface: Surface<'_>,
        view: Rect,
        panel: Rect,
        photo: Option<&Arc<Decoded>>,
        values: Adjustments,
    ) {
        if !self.active() || view.size().min_elem() < 68. {
            return;
        }
        let size = photo.map_or((1, 1), |photo| photo.pixels.dimensions());
        // A key press over a slider should open the lens beside the panel.
        if self.tile.is_none() && self.center.is_some_and(|p| panel.contains(p)) {
            self.center = None;
        }
        let valid = |p| view.contains(p) && surface.pixel_at(p, size).is_some();
        let under_pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|&p| !panel.contains(p) && valid(p));
        let follow = self.temporary().then_some(under_pointer).flatten();
        let origin = follow
            .or(self.center.filter(|&p| valid(p)))
            .unwrap_or_else(|| {
                // Find the closest visible point clear of the floating palette.
                let pad = panel.expand(self.options.size as f32 * 0.5 + 6.);
                let sign = if panel.center().x >= view.center().x {
                    -1.
                } else {
                    1.
                };
                (0..9)
                    .map(|n| view.center() + vec2(sign * n as f32 * view.width() / 16., 0.))
                    .find(|&p| !pad.contains(p) && valid(p))
                    .unwrap_or(view.center())
            });
        if !self.enabled || self.center.is_none_or(|p| !valid(p)) {
            self.center = Some(origin);
        }
        if let Some(photo) = photo {
            if self.tile.as_ref().is_none_or(|tile| !tile.matches(photo)) {
                self.tile = Some(Tile::new(ui.ctx(), photo));
                self.reveal(ui.input(|i| i.time));
            }
        } else if self.tile.take().is_some() || self.controls_until == 0. {
            self.reveal(ui.input(|i| i.time));
        }
        self.interact(ui, self.geometry(view, origin), origin, panel, valid);
        if !self.active() {
            return;
        }
        let origin = follow.or(self.center).unwrap_or(origin);
        let Some(pixel) = surface.pixel_at(origin, size) else {
            return;
        };
        let glass = self.geometry(view, origin);
        if let Some(tile) = &mut self.tile {
            let angle = match surface {
                Surface::Viewer(canvas) => canvas.angle,
                Surface::Workspace(_) => 0.,
            };
            tile.paint(ui, glass, pixel, angle, values, self.options);
        } else {
            // Keep the controls responsive while a mixed composition renders.
            // Never show a magnified pixel from a superseded composition.
            ui.painter().rect_stroke(
                glass,
                5,
                (1.5, ui.visuals().selection.stroke.color),
                egui::StrokeKind::Inside,
            );
            egui::Spinner::new()
                .paint_at(ui, Rect::from_center_size(glass.center(), Vec2::splat(22.)));
        }
        let now = ui.input(|i| i.time);
        if self.controls_until > now {
            let remaining = self.controls_until - now;
            let alpha = if crate::theme::smooth(ui.ctx()) {
                (remaining as f32 / 0.18).min(1.)
            } else {
                1.
            };
            Controls::new(ui, glass, self.options).paint(ui, alpha);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    if alpha < 1. || remaining <= 0.18 {
                        0.016
                    } else {
                        remaining - 0.18
                    },
                ));
        }
    }
}

#[cfg(test)]
#[path = "magnifier_tests.rs"]
mod tests;
