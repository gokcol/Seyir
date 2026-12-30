//! Temporary gallery. Cancel restores the original folder scope, sort and view.
use super::panel_ui::{ActionButton, Glyph};
use super::preview;
use super::{Destination, Entry, TransitionStyle, Viewer, browse::Scope, view_tools::tapped};
use crate::{gallery, i18n::tr, work::Sort};
use eframe::egui::{self, Key, Rect};
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

#[path = "selection_actions.rs"]
mod actions;
#[path = "grid_dates.rs"]
mod dates;
#[path = "grid_groups.rs"]
mod groups;
pub(super) use actions::Action;

// Keep the native scroll offset (including a partially visible row) on a
// round trip. Never retain thumbnails, arbitrary selections or group indexes.
pub(super) struct ReturnTo {
    scroll: f32,
    path: PathBuf,
    sort: Sort,
    query: String,
    scale: f32,
    period: u8,
    stacks: bool,
    expanded: std::collections::HashSet<PathBuf>,
}
pub(super) struct Grid {
    opened: Option<f64>,
    scroll: f32,
    restore_scroll: bool,
    jump: bool,
    pub(super) selection: gallery::Selection,
    pub(super) choosing_collage: bool,
    pub(super) scope: Scope,
    selection_state: Option<(bool, bool)>,
    sort: Sort,
    pub(super) scale: f32,
    focus: bool,
    cursor: Option<usize>,
    query: String,
    matches: Option<Vec<usize>>,
    pub(super) groups: groups::Groups,
    preview: Option<preview::Preview>,
    error: Option<String>,
}
impl Grid {
    fn filter(&mut self, entries: &[Entry]) {
        let query = self.query.trim().nfc().collect::<String>().to_lowercase();
        self.matches = (!query.is_empty()).then(|| {
            entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| crate::work::name_matches(&e.name, &query).then_some(i))
                .collect()
        });
        self.groups.filter(entries, &mut self.matches);
        self.cursor = None;
        self.jump = false;
        self.selection.clear();
        self.focus = true;
    }

    fn jump_to(&mut self, destination: dates::Jump) {
        self.cursor = Some(destination.first);
        self.focus = true;
        self.jump = true;
        if destination.select > 0 {
            self.selection.clear();
            self.selection.mode = true;
            self.selection.indices =
                (destination.first..destination.first + destination.select).collect();
            self.selection.anchor = self.cursor;
        }
    }
    fn visible_position(&self, file: usize) -> Option<usize> {
        match &self.matches {
            Some(indices) => self.groups.index(indices, file),
            None => Some(file),
        }
    }

    // The folder panel includes directories. A restored search or burst view
    // may hide or reorder files, so its row numbers cannot be copied verbatim.
    pub(super) fn select_panel_rows(&mut self, entries: &[Entry], panel: &gallery::Selection) {
        let start = entries.partition_point(|entry| entry.directory);
        let position = |row: usize| {
            entries.get(row)?;
            self.visible_position(row.checked_sub(start)?)
        };
        let indices = panel.indices.iter().copied().filter_map(position).collect();
        let anchor = panel.anchor.and_then(position);
        self.selection.clear();
        self.selection.indices = indices;
        self.selection.anchor = anchor;
        self.selection.mode = self.choosing_collage || !self.selection.indices.is_empty();
    }

    fn index(&self, pos: usize) -> usize {
        self.matches.as_ref().map_or(pos, |m| m[pos])
    }

    // Text input is isolated from the viewer keys, including Space and P.
    fn search(&mut self, ui: &mut egui::Ui, entries: &[Entry], enabled: bool) -> (bool, bool) {
        let id = ui.make_persistent_id("grid-query");
        if enabled && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let editing = ui.memory(|m| m.has_focus(id));
        let escape = enabled
            && editing
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let enter = enabled
            && editing
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let down = enabled
            && editing
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(id)
                .hint_text(tr("Search filenames…"))
                .desired_width(184.)
                .margin(egui::Margin::symmetric(8, 4))
                .vertical_align(egui::Align::Center)
                .min_size(egui::vec2(0., 30.))
                .char_limit(256),
        );
        let clear = escape
            || (!self.query.is_empty()
                && ui
                    .add(ActionButton::new(Glyph::Close, "Reset").compact(true))
                    .clicked());
        if clear {
            self.query.clear();
        }
        if clear || enter || down {
            field.surrender_focus();
        }
        if clear || field.changed() {
            self.filter(entries);
        }
        (editing || field.has_focus(), enter)
    }
}
impl Viewer {
    // With many saved Picks offer a nine-photo starting selection. The user
    // can change it without modifying the Picks, including in a filtered grid.
    pub(super) fn choose_collage_picks(&mut self) {
        if self.tools.grid.is_none() {
            self.toggle_grid();
        }
        if let Some(grid) = &mut self.tools.grid {
            let files = &self.entries[self.entries.partition_point(|e| e.directory)..];
            let count = grid.matches.as_ref().map_or(files.len(), Vec::len);
            grid.choosing_collage = true;
            grid.selection.clear();
            grid.selection.mode = true;
            grid.selection.indices = (0..count)
                .filter(|&i| self.browse.picks.contains(&files[grid.index(i)].path))
                .take(super::collage::DEFAULT_COUNT)
                .collect();
            grid.selection.anchor = grid.selection.indices.last().copied();
        }
    }

    pub(super) fn toggle_grid(&mut self) {
        #[cfg(mac_app_store)]
        if self.tools.grid.is_none()
            && self.store.denied
            && let Some(folder) = &self.folder
        {
            self.request_access(folder.clone(), super::store_browser::Request::Grid);
            return;
        }
        if let Some(grid) = self.tools.grid.take() {
            if self.sort != grid.sort || self.browse.scope != grid.scope {
                self.sort = grid.sort;
                self.browse.scope = grid.scope;
                self.refresh_folder();
            } else if self.file.is_some() && self.current_index().is_none() {
                // A background change or an unpick may have removed the open file.
                self.refresh_folder();
            }
            return;
        }
        self.end_review();
        let mut grid = Grid {
            opened: None,
            scroll: 0.,
            restore_scroll: false,
            jump: false,
            selection: Default::default(),
            choosing_collage: false,
            selection_state: None,
            scope: self.browse.scope.clone(),
            sort: self.sort,
            scale: (self.thumbnail_size.scale() * 1.35).clamp(1., 2.3),
            focus: true,
            cursor: None,
            query: String::new(),
            matches: None,
            groups: Default::default(),
            preview: None,
            error: None,
        };
        if !self.browse.private
            && !self.browse.scope.active()
            && let Some(view) = self.extras.folders.grid(self.folder.as_deref())
        {
            grid.scale = view.scale;
            grid.groups.period = view.period;
            grid.groups.stacks = view.stacks;
            if (view.stacks || view.period != 0) && self.sort != Sort::Taken {
                self.sort = Sort::Taken;
                self.refresh_folder();
            }
        }
        if !self.browse.private {
            grid.groups.best = self.extras.folders.best.clone();
        }
        let restore = self.tools.grid_return.take().filter(|r| {
            !self.browse.private && Some(&r.path) == self.file.as_ref() && r.sort == self.sort
        });
        if let Some(last) = restore {
            grid.scale = last.scale;
            grid.scroll = last.scroll;
            grid.restore_scroll = true;
            grid.query = last.query;
            grid.groups.period = last.period;
            grid.groups.stacks = last.stacks;
            grid.groups.expanded = last.expanded;
            grid.filter(&self.entries[self.entries.partition_point(|e| e.directory)..]);
            grid.focus = false;
        } else if grid.groups.period != 0 || grid.groups.stacks {
            grid.filter(&self.entries[self.entries.partition_point(|e| e.directory)..]);
        }
        self.tools.grid = Some(grid);
    }
    pub(super) fn select_grid(&mut self, path: PathBuf, rect: Rect) {
        if let Some(grid) = self.tools.grid.take()
            && !self.browse.private
            && !grid.choosing_collage
        {
            self.tools.grid_return = Some(ReturnTo {
                scroll: grid.scroll,
                path: path.clone(),
                query: grid.query,
                scale: grid.scale,
                period: grid.groups.period,
                stacks: grid.groups.stacks,
                expanded: grid.groups.expanded,
                sort: self.sort,
            });
        }
        if self.file.as_ref() != Some(&path) || self.picture.is_none() {
            self.load_file(path, TransitionStyle::Instant, true)
        }
        self.canvas.enter_from(rect);
    }
    pub(super) fn grid_frame(&mut self, ctx: &egui::Context) {
        let mut grid = self.tools.grid.take().unwrap();
        let mut close = false;
        let mut choice = None;
        let start = self.entries.partition_point(|e| e.directory);
        let entries = &self.entries[start..];
        let mut pick = None;
        let mut filter = false;
        let mut collage = false;
        let mut context = None;
        let mut action = None;
        let mut missing = Vec::new();
        let enabled =
            !self.image_dialog_open() && !self.settings_open && !egui::Popup::is_any_open(ctx);
        let mut editing = false;
        let mut enter = false;
        let mut peek = false;
        let mut pick_clicked = false;
        let current = self.current_index().and_then(|i| i.checked_sub(start));
        let mut refresh = false;
        let mut jump = None;
        let dates_ready = self.browse.scanned_sort == Some(Sort::Taken) || self.folder.is_none();
        egui::CentralPanel::default()
            .frame(crate::theme::bar(ctx, 16))
            .show(ctx, |ui| {
                let now = ui.input(|i| i.time);
                let duration = ui.style().animation_time.min(0.13);
                let age = (now - *grid.opened.get_or_insert(now)) as f32;
                if duration > 0. && age < duration {
                    let t = (age / duration).clamp(0., 1.);
                    ui.multiply_opacity(1. - 0.36 * (1. - t).powi(3));
                    ctx.request_repaint();
                }
                ui.spacing_mut().interact_size.y = 30.;
                close = super::panel_ui::header_row(ui, "Close", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.heading(tr("Quick Grid"));
                        ui.weak(
                            grid.matches
                                .as_ref()
                                .map_or(entries.len(), Vec::len)
                                .to_string(),
                        );
                        ui.separator();
                        let before = self.sort;
                        if self.browse.scope.selection.is_none() {
                            egui::ComboBox::from_id_salt("grid-order")
                                .selected_text(tr(match self.sort {
                                    Sort::Name => "Name",
                                    Sort::Taken => "Date taken",
                                    Sort::Modified => "Newest first",
                                }))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.sort, Sort::Name, tr("Name"));
                                    ui.selectable_value(
                                        &mut self.sort,
                                        Sort::Modified,
                                        tr("Newest first"),
                                    );
                                    ui.selectable_value(
                                        &mut self.sort,
                                        Sort::Taken,
                                        tr("Date taken"),
                                    );
                                });
                        }
                        let old = (grid.groups.period, grid.groups.stacks);
                        if before != self.sort {
                            grid.groups.period = 0;
                            grid.groups.stacks = false;
                        }
                        if self.browse.scope.selection.is_none() {
                            ui.menu_button(tr("Group by date"), |ui| {
                                for (v, key) in
                                    ["Off", "Day", "Month", "Year"].into_iter().enumerate()
                                {
                                    if ui
                                        .selectable_value(&mut grid.groups.period, v as u8, tr(key))
                                        .clicked()
                                    {
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                ui.checkbox(&mut grid.groups.stacks, tr("Photo Stacks"))
                                    .on_hover_text(tr(
                                        "Group bursts, RAW + JPEG pairs and edited copies.",
                                    ));
                                if dates_ready && grid.groups.period != 0 {
                                    ui.separator();
                                    jump = grid.groups.dates.submenu(ui);
                                }
                            });
                        }
                        if old != (grid.groups.period, grid.groups.stacks) {
                            if grid.groups.period != 0 || grid.groups.stacks {
                                self.sort = Sort::Taken;
                            }
                            grid.groups.expanded.clear();
                            grid.update_entries(entries, entries);
                        }
                        refresh = before != self.sort;
                        if ui
                            .add(
                                ActionButton::new(Glyph::Filter, "Filter")
                                    .active(self.browse.scope.filter != Default::default()),
                            )
                            .clicked()
                        {
                            filter = true;
                        }
                        if !self.browse.scope.all_picks
                            && ui
                                .add(
                                    ActionButton::new(Glyph::Picks, "Picks")
                                        .toggle(self.browse.scope.filter.picks),
                                )
                                .clicked()
                        {
                            self.browse.scope.filter.picks ^= true;
                            refresh = true;
                        }
                        if self.browse.scope.active()
                            && (!self.browse.scope.all_picks
                                || self.browse.scope.filter != Default::default())
                            && ui.add(ActionButton::new(Glyph::Grid, "Show All")).clicked()
                        {
                            self.browse.scope = Scope {
                                all_picks: self.browse.scope.all_picks,
                                ..Default::default()
                            };
                            refresh = true;
                        }
                        let thumb = ui
                            .scope(|ui| {
                                ui.spacing_mut().interact_size.y = 18.;
                                crate::theme::adjustment_slider(
                                    ui,
                                    egui::Slider::new(&mut grid.scale, 0.9..=2.5).show_value(false),
                                    100.,
                                )
                            })
                            .inner
                            .on_hover_text(tr("Thumbnail size"));
                        let reset = crate::theme::repeat_click(ui, &thumb);
                        if reset {
                            grid.scale = (self.thumbnail_size.scale() * 1.35).clamp(1., 2.3);
                        }
                        if thumb.changed() || reset {
                            grid.focus = true;
                        }
                    });
                });
                ui.add_space(4.);
                if !dates_ready && grid.groups.period != 0 && self.browse.unavailable.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(tr("Reading image info…"));
                    });
                    return;
                }
                let mut focused = None;
                ui.horizontal_wrapped(|ui| {
                    (editing, enter) = grid.search(ui, entries, enabled);
                    ui.separator();
                    let count = grid.matches.as_ref().map_or(entries.len(), Vec::len);
                    if count > 0 {
                        let current = current.and_then(|i| grid.visible_position(i));
                        focused = Some((
                            grid.cursor.or(current).unwrap_or_default().min(count - 1),
                            count,
                        ));
                    }
                    let picked = focused.is_some_and(|(i, _)| {
                        self.browse.picks.contains(&entries[grid.index(i)].path)
                    });
                    let available = enabled && focused.is_some();
                    if ui
                        .add_enabled(
                            available,
                            ActionButton::new(Glyph::Grid, "Select").toggle(grid.selection.mode),
                        )
                        .clicked()
                    {
                        if grid.selection.mode {
                            grid.selection.clear();
                        } else {
                            grid.selection.mode = true;
                        }
                    }
                    if grid.selection.indices.is_empty() && !grid.selection.mode {
                        pick_clicked = ui
                            .add_enabled(
                                available,
                                ActionButton::new(Glyph::Check, "Pick")
                                    .key(self.bindings.label("P"))
                                    .toggle(picked),
                            )
                            .clicked();
                        peek = ui
                            .add_enabled(
                                available,
                                ActionButton::new(Glyph::Eye, "Hold to preview").key(tr("Space")),
                            )
                            .is_pointer_button_down_on();
                        collage = ui
                            .add_enabled(
                                enabled,
                                ActionButton::new(Glyph::Collage, super::collage::CREATE),
                            )
                            .clicked();
                    } else {
                        ui.strong(format!(
                            "{} · {}",
                            tr(if grid.choosing_collage {
                                if grid.selection.indices.len() > super::collage::LIMIT {
                                    super::collage::CHOOSE_WALL
                                } else {
                                    super::collage::CHOOSE
                                }
                            } else {
                                "Selection"
                            }),
                            grid.selection.indices.len()
                        ));
                        if ui
                            .add_enabled(available, ActionButton::new(Glyph::Check, "Select all"))
                            .clicked()
                        {
                            grid.selection.select_all(count);
                        }
                    }
                    if let Some(error) = &grid.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
                ui.add_space(4.);
                ui.separator();
                ui.add_space(6.);
                let Some((mut index, count)) = focused else {
                    ui.weak(tr("No matching images"));
                    return;
                };
                let can_key = enabled && !editing && !filter && !egui::Popup::is_any_open(ctx);
                peek = enabled
                    && (peek
                        || (can_key
                            && ui.input(|i| {
                                i.focused && i.key_down(Key::Space) && i.modifiers.is_none()
                            })));
                grid.groups.layout(gallery::columns(ui, grid.scale), count);
                if can_key {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
                        grid.selection.select_all(count);
                        grid.selection.anchor = Some(index);
                    }
                    let new = if tapped(ctx, Key::ArrowRight) {
                        index + 1
                    } else if tapped(ctx, Key::ArrowDown) {
                        grid.groups.vertical(index, true)
                    } else if tapped(ctx, Key::ArrowLeft) {
                        index.saturating_sub(1)
                    } else if tapped(ctx, Key::ArrowUp) {
                        grid.groups.vertical(index, false)
                    } else if tapped(ctx, Key::Home) {
                        0
                    } else if tapped(ctx, Key::End) {
                        count - 1
                    } else {
                        index
                    };
                    if new != index {
                        index = new.min(count - 1);
                        grid.cursor = Some(index);
                        grid.focus = true;
                    }
                }
                let file = &entries[grid.index(index)].path;
                let area = ui.available_rect_before_wrap();
                if std::mem::take(&mut grid.restore_scroll) && !grid.focus {
                    gallery::restore_grid_scroll(ui, grid.scroll);
                }
                let out = gallery::sheet(
                    ui,
                    gallery::Sheet {
                        entries,
                        rows: &grid.groups.rows,
                        jump: std::mem::take(&mut grid.jump),
                        badges: Some(&grid.groups.badges),
                        stacks: Some((&grid.groups.bursts, &grid.groups.members)),
                        indices: grid.matches.as_deref(),
                        quick: Some(&mut grid.selection),
                    },
                    Some(file),
                    &self.thumbnails,
                    gallery::Marks {
                        selection: None,
                        picks: &self.browse.picks,
                        rejected: &self.tools.review.rejects,
                    },
                    std::mem::take(&mut grid.focus).then_some(index),
                    grid.scale,
                );
                if let Some((first, response)) = out.date_heading
                    && !peek
                    && dates_ready
                {
                    jump = grid.groups.dates.popup(first, &response);
                }
                if enabled && !peek && !grid.selection.indices.is_empty() {
                    // Selecting a whole album must not rescan it on every hover or scroll.
                    if grid.selection.changed || grid.selection_state.is_none() {
                        let selected = || {
                            grid.selection
                                .indices
                                .iter()
                                .map(|&i| &entries[grid.index(i)])
                        };
                        let all_picked =
                            selected().all(|entry| self.browse.picks.contains(&entry.path));
                        let files = selected().all(|entry| !entry.archive_member);
                        grid.selection_state = Some((all_picked, files));
                        grid.selection.changed = false;
                    }
                    if let Some((all_picked, files)) = grid.selection_state {
                        action = grid.bar(ctx, all_picked, files);
                    }
                }
                if can_key
                    && tapped(ctx, self.bindings.key(Key::P))
                    && !grid.selection.indices.is_empty()
                {
                    action = Some(Action::Mark);
                } else if pick_clicked || (can_key && tapped(ctx, self.bindings.key(Key::P))) {
                    pick = Some((file.clone(), index));
                } else if enter || (can_key && tapped(ctx, Key::Enter)) {
                    choice = Some((file.clone(), out.origin.unwrap_or(area)));
                } else if enabled && !peek {
                    pick = out.toggle_pick;
                    if let Some(i) = out.clicked_index
                        && grid.selection.click(i, index, ctx.input(|i| i.modifiers))
                    {
                        grid.cursor = Some(i);
                    } else if let Some((path, false)) = out.selected {
                        choice = Some((path, out.origin.unwrap_or(area)))
                    }
                }
                if peek {
                    let cached = self.thumbnails.texture(file);
                    grid.preview
                        .get_or_insert_with(|| preview::Preview::new(ctx))
                        .show(ui.painter(), area, file, cached);
                }
                if let Some(pos) = out.best
                    && !peek
                    && enabled
                {
                    grid.groups.choose(entries, pos);
                    if !self.browse.private {
                        self.extras.folders.best = grid.groups.best.clone();
                        if let Err(e) = super::remember::save("best-shots.json", &grid.groups.best)
                        {
                            grid.error = Some(e.to_string());
                        }
                    }
                    grid.update_entries(entries, entries);
                    ctx.request_repaint();
                }
                if let Some(pos) = out.stack
                    && !peek
                    && enabled
                {
                    let key = entries[grid.index(pos)].path.clone();
                    if grid.groups.badges[&pos].1 {
                        for &item in &grid.groups.bursts[&pos] {
                            grid.groups.expanded.remove(&entries[item].path);
                        }
                    } else {
                        grid.groups.expanded.insert(key);
                    }
                    grid.update_entries(entries, entries);
                    grid.cursor = Some(pos);
                    grid.focus = true;
                    ctx.request_repaint();
                }
                if let Some((i, response)) = out.context
                    && !peek
                {
                    let targets = response.secondary_clicked().then(|| {
                        if grid.selection.indices.contains(&i) {
                            grid.paths(entries)
                        } else {
                            vec![entries[grid.index(i)].path.clone()]
                        }
                    });
                    context = Some((response, targets));
                }
                grid.scroll = out.scroll;
                missing = out.missing;
            });
        if let Some(destination) = jump {
            grid.jump_to(destination);
            ctx.request_repaint();
        }
        let paths = action.map(|command| match command {
            Action::Clear => Vec::new(),
            _ => grid.paths(entries),
        });
        if filter {
            self.start_filter();
        }
        self.request_thumbnails(missing);
        if let Some((path, index)) = pick {
            let remove = self.browse.picks.contains(&path);
            match self
                .browse
                .update_pick(&path, (!remove).then_some(path.as_path()))
            {
                Ok(()) => {
                    grid.error = None;
                    grid.selection.changed = true;
                    #[cfg(mac_app_store)]
                    self.remember_picks(std::slice::from_ref(&path), !remove);
                    self.tools.review.rejects.remove(&path);
                    self.update_pick_state();
                    grid.cursor = Some(index);
                    if self.browse.scope.filter.picks || self.browse.scope.all_picks {
                        refresh = true;
                    }
                }
                Err(e) => grid.error = Some(e.to_string()),
            }
        }
        self.tools.grid = Some(grid);
        if let (Some(action), Some(paths)) = (action, paths) {
            self.selection_action(ctx, action, paths);
        } else if let Some((response, paths)) = context {
            self.thumbnail_menu(&response, paths);
        } else if collage {
            self.collage_from_picks(ctx);
        } else if close {
            self.toggle_grid();
        } else if refresh {
            self.refresh_folder();
        } else if let Some((path, rect)) = choice
            && (Some(&path) == self.file.as_ref()
                || !self.guard_edits(Destination::Grid(path.clone(), rect)))
        {
            self.select_grid(path, rect);
        }
    }
}

impl Grid {
    pub(super) fn update_entries(&mut self, old: &[Entry], new: &[Entry]) {
        let cursor = self.cursor;
        let selected = cursor.and_then(|i| old.get(self.index(i)));
        let marked: std::collections::HashSet<_> = self
            .selection
            .indices
            .iter()
            .filter_map(|&i| old.get(self.index(i)).map(|e| &e.path))
            .collect();
        let anchor = self
            .selection
            .anchor
            .and_then(|i| old.get(self.index(i)).map(|e| &e.path));
        let mode = self.selection.mode;
        self.filter(new);
        self.selection.mode = mode;
        let count = self.matches.as_ref().map_or(new.len(), Vec::len);
        if count == 0 || (marked.is_empty() && cursor.is_none() && anchor.is_none()) {
            return;
        }
        self.cursor = cursor.map(|i| i.min(count - 1));
        for i in 0..count {
            let path = &new[self.index(i)].path;
            if marked.contains(path) {
                self.selection.indices.insert(i);
            }
            if Some(path) == anchor {
                self.selection.anchor = Some(i);
            }
            if selected.is_some_and(|e| e.path == *path) {
                self.cursor = Some(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn show_in_grid_translates_checked_rows_through_a_restored_search() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        v.browse = Default::default();
        v.folder = Some(dir.path().to_owned());
        v.browse.scope.all_picks = true;
        v.browse.private = false;
        for name in ["a.png", "b.png", "c.png"] {
            let p = dir.path().join(name);
            image::RgbaImage::new(24, 24).save(&p).unwrap();
            v.browse.set_picks(std::slice::from_ref(&p), true).unwrap();
            v.entries.push(Entry::selected(p));
        }
        v.update_pick_state();
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.query = "c.png".to_string();
        grid.filter(&v.entries);
        assert_eq!(grid.matches, Some(vec![2]));
        v.select_grid(
            dir.path().join("c.png"),
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(96., 96.)),
        );
        assert!(v.pick_row(2, true, egui::Modifiers::NONE));
        v.picks_grid(false);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(grid.selection.anchor, Some(0));
        assert_eq!(grid.selection.indices, [0].into_iter().collect());
        frame(&ctx, &mut v, vec![]);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(grid.paths(&v.entries), vec![dir.path().join("c.png")]);
    }
    #[test]
    fn show_in_grid_skips_directories_hidden_rows_and_collapsed_burst_members() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx),
            Default::default(),
        );
        let mut folder = Entry::selected("folders".into());
        folder.directory = true;
        v.entries.push(folder);
        for (name, second) in [("hidden", 45), ("first", 10), ("second", 9), ("last", 20)] {
            let mut e = Entry::selected(format!("{name}.png").into());
            e.taken = Some(
                chrono::NaiveDate::from_ymd_opt(2025, 3, 11)
                    .unwrap()
                    .and_hms_opt(3, 1, second)
                    .unwrap(),
            );
            v.entries.push(e);
        }
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.groups.stacks = true;
        grid.query = "s".to_owned();
        grid.filter(&v.entries[1..]);
        assert_eq!(grid.matches.as_deref(), Some([3, 1].as_slice()));
        v.browse.panel_selection.indices.extend([0, 1, 2, 3, 4, 99]);
        v.browse.panel_selection.anchor = Some(3);
        v.picks_grid(false);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(
            grid.paths(&v.entries[1..]),
            [PathBuf::from("last.png"), PathBuf::from("first.png")]
        );
        assert_eq!(grid.selection.anchor, None);
        v.browse.panel_selection.indices = [1, 3].into_iter().collect();
        v.picks_grid(false);
        let grid = v.tools.grid.as_ref().unwrap();
        assert!(grid.selection.indices.is_empty());
        assert!(!grid.selection.mode);
    }

    #[test]
    fn pointer_scrub_previews_another_photo_without_changing_bulk_selection() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let paths = ["a.png", "b.png", "c.png"].map(|name| dir.path().join(name));
        v.entries = paths
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut e = Entry::selected(p.clone());
                e.taken = chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
                    .unwrap()
                    .and_hms_opt(10, 0, 10 - i as u32);
                e
            })
            .collect();
        let ids = paths
            .iter()
            .map(|p| {
                let tex =
                    super::super::load_texture(&ctx, "scrub-test", &image::RgbaImage::new(40, 40));
                let id = tex.id();
                v.thumbnails.insert(p.clone(), 250, Ok(tex));
                id
            })
            .collect::<Vec<_>>();
        v.toggle_grid();
        let g = v.tools.grid.as_mut().unwrap();
        g.groups.stacks = true;
        g.filter(&v.entries);
        frame(&ctx, &mut v, vec![]);
        let view = frame(&ctx, &mut v, vec![]);
        let image_rect = |out: &egui::FullOutput, id| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.brush.as_ref().is_some_and(|b| b.fill_texture_id == id) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
        };
        let photo = image_rect(&view, ids[0]).expect("the stack cover should be visible");
        let pos = photo.center() + egui::vec2(photo.width() * 0.41, 0.);
        let preview = frame(&ctx, &mut v, vec![egui::Event::PointerMoved(pos)]);
        assert!(image_rect(&preview, ids[2]).is_some());
        frame(&ctx, &mut v, key(Key::A, egui::Modifiers::COMMAND));
        assert_eq!(
            v.tools.grid.as_ref().unwrap().paths(&v.entries),
            &paths[..1]
        );
        assert!(v.file.is_none());
    }

    fn key(k: Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        [false, true]
            .map(|pressed| egui::Event::Key {
                key: k,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .to_vec()
    }
    fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<egui::Event>) -> egui::FullOutput {
        let modifiers = events
            .iter()
            .find_map(|event| match event {
                egui::Event::PointerButton { modifiers, .. }
                | egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = egui::RawInput {
            modifiers,
            events,
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 520.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            if ctx.current_pass_index() == 0 {
                v.shortcuts(ctx)
            }
            v.workspace(ctx)
        })
    }
    fn position(out: &egui::FullOutput, label: &str) -> egui::Pos2 {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing grid label {label}"))
    }
    fn click(ctx: &egui::Context, v: &mut Viewer, pos: egui::Pos2, modifiers: egui::Modifiers) {
        for pressed in [true, false] {
            frame(
                ctx,
                v,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers,
                    },
                ],
            );
        }
    }
    #[test]
    fn date_heading_jumps_to_month_and_selects_only_local_undated_files() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        crate::i18n::Language::English.activate();
        v.entries = (0..100)
            .map(|i| {
                let mut entry = Entry::selected(format!("photo{i:03}.png").into());
                if i < 97 {
                    entry.taken =
                        chrono::NaiveDate::from_ymd_opt(2025, if i < 50 { 12 } else { 2 }, 11)
                            .unwrap()
                            .and_hms_opt(8, 0, 0);
                }
                entry.online_only = i == 98;
                entry.modified = Some(std::time::SystemTime::now());
                entry
            })
            .collect();
        v.sort = Sort::Taken;
        v.browse.scanned_sort = Some(Sort::Taken);
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.groups.period = 1;
        grid.filter(&v.entries);
        let settled = |v: &mut Viewer| {
            for _ in 0..3 {
                frame(&ctx, v, vec![]);
            }
            frame(&ctx, v, vec![])
        };
        let press = |v: &mut Viewer, label: &str| {
            let out = settled(v);
            let pos = crate::crop::command_position(&out, label)
                .unwrap_or_else(|| panic!("Missing date command {label}"));
            click(&ctx, v, pos, egui::Modifiers::NONE);
        };
        press(&mut v, "2025-12-11");
        press(&mut v, "2025-02");
        settled(&mut v);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(grid.cursor, Some(50));
        assert!(grid.scroll > 100.);
        assert!(grid.selection.indices.is_empty());
        press(&mut v, "2025-02-11");
        let out = settled(&mut v);
        let select = out
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .filter_map(|(_, n)| (n.label() == Some("Select")).then(|| n.bounds()).flatten())
            .max_by_key(|b| b.y0 as i64)
            .expect("Select missing dates");
        click(
            &ctx,
            &mut v,
            egui::pos2(
                (select.x0 + select.x1) as f32 * 0.5,
                (select.y0 + select.y1) as f32 * 0.5,
            ),
            egui::Modifiers::NONE,
        );
        settled(&mut v);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(
            grid.paths(&v.entries),
            [v.entries[97].path.clone(), v.entries[99].path.clone()]
        );
        assert!(v.file.is_none());
        crate::i18n::Language::German.activate();
        for (width, touch, visible) in [
            (430., false, false),
            (460., false, true),
            (550., true, true),
            (710., false, true),
        ] {
            let layout = egui::Context::default();
            layout.enable_accesskit();
            layout.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
            let draw = || {
                layout.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 380.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        grid.bar(ctx, false, true);
                    },
                )
            };
            draw();
            draw();
            let out = draw();
            let command = |key| crate::crop::command_position(&out, tr(key));
            assert_eq!(command("Metadata & Privacy").is_some(), visible);
            assert!(command("Compare").unwrap().x >= 16.);
            assert!(command("Clear selection").unwrap().x <= width - 16.);
        }
        crate::i18n::Language::English.activate();
        press(&mut v, "Metadata & Privacy");
        assert!(v.privacy.is_some());
    }
    #[test]
    fn return_to_filtered_grid_keeps_view_without_recentering_the_open_image() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("day.png");
        image::RgbaImage::new(4, 4).save(&file).unwrap();
        v.entries = vec![
            Entry::selected(file.clone()),
            Entry::selected("night.png".into()),
        ];
        v.entries
            .extend((0..100).map(|i| Entry::selected(dir.path().join(format!("day-{i}.png")))));
        v.folder = Some(dir.path().to_owned());
        v.browse.private = false;
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.query = "day".to_string();
        grid.scale = 1.85;
        grid.filter(&v.entries);
        grid.scroll = 373.;
        v.select_grid(
            file,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(84., 84.)),
        );
        v.toggle_grid();
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(grid.query, "day");
        assert_eq!(grid.scale, 1.85);
        assert_eq!(grid.matches.as_ref().unwrap().len(), 101);
        assert!(!grid.focus);
        for _ in 0..3 {
            frame(&ctx, &mut v, vec![]);
        }
        assert_eq!(v.tools.grid.as_ref().unwrap().scroll, 373.);
    }
    #[test]
    fn multi_select_click_range_drag_filter_and_escape() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let files = ["a.png", "b.png", "c.png", "d.png"].map(|name| {
            let path = dir.path().join(name);
            image::RgbaImage::new(10, 10).save(&path).unwrap();
            path
        });
        v.entries = files.iter().cloned().map(Entry::selected).collect();
        v.toggle_grid();
        let selected = |v: &Viewer| v.tools.grid.as_ref().unwrap().paths(&v.entries);
        frame(&ctx, &mut v, vec![]);
        let view = frame(&ctx, &mut v, vec![]);
        let b = position(&view, "b.png");
        let c = position(&view, "c.png");
        click(&ctx, &mut v, b, egui::Modifiers::COMMAND);
        assert_eq!(selected(&v), files[1..2]);
        click(
            &ctx,
            &mut v,
            position(&view, "d.png"),
            egui::Modifiers::SHIFT,
        );
        assert_eq!(selected(&v), files[1..]);
        click(&ctx, &mut v, c, egui::Modifiers::CTRL);
        assert_eq!(selected(&v), [files[1].clone(), files[3].clone()]);
        frame(&ctx, &mut v, key(Key::P, egui::Modifiers::NONE));
        assert_eq!(v.picked_files(), selected(&v));
        frame(&ctx, &mut v, key(Key::Escape, egui::Modifiers::NONE));
        assert!(selected(&v).is_empty());
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut v,
            vec![egui::Event::PointerMoved(b), pointer(b, true)],
        );
        frame(&ctx, &mut v, vec![egui::Event::PointerMoved(c)]);
        frame(&ctx, &mut v, vec![pointer(c, false)]);
        assert_eq!(selected(&v), files[1..3]);
        let grid = v.tools.grid.as_mut().unwrap();
        let updated: Vec<_> = files.iter().rev().cloned().map(Entry::selected).collect();
        grid.update_entries(&v.entries, &updated);
        assert_eq!(grid.paths(&updated), [files[2].clone(), files[1].clone()]);
        grid.query = "b.".into();
        grid.filter(&v.entries);
        assert!(grid.selection.indices.is_empty());
        frame(&ctx, &mut v, key(Key::A, egui::Modifiers::COMMAND));
        assert_eq!(selected(&v), files[1..2]);
        frame(&ctx, &mut v, key(Key::Escape, egui::Modifiers::NONE));
        frame(&ctx, &mut v, key(Key::Escape, egui::Modifiers::NONE));
        assert!(v.tools.grid.is_none());
        assert_eq!(v.picked_files().len(), 2);
    }

    #[test]
    fn context_menu_compares_filtered_photos_in_visible_order() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["one.png", "two.png", "three.png", "four.png"].map(PathBuf::from);
        v.entries = paths.iter().cloned().map(Entry::selected).collect();
        v.accept_paste(&ctx, image::RgbaImage::new(48, 36));
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.matches = Some(vec![3, 1]);
        grid.selection.indices.extend([0, 1]);
        frame(&ctx, &mut v, vec![]);
        let view = frame(&ctx, &mut v, vec![]);
        let pos = position(&view, "two.png");
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut v,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        frame(&ctx, &mut v, vec![]);
        let menu = frame(&ctx, &mut v, vec![]);
        click(
            &ctx,
            &mut v,
            position(&menu, "Compare Selected"),
            egui::Modifiers::NONE,
        );
        assert!(
            matches!(&v.pending_leave,Some(Destination::Pair(a,b)) if a==&paths[3] && b==&paths[1])
        );
        assert!(v.tools.grid.is_some());
    }

    #[test]
    fn action_bar_compares_exactly_the_two_selected_photos() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let files = ["one.png", "two.png", "three.png"].map(|name| {
            let path = dir.path().join(name);
            image::RgbaImage::new(10, 10).save(&path).unwrap();
            path
        });
        v.folder = Some(dir.path().to_owned());
        v.entries = files.iter().cloned().map(Entry::selected).collect();
        v.toggle_grid();
        v.tools
            .grid
            .as_mut()
            .unwrap()
            .selection
            .indices
            .extend([0, 2]);
        for _ in 0..3 {
            frame(&ctx, &mut v, vec![]);
        }
        let out = frame(&ctx, &mut v, vec![]);
        click(
            &ctx,
            &mut v,
            position(&out, tr("Compare")),
            egui::Modifiers::NONE,
        );
        assert!(v.tools.grid.is_none());
        let before = Instant::now();
        while v.loading {
            v.receive(&ctx);
            assert!(before.elapsed() < Duration::from_secs(4));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(v.reference.as_ref().unwrap().name, "one.png");
        assert_eq!(v.file.as_ref(), Some(&files[2]));
    }
    #[test]
    fn folder_changes_preserve_grid_selection_and_cancel_only_rescans_for_a_changed_view() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let files = ["a.png", "photo1.png", "photo2.png", "photo3.png"].map(|name| {
            let path = dir.path().join(name);
            image::RgbaImage::new(8, 8).save(&path).unwrap();
            path
        });
        let incoming = crate::OpenQueue::default();
        incoming.lock().unwrap().push_back(files[0].clone());
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            incoming,
        );
        v.folder = Some(dir.path().to_owned());
        v.entries = crate::work::folder(dir.path()).unwrap();
        v.file = Some(files[0].clone());
        let token = v.folder_request;
        v.toggle_grid();
        let grid = v.tools.grid.as_mut().unwrap();
        grid.query = "photo".into();
        grid.filter(&v.entries);
        grid.cursor = Some(1);
        grid.focus = false;
        grid.selection.changed = false;
        let update = |v: &mut Viewer| {
            v.sender
                .send(super::super::Reply::Folder(
                    token,
                    crate::work::folder(dir.path()),
                ))
                .unwrap();
            v.receive(&ctx);
            let grid = v.tools.grid.as_ref().unwrap();
            let selected = grid.index(grid.cursor.unwrap());
            assert_eq!(v.entries[selected].path, files[2]);
        };
        std::fs::write(dir.path().join("notes.txt"), "unrelated").unwrap();
        update(&mut v);
        assert!(!v.tools.grid.as_ref().unwrap().focus);
        assert!(!v.tools.grid.as_ref().unwrap().selection.changed);
        std::fs::copy(&files[1], dir.path().join("photo0.png")).unwrap();
        update(&mut v);
        assert!(v.tools.grid.as_ref().unwrap().selection.changed);
        assert_eq!(v.tools.grid.as_ref().unwrap().cursor, Some(2));
        frame(&ctx, &mut v, key(Key::Escape, egui::Modifiers::NONE));
        assert!(v.tools.grid.is_none());
        assert_eq!(v.folder_request, token);
        v.toggle_grid();
        v.sort = Sort::Modified;
        v.toggle_grid();
        assert_eq!(v.folder_request, token + 1);
        assert!(v.sort == Sort::Name);
    }

    #[test]
    fn grid_draws_cached_thumbnails_while_upgrading_only_the_ones_that_need_it() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let small = dir.path().join("small.png");
        let large = dir.path().join("large.png");
        v.entries = vec![
            Entry::selected(small.clone()),
            Entry::selected(large.clone()),
        ];
        let textures = [(&small, 32), (&large, 128)].map(|(path, size)| {
            let pixels = image::RgbaImage::new(size, size);
            let texture = super::super::load_texture(&ctx, "cached", &pixels);
            let id = texture.id();
            v.thumbnails.insert(path.clone(), 128, Ok(texture));
            id
        });
        v.toggle_grid();
        let out = frame(&ctx, &mut v, vec![]);
        assert!(v.thumbnails.edge > 128);
        for id in textures {
            assert!(out.shapes.iter().any(|s| s.shape.texture_id() == id));
        }
        assert_eq!(v.thumbnails.pending, [Some(large.clone()), None, None]);
        // A failed upgrade should leave the working thumbnail in place.
        v.thumbnails.insert(
            large.clone(),
            v.thumbnails.edge,
            Err(super::super::Unavailable::Failed),
        );
        assert_eq!(v.thumbnails.texture(&large).unwrap().id(), textures[1]);
        assert!(!v.thumbnails.needs(&large, 200.));
        assert_eq!(v.thumbnails.pixels, 32 * 32 + 128 * 128);
    }

    #[test]
    fn search_and_peek_can_pick_another_file_without_leaving_an_edit() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["a.png", "Café patio.png", "c.png"].map(|name| {
            let path = dir.path().join(name);
            image::RgbaImage::new(44, 60).save(&path).unwrap();
            path
        });
        v.open_input(&ctx, paths.to_vec());
        let start = Instant::now();
        while v.loading {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        v.canvas.angle = 90.;
        let token = v.image_request;
        v.toggle_grid();
        frame(&ctx, &mut v, vec![]);
        frame(&ctx, &mut v, key(Key::F, egui::Modifiers::COMMAND));
        let mut typing = key(Key::P, egui::Modifiers::NONE);
        typing.push(egui::Event::Text("Cafe\u{301} p".into()));
        frame(&ctx, &mut v, typing);
        let grid = v.tools.grid.as_ref().unwrap();
        assert_eq!(grid.matches.as_deref(), Some([1].as_slice()));
        assert!(v.browse.picks.is_empty());
        frame(&ctx, &mut v, key(Key::ArrowDown, egui::Modifiers::NONE));
        frame(&ctx, &mut v, key(Key::Space, egui::Modifiers::NONE));
        assert!(v.tools.grid.as_ref().unwrap().preview.is_some());
        frame(&ctx, &mut v, key(Key::P, egui::Modifiers::NONE));
        assert!(v.browse.picks.contains(&paths[1]));
        let view = frame(&ctx, &mut v, vec![]);
        let pos = view
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == tr("Pick") => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Quick Grid pick control");
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut v,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(!v.browse.picks.contains(&paths[1]));
        assert_eq!(v.file.as_ref(), Some(&paths[0]));
        assert_eq!(token, v.image_request);
        assert!(v.pending_leave.is_none());
        frame(&ctx, &mut v, key(Key::Enter, egui::Modifiers::NONE));
        assert!(matches!(&v.pending_leave,Some(Destination::Grid(p,_)) if p==&paths[1]));
        v.cancel_leaving();
        frame(&ctx, &mut v, key(Key::Escape, egui::Modifiers::NONE));
        assert!(v.tools.grid.is_none());
        assert_eq!(v.canvas.angle, 90.);
        assert_eq!(v.file.as_ref(), Some(&paths[0]));
        assert_eq!(v.entries.len(), 3);
    }
}
