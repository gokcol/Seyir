//! Reusable metadata lives in Seyir. A copy and recent tags last for this
//! window only. Only explicitly named templates are persisted.
use super::*;
use crate::viewer::remember;
use std::{collections::BTreeMap, path::PathBuf};

type Templates = BTreeMap<String, Values>;
const STORE: &str = "metadata-templates.json";
const CLIPBOARD: &str = "copied-metadata";
const RECENT: &str = "recent-keywords";

#[derive(Default)]
pub(super) struct Transfer {
    pane: Pane,
    checked: BTreeSet<Key>,
    templates: Templates,
    name: String,
    error: Option<String>,
    file: Option<PathBuf>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Pane {
    #[default]
    Copy,
    Paste,
    Library,
    Save,
    Load,
    Remove,
}

impl Transfer {
    fn select(&mut self, pane: Pane, values: &Values) {
        self.error = None;
        self.pane = pane;
        self.checked = values
            .keys()
            .copied()
            .filter(|k| {
                // Precise locations and technical fields are opt-in at capture.
                !matches!(pane, Pane::Copy | Pane::Save)
                    || matches!(
                        k,
                        Title
                            | Description
                            | Keywords
                            | Author
                            | Artist
                            | Copyright
                            | City
                            | Country
                    )
            })
            .collect();
    }

    fn read_templates(&self) -> Option<Templates> {
        let path = self.file.as_ref()?;
        if !path.try_exists().ok()? {
            return Some(Templates::new());
        }
        remember::read(path)
    }

    fn library(&mut self, file: Option<PathBuf>) {
        self.name.clear();
        self.pane = Pane::Library;
        self.error = None;
        self.file = file;
        if let Some(templates) = self.read_templates() {
            self.templates = templates;
        } else {
            self.templates.clear();
            self.error = Some(tr("Could not finish processing the files.").into());
        }
    }

    fn store(&mut self, selected: Option<Values>) -> bool {
        let mut next = self.templates.clone();
        let name = self.name.trim();
        if let Some(selection) = selected {
            if name.is_empty() || self.templates.contains_key(name) || selection.is_empty() {
                return false;
            }
            next.insert(name.to_owned(), selection);
        } else {
            next.remove(name);
        }
        // A second window may have edited the library since this popup opened.
        // Never replace a newer or unreadable file with a stale copy.
        let Some(path) = self
            .file
            .as_ref()
            .filter(|_| self.read_templates().as_ref() == Some(&self.templates))
        else {
            self.library(self.file.clone());
            self.error = Some(tr("Could not finish processing the files.").into());
            return false;
        };
        if let Err(e) = remember::write(path, &next) {
            self.error = Some(e.to_string());
            return false;
        }
        self.templates = next;
        self.name.clear();
        self.error = None;
        self.pane = Pane::Library;
        true
    }

    fn list(&mut self, ui: &mut egui::Ui, current: &Values) {
        ui.strong(tr("My templates"));
        if !self.templates.is_empty() {
            let mut picked = None;
            egui::ScrollArea::vertical()
                .id_salt("templates")
                .max_height(146.)
                .show(ui, |ui| {
                    for name in self.templates.keys() {
                        ui.horizontal(|ui| {
                            let remove = ActionButton::new(Glyph::Trash, "Remove").compact(true);
                            let width = ui.available_width()
                                - remove.width(ui)
                                - ui.spacing().item_spacing.x;
                            if ui
                                .add_sized([width, 30.], ActionButton::row(Glyph::Paste, name))
                                .clicked()
                            {
                                picked = Some((name.clone(), Pane::Load));
                            }
                            if ui.add(remove).clicked() {
                                picked = Some((name.clone(), Pane::Remove));
                            }
                        });
                    }
                });
            if let Some((name, pane)) = picked {
                self.name = name;
                self.pane = pane;
                self.checked = self.templates[&self.name].keys().copied().collect();
            }
        }
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        } else if current.is_empty() && self.templates.is_empty() {
            ui.weak(tr("Enter a value before saving a template."));
        }
        ui.separator();
        if ui
            .add_enabled(
                !current.is_empty() && self.error.is_none(),
                ActionButton::new(Glyph::Save, "Save template"),
            )
            .clicked()
        {
            self.select(Pane::Save, current);
        }
    }

    fn fields(&mut self, ui: &mut egui::Ui, values: &Values) -> Option<Values> {
        let (title, action, glyph) = match self.pane {
            Pane::Copy => ("Copy Metadata", "Copy", Glyph::Copy),
            Pane::Paste => ("Paste Metadata", "Apply", Glyph::Paste),
            Pane::Save => ("Save template", "Save", Glyph::Save),
            Pane::Load => ("My templates", "Apply", Glyph::Check),
            _ => return None,
        };
        ui.strong(tr(title));
        if self.pane == Pane::Load {
            ui.add(egui::Label::new(&self.name).truncate());
        }
        if self.pane == Pane::Save {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text(tr("Name"))
                    .char_limit(48)
                    .desired_width(f32::INFINITY),
            );
        }
        let all = self.checked.len() == values.len();
        let mut check = all;
        if ui.checkbox(&mut check, tr("Select all")).changed() {
            self.checked.clear();
            if check {
                self.checked.extend(values.keys().copied());
            }
        }
        ui.separator();
        let max = (ui.ctx().content_rect().height() - 209.).clamp(80., 240.);
        egui::ScrollArea::vertical()
            .id_salt("metadata-selected")
            .max_height(max)
            .show(ui, |ui| {
                for (&key, value) in values {
                    ui.horizontal(|ui| {
                        let mut selected = self.checked.contains(&key);
                        if ui.checkbox(&mut selected, tr(key.label())).changed() {
                            if selected {
                                self.checked.insert(key);
                            } else {
                                self.checked.remove(&key);
                            }
                        }
                        let v = choice(key, value);
                        ui.add(egui::Label::new(egui::RichText::new(&v).small().weak()).truncate())
                            .on_hover_text(v);
                    });
                }
            });
        let duplicate = self.pane == Pane::Save && self.templates.contains_key(self.name.trim());
        let mut error = self.error.as_deref();
        if duplicate {
            error = Some(tr("Choose a different name."));
        } else if self.checked.contains(&Latitude) != self.checked.contains(&Longitude) {
            error = Some(tr(privacy::PAIR));
        } else if let Some(message) = self
            .checked
            .iter()
            .find_map(|k| k.valid(values.get(k)?).err())
        {
            error = Some(tr(message));
        }
        if let Some(err) = error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        let valid = !self.checked.is_empty()
            && error.is_none()
            && (self.pane != Pane::Save || !self.name.trim().is_empty());
        ui.separator();
        let mut choice = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(valid, ActionButton::new(glyph, action).active(true))
                .clicked()
            {
                choice = Some(
                    self.checked
                        .iter()
                        .filter_map(|k| values.get(k).map(|v| (*k, v.clone())))
                        .collect(),
                );
            }
            if matches!(self.pane, Pane::Load | Pane::Save) {
                if ui.add(ActionButton::new(Glyph::Previous, "Back")).clicked() {
                    self.pane = Pane::Library;
                    self.name.clear();
                    self.error = None;
                }
            } else if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                ui.close();
            }
        });
        choice
    }

    fn templates(&mut self, ui: &mut egui::Ui, current: &Values) -> Option<Values> {
        match self.pane {
            Pane::Library => self.list(ui, current),
            Pane::Load => {
                let fields = self.templates[&self.name].clone();
                if let Some(v) = self.fields(ui, &fields) {
                    ui.close();
                    return Some(v);
                }
            }
            Pane::Save => {
                if let Some(v) = self.fields(ui, current) {
                    self.store(Some(v));
                }
            }
            Pane::Remove => {
                ui.strong(tr("Remove"));
                ui.add(egui::Label::new(&self.name).truncate());
                if let Some(err) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.horizontal(|ui| {
                    if ui.add(ActionButton::new(Glyph::Trash, "Remove")).clicked() {
                        self.store(None);
                    }
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        self.pane = Pane::Library;
                        self.name.clear();
                    }
                });
            }
            _ => {}
        }
        None
    }
}

impl Form {
    fn transferable(&self, key: Key, value: &str) -> bool {
        !value.trim().is_empty()
            && (!self.batch || self.selected.contains(&key))
            && (key != Keywords || self.rules.keywords != KeywordMode::Remove)
    }
    fn transfer_values(&self) -> Values {
        self.draft
            .iter()
            .filter(|(k, v)| self.transferable(**k, v))
            .map(|(&k, v)| (k, v.trim().to_owned()))
            .collect()
    }
    fn paste(&mut self, values: Values) {
        if values.contains_key(&Keywords) && self.rules.keywords == KeywordMode::Remove {
            self.set_keyword_mode(KeywordMode::Replace);
        }
        for (k, v) in values {
            self.draft.insert(k, v);
            if self.batch || self.missing.contains(&k) || self.conflicts.contains(&k) {
                self.selected.insert(k);
            }
        }
    }
    pub(super) fn transfer_tools(&mut self, ui: &mut egui::Ui) {
        let can_copy = self.draft.iter().any(|(&k, v)| self.transferable(k, v));
        let can_paste = ui.data(|d| {
            d.get_temp::<std::sync::Arc<Values>>(CLIPBOARD.into())
                .is_some()
        });
        ui.horizontal(|ui| {
            let copy = ActionButton::new(Glyph::Copy, "Copy Metadata");
            let paste = ActionButton::new(Glyph::Paste, "Paste Metadata");
            let templates = ActionButton::new(Glyph::Star(false), "My templates");
            let space = ui.spacing().item_spacing.x;
            let compact = copy.width(ui) + paste.width(ui) + templates.width(ui) + space * 2.
                > ui.available_width();
            let compact_templates = copy.compact(compact).width(ui)
                + paste.compact(compact).width(ui)
                + templates.width(ui)
                + space * 2.
                > ui.available_width();
            let copy = ui.add_enabled(can_copy, copy.compact(compact));
            let paste = ui.add_enabled(can_paste, paste.compact(compact));
            let templates = ui.add(templates.compact(compact_templates));
            let popup = |response: &egui::Response| {
                egui::Popup::from_toggle_button_response(response)
                    .frame(crate::theme::menu_frame(ui.style()))
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            };
            let width = (ui.ctx().content_rect().width() - 48.).clamp(216., 330.);
            popup(&copy).show(|ui| {
                ui.set_width(width);
                let values = self.transfer_values();
                if copy.clicked() {
                    self.transfer.select(Pane::Copy, &values);
                }
                if let Some(fields) = self.transfer.fields(ui, &values) {
                    ui.data_mut(|d| d.insert_temp(CLIPBOARD.into(), std::sync::Arc::new(fields)));
                    ui.close();
                }
            });
            popup(&paste).show(|ui| {
                ui.set_width(width);
                if let Some(values) =
                    ui.data(|d| d.get_temp::<std::sync::Arc<Values>>(CLIPBOARD.into()))
                {
                    if paste.clicked() {
                        self.transfer.select(Pane::Paste, &values);
                    }
                    if let Some(fields) = self.transfer.fields(ui, &values) {
                        self.paste(fields);
                        ui.close();
                    }
                }
            });
            popup(&templates).show(|ui| {
                ui.set_width(width);
                if templates.clicked() {
                    self.transfer.library(crate::path_list::config_path(STORE));
                }
                let values = self.transfer_values();
                if let Some(fields) = self.transfer.templates(ui, &values) {
                    self.paste(fields);
                }
            });
        });
    }

    pub(in crate::viewer::privacy_panel) fn remember_keywords(&self, ctx: &egui::Context) {
        if self.private || self.rules.keywords == KeywordMode::Remove || !self.changed(Keywords) {
            return;
        }
        if let Some(tags) = self.draft.get(&Keywords) {
            ctx.data_mut(|d| {
                let recent = d.get_temp_mut_or_default::<Vec<String>>(RECENT.into());
                for tag in tags
                    .split(',')
                    .rev()
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty() && tag.chars().count() <= 64)
                    .take(24)
                {
                    let key = privacy::keyword_key(tag);
                    recent.retain(|entry| privacy::keyword_key(entry) != key);
                    recent.insert(0, tag.into());
                }
                recent.truncate(24);
            });
        }
    }
}

pub(super) fn suggestions(ui: &mut egui::Ui, current: &mut String) {
    let Some(recent) = ui.data(|d| d.get_temp::<Vec<String>>(RECENT.into())) else {
        return;
    };
    let mut parts = current.split(',').map(str::trim).collect::<Vec<_>>();
    let prefix = privacy::keyword_key(parts.pop().unwrap_or_default());
    let complete = recent.iter().any(|tag| privacy::keyword_key(tag) == prefix);
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        for tag in recent
            .iter()
            .filter(|tag| {
                let key = privacy::keyword_key(tag);
                (complete || key.starts_with(&prefix))
                    && key != prefix
                    && !parts.iter().any(|s| privacy::keyword_key(s) == key)
            })
            .take(3)
        {
            if ui.add(egui::Button::new(tag).small().truncate()).clicked() {
                chosen = Some(tag);
            }
        }
    });
    if let Some(chosen) = chosen {
        if complete {
            parts.push(current.rsplit(',').next().unwrap().trim());
        }
        parts.retain(|s| !s.is_empty());
        parts.push(chosen);
        *current = parts.join(", ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_templates_roundtrip_only_chosen_fields_and_never_overwrite_existing_names() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(STORE);
        let mut form = Form::new(None);
        form.selected
            .extend([City, Author, Copyright, Latitude, Longitude]);
        form.draft = Values::from([
            (City, "İstanbul".into()),
            (Author, "Alex".into()),
            (Copyright, "© 2026".into()),
            (Title, "Hidden".into()),
            (Latitude, "41".into()),
            (Longitude, "29".into()),
        ]);
        let values = form.transfer_values();
        assert!(!values.contains_key(&Title));
        form.transfer.library(Some(file.clone()));
        form.transfer.select(Pane::Save, &values);
        assert_eq!(
            form.transfer.checked,
            BTreeSet::from([Author, Copyright, City])
        );
        let mut saved = values;
        saved.retain(|k, _| form.transfer.checked.contains(k));
        form.transfer.name = "Turkish archive".into();
        assert!(form.transfer.store(Some(saved.clone())));
        form.transfer.name = "Turkish archive".into();
        assert!(
            !form
                .transfer
                .store(Some(Values::from([(Title, "X".into())])))
        );
        let mut fresh = Form::new(None);
        fresh.transfer.library(Some(file.clone()));
        assert_eq!(fresh.transfer.templates["Turkish archive"], saved);
        fresh.paste(saved.clone());
        assert_eq!(fresh.edits(), saved);
        fresh.transfer.name = "Turkish archive".into();
        assert!(fresh.transfer.store(None));
        assert!(remember::read::<Templates>(&file).unwrap().is_empty());
    }

    #[test]
    fn a_stale_template_dialog_cannot_overwrite_new_or_malformed_data() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(STORE);
        let mut pane = Transfer::default();
        let value = Values::from([(Title, "Alps".into())]);
        pane.library(Some(file.clone()));
        pane.name = "Landscape".into();
        let newer = Templates::from([("Travel".into(), value.clone())]);
        remember::write(&file, &newer).unwrap();
        assert!(!pane.store(Some(value)));
        assert_eq!(remember::read::<Templates>(&file).unwrap(), newer);
        pane.name = "Travel".into();
        std::fs::write(&file, b"{bad").unwrap();
        assert!(!pane.store(None));
        assert!(pane.templates.is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), b"{bad");
    }

    #[test]
    fn pasted_keywords_respect_add_mode_but_cannot_turn_into_a_removal() {
        let mut form = Form::new(None);
        let tags = Values::from([(Keywords, "Lake".into())]);
        form.set_keyword_mode(KeywordMode::Add);
        form.paste(tags.clone());
        assert_eq!(form.rules.keywords, KeywordMode::Add);
        assert_eq!(form.edits(), tags);
        form.set_keyword_mode(KeywordMode::Remove);
        form.paste(tags.clone());
        assert_eq!(form.rules.keywords, KeywordMode::Replace);
        assert_eq!(form.edits(), tags);
    }

    #[test]
    fn suggestions_are_deduplicated_and_never_collect_removed_tags_or_private_edits() {
        let ctx = egui::Context::default();
        let mut form = Form::new(None);
        let recent = || {
            ctx.data(|d| d.get_temp::<Vec<String>>(RECENT.into()))
                .unwrap_or_default()
        };
        form.selected.insert(Keywords);
        form.private = true;
        form.draft.insert(Keywords, "Private".into());
        form.remember_keywords(&ctx);
        assert!(recent().is_empty());
        form.private = false;
        form.draft.insert(Keywords, "Lake, Home, LAKE".into());
        form.remember_keywords(&ctx);
        assert_eq!(recent(), ["Lake", "Home"]);
        form.set_keyword_mode(KeywordMode::Remove);
        form.draft.insert(Keywords, "Do not collect".into());
        form.remember_keywords(&ctx);
        assert_eq!(recent(), ["Lake", "Home"]);
    }
}
