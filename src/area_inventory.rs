//! An index into the live composition, not a parallel log of UI actions.
//! Read the same areas and steps as render_into / apply_ordered so a changed
//! order, undo, or reopened document can never leave stale entries behind.
use super::*;
#[path = "area_inventory_ui.rs"]
mod soft;

const DOCK_WIDTH: f32 = 860.;

#[derive(Clone, Copy)]
enum Target {
    Step(usize, usize, Command),
    Lock(usize),
    Crop,
}

#[derive(Clone, Copy)]
enum Command {
    Edit,
    Up,
    Down,
    Remove,
}

#[derive(Default)]
pub(super) struct Menu {
    touch: area_menu::TouchHold,
    target: Option<(egui::Id, Pos2)>,
    holding: bool,
}

struct Step<'a> {
    area: usize,
    index: usize,
    label: &'a str,
    tool: &'a str,
    icon: Glyph,
    number: usize,
    off: bool,
    first: bool,
    last: bool,
}

impl Step<'_> {
    // Both presentations use the same boundaries, including disabled steps.
    fn actions(&self) -> [(Command, Glyph, &'static str, &'static str, bool); 3] {
        [
            (Command::Up, Glyph::Up, "Move up", "Up", !self.first),
            (Command::Down, Glyph::Down, "Move down", "Down", !self.last),
            (Command::Remove, Glyph::Trash, "Delete", "Delete", true),
        ]
    }

    fn menu_commands(&self, ui: &mut egui::Ui) -> Option<Target> {
        let mut choice = None;
        for (command, glyph, key, _, enabled) in self.actions() {
            if ui
                .add_enabled(enabled, ActionButton::row(glyph, tr(key)))
                .clicked()
            {
                choice = Some(Target::Step(self.area, self.index, command));
            }
        }
        choice
    }
}

impl Menu {
    fn show(
        &mut self,
        row: &egui::Response,
        id: egui::Id,
        step: &Step<'_>,
        area: &Area,
        press: Option<Pos2>,
        dock: bool,
    ) -> Option<Target> {
        let ctx = &row.ctx;
        if !row.enabled() {
            return None;
        }
        let point = press
            .filter(|p| row.interact_rect.contains(*p))
            .or_else(|| {
                row.clicked_by(egui::PointerButton::Secondary)
                    .then(|| row.interact_pointer_pos())
                    .flatten()
            });
        if let Some(pos) = point {
            self.target = Some((id, pos));
            self.holding = press.is_some();
            if dock {
                egui::Popup::open_id(ctx, id);
            }
        }
        let (_, anchor) = self.target.filter(|(target, _)| *target == id)?;
        // Releasing the original long press can also emit a pointer click.
        // It should neither close the popup nor choose its first command.
        let held = self.holding;
        self.holding &= ctx.input(|i| i.any_touches());
        let mut open = true;
        let popup = egui::Popup::menu(row)
            .id(id)
            .at_position(anchor)
            .close_behavior(if held {
                egui::PopupCloseBehavior::IgnoreClicks
            } else {
                egui::PopupCloseBehavior::CloseOnClickOutside
            })
            .frame(theme::menu_frame(&ctx.style()))
            .style(theme::menu_style);
        // At narrow widths the inventory itself owns egui's single popup slot.
        let popup = if dock {
            popup.open_memory(None)
        } else {
            popup.open_bool(&mut open)
        };
        let command = popup
            .show(|ui| {
                ui.set_width(202_f32.min(ctx.content_rect().width() - 32.));
                ui.add(egui::Label::new(egui::RichText::new(step.label).strong()).truncate());
                ui.separator();
                let action = step.menu_commands(ui);
                if !area.full {
                    ui.separator();
                    if ui
                        .add(ActionButton::row(
                            Glyph::Lock(area.locked),
                            tr(area.lock_label()),
                        ))
                        .clicked()
                    {
                        return Some(Target::Lock(step.area));
                    }
                }
                action
            })
            .and_then(|r| r.inner)
            .filter(|_| !held);
        if command.is_some() || !open || (dock && !egui::Popup::is_id_open(ctx, id)) {
            self.target = None;
            egui::Popup::close_id(ctx, id);
        }
        command
    }
}

// Keep the two accents stable across the different workspace palettes.
// The labels, shape and check mark also convey scope without using color.
fn scope_accent(dark: bool, full: bool) -> Color32 {
    match (dark, full) {
        (false, true) => Color32::from_rgb(29, 79, 152),
        (true, true) => Color32::from_rgb(151, 202, 255),
        (false, false) => Color32::from_rgb(132, 66, 8),
        (true, false) => Color32::from_rgb(255, 198, 125),
    }
}

impl CropSelection {
    pub(super) fn inventory_button(&mut self, ui: &mut egui::Ui) -> bool {
        let width = ui.ctx().content_rect().width();
        let dock = width >= DOCK_WIDTH;
        let open = dock && self.inventory_open;
        let button = ActionButton::new(Glyph::List, "Applied adjustments");
        let compact = width < 700. || button.width(ui) > ui.available_width() * 0.32;
        let response = ui.add(button.compact(compact).toggle(open));
        if dock {
            if response.clicked() {
                self.inventory_open = !open;
            }
            response.on_hover_text(tr(if open {
                "Hide adjustments"
            } else {
                "Show adjustments"
            }));
            false
        } else {
            // On a small window reserve the whole canvas for the photo.
            egui::Popup::menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(296_f32.min(width - 36.));
                    ui.set_max_height((ui.ctx().content_rect().height() * 0.86).min(480.));
                    self.inventory_list(ui, false)
                })
                .is_some_and(|r| r.inner)
        }
    }

    pub(super) fn inventory_panel(&mut self, ctx: &egui::Context, applying: bool) -> bool {
        let width = ctx.content_rect().width();
        if !self.inventory_open || width < DOCK_WIDTH {
            return false;
        }
        egui::SidePanel::right("adjustment-inventory")
            .frame(theme::bar(ctx, 10))
            .resizable(true)
            .default_width(320.)
            .width_range(212.0..=(width * 0.33).min(420.))
            .show(ctx, |ui| {
                if applying
                    || self.drawing.is_some()
                    || self.ink.is_some()
                    || self.trim_editor.is_some()
                {
                    ui.disable();
                }
                self.inventory_list(ui, true)
            })
            .inner
    }

    fn inventory_group(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        number: &mut usize,
        press: Option<Pos2>,
        dock: bool,
    ) -> Option<Target> {
        let area = &self.areas[idx];
        let mut steps = area.effect.inventory().peekable();
        let first = steps.peek().map(|step| step.0);
        // Removing the last effect keeps the shape. Leave its padlock
        // accessible so the user can still unlock and reuse the selection.
        if first.is_none() && area.full {
            return None;
        }
        let area_number = self.area_number(idx);
        let active = idx == self.active;
        let accent = scope_accent(ui.visuals().dark_mode, area.full);
        let surface = ui.visuals().window_fill();
        let fill = surface.lerp_to_gamma(accent, 0.07);
        let edge = ui
            .visuals()
            .window_stroke
            .color
            .lerp_to_gamma(accent, if active { 0.47 } else { 0.19 });
        ui.add_space(if idx == 0 { 2. } else { 11. });
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1_f32, edge))
            .inner_margin(6)
            .corner_radius(13)
            .show(ui, |ui| {
                ui.visuals_mut().selection.stroke.color = accent;
                ui.spacing_mut().item_spacing.y = 0.;
                let mut choice =
                    soft::scope_header(ui, area, area_number, active).then_some(Target::Lock(idx));
                if first.is_none() {
                    ui.weak(tr("No adjustments yet"));
                }
                while let Some((index, mode, enabled)) = steps.next() {
                    *number += 1;
                    let (icon, tool) = if mode.insert() {
                        area.effect.description()
                    } else {
                        let (icon, label) = mode.tool();
                        (icon, tr(label).to_owned())
                    };
                    let selected = active && mode == area.effect.mode();
                    let label = format!("{number}. {tool}");
                    let step = Step {
                        area: idx,
                        index,
                        label: &label,
                        tool: &tool,
                        icon,
                        number: *number,
                        off: !enabled || !area.visible,
                        first: Some(index) == first,
                        last: steps.peek().is_none(),
                    };
                    if !step.first {
                        ui.add_space(2.);
                    }
                    let (response, action) = step.card(ui, area, selected);
                    if response.clicked() && !self.inventory_menu.holding {
                        choice = Some(Target::Step(idx, index, Command::Edit));
                    }
                    choice = action.or(choice);
                    let id = ui.make_persistent_id(("step-menu", idx, index, mode as u8));
                    choice = self
                        .inventory_menu
                        .show(&response, id, &step, area, press, dock)
                        .or(choice);
                }
                choice
            })
            .inner
    }

    fn inventory_list(&mut self, ui: &mut egui::Ui, dock: bool) -> bool {
        soft::heading(self, ui, dock);
        let mut choice = None;
        egui::ScrollArea::vertical()
            .id_salt("adjustment-inventory-rows")
            .auto_shrink([false, !dock])
            .show(ui, |ui| {
                let mut number = 0;
                let press = self.inventory_menu.touch.long_press(ui, ui.clip_rect());
                for idx in 0..self.areas.len() {
                    if let Some(target) = self.inventory_group(ui, idx, &mut number, press, dock) {
                        choice = Some(target);
                    }
                }
                if self.photo_crop.is_some() {
                    ui.add_space(5.);
                    let label = format!("{}. {}", number + 1, tr("Crop Image"));
                    if ui.add(ActionButton::row(Glyph::Crop, &label)).clicked() {
                        choice = Some(Target::Crop);
                    }
                } else if number == 0 && self.areas.iter().all(|a| a.full) {
                    ui.weak(tr("No adjustments yet"));
                }
            });
        if choice.is_some() && !dock {
            ui.close();
        }
        match choice {
            Some(Target::Step(idx, step, command)) => {
                self.activate(idx);
                let area = &mut self.areas[idx];
                match command {
                    Command::Edit => area.effect.select_step(ui.ctx(), step),
                    Command::Up | Command::Down => {
                        area.effect.move_inventory_step(
                            ui.ctx(),
                            step,
                            matches!(command, Command::Up),
                        );
                    }
                    Command::Remove => {
                        area.effect.delete_inventory_step(ui.ctx(), step);
                        if !area.effect.has_color() {
                            area.look = None;
                        }
                    }
                }
                self.toolbar.for_effect(&area.effect);
                ui.ctx().request_repaint();
                false
            }
            Some(Target::Lock(idx)) => {
                self.toggle_lock(idx);
                ui.ctx().request_repaint();
                false
            }
            Some(Target::Crop) => true,
            None => false,
        }
    }
}
