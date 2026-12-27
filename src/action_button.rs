//! Inline commands with stable hit targets, including while a shortcut is held.
use super::{Glyph, glyph};
use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, Stroke, Ui, Vec2, Widget, vec2};

#[derive(Clone, Copy)]
enum Surface {
    Standard,
    Quiet,
    Dashed,
    Primary,
}

#[derive(Clone, Copy)]
pub(crate) struct ActionButton<'a> {
    icon: Glyph,
    label: &'a str,
    key: &'a str,
    compact: bool,
    active: bool,
    selected: Option<bool>,
    row: bool,
    dropdown: bool,
    illustrated: bool,
    surface: Surface,
}

impl<'a> ActionButton<'a> {
    pub(crate) fn new(icon: Glyph, label: &'a str) -> Self {
        Self::with_label(icon, tr(label))
    }

    fn with_label(icon: Glyph, label: &'a str) -> Self {
        Self {
            icon,
            label,
            key: "",
            compact: false,
            active: false,
            selected: None,
            row: false,
            dropdown: false,
            illustrated: false,
            surface: Surface::Standard,
        }
    }

    /// User-provided file and folder names must never go through the translator.
    pub(crate) fn row(icon: Glyph, name: &'a str) -> Self {
        Self {
            row: true,
            ..Self::with_label(icon, name)
        }
    }

    pub(crate) fn key(mut self, key: &'a str) -> Self {
        self.key = key;
        self
    }

    pub(crate) fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub(crate) fn illustrated(mut self) -> Self {
        self.illustrated = true;
        self
    }

    pub(crate) fn quiet(mut self) -> Self {
        self.surface = Surface::Quiet;
        self
    }

    pub(crate) fn dashed(mut self) -> Self {
        self.surface = Surface::Dashed;
        self
    }

    pub(crate) fn primary(mut self) -> Self {
        self.surface = Surface::Primary;
        self
    }

    pub(crate) fn dropdown(mut self) -> Self {
        self.dropdown = true;
        self
    }

    pub(crate) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(crate) fn toggle(mut self, on: bool) -> Self {
        self.selected = Some(on);
        self.active(on)
    }

    fn key_width(self, ui: &Ui) -> f32 {
        if self.key.is_empty() {
            return 0.;
        }
        (ui.painter()
            .layout_no_wrap(
                self.key.into(),
                FontId::proportional(11.),
                ui.visuals().text_color(),
            )
            .size()
            .x
            + 10.)
            .max(18.)
    }

    pub(crate) fn width(self, ui: &Ui) -> f32 {
        if self.compact {
            return if self.dropdown {
                44.
            } else if crate::theme::touch(ui.ctx()) {
                40.
            } else {
                32.
            };
        }
        if self.row {
            return ui.available_width();
        }
        let text = ui.painter().layout_no_wrap(
            self.label.into(),
            FontId::proportional(12.5),
            ui.visuals().text_color(),
        );
        let key = self.key_width(ui);
        let suffix = if self.dropdown {
            18.
        } else if key > 0. {
            key + 7.
        } else {
            0.
        };
        (39. + text.size().x + suffix).ceil()
    }

    fn tone(self, ui: &Ui) -> Color32 {
        let v = ui.visuals();
        match (self.icon, v.dark_mode) {
            (Glyph::Winner, false) => Color32::from_rgb(143, 83, 12),
            (Glyph::Winner, true) => Color32::from_rgb(255, 202, 119),
            (Glyph::Reject | Glyph::Trash, false) => Color32::from_rgb(166, 50, 62),
            (Glyph::Reject | Glyph::Trash, true) => Color32::from_rgb(255, 157, 159),
            (Glyph::Check, false) => Color32::from_rgb(12, 111, 87),
            (Glyph::Check, true) => Color32::from_rgb(110, 226, 190),
            (Glyph::Close, _) => v.weak_text_color(),
            _ => v.selection.stroke.color,
        }
    }
}

impl Widget for ActionButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let natural = self.width(ui);
        let width = natural.min(ui.max_rect().width().max(1.));
        let (rect, response) = ui.allocate_at_least(
            vec2(
                width,
                if crate::theme::touch(ui.ctx()) {
                    40.
                } else {
                    30.
                },
            ),
            egui::Sense::click(),
        );
        let width = rect.width();
        let enabled = response.enabled();
        response.widget_info(|| match self.selected {
            Some(on) => {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, self.label)
            }
            None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, self.label),
        });
        let icon_only = self.compact || (width < 62. && (self.row || width < natural));
        let key = self.key_width(ui);
        let show_key = key > 0. && width >= natural && !icon_only;
        if ui.is_rect_visible(rect) {
            let v = ui.visuals();
            let tone = self.tone(ui);
            let down = response.is_pointer_button_down_on();
            let strong = self.active || down;
            let hover = response.hovered();
            let hover_level = if crate::theme::smooth(ui.ctx()) {
                ui.ctx()
                    .animate_bool_with_time(response.id.with("hover"), hover, 0.1)
            } else {
                f32::from(hover)
            };
            let fill = v.window_fill().lerp_to_gamma(
                tone,
                if down {
                    0.23
                } else if self.active {
                    0.14
                } else {
                    0.09 * hover_level
                },
            );
            let stroke = if response.has_focus() {
                Stroke::new(1.7_f32, tone)
            } else if strong || hover {
                Stroke::new(
                    1_f32,
                    fill.lerp_to_gamma(tone, if strong { 0.55 } else { 0.34 }),
                )
            } else {
                v.window_stroke
            };
            let (fill, stroke, tone) = match self.surface {
                Surface::Dashed if !response.has_focus() && !strong && !hover => {
                    let mut path = Vec::new();
                    egui::epaint::tessellator::path::rounded_rectangle(
                        &mut path,
                        rect.shrink(0.5),
                        8_f32.into(),
                    );
                    path.push(path[0]);
                    let edge = v.window_stroke.color.lerp_to_gamma(tone, 0.54);
                    ui.painter()
                        .extend(egui::Shape::dashed_line(&path, (1., edge), 4., 3.));
                    (Color32::TRANSPARENT, Stroke::NONE, tone)
                }
                Surface::Quiet if !response.has_focus() && !strong => (
                    tone.gamma_multiply(0.10 * hover_level),
                    Stroke::NONE,
                    v.weak_text_color().lerp_to_gamma(tone, hover_level),
                ),
                Surface::Primary => {
                    let accent = v.selection.stroke.color;
                    let ink = v.window_fill();
                    let weight = if down {
                        0.38
                    } else {
                        0.12 + 0.15 * hover_level
                    };
                    let outline = if response.has_focus() {
                        Stroke::new(2_f32, v.text_color())
                    } else {
                        Stroke::NONE
                    };
                    (accent.lerp_to_gamma(v.text_color(), weight), outline, ink)
                }
                _ => (fill, stroke, tone),
            };
            ui.painter()
                .rect(rect, 8, fill, stroke, egui::StrokeKind::Inside);
            let center = if self.compact && self.dropdown {
                glyph(
                    ui,
                    Rect::from_center_size(rect.right_center() - vec2(10., 0.), Vec2::splat(14.)),
                    Glyph::Down,
                    v.weak_text_color(),
                );
                rect.center() - vec2(7., 0.)
            } else if icon_only {
                rect.center()
            } else {
                rect.left_center() + vec2(17., 0.)
            };
            glyph(
                ui,
                Rect::from_center_size(center, Vec2::splat(18.)),
                self.icon,
                tone,
            );
            if !icon_only {
                let mut text = rect.shrink2(vec2(9., 0.));
                text.min.x = rect.left() + 30.;
                if self.dropdown {
                    glyph(
                        ui,
                        Rect::from_center_size(
                            rect.right_center() - vec2(14., 0.),
                            Vec2::splat(16.),
                        ),
                        Glyph::Down,
                        v.text_color(),
                    );
                    text.max.x -= 18.;
                } else if show_key {
                    let cap = Rect::from_center_size(
                        rect.right_center() - vec2(7. + key * 0.5, 0.),
                        vec2(key, 18.),
                    );
                    ui.painter().rect(
                        cap,
                        4,
                        fill.lerp_to_gamma(tone, 0.06),
                        v.window_stroke,
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        cap.center(),
                        Align2::CENTER_CENTER,
                        self.key,
                        FontId::proportional(11.),
                        v.weak_text_color(),
                    );
                    text.max.x = cap.left() - 5.;
                }
                super::clipped_text(
                    ui,
                    text,
                    self.label,
                    12.5,
                    if strong || matches!(self.surface, Surface::Primary | Surface::Dashed) {
                        tone
                    } else {
                        v.text_color()
                    },
                );
            }
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if self.illustrated
            && enabled
            && !crate::theme::touch(ui.ctx())
            && !ui.input(|i| i.pointer.any_down())
        {
            return response.on_hover_ui(|ui| illustration(ui, self.icon, self.label));
        }
        let clipped = self.row
            && (icon_only
                || ui
                    .painter()
                    .layout_no_wrap(
                        self.label.to_owned(),
                        FontId::proportional(12.5),
                        egui::Color32::WHITE,
                    )
                    .size()
                    .x
                    + 39.
                    > width);
        if clipped || (!self.row && (icon_only || width < natural || !enabled)) {
            let tip = if self.key.is_empty() {
                self.label.to_owned()
            } else {
                format!("{}  ·  {}", self.label, self.key)
            };
            if enabled {
                response.on_hover_text(tip)
            } else {
                response.on_disabled_hover_text(tip)
            }
        } else {
            response
        }
    }
}

// Diagrams use the same two shapes for all four operations. Their outlines
// remain visible on the right, so even a subtraction has a clear reference.
pub(crate) fn illustration(ui: &mut Ui, icon: Glyph, label: &str) {
    ui.set_max_width((ui.ctx().content_rect().width() - 32.).clamp(152., 236.));
    ui.strong(label);
    let (rect, _) = ui.allocate_exact_size(vec2(148., 50.), egui::Sense::hover());
    let p = ui.painter();
    let accent = ui.visuals().selection.stroke.color;
    let subtle = ui.visuals().weak_text_color();
    let stroke = Stroke::new(1.4_f32, accent);
    let left = rect.left_center() + vec2(30., 0.);
    let right = rect.right_center() - vec2(30., 0.);
    for center in [left, right] {
        p.rect_filled(
            Rect::from_center_size(center, vec2(60., 48.)),
            7,
            accent.gamma_multiply(0.09),
        );
    }
    p.arrow(
        rect.center() - vec2(8., 0.),
        vec2(16., 0.),
        Stroke::new(1.4_f32, subtle),
    );
    if matches!(icon, Glyph::Stamp | Glyph::Heal) {
        let mark = |c| {
            for x in [-1., 0., 1.] {
                p.circle_filled(c + vec2(4. * x, 4. * x.abs()), 2.5, accent);
            }
        };
        if matches!(icon, Glyph::Stamp) {
            for c in [left, right] {
                mark(c - vec2(10., 6.));
            }
            for v in [vec2(10., 0.), vec2(0., 10.)] {
                let source = left - vec2(10., 6.);
                p.line_segment([source - v, source + v], Stroke::new(1_f32, subtle));
            }
            mark(right + vec2(10., 5.));
            p.circle_stroke(right + vec2(10., 6.), 10., stroke);
            ui.label(tr(
                "Click a source, then paint inside the selection. Alt-click to resample.",
            ));
        } else {
            for c in [left, right] {
                for y in [-9., -3., 3., 9.] {
                    p.line_segment(
                        [c + vec2(-19., y), c + vec2(19., y)],
                        Stroke::new(1_f32, subtle),
                    );
                }
            }
            p.circle_filled(left, 5., ui.visuals().text_color());
            p.circle_stroke(left, 10., stroke);
            ui.label(tr("Brush over a dust spot in the sky. Seyir blends in texture from nearby pixels. For a larger mark, try a few short strokes and undo just the last one if needed."));
        }
        return;
    }
    let boxes = |c| {
        (
            Rect::from_center_size(c - vec2(6., 5.), vec2(28., 22.)),
            Rect::from_center_size(c + vec2(6., 5.), vec2(28., 22.)),
        )
    };
    let (a, b) = boxes(left);
    p.rect_filled(a, 1, subtle.gamma_multiply(0.30));
    p.rect_stroke(a, 1, Stroke::new(1_f32, subtle), egui::StrokeKind::Inside);
    p.rect_stroke(b, 1, stroke, egui::StrokeKind::Inside);
    let (a, b) = boxes(right);
    let overlap = a.intersect(b);
    let fill = |r| {
        p.rect_filled(r, 0, accent);
    };
    match icon {
        Glyph::AddSelection => {
            fill(a);
            fill(b);
        }
        Glyph::SubtractSelection => {
            fill(Rect::from_min_max(
                a.min,
                egui::pos2(a.right(), overlap.top()),
            ));
            fill(Rect::from_min_max(
                a.left_bottom() - vec2(0., overlap.height()),
                overlap.left_bottom(),
            ));
        }
        Glyph::IntersectSelection => fill(overlap),
        _ => fill(b),
    }
    for r in [a, b] {
        p.rect_stroke(r, 1, Stroke::new(0.8_f32, subtle), egui::StrokeKind::Inside);
    }
}

#[test]
fn selection_and_brush_tips_fit_small_light_and_dark_windows() {
    for dark in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        for (icon, label) in [
            (Glyph::NewSelection, "New"),
            (Glyph::AddSelection, "Add"),
            (Glyph::SubtractSelection, "Subtract"),
            (Glyph::IntersectSelection, "Intersect"),
            (Glyph::Stamp, "Clone Stamp"),
            (Glyph::Heal, "Healing Brush"),
        ] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(270., 300.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        illustration(ui, icon, label);
                        assert!(ui.min_rect().right() < 270. && ui.min_rect().bottom() < 300.);
                    });
                },
            );
            assert!(out.shapes.len() > 6);
        }
    }
}
