//! Transient lens controls. The same hit rectangles work over the modal color
//! palette's background and the ordinary canvas.
use super::{Options, Pos2, Rect, Ui, Vec2, egui, vec2};
use crate::{
    i18n::tr,
    theme,
    viewer::panel_ui::{self, Glyph},
};
use egui::{Color32, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Button {
    Minus,
    Reset,
    Plus,
    Grid,
    Close,
}
use Button::*;

pub(super) struct Controls {
    glass: Rect,
    options: Options,
    buttons: [(Button, Rect); 5],
    corner_radius: f32,
}

impl Controls {
    pub fn new(ui: &Ui, glass: Rect, options: Options) -> Self {
        let touch = theme::touch(ui.ctx());
        let side = glass.width();
        let w = (if touch { 36_f32 } else { 28. }).min((side - 16.) * 0.25);
        let corner_radius = if touch { 17. } else { 11. };
        let button = |center| Rect::from_center_size(center, Vec2::splat(w));
        let bar = glass.center_bottom() - vec2(0., w / 2. + 9.);
        let reset = Rect::from_center_size(bar, vec2(2. * w, w));
        let near = w / 2. + 9.;
        let gap = near + corner_radius;
        Self {
            options,
            glass,
            corner_radius,
            buttons: [
                (Minus, button(bar - vec2(1.5 * w, 0.))),
                (Reset, reset),
                (Plus, button(bar + vec2(1.5 * w, 0.))),
                (
                    Grid,
                    if options.percent == 800 && side >= 118. {
                        button(glass.left_top() + vec2(gap, near))
                    } else {
                        Rect::NOTHING
                    },
                ),
                (
                    Close,
                    if side >= 118. {
                        button(glass.right_top() + vec2(-gap, near))
                    } else {
                        Rect::NOTHING
                    },
                ),
            ],
        }
    }

    pub fn at(&self, p: Pos2) -> Option<Button> {
        self.buttons
            .iter()
            .find_map(|&(b, r)| r.contains(p).then_some(b))
    }

    pub fn corner(&self, p: Pos2) -> Option<Vec2> {
        let d = p - self.glass.center();
        let edge = (d.abs() - self.glass.size() * 0.5).abs();
        (edge.max_elem() <= self.corner_radius && self.at(p).is_none())
            .then(|| vec2(d.x.signum(), d.y.signum()))
    }

    pub fn paint(&self, ui: &mut Ui, opacity: f32) {
        ui.scope(|ui| {
            ui.set_opacity(opacity);
            let v = ui.visuals();
            let base = v.window_fill();
            let accent = v.selection.stroke.color;
            let shadow = Color32::from_black_alpha(78);
            let pill = |r: Rect| {
                ui.painter()
                    .rect_filled(r.translate(vec2(0., 1.)).expand(1.), 14, shadow);
                ui.painter()
                    .rect(r, 14, base, v.window_stroke(), StrokeKind::Inside);
            };
            let bar = self.buttons[0].1.union(self.buttons[2].1);
            pill(bar.expand(2.));
            for (button, r) in self.buttons {
                if !r.is_positive() {
                    continue;
                }
                if matches!(button, Grid | Close) {
                    pill(r.expand(1.));
                }
                let hot = ui.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p)));
                let on = button == Grid && self.options.grid;
                let dim = (button == Minus && self.options.percent == 100)
                    || (button == Plus && self.options.percent == 800);
                let ink = if dim {
                    v.weak_text_color()
                } else if hot || on {
                    accent
                } else {
                    v.text_color()
                };
                if on || hot && !dim {
                    ui.painter().rect_filled(
                        r.shrink(1.),
                        12,
                        base.lerp_to_gamma(accent, if on { 0.28 } else { 0.14 }),
                    );
                }
                let c = r.center();
                let icon = Rect::from_center_size(c, Vec2::splat(15.));
                let label = match button {
                    Minus => {
                        ui.painter().hline(c.x - 5. ..=c.x + 5., c.y, (1.7, ink));
                        "Zoom Out"
                    }
                    Plus => {
                        panel_ui::glyph(ui, icon, Glyph::Plus, ink);
                        "Zoom In"
                    }
                    Reset => {
                        ui.painter().text(
                            c,
                            egui::Align2::CENTER_CENTER,
                            format!("{}%", self.options.percent),
                            egui::FontId::proportional(13.),
                            ink,
                        );
                        "Actual Pixels"
                    }
                    Grid => {
                        panel_ui::glyph(ui, icon, Glyph::Grid, ink);
                        "Pixel grid"
                    }
                    Close => {
                        panel_ui::glyph(ui, icon, Glyph::Close, ink);
                        "Hide Magnifier"
                    }
                };
                let response = ui.interact(r, ui.id().with(("lens", label)), egui::Sense::hover());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, !dim, on, tr(label))
                });
                response.on_hover_text(tr(label));
            }
            for corner in [
                self.glass.left_top(),
                self.glass.right_top(),
                self.glass.left_bottom(),
                self.glass.right_bottom(),
            ] {
                let grip = Rect::from_center_size(corner, Vec2::splat(8.));
                ui.painter().rect(
                    grip,
                    3,
                    base,
                    Stroke::new(1.5_f32, accent),
                    StrokeKind::Inside,
                );
            }
        });
    }
}
