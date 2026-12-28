//! Work on a snapshot of the grid in display order. Report partial failures and
//! update browsing state once, after the last file has been processed.
use super::{
    ActionButton, Change, FileAction, Glyph, Transfer, Trashed, Viewer, egui, file_ops, path_name,
    tr,
};
use std::{collections::HashMap, path::PathBuf, time::Instant};

pub(super) struct Prompt {
    paths: Vec<PathBuf>,
    rename: bool,
    name: String,
    focus: bool,
}

#[derive(Default)]
pub(in crate::viewer) struct Group {
    total: usize,
    changes: HashMap<PathBuf, Option<PathBuf>>,
    trashed: Vec<Trashed>,
    errors: Vec<String>,
}

enum Job {
    Rename(String),
    Trash,
    Transfer(Transfer, PathBuf),
}

fn stem(name: &str, i: usize, len: usize) -> String {
    if len == 1 {
        name.trim().into()
    } else {
        format!("{} {:03}", name.trim(), i + 1)
    }
}

fn execute(paths: Vec<PathBuf>, job: Job) -> Group {
    let mut group = Group {
        total: paths.len(),
        ..Default::default()
    };
    for (i, path) in paths.into_iter().enumerate() {
        let result = match &job {
            Job::Rename(name) => file_ops::rename(&path, &stem(name, i, group.total)).map(Some),
            Job::Transfer(action, folder) => action.to_folder(&path, folder).map(Some),
            Job::Trash => file_ops::trash(&path).map(|item| {
                group.trashed.push(item);
                None
            }),
        };
        match result {
            Ok(new)
                if !matches!(job, Job::Transfer(Transfer::Copy, _))
                    && new.as_ref() != Some(&path) =>
            {
                group.changes.insert(path, new);
            }
            Ok(_) => (),
            Err(e) => group.errors.push(format!("{} · {e}", path.display())),
        }
    }
    group
}

impl Viewer {
    pub(in crate::viewer) fn manage_selection(&mut self, kind: FileAction, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        if self.file_controls.modal_open()
            || self.saving_image
            || self.editing_image
            || self.info.saving
        {
            return;
        }
        match kind {
            FileAction::Transfer(action) => {
                self.file_controls.destination = Some((action, first.clone()));
                self.file_controls.batch = Some(paths);
            }
            FileAction::Rename | FileAction::Trash => {
                let name = if paths.len() == 1 {
                    first
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                } else {
                    String::new()
                };
                self.file_controls.group = Some(Prompt {
                    paths,
                    rename: matches!(kind, FileAction::Rename),
                    name,
                    focus: true,
                });
            }
            _ => (),
        }
    }

    pub(super) fn group_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.file_controls.group.as_mut() else {
            return;
        };
        let mut confirm = false;
        let (title, icon) = if prompt.rename {
            ("Rename…", Glyph::Rename)
        } else {
            ("Move to Trash", Glyph::Trash)
        };
        let count = prompt.paths.len();
        let modal = egui::Modal::new("selected-files".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width(354.);
                crate::viewer::panel_ui::dialog_heading(ui, format!("{} · {count}", tr(title)));
                if prompt.rename {
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut prompt.name)
                            .hint_text(tr("Name"))
                            .desired_width(f32::INFINITY),
                    );
                    if prompt.focus {
                        input.request_focus();
                        prompt.focus = false;
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 220.).clamp(66., 210.))
                    .show_rows(ui, 22., count, |ui, range| {
                        for i in range {
                            let path = &prompt.paths[i];
                            let label = if prompt.rename {
                                let ext = path
                                    .extension()
                                    .map(|s| format!(".{}", s.to_string_lossy()))
                                    .unwrap_or_default();
                                format!(
                                    "{}  →  {}{ext}",
                                    path_name(path),
                                    stem(&prompt.name, i, count)
                                )
                            } else {
                                path.display().to_string()
                            };
                            ui.add(egui::Label::new(&label).truncate())
                                .on_hover_text(format!("{}\n{label}", path.display()));
                        }
                    });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                    confirm = ui
                        .add_enabled(
                            !prompt.rename
                                || (file_ops::valid_stem(prompt.name.trim())
                                    && (count > 1
                                        || prompt.paths[0].file_stem()
                                            != Some(std::ffi::OsStr::new(prompt.name.trim())))),
                            ActionButton::new(icon, title).active(true),
                        )
                        .clicked();
                });
            });
        if confirm {
            let p = self.file_controls.group.take().unwrap();
            if p.rename {
                self.run_file_operation(ctx, move || {
                    Ok(Change::Group(execute(p.paths, Job::Rename(p.name))))
                });
            } else if !self
                .file
                .as_ref()
                .is_some_and(|path| p.paths.contains(path))
                || !self.guard_edits(crate::viewer::Destination::TrashGroup(p.paths.clone()))
            {
                self.trash_group(ctx, p.paths);
            }
        } else if modal.should_close() {
            self.file_controls.group = None;
        }
    }

    pub(in crate::viewer) fn trash_group(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.run_file_operation(ctx, move || Ok(Change::Group(execute(paths, Job::Trash))));
    }

    pub(super) fn transfer_group(
        &mut self,
        ctx: &egui::Context,
        paths: Vec<PathBuf>,
        action: Transfer,
        folder: PathBuf,
    ) {
        self.run_file_operation(ctx, move || {
            Ok(Change::Group(execute(paths, Job::Transfer(action, folder))))
        });
    }

    pub(super) fn finish_group(&mut self, mut group: Group) {
        let message = format!(
            "{} · {} / {}",
            tr("Selection"),
            group.total - group.errors.len(),
            group.total
        );
        let changes = &group.changes;
        if !changes.is_empty() {
            if let Err(e) = super::super::local_edits::relocate(self.local.root.as_deref(), changes)
            {
                group.errors.push(e.to_string());
            }
            for (old, new) in changes {
                self.tools.review.relocate(old, new.as_deref());
                self.thumbnails.remove(old);
                if new.is_none() && self.browse.picks.contains(old) {
                    self.browse.trash_picks.insert(old.clone());
                }
            }
            if let Some(grid) = &mut self.tools.grid {
                grid.scope.remap_selection(changes);
            }
            self.folder_places.forget_group(changes);
            if let Err(e) = self.recents.forget_group(changes) {
                group.errors.push(e.to_string());
            }
            if let Err(e) = self.browse.relocate_group(changes) {
                group.errors.push(e.to_string());
            }
            if let Some(current) = self.file.as_ref().and_then(|path| changes.get(path)) {
                if let Some(new) = current {
                    if !self.browse.scope.all_picks
                        && self.browse.scope.selection.is_none()
                        && let Some(parent) = new.parent()
                        && self.folder.as_deref() != Some(parent)
                    {
                        self.index_folder(parent.to_owned());
                    }
                    if self.picture.is_some() {
                        self.retarget_loaded_image(new);
                    } else {
                        self.load_file(new.clone(), crate::viewer::TransitionStyle::Instant, true);
                    }
                } else {
                    let at = self.current_index().unwrap_or(0).min(self.entries.len());
                    let next = self.entries[at..]
                        .iter()
                        .chain(self.entries[..at].iter().rev())
                        .find(|e| !e.directory && !changes.contains_key(&e.path))
                        .map(|e| e.path.clone());
                    self.show_after_trash(next);
                }
            }
            #[cfg(mac_app_store)]
            self.prune_access();
        }
        let show_undo = !group.trashed.is_empty();
        if show_undo {
            self.file_controls.undo.push(group.trashed);
            self.file_controls.notice = Some(Instant::now());
        }
        if let Some(grid) = &mut self.tools.grid {
            grid.selection.clear();
        }
        self.refresh_folder();
        if !group.errors.is_empty() {
            self.file_controls.error = Some(format!("{message}\n{}", group.errors.join("\n")));
        } else if !show_undo {
            self.report(Ok(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    #[ignore = "uses the desktop user's native Trash with disposable test images"]
    fn group_trash_and_undo_restore_a_selection_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["first", "second", "third"].map(|name| {
            let path = dir.path().join(format!(
                "Seyir {} {name}.png",
                dir.path().file_name().unwrap().to_string_lossy()
            ));
            image::RgbaImage::new(5, 9).save(&path).unwrap();
            path
        });
        let wait = |v: &mut Viewer, n| {
            let before = Instant::now();
            while v.loading || v.file_controls.busy || v.entries.len() != n {
                v.receive(&ctx);
                assert!(
                    v.file_controls.error.is_none(),
                    "{:?}",
                    v.file_controls.error
                );
                assert!(before.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        v.open_input(&ctx, paths.to_vec());
        wait(&mut v, 3);
        v.browse.set_picks(&paths, true).unwrap();
        v.toggle_grid();
        v.trash_group(&ctx, paths[..2].to_vec());
        wait(&mut v, 1);
        assert_eq!(v.file.as_ref(), Some(&paths[2]));
        assert_eq!(v.file_controls.undo.len(), 1);
        assert!(v.file_controls.notice.is_some() && v.status.is_empty());
        assert!(!paths[0].exists() && !paths[1].exists());
        v.undo_trash(&ctx);
        wait(&mut v, 3);
        assert_eq!(v.picked_files(), paths);
        assert!(paths.iter().all(|p| p.exists()));
        assert!(v.file_controls.undo.is_empty());
    }

    #[test]
    fn rename_move_keep_picks_and_edits_and_report_partial_failure() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["first.png", "second.png"].map(|s| {
            let p = dir.path().join(s);
            image::RgbaImage::new(5, 9).save(&p).unwrap();
            p
        });
        v.open_input(&ctx, paths.to_vec());
        let before = Instant::now();
        while v.loading {
            v.receive(&ctx);
            assert!(before.elapsed() < Duration::from_secs(4));
            std::thread::sleep(Duration::from_millis(2));
        }
        v.canvas.angle = 90.;
        v.browse.set_picks(&paths, true).unwrap();
        v.toggle_grid();
        let names = ["Trip 001.png", "Trip 002.png"].map(|s| dir.path().join(s));
        v.finish_file_operation(Ok(Change::Group(execute(
            paths.to_vec(),
            Job::Rename("Trip".into()),
        ))));
        assert!(
            names
                .iter()
                .all(|p| p.exists() && v.browse.picks.contains(p))
        );
        assert!(paths.iter().all(|p| !p.exists()));
        assert_eq!(v.file, Some(names[0].clone()));
        assert_eq!(v.canvas.angle, 90.);
        assert_eq!(v.browse.scope.selection.as_deref().unwrap(), &names);
        let collision = out.path().join("Trip 002.png");
        std::fs::write(&collision, b"keep").unwrap();
        let group = execute(
            names.to_vec(),
            Job::Transfer(Transfer::Move, out.path().to_owned()),
        );
        assert_eq!(group.errors.len(), 1);
        v.finish_file_operation(Ok(Change::Group(group)));
        let moved = out.path().join("Trip 001.png");
        assert_eq!(v.file.as_ref(), Some(&moved));
        assert_eq!(v.canvas.angle, 90.);
        assert!(v.browse.picks.contains(&moved) && v.browse.picks.contains(&names[1]));
        assert_eq!(std::fs::read(&collision).unwrap(), b"keep");
        assert!(v.file_controls.error.take().is_some());
        assert!(!v.status.starts_with("Selection"));
        v.manage_selection(FileAction::Trash, vec![moved.clone(), names[1].clone()]);
        assert!(v.file_controls.group.is_some() && !v.file_controls.busy);
        assert!(moved.exists() && names[1].exists());
        v.file_controls.group = None;
        v.toggle_grid();
        assert_eq!(
            v.browse.scope.selection.as_deref().unwrap(),
            &[moved, names[1].clone()]
        );
    }
}
