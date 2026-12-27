//! The adjustments float over the viewer. The canvas owns the photo and its transforms.
use super::{Adjustments, DialogAction, Session, guide};
use crate::i18n::tr;
use crate::{
    theme,
    viewer::panel_ui::{self, ActionButton, Glyph},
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
                .max(v.vignette.abs())
                .max(v.grain)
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
        self.filter = None;
        self.strength = 100;
        self.values = values;
        self.tab = Tab::for_preset(&values);
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        clipboard: &mut Option<Adjustments>,
        confirming: bool,
    ) -> Option<DialogAction> {
        self.receive_preview(ctx);
        let before = self.values;
        let histogram_was_open = self.histogram_open;
        let clipping_was_on = self.clipping;
        let bounds = ctx.content_rect().shrink(8.);
        let compact = bounds.height() < 650.;
        let width = 338_f32.min(bounds.width() - 26.);
        let placement = crate::viewer::panel_memory::Panel::new(
            ctx,
            "floating-color.json",
            bounds,
            bounds.right_top() + vec2(-width - 34., ((bounds.height() - 580.) * 0.5).max(0.)),
            vec2(width + 26., 460.),
        );
        let area = egui::Area::new(super::PALETTE.into())
            .order(egui::Order::Foreground)
            .fade_in(theme::smooth(ctx))
            .movable(true)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(placement.rect.right_top())
            .default_size(vec2(width + 26., 460.))
            .constrain_to(bounds);
        // Keep unrelated file actions out of the edit, without a dimming backdrop
        // or dismissing the user's adjustments on an outside click.
        ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
        let popup_open = egui::Popup::is_any_open(ctx);
        let escape = !confirming
            && !popup_open
            && !crate::viewer::native_menu::text_focused(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut action = None;
        let mut cancel = escape;
        if !confirming
            && !popup_open
            && !crate::viewer::native_menu::text_focused(ctx)
            && !self.applying
        {
            if escape && self.magnifier.active() {
                self.magnifier.close();
                cancel = false;
            } else if escape && std::mem::take(&mut self.clipping) {
                cancel = false;
            } else if escape && self.split.take().is_some() {
                cancel = false;
                self.dragging_split = false;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::O)) {
                self.toggle_split();
            } else if self.magnifier.key_input(ctx, egui::Key::M) && self.magnifier.active() {
                self.split = None;
                self.dragging_split = false;
            }
        } else if self.magnifier.temporary() {
            self.magnifier.cancel_hold();
        }
        self.panel = area
            .show(ctx, |ui| {
                theme::floating(ctx)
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
                                        control(ui, "Strength", &mut self.strength, 0, None, true)
                                            .on_hover_ui(|ui| {
                                                self.guide.tip(
                                                    ui,
                                                    "Strength",
                                                    self.thumbnails
                                                        .get(Adjustments::presets().len()),
                                                    Some(recipe),
                                                    self.strength != 100,
                                                )
                                            });
                                    });
                                    if old != self.strength {
                                        self.values = recipe.at_strength(self.strength);
                                        self.fade_next = false;
                                    }
                                }
                                if self.clipping {
                                    let counts = self
                                        .clip_mask
                                        .as_ref()
                                        .filter(|(v, _, _)| *v == self.values)
                                        .map(|(_, _, p)| *p);
                                    guide::clipping_summary(ui, counts);
                                }
                                if self.histogram_open {
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 66.),
                                        Sense::hover(),
                                    );
                                    let histogram = if self.comparing || self.adjusted.is_none() {
                                        self.source_histogram.as_ref()
                                    } else {
                                        self.histogram.as_ref()
                                    };
                                    if let Some(hist) = histogram {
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
                                        self.filter =
                                            self.filter.map(|look| look.at_strength(self.strength));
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
        placement.remember(ctx, self.panel);
        if self.values != before {
            self.fade = None;
            if !self.histogram_open {
                self.histogram = None;
            }
            if self.values == Adjustments::default() {
                self.adjusted = None;
                self.histogram = None;
                self.fade_next = false;
            }
            self.request_preview(true);
        } else if self.clipping && !clipping_was_on
            || self.histogram_open
                && !histogram_was_open
                && (self.source_histogram.is_none()
                    || (self.values != Adjustments::default() && self.histogram.is_none()))
        {
            self.request_preview(false);
        }
        if !self.clipping {
            self.clip_mask = None;
        }
        if self.applying { None } else { action }
    }

    fn reset_adjustments(&mut self) {
        self.values = Adjustments::default();
        self.recipe = None;
        self.filter = None;
        self.strength = 100;
        self.split = None;
        self.dragging_split = false;
    }

    fn more_filters(&mut self, ui: &mut Ui) {
        let current = self.recipe.unwrap_or(self.values);
        let selected = Adjustments::filters().iter().any(|(_, v)| *v == current);
        let button = ui
            .add(
                ActionButton::new(Glyph::Enhance, "More filters…")
                    .compact(true)
                    .active(selected),
            )
            .on_hover_text(tr("More filters…"));
        egui::Popup::menu(&button).show(|ui| {
            ui.ctx().move_to_top(ui.layer_id());
            ui.set_width(286.);
            ui.strong(tr("More filters…"));
            ui.separator();
            egui::Grid::new("photo-filters")
                .num_columns(4)
                .spacing(vec2(6., 6.))
                .show(ui, |ui| {
                    for (i, (name, look)) in Adjustments::filter_choices().enumerate() {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(66., 70.), Sense::click());
                        let label = tr(name);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                ui.is_enabled(),
                                current == look,
                                label,
                            )
                        });
                        let image = Rect::from_min_size(rect.min + vec2(2., 2.), vec2(62., 48.));
                        if let Some(texture) = self.thumbnails.get(Adjustments::presets().len() + i)
                        {
                            egui::Image::new(texture)
                                .corner_radius(7)
                                .paint_at(ui, image);
                        }
                        if current == look || response.hovered() || response.has_focus() {
                            ui.painter().rect_stroke(
                                image.expand(2.),
                                9,
                                Stroke::new(2_f32, ui.visuals().selection.stroke.color),
                                StrokeKind::Inside,
                            );
                        }
                        ui.painter().with_clip_rect(rect).text(
                            rect.center_bottom(),
                            Align2::CENTER_BOTTOM,
                            label,
                            FontId::proportional(theme::caption_size(ui, label, 12., 65.)),
                            ui.visuals().text_color(),
                        );
                        if response.on_hover_text(label).clicked() {
                            if look == Adjustments::default() {
                                self.reset_adjustments();
                            } else {
                                self.select_preset(look);
                                self.filter = Some(look);
                            }
                            ui.close();
                        }
                        if i == 3 {
                            ui.end_row();
                        }
                    }
                });
        });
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
            let name = tr("Light & Color");
            let title = ui.add_sized(
                vec2(94., 26.),
                egui::Label::new(
                    RichText::new(name)
                        .strong()
                        .size(theme::caption_size(ui, name, 15., 94.)),
                )
                .truncate()
                .selectable(false)
                .sense(Sense::hover()),
            );
            panel_ui::drag_cursor(ui, grip.union(title.rect));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = panel_ui::close_button(ui).clicked();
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
                            ActionButton::new(Glyph::Copy, "Copy adjustments"),
                        )
                        .clicked()
                    {
                        *clipboard = Some(self.values);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            clipboard.is_some(),
                            ActionButton::new(Glyph::Paste, "Paste adjustments"),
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
                self.more_filters(ui);
                self.inspection_tools(ui);
                close
            })
            .inner
        })
        .inner
    }

    fn inspection_tools(&mut self, ui: &mut Ui) {
        use super::inspect::{LIGHT, SHADOW};
        let button = |text: &str, active| {
            egui::Button::new(RichText::new(text).strong().size(12.))
                .min_size(vec2(28., 26.))
                .corner_radius(7)
                .selected(active)
        };
        let warning = ui.add(button(" ", self.clipping));
        let label = tr("Show clipping");
        warning.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, self.clipping, label)
        });
        for (offset, color) in [(-4., SHADOW), (4., LIGHT)] {
            ui.painter()
                .circle_filled(warning.rect.center() + vec2(offset, 0.), 4., color);
        }
        if warning.on_hover_ui(guide::clipping_tip).clicked() {
            self.clipping = !self.clipping;
        }
        let adjusted = self.magnifier.options.percent != 100;
        let lens = ui.add(button(
            if adjusted { " " } else { "1:1" },
            self.magnifier.active(),
        ));
        if adjusted {
            crate::chrome::Icon::Magnifier.paint(
                ui.painter(),
                lens.rect.center(),
                ui.visuals().text_color(),
            );
        }
        let name = tr("Magnifier");
        lens.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                true,
                self.magnifier.active(),
                name,
            )
        });
        if lens
            .on_hover_ui(|ui| {
                ui.strong(format!("{name} · 100%–800%"));
                ui.label(tr("Press M to toggle. Hold M for a quick look."));
                ui.label(tr(
                    "Scroll or pinch to zoom. Drag to move. Double-click to reset.",
                ));
                ui.label(tr("Drag a corner to resize."));
            })
            .clicked()
        {
            self.magnifier.toggle();
            self.split = None;
            self.dragging_split = false;
        }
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
        let page = ui.horizontal(|ui| {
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
                                .corner_radius(8)
                                .paint_at(ui, image);
                        } else {
                            ui.painter()
                                .rect_filled(image, 8, ui.visuals().selection.bg_fill);
                        }
                        let accent = ui.visuals().selection.stroke.color;
                        if selected || response.hovered() || response.has_focus() {
                            ui.painter().rect_stroke(
                                image.expand(2.),
                                10,
                                Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, accent),
                                StrokeKind::Inside,
                            );
                        }
                        if selected {
                            let center = image.right_top() + vec2(-9., 9.);
                            ui.painter()
                                .circle_filled(center, 7., ui.visuals().window_fill);
                            panel_ui::glyph(
                                ui,
                                Rect::from_center_size(center, vec2(14., 14.)),
                                Glyph::Check,
                                accent,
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
                            self.filter = Some(preset);
                        }
                    }
                });
            let next = arrow(ui, true);
            let mut state = scroll.state;
            let end = (scroll.content_size.x - viewport).max(0.);
            if next || prev {
                state.offset.x = if next { end } else { 0. };
                state.store(ui.ctx(), scroll.id);
                ui.ctx().request_repaint();
            }
            (
                state.offset.x.clamp(0., end),
                scroll.content_size.x,
                viewport,
            )
        });
        let (offset, total, viewport) = page.inner;
        if !compact && total > viewport {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.), Sense::hover());
            let rail = Rect::from_center_size(row.center(), vec2(48., 3.));
            let scale = rail.width() / total;
            let visible = Rect::from_min_size(
                rail.min + vec2(offset * scale, 0.),
                vec2(viewport * scale, 3.),
            );
            ui.painter()
                .rect_filled(rail, 2, ui.visuals().window_stroke.color);
            ui.painter()
                .rect_filled(visible, 2, ui.visuals().selection.stroke.color);
        }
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
                            if crate::i18n::current().is_english() {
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
        let original = self.thumbnails.get(Adjustments::presets().len());
        let mut slider = |ui: &mut Ui, name: &str, value: &mut i32, min, colors| {
            control(ui, name, value, min, colors, compact)
                .on_hover_ui(|ui| self.guide.tip(ui, name, original, None, *value != 0));
        };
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
                let rgb = Color32::from_rgb;
                let visual = ui.visuals();
                let dark = visual.dark_mode;
                let neutral = visual
                    .window_fill
                    .lerp_to_gamma(visual.text_color(), if dark { 0.46 } else { 0.16 });
                for (name, value, ramp) in [
                    (
                        "Warmth",
                        &mut v.warmth,
                        [rgb(71, 123, 240), neutral, rgb(255, 173, 53)],
                    ),
                    (
                        "Tint",
                        &mut v.tint,
                        [rgb(25, 183, 130), neutral, rgb(224, 98, 179)],
                    ),
                    (
                        "Saturation",
                        &mut v.saturation,
                        [
                            rgb(146, 156, 170),
                            if dark {
                                rgb(165, 129, 118)
                            } else {
                                rgb(233, 189, 172)
                            },
                            rgb(246, 92, 63),
                        ],
                    ),
                    (
                        "Vibrance",
                        &mut v.vibrance,
                        [
                            rgb(20, 179, 175),
                            if dark {
                                rgb(116, 141, 203)
                            } else {
                                rgb(167, 191, 232)
                            },
                            rgb(153, 80, 234),
                        ],
                    ),
                ] {
                    slider(ui, name, value, -100, Some(ramp));
                }
            }
            Tab::Detail => {
                slider(ui, "Clarity", &mut v.clarity, -100, None);
                slider(ui, "Dehaze", &mut v.dehaze, -100, None);
                slider(ui, "Vignette", &mut v.vignette, -100, None);
                slider(ui, "Film grain", &mut v.grain, 0, None);
                slider(ui, "Sharpness", &mut v.sharpness, 0, None);
                slider(ui, "Noise reduction", &mut v.denoise, 0, None);
                ui.add_space(6.);
                if ui
                    .add_enabled(
                        self.levels.is_some(),
                        ActionButton::new(Glyph::Enhance, "Restore faded photo"),
                    )
                    .clicked()
                    && let Some(auto) = self.levels
                {
                    self.filter = None;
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
        self.magnifier.close();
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
            ui.spacing_mut().item_spacing.x = 4.;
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
                        82.,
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
                    73.,
                    visual.window_fill,
                    Some(visual.selection.stroke.color),
                );
                if ui.add_enabled(changed, apply).clicked() {
                    return Some(DialogAction::Apply);
                }
                let cancel =
                    egui::Button::new(RichText::new(tr("Cancel")).size(theme::caption_size(
                        ui,
                        tr("Cancel"),
                        12.5,
                        53.,
                    )))
                    .min_size(vec2(61., 30.))
                    .corner_radius(8);
                if ui.add(cancel).clicked() {
                    return Some(DialogAction::Cancel);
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
                    self.reset_adjustments();
                }
                None
            })
            .inner
        })
        .inner
    }
}

pub(in crate::viewer) fn preset_label(name: &str) -> &str {
    // Paper orientation and photographic looks have different names in many languages.
    match name {
        "Landscape" | "Portrait" if !crate::i18n::current().is_english() => {
            tr(if name == "Landscape" {
                "Landscape preset"
            } else {
                "Portrait preset"
            })
        }
        _ => tr(name),
    }
}

use crate::theme::repeat_click;

type Spectrum = Option<[Color32; 3]>;

fn control(
    ui: &mut Ui,
    name: &str,
    value: &mut i32,
    min: i32,
    colors: Spectrum,
    inline: bool,
) -> egui::Response {
    let accent = ui.visuals().selection.stroke.color;
    let strength = name == "Strength";
    let reset = if strength { 100 } else { 0 };
    let label = ui
        .horizontal(|ui| {
            let size = if inline {
                theme::caption_size(ui, tr(name), 12., 100.)
            } else {
                13.
            };
            let label = ui.add(
                egui::Label::new(RichText::new(tr(name)).size(size))
                    .selectable(false)
                    .sense(Sense::click()),
            );
            if repeat_click(ui, &label) {
                *value = reset;
            }
            let label = if *value != reset {
                label.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                label
            };
            if inline {
                ui.add_space((104. - label.rect.width()).max(0.));
                let width = (ui.available_width() - 62.).max(44.);
                track(ui, label.id, value, min, colors, Some(width), reset);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let changed = *value != reset;
                ui.spacing_mut().interact_size.x = 42.;
                let visual = ui.visuals_mut();
                visual.override_text_color = Some(if changed {
                    accent
                } else {
                    visual.weak_text_color()
                });
                let fill = if changed {
                    visual
                        .window_fill
                        .lerp_to_gamma(accent, if visual.dark_mode { 0.14 } else { 0.10 })
                } else {
                    Color32::TRANSPARENT
                };
                let idle = &mut visual.widgets.inactive;
                idle.weak_bg_fill = fill;
                idle.bg_fill = fill;
                idle.bg_stroke = Stroke::NONE;
                idle.corner_radius = 6.into();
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
        track(ui, label.id, value, min, colors, None, reset);
    }
    label
}

fn track(
    ui: &mut Ui,
    label: egui::Id,
    value: &mut i32,
    min: i32,
    colors: Spectrum,
    inline_width: Option<f32>,
    reset: i32,
) {
    let compact = inline_width.is_some();
    let width = inline_width.unwrap_or_else(|| ui.available_width());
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
    // Match egui's circular slider bounds so the thumb stays under the pointer.
    let radius = rect.height() / 2.5;
    let span = rect.x_range().shrink(radius);
    let x = egui::remap(*value as f32, min as f32..=100., span);
    let center = pos2(x, rect.center().y);
    let thickness = match (colors.is_some(), compact) {
        (true, false) => 8.,
        (true, true) | (false, false) => 6.,
        (false, true) => 5.,
    };
    let rail = Rect::from_center_size(rect.center(), vec2(span.span(), thickness));
    let painter = ui.painter();
    let visual = ui.visuals();
    let surface = visual.window_fill;
    let muted = visual.weak_text_color();
    let zero = if min == 0 { span.min } else { rect.center().x };
    let dot = if let Some(ramp) = colors {
        paint_spectrum(painter, rail, ramp);
        if *value == 0 {
            muted
        } else {
            ramp[if *value < 0 { 0 } else { 2 }]
        }
    } else {
        painter.rect_filled(rail, 3, surface.lerp_to_gamma(visual.text_color(), 0.21));
        painter.rect_filled(
            Rect::from_two_pos(pos2(zero, rail.top()), pos2(x, rail.bottom())),
            3,
            accent,
        );
        accent
    };
    let dragging = dragging_slider(&response);
    if dragging {
        let divisions = if min < 0 && !compact { 40 } else { 20 };
        paint_ruler(
            ui,
            rail,
            divisions,
            colors.is_none().then_some(zero.min(x)..=zero.max(x)),
        );
    } else if min < 0 {
        painter.vline(
            zero,
            rail.y_range().expand(2.),
            Stroke::new(1.0_f32, muted.gamma_multiply(0.75)),
        );
    }

    let r = radius.min(if compact { 7. } else { 8. });
    if dragging || response.hovered() || response.has_focus() {
        painter.circle_filled(
            center,
            r + if compact { 1.5 } else { 2. },
            accent.gamma_multiply(0.24),
        );
    }
    painter.circle_filled(
        center + vec2(0., 1.),
        r + 0.5,
        Color32::from_black_alpha(if visual.dark_mode { 70 } else { 34 }),
    );
    painter.circle(
        center,
        r,
        Color32::WHITE,
        Stroke::new(1.0_f32, Color32::from_black_alpha(36)),
    );
    painter.circle_filled(center, r * 0.47, dot);
}

// egui sliders capture on press. Wait for motion, then keep the ruler until
// release, including when the user pauses or drags back through the origin.
fn dragging_slider(response: &egui::Response) -> bool {
    if !response.dragged_by(egui::PointerButton::Primary) {
        return false;
    }
    let moved = response.ctx.input(|i| {
        i.pointer
            .total_drag_delta()
            .is_some_and(|delta| delta.x.abs() >= 1.)
    });
    response.ctx.data_mut(|data| {
        let active = data.get_temp_mut_or_default::<bool>(response.id.with("ruler"));
        *active = moved || (*active && !response.drag_started());
        *active
    })
}

fn paint_ruler(ui: &Ui, rail: Rect, divisions: i32, filled: Option<std::ops::RangeInclusive<f32>>) {
    for tick in 0..=divisions {
        let position = egui::lerp(rail.x_range(), tick as f32 / divisions as f32);
        let major = tick % 5 == 0;
        let height = if major { 14. } else { 9. };
        let ink = if filled
            .as_ref()
            .is_some_and(|range| range.contains(&position))
        {
            ui.visuals().window_fill
        } else {
            ui.visuals().text_color()
        };
        ui.painter().vline(
            position,
            rail.center().y - height * 0.5..=rail.center().y + height * 0.5,
            Stroke::new(1.0_f32, ink.gamma_multiply(if major { 0.76 } else { 0.44 })),
        );
    }
}

fn paint_spectrum(painter: &egui::Painter, rail: Rect, colors: [Color32; 3]) {
    let mut mesh = egui::Mesh::default();
    for (x, color) in [rail.left(), rail.center().x, rail.right()]
        .into_iter()
        .zip(colors)
    {
        mesh.colored_vertex(pos2(x, rail.top()), color);
        mesh.colored_vertex(pos2(x, rail.bottom()), color);
    }
    for start in [0, 2] {
        mesh.add_triangle(start, start + 1, start + 2);
        mesh.add_triangle(start + 2, start + 1, start + 3);
    }
    painter.add(mesh);
    let radius = rail.height() * 0.5;
    painter.circle_filled(rail.left_center(), radius, colors[0]);
    painter.circle_filled(rail.right_center(), radius, colors[2]);
}

#[cfg(test)]
mod tests {
    use super::super::{Decoded, Viewer};
    use super::*;
    use egui::{Event, FullOutput, Key, Modifiers, Shape};
    use std::sync::Arc;

    #[test]
    fn spectrum_ruler_follows_only_the_dragged_slider_in_both_themes() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, crate::layout::Layout::FloatingControls);
        let photo = Arc::new(Decoded {
            pixels: image::RgbaImage::new(12, 12),
            format: "PNG".into(),
        });
        let mut palette = Session::new(&ctx, photo, 0.);
        palette.tab = Tab::Color;
        let mut previous_neutral = None;
        for mode in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.set_theme(mode);
            for compact in [false, true] {
                palette.values = Adjustments::default();
                let mut frame = |events| {
                    ctx.run(
                        egui::RawInput {
                            events,
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(354., 280.),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default()
                                .show(ctx, |ui| palette.sliders(ui, compact));
                        },
                    )
                };
                let idle = frame(vec![]);
                let spectra: Vec<_> = idle
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Mesh(mesh) if mesh.vertices.len() == 6 => Some(mesh),
                        _ => None,
                    })
                    .collect();
                assert_eq!(spectra.len(), 4);
                let warmth = spectra[0];
                let neutral = warmth.vertices[2].color;
                if !compact {
                    assert_ne!(previous_neutral, Some(neutral));
                    previous_neutral = Some(neutral);
                }
                let rail = warmth.calc_bounds();
                let start = rail.center();
                let end = pos2(start.x + rail.width() / 4., start.y);
                let press = |pressed| Event::PointerButton {
                    pos: start,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                let ticks = |out: &FullOutput| {
                    out.shapes
                        .iter()
                        .filter(|s| match &s.shape {
                            Shape::LineSegment { points: [a, b], .. }
                                if a.x == b.x && matches!((b.y - a.y).abs(), 9. | 14.) =>
                            {
                                assert!(
                                    ((a.y + b.y) * 0.5 - start.y).abs() < 0.5,
                                    "ruler leaked into another row"
                                );
                                true
                            }
                            _ => false,
                        })
                        .count()
                };
                let count = if compact { 21 } else { 41 };
                assert_eq!(ticks(&idle), 0);
                assert_eq!(ticks(&frame(vec![Event::PointerMoved(start)])), 0);
                assert_eq!(ticks(&frame(vec![press(true)])), 0);
                assert_eq!(ticks(&frame(vec![])), 0);
                assert_eq!(ticks(&frame(vec![Event::PointerMoved(end)])), count);
                assert_eq!(ticks(&frame(vec![])), count);
                assert_eq!(ticks(&frame(vec![Event::PointerMoved(start)])), count);
                assert_eq!(ticks(&frame(vec![press(false)])), 0);
                assert_eq!(ticks(&frame(vec![press(true)])), 0);
                assert_eq!(ticks(&frame(vec![press(false)])), 0);
                assert_eq!(
                    ticks(&frame(vec![Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0., 1.),
                        modifiers: Modifiers::NONE
                    }])),
                    0
                );
                assert_eq!(palette.values.warmth, 1);
            }
        }
    }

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
                        // Use the layout box. Glyph bounds depend on the platform font.
                        Some(t.pos + t.galley.size() * 0.5)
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
        let filters = label(&out, "…") - vec2(34., 0.);
        out = click(&mut v, filters);
        for (name, _) in Adjustments::filter_choices() {
            assert!(ctx.content_rect().contains(label(&out, name)));
        }
        out = click(&mut v, label(&out, "35mm"));
        let session = v.light_color.as_ref().unwrap();
        assert_eq!(session.values, Adjustments::filters()[1].1);
        assert_eq!(session.strength, 100);
        assert!(!egui::Popup::is_any_open(&ctx));
        out = click(&mut v, label(&out, "…") - vec2(34., 0.));
        out = click(&mut v, label(&out, "Original"));
        assert_eq!(
            v.light_color.as_ref().unwrap().values,
            Adjustments::default()
        );
        assert!(v.light_color.as_ref().unwrap().recipe.is_none());
        out = click(&mut v, label(&out, "Warm"));
        let y = label(&out, "Strength").y;
        let rail = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if (r.rect.center().y - y).abs() < 5.
                        && r.rect.width() > 110.
                        && (r.rect.height() - 5.).abs() < 0.5 =>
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
                    if (r.rect.size() - vec2(18., 16.)).length() < 0.5
                        && (r.rect.center().y - label(&out, "Compare").y).abs() < 5. =>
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
        let row = label(&out, "Warmth");
        let bar = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(m)
                    if m.texture_id == egui::TextureId::default() && m.vertices.len() == 6 =>
                {
                    let rail = m.calc_bounds();
                    (rail.width() > 150. && (row.y..row.y + 36.).contains(&rail.center().y))
                        .then(|| rail.left_center() + vec2(rail.width() * 0.25, 0.))
                }
                _ => None,
            })
            .expect("warmth rail");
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
        assert!(v.light_color.as_ref().unwrap().source_histogram.is_none());
        assert!(v.light_color.as_ref().unwrap().histogram.is_none());
        let hist = label(&out, "…") + vec2(33., 0.);
        click(&mut v, hist);
        assert!(v.light_color.as_ref().unwrap().histogram_open);
        let start = std::time::Instant::now();
        while v.light_color.as_ref().unwrap().histogram.is_none() {
            frame(&mut v, vec![]);
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(v.light_color.as_ref().unwrap().source_histogram.is_some());
        frame(&mut v, key(Key::O, Modifiers::SHIFT));
        assert!(v.light_color.as_ref().unwrap().split.is_some());
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        assert!(v.confirming_preview());
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        assert!(!v.confirming_preview());
        assert_eq!(v.light_color.as_ref().unwrap().values.tint, 3);
        frame(&mut v, key(Key::Escape, Modifiers::NONE));
        let out = frame(&mut v, vec![]);
        click(&mut v, label(&out, "Discard"));
        assert!(v.light_color.is_none() && !v.has_pixel_edits());
        assert_eq!(v.canvas.angle, 24.);
        v.start_light_color(&ctx);
        assert!(!v.light_color.as_ref().unwrap().histogram_open);
    }
}
