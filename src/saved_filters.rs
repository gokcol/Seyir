//! Named search conditions. Never store the current folder, file selection or results.
use super::{ActionButton, Filter, Glyph, Path, PathBuf, egui, path_list, tr};
use crate::viewer::remember;
use std::{collections::BTreeMap, fs, io};

pub(super) mod date {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(date: &NaiveDate, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(date)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDate, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

type Rules = BTreeMap<String, Filter>;
#[derive(Default)]
pub(super) struct Library {
    path: Option<PathBuf>,
    entries: Rules,
    name: Option<String>,
    remove: Option<String>,
    error: Option<String>,
}

fn read(path: &Path) -> io::Result<Rules> {
    if !path.try_exists()? {
        return Ok(Rules::new());
    }
    remember::read(path).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

impl Library {
    pub(super) fn load(private: bool) -> Self {
        if private {
            return Self::default();
        }
        Self::open(path_list::config_path("saved-filters.json"))
    }

    fn open(path: Option<PathBuf>) -> Self {
        let mut library = Self {
            path,
            ..Default::default()
        };
        if let Some(file) = &library.path {
            match read(file) {
                Ok(data) => library.entries = data,
                Err(err) => library.error = Some(err.to_string()),
            }
        }
        library
    }

    fn change(&mut self, name: &str, filter: Option<&Filter>) -> io::Result<()> {
        let name = name.trim();
        if name.is_empty() || filter.is_some_and(|f| *f == Filter::default()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = self.path.as_ref().ok_or(io::ErrorKind::PermissionDenied)?;
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock.try_lock().map_err(io::Error::from)?;
        // Multiple Seyir windows can edit the same library. Merge unrelated
        // additions, but never overwrite a rule changed in another window.
        let mut next = read(path)?;
        if self.entries.get(name) != next.get(name) {
            self.entries = next;
            return Err(io::Error::other(tr("Saved filters changed. Try again.")));
        }
        if let Some(filter) = filter {
            next.insert(name.to_owned(), filter.clone());
        } else {
            next.remove(name);
        }
        remember::write(path, &next)?;
        self.entries = next;
        self.error = None;
        self.name = None;
        self.remove = None;
        Ok(())
    }

    fn menu(&mut self, ui: &mut egui::Ui, draft: &mut Filter) {
        let selected = self.entries.iter().find(|(_, rule)| *rule == draft);
        let title = selected.map_or(tr("Saved filters"), |(name, _)| name.as_str());
        let button = ui.add_enabled(
            !self.entries.is_empty(),
            ActionButton::row(Glyph::Filter, title)
                .active(selected.is_some())
                .dropdown(),
        );
        let mut delete = None;
        let popup = egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(crate::theme::floating(ui.ctx()).inner_margin(7))
            .show(|ui| {
                ui.set_width(button.rect.width().max(248.));
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() * 0.48).min(285.))
                    .show(ui, |ui| {
                        for (key, rule) in &self.entries {
                            ui.push_id(key, |ui| {
                                ui.horizontal(|ui| {
                                    let removing = self.remove.as_ref() == Some(key);
                                    let remove = ActionButton::new(Glyph::Trash, "Remove")
                                        .compact(!removing);
                                    let cancel =
                                        ActionButton::new(Glyph::Close, "Cancel").compact(true);
                                    let gap = ui.spacing().item_spacing.x;
                                    let room = ui.available_width()
                                        - remove.width(ui)
                                        - gap
                                        - if removing { cancel.width(ui) + gap } else { 0. };
                                    ui.allocate_ui(egui::vec2(room.max(60.), 0.), |ui| {
                                        if ui
                                            .add(
                                                ActionButton::row(Glyph::Filter, key)
                                                    .active(draft == rule),
                                            )
                                            .clicked()
                                        {
                                            *draft = rule.clone();
                                            ui.close();
                                        }
                                    });
                                    if ui.add(remove).clicked() {
                                        if removing {
                                            delete = Some(key.clone());
                                            ui.close();
                                        } else {
                                            self.remove = Some(key.clone());
                                        }
                                    }
                                    if removing && ui.add(cancel).clicked() {
                                        self.remove = None;
                                    }
                                });
                            });
                        }
                    });
            });
        if popup.is_none() {
            self.remove = None;
        }
        if let Some(key) = delete
            && let Err(e) = self.change(&key, None)
        {
            self.error = Some(e.to_string());
        }
    }

    /// Return whether Enter belongs to the library rather than Apply.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, draft: &mut Filter) -> bool {
        let naming = self.name.is_some();
        let mut save = None;
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let active = *draft != Filter::default();
            if let Some(name) = &mut self.name {
                let save_button = ActionButton::new(Glyph::Save, "Save");
                let replace_button = ActionButton::new(Glyph::Save, "Replace");
                let button_width = save_button.width(ui).max(replace_button.width(ui));
                let cancel = ActionButton::new(Glyph::Close, "Cancel").compact(true);
                let field = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(ui.make_persistent_id("filter-name"))
                        .char_limit(64)
                        .hint_text(tr("Name"))
                        .desired_width(
                            (ui.available_width()
                                - button_width
                                - cancel.width(ui)
                                - 2. * gap
                                - 12.)
                                .max(80.),
                        ),
                );
                // Check the text after handling input. A paste and Enter can
                // arrive in one frame and must never replace an existing rule.
                let replace = self.entries.contains_key(name.trim());
                let ok = if replace { replace_button } else { save_button }.active(true);
                let valid = active && !name.trim().is_empty();
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.add_enabled(valid, ok).clicked() || (valid && enter && !replace) {
                    save = Some(name.clone());
                }
                if ui.add(cancel).clicked() {
                    self.name = None;
                }
            } else {
                let save = ActionButton::new(Glyph::Save, "Save filter…")
                    .compact(!self.entries.is_empty());
                if !self.entries.is_empty() {
                    ui.allocate_ui(
                        egui::vec2(ui.available_width() - save.width(ui) - gap, 0.),
                        |ui| {
                            self.menu(ui, draft);
                        },
                    );
                }
                if ui.add_enabled(active, save).clicked() {
                    self.name = Some(String::new());
                    let id = ui.make_persistent_id("filter-name");
                    ui.memory_mut(|m| m.request_focus(id));
                }
            }
        });
        if let Some(name) = save
            && let Err(err) = self.change(&name, Some(draft))
        {
            self.error = Some(err.to_string());
        }
        if let Some(message) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        naming || self.name.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Entry, MatchPhoto, Scope, Shape, Viewer, work};
    use super::*;
    use egui::{Event, Modifiers, Pos2, Rect, vec2};

    #[test]
    fn named_filters_preserve_the_rules_and_merge_other_windows_without_sharing_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("filters.json");
        let open = || Library::open(Some(path.clone()));
        let mut first = open();
        let mut other = open();
        let mut rule = Filter {
            name: "Family".into(),
            ext: "jpg".into(),
            picks: true,
            gps: true,
            offline: true,
            keywords: "Ankara, Portraits".into(),
            year: "2025".into(),
            edited: true,
            min_mp: 2,
            min_kb: 64,
            shape: Shape::Portrait,
            camera: "x20".into(),
            ..Default::default()
        };
        for exact in [
            MatchPhoto::day("2025-03-01").unwrap(),
            MatchPhoto::Dimensions([4000, 3000]),
            MatchPhoto::Camera("Camera model".into(), "X20".into()),
        ] {
            rule.exact = Some(exact);
            first.change(" Photos ", Some(&rule)).unwrap();
            assert!(open().entries["Photos"] == rule);
        }
        other.change("Places", Some(&rule)).unwrap();
        assert_eq!(open().entries.len(), 2);
        assert!(open().change(" ", Some(&rule)).is_err());
        assert!(first.change("Places", None).is_err());
        first.change("Photos", None).unwrap();
        assert!(open().entries["Places"] == rule);
        let bytes = fs::read(&path).unwrap();
        assert!(Library::load(true).change("Private", Some(&rule)).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::write(&path, b"{").unwrap();
        assert!(first.change("Places", None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
    }

    #[test]
    fn saved_undated_filter_matches_different_folders_without_confusing_cloud_or_modified_dates() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("filters.json");
        let mut saved = Library::open(Some(path.clone()));
        let filter = Filter {
            undated: true,
            ..Default::default()
        };
        saved.change("Scans", Some(&filter)).unwrap();
        let filter = Library::open(Some(path)).entries.remove("Scans").unwrap();
        let mut online = Entry::selected("remote.png".into());
        online.online_only = true;
        let mut sample = vec![online];
        filter.retain(&mut sample, &Default::default(), || false);
        assert!(sample.is_empty());
        for name in ["first", "second"] {
            let root = tmp.path().join(name);
            fs::create_dir_all(&root).unwrap();
            let scan = root.join(format!("{name}.png"));
            let photo = root.join("camera.png");
            let pixels = image::RgbaImage::new(20, 10);
            pixels.save(&scan).unwrap();
            pixels.save(&photo).unwrap();
            let before = crate::metadata::read(&photo).unwrap();
            crate::metadata::write(
                &photo,
                &before,
                &crate::metadata::EditableMetadata {
                    taken: "2025-03-01 11:32:41".into(),
                    ..Default::default()
                },
            )
            .unwrap();
            let scope = Scope {
                filter: filter.clone(),
                ..Default::default()
            };
            for order in [work::Sort::Name, work::Sort::Modified, work::Sort::Taken] {
                let found = scope
                    .scan(&root, order, &Default::default(), false, || false)
                    .unwrap();
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].path, scan);
            }
        }
    }

    #[test]
    fn filter_dialog_saves_loads_and_deletes_without_enter_applying_or_exposing_private_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("filters.json");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        crate::i18n::Language::English.activate();
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 420.))),
                    events,
                    ..Default::default()
                },
                |ctx| v.show_filter(ctx),
            )
        };
        let settled = |v: &mut Viewer| {
            for _ in 0..3 {
                frame(v, vec![]);
            }
            frame(v, vec![])
        };
        let click = |v: &mut Viewer, label| {
            let out = settled(v);
            let pos = crate::crop::command_position(&out, label)
                .unwrap_or_else(|| panic!("Missing {label}"));
            frame(v, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    v,
                    vec![Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        v.start_filter();
        v.browse.saved = Library::open(Some(store.clone()));
        v.browse.draft.as_mut().unwrap().gps = true;
        click(&mut v, "Save filter…");
        settled(&mut v);
        frame(&mut v, vec![Event::Text("Locations".into())]);
        frame(
            &mut v,
            [true, false]
                .map(|pressed| Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into(),
        );
        assert!(v.browse.draft.is_some());
        assert!(v.browse.saved.entries["Locations"].gps);
        v.browse.draft = Some(Filter::default());
        click(&mut v, "Saved filters");
        click(&mut v, "Locations");
        assert!(v.browse.draft.as_ref().unwrap().gps);
        click(&mut v, "Locations");
        click(&mut v, "Remove");
        assert!(read(&store).unwrap().contains_key("Locations"));
        click(&mut v, "Remove");
        assert!(read(&store).unwrap().is_empty());
        v.browse.private = true;
        v.start_filter();
        let out = settled(&mut v);
        for key in ["Saved filters", "Save filter…"] {
            assert!(crate::crop::command_position(&out, key).is_none());
        }
    }
}
