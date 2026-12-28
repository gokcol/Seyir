//! Pick collections are named references to marks, never copies of photos.
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
type Library = BTreeMap<String, BTreeSet<PathBuf>>;
const FILE: &str = "pick-collections.json";
#[derive(Default)]
pub(super) struct Collections {
    library: Library,
    store: Option<PathBuf>,
    pub open: bool,
    name: String,
    error: Option<String>,
    undo: Option<Library>,
}
impl Collections {
    pub fn load() -> Self {
        let mut sets = Self {
            store: crate::path_list::config_path(FILE),
            ..Default::default()
        };
        sets.refresh();
        sets
    }
    fn read(path: &Path) -> std::io::Result<Library> {
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Library::new()),
            Ok(m) if m.is_file() => {
                remember::read(path).ok_or_else(|| std::io::ErrorKind::InvalidData.into())
            }
            Ok(_) => Err(std::io::ErrorKind::InvalidData.into()),
            Err(e) => Err(e),
        }
    }
    pub(super) fn refresh(&mut self) {
        if let Some(p) = &self.store {
            match Self::read(p) {
                Ok(latest) => {
                    if self.library != latest {
                        self.undo = None;
                    }
                    self.library = latest;
                    self.error = None;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }
    fn apply(&mut self, edit: impl FnOnce(&mut Library), fresh: bool) -> std::io::Result<()> {
        let mut next = self.library.clone();
        let mut _guard = None;
        if let Some(p) = &self.store {
            std::fs::create_dir_all(p.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(p.with_extension("lock"))?;
            crate::path_list::try_lock(&file)?;
            _guard = Some(file);
            next = Self::read(p)?;
        }
        let before = next.clone();
        if fresh {
            edit(&mut next);
        } else {
            // Apply only this window's changes. An undo never rolls another window back.
            let mut proposed = self.library.clone();
            edit(&mut proposed);
            for k in self
                .library
                .keys()
                .chain(proposed.keys())
                .collect::<BTreeSet<_>>()
            {
                let old = self.library.get(k);
                let new = proposed.get(k);
                if old == new {
                    continue;
                }
                match (old, new, next.get_mut(k)) {
                    (Some(a), Some(b), Some(current)) => {
                        current.retain(|p| !a.contains(p) || b.contains(p));
                        current.extend(b.difference(a).cloned());
                    }
                    (None, Some(b), None) => {
                        next.insert(k.clone(), b.clone());
                    }
                    (Some(a), None, Some(current)) if current == a => {
                        next.remove(k);
                    }
                    _ => {
                        self.undo = None;
                        return Err(std::io::ErrorKind::AlreadyExists.into());
                    }
                }
            }
        }
        if let Some(p) = &self.store
            && next != before
        {
            remember::write(p, &next)?;
        }
        self.undo = (!fresh && next != before).then_some(before);
        self.library = next;
        Ok(())
    }
    fn change(&mut self, edit: impl FnOnce(&mut Library)) {
        self.error = self.apply(edit, false).err().map(|e| e.to_string());
    }
    pub fn relocate(&mut self, changes: &HashMap<PathBuf, Option<PathBuf>>) {
        self.error = self
            .apply(
                |sets| {
                    for members in sets.values_mut() {
                        *members = std::mem::take(members)
                            .into_iter()
                            .filter_map(|p| changes.get(&p).cloned().unwrap_or(Some(p)))
                            .collect();
                    }
                },
                true,
            )
            .err()
            .map(|e| e.to_string());
    }
    pub fn members(&self, key: &str, picks: &HashSet<PathBuf>) -> HashSet<PathBuf> {
        self.library
            .get(key)
            .into_iter()
            .flatten()
            .filter(|p| picks.contains(*p))
            .cloned()
            .collect()
    }
}
impl Viewer {
    pub(super) fn scan_picks(&self) -> Arc<HashSet<PathBuf>> {
        if self.browse.scope.all_picks
            && let Some(name) = &self.browse.scope.collection
        {
            return Arc::new(self.browse.sets.members(name, &self.browse.picks));
        }
        self.browse.picks.clone()
    }
    pub(super) fn collection_header(&mut self, ui: &mut egui::Ui) {
        let Some(name) = self.browse.scope.collection.clone() else {
            return;
        };
        ui.horizontal(|ui| {
            if ui.small_button("×").on_hover_text(tr("Show All")).clicked() {
                self.open_all_picks();
            }
            ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
        });
    }
    pub(super) fn show_collections(&mut self, ctx: &egui::Context) {
        if !self.browse.sets.open {
            return;
        }
        let marked = &self.browse.panel_selection.indices;
        let chosen = |e: &Entry| self.browse.picks.contains(&e.path);
        let selected: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| chosen(e) && (marked.is_empty() || marked.contains(i)))
            .map(|(_, e)| e.path.clone())
            .collect();
        let sets = &mut self.browse.sets;
        let mut open = None;
        let mut changed = false;
        let response = egui::Modal::new("collections".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(270., 420.));
                ui.horizontal(|ui| {
                    ui.heading(tr("Collections"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if super::panel_ui::close_button(ui).clicked() {
                            ui.close();
                        }
                        if let Some(old) = sets.undo.as_ref()
                            && ui.small_button(tr("Undo")).clicked()
                        {
                            let old = old.clone();
                            sets.change(|l| *l = old);
                            sets.undo = None;
                            changed = true;
                        }
                    });
                });
                ui.weak(format!(
                    "{} · {}",
                    tr(if marked.is_empty() {
                        "Picks"
                    } else {
                        "Selection"
                    }),
                    selected.len()
                ));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut sets.name)
                            .char_limit(50)
                            .hint_text(tr("Name"))
                            .desired_width(ui.available_width() - 50.),
                    );
                    let name = sets.name.trim().to_owned();
                    if ui
                        .add_enabled(
                            !name.is_empty()
                                && !sets.library.contains_key(&name)
                                && !selected.is_empty(),
                            egui::Button::new("+"),
                        )
                        .on_hover_text(tr("Save"))
                        .clicked()
                    {
                        sets.change(|lib| {
                            lib.insert(name, selected.iter().cloned().collect());
                        });
                        sets.name.clear();
                    }
                });
                ui.separator();
                if ui.button(tr("Show All")).clicked() {
                    open = Some(None);
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 248.).max(90.))
                    .show(ui, |ui| {
                        for name in sets.library.keys().cloned().collect::<Vec<_>>() {
                            ui.horizontal(|ui| {
                                let n = sets.library[&name].len();
                                if ui
                                    .add_sized(
                                        [ui.available_width() - 108., 30.],
                                        egui::Button::new(format!("{name}  ·  {n}")).truncate(),
                                    )
                                    .clicked()
                                {
                                    open = Some(Some(name.clone()));
                                }
                                if ui
                                    .add_enabled(!selected.is_empty(), egui::Button::new("+"))
                                    .on_hover_text(tr("Add to collection"))
                                    .clicked()
                                {
                                    sets.change(|lib| {
                                        lib.get_mut(&name).unwrap().extend(selected.iter().cloned())
                                    });
                                    changed = true;
                                }
                                if ui
                                    .add_enabled(!marked.is_empty(), egui::Button::new("−"))
                                    .on_hover_text(tr("Remove from collection"))
                                    .clicked()
                                {
                                    sets.change(|lib| {
                                        let group = lib.get_mut(&name).unwrap();
                                        for path in &selected {
                                            group.remove(path);
                                        }
                                    });
                                    changed = true;
                                }
                                if ui
                                    .button("×")
                                    .on_hover_text(tr("Delete collection"))
                                    .clicked()
                                {
                                    sets.change(|lib| {
                                        lib.remove(&name);
                                    });
                                    changed = true;
                                }
                            });
                        }
                    });
                if let Some(error) = &sets.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                super::panel_ui::close_footer(ui);
            });
        if response.should_close() || open.is_some() {
            sets.open = false;
        }
        if changed && let Some(key) = &self.browse.scope.collection {
            if !sets.library.contains_key(key) {
                open = Some(None);
            } else {
                self.refresh_folder();
            }
        }
        if let Some(collection) = open {
            self.request_scope(
                browse::Scope {
                    all_picks: true,
                    collection,
                    ..Default::default()
                },
                None,
            );
        }
    }
}

#[test]
fn collection_only_includes_current_picks() {
    let mut sets = Collections::default();
    let a = PathBuf::from("a.jpg");
    let b = PathBuf::from("b.jpg");
    sets.library
        .insert("Trip".into(), BTreeSet::from([a.clone(), b]));
    let picks = HashSet::from([a.clone(), PathBuf::from("c.jpg")]);
    assert_eq!(sets.members("Trip", &picks), HashSet::from([a]));
    assert!(sets.members("Unknown", &picks).is_empty());
}

#[test]
fn separate_windows_merge_collections_and_never_overwrite_unreadable_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let make = || Collections {
        store: Some(path.clone()),
        ..Default::default()
    };
    let (mut a, mut b) = (make(), make());
    a.change(|l| {
        l.entry("A".into()).or_default().insert("a".into());
    });
    b.change(|l| {
        l.entry("B".into()).or_default().insert("b".into());
    });
    let old = a.undo.clone().unwrap();
    a.change(|l| *l = old);
    assert_eq!(a.library.keys().cloned().collect::<Vec<_>>(), ["B"]);
    std::fs::write(&path, b"bad").unwrap();
    b.change(|l| l.clear());
    assert!(b.error.is_some());
    assert_eq!(std::fs::read(path).unwrap(), b"bad");
}
