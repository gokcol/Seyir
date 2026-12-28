//! Layer management in the Applied adjustments panel.
use super::*;
use egui::{RichText, StrokeKind, Ui};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct State {
    pub(super) expanded: bool,
    pub(super) collapsed: HashSet<u32>,
    pub(super) transfer: Option<usize>,
    pub(super) options: Option<u32>,
    pub(super) reveal: bool,
    name: String,
    confirm: bool,
}

pub(super) struct DragItem(pub(super) usize);

fn icon(g: Glyph, label: &str) -> ActionButton<'_> {
    ActionButton::new(g, label).quiet().compact(true)
}

impl CropSelection {
    pub(super) fn layer_list(
        &mut self,
        ui: &mut Ui,
        number: &mut usize,
        press: Option<Pos2>,
        dock: bool,
    ) -> Option<Target> {
        let mut choice = None;
        let count = self.layer_starts().count();
        let multi = self.custom_layers();
        let state = &mut self.inventory_menu.layers;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let new = add_layer_button();
            let n = count.max(1).to_string();
            let layers = ActionButton::new(Glyph::Stack, "Layers").quiet().key(&n);
            let compact = new.width(ui) + layers.width(ui) + 3. > ui.available_width();
            let small = new.width(ui) + layers.compact(true).width(ui) + 3. > ui.available_width();
            if ui
                .add(layers.compact(compact).toggle(multi || state.expanded))
                .clicked()
            {
                if multi {
                    if state.collapsed.is_empty() {
                        state
                            .collapsed
                            .extend(self.areas.iter().filter(|a| !a.full).map(|a| a.layer.id));
                    } else {
                        state.collapsed.clear()
                    }
                } else {
                    state.expanded = !state.expanded;
                    state.collapsed.clear();
                }
                state.transfer = None;
                state.options = None;
            }
            if ui
                .add_enabled(self.areas.len() < layers::MAX_TARGETS, new.compact(small))
                .clicked()
            {
                choice = Some(Target::Layer(self.active, LayerCommand::New));
            }
        });
        let expanded = multi || state.expanded;
        let reveal = std::mem::take(&mut state.reveal);
        if !expanded {
            for idx in 0..self.areas.len() {
                choice = self
                    .inventory_group(ui, idx, number, press, dock, expanded)
                    .or(choice.take());
            }
            return choice;
        }
        if self.areas[0].full {
            choice = self
                .inventory_group(ui, 0, number, press, dock, expanded)
                .or(choice.take());
        }
        let mut first = usize::from(self.areas[0].full);
        while first < self.areas.len() {
            let id = self.areas[first].layer.id;
            let end = first
                + self.areas[first..]
                    .iter()
                    .take_while(|a| a.layer.id == id)
                    .count();
            let active = (first..end).contains(&self.active);
            let block = ui
                .push_id(("layer", id), |ui| {
                    ui.add_space(6.);
                    let header = ui.scope(|ui| self.layer_header(ui, first, end, active));
                    if reveal && active {
                        header.response.scroll_to_me(Some(egui::Align::Min));
                    }
                    choice = header.inner.or(choice.take());
                    if !self.inventory_menu.layers.collapsed.contains(&id) {
                        for idx in first..end {
                            choice = self
                                .inventory_group(ui, idx, number, press, dock, expanded)
                                .or(choice.take());
                        }
                    } else {
                        *number += self.areas[first..end]
                            .iter()
                            .map(|a| a.effect.inventory().count())
                            .sum::<usize>();
                    }
                    ui.add_space(3.);
                })
                .response;
            if let Some(drag) = block.dnd_hover_payload::<DragItem>()
                && self.can_transfer(drag.0, Some(id))
                && ui.is_enabled()
            {
                let color = ui.visuals().selection.stroke.color;
                ui.painter().rect_stroke(
                    block.rect,
                    10,
                    Stroke::new(2., color),
                    StrokeKind::Inside,
                );
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if block.dnd_release_payload::<DragItem>().is_some() {
                    choice = Some(Target::Layer(drag.0, LayerCommand::Transfer(Some(id))));
                }
            }
            first = end;
        }
        choice
    }

    fn layer_header(
        &mut self,
        ui: &mut Ui,
        first: usize,
        end: usize,
        active: bool,
    ) -> Option<Target> {
        use LayerCommand::*;
        let l = &self.areas[first].layer;
        let name = l.label();
        let moving = active && self.layer_move.is_some();
        let can_move = self.can_move_layer(first);
        let state = &mut self.inventory_menu.layers;
        let folded = state.collapsed.contains(&l.id);
        let mut action = None;
        let surface = ui.visuals().window_fill();
        let accent = ui.visuals().selection.stroke.color;
        egui::Frame::new()
            .corner_radius(10)
            .inner_margin(4)
            .fill(surface.lerp_to_gamma(accent, if active { 0.14 } else { 0.05 }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(2., 2.);
                ui.horizontal(|ui| {
                    let side = icon(Glyph::Eye, "").width(ui);
                    let width = (ui.available_width() - 3. * (side + 2.)).max(1.);
                    if ui
                        .add(icon(
                            if folded { Glyph::Chevron } else { Glyph::Down },
                            "Layers",
                        ))
                        .clicked()
                    {
                        if folded {
                            state.collapsed.remove(&l.id);
                        } else {
                            state.collapsed.insert(l.id);
                        }
                    }
                    let title = ui
                        .add_sized(
                            vec2(width, side),
                            egui::Button::new(RichText::new(&name).strong())
                                .truncate()
                                .frame(false),
                        )
                        .on_hover_text(&name);
                    if title.clicked() {
                        state.collapsed.remove(&l.id);
                        action = Some(Select);
                    }
                    let eye = ui.add(icon(
                        Glyph::Eye,
                        if l.visible {
                            "Hide Layer"
                        } else {
                            "Show Layer"
                        },
                    ));
                    if !l.visible {
                        let c = eye.rect.center();
                        ui.painter().line_segment(
                            [c - vec2(8., -8.), c + vec2(8., -8.)],
                            Stroke::new(2., ui.visuals().text_color()),
                        );
                    }
                    if eye.clicked() {
                        action = Some(Visibility);
                    }
                    if ui
                        .add(
                            icon(
                                Glyph::Lock(l.locked),
                                if l.locked {
                                    "Unlock Layer"
                                } else {
                                    "Lock Layer"
                                },
                            )
                            .toggle(l.locked),
                        )
                        .clicked()
                    {
                        action = Some(Lock);
                    }
                });
                if !folded {
                    ui.horizontal(|ui| {
                        let side = icon(Glyph::More, "").width(ui);
                        let extra = 2. * side + 48.;
                        ui.spacing_mut().slider_width = (ui.available_width() - extra).max(16.);
                        let mut opacity = l.opacity;
                        let label = tr("Layer opacity");
                        let slider = ui
                            .add(egui::Slider::new(&mut opacity, 0..=100).show_value(false))
                            .on_hover_text(label);
                        if slider.changed() {
                            action = Some(Opacity(opacity));
                        }
                        slider.labelled_by(
                            ui.add_sized(
                                vec2(37., side),
                                egui::Label::new(RichText::new(format!("{opacity}%")).size(12.)),
                            )
                            .on_hover_text(label)
                            .id,
                        );
                        if ui
                            .add_enabled(
                                can_move,
                                icon(
                                    if moving {
                                        Glyph::Check
                                    } else {
                                        Glyph::MoveLayer
                                    },
                                    if moving { "Done" } else { "Move Layer" },
                                )
                                .toggle(moving),
                            )
                            .on_disabled_hover_text(tr(if l.locked {
                                "Unlock Layer"
                            } else if !l.visible {
                                "Show Layer"
                            } else {
                                "Unlock positions"
                            }))
                            .clicked()
                        {
                            action = Some(Move);
                        }
                        if ui
                            .add(
                                icon(Glyph::More, "Layer options")
                                    .toggle(state.options == Some(l.id)),
                            )
                            .clicked()
                        {
                            state.options = (state.options != Some(l.id)).then_some(l.id);
                            state.name = l.name.clone();
                            state.confirm = false;
                        }
                    });
                    if moving {
                        ui.label(
                            RichText::new(tr("Drag on the photo to move this layer.")).small(),
                        );
                    }
                    if state.options == Some(l.id) {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Blend mode"));
                            egui::ComboBox::from_id_salt(("blend", l.id))
                                .selected_text(l.blend.label())
                                .width(ui.available_width().clamp(96., 160.))
                                .show_ui(ui, |ui| {
                                    for mode in layers::BlendMode::ALL {
                                        if ui
                                            .selectable_label(mode == l.blend, mode.label())
                                            .clicked()
                                        {
                                            action = Some(Blend(mode));
                                        }
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            let save = icon(Glyph::Check, "Rename");
                            let width = (ui.available_width() - save.width(ui) - 12.).max(1.);
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut state.name)
                                    .desired_width(width)
                                    .char_limit(48)
                                    .hint_text(&name),
                            );
                            if ui.add(save).clicked()
                                || (edit.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                action = Some(Rename(state.name.clone()));
                            }
                        });
                        let previous = first > 0
                            && !self.areas[first - 1].full
                            && !self.areas[first - 1].layer.locked;
                        let next = self.areas.get(end).is_some_and(|a| !a.layer.locked);
                        for (button, key, enabled, cmd) in [
                            (Glyph::Up, "Move up", previous, Earlier),
                            (Glyph::Down, "Move down", next, Later),
                            (
                                Glyph::Lock(false),
                                "Unlock positions",
                                self.areas[first..end].iter().any(|a| a.locked),
                                UnlockPositions,
                            ),
                        ] {
                            if enabled
                                && ui
                                    .add_enabled(!l.locked, ActionButton::row(button, tr(key)))
                                    .clicked()
                            {
                                action = Some(cmd);
                            }
                        }
                        if end - first != self.areas.len() && !l.locked {
                            if state.confirm {
                                ui.label(tr("Delete this layer and everything in it?"));
                                if ui
                                    .add(ActionButton::row(Glyph::Trash, tr("Delete Layer")))
                                    .clicked()
                                {
                                    action = Some(Delete);
                                }
                                if ui
                                    .add(ActionButton::row(Glyph::Close, tr("Cancel")))
                                    .clicked()
                                {
                                    state.confirm = false;
                                }
                            } else if ui
                                .add(ActionButton::row(Glyph::Trash, tr("Delete Layer")))
                                .clicked()
                            {
                                state.confirm = true;
                            }
                        }
                    }
                }
            });
        action.map(|command| Target::Layer(first, command))
    }

    pub(super) fn transfer_list(areas: &[Area], ui: &mut Ui, idx: usize) -> Option<Target> {
        let mut target = None;
        ui.strong(tr("Move to Layer"));
        for group in areas.chunk_by(|a, b| a.layer.id == b.layer.id) {
            if group[0].full {
                continue;
            }
            let layer = &group[0].layer;
            if areas[idx].layer.id == layer.id {
                continue;
            }
            let label = layer.label();
            if ui
                .add_enabled(
                    !layer.locked,
                    ActionButton::row(
                        if layer.locked {
                            Glyph::Lock(true)
                        } else {
                            Glyph::Stack
                        },
                        &label,
                    ),
                )
                .clicked()
            {
                target = Some(Target::Layer(idx, LayerCommand::Transfer(Some(layer.id))));
            }
        }
        if areas
            .iter()
            .enumerate()
            .any(|(i, a)| i != idx && a.layer.id == areas[idx].layer.id)
            && ui
                .add(ActionButton::row(Glyph::Plus, tr("New Layer")))
                .clicked()
        {
            target = Some(Target::Layer(idx, LayerCommand::Transfer(None)));
        }
        ui.separator();
        target
    }
}
