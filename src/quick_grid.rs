//! Temporary gallery. Cancel restores the original folder scope, sort and view.
#[path = "grid_preview.rs"]
mod preview;
use super::{Destination, Entry, TransitionStyle, Viewer, browse::Scope, view_tools::tapped};
use crate::{gallery, i18n::tr, work::Sort};
use eframe::egui::{self, Key, Rect};
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

pub(super) struct Grid {
    scope: Scope,
    sort: Sort,
    pub(super) scale: f32,
    focus: bool,
    cursor: Option<usize>,
    query: String,
    matches: Option<Vec<usize>>,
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
                .filter_map(|(i, e)| e.name.to_lowercase().contains(&query).then_some(i))
                .collect()
        });
        self.cursor = None;
        self.focus = true;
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
                .char_limit(256),
        );
        let clear = escape
            || (!self.query.is_empty()
                && ui.small_button("×").on_hover_text(tr("Reset")).clicked());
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
    pub(super) fn toggle_grid(&mut self) {
        if let Some(grid) = self.tools.grid.take() {
            self.sort = grid.sort;
            self.browse.scope = grid.scope;
            self.refresh_folder();
            return;
        }
        self.end_review();
        self.tools.grid = Some(Grid {
            scope: self.browse.scope.clone(),
            sort: self.sort,
            scale: (self.thumbnail_size.scale() * 1.35).clamp(1., 2.3),
            focus: true,
            cursor: None,
            query: String::new(),
            matches: None,
            preview: None,
            error: None,
        });
    }
    pub(super) fn select_grid(&mut self, path: PathBuf, rect: Rect) {
        self.tools.grid = None;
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
        let mut missing = Vec::new();
        let enabled =
            !self.image_dialog_open() && !self.settings_open && !egui::Popup::is_any_open(ctx);
        let mut editing = false;
        let mut enter = false;
        let mut peek = false;
        let current = self.current_index().and_then(|i| i.checked_sub(start));
        let mut refresh = false;
        egui::CentralPanel::default()
            .frame(crate::theme::bar(ctx, 16))
            .show(ctx, |ui| {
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
                                ui.selectable_value(&mut self.sort, Sort::Taken, tr("Date taken"));
                            });
                    }
                    refresh = before != self.sort;
                    if ui.button(tr("Filter")).clicked() {
                        filter = true;
                    }
                    if ui
                        .selectable_label(self.browse.scope.filter.picks, tr("Picks"))
                        .clicked()
                    {
                        self.browse.scope.filter.picks ^= true;
                        refresh = true;
                    }
                    if self.browse.scope.active() && ui.small_button(tr("Show All")).clicked() {
                        self.browse.scope = Scope::default();
                        refresh = true;
                    }
                    if ui
                        .add(egui::Slider::new(&mut grid.scale, 0.9..=2.5).show_value(false))
                        .on_hover_text(tr("Thumbnail size"))
                        .changed()
                    {
                        grid.focus = true;
                    }
                    close = ui.button(format!("{}  ·  Esc", tr("Close"))).clicked();
                });
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    (editing, enter) = grid.search(ui, entries, enabled);
                    ui.separator();
                    ui.weak(format!("P  ·  {}", tr("Pick")));
                    peek = ui
                        .button(format!("{}  ·  {}", tr("Space"), tr("Hold to preview")))
                        .is_pointer_button_down_on();
                    if let Some(error) = &grid.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
                ui.add_space(4.);
                ui.separator();
                ui.add_space(6.);
                let count = grid.matches.as_ref().map_or(entries.len(), Vec::len);
                if count == 0 {
                    ui.weak(tr("No matching images"));
                    return;
                }
                let current = current.and_then(|i| match &grid.matches {
                    Some(m) => m.binary_search(&i).ok(),
                    None => Some(i),
                });
                let mut index = grid.cursor.or(current).unwrap_or_default().min(count - 1);
                let can_key = enabled && !editing && !filter && !egui::Popup::is_any_open(ctx);
                peek = enabled
                    && (peek
                        || (can_key
                            && ui.input(|i| {
                                i.focused && i.key_down(Key::Space) && i.modifiers.is_none()
                            })));
                if can_key {
                    let cols = gallery::columns(ui, grid.scale);
                    let new = if tapped(ctx, Key::ArrowRight) {
                        index + 1
                    } else if tapped(ctx, Key::ArrowDown) {
                        index + cols
                    } else if tapped(ctx, Key::ArrowLeft) {
                        index.saturating_sub(1)
                    } else if tapped(ctx, Key::ArrowUp) {
                        index.saturating_sub(cols)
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
                let out = gallery::sheet(
                    ui,
                    gallery::Sheet {
                        entries,
                        indices: grid.matches.as_deref(),
                        quick: true,
                    },
                    Some(file),
                    &self.thumbnails.images,
                    gallery::Marks {
                        picks: &self.browse.picks,
                        rejected: &self.tools.review.rejects,
                    },
                    std::mem::take(&mut grid.focus).then_some(index),
                    grid.scale,
                );
                if can_key && tapped(ctx, Key::P) {
                    pick = Some((file.clone(), index));
                } else if enter || (can_key && tapped(ctx, Key::Enter)) {
                    choice = Some((file.clone(), out.origin.unwrap_or(area)));
                } else if !peek {
                    pick = out.toggle_pick;
                    if let Some((path, false)) = out.selected {
                        choice = Some((path, out.origin.unwrap_or(area)))
                    }
                }
                if peek {
                    let cached = self.thumbnails.images.get(file).and_then(Option::as_ref);
                    grid.preview
                        .get_or_insert_with(|| preview::Preview::new(ctx))
                        .show(ui, area, file, cached);
                }
                missing = out.missing;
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
                    self.tools.review.rejects.remove(&path);
                    self.update_pick_state();
                    grid.cursor = Some(index);
                    if self.browse.scope.filter.picks {
                        refresh = true;
                    }
                }
                Err(e) => grid.error = Some(e.to_string()),
            }
        }
        self.tools.grid = Some(grid);
        if close {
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
    pub(super) fn reset_grid_cursor(&mut self) {
        if let Some(grid) = self.tools.grid.as_mut() {
            let start = self.entries.partition_point(|e| e.directory);
            grid.filter(&self.entries[start..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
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
    fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 520.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            if ctx.current_pass_index() == 0 {
                v.shortcuts(ctx)
            }
            v.workspace(ctx)
        });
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
        v.open_paths(paths.to_vec());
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
