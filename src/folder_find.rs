use super::panel_ui::{ActionButton, Glyph};
use super::{Entry, Viewer};
use crate::i18n::tr;
use crate::path_list;
use eframe::egui;
use std::path::{Path, PathBuf};

const FOLDER_LIMIT: usize = 256;

#[derive(Default)]
pub(super) struct Places {
    store: Option<PathBuf>,
    paths: Vec<PathBuf>,
    pending: Vec<PathBuf>,
}

impl Places {
    pub(super) fn load() -> Self {
        let store = path_list::config_path("folder-positions");
        let paths = store
            .as_deref()
            .and_then(|p| path_list::read_paths(p, FOLDER_LIMIT).ok())
            .unwrap_or_default();
        Self {
            store,
            paths,
            ..Default::default()
        }
    }

    pub(super) fn selection(&self, folder: Option<&Path>, entries: &[Entry]) -> Option<PathBuf> {
        let remembered = self.paths.iter().find(|p| {
            p.parent()
                .zip(folder)
                .is_some_and(|(a, b)| crate::work::same_path(a, b))
        });
        entries
            .iter()
            .find(|e| {
                !e.directory
                    && !e.online_only
                    && remembered.is_some_and(|p| crate::work::same_path(p, &e.path))
            })
            .or_else(|| entries.iter().find(|e| !e.directory && !e.online_only))
            .map(|e| e.path.clone())
    }

    pub(super) fn record(&mut self, path: &Path) {
        if !path.is_absolute() || self.paths.first().is_some_and(|p| p == path) {
            return;
        }
        for paths in [&mut self.paths, &mut self.pending] {
            paths.retain(|p| p.parent() != path.parent());
            paths.insert(0, path.to_owned());
            paths.truncate(FOLDER_LIMIT);
        }
    }
    pub(super) fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        self.update(|paths| {
            paths.retain(|p| !pending.iter().any(|q| p.parent() == q.parent()));
            paths.splice(0..0, pending.iter().cloned());
            paths.truncate(FOLDER_LIMIT);
        });
    }

    pub(super) fn forget_group(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) {
        self.flush();
        self.update(|paths| paths.retain(|p| !changes.contains_key(p)));
    }

    pub(super) fn forget(&mut self, path: &Path) {
        self.flush();
        self.update(|paths| paths.retain(|p| p != path));
    }

    fn update(&mut self, edit: impl Fn(&mut Vec<PathBuf>)) {
        if let Some(store) = &self.store {
            match path_list::update(store, FOLDER_LIMIT, &edit) {
                Ok(paths) => {
                    self.paths = paths;
                    return;
                }
                Err(error) => eprintln!("Could not save folder position: {error}"),
            }
        }
        edit(&mut self.paths);
    }
}

#[derive(Default)]
pub(super) struct Find {
    query: String,
    results: Option<Vec<usize>>,
    selected: usize,
    focused: bool,
}

impl Find {
    pub(super) fn invalidate(&mut self) {
        self.results = None;
    }
}
impl Viewer {
    pub(super) fn can_find_in_folder(&self) -> bool {
        self.folder.is_some() && self.slideshow.is_none()
    }

    pub(super) fn start_folder_find(&mut self) {
        self.folder_find = Some(Find::default());
    }

    pub(super) fn show_folder_find(&mut self, ctx: &egui::Context) {
        let Some(find) = &mut self.folder_find else {
            return;
        };
        let mut chosen = None;
        let modal = egui::Modal::new("folder-find".into())
            .frame(crate::theme::floating(ctx).inner_margin(egui::Margin::same(14)))
            .show(ctx, |ui| {
                ui.set_width(340.);
                crate::viewer::panel_ui::dialog_heading(ui, tr("Find in This Folder"));
                let field_id = ui.make_persistent_id("filename");
                if !find.focused && ui.is_enabled() && !ui.is_sizing_pass() {
                    ui.memory_mut(|m| m.request_focus(field_id));
                    find.focused = true;
                }
                let field_focused = ui.memory(|m| m.has_focus(field_id));
                let key =
                    |k| field_focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
                let up = key(egui::Key::ArrowUp);
                let down = key(egui::Key::ArrowDown);
                let enter = key(egui::Key::Enter);
                if up || down {
                    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                }
                let field = ui.add(
                    egui::TextEdit::singleline(&mut find.query)
                        .id(field_id)
                        .hint_text(tr("Search filenames…"))
                        .desired_width(f32::INFINITY),
                );
                if field.changed() {
                    find.selected = 0;
                    find.invalidate();
                }
                let matches = find.results.get_or_insert_with(|| {
                    use unicode_normalization::UnicodeNormalization;
                    let query = find.query.trim().nfc().collect::<String>().to_lowercase();
                    self.entries
                        .iter()
                        .enumerate()
                        .filter_map(|(i, e)| {
                            (!e.directory && crate::work::name_matches(&e.name, &query))
                                .then_some(i)
                        })
                        .collect()
                });
                if up {
                    find.selected = find.selected.saturating_sub(1);
                }
                if down {
                    find.selected += 1;
                }
                find.selected = find.selected.min(matches.len().saturating_sub(1));
                if matches.is_empty() {
                    ui.weak(tr("No matching images"));
                } else {
                    if enter {
                        chosen = Some(self.entries[matches[find.selected]].path.clone());
                    }
                    let height = 30.;
                    let scroll = crate::gallery::vertical_list(
                        ui,
                        "folder-find-results",
                        (field.changed() || up || down).then_some(find.selected),
                        height,
                        ui.spacing().item_spacing.y,
                        ui.available_height().min(240.),
                    );
                    scroll.show_rows(ui, height, matches.len(), |ui, rows| {
                        for i in rows {
                            let entry = &self.entries[matches[i]];
                            if ui
                                .add(
                                    ActionButton::row(Glyph::Image, &entry.name)
                                        .active(i == find.selected),
                                )
                                .on_hover_text(&entry.name)
                                .clicked()
                            {
                                chosen = Some(entry.path.clone());
                            }
                        }
                    });
                }
                if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                    ui.close();
                }
            });
        if chosen.is_some() || modal.should_close() {
            self.folder_find = None;
        }
        if let Some(path) = chosen {
            self.browse_image(path);
            self.focus_folder_file = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenQueue, work};
    use std::fs;

    #[test]
    fn arrow_keys_scroll_only_when_the_selected_result_leaves_the_view() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        viewer.entries = (0..10_000)
            .map(|i| work::Entry::selected(format!("pic{i:02}.png").into()))
            .collect();
        viewer.start_folder_find();
        let mut frame = |down: bool| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1120., 760.),
                )),
                ..Default::default()
            };
            if down {
                input
                    .events
                    .extend([true, false].map(|pressed| egui::Event::Key {
                        key: egui::Key::ArrowDown,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }));
            }
            let out = ctx.run(input, |ctx| viewer.show_folder_find(ctx));
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "pic05.png" => Some(t.pos.y),
                _ => None,
            })
        };
        frame(false);
        frame(false);
        let start = frame(false).unwrap();
        for _ in 0..5 {
            assert_eq!(frame(true), Some(start));
        }
        for _ in 0..3 {
            frame(true);
        }
        assert!(frame(false).unwrap() < start);
        let find = viewer.folder_find.as_ref().unwrap();
        assert_eq!(find.selected, 8);
        assert_eq!(find.results.as_ref().unwrap().len(), 10_000);
        viewer.entries.truncate(3);
        viewer.folder_find.as_mut().unwrap().invalidate();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            viewer.show_folder_find(ctx)
        });
        let find = viewer.folder_find.as_ref().unwrap();
        assert_eq!(find.selected, 2);
        assert_eq!(find.results.as_ref().unwrap().len(), 3);
    }

    #[test]
    fn positions_survive_reopening_and_fall_back_when_missing() {
        let temp = tempfile::tempdir().unwrap();
        let other = temp.path().join("other");
        fs::create_dir(&other).unwrap();
        let first = temp.path().join("1.png");
        let last = temp.path().join("2.png");
        for file in [&first, &last] {
            fs::write(file, []).unwrap();
        }
        let store = temp.path().join("positions");
        let mut places = Places {
            store: Some(store.clone()),
            ..Default::default()
        };
        places.record(&first);
        places.record(&last);
        places.record(&other.join("elsewhere.jpg"));
        places.flush();
        let saved = Places {
            pending: Vec::new(),
            paths: path_list::read_paths(&store, FOLDER_LIMIT).unwrap(),
            store: Some(store),
        };
        let entries = work::folder(temp.path()).unwrap();
        assert_eq!(saved.paths.len(), 2);
        assert_eq!(
            saved.selection(Some(temp.path()), &entries),
            Some(last.clone())
        );
        fs::remove_file(last).unwrap();
        assert_eq!(
            saved.selection(Some(temp.path()), &work::folder(temp.path()).unwrap()),
            Some(first)
        );
    }

    #[test]
    fn find_shortcut_opens_match_then_arrows_use_full_folder() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let temp = tempfile::tempdir().unwrap();
        for name in ["a-holiday.png", "b-HOLIDAY.jpg", "c.png"] {
            fs::write(temp.path().join(name), []).unwrap();
        }
        viewer.folder = Some(temp.path().to_owned());
        viewer.entries = work::folder(temp.path()).unwrap();
        work::sort_entries(&mut viewer.entries, work::Sort::Name);
        let frame = |v: &mut Viewer, events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    v.shortcuts(ctx);
                    v.show_folder_find(ctx);
                },
            );
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        frame(
            &mut viewer,
            vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
        );
        assert!(viewer.folder_find.is_some());
        frame(&mut viewer, vec![egui::Event::Text("holiday".into())]);
        assert_eq!(viewer.folder_find.as_ref().unwrap().query, "holiday");
        frame(
            &mut viewer,
            vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        );
        frame(
            &mut viewer,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(viewer.folder_find.is_none());
        assert_eq!(viewer.file, Some(temp.path().join("b-HOLIDAY.jpg")));
        assert_eq!(viewer.neighbor(true), Some(temp.path().join("c.png")));
    }
}
