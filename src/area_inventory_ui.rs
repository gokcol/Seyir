//! Presentation shared by the adjustment dock and its compact popup.
use super::*;
use crate::viewer::panel_ui::{clipped_text, drag_cursor, drag_grip, glyph};
use egui::{Align2, FontId, Response, Sense, StrokeKind, Ui, WidgetInfo, WidgetType};

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.into(),
            FontId::proportional(size),
            ui.visuals().text_color(),
        )
        .size()
        .x
}

fn icon_box(center: Pos2, side: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(side))
}

fn line(ui: &mut Ui, color: Color32, inset: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().hline(
        rect.shrink(inset).x_range(),
        rect.center().y,
        Stroke::new(1_f32, color),
    );
}

// Keep the whole button clickable when a translated caption has to collapse.
// The accessible name and the tooltip always identify the action and target.
struct Button<'a> {
    icon: Glyph,
    label: &'a str,
    caption: Option<&'a str>,
}

impl Button<'_> {
    fn width(&self, ui: &Ui) -> f32 {
        let min = if theme::touch(ui.ctx()) { 40. } else { 28. };
        self.caption
            .map_or(min, |s| (text_width(ui, s, 12.).ceil() + 32.).max(min))
    }
}

impl egui::Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let height = if theme::touch(ui.ctx()) { 40. } else { 28. };
        let (r, response) = ui.allocate_exact_size(vec2(self.width(ui), height), Sense::click());
        response.widget_info(|| match self.icon {
            Glyph::Lock(on) => {
                WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), on, self.label)
            }
            _ => WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label),
        });
        let pinned = matches!(self.icon, Glyph::Pin) && Floating::get(ui.ctx()).is_none();
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        let ink = match self.icon {
            Glyph::Trash if v.dark_mode => Color32::from_rgb(255, 157, 159),
            Glyph::Trash => Color32::from_rgb(166, 50, 62),
            Glyph::Lock(true) => accent,
            Glyph::Pin if pinned => accent,
            Glyph::Up | Glyph::Down => v.text_color(),
            _ => v.weak_text_color(),
        };
        let lock = matches!(self.icon, Glyph::Lock(_));
        let stroke = if response.has_focus() {
            Stroke::new(1.5_f32, accent)
        } else if lock {
            Stroke::new(1_f32, group_rule(ui))
        } else {
            Stroke::NONE
        };
        let fill = if response.is_pointer_button_down_on() {
            v.window_fill().lerp_to_gamma(ink, 0.15)
        } else if response.hovered() {
            v.window_fill().lerp_to_gamma(ink, 0.08)
        } else if pinned {
            v.window_fill().lerp_to_gamma(accent, 0.11)
        } else if lock {
            v.window_fill()
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect(r, 7, fill, stroke, StrokeKind::Inside);
        let (center, side) = if let Some(text) = self.caption {
            ui.painter().text(
                r.left_center() + vec2(25., 0.),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(12.),
                ink,
            );
            (r.left_center() + vec2(13., 0.), 15.)
        } else {
            (r.center(), 17.)
        };
        if matches!(self.icon, Glyph::Up | Glyph::Down) {
            // The standard Down glyph is a dropdown chevron. Use a matched pair.
            let dy = if matches!(self.icon, Glyph::Up) {
                -5.
            } else {
                5.
            };
            let tip = center + vec2(0., dy);
            let pen = Stroke::new(1.3_f32, ink);
            ui.painter().line_segment([center - vec2(0., dy), tip], pen);
            ui.painter()
                .line(vec![center - vec2(4., 0.), tip, center + vec2(4., 0.)], pen);
        } else {
            glyph(ui, icon_box(center, side), self.icon, ink);
        }
        response
            .on_hover_text(self.label)
            .on_hover_cursor(CursorIcon::PointingHand)
    }
}

pub(super) fn heading(ui: &mut Ui, persistent: bool, available: [bool; 2]) -> Option<Target> {
    let mut action = None;
    let title = tr("Applied adjustments");
    let side = if theme::touch(ui.ctx()) { 40. } else { 28. };
    let pin = persistent && can_dock(ui.ctx());
    let commands = 2. + f32::from(persistent) + f32::from(pin);
    let outer = ui.max_rect() + theme::bar(ui.ctx(), 10).total_margin();
    let room = ui.available_width() - commands * (side + 1.) - 2.;
    let separate = text_width(ui, title, 11.5) + 14. > room;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.;
        let width = if separate {
            ui.available_width() - if persistent { side + 1. } else { 0. }
        } else {
            room
        };
        let grip = persistent.then(|| drag_grip(ui));
        let width = width - grip.map_or(0., |g| g.width() + 1.);
        let icon = text_width(ui, title, 12.5) + 26. <= width;
        if icon {
            let (r, _) = ui.allocate_exact_size(vec2(25., side), Sense::hover());
            glyph(
                ui,
                icon_box(r.left_center() + vec2(10., 0.), 19.),
                Glyph::Filter,
                scope_accent(ui.visuals().dark_mode, true),
            );
        }
        let width = width - if icon { 26. } else { 0. };
        let size = theme::caption_size(ui, title, 15., width);
        let label = ui.allocate_ui_with_layout(
            vec2(width, side),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(vec2(width, side));
                ui.add(
                    egui::Label::new(egui::RichText::new(title).size(size).strong())
                        .selectable(false)
                        .truncate(),
                );
            },
        );
        if let Some(grip) = grip {
            let handle = grip.union(label.response.rect);
            let drag = ui
                .interact(
                    handle,
                    egui::Id::new("move-adjustment-inventory"),
                    Sense::click_and_drag(),
                )
                .on_hover_text(format!(
                    "{}\n{}\n{}",
                    title,
                    tr("Drag to move panel"),
                    tr("First applied at the top")
                ));
            drag_cursor(ui, handle);
            if drag.drag_started_by(egui::PointerButton::Primary) {
                Floating::detach(ui.ctx(), outer, true);
            }
        } else {
            label
                .response
                .on_hover_text(format!("{}\n{}", title, tr("First applied at the top")));
        }
        if !separate {
            action = history(ui, available);
            if pin {
                pin_button(ui, outer);
            }
        }
        if persistent
            && ui
                .add(Button {
                    icon: Glyph::Close,
                    label: tr("Hide adjustments"),
                    caption: None,
                })
                .clicked()
        {
            action = Some(Target::Hide);
        }
    });
    if separate {
        ui.horizontal(|ui| {
            action = history(ui, available);
            if pin {
                pin_button(ui, outer);
            }
        });
    }
    ui.add_space(7.);
    line(ui, ui.visuals().window_stroke.color, 0.);
    ui.add_space(9.);
    action
}

fn pin_button(ui: &mut Ui, outer: Rect) {
    let floating = Floating::get(ui.ctx()).is_some();
    if ui
        .add(Button {
            icon: Glyph::Pin,
            label: tr(if floating {
                "Pin panel to the right"
            } else {
                "Float panel"
            }),
            caption: None,
        })
        .clicked()
    {
        if floating {
            Floating::pin(ui.ctx());
        } else {
            Floating::detach(ui.ctx(), outer, false);
        }
    }
}

fn history(ui: &mut Ui, available: [bool; 2]) -> Option<Target> {
    let mut action = None;
    for (redo, icon, label) in [(false, Glyph::Undo, "Undo"), (true, Glyph::Redo, "Redo")] {
        if ui
            .add_enabled(
                available[usize::from(redo)],
                Button {
                    icon,
                    label: tr(label),
                    caption: None,
                },
            )
            .clicked()
        {
            action = Some(Target::History(redo));
        }
    }
    action
}

fn group_rule(ui: &Ui) -> Color32 {
    let v = ui.visuals();
    v.window_stroke
        .color
        .lerp_to_gamma(v.selection.stroke.color, 0.19)
}

fn eye(ui: &mut Ui, on: bool, label: &str) -> (bool, bool) {
    let label = format!(
        "{} · {label}",
        tr(if on {
            "Disable adjustment"
        } else {
            "Enable adjustment"
        })
    );
    let response = ui
        .add(Button {
            icon: Glyph::Eye,
            label: &label,
            caption: None,
        })
        .on_hover_text(tr("Hold to compare"));
    if !on {
        let c = response.rect.center();
        ui.painter().line_segment(
            [c + vec2(-8., 8.), c + vec2(8., -8.)],
            Stroke::new(1.8_f32, ui.visuals().weak_text_color()),
        );
    }
    let key = response.id.with("visibility-press");
    let time = ui.input(|i| i.time);
    let down = response.is_pointer_button_down_on();
    let start = ui.data_mut(|data| {
        let start = data.get_temp::<f64>(key);
        if down && start.is_none() {
            data.insert_temp(key, time);
        }
        if !down {
            data.remove::<f64>(key);
        }
        start
    });
    let long = start.is_some_and(|t| time - t >= 0.2);
    if down && !long {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(35));
    }
    (response.clicked() && !long, down && long)
}

pub(super) struct ScopeControls {
    pub(super) can_transfer: bool,
    pub(super) inline_add: bool,
}

pub(super) fn scope_header(
    ui: &mut Ui,
    area: &Area,
    number: usize,
    active: bool,
    idx: usize,
    buttons: ScopeControls,
    state: &mut panel::State,
) -> (Option<Target>, bool, bool) {
    let layers = buttons.can_transfer;
    let (icon, title) = if area.full {
        (Glyph::Image, tr("Full Image").to_owned())
    } else {
        (
            area_toolbar::shape_icon(&area.effect.shape),
            format!("{} {number}", tr("Selected Area")),
        )
    };
    let accent = ui.visuals().selection.stroke.color;
    let surface = ui.visuals().window_fill();
    ui.add_space(3.);
    let action_width = if theme::touch(ui.ctx()) { 40. } else { 28. };
    let transfer = layers && !area.full && !area.layer.locked;
    let extra = usize::from(transfer) + usize::from(buttons.inline_add);
    let stacked = !area.full
        && extra > 0
        && ui.available_width() < 115. + (2 + extra) as f32 * (action_width + 4.);
    let mut controls = |ui: &mut Ui, lock: Button<'_>, select: bool| {
        let add = buttons.inline_add
            && ui
                .add(Button {
                    icon: Glyph::Plus,
                    label: &format!("{} · {title}", tr("Add adjustment")),
                    caption: None,
                })
                .clicked();
        if transfer
            && ui
                .add(Button {
                    icon: Glyph::Swap,
                    label: tr("Move to Layer"),
                    caption: None,
                })
                .clicked()
        {
            state.transfer = (state.transfer != Some(idx)).then_some(idx);
        }
        let lock_clicked = !area.full && ui.add_enabled(!area.layer.locked, lock).clicked();
        let (toggle, hold) = eye(ui, area.visible, &title);
        (
            if add {
                Some(Target::Add(idx))
            } else if toggle {
                Some(Target::Visibility(idx, None))
            } else if select {
                Some(Target::Layer(idx, LayerCommand::Select))
            } else {
                lock_clicked.then_some(Target::Lock(idx))
            },
            hold,
        )
    };
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let side = if ui.available_width() < 205. {
            26.
        } else {
            32.
        };
        let (tile, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        ui.painter().rect_filled(
            tile,
            9,
            if active {
                accent
            } else {
                surface.lerp_to_gamma(accent, 0.13)
            },
        );
        glyph(
            ui,
            tile.shrink(5.),
            icon,
            if active { surface } else { accent },
        );
        let mut lock = Button {
            icon: Glyph::Lock(area.locked),
            label: tr(area.lock_label()),
            caption: Some(tr(if area.locked { "Locked" } else { "Unlocked" })),
        };
        let mut width = ui.available_width() - (1 + extra) as f32 * (action_width + 4.);
        if !area.full {
            // Keep the heading in the same place when the lock toggles.
            let longest =
                text_width(ui, tr("Unlocked"), 12.).max(text_width(ui, tr("Locked"), 12.));
            if width < text_width(ui, &title, 12.5) + longest.ceil() + 40. {
                lock.caption = None;
            }
            width -= lock.width(ui) + ui.spacing().item_spacing.x;
        }
        if stacked {
            width = ui.available_width();
            lock.caption = None;
        }
        let title_row = ui.vertical(|ui| {
            ui.set_width(width.max(1.));
            ui.spacing_mut().item_spacing.y = 1.;
            let size = theme::caption_size(ui, &title, 13.5, width);
            if area.full {
                ui.add_space((side - size - 2.) * 0.5);
            }
            let heading = egui::RichText::new(&title)
                .size(size)
                .strong()
                .color(accent);
            ui.add(egui::Label::new(heading).truncate())
                .on_hover_text(&title);
            if !area.full {
                let name = area.name.trim();
                let shape = tr(area.effect.shape.name());
                let subtitle = if name.is_empty() {
                    shape.to_owned()
                } else {
                    format!("{name} · {shape}")
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(&subtitle).size(11.5).weak()).truncate(),
                )
                .on_hover_text(subtitle);
            }
        });
        let mut select = false;
        if layers && !area.full {
            let grip = ui.interact(
                tile.union(title_row.response.rect),
                ui.id().with(("layer-item", idx)),
                Sense::click_and_drag(),
            );
            select = grip.clicked();
            if !area.layer.locked {
                grip.dnd_set_drag_payload(panel::DragItem(idx));
                grip.on_hover_cursor(CursorIcon::Grab)
                    .on_hover_text(tr("Move to Layer"));
            }
        }
        if stacked {
            (
                select.then_some(Target::Layer(idx, LayerCommand::Select)),
                false,
            )
        } else {
            controls(ui, lock, select)
        }
    });
    let (mut action, mut hold) = row.inner;
    let mut hover = row.response.contains_pointer();
    if stacked {
        let buttons = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            controls(
                ui,
                Button {
                    icon: Glyph::Lock(area.locked),
                    label: tr(area.lock_label()),
                    caption: None,
                },
                false,
            )
        });
        action = buttons.inner.0.or(action);
        hover |= buttons.response.contains_pointer();
        hold |= buttons.inner.1;
    }
    ui.add_space(8.);
    line(ui, group_rule(ui), 4.);
    ui.add_space(4.);
    (action, hover, hold)
}

pub(super) fn add_adjustment(ui: &mut Ui, area: &Area, number: usize, buttons: usize) -> bool {
    let name = if area.full {
        tr("Full Image").to_string()
    } else {
        format!("{} {number}", tr("Selected Area"))
    };
    let label = format!("{} · {name}", tr("Add adjustment"));
    let mut add = Button {
        icon: Glyph::Plus,
        label: &label,
        caption: Some(tr("Add adjustment")),
    };
    let reserve = buttons as f32
        * (ActionButton::new(Glyph::Copy, "Copy adjustment stack")
            .compact(true)
            .width(ui)
            + 2.);
    if add.width(ui) + reserve + 6. > ui.available_width() {
        add.caption = None;
    }
    ui.add_space(3.);
    ui.add(add).clicked()
}

// A tool can only move in its own selection. This is a separate drag
// payload from the area heading that transfers an object between layers.
struct DragStep {
    area: usize,
    index: usize,
}

impl Step<'_> {
    fn draggable(&self, ui: &Ui) -> bool {
        !(self.first && self.last || theme::touch(ui.ctx()) || ui.input(|i| i.any_touches()))
    }

    fn reorder(&self, ui: &Ui, row: &Response) -> Option<Target> {
        if !row.enabled() || !self.draggable(ui) {
            return None;
        }
        row.dnd_set_drag_payload(DragStep {
            area: self.area,
            index: self.index,
        });
        let drag = row.dnd_hover_payload::<DragStep>()?;
        if drag.area != self.area || drag.index == self.index {
            return None;
        }
        let y = if drag.index < self.index {
            row.rect.bottom()
        } else {
            row.rect.top()
        };
        let color = ui.visuals().selection.stroke.color;
        let start = pos2(row.rect.left() + 4., y);
        ui.painter().circle_filled(start, 3., color);
        ui.painter()
            .line_segment([start, pos2(row.rect.right(), y)], Stroke::new(2., color));
        row.dnd_release_payload::<DragStep>()
            .map(|d| Target::Step(self.area, d.index, Command::MoveTo(self.index)))
    }

    pub(super) fn card(
        &self,
        ui: &mut Ui,
        area: &Area,
        selected: bool,
    ) -> (Response, Option<Target>, bool) {
        let mut frame = egui::Frame::new()
            .corner_radius(9)
            .stroke(Stroke::new(1_f32, Color32::TRANSPARENT));
        if selected {
            frame = frame
                .fill(ui.visuals().window_fill())
                .stroke(Stroke::new(1_f32, group_rule(ui)))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 1],
                    blur: 3,
                    spread: 0,
                    color: Color32::from_black_alpha(if ui.visuals().dark_mode { 34 } else { 12 }),
                });
        }
        frame
            .show(ui, |ui| {
                let (response, toggle, hold) = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.;
                        let response = self.row(ui, &area.effect, selected);
                        let (toggle, hold) =
                            eye(ui, !area.effect.step_hidden(self.index), self.label);
                        (response, toggle, hold)
                    })
                    .inner;
                let mut choice = toggle.then_some(Target::Visibility(self.area, Some(self.index)));
                if selected {
                    line(ui, ui.visuals().window_stroke.color, 7.);
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        ui.add_space(3.);
                        choice = self.inline_commands(ui).or(choice.take());
                    });
                    ui.add_space(3.);
                }
                choice = self.reorder(ui, &response).or(choice);
                (response, choice, hold)
            })
            .inner
    }

    fn row(&self, ui: &mut Ui, effect: &RegionEffect, selected: bool) -> Response {
        // The title, summary and swatches are one accessible tap target.
        let spare = Button {
            icon: Glyph::Eye,
            label: "",
            caption: None,
        }
        .width(ui)
            + 1.;
        let (r, response) = ui.allocate_exact_size(
            vec2((ui.available_width() - spare).max(1.), 46.),
            if self.draggable(ui) {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::Checkbox,
                response.enabled(),
                selected,
                self.label,
            )
        });
        if !ui.is_rect_visible(r) {
            return response;
        }
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        let muted = v.weak_text_color();
        if response.hovered() || response.has_focus() {
            let fill = if selected {
                Color32::TRANSPARENT
            } else {
                v.window_fill().lerp_to_gamma(accent, 0.02)
            };
            let border = if response.has_focus() {
                v.selection.stroke
            } else {
                Stroke::NONE
            };
            ui.painter().rect(r, 8, fill, border, StrokeKind::Inside);
        }
        let start = r.left_center();
        let number = self.number.to_string();
        let num_width = text_width(ui, &number, 11.5).max(14.);
        ui.painter().text(
            start + vec2(5. + num_width / 2., 0.),
            Align2::CENTER_CENTER,
            number,
            FontId::proportional(11.5),
            muted,
        );
        glyph(
            ui,
            icon_box(start + vec2(21. + num_width, 0.), 17.),
            self.icon,
            accent,
        );
        let left = r.left() + 36. + num_width;
        let mut right = r.right() - 6.;
        if selected {
            glyph(
                ui,
                icon_box(pos2(right - 9., r.center().y), 16.),
                Glyph::Check,
                accent,
            );
            right -= 22.;
        }
        let note = effect.inventory_note(self.index).filter(|s| !s.is_empty());
        let mut title = Rect::from_min_max(pos2(left, r.top()), pos2(right, r.bottom()));
        let off = tr("Off");
        // Long translations of “Off” can take up the entire title on a
        // narrow dock. Use the detail line in that case.
        let off_below = self.off && title.width() < text_width(ui, off, 11.) + 90.;
        if self.off && !off_below {
            title.max.x -= text_width(ui, off, 11.) + 8.;
            ui.painter().text(
                pos2(right, r.center().y),
                Align2::RIGHT_CENTER,
                off,
                FontId::proportional(11.),
                muted,
            );
        }
        if off_below || note.is_some() {
            title.max.y = r.center().y;
            title.min.y += 5.;
        }
        if off_below {
            clipped_text(ui, title.translate(vec2(0., 17.)), off, 11.5, muted);
        } else if let Some(note) = &note {
            let mut detail = title.translate(vec2(0., 17.));
            if let Some((from, to, tolerance)) = effect.inventory_replacement(self.index) {
                for (x, [red, green, blue]) in [(5., from), (29., to)] {
                    ui.painter().circle(
                        pos2(left + x, detail.center().y),
                        5.,
                        Color32::from_rgb(red, green, blue),
                        Stroke::new(0.6_f32, muted),
                    );
                }
                ui.painter().text(
                    pos2(left + 17., detail.center().y),
                    Align2::CENTER_CENTER,
                    "→",
                    FontId::proportional(11.5),
                    muted,
                );
                detail.min.x += 40.;
                let value = format!("{} {tolerance}%", tr("Tolerance"));
                let text = if text_width(ui, &value, 11.5) <= detail.width() {
                    value
                } else {
                    format!("{tolerance}%")
                };
                clipped_text(ui, detail, &text, 11.5, muted);
            } else {
                let end = note
                    .match_indices(" · ")
                    .nth(1)
                    .map_or(note.len(), |(i, _)| i);
                let summary = &note[..end];
                let first = summary.split(" · ").next().unwrap_or(summary);
                let display = if text_width(ui, summary, 11.5) <= detail.width() {
                    summary
                } else {
                    first
                };
                clipped_text(ui, detail, display, 11.5, muted);
            }
        }
        clipped_text(
            ui,
            title,
            self.tool,
            13.,
            if self.off { muted } else { v.text_color() },
        );
        let response = if self.draggable(ui) {
            if response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            response.on_hover_cursor(CursorIcon::Grab)
        } else {
            response.on_hover_cursor(CursorIcon::PointingHand)
        };
        if let Some(note) = note {
            response.on_hover_text(format!("{}\n{note}", self.label))
        } else {
            response.on_hover_text(self.label)
        }
    }

    fn inline_commands(&self, ui: &mut Ui) -> Option<Target> {
        let actions = self.actions();
        let needed: f32 = actions
            .iter()
            .map(|&(_, icon, key, short, _)| {
                Button {
                    icon,
                    label: tr(key),
                    caption: Some(tr(short)),
                }
                .width(ui)
            })
            .sum();
        let labels_fit = needed + 10. <= ui.available_width();
        let mut choice = None;
        for (command, icon, key, short, enabled) in actions {
            let label = format!("{} · {}", tr(key), self.label);
            let button = Button {
                icon,
                label: &label,
                caption: labels_fit.then(|| tr(short)),
            };
            if matches!(command, Command::Remove) {
                ui.add_space((ui.available_width() - button.width(ui) - 3.).max(0.));
            }
            if ui.add_enabled(enabled, button).clicked() {
                choice = Some(Target::Step(self.area, self.index, command));
            }
        }
        choice
    }
}
