//! A folder or an explicit selection is the source of a single browsing order.
use super::panel_ui::{ActionButton, Glyph};
use super::{Destination, Entry, TransitionStyle, Viewer, absolute, egui, work};
use crate::{i18n::tr, path_list};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

#[path = "saved_filters.rs"]
mod saved;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) enum Shape {
    #[default]
    All,
    Landscape,
    Portrait,
    Square,
}
impl Shape {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Landscape => "Landscape",
            Self::Portrait => "Portrait",
            Self::Square => "Square",
        }
    }
    fn matches(self, [w, h]: [u32; 2], min_mp: u32) -> bool {
        if u64::from(w) * u64::from(h) < u64::from(min_mp) * 1_000_000 {
            return false;
        }
        match self {
            Self::Landscape => w > h,
            Self::Portrait => h > w,
            Self::Square => w == h,
            Self::All => true,
        }
    }
}

/// One reversible, exact metadata match, independent of the advanced filter fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum MatchPhoto {
    Dimensions([u32; 2]),
    Camera(String, String),
    Day(#[serde(with = "saved::date")] chrono::NaiveDate),
}
impl MatchPhoto {
    pub(super) fn day(date: &str) -> Option<Self> {
        chrono::NaiveDate::parse_from_str(&date.get(..10)?.replace(':', "-"), "%Y-%m-%d")
            .ok()
            .map(Self::Day)
    }
    fn matches(&self, tags: &[(String, String)]) -> bool {
        tags.iter().any(|(k, v)| match self {
            Self::Camera(tag, name) => k == tag && v.trim().eq_ignore_ascii_case(name.trim()),
            Self::Day(_) => k == "Date taken" && Self::day(v).as_ref() == Some(self),
            Self::Dimensions(_) => true,
        })
    }
    pub(super) fn label(&self) -> String {
        match self {
            Self::Camera(_, v) => v.clone(),
            Self::Day(d) => d.to_string(),
            Self::Dimensions([w, h]) => format!("{w} × {h}"),
        }
    }
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    pub(super) exact: Option<MatchPhoto>,
    name: String,
    ext: String,
    shape: Shape,
    camera: String,
    keywords: String,
    gps: bool,
    offline: bool,
    undated: bool,
    year: String,
    min_mp: u32,
    min_kb: u32,
    pub(super) picks: bool,
    pub(super) edited: bool,
}

impl Filter {
    fn metadata_matches(&self, path: &Path, camera: &str) -> bool {
        if self.min_kb > 0
            && crate::archive::byte_len(path).is_none_or(|n| n < u64::from(self.min_kb) * 1024)
        {
            return false;
        }
        let resolution = match self.exact {
            Some(MatchPhoto::Dimensions(dims)) => Some(dims),
            _ => None,
        };
        if resolution.is_some() || self.min_mp > 0 || self.shape != Shape::All {
            let Some(size) = crate::decode::display_dimensions(path) else {
                return false;
            };
            if resolution.is_some_and(|dims| dims != size) || !self.shape.matches(size, self.min_mp)
            {
                return false;
            }
        }
        let keywords = self.keywords.trim();
        if self.gps || !keywords.is_empty() {
            let Some((tags, gps)) = crate::metadata::keyword_location(path) else {
                return false;
            };
            if (self.gps && !gps) || !Self::keywords_match(&tags, keywords) {
                return false;
            }
        }
        let year = self.year.trim();
        let exact = self
            .exact
            .as_ref()
            .filter(|m| !matches!(m, MatchPhoto::Dimensions(_)));
        if year.is_empty() && camera.is_empty() && exact.is_none() {
            return true;
        }
        if crate::decode::online_only(path) {
            return false;
        }
        let Some(tags) = crate::metadata::capture_tags(path) else {
            return false;
        };
        exact.is_none_or(|m| m.matches(&tags)) && Self::tags_match(&tags, camera, year)
    }
    fn keywords_match(tags: &str, query: &str) -> bool {
        let tags = tags.to_lowercase();
        query
            .split(',')
            .map(str::trim)
            .all(|term| tags.contains(&term.to_lowercase()))
    }

    fn tags_match(tags: &[(String, String)], camera: &str, year: &str) -> bool {
        (year.is_empty()
            || tags
                .iter()
                .any(|(k, v)| k == "Date taken" && v.split(':').next() == Some(year)))
            && (camera.is_empty()
                || tags
                    .iter()
                    .filter(|(k, _)| {
                        matches!(k.as_str(), "Camera make" | "Camera model" | "Lens model")
                    })
                    .map(|(_, v)| v.to_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ")
                    .contains(camera))
    }
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Scope {
    pub(super) all_picks: bool,
    pub(super) collection: Option<String>,
    pub(super) selection: Option<Arc<Vec<PathBuf>>>,
    pub(super) filter: Filter,
}

impl Scope {
    pub(super) fn remap_selection(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) {
        // Missing members of an explicit list are filtered by scan. Keep the path
        // so a Trash undo can bring it back in its original position.
        if let Some(selection) = &mut self.selection {
            for path in Arc::make_mut(selection) {
                if let Some(Some(new)) = changes.get(path) {
                    path.clone_from(new);
                }
            }
        }
    }
    pub(super) fn active(&self) -> bool {
        self.all_picks || self.selection.is_some() || self.filter != Filter::default()
    }
    pub(super) fn label(&self) -> &'static str {
        if self.all_picks || self.filter.picks {
            "Picks"
        } else if self.filter != Filter::default() {
            "Filter"
        } else {
            "Selection"
        }
    }
    pub(super) fn scan(
        &self,
        path: &Path,
        sort: work::Sort,
        picks: &HashSet<PathBuf>,
        show_hidden: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<Entry>, String> {
        let mut entries = if self.all_picks {
            // The saved set can span volumes. Resolve availability on the scan worker,
            // retaining offline marks so reconnecting a drive brings them back.
            let mut paths: Vec<_> = picks.iter().collect();
            paths.sort_unstable();
            let mut items = Vec::new();
            for p in paths {
                if cancelled() {
                    return Ok(Vec::new());
                }
                let mut entry = Entry::selected(p.clone());
                if let Some(archive) = crate::archive::parent(p) {
                    entry.archive_member = true;
                    let Ok(meta) = archive.metadata() else {
                        continue;
                    };
                    entry.online_only = crate::decode::online_metadata(&meta);
                    if !entry.online_only && crate::archive::byte_len(p).is_none() {
                        continue;
                    }
                    entry.modified = meta.modified().ok();
                } else {
                    let Ok(meta) = p.metadata() else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    entry.online_only = crate::decode::online_metadata(&meta);
                    entry.modified = meta.modified().ok();
                }
                items.push(entry);
            }
            if sort == work::Sort::Taken {
                work::read_dates(&mut items, &cancelled);
            }
            work::sort_entries(&mut items, sort);
            items
        } else if let Some(selected) = &self.selection {
            selected
                .iter()
                .take_while(|_| !cancelled())
                .filter_map(|p| {
                    let source = crate::archive::source(p);
                    let meta = source.metadata().ok()?;
                    if !meta.is_file() {
                        return None;
                    }
                    let mut entry = Entry::selected(p.clone());
                    entry.archive_member = source != p;
                    entry.online_only = crate::decode::online_metadata(&meta);
                    Some(entry)
                })
                .collect()
        } else {
            work::scan_folder(path, sort, show_hidden, &cancelled)?
        };
        if let Some(root) = path_list::config_path("local-edits") {
            super::local_edits::annotate(&mut entries, &root, &cancelled);
        }
        self.filter.retain(&mut entries, picks, &cancelled);
        if self.filter.undated {
            // Reuse the capture dates collected by the date sort. Explicit lists
            // keep their original order and normally skip that pass entirely.
            if sort != work::Sort::Taken || self.selection.is_some() {
                work::read_dates(&mut entries, cancelled);
            }
            entries.retain(|e| e.directory || e.taken.is_none());
        }
        Ok(entries)
    }
}

impl Filter {
    fn retain(
        &self,
        entries: &mut Vec<Entry>,
        picks: &HashSet<PathBuf>,
        cancelled: impl Fn() -> bool,
    ) {
        // A cloud placeholder may match a name or extension, but inspecting
        // pixels and embedded tags would trigger an unsolicited download.
        let local_required = self.offline
            || self.undated
            || self.gps
            || !self.keywords.trim().is_empty()
            || !self.camera.trim().is_empty()
            || !self.year.trim().is_empty()
            || self.min_mp > 0
            || self.shape != Shape::All
            || self.exact.is_some();
        let query = self.name.trim().to_lowercase();
        let camera = self.camera.trim().to_lowercase();
        let ext = self.ext.trim().trim_start_matches('.');
        if self != &Filter::default() {
            entries.retain(|e| {
                !cancelled()
                    && (e.directory
                        || ((!local_required || !e.online_only)
                            && (!self.edited || e.edited)
                            && (!self.picks || picks.contains(&e.path))
                            && (query.is_empty() || work::name_matches(&e.name, &query))
                            && (ext.is_empty()
                                || e.path
                                    .extension()
                                    .is_some_and(|v| v.eq_ignore_ascii_case(ext)))
                            && self.metadata_matches(&e.path, &camera)))
            });
        }
    }
}

pub(super) type Scan = (u64, PathBuf, work::Sort, Scope, Arc<HashSet<PathBuf>>, bool);

#[derive(Default)]
pub(super) struct Browse {
    history_due: Option<Instant>,
    pub(super) trail: super::navigation::Trail,
    pub(super) locations: super::folder_nav::Locations,
    pub(super) sets: super::collections::Collections,
    pub(super) scope: Scope,
    pub(super) picks: Arc<HashSet<PathBuf>>,
    pub(super) panel_selection: crate::gallery::Selection,
    pub(super) draft: Option<Filter>,
    pub(super) scanned_sort: Option<work::Sort>,
    saved: saved::Library,
    store: Option<PathBuf>,
    pub(super) checked: Option<Instant>,
    pub(super) unavailable: Option<String>,
    pub(super) offline_attempts: u8,
    pub(super) loading_since: Option<Instant>,
    pub(super) download: Option<super::cloud_open::Progress>,
    pub(super) swapped: bool,
    pub(super) note: Option<(&'static str, Instant)>,
    pub(super) private: bool,
    pub(super) has_picks: bool,
    pub(super) trash_picks: HashSet<PathBuf>,
}

impl Browse {
    pub(super) fn load() -> Self {
        Self::from_store(path_list::config_path("picks"))
    }
    fn from_store(store: Option<PathBuf>) -> Self {
        let picks = store
            .as_ref()
            .and_then(|p| path_list::read_paths(p, usize::MAX).ok())
            .unwrap_or_default();
        Self {
            store,
            picks: Arc::new(picks.into_iter().collect()),
            sets: super::collections::Collections::load(),
            ..Default::default()
        }
    }
    pub(super) fn refresh_picks(&mut self) {
        if let Some(path) = &self.store
            && let Ok(paths) = path_list::read_paths(path, usize::MAX)
        {
            self.picks = Arc::new(paths.into_iter().collect());
        }
        self.sets.refresh();
    }
    pub(super) fn relocate_group(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) -> std::io::Result<()> {
        let remap = |paths: &mut Vec<PathBuf>| {
            paths.retain_mut(|p| match changes.get(p) {
                Some(Some(new)) => {
                    p.clone_from(new);
                    true
                }
                Some(None) => false,
                None => true,
            })
        };
        self.scope.remap_selection(changes);
        self.sets.relocate(changes);
        let mut paths = self.picks.iter().cloned().collect();
        remap(&mut paths);
        self.picks = Arc::new(paths.into_iter().collect());
        if let Some(store) = &self.store {
            self.picks = Arc::new(
                path_list::update(store, usize::MAX, remap)?
                    .into_iter()
                    .collect(),
            );
        }
        Ok(())
    }

    pub(super) fn set_picks(&mut self, paths: &[PathBuf], pick: bool) -> std::io::Result<()> {
        let selected: HashSet<_> = paths.iter().collect();
        if let Some(store) = &self.store {
            let updated = path_list::update(store, usize::MAX, |current| {
                current.retain(|p| !selected.contains(p));
                if pick {
                    current.extend_from_slice(paths);
                }
            })?;
            self.picks = Arc::new(updated.into_iter().collect());
        } else {
            let current = Arc::make_mut(&mut self.picks);
            if pick {
                current.extend(paths.iter().cloned());
            } else {
                current.retain(|p| !selected.contains(p));
            }
        }
        if !pick {
            self.sets
                .relocate(&paths.iter().map(|p| (p.clone(), None)).collect());
        }
        Ok(())
    }
    pub(super) fn update_pick(&mut self, old: &Path, new: Option<&Path>) -> std::io::Result<()> {
        if let Some(store) = &self.store {
            let paths = path_list::update(store, usize::MAX, |paths| {
                paths.retain(|p| p != old && Some(p.as_path()) != new);
                if let Some(path) = new {
                    paths.push(path.to_owned())
                }
            })?;
            self.picks = Arc::new(paths.into_iter().collect());
        } else {
            let picks = Arc::make_mut(&mut self.picks);
            picks.remove(old);
            if let Some(p) = new {
                picks.insert(p.to_owned());
            }
        }
        if new != Some(old) {
            self.sets.relocate(&std::collections::HashMap::from([(
                old.to_owned(),
                new.map(Path::to_owned),
            )]));
        }
        Ok(())
    }
}

impl Viewer {
    pub(super) fn scope_has(&self, path: &Path) -> bool {
        let matches = |e: &Entry| crate::work::same_path(&e.path, path);
        if let Some(i) = self.index_hint.get()
            && [i, i.saturating_sub(1), i.saturating_add(1)]
                .into_iter()
                .any(|n| self.entries.get(n).is_some_and(matches))
        {
            return true;
        }
        self.entries.iter().any(matches)
    }
    fn watch_period(&self, focused: bool) -> Duration {
        if self.browse.unavailable.is_some() {
            // Check a transient disconnect promptly, then let the drive rest.
            // Retry and explicit navigation always bypass this timer.
            Duration::from_secs(3 << self.browse.offline_attempts.saturating_sub(1).min(3))
        } else if !focused || self.editing_image || self.saving_image {
            Duration::from_secs(6)
        } else {
            Duration::from_millis(1500)
        }
    }

    pub(super) fn watch_tick(&mut self, ctx: &egui::Context) {
        if self.folder.is_none()
            || self.browse.scope.selection.is_some()
            || self.browse.scope.all_picks
            || (self.file.is_none() && !self.browser)
        {
            return;
        }
        let period = if cfg!(test) {
            Duration::from_millis(120)
        } else {
            self.watch_period(ctx.input(|i| i.focused))
        };
        let delay = self
            .browse
            .checked
            .map_or(Duration::ZERO, |when| period.saturating_sub(when.elapsed()));
        if delay.is_zero() {
            self.check_folder();
            ctx.request_repaint_after(period);
        } else {
            ctx.request_repaint_after(delay);
        }
    }
    pub(super) fn open_input(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.stop_slideshow(ctx);
        // macOS can deliver a single document as both a launch argument
        // and a Finder event. Deduplicate before deciding what to open.
        let mut seen = HashSet::new();
        let paths: Vec<_> = paths
            .into_iter()
            .map(absolute)
            .filter(|p| seen.insert(p.clone()))
            .collect();
        #[cfg(mac_app_store)]
        for path in &paths {
            self.store.access.restore(path);
        }
        if paths.len() == 1 {
            let path = paths.into_iter().next().unwrap();
            if path.is_dir() || crate::archive::is_archive(&path) {
                self.open_folder(path);
                return;
            }
            if crate::crop::editable::project_extension(&path) {
                self.open_project(ctx, path);
                return;
            }
            if !self.browse.scope.active() {
                self.open_path(path);
                return;
            }
            self.request_scope(Scope::default(), Some(path));
        } else if paths
            .iter()
            .any(|p| crate::crop::editable::project_extension(p) && !p.is_dir())
        {
            self.report(Err(tr("Open one .seyir project at a time.").into()));
        } else if paths.iter().any(|p| crate::archive::is_archive(p)) {
            self.report(Err(tr("Open one archive at a time.").into()));
        } else if !paths.is_empty() {
            let paths: Vec<_> = paths
                .into_iter()
                .filter(|p| crate::decode::recognized_path(p) || !p.is_dir())
                .collect();
            if let Some(first) = paths.first().cloned() {
                self.request_scope(
                    Scope {
                        selection: Some(Arc::new(paths)),
                        ..Default::default()
                    },
                    Some(first),
                );
            }
        }
    }

    pub(super) fn request_scope(&mut self, scope: Scope, first: Option<PathBuf>) {
        if self.tools.grid.is_some() && first.is_none() {
            self.browse.scope = scope;
            self.refresh_folder();
            return;
        }
        if (first.is_some() && first == self.file)
            || !self.guard_edits(Destination::Scope(scope.clone(), first.clone()))
        {
            self.apply_scope(scope, first);
        }
    }
    pub(super) fn apply_scope(&mut self, scope: Scope, first: Option<PathBuf>) {
        self.end_review();
        self.tools.grid = None;
        if self.browse.scope.all_picks != scope.all_picks
            || self.browse.scope.collection != scope.collection
            || (scope.selection.is_some() && first.is_some())
        {
            // A direct multi-open replaces entries immediately, before the
            // scanner can reconcile the old folder with the new file list.
            self.tools.grid_return = None;
            self.browse.panel_selection.clear();
            self.entries.clear();
            self.browse.has_picks = false;
        }
        if scope.all_picks || scope.selection.is_some() {
            self.browse.unavailable = None;
        }
        self.browse.scope = scope;
        self.reference = None;
        if self.browse.scope.all_picks {
            self.favourites.return_to_browse();
            #[cfg(mac_app_store)]
            for pick in self.browse.picks.iter() {
                self.store.access.restore(pick);
            }
            if self.folder.is_none() {
                self.folder = self
                    .browse
                    .picks
                    .iter()
                    .filter_map(|p| p.parent())
                    .min()
                    .map(Path::to_path_buf);
            }
            self.preview_folder_image = self.file.is_none();
            self.focus_folder_file = true;
        } else if let Some(paths) = self.browse.scope.selection.as_ref() {
            self.folder = paths.first().and_then(|p| p.parent()).map(Path::to_owned);
            if first.is_some() {
                self.entries = paths.iter().cloned().map(Entry::selected).collect();
                self.update_pick_state();
            }
        } else if let Some(folder) = first
            .as_deref()
            .or(self.file.as_deref())
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or(self.folder.clone())
        {
            self.folder = Some(folder);
        }
        if !self.browse.private
            && !self.browse.scope.all_picks
            && let Some(folder) = &self.folder
        {
            self.browse.trail.record(folder);
        }
        self.refresh_folder();
        if let Some(path) = first
            && self.file.as_ref() != Some(&path)
        {
            self.load_file(path, TransitionStyle::Instant, true);
        }
    }
    pub(super) fn open_all_picks(&mut self) {
        self.browse.refresh_picks();
        if self.browse.picks.is_empty() && self.folder.is_none() {
            self.report(Err(tr("No Picks yet").into()));
            return;
        }
        self.request_scope(
            Scope {
                all_picks: true,
                ..Default::default()
            },
            None,
        );
    }
    pub(super) fn clear_scope(&mut self) {
        self.apply_scope(Scope::default(), self.file.clone());
    }
    pub(super) fn picked(&self) -> bool {
        self.file
            .as_ref()
            .is_some_and(|p| self.browse.picks.contains(p))
    }
    pub(super) fn toggle_pick(&mut self) {
        if self.tools.review.active {
            self.review_decide(super::culling::Decision::Pick);
            return;
        }
        // In Picks Only, unmarking the current photo can also navigate away.
        // Cancel must leave both the mark and the edit intact.
        let next =
            if self.picked() && (self.browse.scope.filter.picks || self.browse.scope.all_picks) {
                self.neighbor(true).or_else(|| self.neighbor(false))
            } else {
                None
            };
        if let Some(path) = &next
            && self.guard_edits(Destination::Unpick(path.clone()))
        {
            return;
        }
        self.apply_pick(next);
    }
    pub(super) fn apply_pick(&mut self, next: Option<PathBuf>) {
        let Some(path) = self.file.clone().filter(|_| self.picture.is_some()) else {
            return;
        };
        let remove = self.picked();
        if let Err(error) = self.browse.update_pick(&path, (!remove).then_some(&path)) {
            self.report(Err(error.to_string()));
            return;
        }
        #[cfg(mac_app_store)]
        self.remember_picks(std::slice::from_ref(&path), !remove);
        self.tools.review.rejects.remove(&path);
        self.update_pick_state();
        self.flash_caption(if remove { "Unpick" } else { "Picked" });
        if self.browse.scope.filter.picks || self.browse.scope.all_picks {
            if let Some(next) = next {
                self.load_file(next, TransitionStyle::Instant, true);
            } else if remove {
                // Keep a multi-file selection and any other active filters.
                self.browse.scope.filter.picks = false;
            }
            self.refresh_folder();
        }
    }
    #[cfg(mac_app_store)]
    pub(super) fn remember_picks(&mut self, paths: &[PathBuf], adding: bool) {
        if adding && !self.browse.private {
            for path in paths {
                self.store.access.record_image(crate::archive::source(path));
            }
        }
        self.prune_access();
    }
    pub(super) fn toggle_picks_only(&mut self) {
        if self.browse.scope.all_picks {
            self.clear_scope();
            return;
        }
        let mut scope = self.browse.scope.clone();
        scope.filter.picks = !scope.filter.picks;
        self.request_scope(scope, None);
    }
    pub(super) fn update_pick_state(&mut self) {
        if let Some(grid) = &mut self.tools.grid {
            grid.selection.changed = true;
        }
        self.review_counts();
        self.browse.has_picks = !self.browse.picks.is_empty()
            && self
                .entries
                .iter()
                .any(|entry| !entry.directory && self.browse.picks.contains(&entry.path));
    }
    pub(super) fn can_copy_picks(&self) -> bool {
        self.browse.has_picks
    }
    pub(super) fn can_batch(&self) -> bool {
        self.browse.has_picks
            || (self.browse.scope.active() && self.entries.last().is_some_and(|e| !e.directory))
    }
    pub(super) fn picked_files(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|e| !e.directory && self.browse.picks.contains(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }
    pub(super) fn match_photo(&mut self, criterion: MatchPhoto) {
        let mut scope = self.browse.scope.clone();
        scope.filter.exact = (scope.filter.exact.as_ref() != Some(&criterion)).then_some(criterion);
        self.request_scope(scope, self.file.clone());
    }
    pub(super) fn show_filter(&mut self, ctx: &egui::Context) {
        let Some(filter) = self.browse.draft.as_mut() else {
            return;
        };
        let mut apply = false;
        let mut reset = false;
        let dialog = egui::Modal::new("filter".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 48.).clamp(260., 356.));
                crate::viewer::panel_ui::dialog_heading(ui, tr("Filter"));
                let mut entering_name = false;
                ui.add_space(6.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 154.).max(92.))
                    .show(ui, |ui| {
                        if !self.browse.private {
                            entering_name = self.browse.saved.show(ui, filter);
                            ui.add_space(3.);
                        }
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut filter.name)
                                    .hint_text(tr("Search filenames…"))
                                    .desired_width(210.),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut filter.ext)
                                    .hint_text(".jpg")
                                    .desired_width(84.),
                            );
                        });
                        ui.add(
                            egui::TextEdit::singleline(&mut filter.keywords)
                                .hint_text(tr("Search embedded keywords…"))
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for shape in
                                [Shape::All, Shape::Landscape, Shape::Portrait, Shape::Square]
                            {
                                ui.selectable_value(&mut filter.shape, shape, tr(shape.label()));
                            }
                        });
                        if !self.browse.scope.all_picks {
                            ui.checkbox(&mut filter.picks, tr("Show Picks Only"));
                        }
                        ui.checkbox(&mut filter.edited, tr("Saved edits only"));
                        ui.checkbox(&mut filter.offline, tr("Available offline only"));
                        ui.checkbox(&mut filter.gps, tr("Photos with GPS data"));
                        if ui
                            .checkbox(&mut filter.undated, tr("Missing capture date"))
                            .changed()
                            && filter.undated
                        {
                            filter.year.clear();
                            if matches!(filter.exact, Some(MatchPhoto::Day(_))) {
                                filter.exact = None;
                            }
                        }
                        if let Some(m) = &filter.exact
                            && ui
                                .add(ActionButton::new(Glyph::Close, &m.label()).active(true))
                                .clicked()
                        {
                            filter.exact = None;
                        }
                        ui.collapsing(tr("Advanced search"), |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut filter.camera)
                                        .hint_text(tr("Camera model"))
                                        .desired_width(188.),
                                );
                                ui.add_enabled(
                                    !filter.undated,
                                    egui::TextEdit::singleline(&mut filter.year)
                                        .hint_text(tr("Year taken"))
                                        .char_limit(4)
                                        .desired_width(104.),
                                );
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Minimum"));
                                ui.add(
                                    egui::DragValue::new(&mut filter.min_mp)
                                        .suffix(" MP")
                                        .range(0..=1000),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut filter.min_kb)
                                        .suffix(" KB")
                                        .range(0..=1000000),
                                );
                            });
                        });
                    });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    apply = ui
                        .add(ActionButton::new(Glyph::Check, "Apply").active(true))
                        .clicked()
                        || (!entering_name
                            && !egui::Popup::is_any_open(ctx)
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    reset = ui.add(ActionButton::new(Glyph::Refresh, "Reset")).clicked();
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                });
            });
        if reset || apply {
            let mut scope = self.browse.scope.clone();
            scope.filter = if reset {
                Filter::default()
            } else {
                filter.clone()
            };
            self.browse.draft = None;
            self.request_scope(scope, None);
        } else if dialog.should_close() {
            self.browse.draft = None;
        }
    }
    pub(super) fn start_filter(&mut self) {
        self.browse.saved = saved::Library::load(self.browse.private);
        self.browse.draft = Some(self.browse.scope.filter.clone());
    }
    pub(super) fn selection_bar(&mut self, ui: &mut egui::Ui) {
        if self.browse.scope.active() {
            ui.horizontal_wrapped(|ui| {
                let count = self.entries.len() - self.entries.partition_point(|e| e.directory);
                if ui
                    .add(
                        ActionButton::new(
                            Glyph::Close,
                            &format!("{} · {count}", tr(self.browse.scope.label())),
                        )
                        .active(true),
                    )
                    .on_hover_text(tr("Show All"))
                    .clicked()
                {
                    self.clear_scope();
                }
                if count == 0 {
                    ui.weak(tr("No matching images"));
                }
            });
        }
    }
    pub(super) fn pick_action(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};
        if menu_item(
            ui,
            Icon::Picks,
            if self.picked() { "Unpick" } else { "Pick" },
            self.picture.is_some() && self.file.is_some(),
            self.bindings.label("P"),
        ) {
            self.toggle_pick();
        }
    }

    pub(super) fn picks_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item, submenu};
        submenu(ui, Icon::Picks, "Picks", |ui| {
            ui.set_min_width(192.);
            self.pick_action(ui);
            if menu_item(
                ui,
                Icon::Picks,
                if self.browse.scope.filter.picks || self.browse.scope.all_picks {
                    "Show All"
                } else {
                    "Show Picks Only"
                },
                self.folder.is_some(),
                "",
            ) {
                self.toggle_picks_only();
            }
            if menu_item(
                ui,
                Icon::Picks,
                "Open Picks",
                !self.browse.picks.is_empty(),
                "",
            ) {
                self.open_all_picks();
            }
            if menu_item(ui, Icon::Copy, "Copy Picks to…", self.can_copy_picks(), "") {
                self.start_copy_picks();
            }
            if menu_item(ui, Icon::SaveAs, "Batch export…", self.can_batch(), "") {
                self.open_batch();
            }
            if menu_item(ui, Icon::OpenFolder, "Filter", self.folder.is_some(), "") {
                self.start_filter();
            }
        });
    }
    pub(super) fn clear_recents(&mut self) {
        self.browse.trail = Default::default();
        self.extras.trail = Default::default();
        self.forget_review();
        if let Err(e) = self.recents.clear() {
            self.report(Err(e.to_string()));
        }
        #[cfg(mac_app_store)]
        self.prune_access();
    }
    pub(super) fn flush_history(&mut self, ctx: Option<&egui::Context>) {
        let Some(due) = self.browse.history_due else {
            return;
        };
        if let Some(ctx) = ctx
            && let Some(wait) = due.checked_duration_since(Instant::now())
        {
            ctx.request_repaint_after(wait);
            return;
        }
        self.browse.history_due = None;
        self.folder_places.flush();
        if let Err(e) = self.recents.flush() {
            eprintln!("Could not update recent images: {e}");
        }
    }
    pub(super) fn record_history(&mut self, path: &Path) {
        if !self.browse.private {
            if self.slideshow.is_none() {
                self.extras.trail.record(path);
            }
            self.folder_places.record(path);
            let path = crate::archive::source(path);
            self.recents.defer(path);
            self.browse.history_due = Some(Instant::now() + Duration::from_millis(400));
            #[cfg(mac_app_store)]
            {
                self.store.access.record_image(path);
                self.prune_access();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenQueue, i18n::Language};
    use egui::{Key, Modifiers};
    use image::RgbaImage;

    fn photo(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let path = dir.join(name);
        RgbaImage::new(w, h).save(&path).unwrap();
        path
    }

    #[test]
    fn offline_filter_and_metadata_search_leave_folders_browsable() {
        let set = || {
            let mut folder = Entry::selected("Albums".into());
            folder.directory = true;
            let mut remote = Entry::selected("cloud.png".into());
            remote.online_only = true;
            vec![folder, remote, Entry::selected("available.png".into())]
        };
        let mut entries = set();
        let picks = HashSet::new();
        let mut filter = Filter {
            offline: true,
            ..Default::default()
        };
        filter.retain(&mut entries, &picks, || false);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Albums", "available.png"]
        );
        filter.offline = false;
        filter.name = "cloud".into();
        let mut entries = set();
        filter.retain(&mut entries, &picks, || false);
        assert!(entries[1].online_only);
        filter.gps = true;
        filter.retain(&mut entries, &picks, || false);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].directory);
    }

    #[test]
    fn keyword_and_location_filters_use_embedded_metadata() {
        use crate::metadata;
        let root = tempfile::tempdir().unwrap();
        let path = photo(root.path(), "unrelated.png", 20, 12);
        let info = metadata::read(&path).unwrap();
        metadata::write(
            &path,
            &info,
            &metadata::EditableMetadata {
                keywords: "Skies, İstanbul, ÉTÉ".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let mut filter = Filter {
            keywords: "été, skies".into(),
            ..Default::default()
        };
        assert!(filter.metadata_matches(&path, ""));
        filter.keywords = "unrelated".into();
        assert!(!filter.metadata_matches(&path, ""));
        filter.keywords.clear();
        filter.gps = true;
        assert!(!filter.metadata_matches(&path, ""));
        let geo = root.path().join("geo.jpg");
        std::fs::write(&geo, metadata::privacy::gps_fixture()).unwrap();
        assert!(filter.metadata_matches(&geo, ""));
        filter.keywords = "Beach".into();
        assert!(filter.metadata_matches(&geo, ""));
        filter.keywords = "irrelevant".into();
        assert!(!filter.metadata_matches(&geo, ""));
    }

    fn press(ctx: &egui::Context, v: &mut Viewer, key: Key, modifiers: Modifiers) {
        let input = egui::RawInput {
            modifiers,
            events: [true, false]
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                })
                .to_vec(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| v.shortcuts(ctx));
    }

    #[test]
    fn vertical_arrows_follow_the_visible_file_list() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("subfolder")).unwrap();
        let first = photo(dir.path(), "sea 2.png", 4, 3);
        photo(dir.path(), "sea 3.png", 3, 4);
        let last = photo(dir.path(), "sea 10.png", 4, 3);
        v.folder = Some(dir.path().to_owned());
        v.browser = true;
        v.layout = crate::layout::Layout::FloatingControls;
        v.browse.scope.filter.shape = Shape::Landscape;
        v.entries = v
            .browse
            .scope
            .scan(dir.path(), work::Sort::Name, &v.browse.picks, false, || {
                false
            })
            .unwrap();
        assert!(v.entries[0].directory);
        v.loop_browsing = false;
        press(&ctx, &mut v, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(v.file.as_ref(), Some(&first));
        v.focus_folder_file = false;
        press(&ctx, &mut v, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(v.file.as_ref(), Some(&last));
        assert!(v.focus_folder_file);
        press(&ctx, &mut v, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(v.file.as_ref(), Some(&last));
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(v.file.as_ref(), Some(&first));
        v.loop_browsing = true;
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(v.file.as_ref(), Some(&last));

        let request = v.image_request;
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::SHIFT);
        v.browser = false;
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        v.browser = true;
        v.favourites.all_open = true;
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        v.favourites.return_to_browse();
        v.start_folder_find();
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(v.image_request, request);
    }

    #[test]
    fn zip_is_a_read_only_gallery_and_respects_pending_edits() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("Trips.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        for name in ["B.png", "A.png"] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(26, 18)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            zip.start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(bytes.get_ref()).unwrap();
        }
        zip.finish().unwrap();
        let original = std::fs::read(&archive).unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.browse.private = true;
        let wait = |v: &mut Viewer| {
            let start = Instant::now();
            while v.picture.is_none() {
                v.receive(&ctx);
                assert!(
                    !v.error && start.elapsed() < Duration::from_secs(5),
                    "{}",
                    v.status
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        v.open_input(&ctx, vec![archive.clone()]);
        wait(&mut v);
        assert_eq!(v.image_position(), Some((1, 2)));
        assert_eq!(v.file.as_deref(), Some(archive.join("A.png").as_path()));
        assert!(v.in_archive());
        press(&ctx, &mut v, Key::ArrowDown, Modifiers::NONE);
        wait(&mut v);
        assert_eq!(v.file.as_deref(), Some(archive.join("B.png").as_path()));
        v.toggle_grid();
        assert!(v.tools.grid.is_some());
        v.toggle_grid();
        v.canvas.angle = 90.;
        assert!(!v.can_save_image());
        assert!(v.output_image().is_some());
        for action in super::super::files::FileAction::ALL {
            assert!(!v.can_manage_file(action));
        }
        press(&ctx, &mut v, Key::ArrowUp, Modifiers::NONE);
        assert!(v.pending_leave.is_some());
        v.cancel_leaving();
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let copy = dir.path().join("rotated.png");
        v.save_as(
            &ctx,
            v.output_image().unwrap(),
            crate::output::Size::Original,
            crate::output::Sharing {
                target_kb: None,
                keep_metadata: true,
            },
            copy.clone(),
            "jpg",
        );
        let start = Instant::now();
        while v.saving_image {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!v.error, "{}", v.status);
        assert_eq!(image::image_dimensions(copy).unwrap(), (18, 26));
        assert_eq!(std::fs::read(&archive).unwrap(), original);
    }
    #[test]
    fn all_picks_keeps_offline_marks_and_navigates_across_folders() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let store = Some(root.path().join("picks"));
        let a = photo(root.path(), "photo1.png", 7, 12);
        let b = photo(other.path(), "photo2.png", 8, 13);
        let c = other.path().join("missing.png");
        let mut browse = Browse::from_store(store.clone());
        browse
            .set_picks(&[b.clone(), c.clone(), a.clone()], true)
            .unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.sort = work::Sort::Name;
        v.browse = Browse::from_store(store.clone());
        v.folder = Some(root.path().to_owned());
        v.open_all_picks();
        let wait = |v: &mut Viewer, count: usize| {
            let start = Instant::now();
            while v.entries.len() != count || v.loading || v.picture.is_none() {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(4), "{}", v.status);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        wait(&mut v, 2);
        assert!(v.browse.picks.contains(&c));
        assert_eq!(v.picked_files(), [a.clone(), b.clone()]);
        assert_eq!(v.image_position(), Some((1, 2)));
        assert!(v.can_copy_picks() && v.can_batch());
        v.start_slideshow(&ctx);
        assert!(v.slideshow.is_some());
        v.navigate(true);
        wait(&mut v, 2);
        v.stop_slideshow(&ctx);
        assert_eq!(v.file, Some(b.clone()));
        assert!(v.browse.scope.all_picks);
        v.open_batch();
        assert!(v.batch.take().is_some());
        v.toggle_pick();
        wait(&mut v, 1);
        assert_eq!(v.file, Some(a.clone()));
        assert_eq!(*Browse::from_store(store).picks, HashSet::from([a, c]));
        v.clear_scope();
        assert!(!v.browse.scope.active());
    }
    #[test]
    fn picks_merge_across_windows_and_survive_rename() {
        let dir = tempfile::tempdir().unwrap();
        let file = Some(dir.path().join("picks"));
        let mut first = Browse::from_store(file.clone());
        let mut second = Browse::from_store(file.clone());
        let a = dir.path().join("Şehir 1.jpg");
        let b = dir.path().join("Other.png");
        let c = dir.path().join("City.jpg");
        first.update_pick(&a, Some(&a)).unwrap();
        second.update_pick(&b, Some(&b)).unwrap();
        first.update_pick(&a, Some(&c)).unwrap();
        assert_eq!(
            *Browse::from_store(file.clone()).picks,
            HashSet::from([b.clone(), c.clone()])
        );
        second.update_pick(&b, None).unwrap();
        assert_eq!(*Browse::from_store(file).picks, HashSet::from([c]));
    }
    #[test]
    fn metadata_and_resolution_search() {
        let tags = [
            ("Camera make".into(), "Nikon".into()),
            ("Camera model".into(), "Z9".into()),
            ("Date taken".into(), "2025:04:01".into()),
        ];
        assert!(MatchPhoto::Camera("Camera model".into(), "z9".into()).matches(&tags));
        assert!(!MatchPhoto::Camera("Camera model".into(), "Z".into()).matches(&tags));
        assert!(
            MatchPhoto::day("2025-04-01 23:59:59")
                .unwrap()
                .matches(&tags)
        );
        assert!(!MatchPhoto::day("2025-04-02").unwrap().matches(&tags));
        assert!(Filter::tags_match(&tags, "nikon z9", "2025"));
        assert!(!Filter::tags_match(&tags, "nikon", "2024"));
        assert!(!Filter::tags_match(&tags, "canon", "2025"));
        let root = tempfile::tempdir().unwrap();
        let p = photo(root.path(), "small.png", 50, 20);
        let mut filter = Filter {
            min_mp: 1,
            ..Default::default()
        };
        assert!(!filter.metadata_matches(&p, ""));
        filter.min_mp = 0;
        filter.min_kb = 8;
        assert!(!filter.metadata_matches(&p, ""));
        filter.min_kb = 0;
        assert!(filter.metadata_matches(&p, ""));
        filter.exact = Some(MatchPhoto::Dimensions([50, 20]));
        assert!(filter.metadata_matches(&p, ""));
        filter.shape = Shape::Portrait;
        assert!(!filter.metadata_matches(&p, ""));
        filter.shape = Shape::All;
        filter.exact = Some(MatchPhoto::Dimensions([20, 50]));
        assert!(!filter.metadata_matches(&p, ""));
    }
    #[test]
    fn filters_intersect_and_multiple_files_keep_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = photo(dir.path(), "River 10.png", 4, 2);
        let b = photo(dir.path(), "river 2.png", 2, 4);
        let c = photo(dir.path(), "Street.png", 4, 4);
        let mut scope = Scope::default();
        let picks = HashSet::from([a.clone(), c.clone()]);
        let scan = |s: &Scope| {
            s.scan(dir.path(), work::Sort::Name, &picks, false, || false)
                .unwrap()
                .into_iter()
                .map(|e| e.path)
                .collect::<Vec<_>>()
        };
        scope.filter.name = "RIVER".into();
        scope.filter.ext = ".PNG".into();
        assert_eq!(scan(&scope), [b.clone(), a.clone()]);
        scope.filter.shape = Shape::Portrait;
        assert_eq!(scan(&scope), std::slice::from_ref(&b));
        scope.filter.picks = true;
        assert!(scan(&scope).is_empty());
        scope.filter = Filter {
            picks: true,
            ..Default::default()
        };
        scope.selection = Some(Arc::new(vec![c.clone(), b, a.clone()]));
        assert_eq!(scan(&scope), [c, a]);
    }
    #[test]
    fn opening_a_new_explicit_list_drops_old_row_numbers_before_rescan() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let [a, b, c, d] =
            ["a.png", "b.png", "c.png", "d.png"].map(|name| photo(dir.path(), name, 5, 4));
        v.open_input(&ctx, vec![a.clone(), b]);
        v.pick_row(1, true, Modifiers::NONE);
        assert!(v.browse.panel_selection.indices.contains(&1));
        v.open_input(&ctx, vec![a, c.clone(), d]);
        assert_eq!(v.entries[1].path, c);
        assert!(v.browse.panel_selection.indices.is_empty());
        assert_eq!(v.browse.panel_selection.anchor, None);
    }

    #[test]
    fn selection_keys_picks_comparison_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.browse.private = true;
        let a = photo(dir.path(), "a.png", 20, 10);
        let b = photo(dir.path(), "b.png", 12, 13);
        let c = photo(dir.path(), "c.png", 4, 6);
        v.open_input(&ctx, vec![a.clone(), b.clone(), a.clone(), c.clone()]);
        let wait = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(!v.error, "{}", v.status);
        };
        let key = |v: &mut Viewer, k: Key| {
            press(&ctx, v, k, Modifiers::NONE);
            wait(v);
        };
        wait(&mut v);
        assert_eq!(v.image_position(), Some((1, 3)));
        key(&mut v, egui::Key::P);
        assert_eq!(v.picked_files(), std::slice::from_ref(&a));
        key(&mut v, egui::Key::End);
        assert_eq!(v.file.as_ref(), Some(&c));
        key(&mut v, egui::Key::Home);
        assert!(v.picked());
        v.toggle_comparison();
        wait(&mut v);
        assert_eq!(v.file.as_ref(), Some(&b));
        let check_right_pane = |v: &mut Viewer, name: &str, texture| {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1120., 760.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
                },
            );
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.pos.x > 560. && t.galley.text() == name)));
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Mesh(m) if m.texture_id == texture && m.calc_bounds().center().x > 560.)));
        };
        let previous = v.picture.as_ref().unwrap().1.id();
        v.keep_winner();
        // The request has advanced, but the next decode hasn't been received.
        check_right_pane(&mut v, "b.png", previous);
        wait(&mut v);
        let next = v.picture.as_ref().unwrap().1.id();
        check_right_pane(&mut v, "c.png", next);
        assert_eq!(v.reference.as_ref().unwrap().name, "b.png");
        assert_eq!(v.file.as_ref(), Some(&c));
        assert!(v.recents.paths().is_empty());
        v.browse.private = false;
        v.record_history(&b);
        v.clear_recents();
        assert!(v.recents.paths().is_empty());
        assert!(v.browse.picks.contains(&a));
    }
    #[test]
    fn filtering_and_unpicking_respect_edits_and_preserve_multi_open() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let a = photo(dir.path(), "a.png", 10, 10);
        let b = photo(dir.path(), "b.png", 20, 10);
        let c = photo(dir.path(), "c.png", 10, 20);
        let settle = |v: &mut Viewer, expected: usize| {
            let start = Instant::now();
            while v.loading || v.entries.len() != expected {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        v.open_input(&ctx, vec![a.clone(), c.clone(), b.clone()]);
        settle(&mut v, 3);
        v.toggle_pick();
        v.open_file(b.clone());
        settle(&mut v, 3);
        v.toggle_pick();
        v.open_file(c.clone());
        settle(&mut v, 3);
        v.canvas.rotate_by(90.);
        v.toggle_picks_only();
        assert!(v.pending_leave.is_some());
        v.continue_leaving(&ctx);
        settle(&mut v, 2);
        assert_eq!(v.canvas.angle, 0.);
        assert!(v.picked());
        let current = v.file.clone();
        v.canvas.rotate_by(90.);
        v.toggle_pick();
        assert!(v.pending_leave.is_some());
        v.cancel_leaving();
        assert!(v.picked());
        assert_eq!(v.canvas.angle, 90.);
        v.toggle_pick();
        v.continue_leaving(&ctx);
        settle(&mut v, 1);
        assert_ne!(v.file, current);
        assert!(v.picked());
        v.toggle_pick();
        settle(&mut v, 3);
        assert!(!v.browse.scope.filter.picks);
        assert_eq!(v.entries[1].path, c);
        v.toggle_picks_only();
        settle(&mut v, 0);
        v.toggle_pick();
        settle(&mut v, 1);
        assert!(v.picked());
    }

    #[test]
    fn folder_probes_slow_down_while_editing_or_disconnected() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx),
            OpenQueue::default(),
        );
        assert_eq!(v.watch_period(true), Duration::from_millis(1500));
        assert_eq!(v.watch_period(false), Duration::from_secs(6));
        v.editing_image = true;
        assert_eq!(v.watch_period(true), Duration::from_secs(6));
        v.browse.unavailable = Some("Disconnected".into());
        for (attempt, seconds) in [(1, 3), (2, 6), (3, 12), (4, 24), (255, 24)] {
            v.browse.offline_attempts = attempt;
            assert_eq!(v.watch_period(true), Duration::from_secs(seconds));
        }
    }

    #[test]
    fn reconnect_keeps_the_photo_and_edits_even_if_the_folder_stamp_is_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let mount = temp.path().join("Photos");
        let offline = temp.path().join("offline");
        std::fs::create_dir(&mount).unwrap();
        let file = photo(&mount, "keep.png", 12, 10);
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let wait = |v: &mut Viewer, done: fn(&Viewer) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done(v) {
                v.receive(&ctx);
                assert!(Instant::now() < deadline, "folder state did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        v.open_folder(mount.clone());
        wait(&mut v, |v| v.picture.is_some() && v.entries.len() == 1);
        let first = v.picture.as_ref().unwrap().0.clone();
        v.canvas.rotate_by(90.);
        std::fs::rename(&mount, &offline).unwrap();
        v.check_folder();
        wait(&mut v, |v| v.browse.unavailable.is_some());
        assert_eq!(v.file.as_ref(), Some(&file));
        assert_eq!(v.entries.len(), 1);
        std::fs::rename(&offline, &mount).unwrap();
        v.check_folder();
        wait(&mut v, |v| v.browse.unavailable.is_none());
        assert!(Arc::ptr_eq(&first, &v.picture.as_ref().unwrap().0));
        assert_eq!(v.canvas.angle, 90.);
        assert_eq!(v.file.as_ref(), Some(&file));
        v.canvas.rotate_by(-90.);
        let empty = temp.path().join("Empty");
        std::fs::create_dir(&empty).unwrap();
        v.open_folder(empty);
        assert!(v.transition.is_some() && v.picture.is_none());
        wait(&mut v, |v| v.transition.is_none());
        assert!(v.picture.is_none() && v.file.is_none());
    }

    #[test]
    fn live_folder_updates_advance_only_clean_images() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let a = photo(temp.path(), "First.png", 8, 4);
        let b = photo(temp.path(), "Second.png", 3, 4);
        v.open_file(a.clone());
        let settle = |v: &mut Viewer, expected: usize| {
            let start = Instant::now();
            while v.loading || v.entries.len() != expected {
                v.receive(&ctx);
                v.watch_tick(&ctx);
                assert!(
                    start.elapsed() < Duration::from_secs(6),
                    "watcher missing a change, found {}",
                    v.entries.len()
                );
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        settle(&mut v, 2);
        let _c = photo(temp.path(), "Third.png", 8, 6);
        settle(&mut v, 3);
        std::fs::remove_file(&a).unwrap();
        settle(&mut v, 2);
        assert_eq!(v.file.as_ref(), Some(&b));
        v.canvas.rotate_by(90.);
        std::fs::remove_file(&b).unwrap();
        settle(&mut v, 1);
        assert_eq!(v.file.as_ref(), Some(&b));
        assert_eq!(v.canvas.angle, 90.);
    }

    #[test]
    fn locale_matches_regions_and_defaults_to_english() {
        assert_eq!(Language::from_locale("pt_BR.UTF-8"), Language::Portuguese);
        assert_eq!(Language::from_locale("tr-TR"), Language::Turkish);
        assert_eq!(Language::from_locale("xx"), Language::English);
    }
}
