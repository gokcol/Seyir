//! An index into the live composition, not a parallel log of UI actions.
//! Read the same areas and steps as render_into / apply_ordered so a changed
//! order, undo, or reopened document can never leave stale entries behind.
use super::*;

const DOCK_WIDTH: f32 = 860.;

#[derive(Clone, Copy)]
enum Target {
    Step(usize, usize),
    Crop,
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
                .show(|ui| {
                    ui.set_width(250_f32.min(width - 36.));
                    ui.set_max_height((ui.ctx().content_rect().height() * 0.65).min(450.));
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
            .default_width(252.)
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

    fn inventory_list(&mut self, ui: &mut egui::Ui, dock: bool) -> bool {
        ui.horizontal(|ui| {
            if dock
                && ui
                    .add(ActionButton::new(Glyph::Close, "Hide adjustments").compact(true))
                    .clicked()
            {
                self.inventory_open = false;
            }
            ui.strong(tr("Applied adjustments"));
        });
        ui.small(tr("First applied at the top"));
        ui.separator();
        let mut choice = None;
        egui::ScrollArea::vertical()
            .id_salt("adjustment-inventory-rows")
            .auto_shrink([false, !dock])
            .show(ui, |ui| {
                let mut number = 0;
                for (idx, area) in self.areas.iter().enumerate() {
                    let mut steps = area.effect.inventory().peekable();
                    if steps.peek().is_none() {
                        continue;
                    }
                    ui.add_space(5.);
                    let mut heading = if area.full {
                        tr("Full Image").to_owned()
                    } else {
                        format!("{} {}", tr("Selected Area"), self.area_number(idx))
                    };
                    if !area.name.trim().is_empty() {
                        heading.push_str(" · ");
                        heading.push_str(area.name.trim());
                    }
                    ui.add(
                        egui::Label::new(egui::RichText::new(&heading).small().strong()).truncate(),
                    )
                    .on_hover_text(&heading);
                    for (step, mode, enabled) in steps {
                        number += 1;
                        let (icon, tool) = if mode.insert() {
                            area.effect.description()
                        } else {
                            let (icon, label) = mode.tool();
                            (icon, tr(label).to_owned())
                        };
                        let selected = idx == self.active && mode == area.effect.mode();
                        let off = if enabled && area.visible {
                            ""
                        } else {
                            tr("Off")
                        };
                        let label = format!("{number}. {tool}");
                        let response =
                            ui.add(ActionButton::row(icon, &label).key(off).toggle(selected));
                        let mut clicked = response.clicked();
                        if let Some(note) =
                            area.effect.inventory_note(step).filter(|s| !s.is_empty())
                        {
                            let detail =
                                egui::Label::new(egui::RichText::new(&note).weak().small())
                                    .truncate()
                                    .sense(egui::Sense::click());
                            clicked |= ui.add(detail).on_hover_text(note).clicked();
                        }
                        if clicked {
                            choice = Some(Target::Step(idx, step));
                        }
                    }
                }
                if self.photo_crop.is_some() {
                    ui.add_space(5.);
                    let label = format!("{}. {}", number + 1, tr("Crop Image"));
                    if ui.add(ActionButton::row(Glyph::Crop, &label)).clicked() {
                        choice = Some(Target::Crop);
                    }
                } else if number == 0 {
                    ui.weak(tr("No adjustments yet"));
                }
            });
        match choice {
            Some(Target::Step(idx, step)) => {
                self.activate(idx);
                self.areas[idx].effect.select_step(ui.ctx(), step);
                self.toolbar.for_effect(&self.areas[idx].effect);
                ui.ctx().request_repaint();
                false
            }
            Some(Target::Crop) => true,
            None => false,
        }
    }
}
