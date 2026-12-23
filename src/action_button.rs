//! Inline commands with stable hit targets, including while a shortcut is held.
use super::{Glyph, glyph};
use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, Stroke, Ui, Vec2, Widget, vec2};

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
                    if strong { tone } else { v.text_color() },
                );
            }
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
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
