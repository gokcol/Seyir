//! The adjustments float over the viewer. The canvas owns the photo and its transforms.
use super::{Adjustments, DialogAction, Session};
use crate::i18n::tr;
use crate::{
    theme,
    viewer::panel_ui::{self, Glyph},
};
use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Light,
    Color,
    Detail,
}

fn tool(
    label: &'static str,
    icon: Glyph,
    width: f32,
    ink: Color32,
    fill: Option<Color32>,
) -> impl egui::Widget {
    move |ui: &mut Ui| {
        let id = egui::Id::new(label);
        let mut button = egui::Button::new((
            egui::Atom::custom(id, vec2(16., 16.)),
            RichText::new(tr(label))
                .size(crate::theme::caption_size(ui, tr(label), 12.5, width - 32.))
                .color(ink),
        ))
        .min_size(vec2(width, 30.))
        .corner_radius(8);
        if let Some(fill) = fill {
            button = button.fill(fill);
        } else {
            button = button.frame_when_inactive(false);
        }
        let result = button.atom_ui(ui);
        if let Some(rect) = result.rect(id) {
            panel_ui::glyph(ui, rect, icon, ink);
        }
        result.response
    }
}

impl Session {
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        clipboard: &mut Option<Adjustments>,
    ) -> Option<DialogAction> {
        self.receive_preview(ctx);
        let before = self.values;
        let bounds = ctx.content_rect().shrink(8.);
        let compact = bounds.height() < 458.;
        let width = 290_f32.min(bounds.width() - 26.);
        let area = egui::Area::new("seyir-light-color-palette".into())
            .order(egui::Order::Foreground)
            .movable(true)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(bounds.right_top() + vec2(-8., ((bounds.height() - 460.) * 0.5).max(0.)))
            .default_size(vec2(width + 26., 460.))
            .constrain_to(bounds);
        // Keep unrelated file actions out of the edit, without a dimming backdrop
        // or dismissing the user's adjustments on an outside click.
        ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
        let popup_open = egui::Popup::is_any_open(ctx);
        let escape = !popup_open
            && !crate::viewer::native_menu::text_focused(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut action = None;
        area.show(ctx, |ui| {
            theme::floating(ctx)
                .corner_radius(15)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    // A previous Detail tab is shorter. Measure against the viewport
                    // so the four-control tabs can grow in the same frame.
                    ui.set_max_height(bounds.height() - 22.);
                    ui.spacing_mut().item_spacing = vec2(6., if compact { 3. } else { 6. });
                    if self.applying {
                        ui.disable();
                    }
                    if self.header(ui, clipboard) || escape {
                        action = Some(DialogAction::Cancel);
                    }
                    ui.separator();
                    let max = (bounds.height() - if compact { 113. } else { 130. }).max(80.);
                    egui::ScrollArea::vertical()
                        .max_height(max)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            self.auto_buttons(ui);
                            self.preset_strip(ui, compact);
                            self.tabs(ui);
                            self.sliders(ui, compact);
                        });
                    ui.separator();
                    if let Some(next) = self.footer(ui) {
                        action = Some(next);
                    }
                });
        });
        if self.values != before {
            if self.values == Adjustments::default() {
                self.adjusted = None;
            }
            self.worker.submit(self.values);
        }
        if self.applying { None } else { action }
    }

    fn header(&mut self, ui: &mut Ui, clipboard: &mut Option<Adjustments>) -> bool {
        ui.horizontal(|ui| {
            let grip = panel_ui::drag_grip(ui);
            let (symbol, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            let accent = ui.visuals().selection.stroke.color;
            for (y, x) in [(-5., -3.), (0., 3.), (5., -1.)] {
                ui.painter().hline(
                    symbol.x_range().shrink(1.),
                    symbol.center().y + y,
                    Stroke::new(1.4_f32, accent),
                );
                ui.painter().circle(
                    symbol.center() + vec2(x, y),
                    2.,
                    ui.visuals().window_fill,
                    Stroke::new(1.4_f32, accent),
                );
            }
            let title = ui.add(
                egui::Label::new(RichText::new(tr("Light & Color")).strong().size(15.))
                    .selectable(false)
                    .sense(Sense::hover()),
            );
            panel_ui::drag_cursor(ui, grip.union(title.rect));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = panel_ui::action(ui, Glyph::Close, "Cancel", None, false)
                    .on_hover_text(format!("{} · Esc", tr("Cancel")))
                    .clicked();
                ui.menu_button(RichText::new("…").size(18.), |ui| {
                    ui.ctx().move_to_top(ui.layer_id());
                    ui.set_width(198.);
                    if ui
                        .add_enabled(
                            self.values != Adjustments::default(),
                            egui::Button::new(tr("Copy adjustments")),
                        )
                        .clicked()
                    {
                        *clipboard = Some(self.values);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            clipboard.is_some(),
                            egui::Button::new(tr("Paste adjustments")),
                        )
                        .clicked()
                        && let Some(values) = *clipboard
                    {
                        self.values = values;
                        ui.close();
                    }
                    self.presets.show(ui, &mut self.values);
                })
                .response
                .on_hover_text(tr("My presets"));
                close
            })
            .inner
        })
        .inner
    }

    fn auto_buttons(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            let accent = ui.visuals().selection.stroke.color;
            let soft = ui
                .visuals()
                .window_fill
                .lerp_to_gamma(ui.visuals().text_color(), 0.06);
            for (label, icon, preset, fill, ink) in [
                (
                    "Auto Enhance",
                    Glyph::Enhance,
                    self.levels.map(Adjustments::enhance),
                    ui.visuals().selection.bg_fill,
                    accent,
                ),
                (
                    "Auto Greyscale",
                    Glyph::Greyscale,
                    self.levels.map(Adjustments::greyscale),
                    soft,
                    ui.visuals().text_color(),
                ),
            ] {
                let button = tool(label, icon, width, ink, Some(fill));
                if ui
                    .add_enabled(preset.is_some_and(|p| p != self.values), button)
                    .clicked()
                    && let Some(preset) = preset
                {
                    self.values = preset;
                }
            }
        });
    }

    fn preset_strip(&mut self, ui: &mut Ui, compact: bool) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 4. * ui.spacing().item_spacing.x) / 5.;
            let height = if compact { 32. } else { 41. };
            for (i, (name, preset)) in Adjustments::presets().into_iter().enumerate() {
                let name = tr(name);
                let selected = self.values == preset;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width, height + 20.), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        selected,
                        name,
                    )
                });
                let image =
                    Rect::from_min_size(rect.min + vec2(2., 2.), vec2(width - 4., height - 2.));
                if let Some(texture) = self.thumbnails.get(i) {
                    egui::Image::new(texture)
                        .corner_radius(6)
                        .paint_at(ui, image);
                } else {
                    ui.painter()
                        .rect_filled(image, 6, ui.visuals().selection.bg_fill);
                }
                let accent = ui.visuals().selection.stroke.color;
                if selected || response.hovered() || response.has_focus() {
                    ui.painter().rect_stroke(
                        image.expand(2.),
                        8,
                        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, accent),
                        StrokeKind::Inside,
                    );
                }
                ui.painter().with_clip_rect(rect).text(
                    rect.center_bottom(),
                    Align2::CENTER_BOTTOM,
                    name,
                    FontId::proportional(crate::theme::caption_size(ui, name, 11.5, width - 3.)),
                    if selected {
                        accent
                    } else {
                        ui.visuals().text_color()
                    },
                );
                if response.clicked() {
                    self.values = preset;
                }
            }
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let visual = ui.visuals();
        let soft = visual.window_fill.lerp_to_gamma(visual.text_color(), 0.065);
        egui::Frame::new()
            .fill(soft)
            .corner_radius(10)
            .inner_margin(3)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let width = (ui.available_width() - 4.) / 3.;
                    for (tab, name, icon) in [
                        (
                            Tab::Light,
                            if crate::i18n::current() == crate::i18n::Language::English {
                                "Light"
                            } else {
                                "Lighting"
                            },
                            Glyph::Light,
                        ),
                        (Tab::Color, "Color", Glyph::Color),
                        (Tab::Detail, "Detail", Glyph::Detail),
                    ] {
                        let selected = self.tab == tab;
                        let visual = ui.visuals();
                        let ink = if selected {
                            visual.selection.stroke.color
                        } else {
                            visual.text_color()
                        };
                        let fill = if selected { visual.window_fill } else { soft };
                        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                        if ui.add(tool(name, icon, width, ink, Some(fill))).clicked() {
                            self.tab = tab;
                        }
                    }
                });
            });
    }

    fn sliders(&mut self, ui: &mut Ui, compact: bool) {
        let v = &mut self.values;
        ui.spacing_mut().item_spacing.y = if compact { 1. } else { 3. };
        ui.spacing_mut().interact_size.y = if compact { 17. } else { 20. };
        ui.push_id(self.tab as u8, |ui| match self.tab {
            Tab::Light => {
                slider(ui, "Brightness", &mut v.brightness, -100, None);
                slider(ui, "Contrast", &mut v.contrast, -100, None);
                slider(ui, "Shadows", &mut v.shadows, -100, None);
                slider(ui, "Highlights", &mut v.highlights, -100, None);
            }
            Tab::Color => {
                slider(
                    ui,
                    "Warmth",
                    &mut v.warmth,
                    -100,
                    Some(([72, 150, 247], [245, 174, 58])),
                );
                slider(
                    ui,
                    "Tint",
                    &mut v.tint,
                    -100,
                    Some(([39, 177, 114], [218, 96, 190])),
                );
                slider(
                    ui,
                    "Saturation",
                    &mut v.saturation,
                    -100,
                    Some(([144, 153, 168], [242, 109, 73])),
                );
                slider(
                    ui,
                    "Vibrance",
                    &mut v.vibrance,
                    -100,
                    Some(([57, 187, 171], [162, 100, 222])),
                );
            }
            Tab::Detail => {
                slider(ui, "Sharpness", &mut v.sharpness, 0, None);
                slider(ui, "Noise reduction", &mut v.denoise, 0, None);
                ui.add_space(6.);
                if ui
                    .add_enabled(
                        self.levels.is_some(),
                        egui::Button::new(tr("Restore faded photo")).corner_radius(8),
                    )
                    .clicked()
                    && let Some(auto) = self.levels
                {
                    *v = Adjustments {
                        contrast: auto.contrast.clamp(8, 42),
                        brightness: auto.brightness.clamp(-28, 28),
                        vibrance: 24,
                        shadows: 9,
                        highlights: -8,
                        denoise: 32,
                        ..Default::default()
                    };
                }
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui) -> Option<DialogAction> {
        let changed = self.values != Adjustments::default();
        ui.horizontal(|ui| {
            if self.applying {
                ui.spinner();
                ui.label(tr("Applying adjustments…"));
                return None;
            }
            let compare = ui
                .add_enabled(
                    changed,
                    tool(
                        "Compare",
                        Glyph::Interface,
                        89.,
                        ui.visuals().text_color(),
                        None,
                    ),
                )
                .on_hover_text(tr("Hold to see the image before these adjustments"));
            self.comparing = compare.enabled()
                && ui.input(|i| i.focused)
                && (compare.is_pointer_button_down_on()
                    || (compare.has_focus()
                        && ui.input(|i| {
                            i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter)
                        })));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let visual = ui.visuals();
                let apply = tool(
                    "Apply",
                    Glyph::Check,
                    80.,
                    visual.window_fill,
                    Some(visual.selection.stroke.color),
                );
                if ui.add_enabled(changed, apply).clicked() {
                    return Some(DialogAction::Apply);
                }
                if ui
                    .add_enabled(
                        changed,
                        tool(
                            "Reset",
                            Glyph::Refresh,
                            72.,
                            ui.visuals().text_color(),
                            None,
                        ),
                    )
                    .clicked()
                {
                    self.values = Adjustments::default();
                }
                None
            })
            .inner
        })
        .inner
    }
}

fn slider(ui: &mut Ui, name: &str, value: &mut i32, min: i32, colors: Option<([u8; 3], [u8; 3])>) {
    let accent = ui.visuals().selection.stroke.color;
    let label = ui
        .horizontal(|ui| {
            let label = ui.label(tr(name));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.visuals_mut().override_text_color = Some(if *value == 0 {
                    ui.visuals().weak_text_color()
                } else {
                    accent
                });
                ui.add(
                    egui::DragValue::new(value)
                        .range(min..=100)
                        .custom_formatter(|n, _| {
                            if n == 0. {
                                "0".into()
                            } else {
                                format!("{n:+.0}")
                            }
                        }),
                )
                .labelled_by(label.id);
            });
            label
        })
        .inner;
    // Keep egui's slider input, keyboard and accessibility behavior. Paint a
    // bipolar track from neutral for light and a spectrum for color controls.
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = ui.available_width();
            ui.set_opacity(0.);
            ui.add(
                egui::Slider::new(value, min..=100)
                    .show_value(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        })
        .inner
        .labelled_by(label.id);
    let rect = response.rect;
    let rail = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.));
    let span = rect.x_range().shrink(rect.height() / 2.5);
    let x = egui::remap(*value as f32, min as f32..=100., span);
    let painter = ui.painter();
    if let Some((from, to)) = colors {
        let mut mesh = egui::Mesh::default();
        for (point, rgb) in [
            (rail.left_top(), from),
            (rail.left_bottom(), from),
            (rail.right_top(), to),
            (rail.right_bottom(), to),
        ] {
            let [r, g, b] = rgb;
            mesh.colored_vertex(point, Color32::from_rgb(r, g, b));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(mesh);
    } else {
        painter.rect_filled(
            rail,
            2,
            ui.visuals()
                .window_fill
                .lerp_to_gamma(ui.visuals().text_color(), 0.21),
        );
        let zero = if min == 0 { span.min } else { rect.center().x };
        painter.rect_filled(
            Rect::from_two_pos(pos2(zero, rail.top()), pos2(x, rail.bottom())),
            2,
            accent,
        );
    }
    if min < 0 {
        painter.vline(
            rect.center().x,
            rail.y_range().expand(2.),
            Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
        );
    }
    painter.circle(
        pos2(x, rail.center().y),
        if response.hovered() || response.has_focus() {
            7.
        } else {
            5.7
        },
        ui.visuals().window_fill,
        Stroke::new(2.0_f32, accent),
    );
}
