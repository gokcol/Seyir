//! Commands shared by the Select Area panel and the menu on the photo.
use super::*;
use egui::{PointerButton, Popup, TouchPhase};

#[derive(Clone, Copy)]
enum Command {
    Focus(bool),
    Lock(bool),
    Modify,
    CopyEffects,
    PasteEffects,
    ApplyAll,
    Copy,
    Lift,
    Paste,
    Duplicate,
    Invert,
    Transparent,
    Remove,
}

#[derive(PartialEq)]
enum Placement {
    Row,
    Pair,
    Header,
}

impl Command {
    fn button(self, ui: &mut egui::Ui, placement: Placement, busy: bool) -> bool {
        let (icon, label) = match self {
            Self::Focus(false) => (Glyph::Detail, "Zoom to Selection"),
            Self::Focus(true) => (Glyph::Resize, "Restore View"),
            Self::Lock(locked) => (
                Glyph::Lock(locked),
                if locked { "Unlock Area" } else { "Lock Area" },
            ),
            Self::Modify => (Glyph::NewSelection, "Modify Selection"),
            Self::CopyEffects => (Glyph::Copy, "Copy Effects"),
            Self::PasteEffects => (Glyph::Paste, "Paste Effects"),
            Self::ApplyAll => (Glyph::List, "Apply to all areas"),
            Self::Copy => (Glyph::Copy, "Copy Selection"),
            Self::Lift => (Glyph::Export, "Lift Selection"),
            Self::Paste => (Glyph::Paste, "Paste into Selection"),
            Self::Duplicate => (Glyph::Copy, "Duplicate Area"),
            Self::Invert => (Glyph::Swap, "Invert Selection"),
            Self::Transparent => (Glyph::Transparency, "Make Transparent"),
            Self::Remove => (Glyph::Trash, "Remove Area"),
        };
        let mut button = ActionButton::row(icon, tr(label)).compact(placement == Placement::Header);
        let key;
        if placement != Placement::Pair && matches!(self, Self::Copy | Self::Paste) {
            key = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                if matches!(self, Self::Copy) {
                    egui::Key::C
                } else {
                    egui::Key::V
                },
            ));
            button = button.key(&key);
        }
        ui.add_enabled(!busy || self.transfer().is_none(), button)
            .clicked()
    }

    fn transfer(self) -> Option<CropAction> {
        match self {
            Self::Copy => Some(CropAction::CopySelection),
            Self::Lift => Some(CropAction::LiftSelection),
            Self::Paste => Some(CropAction::Paste),
            _ => None,
        }
    }
}

// Query formats only while a menu is visible. Do not read or decode the
// clipboard until Paste is chosen. Match the formats accepted by arboard.
#[cfg(all(target_os = "macos", not(test)))]
fn clipboard_image() -> bool {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeTIFF};
    // SAFETY: AppKit exports this immutable pasteboard type on all supported systems.
    let tiff = unsafe { NSPasteboardTypeTIFF };
    NSPasteboard::generalPasteboard()
        .types()
        .is_some_and(|types| types.containsObject(tiff))
}

#[cfg(all(windows, not(test)))]
fn clipboard_image() -> bool {
    use windows::{
        Win32::System::{
            DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
            Ole::CF_DIBV5,
        },
        core::w,
    };
    static PNG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: the format name is a static, nul-terminated UTF-16 string.
    let png = *PNG.get_or_init(|| unsafe { RegisterClipboardFormatW(w!("PNG")) });
    // SAFETY: these queries only take clipboard format identifiers.
    unsafe {
        IsClipboardFormatAvailable(CF_DIBV5.0.into()).is_ok()
            || (png != 0 && IsClipboardFormatAvailable(png).is_ok())
    }
}

#[cfg(all(not(any(target_os = "macos", windows)), not(test)))]
fn clipboard_image() -> bool {
    true
}

#[derive(Default)]
pub(super) struct SelectionMenu {
    target: Option<(usize, Pos2)>,
    hits: Vec<usize>,
    pub(super) hovered: Option<usize>,
    press: TouchHold,
    holding: bool,
    busy: bool,
    #[cfg(test)]
    pub(super) clipboard_image: bool,
}

impl SelectionMenu {
    fn can_paste(&self) -> bool {
        #[cfg(test)]
        {
            self.clipboard_image
        }
        #[cfg(not(test))]
        {
            clipboard_image()
        }
    }

    pub(super) fn transfer_buttons(&self, ui: &mut egui::Ui, compact: bool) -> Option<CropAction> {
        let paste = self.can_paste();
        let mut action = None;
        if compact {
            // The panel header lays out its actions from right to left.
            for command in [Command::Paste, Command::Lift, Command::Copy] {
                if (paste || !matches!(command, Command::Paste))
                    && command.button(ui, Placement::Header, self.busy)
                {
                    action = command.transfer();
                }
            }
            return action;
        }
        ui.columns(2, |cols| {
            for (col, command) in cols.iter_mut().zip([Command::Copy, Command::Lift]) {
                if command.button(col, Placement::Pair, self.busy) {
                    action = command.transfer();
                }
            }
        });
        if paste && Command::Paste.button(ui, Placement::Row, self.busy) {
            action = Command::Paste.transfer();
        }
        ui.separator();
        action
    }

    fn commands(
        &self,
        ui: &mut egui::Ui,
        area: &Area,
        paste: bool,
        all: bool,
        focused: bool,
    ) -> Option<Command> {
        ui.set_width(254_f32.min(ui.ctx().content_rect().width() - 28.));
        let mut clicked = None;
        let mut item = |ui: &mut egui::Ui, command: Command| {
            if command.button(ui, Placement::Row, self.busy) {
                clicked = Some(command);
            }
        };
        if !area.fixed() {
            item(ui, Command::Modify);
        }
        item(ui, Command::Focus(focused));
        item(ui, Command::Copy);
        item(ui, Command::Lift);
        if self.can_paste() {
            item(ui, Command::Paste);
        }
        ui.separator();
        if area.effect.effects().is_some() {
            item(ui, Command::CopyEffects);
            if all {
                item(ui, Command::ApplyAll);
            }
        }
        if paste && !area.fixed() && area.effect.accepts_effects() {
            item(ui, Command::PasteEffects);
        }
        item(ui, Command::Duplicate);
        if !area.layer.locked {
            item(ui, Command::Lock(area.locked));
        }
        if !area.fixed() {
            item(ui, Command::Invert);
        }
        if area.effect.can_make_transparent() {
            item(ui, Command::Transparent);
        }
        ui.separator();
        if !area.layer.locked {
            item(ui, Command::Remove);
        }
        clicked
    }
}

#[derive(Default)]
pub(super) struct TouchHold {
    hold: Option<(egui::TouchDeviceId, egui::TouchId, Pos2, f64)>,
    touching: bool,
}

impl TouchHold {
    // Some touchscreens send native contacts without a matching pointer.
    // A stationary finger needs one wake-up, even when no move event follows.
    pub(super) fn long_press(&mut self, ui: &egui::Ui, bounds: Rect) -> Option<Pos2> {
        let mut first = !self.touching;
        self.touching = ui.input(|i| i.any_touches());
        let now = ui.input(|i| i.time);
        ui.input(|i| {
            // Raw touch events don't always produce an egui multi-touch gesture.
            // Only the first contact after all fingers are up can start a hold.
            if !i.focused || !self.touching || i.multi_touch().is_some() {
                self.hold = None;
                return;
            }
            for event in &i.events {
                let egui::Event::Touch {
                    device_id,
                    id,
                    phase,
                    pos,
                    ..
                } = *event
                else {
                    continue;
                };
                match phase {
                    TouchPhase::Start if first && bounds.contains(pos) => {
                        self.hold = Some((device_id, id, pos, now))
                    }
                    TouchPhase::Move
                        if self.hold.is_some_and(|(d, f, p, _)| {
                            d == device_id && f == id && p.distance(pos) <= canvas::TOUCH_SLOP
                        }) => {}
                    _ => self.hold = None,
                }
                first = false;
            }
        });
        let (_, _, point, start) = self.hold?;
        if ui
            .ctx()
            .layer_id_at(point)
            .is_some_and(|layer| layer != ui.layer_id())
        {
            self.hold = None;
            return None;
        }
        let wait = canvas::HOLD_SECONDS - (now - start);
        if wait > 0. {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return None;
        }
        self.hold = None;
        Some(point)
    }
}

impl CropSelection {
    pub(crate) fn selection_menu_id() -> egui::Id {
        egui::Id::new("area-selection-menu")
    }

    pub(crate) fn set_transfer_busy(&mut self, busy: bool) {
        self.menu.busy = busy;
    }

    pub(super) fn selection_menu(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        fit: Rect,
        size: [u32; 2],
    ) -> (bool, Option<CropAction>) {
        let ctx = ui.ctx();
        let id = Self::selection_menu_id();
        self.menu.hovered = None;
        let open = Popup::is_id_open(ctx, id);
        let held = self.menu.holding;
        self.menu.holding &= ui.input(|i| i.any_touches());
        if !ui.is_enabled()
            || !self.accepts_paste()
            || self.clean
            || self.compare
            || self.drag.is_some()
            || self.vertex.is_some()
            || self.stamp_drag
            || (!open && Popup::is_any_open(ctx))
        {
            self.menu.press = TouchHold {
                touching: ui.input(|i| i.any_touches()),
                ..Default::default()
            };
            if open {
                Popup::close_id(ctx, id);
            }
            return (false, None);
        }
        let press = if !open {
            self.menu.press.long_press(ui, image)
        } else {
            None
        };
        let secondary = response.clicked_by(PointerButton::Secondary) && !held;
        if let Some(pos) =
            press.or_else(|| secondary.then(|| response.interact_pointer_pos()).flatten())
        {
            let point = to_image(image, pos);
            // Only hit-test once per invocation. Use the actual rotated mask,
            // including cut-outs. Locked shapes can be selected without moving.
            self.menu.hits = self
                .areas
                .iter()
                .enumerate()
                .rev()
                .filter_map(|(i, a)| a.contains(size, point).then_some(i))
                .collect();
            if self.menu.hits.is_empty() {
                if open {
                    Popup::close_id(ctx, id);
                }
                return (open, None);
            }
            // Keep the action target first. The remaining hits follow
            // stacking order even when the active shape is far underneath.
            if let Some(i) = self.menu.hits.iter().position(|&i| i == self.active) {
                self.menu.hits[..=i].rotate_right(1);
            }
            let index = self.menu.hits[0];
            if self.active != index {
                self.activate(index);
            }
            self.toolbar.clear_preview();
            self.menu.holding = press.is_some();
            self.menu.target = Some((index, pos));
            Popup::open_id(ctx, id);
        } else if !open {
            return (held, None);
        }
        let Some((index, anchor)) = self.menu.target else {
            return (false, None);
        };
        if index != self.active || !self.can_extract() || (!held && response.clicked()) {
            Popup::close_id(ctx, id);
            return (true, None);
        }
        let all = self
            .areas
            .iter()
            .enumerate()
            .any(|(i, a)| i != index && !a.fixed() && a.effect.accepts_effects());
        let mut chosen = None;
        let mut hovered = None;
        let clicked =
            Popup::menu(response)
                .id(id)
                .open_memory(None)
                .at_position(anchor)
                .close_behavior(if held || self.menu.holding {
                    egui::PopupCloseBehavior::IgnoreClicks
                } else {
                    egui::PopupCloseBehavior::CloseOnClickOutside
                })
                .frame(theme::menu_frame(ui.style()))
                .style(theme::menu_style)
                .show(|ui| {
                    let mut available = (ctx.content_rect().height() - 28.).max(40.);
                    let overlaps = self.menu.hits.len() > 1;
                    if overlaps {
                        // Scroll the list independently so common commands remain
                        // reachable even with dozens of targets in a short window.
                        ui.set_width(254_f32.min((ctx.content_rect().width() - 28.).max(1.)));
                        let top = ui.next_widget_position().y;
                        ui.weak(format!(
                            "{} · {}",
                            tr("Overlapping areas"),
                            self.menu.hits.len()
                        ));
                        let height = if theme::touch(ctx) { 40. } else { 30. };
                        let mut scroll = egui::ScrollArea::vertical()
                            .id_salt("overlap-targets")
                            .min_scrolled_height(height)
                            .max_height(
                                (available * 0.32).min(4. * (height + ui.spacing().item_spacing.y)),
                            );
                        if !open {
                            scroll = scroll.vertical_scroll_offset(0.);
                        }
                        scroll.show_rows(ui, height, self.menu.hits.len(), |ui, range| {
                            for &i in &self.menu.hits[range] {
                                let Some(area) = self.areas.get(i) else {
                                    continue;
                                };
                                let (_, effect) = area.effect.description();
                                let mut label = self.area_label(i, &effect);
                                if !area.name.trim().is_empty() {
                                    label.push_str(" · ");
                                    label.push_str(&effect);
                                }
                                let button = ActionButton::row(
                                    area_toolbar::shape_icon(&area.effect.shape),
                                    &label,
                                )
                                .active(i == index)
                                .key(if area.fixed() { tr("Locked") } else { "" });
                                let row = ui.add_sized(vec2(ui.available_width(), height), button);
                                if row.hovered() || row.has_focus() {
                                    hovered = Some(i);
                                }
                                if row.clicked() {
                                    chosen = Some(i);
                                }
                            }
                        });
                        ui.separator();
                        available -= (ui.next_widget_position().y - top).max(0.);
                    }
                    let menu = |ui: &mut egui::Ui| {
                        self.menu.commands(
                            ui,
                            &self.areas[index],
                            self.effects.is_some(),
                            all,
                            self.view.focused(),
                        )
                    };
                    if available >= 480. && !theme::touch(ctx) {
                        menu(ui)
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(available.max(40.))
                            .show(ui, menu)
                            .inner
                    }
                })
                .and_then(|menu| menu.inner);
        if let Some(i) = chosen {
            Popup::close_id(ctx, id);
            self.activate(i);
            return (true, None);
        }
        self.menu.hovered = hovered;
        let Some(command) = clicked else {
            return (true, None);
        };
        Popup::close_id(ctx, id);
        match command {
            Command::Focus(_) => {
                self.view
                    .toggle(ui.clip_rect(), fit, self.areas[index].world_bounds(size));
            }
            Command::Modify => {
                self.toolbar.close_panel();
                self.clean = false;
                self.modify = Default::default();
                self.modify.enabled = true;
                self.modify.stop_drag();
            }
            Command::CopyEffects => self.effects = self.areas[index].effect.effects(),
            Command::PasteEffects => {
                if let Some(e) = &self.effects
                    && !self.areas[index].fixed()
                {
                    self.areas[index].effect.paste_effects(ctx, e);
                    self.toolbar.for_effect(&self.areas[index].effect);
                }
            }
            Command::ApplyAll => self.apply_all_effects(ctx),
            Command::Lock(_) => self.toggle_lock(index),
            Command::Duplicate => self.add_area(true),
            Command::Remove => self.remove_area(),
            Command::Invert => area_selection::refine(&mut self.areas[index], size, 0),
            Command::Transparent => {
                let effect = &mut self.areas[index].effect;
                effect.make_transparent(ctx);
                self.toolbar.for_effect(effect);
            }
            _ => return (true, command.transfer()),
        }
        (true, None)
    }
}
