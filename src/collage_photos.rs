//! Selection and ordering are local to the collage. The plan owns the framing
//! of each photo, so moving a photo never transfers its crop to another one.
use super::*;
use egui::{Key, Modifiers};

#[derive(Default)]
pub(super) struct Selection {
    // The editor keeps the active slot. Other marks follow photos across moves.
    others: Vec<PathBuf>,
    multiple: bool,
    dragging: Option<usize>,
    page: usize,
    last_active: usize,
}

impl Editor {
    pub(super) fn marked(&self, i: usize) -> bool {
        i == self.selected || self.selection.others.contains(&self.plan.photos[i].path)
    }

    pub(super) fn select_one(&mut self, i: usize) {
        self.selected = i;
        self.selection = Selection::default();
        self.dragged = None;
        self.reframing = false;
    }

    pub(super) fn multiple(&self) -> bool {
        self.selection.multiple || !self.selection.others.is_empty()
    }

    pub(super) fn photo_click(&mut self, i: usize, response: &egui::Response) {
        let mods = response.ctx.input(|i| i.modifiers);
        // Fast consecutive clicks in different slots can count as a double-click.
        if response.double_clicked() && mods.is_none() && !self.multiple() && self.selected == i {
            self.reframing = !self.reframing;
            self.gallery = false;
            return;
        }
        let active = self.selected;
        if mods.shift {
            self.selection.others = (i.min(active)..=i.max(active))
                .filter(|&n| n != active)
                .map(|n| self.plan.photos[n].path.clone())
                .collect();
        } else if mods.command || mods.ctrl || self.selection.multiple {
            if active == i {
                if let Some(other) = self.selection.others.pop() {
                    self.selected = self
                        .plan
                        .photos
                        .iter()
                        .position(|p| p.path == other)
                        .unwrap_or(i);
                }
            } else if self.marked(i) {
                self.selection
                    .others
                    .retain(|p| p != &self.plan.photos[i].path);
            } else {
                self.selection.others.push(self.plan.photos[i].path.clone());
            }
        } else {
            if active != i {
                self.reframing = false;
            }
            self.selected = i;
            self.selection.others.clear();
            return;
        }
        self.reframing = false;
    }

    fn remove_selected(&mut self) {
        if self.plan.photos.is_empty() {
            return;
        }
        let mut first = self.selected;
        let keep_frames =
            !self.plan.empty_frames.is_empty() || self.plan.template == Template::Custom;
        for i in (0..self.plan.photos.len()).rev() {
            if self.marked(i) {
                if keep_frames {
                    self.plan.vacate(i);
                } else {
                    self.plan.photos.remove(i);
                }
                first = i;
            }
        }
        if self.plan.photos.is_empty() {
            self.plan.empty_frames.clear();
        }
        self.select_one(first.min(self.plan.photos.len().saturating_sub(1)));
        self.message = None;
    }

    fn can_move(&self, right: bool) -> bool {
        (1..self.plan.photos.len()).any(|i| self.marked(i - 1) == right && self.marked(i) != right)
    }

    // Walk from the destination end so a contiguous selection moves as a unit.
    fn move_selected(&mut self, right: bool) {
        let n = self.plan.photos.len();
        for step in 1..n {
            let i = if right { n - step } else { step };
            let (from, to) = if right { (i - 1, i) } else { (i, i - 1) };
            if self.marked(from) && !self.marked(to) {
                self.plan.photos.swap(from, to);
                if self.selected == from {
                    self.selected = to;
                }
            }
        }
        self.reframing = false;
    }

    fn insert_photo(&mut self, from: usize, to: usize) {
        if from != to {
            let photo = self.plan.photos.remove(from);
            self.plan.photos.insert(to, photo);
        }
        self.select_one(to);
    }

    pub(in crate::viewer) fn replace_photo(&mut self, path: PathBuf) {
        if self.selected >= self.plan.photos.len() || self.plan.photos[self.selected].path == path {
            return;
        }
        self.history.push(self.plan.clone());
        self.substitute(path);
        self.sync();
    }

    pub(super) fn substitute(&mut self, path: PathBuf) {
        if let Some(other) = self.plan.photos.iter().position(|p| p.path == path) {
            self.plan.photos.swap(self.selected, other);
        } else {
            let text = std::mem::take(&mut self.plan.photos[self.selected].text);
            self.plan.photos[self.selected] = Photo {
                style: self.plan.photos[self.selected].style,
                text,
                ..Photo::new(path)
            };
        }
        self.select_one(self.selected);
        self.message = None;
    }

    pub(super) fn photo_keys(&mut self, ctx: &egui::Context) {
        if self.gallery
            || self.dragged.is_some()
            || self.text_drag.is_some()
            || self.selection.dragging.is_some()
            || ctx.input(|i| i.pointer.primary_down())
            || ctx.current_pass_index() != 0
            || self
                .focused_slider
                .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
        {
            return;
        }
        let key = ctx.input(|i| {
            i.events.iter().find_map(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                else {
                    return None;
                };
                match key {
                    Key::ArrowLeft | Key::ArrowRight
                        if modifiers.is_none() || *modifiers == Modifiers::ALT =>
                    {
                        Some((*key, *modifiers))
                    }
                    Key::Backspace | Key::Delete if !repeat && modifiers.is_none() => {
                        Some((*key, *modifiers))
                    }
                    Key::A
                        if modifiers.matches_exact(Modifiers::COMMAND)
                            || *modifiers == Modifiers::CTRL =>
                    {
                        Some((*key, *modifiers))
                    }
                    _ => None,
                }
            })
        });
        let Some((key, mods)) = key else { return };
        ctx.input_mut(|i| i.consume_key(mods, key));
        match key {
            Key::Delete | Key::Backspace
                if self.plan.template == Template::Custom && self.designer.editing => {}
            Key::Delete | Key::Backspace => self.remove_selected(),
            Key::A => {
                self.selection.others = self
                    .plan
                    .photos
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != self.selected)
                    .map(|(_, p)| p.path.clone())
                    .collect();
                self.reframing = false;
            }
            _ if mods.alt => self.move_selected(key == Key::ArrowRight),
            _ => {
                let all = self.ordered_templates();
                let index = all.iter().position(|t| *t == self.plan.template).unwrap();
                let step = if key == Key::ArrowRight {
                    1
                } else {
                    all.len() - 1
                };
                self.plan.choose_template(all[(index + step) % all.len()]);
                self.reframing = false;
            }
        }
    }

    fn thumbnails(&mut self, ui: &mut Ui) {
        const PAGE: usize = 10;
        let total = self.plan.photos.len();
        if self.selected != self.selection.last_active {
            self.selection.page = self.selected / PAGE;
            self.selection.last_active = self.selected;
        }
        let last = (total - 1) / PAGE;
        self.selection.page = self.selection.page.min(last);
        if last > 0 {
            ui.horizontal(|ui| {
                let page = &mut self.selection.page;
                if ui
                    .add_enabled(
                        *page > 0,
                        ActionButton::new(Glyph::Previous, "Previous photos").compact(true),
                    )
                    .clicked()
                {
                    *page -= 1;
                }
                let range = |i: usize| {
                    let start = i * PAGE;
                    format!("{}–{} / {total}", start + 1, (start + PAGE).min(total))
                };
                egui::ComboBox::from_id_salt("photo-order-page")
                    .width(ui.available_width() - 36.)
                    .selected_text(range(*page))
                    .show_ui(ui, |ui| {
                        for i in 0..=last {
                            ui.selectable_value(page, i, range(i));
                        }
                    });
                if ui
                    .add_enabled(
                        *page < last,
                        ActionButton::new(Glyph::Next, "Next photos").compact(true),
                    )
                    .clicked()
                {
                    *page += 1;
                }
            });
        }
        let first = self.selection.page * PAGE;
        let count = PAGE.min(total - first);
        let gap = 4.;
        let side = ((ui.available_width() - 4. * gap) / 5.).floor();
        let (area, _) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                (side + gap) * count.div_ceil(5) as f32 - gap,
            ),
            Sense::hover(),
        );
        let rect = |i: usize| {
            let i = i - first;
            Rect::from_min_size(
                area.min + vec2((i % 5) as f32, (i / 5) as f32) * (side + gap),
                Vec2::splat(side),
            )
        };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let over = pointer.and_then(|p| (first..first + count).find(|&i| rect(i).contains(p)));
        let mut drop = None;
        for i in first..first + count {
            let cell = rect(i);
            let response = ui.interact(
                cell,
                ui.id().with(("order-photo", i)),
                Sense::click_and_drag(),
            );
            if response.drag_started() {
                self.select_one(i);
                self.selection.dragging = Some(i);
            }
            if response.drag_stopped() {
                if let Some(from) = self.selection.dragging.take()
                    && let Some(to) = over
                {
                    drop = Some((from, to));
                }
            } else if response.clicked() {
                self.photo_click(i, &response);
            }
            let marked = self.marked(i);
            let photo = &self.plan.photos[i];
            let name = super::super::path_name(&photo.path);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    marked,
                    &name,
                )
            });
            let accent = ui.visuals().selection.stroke.color;
            let fill = ui.visuals().faint_bg_color;
            ui.painter().rect_filled(cell, 7, fill);
            if let Some(tex) = self.texture(i) {
                egui::Image::new(tex)
                    .uv(photo.uv(tex.size_vec2(), cell.size()))
                    .corner_radius(5)
                    .paint_at(ui, cell.shrink(2.));
            }
            let target = self.selection.dragging.is_some() && over == Some(i);
            if marked || target || response.hovered() || response.has_focus() {
                ui.painter().rect_stroke(
                    cell,
                    7,
                    (if marked || target { 2. } else { 1. }, accent),
                    StrokeKind::Inside,
                );
            }
            let width = if i >= 99 {
                25.
            } else if i >= 9 {
                19.
            } else {
                15.
            };
            let badge = Rect::from_min_size(cell.left_bottom() + vec2(2., -17.), vec2(width, 15.));
            ui.painter().rect_filled(
                badge,
                5,
                if marked {
                    accent
                } else {
                    Color32::from_black_alpha(175)
                },
            );
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                FontId::proportional(11.),
                if marked && ui.visuals().dark_mode {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
            );
            response
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(name);
        }
        if let Some((from, to)) = drop {
            self.insert_photo(from, to);
        }
        if let (Some(i), Some(p)) = (self.selection.dragging, pointer)
            && let Some(tex) = self.texture(i)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let r = Rect::from_center_size(p, Vec2::splat(side));
            egui::Image::new(tex)
                .uv(self.plan.photos[i].uv(tex.size_vec2(), r.size()))
                .corner_radius(6)
                .tint(Color32::from_white_alpha(180))
                .paint_at(ui, r);
        }
    }

    pub(super) fn photo_controls(&mut self, ui: &mut Ui, action: &mut Action) {
        if self.plan.photos.is_empty() {
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 5.);
            ui.horizontal(|ui| {
                let width = ui.available_width() - 108.;
                let order = tr("Photo order");
                ui.add_sized(
                    [width, 30.],
                    egui::Label::new(egui::RichText::new(order).strong()).truncate(),
                )
                .on_hover_text(tr(
                    "Drag thumbnails to reorder. Use ← and → to change templates.",
                ));
                if ui
                    .add(
                        ActionButton::new(Glyph::Check, "Select multiple photos")
                            .compact(true)
                            .toggle(self.multiple()),
                    )
                    .clicked()
                {
                    if self.multiple() {
                        self.select_one(self.selected);
                    } else {
                        self.selection.multiple = true;
                        self.reframing = false;
                    }
                }
                for (right, icon, label, key) in [
                    (
                        false,
                        Glyph::Previous,
                        "Move earlier",
                        if cfg!(target_os = "macos") {
                            "⌥←"
                        } else {
                            "Alt+←"
                        },
                    ),
                    (
                        true,
                        Glyph::Next,
                        "Move later",
                        if cfg!(target_os = "macos") {
                            "⌥→"
                        } else {
                            "Alt+→"
                        },
                    ),
                ] {
                    if ui
                        .add_enabled(
                            self.can_move(right),
                            ActionButton::new(icon, label).compact(true).key(key),
                        )
                        .clicked()
                    {
                        self.move_selected(right);
                    }
                }
            });
            self.thumbnails(ui);
            ui.horizontal(|ui| {
                let single = self.selection.others.is_empty();
                let crop = ActionButton::new(Glyph::Crop, "Reframe").toggle(self.reframing);
                let remove = ActionButton::new(Glyph::Reject, "Remove");
                let compact = crop.width(ui) + remove.width(ui) + 40. > ui.available_width();
                if ui.add_enabled(single, crop.compact(compact)).clicked() {
                    self.gallery = false;
                    self.selection.multiple = false;
                    self.reframing ^= true;
                }
                if ui
                    .add_enabled(
                        single,
                        ActionButton::new(Glyph::Swap, "Replace photo…").compact(true),
                    )
                    .clicked()
                {
                    *action = Action::Replace;
                }
                if ui
                    .add(remove.compact(remove.width(ui) > ui.available_width()))
                    .on_hover_text(tr("Remove from collage"))
                    .clicked()
                {
                    self.remove_selected();
                }
            });
        });
    }
}
