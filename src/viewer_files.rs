use super::panel_ui::{ActionButton, Glyph};
use super::{Reply, Viewer, path_name, post};
use crate::i18n::tr;
use crate::{
    chrome::{Icon, menu_item},
    file_ops::{self, Transfer, Trashed},
};
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "group_files.rs"]
mod group;

struct Rename {
    path: PathBuf,
    stem: String,
    focus: bool,
}

#[derive(Default)]
pub(super) struct Controls {
    rename: Option<Rename>,
    destination: Option<(Transfer, PathBuf)>,
    batch: Option<Vec<PathBuf>>,
    busy: bool,
    error: Option<String>,
    undo: Vec<Vec<Trashed>>,
    group: Option<group::Prompt>,
    notice: Option<Instant>,
}

impl Controls {
    pub(super) fn modal_open(&self) -> bool {
        self.busy
            || self.group.is_some()
            || self.destination.is_some()
            || self.rename.is_some()
            || self.error.is_some()
    }
}

pub(super) enum Change {
    Relocated(PathBuf, PathBuf),
    Copied(PathBuf),
    Group(group::Group),
    RestoredGroup(Vec<PathBuf>, Vec<Trashed>, Vec<String>),
    Duplicated { source: PathBuf, copy: PathBuf },
    Trashed(Trashed),
    Restored(PathBuf),
}

#[derive(Clone, Copy)]
pub(super) enum FileAction {
    Rename,
    Transfer(Transfer),
    Duplicate,
    Trash,
    Restore,
}

impl FileAction {
    pub(super) const ALL: [Self; 6] = [
        Self::Rename,
        Self::Transfer(Transfer::Copy),
        Self::Transfer(Transfer::Move),
        Self::Duplicate,
        Self::Trash,
        Self::Restore,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Rename => "Rename…",
            Self::Transfer(action) => action.label(),
            Self::Duplicate => "Duplicate",
            Self::Trash => "Move to Trash",
            Self::Restore => "Undo Move to Trash",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Rename => Icon::Edit,
            Self::Transfer(Transfer::Copy) | Self::Duplicate => Icon::Copy,
            Self::Transfer(Transfer::Move) => Icon::OpenFolder,
            Self::Trash => Icon::Trash,
            Self::Restore => Icon::Undo,
        }
    }
}

impl Viewer {
    pub(super) fn can_manage_file(&self, action: FileAction) -> bool {
        if matches!(action, FileAction::Restore) {
            return !self.file_controls.undo.is_empty() && !self.file_controls.busy;
        }
        self.picture.is_some()
            && !self.in_archive()
            && self.file.is_some()
            && self.picker.is_none()
            && !self.saving_image
            && !self.info.saving
            && !self.editing_image
            && !self.file_controls.modal_open()
    }

    pub(super) fn file_management_actions(&mut self, ui: &mut egui::Ui) {
        for action in FileAction::ALL {
            if matches!(action, FileAction::Restore) && self.file_controls.undo.is_empty() {
                continue;
            }
            if matches!(action, FileAction::Trash) {
                ui.separator();
            }
            if menu_item(
                ui,
                action.icon(),
                action.label(),
                self.can_manage_file(action),
                "",
            ) {
                self.manage_file(ui.ctx(), action);
            }
        }
    }

    pub(super) fn manage_file(&mut self, ctx: &egui::Context, action: FileAction) {
        if !self.can_manage_file(action) {
            return;
        }
        #[cfg(mac_app_store)]
        if !matches!(
            action,
            FileAction::Restore | FileAction::Transfer(Transfer::Copy)
        ) && let Some(parent) = self.file.as_deref().and_then(Path::parent)
            && super::store_browser::denied(parent)
        {
            self.request_access(
                parent.to_owned(),
                super::store_browser::Request::Manage(action),
            );
            return;
        }
        match (action, self.file.clone()) {
            (FileAction::Restore, _) => self.undo_trash(ctx),
            (_, None) => {}
            (FileAction::Rename, Some(path)) => {
                self.stop_slideshow(ctx);
                let stem = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.file_controls.rename = Some(Rename {
                    path,
                    stem,
                    focus: true,
                });
            }
            (FileAction::Transfer(kind), Some(path)) => {
                self.stop_slideshow(ctx);
                self.file_controls.destination = Some((kind, path));
            }
            (FileAction::Duplicate, Some(path)) => self.run_file_operation(ctx, move || {
                let copy = file_ops::duplicate(&path)
                    .map_err(|e| format!("Could not duplicate the image: {e}"))?;
                Ok(Change::Duplicated { source: path, copy })
            }),
            (FileAction::Trash, Some(_)) => {
                if !self.guard_edits(super::Destination::Trash) {
                    self.trash_current(ctx);
                }
            }
        }
    }

    pub(super) fn trash_current(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.file.clone() {
            self.run_file_operation(ctx, move || file_ops::trash(&path).map(Change::Trashed));
        }
    }

    pub(super) fn start_copy_picks(&mut self) {
        let paths = self.picked_files();
        if let Some(path) = paths.first() {
            self.file_controls.destination = Some((Transfer::Copy, path.clone()));
            self.file_controls.batch = Some(paths);
        }
    }
    pub(super) fn transfer_to_folder(&mut self, ctx: &egui::Context, folder: PathBuf) {
        #[cfg(mac_app_store)]
        {
            self.store.access.restore(&folder);
            if super::store_browser::denied(&folder) {
                self.request_access(folder, super::store_browser::Request::Destination);
                return;
            }
        }
        let Some((action, source)) = self.file_controls.destination.clone() else {
            return;
        };
        if let Some(paths) = self.file_controls.batch.take() {
            self.transfer_group(ctx, paths, action, folder);
            return;
        }
        self.run_file_operation(ctx, move || {
            let target = action.to_folder(&source, &folder)?;
            Ok(match action {
                Transfer::Copy => Change::Copied(target),
                Transfer::Move => Change::Relocated(source, target),
            })
        });
    }

    fn destination_picker(&mut self, ctx: &egui::Context) {
        let Some((action, source)) = &self.file_controls.destination else {
            return;
        };
        let mut selected = None;
        let mut browse = false;
        let response = egui::Modal::new("file-destination".into())
            .frame(crate::theme::floating(ctx).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.set_width(340.);
                if self.picker.is_some() {
                    ui.disable();
                }
                if let Some(paths) = &self.file_controls.batch {
                    super::panel_ui::dialog_heading(
                        ui,
                        format!("{} · {}", tr(action.label()), paths.len()),
                    );
                } else {
                    super::panel_ui::dialog_heading(ui, tr(action.label()));
                    ui.add(egui::Label::new(path_name(source)).truncate())
                        .on_hover_text(source.display().to_string());
                }
                ui.add_space(8.);
                ui.strong(tr("Favourite folders"));
                let folders = self.favourites.folders();
                if folders.is_empty() {
                    crate::i18n::paragraph(ui, "No favourite folders yet.", true);
                } else {
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() * 0.4).min(240.))
                        .show_rows(ui, 30., folders.len(), |ui, rows| {
                            for folder in &folders[rows] {
                                let full_path = crate::work::display_name(folder.as_os_str());
                                let label = match folder.parent() {
                                    Some(parent) => {
                                        format!("{}  ·  {}", path_name(folder), parent.display())
                                    }
                                    None => full_path.clone(),
                                };
                                if ui
                                    .add(ActionButton::row(Glyph::Folder, &label))
                                    .on_hover_text(&full_path)
                                    .clicked()
                                {
                                    selected = Some(folder.clone());
                                }
                            }
                        });
                }
                if let Some(error) = &self.file_controls.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    browse = ui
                        .add(ActionButton::new(Glyph::Folder, "Browse for folder…"))
                        .clicked();
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                });
            });
        if self.picker.is_some() {
            return;
        }
        if let Some(folder) = selected {
            self.transfer_to_folder(ctx, folder);
        } else if browse {
            self.pick(super::PickKind::Destination);
        } else if response.should_close() {
            self.file_controls.batch = None;
            self.file_controls.destination = None;
            self.file_controls.error = None;
        }
    }

    fn run_file_operation(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Result<Change, String> + Send + 'static,
    ) {
        self.stop_slideshow(ctx);
        self.file_controls.busy = true;
        self.file_controls.error = None;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || post(Reply::FileOperation(job())));
    }

    fn undo_trash(&mut self, ctx: &egui::Context) {
        if let Some(mut items) = self.file_controls.undo.last().cloned() {
            self.run_file_operation(ctx, move || {
                if items.len() == 1 {
                    let item = items.pop().unwrap();
                    item.restore()?;
                    return Ok(Change::Restored(item.original));
                }
                let mut restored = Vec::new();
                let mut failed = Vec::new();
                let mut errors = Vec::new();
                for item in items {
                    if let Err(e) = item.restore() {
                        errors.push(format!("{} · {e}", item.original.display()));
                        failed.push(item);
                    } else {
                        restored.push(item.original);
                    }
                }
                Ok(Change::RestoredGroup(restored, failed, errors))
            });
        }
    }

    pub(super) fn finish_file_operation(&mut self, result: Result<Change, String>) {
        self.file_controls.busy = false;
        self.clear_confirmation();
        let change = match result {
            Ok(change) => change,
            Err(error) => {
                self.file_controls.error = Some(error);
                return;
            }
        };
        self.file_controls.destination = None;
        match change {
            Change::Group(group) => self.finish_group(group),
            Change::RestoredGroup(paths, failed, mut errors) => {
                self.file_controls.undo.pop();
                self.file_controls.notice = None;
                if !failed.is_empty() {
                    self.file_controls.undo.push(failed);
                }
                let picked: Vec<_> = paths
                    .into_iter()
                    .filter(|p| self.browse.trash_picks.remove(p))
                    .collect();
                if !picked.is_empty()
                    && let Err(e) = self.browse.set_picks(&picked, true)
                {
                    errors.push(e.to_string());
                }
                if !errors.is_empty() {
                    self.file_controls.error = Some(errors.join("\n"));
                }
                self.refresh_folder();
            }
            Change::Copied(path) => {
                if self.folder.as_deref() == path.parent() {
                    self.refresh_folder();
                }
                self.report(Ok(format!("{} · {}", tr("Copied to"), path.display())));
            }
            Change::Duplicated { source, copy } => {
                let has_draft = self.metadata_changed();
                if self.file.as_ref() == Some(&source)
                    && self.picture.is_some()
                    && (self.has_pixel_edits() || self.canvas.angle != 0. || has_draft)
                {
                    self.retarget_loaded_image(&copy);
                } else {
                    self.open_file(copy);
                }
                self.refresh_folder();
            }
            Change::Relocated(old, new) => {
                self.file_controls.rename = None;
                if old == new {
                    return;
                }
                self.tools.review.relocate(&old, Some(&new));
                if let Err(e) = super::local_edits::relocate(
                    self.local.root.as_deref(),
                    &std::collections::HashMap::from([(old.clone(), Some(new.clone()))]),
                ) {
                    self.report(Err(format!("{} · {e}", tr("Saved Edit"))));
                }
                if let Err(e) = self
                    .browse
                    .relocate_group(&std::collections::HashMap::from([(
                        old.clone(),
                        Some(new.clone()),
                    )]))
                {
                    self.report(Err(e.to_string()));
                }
                if let Some(paths) = &mut self.browse.scope.selection
                    && let Some(p) = std::sync::Arc::make_mut(paths)
                        .iter_mut()
                        .find(|p| **p == old)
                {
                    *p = new.clone();
                }
                self.forget_file(&old);
                let changed_folder = old.parent() != new.parent();
                if self.file.as_ref() == Some(&old) && self.picture.is_none() {
                    self.open_file(new.clone());
                } else if self.file.as_ref() == Some(&old) {
                    if changed_folder
                        && !self.browse.scope.all_picks
                        && self.browse.scope.selection.is_none()
                        && let Some(folder) = new.parent()
                    {
                        self.index_folder(folder.to_owned());
                    }
                    self.retarget_loaded_image(&new);
                }
                if self.browse.scope.active() || self.folder.as_deref() == old.parent() {
                    self.refresh_folder();
                }
                if changed_folder {
                    self.report(Ok(format!("{} · {}", tr("Moved to"), new.display())));
                }
                self.focus_folder_file = true;
            }
            Change::Trashed(item) => {
                self.tools.review.relocate(&item.original, None);
                if self.browse.picks.contains(&item.original)
                    && self.browse.update_pick(&item.original, None).is_ok()
                {
                    self.browse.trash_picks.insert(item.original.clone());
                }
                self.after_trashing(&item.original);
                self.file_controls.undo.push(vec![item]);
                self.file_controls.notice = Some(Instant::now());
            }
            Change::Restored(path) => {
                if self.browse.trash_picks.remove(&path)
                    && let Err(e) = self.browse.update_pick(&path, Some(&path))
                {
                    self.report(Err(e.to_string()));
                }
                self.file_controls.undo.pop();
                self.file_controls.notice = None;
                if self.tools.grid.is_none() && !self.browse.scope.active() {
                    self.open_file(path);
                }
                self.refresh_folder();
            }
        }
    }

    fn retarget_loaded_image(&mut self, path: &Path) {
        // Keep the zoom, rotation and unsaved pixel edits attached to this image.
        self.file = Some(path.to_owned());
        self.image_request = self.image_request.wrapping_add(1);
        self.caption_since = Instant::now();
        let edited_draft = self.take_metadata_changes();
        self.clear_info();
        self.info.draft = edited_draft;
        if self.info.visible || self.tools.info {
            self.read_info();
        }
        self.recovery.reset();
        self.local.reset();
        self.discover_local();
        self.record_history(path);
        self.boundary_hint = None;
        self.focus_folder_file = true;
    }

    fn forget_file(&mut self, path: &Path) {
        self.folder_places.forget(path);
        self.thumbnails.remove(path);
        if let Err(e) = self.recents.forget(path) {
            eprintln!("Could not update recent images: {e}");
        }
        #[cfg(mac_app_store)]
        self.prune_access();
    }

    fn after_trashing(&mut self, path: &Path) {
        self.forget_file(path);
        if self.file.as_deref() == Some(path) {
            let next = self.neighbor(true).or_else(|| self.neighbor(false));
            self.show_after_trash(next);
        }
        if self.folder.as_deref() == path.parent() || self.browse.scope.active() {
            if self.tools.grid.is_none() {
                // The next folder scan sees the already shortened list. Remap
                // checkmarks and range anchors before removing the old rows.
                let remaining = self.entries.iter().filter(|entry| entry.path != path);
                super::picks_panel::remap(
                    &mut self.browse.panel_selection,
                    &self.entries,
                    remaining.clone(),
                );
                if let Some(editor) = &mut self.collage {
                    editor.remap_browser(&self.entries, remaining);
                }
                self.entries.retain(|entry| entry.path != path);
                if let Some(find) = &mut self.folder_find {
                    find.invalidate();
                }
            }
            self.refresh_folder();
        }
    }

    fn show_after_trash(&mut self, next: Option<PathBuf>) {
        if let Some(next) = next {
            self.load_file(next, super::TransitionStyle::Instant, true);
        } else {
            self.file = None;
            self.picture = None;
            self.clear_image_edits();
            self.clear_info();
            self.transition = None;
            self.image_request = self.image_request.wrapping_add(1);
            self.loading = false;
            self.preview_folder_image = true;
        }
    }

    pub(super) fn show_file_controls(&mut self, ctx: &egui::Context) {
        let controls = &mut self.file_controls;
        if controls.busy {
            egui::Modal::new("source-file-busy".into()).show(ctx, |ui| {
                ui.spinner();
            });
        } else if controls.group.is_some() {
            self.group_prompt(ctx);
        } else if controls.destination.is_some() {
            self.destination_picker(ctx);
        } else if let Some(rename) = &mut controls.rename {
            let response = egui::Modal::new("rename-image".into())
                .frame(crate::theme::floating(ctx).inner_margin(16))
                .show(ctx, |ui| {
                    ui.set_width(300.);
                    crate::viewer::panel_ui::dialog_heading(ui, tr("Rename image"));
                    let field = egui::TextEdit::singleline(&mut rename.stem)
                        .desired_width(225.)
                        .show(ui);
                    if rename.focus {
                        rename.focus = false;
                        field.response.request_focus();
                        let mut state = field.state;
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::select_all(
                                &field.galley,
                            )));
                        state.store(ctx, field.response.id);
                    }
                    if let Some(ext) = rename.path.extension() {
                        ui.weak(format!(
                            "The .{} extension will be kept.",
                            ext.to_string_lossy()
                        ));
                    }
                    if let Some(error) = &controls.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.horizontal_wrapped(|ui| {
                        let valid = file_ops::valid_stem(&rename.stem)
                            && rename.path.file_stem() != Some(std::ffi::OsStr::new(&rename.stem));
                        if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                            ui.close();
                        }
                        ui.add_enabled(
                            valid,
                            ActionButton::new(Glyph::Rename, "Rename").active(true),
                        )
                        .clicked()
                            || (valid
                                && field.response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    })
                    .inner
                });
            if response.inner {
                let old = rename.path.clone();
                let stem = rename.stem.clone();
                self.run_file_operation(ctx, move || {
                    file_ops::rename(&old, &stem).map(|new| Change::Relocated(old, new))
                });
            } else if response.should_close() {
                controls.rename = None;
                controls.error = None;
            }
        } else if let Some(error) = &controls.error {
            let response = egui::Modal::new("source-file-error".into())
                .frame(crate::theme::floating(ctx).inner_margin(16))
                .show(ctx, |ui| {
                    ui.set_width(320.);
                    super::panel_ui::dialog_heading(ui, tr("File"));
                    egui::ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() * 0.55)
                        .show(ui, |ui| {
                            ui.label(error);
                        });
                    super::panel_ui::close_footer(ui);
                });
            if response.should_close() {
                controls.error = None;
            }
        } else if let Some(since) = controls.notice {
            let duration = Duration::from_secs(8);
            if since.elapsed() >= duration {
                controls.notice = None;
            } else if let Some(item) = controls.undo.last() {
                let undo = egui::Area::new("trash-undo-notice".into())
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::CENTER_TOP, [0., 12.])
                    .show(ctx, |ui| {
                        crate::theme::floating(ctx)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.set_max_width(
                                        (ctx.content_rect().width() - 40.).clamp(150., 480.),
                                    );
                                    ui.add(
                                        egui::Label::new(format!(
                                            "{} · {}",
                                            tr("Moved to Trash"),
                                            if item.len() == 1 {
                                                path_name(&item[0].original)
                                            } else {
                                                item.len().to_string()
                                            }
                                        ))
                                        .truncate(),
                                    );
                                    ui.add(ActionButton::new(Glyph::Undo, "Undo")).clicked()
                                })
                                .inner
                            })
                            .inner
                    })
                    .inner;
                ctx.request_repaint_after(duration.saturating_sub(since.elapsed()));
                if undo {
                    self.undo_trash(ctx);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenQueue, work};

    #[test]
    fn removing_an_image_follows_sort_order_and_handles_folder_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c] = ["A.png", "B.png", "C.png"].map(|name| dir.path().join(name));
        for file in [&a, &b, &c] {
            image::RgbaImage::new(1, 1).save(file).unwrap();
        }
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx);
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.recents = Default::default();
        viewer.folder = Some(dir.path().to_path_buf());
        for (old, looping, expected) in [(&b, false, &c), (&c, false, &b), (&c, true, &a)] {
            viewer.entries = work::folder(dir.path()).unwrap();
            viewer.file = Some(old.clone());
            viewer.loop_browsing = looping;
            viewer.after_trashing(old);
            assert_eq!(viewer.file.as_ref(), Some(expected));
            assert!(viewer.entries.iter().all(|e| e.path != *old));
        }
        viewer.entries.retain(|e| e.path == a);
        viewer.after_trashing(&a);
        assert!(viewer.file.is_none());
        assert!(viewer.picture.is_none());
        assert!(!viewer.loading);
        viewer.finish_file_operation(Ok(Change::Restored(a.clone())));
        assert_eq!(viewer.file, Some(a));
    }

    #[test]
    fn trashing_an_earlier_photo_keeps_checks_and_anchor_on_the_same_file() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        v.folder = Some(dir.path().to_path_buf());
        for name in ["a.png", "b.png", "c.png"] {
            let p = dir.path().join(name);
            if name != "a.png" {
                image::RgbaImage::new(8, 8).save(&p).unwrap();
            }
            v.entries.push(work::Entry::selected(p));
        }
        v.file = Some(dir.path().join("a.png"));
        assert!(v.pick_row(1, true, egui::Modifiers::NONE));
        let selected = |v: &Viewer| {
            v.browse
                .panel_selection
                .indices
                .iter()
                .map(|i| v.entries[*i].name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(selected(&v), ["b.png"]);
        v.after_trashing(&dir.path().join("a.png"));
        assert_eq!(selected(&v), ["b.png"]);
        assert_eq!(v.browse.panel_selection.anchor, Some(0));
        v.after_trashing(&dir.path().join("b.png"));
        assert!(selected(&v).is_empty());
        assert_eq!(v.browse.panel_selection.anchor, None);
    }
}
