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

impl Tab {
    fn magnitude(self, v: &Adjustments) -> i32 {
        match self {
            Self::Light => v
                .brightness
                .abs()
                .max(v.exposure.abs())
                .max(v.whites.abs())
                .max(v.blacks.abs())
                .max(v.contrast.abs())
                .max(v.shadows.abs())
                .max(v.highlights.abs()),
            Self::Color => v
                .warmth
                .abs()
                .max(v.tint.abs())
                .max(v.saturation.abs())
                .max(v.vibrance.abs()),
            Self::Detail => v
                .sharpness
                .max(v.denoise)
                .max(v.vignette)
                .max(v.clarity.abs())
                .max(v.dehaze.abs()),
        }
    }

    // Prefer Color when a look such as Natural has equally strong color and detail.
    fn for_preset(v: &Adjustments) -> Self {
        if *v == Adjustments::default() {
            return Self::Light;
        }
        [Self::Detail, Self::Light, Self::Color]
            .into_iter()
            .max_by_key(|tab| tab.magnitude(v))
            .unwrap()
    }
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
    // Only follow explicit preset choices. Dragging a slider never changes tabs.
    fn select_preset(&mut self, values: Adjustments) {
        self.fade_next = self.values != values;
        self.recipe = Some(values);
        self.strength = 100;
        self.values = values;
        self.tab = Tab::for_preset(&values);
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        clipboard: &mut Option<Adjustments>,
    ) -> Option<DialogAction> {
        self.receive_preview(ctx);
        let before = self.values;
        let bounds = ctx.content_rect().shrink(8.);
        let compact = bounds.height() < 650.;
        let width = 338_f32.min(bounds.width() - 26.);
        let area = egui::Area::new("seyir-light-color-palette".into())
            .order(egui::Order::Foreground)
            .movable(true)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(bounds.right_top() + vec2(-8., ((bounds.height() - 580.) * 0.5).max(0.)))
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
        let mut cancel = escape;
        if !popup_open && !crate::viewer::native_menu::text_focused(ctx) && !self.applying {
            if escape && self.split.take().is_some() {
                cancel = false;
                self.dragging_split = false;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::O)) {
                self.toggle_split();
            }
        }
        self.panel = area
            .show(ctx, |ui| {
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
                        if self.header(ui, clipboard) || cancel {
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
                                if let Some(recipe) = self.recipe {
                                    let old = self.strength;
                                    ui.push_id("strength", |ui| {
                                        inline_slider(ui, "Strength", &mut self.strength, 0, None);
                                    });
                                    if old != self.strength {
                                        self.values = recipe.at_strength(self.strength);
                                        self.fade_next = false;
                                    }
                                }
                                if self.histogram_open {
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 66.),
                                        Sense::hover(),
                                    );
                                    let histogram = if self.comparing {
                                        None
                                    } else {
                                        self.histogram.as_ref()
                                    };
                                    if let Some(hist) = histogram.or(self.source_histogram.as_ref())
                                    {
                                        hist.paint(ui, rect);
                                    }
                                }
                                self.tabs(ui);
                                let previous = self.values;
                                self.sliders(ui, compact);
                                if previous != self.values {
                                    self.fade_next = false;
                                    if self.recipe.is_some() {
                                        // The adjusted mix is the new 100% for subsequent scaling.
                                        self.recipe = Some(self.values);
                                        self.strength = 100;
                                    }
                                }
                            });
                        ui.separator();
                        if let Some(next) = self.footer(ui) {
                            action = Some(next);
                        }
                    });
            })
            .response
            .rect;
        if self.values != before {
            self.fade = None;
            if self.values == Adjustments::default() {
                self.adjusted = None;
                self.histogram = None;
                self.fade_next = false;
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
                let hist = ui.add(
                    egui::Button::new(RichText::new(" ").size(13.))
                        .min_size(vec2(27., 26.))
                        .corner_radius(7)
                        .selected(self.histogram_open),
                );
                hist.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        true,
                        self.histogram_open,
                        tr("RGB histogram"),
                    )
                });
                let base = hist.rect.center() + vec2(-7., 6.);
                for (i, h) in [4., 9., 6., 12., 8., 3.].into_iter().enumerate() {
                    let x = base.x + i as f32 * 2.8;
                    ui.painter()
                        .vline(x, base.y - h..=base.y, (1.75, ui.visuals().text_color()));
                }
                if hist.on_hover_text(tr("RGB histogram")).clicked() {
                    self.histogram_open = !self.histogram_open;
                }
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
                        self.select_preset(values);
                        ui.close();
                    }
                    if let Some(values) = self.presets.show(ui, self.values) {
                        self.select_preset(values);
                    }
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
                    self.enhance,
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
                    .add_enabled(
                        preset.is_some_and(|p| {
                            p != self.values
                                || (p != Adjustments::default() && self.tab != Tab::for_preset(&p))
                        }),
                        button,
                    )
                    .clicked()
                    && let Some(preset) = preset
                {
                    self.select_preset(preset);
                }
            }
        });
    }

    fn preset_strip(&mut self, ui: &mut Ui, compact: bool) {
        let height = if compact { 32. } else { 43. };
        let side = vec2(18., height + 20.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let width = (ui.available_width() - side.x * 2. - 18.) / 5.;
            let viewport = width * 5. + 12.;
            let arrow = |ui: &mut Ui, right: bool| {
                let text = if right { "›" } else { "‹" };
                let label = tr(if right {
                    "Next presets"
                } else {
                    "Previous presets"
                });
                let resp = ui.add_sized(
                    side,
                    egui::Button::new(RichText::new(text).size(19.)).frame_when_inactive(false),
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                });
                resp.on_hover_text(label).clicked()
            };
            let prev = arrow(ui, false);
            let scroll = egui::ScrollArea::horizontal()
                .id_salt("looks")
                .max_width(viewport)
                .max_height(side.y)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    for (i, (name, preset)) in Adjustments::presets().into_iter().enumerate() {
                        let name = preset_label(name);
                        let selected = self.recipe.unwrap_or(self.values) == preset;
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
                        let image = Rect::from_min_size(
                            rect.min + vec2(2., 2.),
                            vec2(width - 4., height - 2.),
                        );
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
                            FontId::proportional(crate::theme::caption_size(
                                ui,
                                name,
                                11.5,
                                width - 3.,
                            )),
                            if selected {
                                accent
                            } else {
                                ui.visuals().text_color()
                            },
                        );
                        if response.on_hover_text(name).clicked() {
                            self.select_preset(preset);
                        }
                    }
                });
            let next = arrow(ui, true);
            if next || prev {
                let mut state = scroll.state;
                state.offset.x = if next {
                    (scroll.content_size.x - viewport).max(0.)
                } else {
                    0.
                };
                state.store(ui.ctx(), scroll.id);
                ui.ctx().request_repaint();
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
                        let response = ui.add(tool(name, icon, width, ink, Some(fill)));
                        if tab.magnitude(&self.values) > 0 {
                            ui.painter().circle_filled(
                                response.rect.right_top() + vec2(-7., 6.),
                                2.4,
                                ui.visuals().selection.stroke.color,
                            );
                        }
                        if response.clicked() {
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
        let slider = if compact { inline_slider } else { slider };
        ui.push_id(self.tab as u8, |ui| match self.tab {
            Tab::Light => {
                slider(ui, "Exposure", &mut v.exposure, -100, None);
                slider(ui, "Brightness", &mut v.brightness, -100, None);
                slider(ui, "Contrast", &mut v.contrast, -100, None);
                slider(ui, "Shadows", &mut v.shadows, -100, None);
                slider(ui, "Highlights", &mut v.highlights, -100, None);
                slider(ui, "Whites", &mut v.whites, -100, None);
                slider(ui, "Blacks", &mut v.blacks, -100, None);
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
                slider(ui, "Clarity", &mut v.clarity, -100, None);
                slider(ui, "Dehaze", &mut v.dehaze, -100, None);
                slider(ui, "Vignette", &mut v.vignette, 0, None);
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

    fn toggle_split(&mut self) {
        self.dragging_split = false;
        self.split = if self.split.is_some() {
            None
        } else {
            Some(0.5)
        };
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
            let split = ui.add(
                egui::Button::new(" ")
                    .selected(self.split.is_some())
                    .min_size(vec2(32., 30.))
                    .corner_radius(8),
            );
            let label = tr("Split comparison");
            split.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    true,
                    self.split.is_some(),
                    label,
                )
            });
            let rect = split.rect.shrink(7.);
            let ink = ui.visuals().text_color();
            ui.painter()
                .rect_stroke(rect, 3, (1.3, ink), StrokeKind::Inside);
            ui.painter()
                .vline(rect.center().x, rect.y_range().expand(2.), (1.6, ink));
            ui.painter().circle_filled(rect.center(), 2.4, ink);
            if split.on_hover_text(format!("{label} · Shift+O")).clicked() {
                self.toggle_split();
            }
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
                        changed || self.recipe.is_some(),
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
                    self.recipe = None;
                    self.strength = 100;
                    self.split = None;
                    self.dragging_split = false;
                }
                None
            })
            .inner
        })
        .inner
    }
}

fn preset_label(name: &str) -> &str {
    // Paper orientation and photographic looks have different names in many languages.
    match name {
        "Landscape" | "Portrait" if crate::i18n::current() != crate::i18n::Language::English => {
            tr(if name == "Landscape" {
                "Landscape preset"
            } else {
                "Portrait preset"
            })
        }
        _ => tr(name),
    }
}

// A fast click on a preset followed by a click on a slider is not a
// double-click. Match the control, position and time of both releases.
fn repeat_click(ui: &Ui, response: &egui::Response) -> bool {
    if !response.enabled() || !response.contains_pointer() {
        return false;
    }
    let Some((time, pos)) = ui.input(|i| {
        i.pointer
            .button_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos().map(|p| (i.time, p)))
            .flatten()
    }) else {
        return false;
    };
    let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    let id = response.id.with("last-click");
    ui.data_mut(|data| {
        let last = data.get_temp::<(f64, egui::Pos2)>(id);
        if last.is_some_and(|(t, p)| time - t < delay && p.distance(pos) < 6.) {
            data.remove::<(f64, egui::Pos2)>(id);
            true
        } else {
            data.insert_temp(id, (time, pos));
            false
        }
    })
}

type Spectrum = Option<([u8; 3], [u8; 3])>;

fn inline_slider(ui: &mut Ui, name: &str, value: &mut i32, min: i32, colors: Spectrum) {
    control(ui, name, value, min, colors, true)
}
fn slider(ui: &mut Ui, name: &str, value: &mut i32, min: i32, colors: Spectrum) {
    control(ui, name, value, min, colors, false)
}
fn control(ui: &mut Ui, name: &str, value: &mut i32, min: i32, colors: Spectrum, inline: bool) {
    let accent = ui.visuals().selection.stroke.color;
    let strength = name == "Strength";
    let reset = if strength { 100 } else { 0 };
    let ink = if *value != reset {
        accent
    } else {
        ui.visuals().text_color()
    };
    let label = ui
        .horizontal(|ui| {
            let size = if inline {
                theme::caption_size(ui, tr(name), 12., 100.)
            } else {
                13.
            };
            let label = ui.add(
                egui::Label::new(RichText::new(tr(name)).size(size).color(ink))
                    .selectable(false)
                    .sense(Sense::click()),
            );
            if repeat_click(ui, &label) {
                *value = reset;
            }
            if inline {
                ui.add_space((104. - label.rect.width()).max(0.));
                let width = (ui.available_width() - 62.).max(44.);
                track(ui, label.id, value, min, colors, width, reset);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.visuals_mut().override_text_color = Some(if *value == reset {
                    ui.visuals().weak_text_color()
                } else {
                    accent
                });
                let number = egui::DragValue::new(value)
                    .range(min..=100)
                    .custom_formatter(move |n, _| {
                        if strength {
                            format!("{n:.0}")
                        } else if n == 0. {
                            "0".into()
                        } else {
                            format!("{n:+.0}")
                        }
                    });
                ui.add(if strength { number.suffix("%") } else { number })
                    .labelled_by(label.id);
            });
            label
        })
        .inner;
    if !inline {
        track(
            ui,
            label.id,
            value,
            min,
            colors,
            ui.available_width(),
            reset,
        );
    }
}

fn track(
    ui: &mut Ui,
    label: egui::Id,
    value: &mut i32,
    min: i32,
    colors: Spectrum,
    width: f32,
    reset: i32,
) {
    let accent = ui.visuals().selection.stroke.color;
    // Keep egui's slider input, keyboard and accessibility behavior. Paint a
    // bipolar track from neutral for light and a spectrum for color controls.
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            ui.set_opacity(0.);
            ui.add(
                egui::Slider::new(value, min..=100)
                    .show_value(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        })
        .inner
        .labelled_by(label);
    if response.is_pointer_button_down_on() {
        response.request_focus();
    }
    if response.enabled() && response.contains_pointer() {
        if repeat_click(ui, &response) {
            *value = reset;
        }
        if response.has_focus() {
            let delta = ui.input_mut(|i| {
                if !i.modifiers.is_none() {
                    return 0.;
                }
                let delta = i.raw_scroll_delta.y;
                i.smooth_scroll_delta.y = 0.;
                delta
            });
            if delta != 0. {
                *value = (*value + delta.signum() as i32).clamp(min, 100);
            }
        }
    }
    let rect = response.rect;
    if *value != reset {
        ui.painter()
            .rect_filled(rect.shrink2(vec2(0., 1.)), 6, accent.gamma_multiply(0.075));
    }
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
        if *value != reset {
            accent
        } else {
            ui.visuals().window_fill
        },
        Stroke::new(2.0_f32, accent),
    );
    if *value != reset {
        painter.circle_filled(pos2(x, rail.center().y), 2.2, ui.visuals().window_fill);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Decoded, Viewer};
    use super::*;
    use egui::{Event, FullOutput, Key, Modifiers, Shape};
    use std::sync::Arc;

    #[test]
    fn palette_strength_histogram_split_and_slider_input_work_together() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let photo = Arc::new(Decoded {
            pixels: image::RgbaImage::from_pixel(120, 80, image::Rgba([180, 130, 90, 255])),
            format: "PNG".into(),
        });
        let tex = super::super::super::load_texture(&ctx, "test photo", &photo.pixels);
        let source = tex.id();
        v.original = Some(photo.clone());
        v.picture = Some((photo, tex));
        v.canvas.angle = 24.;
        v.start_light_color(&ctx);
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    v.show_light_color(ctx);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| v.image_stage(ui, false));
                },
            )
        };
        let label = |out: &FullOutput, name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing label {name}"))
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let click = |v: &mut Viewer, pos| {
            frame(v, vec![Event::PointerMoved(pos)]);
            frame(v, vec![button(pos, true)]);
            frame(v, vec![button(pos, false)]);
            frame(v, vec![])
        };
        let key = |key, modifiers| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    modifiers,
                    pressed,
                    repeat: false,
                    physical_key: None,
                })
                .to_vec()
        };
        frame(&mut v, vec![]);
        let mut out = frame(&mut v, vec![]);
        assert!(!v.light_color.as_ref().unwrap().histogram_open);
        out = click(&mut v, label(&out, "Warm"));
        let y = label(&out, "Strength").y;
        let rail = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if (r.rect.center().y - y).abs() < 2.
                        && r.rect.width() > 110.
                        && r.rect.height() == 4. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("strength rail");
        out = click(&mut v, rail.center());
        let session = v.light_color.as_ref().unwrap();
        assert_eq!(session.strength, 50);
        assert_eq!(session.values.warmth, 16);
        let split_button = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.rect.size() == vec2(18., 16.)
                        && (r.rect.center().y - label(&out, "Compare").y).abs() < 3. =>
                {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .expect("split icon");
        click(&mut v, split_button);
        assert_eq!(v.light_color.as_ref().unwrap().split, Some(0.5));
        let middle = pos2(520., 400.);
        let left = pos2(485., 400.);
        frame(
            &mut v,
            vec![Event::PointerMoved(middle), button(middle, true)],
        );
        frame(&mut v, vec![Event::PointerMoved(left)]);
        out = frame(&mut v, vec![button(left, false)]);
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,Shape::Mesh(m) if m.texture_id==source && (s.clip_rect.right()-left.x).abs()<1.)));
        let bar = label(&out, "Warmth") + vec2(45., 22.);
        click(&mut v, bar);
        let warmth = v.light_color.as_ref().unwrap().values.warmth;
        frame(
            &mut v,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(v.light_color.as_ref().unwrap().values.warmth, warmth + 1);
        click(&mut v, bar);
        let session = v.light_color.as_ref().unwrap();
        assert_eq!(session.values.warmth, 0);
        assert_eq!(session.values.tint, 3);
        assert!(session.split.is_some());
        out = frame(&mut v, key(Key::Escape, Modifiers::NONE));
        assert!(v.light_color.as_ref().unwrap().split.is_none());
        let hist = label(&out, "…") + vec2(33., 0.);
        click(&mut v, hist);
        assert!(v.light_color.as_ref().unwrap().histogram_open);
        frame(&mut v, key(Key::O, Modifiers::SHIFT));
        assert!(v.light_color.as_ref().unwrap().split.is_some());
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        assert!(v.light_color.is_none() && !v.has_pixel_edits());
        assert_eq!(v.canvas.angle, 24.);
        v.start_light_color(&ctx);
        assert!(!v.light_color.as_ref().unwrap().histogram_open);
    }
}
