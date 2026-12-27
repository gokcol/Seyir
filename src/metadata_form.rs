//! One draft across all three views, including checked batch fields.
use super::{ActionButton, Glyph, ImageMetadata, egui, panel_ui, privacy, tr};
use crate::metadata::fields::{
    Key::{self, *},
    Values,
};
use privacy::KeywordMode;
use std::collections::BTreeSet;

#[path = "metadata_form_calendar.rs"]
mod calendar;
#[path = "metadata_form_tools.rs"]
mod tools;

#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub(super) enum View {
    #[default]
    Simple,
    Basic,
    Advanced,
}

const EVERYDAY: &[Key] = &[Title, Taken, Description, Keywords];
const CREDITS: &[Key] = &[Rating, Author, Copyright, Artist, Comment];
const GROUPS: &[(&str, &[Key])] = &[
    (
        "Camera & lens",
        &[
            Make, Model, Lens, Iso, Aperture, Exposure, Focal, Flash, Balance,
        ],
    ),
    ("Location", &[City, Country, Latitude, Longitude, Altitude]),
    (
        "Image",
        &[
            Taken,
            Digitized,
            Modified,
            Software,
            Resolution,
            Orientation,
        ],
    ),
    (
        "Metadata",
        &[
            Title,
            Description,
            Keywords,
            Rating,
            Author,
            Copyright,
            Artist,
            Comment,
        ],
    ),
];

#[derive(Default)]
pub(super) struct Form {
    pub view: View,
    group: usize,
    original: Values,
    pub draft: Values,
    pub selected: BTreeSet<Key>,
    conflicts: BTreeSet<Key>,
    missing: BTreeSet<Key>,
    batch: bool,
    pub rules: privacy::Rules,
    pub private: bool,
    replace_buffer: String,
    calendar: Option<calendar::Calendar>,
    transfer: tools::Transfer,
}

impl Form {
    pub fn new(info: Option<&ImageMetadata>) -> Self {
        let mut original = Values::new();
        let mut conflicts = BTreeSet::new();
        let mut missing = BTreeSet::new();
        if let Some(info) = info {
            let jpeg =
                info.format.eq_ignore_ascii_case("jpeg") || info.format.eq_ignore_ascii_case("jpg");
            for &key in Key::ALL {
                if let Some(value) = info.sources.preferred(key) {
                    original.insert(key, value.to_owned());
                    if info.sources.missing_copy(key, jpeg) {
                        missing.insert(key);
                    }
                    if info
                        .sources
                        .entries()
                        .iter()
                        .any(|(_, map)| map.get(&key).is_some_and(|v| v != value))
                    {
                        conflicts.insert(key);
                    }
                }
            }
            if let Some(data) = &info.editable {
                for (key, value) in [Title, Description, Author, Copyright, Keywords, Taken]
                    .into_iter()
                    .zip(data.values())
                {
                    if !value.is_empty() {
                        original.entry(key).or_insert_with(|| value.into());
                    }
                }
            }
        }
        Self {
            draft: original.clone(),
            original,
            conflicts,
            missing,
            batch: info.is_none(),
            ..Default::default()
        }
    }

    fn changed(&self, key: Key) -> bool {
        if key == Keywords && self.rules.keywords != KeywordMode::Replace {
            return (!self.batch || self.selected.contains(&key))
                && self.draft.get(&key).is_some_and(|v| !v.trim().is_empty());
        }
        self.selected.contains(&key)
            || (!self.batch
                && self.draft.get(&key).map_or("", String::as_str)
                    != self.original.get(&key).map_or("", String::as_str))
    }
    pub fn edits(&self) -> Values {
        Key::ALL
            .iter()
            .copied()
            .filter(|&k| self.changed(k))
            .filter_map(|k| {
                let s = self.draft.get(&k).map_or("", String::as_str).trim();
                (!self.rules.missing_only || !s.is_empty()).then(|| (k, s.to_owned()))
            })
            .collect()
    }

    fn set_keyword_mode(&mut self, next: KeywordMode) {
        if (next == KeywordMode::Replace) != (self.rules.keywords == KeywordMode::Replace) {
            std::mem::swap(
                self.draft.entry(Keywords).or_default(),
                &mut self.replace_buffer,
            );
            if !self.batch {
                self.selected.remove(&Keywords);
            }
        }
        self.rules.keywords = next;
    }

    pub fn rule_summary(&self, ui: &mut egui::Ui) {
        if self.rules.missing_only {
            ui.small(tr("Fill missing fields only"));
        }
        if self.rules.keywords != KeywordMode::Replace && self.changed(Keywords) {
            let op = if self.rules.keywords == KeywordMode::Add {
                "+"
            } else {
                "−"
            };
            ui.small(format!("{op} {}", tr("Keywords")));
        }
    }

    pub fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.columns(3, |cols| {
            for (col, (view, label, icon)) in cols.iter_mut().zip([
                (View::Simple, "Simple", Glyph::Text),
                (View::Basic, "Basic", Glyph::List),
                (View::Advanced, "Advanced", Glyph::Filter),
            ]) {
                if panel_ui::dialog_tab(col, icon, label, self.view == view).clicked() {
                    self.view = view;
                }
            }
        });
        if self.view == View::Advanced {
            ui.horizontal_wrapped(|ui| {
                for (i, (title, keys)) in GROUPS.iter().enumerate() {
                    let dirty = keys.iter().any(|k| self.changed(*k));
                    let title = if dirty {
                        format!("{} •", tr(title))
                    } else {
                        tr(title).to_owned()
                    };
                    ui.selectable_value(&mut self.group, i, title);
                }
            });
        }
    }

    pub fn body(&mut self, ui: &mut egui::Ui) {
        if !self.private {
            self.transfer_tools(ui);
        }
        if self.batch {
            ui.checkbox(&mut self.rules.missing_only, tr("Fill missing fields only"));
            if self.rules.missing_only {
                if self.rules.keywords == KeywordMode::Remove {
                    self.set_keyword_mode(KeywordMode::Replace);
                }
            } else {
                crate::i18n::paragraph(
                    ui,
                    "Select fields to change. Leave a selected field blank to clear it.",
                    true,
                );
            }
        }
        if !self.batch && !self.conflicts.is_empty() {
            crate::i18n::paragraph(ui, "Some fields differ across metadata formats.", true);
        }
        let keys = match self.view {
            View::Simple | View::Basic => EVERYDAY,
            View::Advanced => GROUPS[self.group].1,
        };
        self.rows(ui, keys);
        if self.view == View::Basic {
            ui.add_space(4.);
            ui.separator();
            self.rows(ui, CREDITS);
            ui.separator();
            self.rows(ui, &[City, Country]);
        }
    }

    fn rows(&mut self, ui: &mut egui::Ui, keys: &[Key]) {
        for &key in keys {
            ui.push_id(key, |ui| {
                let dirty = self.changed(key);
                let label = match key {
                    Keywords => tr("Keywords (comma separated)").to_owned(),
                    Description => format!("{} / {}", tr("Description"), tr("Caption")),
                    Author => format!("{} / {}", tr("Author"), tr("Photographer")),
                    _ => tr(key.label()).to_owned(),
                };
                let mut checked = self.selected.contains(&key);
                let mut reset = false;
                let mut clear = false;
                let title = ui
                    .horizontal_wrapped(|ui| {
                        let mut text = egui::RichText::new(label).size(12.5).strong();
                        if dirty {
                            text = text.color(ui.visuals().selection.stroke.color);
                        }
                        let title = if self.batch {
                            ui.checkbox(&mut checked, text)
                        } else {
                            ui.label(text)
                        };
                        if !self.batch
                            && (key != Keywords || self.rules.keywords == KeywordMode::Replace)
                            && self.draft.get(&key) == self.original.get(&key)
                            && (self.conflicts.contains(&key)
                                || (self.view == View::Advanced && self.missing.contains(&key)))
                        {
                            ui.checkbox(&mut checked, tr("Sync"))
                                .on_hover_text(tr("Apply this value to matching fields"));
                        }
                        if !self.batch || checked {
                            if let Some(unit) = unit(key) {
                                ui.weak(unit);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.draft.get(&key).is_some_and(|s| !s.is_empty()) {
                                        clear = ui
                                            .add(
                                                ActionButton::new(Glyph::Close, "Clear field")
                                                    .compact(true),
                                            )
                                            .clicked();
                                    }
                                    if dirty {
                                        reset = ui
                                            .add(
                                                ActionButton::new(Glyph::Undo, "Reset")
                                                    .compact(true),
                                            )
                                            .clicked();
                                    }
                                },
                            );
                        }
                        title
                    })
                    .inner;
                if reset {
                    checked = false;
                    if key == Keywords {
                        self.set_keyword_mode(KeywordMode::Replace);
                        self.replace_buffer.clear();
                    }
                    self.draft
                        .insert(key, self.original.get(&key).cloned().unwrap_or_default());
                } else if clear {
                    self.draft.insert(key, String::new());
                }
                if checked {
                    self.selected.insert(key);
                } else {
                    self.selected.remove(&key);
                }
                if self.batch && !checked {
                    return;
                }
                if key == Keywords {
                    let mut mode = self.rules.keywords;
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut mode, KeywordMode::Replace, tr("Replace"));
                        ui.selectable_value(&mut mode, KeywordMode::Add, tr("Add"));
                        if !self.rules.missing_only {
                            ui.selectable_value(&mut mode, KeywordMode::Remove, tr("Remove"));
                        }
                    });
                    self.set_keyword_mode(mode);
                    if mode != KeywordMode::Replace
                        && let Some(tags) = self.original.get(&Keywords)
                    {
                        ui.add(
                            egui::Label::new(egui::RichText::new(tags).small().weak()).truncate(),
                        )
                        .on_hover_text(tags);
                    }
                }
                let current = self.draft.entry(key).or_default();
                if matches!(key, Taken | Digitized | Modified) {
                    calendar::date_field(ui, title.id, current, &mut self.calendar);
                } else if matches!(key, Rating | Orientation | Flash | Balance) {
                    let choices = match key {
                        Rating => &["", "0", "1", "2", "3", "4", "5"][..],
                        Orientation => &["", "1", "2", "3", "4", "5", "6", "7", "8"][..],
                        _ => &["", "0", "1"][..],
                    };
                    egui::ComboBox::from_id_salt("value")
                        .width(ui.available_width())
                        .selected_text(choice(key, current))
                        .show_ui(ui, |ui| {
                            for &code in choices {
                                ui.selectable_value(current, code.into(), choice(key, code));
                            }
                        })
                        .response
                        .labelled_by(title.id);
                } else {
                    let text = if matches!(key, Description | Comment) {
                        egui::TextEdit::multiline(current).desired_rows(2)
                    } else {
                        egui::TextEdit::singleline(current)
                    };
                    ui.add(
                        text.desired_width(f32::INFINITY)
                            .hint_text(example(key))
                            .margin(egui::Margin::symmetric(8, 6)),
                    )
                    .labelled_by(title.id);
                    if key == Keywords && !self.private {
                        tools::suggestions(ui, current);
                    }
                }
                if key == Latitude {
                    ui.small(tr("Coordinates are in decimal degrees."));
                    ui.small(tr(privacy::PAIR));
                }
                if key == Orientation && dirty {
                    ui.small(tr(
                        "Editing orientation changes how the photo is displayed.",
                    ));
                }
                if dirty
                    && current.trim().is_empty()
                    && !self.rules.missing_only
                    && (key != Keywords || self.rules.keywords == KeywordMode::Replace)
                {
                    ui.weak(tr("Removed"));
                }
                ui.add_space(2.);
            });
        }
    }

    fn error(&self, edits: &Values) -> Option<String> {
        for (&key, value) in edits {
            if let Err(err) = key.valid(value) {
                return Some(format!("{} · {}", tr(key.label()), tr(err)));
            }
        }
        if edits.contains_key(&Latitude) || edits.contains_key(&Longitude) {
            let present = |k| {
                edits
                    .get(&k)
                    .or_else(|| self.original.get(&k))
                    .is_some_and(|s| !s.is_empty())
            };
            if present(Latitude) != present(Longitude)
                || [Latitude, Longitude]
                    .iter()
                    .any(|k| !edits.contains_key(k) && (self.batch || self.conflicts.contains(k)))
            {
                return Some(tr(privacy::PAIR).into());
            }
        }
        None
    }

    pub fn ready(&self) -> bool {
        let edits = self.edits();
        !edits.is_empty() && self.error(&edits).is_none()
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        let edits = self.edits();
        if let Some(message) = self.error(&edits) {
            ui.colored_label(ui.visuals().error_fg_color, message);
        } else if !edits.is_empty() {
            let list = edits
                .keys()
                .map(|k| tr(k.label()))
                .collect::<Vec<_>>()
                .join(" · ");
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "{} ({}) · {list}",
                        tr("Changed fields"),
                        edits.len()
                    ))
                    .small()
                    .strong(),
                )
                .truncate(),
            )
            .on_hover_text(list);
        } else if !self.batch {
            ui.weak(tr("Leave a field blank to clear it."));
        }
    }
    pub fn scroll_id(&self) -> (View, usize) {
        (self.view, self.group)
    }
}

pub(super) fn choice(key: Key, s: &str) -> String {
    match (key, s) {
        (_, "") => "—".into(),
        (Flash, "1") => tr("Yes").into(),
        (Flash, "0") => tr("No").into(),
        (Balance, "1") => tr("Manual").into(),
        (Balance, "0") => tr("Auto").into(),
        (Rating, n) => format!(
            "{n}  {}",
            "★".repeat(n.parse::<usize>().unwrap_or(0).min(5))
        ),
        (Orientation, n) => {
            let name = match n {
                "1" => tr("Original"),
                "2" => tr("Flip Horizontal"),
                "3" => "180°",
                "4" => tr("Flip Vertical"),
                "5" => tr("Transpose"),
                "6" => tr("Rotate Right 90°"),
                "7" => tr("Transverse"),
                "8" => tr("Rotate Left 90°"),
                _ => return n.into(),
            };
            format!("{n} · {name}")
        }
        _ => s.into(),
    }
}

fn unit(key: Key) -> Option<&'static str> {
    Some(match key {
        Aperture => "f/",
        Exposure => "s",
        Focal => "mm",
        Resolution => "ppi",
        Altitude => "m",
        Latitude | Longitude => "°",
        _ => return None,
    })
}

fn example(key: Key) -> &'static str {
    match key {
        Digitized | Modified | Taken => privacy::FORMAT_HINT,
        Exposure => "1/125",
        Focal => "50",
        Aperture => "2.8",
        Iso => "400",
        Resolution => "300",
        Latitude => "41.0082",
        Longitude => "28.9784",
        Altitude => "40",
        _ => "",
    }
}
