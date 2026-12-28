//! Two fixed editing rows. Only the targets scroll, so adding areas and
//! switching tools never reflows the actions or changes the photo's scale.
use super::*;

fn row(ui: &mut egui::Ui, id: &str, rect: Rect) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    )
}

// First reserve the compact hit targets. Spend the remaining space on
// translated labels in priority order instead of assuming a window width.
fn fit<'a>(ui: &egui::Ui, button: ActionButton<'a>, spare: &mut f32) -> ActionButton<'a> {
    let compact = button.compact(true);
    let extra = button.width(ui) - compact.width(ui);
    if extra <= *spare {
        *spare -= extra;
        button
    } else {
        compact
    }
}

fn align_right(ui: &mut egui::Ui, width: f32) {
    ui.add_space((ui.available_width() - width).max(0.));
}

fn divider(ui: &mut egui::Ui) {
    let center = ui.next_widget_position() + vec2(6., 0.);
    ui.painter().vline(
        center.x,
        center.y - 10. ..=center.y + 10.,
        ui.visuals().window_stroke,
    );
    ui.add_space(12.);
}

impl CropSelection {
    pub(super) fn area_footer(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
        freeze: impl FnOnce(&mut egui::Ui),
    ) -> Option<CropAction> {
        let short = ctx.content_rect().height() < 500.;
        let pad = if short { 4 } else { 6 };
        let side = if ctx.content_rect().width() < 500. {
            6
        } else {
            12
        };
        let (top, bottom) = if theme::touch(ctx) {
            (40., 40.)
        } else if short {
            (32., 30.)
        } else {
            (36., 30.)
        };
        let height = top + bottom + 4. * f32::from(pad);
        egui::TopBottomPanel::bottom("area-actions")
            .exact_height(height)
            .frame(
                theme::bar(ctx, pad)
                    .stroke(Stroke::NONE)
                    .inner_margin(egui::Margin::symmetric(side, pad)),
            )
            .show(ctx, |ui| {
                freeze(ui);
                if theme::smooth(ctx) {
                    let t = ctx.animate_bool_with_time("area-controls-visible".into(), true, 0.13);
                    ui.multiply_opacity(0.72 + 0.28 * t);
                }
                let bounds = ui.max_rect();
                let targets = Rect::from_min_size(bounds.min, vec2(bounds.width(), top));
                let actions = Rect::from_min_size(
                    bounds.left_bottom() - vec2(0., bottom),
                    vec2(bounds.width(), bottom),
                );
                let band = targets.expand2(vec2(f32::from(side), f32::from(pad)));
                ui.painter()
                    .rect_filled(band, 0, ui.visuals().window_fill());
                for y in [band.top(), band.bottom()] {
                    ui.painter()
                        .hline(band.x_range(), y, ui.visuals().window_stroke);
                }
                let mut upper = row(ui, "targets", targets);
                let mut lower = row(ui, "actions", actions);
                let gap = if bounds.width() < 360. { 2. } else { 4. };
                lower.spacing_mut().item_spacing.x = gap;
                upper.spacing_mut().item_spacing.x = 6.;
                if self.drawing.is_some() || self.ink.is_some() {
                    upper.disable();
                    self.target_strip(&mut upper, size, texture, top);
                    if self.ink.is_some() {
                        self.pen_actions(&mut lower, self.frame(size).size);
                    } else {
                        self.selection_actions(&mut lower);
                    }
                    return None;
                }
                let icon = ActionButton::new(Glyph::Refresh, "Reset")
                    .compact(true)
                    .width(&lower);
                // On very narrow touch screens keep all controls at finger size.
                let reset_above = bounds.width() < 8. * icon + 7. * gap;
                let crop = self.target_row(&mut upper, size, texture, reset_above);
                let action = self.command_row(&mut lower, size, reset_above);
                action.or(crop.then_some(CropAction::CropPhoto))
            })
            .inner
    }

    fn target_row(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        texture: egui::TextureId,
        reset_above: bool,
    ) -> bool {
        let gap = ui.spacing().item_spacing.x;
        let height = ui.available_height();
        let add = ActionButton::new(Glyph::Plus, "Add Area").dashed();
        let icon = add.compact(true).width(ui);
        let count = self.area_number(self.areas.len() - 1);
        let count_text = count.to_string();
        let menu = ActionButton::new(Glyph::List, "Areas")
            .key(&count_text)
            .quiet();
        let finish = self.modify.enabled || self.layer_move.is_some();
        let controls = 1 + usize::from(count > 0) + usize::from(finish) + usize::from(reset_above);
        let reserved = controls as f32 * (icon + gap);
        let mut spare = ui.available_width() - reserved - 128.;
        let add = fit(ui, add, &mut spare);
        let done = finish.then(|| fit(ui, ActionButton::new(Glyph::Check, "Done"), &mut spare));
        let menu = (count > 0).then(|| fit(ui, menu, &mut spare));
        let trailing = done.map_or(0., |b| b.width(ui) + gap)
            + menu.map_or(0., |b| b.width(ui) + gap)
            + if reset_above { icon + gap } else { 0. };
        let width = (ui.available_width() - trailing - add.width(ui) - gap).max(1.);
        let strip = Rect::from_min_size(ui.max_rect().min, vec2(width, height));
        let mut chips = row(ui, "strip", strip);
        let crop = self.target_strip(&mut chips, size, texture, height);
        ui.add_space(chips.min_rect().width().min(width) + gap);
        if ui.add_sized(vec2(add.width(ui), height), add).clicked() {
            self.add_area(false);
        }
        if trailing > 0. {
            align_right(ui, trailing - gap);
        }
        if let Some(done) = done
            && ui.add(done).clicked()
        {
            self.modify = Default::default();
            self.layer_move = None;
        }
        if reset_above {
            self.reset_button(ui);
        }
        if let Some(menu) = menu {
            self.area_list(ui, menu);
        }
        crop
    }

    fn reset_button(&mut self, ui: &mut egui::Ui) {
        let enabled = self.full_image() || !self.areas[self.active].fixed();
        if ui
            .add_enabled(
                enabled,
                ActionButton::new(Glyph::Refresh, "Reset")
                    .compact(true)
                    .quiet(),
            )
            .clicked()
        {
            self.reset_area(ui.ctx());
        }
    }

    fn command_row(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        reset_above: bool,
    ) -> Option<CropAction> {
        let gap = ui.spacing().item_spacing.x;
        let clean = ActionButton::new(Glyph::Image, "Clean preview")
            .compact(true)
            .quiet();
        let icon = clean.width(ui);
        let slots = if reset_above { 7. } else { 8. };
        let mut spare = ui.available_width() - slots * icon - (slots - 1.) * gap;
        let apply = fit(
            ui,
            ActionButton::new(Glyph::Check, "Apply").primary(),
            &mut spare,
        );
        let cancel = fit(ui, ActionButton::new(Glyph::Close, "Cancel"), &mut spare);
        let dividers = spare >= 24.;
        if dividers {
            spare -= 24.;
        }
        let adjustments = fit(
            ui,
            ActionButton::new(Glyph::Stack, "Applied adjustments").quiet(),
            &mut spare,
        );
        let compare = fit(
            ui,
            ActionButton::new(Glyph::Eye, "Hold to compare").quiet(),
            &mut spare,
        );
        self.history_buttons(ui, "Undo");
        if dividers {
            divider(ui);
        }
        let crop = self.inventory_button(ui, adjustments);
        let right = icon
            + compare.width(ui)
            + cancel.width(ui)
            + apply.width(ui)
            + gap * 3.
            + if reset_above { 0. } else { icon + gap }
            + if dividers { 12. } else { 0. };
        align_right(ui, right);
        self.clean = ui.add(clean).is_pointer_button_down_on();
        self.compare = ui.add(compare).is_pointer_button_down_on();
        if !reset_above {
            self.reset_button(ui);
        }
        if dividers {
            divider(ui);
        }
        let (_, bounds) = self.pending_crop(size);
        if ui.add(cancel).clicked() {
            return Some(CropAction::Cancel);
        }
        if ui.add_enabled(bounds.is_some(), apply).clicked() {
            return bounds;
        }
        crop.then_some(CropAction::CropPhoto)
    }
}

// Temporary pen and selection tools reuse the same two rows. Reserve space
// for Done and Cancel before the undo label and optional selection summary.
impl CropSelection {
    pub(super) fn draft_buttons(
        &mut self,
        ui: &mut egui::Ui,
        undo: Option<&str>,
        ready: Option<bool>,
        status: impl FnOnce(&mut egui::Ui),
    ) -> (bool, bool) {
        let gap = ui.spacing().item_spacing.x;
        let icon = ActionButton::new(Glyph::Undo, "Undo")
            .compact(true)
            .width(ui);
        let mut spare = ui.available_width() - 4. * (icon + gap) - 24.;
        let done = ready.map(|enabled| {
            (
                enabled,
                fit(
                    ui,
                    ActionButton::new(Glyph::Check, "Done").primary(),
                    &mut spare,
                ),
            )
        });
        let cancel = fit(ui, ActionButton::new(Glyph::Close, "Cancel"), &mut spare);
        let right = cancel.width(ui) + done.map_or(0., |(_, btn)| btn.width(ui) + gap);
        let mut rect = ui.max_rect();
        rect.max.x -= right + gap;
        let mut left = row(ui, "draft", rect);
        if let Some(undo) = undo {
            self.history_buttons(&mut left, undo);
        }
        status(&mut left);
        align_right(ui, right);
        let cancel = ui.add(cancel).clicked();
        let accept = done.is_some_and(|(enabled, btn)| ui.add_enabled(enabled, btn).clicked());
        (accept, cancel)
    }
}
