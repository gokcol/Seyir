//! Portable Adjust Image projects. They deliberately have no backing image
//! path: exporting or replacing a JPEG must never overwrite a project.
use super::{
    Decoded, Destination, PickKind, Picker, Reply, Viewer, image_edit::CropSession, load_texture,
    path_name, post,
};
use crate::{canvas, crop::editable, i18n::tr, metadata::Revision};
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

pub(super) const SAVE: &str = "Save Edit Project…";
pub(super) const WARNING: &str =
    "Edit projects include the photo before adjustments, even in areas you covered or blurred.";
pub(super) const CHANGED: &str = "The project changed on disk. Save a copy with a new name.";

pub(super) fn default_folder() -> PathBuf {
    directories::UserDirs::new()
        .map(|d| {
            d.picture_dir()
                .map(Path::to_owned)
                .unwrap_or_else(|| d.home_dir().join("Pictures"))
        })
        .unwrap_or_else(|| PathBuf::from("Pictures"))
        .join("Seyir Edits")
}

pub(super) struct Document {
    pub path: PathBuf,
    saved: Weak<Decoded>,
    // Re-edit shares this immutable source across Apply and Undo. Resize,
    // Flip and other pixel operations start a distinct, flattened group.
    base: Weak<Decoded>,
    revision: Revision,
}

pub(super) struct Opened {
    document: Document,
    result: Arc<Decoded>,
    editor: Box<CropSession>,
    offer: Option<super::recovery::Draft>,
}

fn revision(path: &Path) -> Option<Revision> {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| Revision::from(&m))
}

impl Document {
    // Two saves can look identical but have different hidden layers. Bind
    // recovery to the actual project revision, not its flattened preview.
    pub(super) fn draft_prefix(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        self.revision.hash(&mut hash);
        format!(
            "project-{:016x}-{:016x}-",
            super::local_edits::fingerprint(&self.path),
            hash.finish()
        )
    }

    pub(super) fn same_group(&self, session: &CropSession) -> bool {
        std::ptr::eq(self.base.as_ptr(), Arc::as_ptr(&session.preview))
    }
}

fn load(ctx: &egui::Context, path: PathBuf, max_side: u32) -> Result<Opened, String> {
    let before =
        revision(&path).ok_or_else(|| tr("Unable to open the edit project.").to_owned())?;
    let (pixels, selection) = editable::open_project(&path, ctx)?;
    if revision(&path).as_ref() != Some(&before) {
        return Err(tr(CHANGED).into());
    }
    let rendered = selection.apply_areas(canvas::oriented_pixels(&pixels, selection.angle())?);
    let base = Arc::new(Decoded {
        pixels,
        format: "Seyir".into(),
    });
    let preview = super::Loaded::new(base.clone(), max_side);
    let texture = load_texture(
        ctx,
        "edit project",
        preview.preview.as_ref().unwrap_or(&base.pixels),
    );
    let result = Arc::new(Decoded {
        pixels: rendered,
        format: "Seyir".into(),
    });
    Ok(Opened {
        document: Document {
            path,
            saved: Arc::downgrade(&result),
            base: Arc::downgrade(&base),
            revision: before,
        },
        result,
        editor: Box::new(CropSession::restored(base, texture, selection)),
        offer: None,
    })
}

impl Viewer {
    pub(super) fn project_current(&self) -> bool {
        self.canvas.angle == 0.
            && self.edit_project.as_ref().is_some_and(|doc| {
                self.picture.as_ref().is_some_and(|(picture, _)| {
                    std::ptr::eq(doc.saved.as_ptr(), Arc::as_ptr(picture))
                })
            })
    }

    pub(super) fn can_save_project(&self) -> bool {
        self.can_reedit() && self.picker.is_none() && self.slideshow.is_none()
    }

    // Check the filesystem when leaving or recovering, never on each frame.
    pub(super) fn saved_project_changed(&self) -> bool {
        self.project_current()
            && self
                .edit_project
                .as_ref()
                .is_some_and(|doc| revision(&doc.path).as_ref() != Some(&doc.revision))
    }

    fn project_filename(&self, folder: &Path) -> String {
        if let Some(doc) = &self.edit_project
            && let Some((_, session)) = &self.edit_history.editable
            && (!doc.same_group(session)
                || revision(&doc.path).is_some_and(|current| current != doc.revision))
        {
            return super::sharing::suggest_name(
                &doc.path,
                Some(folder),
                "seyir",
                false,
                super::Size::Original,
            );
        }
        let stem = self
            .edit_project
            .as_ref()
            .map(|d| d.path.as_path())
            .or(self.file.as_deref())
            .and_then(Path::file_stem)
            .unwrap_or("Photo".as_ref())
            .to_string_lossy();
        format!("{stem}.seyir")
    }

    pub(super) fn project_picker(&mut self, save: bool) {
        if self.picker.is_some() || (save && !self.can_save_project()) {
            return;
        }
        let folder = self.edit_folder();
        #[cfg(mac_app_store)]
        self.store.access.restore(&folder);
        let mut dialog = rfd::AsyncFileDialog::new()
            .add_filter("Seyir", &["seyir"])
            .set_title(crate::i18n::native(if save {
                SAVE
            } else {
                "Open Edit Project…"
            }));
        // Only create our own default. A missing custom folder could be a
        // disconnected drive. Never silently recreate its mount point.
        if save && self.extras.appearance.edit_folder.is_none() && !folder.exists() {
            let _ = std::fs::create_dir_all(&folder);
        }
        if folder.is_dir() {
            dialog = dialog.set_directory(&folder);
        } else if let Some(parent) = folder.ancestors().skip(1).find(|p| p.is_dir()) {
            dialog = dialog.set_directory(parent);
        }
        if save {
            dialog = dialog.set_file_name(self.project_filename(&folder));
        }
        let file = Box::pin(async move {
            let handle = if save {
                dialog.save_file().await
            } else {
                dialog.pick_file().await
            };
            handle.map(|f| vec![f.path().to_owned()])
        });
        self.picker = Some(Picker {
            kind: if save {
                PickKind::EditSave
            } else {
                PickKind::EditOpen
            },
            file,
        });
    }

    pub(super) fn choose_edit_folder(&mut self, folder: PathBuf) {
        #[cfg(mac_app_store)]
        if let Err(e) = self.store.access.remember(&folder, true) {
            self.report(Err(e.to_string()));
            return;
        }
        self.set_edit_folder(Some(folder));
    }

    pub(super) fn save_edit_project(&mut self, ctx: &egui::Context, path: PathBuf) {
        if !self.can_save_project() {
            return;
        }
        let Some((_, session)) = self.edit_history.editable.as_ref() else {
            return;
        };
        let target = revision(&path);
        if let (Some(doc), Some(existing)) = (&self.edit_project, &target)
            && (path == doc.path || existing == &doc.revision)
        {
            if !doc.same_group(session) {
                self.report(Err(tr("Choose a new filename.").into()));
                return;
            }
            if existing != &doc.revision {
                self.report(Err(tr(CHANGED).into()));
                return;
            }
        }
        let session = session.snapshot();
        let token = self.image_request;
        let send = post(self.sender.clone(), ctx.clone());
        let replace = path.extension().is_some() && target.is_some();
        let language = crate::i18n::current();
        self.saving_image = true;
        std::thread::spawn(move || {
            language.activate();
            let result = if replace && revision(&path) != target {
                Err(tr(CHANGED).into())
            } else {
                editable::save_project(path, &session.preview.pixels, &session.selection, replace)
            };
            send(Reply::SavedProject(token, result));
        });
    }

    pub(super) fn finish_project_save(
        &mut self,
        ctx: &egui::Context,
        result: Result<PathBuf, String>,
    ) {
        self.saving_image = false;
        match result {
            Ok(path) => {
                let Some(revision) = revision(&path) else {
                    self.report(Err(tr(CHANGED).into()));
                    return;
                };
                self.recovery.reset();
                self.report(Ok(format!(
                    "{} · {}",
                    tr("Edit project saved"),
                    path_name(&path)
                )));
                if let Some((picture, session)) = &mut self.edit_history.editable {
                    // Re-editing immediately should match reopening the file.
                    // Never lock the working copy when a save fails or is cancelled.
                    editable::lock_project_areas(&mut session.selection);
                    self.edit_project = Some(Document {
                        revision,
                        path,
                        saved: picture.clone(),
                        base: Arc::downgrade(&session.preview),
                    });
                }
                if self.pending_leave.is_some() {
                    self.continue_leaving(ctx);
                }
            }
            Err(e) => self.report(Err(e)),
        }
    }

    pub(super) fn load_edit_project(&mut self, ctx: &egui::Context, path: PathBuf) {
        let token = self.image_request;
        let max_side = self.max_texture_side;
        let send = post(self.sender.clone(), ctx.clone());
        let ctx = ctx.clone();
        let language = crate::i18n::current();
        let recovery = self.recovery.root.clone().filter(|_| !self.browse.private);
        self.editing_image = true;
        std::thread::spawn(move || {
            language.activate();
            let opened = load(&ctx, path, max_side).map(|mut opened| {
                if let Some(root) = recovery {
                    opened.offer = super::recovery::find_project(&root, &opened.document);
                }
                Box::new(opened)
            });
            send(Reply::OpenedProject(token, opened));
        });
    }

    pub(super) fn open_edit_project(&mut self, ctx: &egui::Context, path: PathBuf) {
        if !self.guard_edits(Destination::EditProject(path.clone())) {
            self.load_edit_project(ctx, path);
        }
    }

    pub(super) fn finish_project_open(
        &mut self,
        ctx: &egui::Context,
        result: Result<Box<Opened>, String>,
    ) {
        self.editing_image = false;
        // Closing while loading can arm the quit-after-Apply flag. A failed
        // open must not leave that request attached to the next photo edit.
        self.preview_exit = None;
        match result {
            Ok(opened) => {
                let Opened {
                    document,
                    result,
                    editor,
                    offer,
                } = *opened;
                self.show_paste(ctx, result.clone());
                self.edit_project = Some(document);
                self.edit_history.editable = Some((Arc::downgrade(&result), editor));
                if offer.is_some() && !self.browse.private {
                    // Show the saved image first. Never silently apply a draft.
                    self.recovery.offer = offer;
                } else {
                    self.reedit(ctx);
                }
            }
            Err(e) => self.report(Err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crop::CropSelection,
        i18n::Language,
        viewer::{
            PreviewExit,
            image_edit::click_dialog,
            light_color::Adjustments,
            region_effect::{Mode, RegionEffect},
        },
    };
    use image::{Rgba, RgbaImage};
    use std::{
        fs,
        time::{Duration, Instant},
    };

    fn wait(v: &mut Viewer, ctx: &egui::Context) {
        let start = Instant::now();
        while v.saving_image || (v.editing_image && !v.region_editor_open()) {
            v.receive(ctx);
            assert!(start.elapsed() < Duration::from_secs(5), "{}", v.status);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn open(ctx: &egui::Context, path: &Path) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let pixels = RgbaImage::from_fn(100, 80, |x, _| Rgba([x as u8, 20, 10, 255]));
        let mut edit = CropSelection::new(0.);
        edit.set_effect(RegionEffect::new(ctx, &pixels, 0., Mode::Mono).unwrap());
        edit.start_full(false);
        editable::save_project(path.to_owned(), &pixels, &edit, false).unwrap();
        v.open_edit_project(ctx, path.to_owned());
        wait(&mut v, ctx);
        assert!(v.region_editor_open() && v.project_current());
        v.finish_preview_exit(ctx, false);
        assert!(v.can_save_project());
        v
    }

    #[test]
    fn startup_and_finder_open_the_same_project_once_in_the_editor() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Calico.SEYIR");
        drop(open(&ctx, &path));
        // Launch Services can supply the same document as an argument and
        // through application:openFiles: before the first window update.
        let queue = crate::OpenQueue::default();
        queue.lock().unwrap().extend([path.clone(), path.clone()]);
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            queue.clone(),
        );
        let mut frame = eframe::Frame::_new_kittest();
        let mut tick = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 760.),
                    )),
                    ..Default::default()
                },
                |ctx| eframe::App::update(v, ctx, &mut frame),
            )
        };
        let _ = tick(&mut v);
        assert!(
            !v.loading && v.file.is_none(),
            "Project sent to the image decoder"
        );
        wait(&mut v, &ctx);
        let output = tick(&mut v);
        assert!(queue.lock().unwrap().is_empty());
        assert!(v.region_editor_open() && v.project_current() && v.collage.is_none());
        assert_eq!(v.edit_project.as_ref().unwrap().path, path);
        assert!(crate::crop::command_position(&output, "1. Black & White").is_some());
        v.finish_preview_exit(&ctx, false);
        let _ = tick(&mut v);
        assert!(!v.editing_image && !v.error);
    }

    #[test]
    fn a_mixed_project_batch_leaves_the_current_picture_alone() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("Photo.seyir");
        let mut v = open(&ctx, &project);
        let photo = folder.path().join("Photo.png");
        RgbaImage::new(8, 8).save(&photo).unwrap();
        for batch in [
            vec![photo.clone(), project.clone()],
            vec![project.clone(), photo],
            vec![project, folder.path().join("Other.seyir")],
        ] {
            v.open_input(&ctx, batch);
            assert_eq!(v.status, tr("Open one .seyir project at a time."));
            assert!(v.project_current() && !v.loading && !v.editing_image && v.collage.is_none());
        }
    }

    #[test]
    fn a_new_group_after_flip_saves_a_copy_and_undo_restores_project_identity() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Photo.seyir");
        let mut v = open(&ctx, &path);
        let original = fs::read(&path).unwrap();
        v.flip_image(&ctx, true);
        wait(&mut v, &ctx);
        assert!(v.image_changed() && !v.can_save_project());
        v.step_edit_history(false);
        assert!(v.project_current() && !v.image_changed());
        assert_eq!(v.project_filename(folder.path()), "Photo.seyir");
        v.step_edit_history(true);
        let flipped = v.picture.as_ref().unwrap().0.pixels.clone();
        v.start_adjust(&ctx, true);
        let selection = &mut v.crop.as_mut().unwrap().selection;
        selection.recover_color(&ctx, Adjustments::presets()[2].1);
        click_dialog(&mut v, &ctx, Viewer::show_crop, tr("Apply all changes"));
        wait(&mut v, &ctx);
        assert!(v.can_save_project() && v.image_changed());
        let copy = folder.path().join(v.project_filename(folder.path()));
        assert_ne!(copy, path);
        v.save_edit_project(&ctx, path.clone());
        wait(&mut v, &ctx);
        assert!(v.error && v.image_changed());
        assert_eq!(fs::read(&path).unwrap(), original);
        v.save_edit_project(&ctx, copy.clone());
        wait(&mut v, &ctx);
        assert!(v.project_current() && !v.image_changed());
        assert_eq!(editable::open_project(&copy, &ctx).unwrap().0, flipped);
    }

    #[test]
    fn reediting_locks_positions_only_after_a_successful_project_save() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Portrait.seyir");
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.accept_paste(
            &ctx,
            RgbaImage::from_pixel(100, 80, Rgba([90, 10, 80, 255])),
        );
        v.start_region_effect(&ctx, Mode::Mono);
        click_dialog(&mut v, &ctx, Viewer::show_crop, tr("Apply all changes"));
        wait(&mut v, &ctx);
        let snapshot = |v: &Viewer| {
            let (_, session) = v.edit_history.editable.as_ref().unwrap();
            let mut bytes = Vec::new();
            editable::write(&mut bytes, &session.preview.pixels, &session.selection).unwrap();
            bytes
        };
        let before = snapshot(&v);
        v.save_edit_project(&ctx, path.with_extension("png"));
        wait(&mut v, &ctx);
        assert!(v.error && !v.project_current());
        assert_eq!(snapshot(&v), before);
        v.save_edit_project(&ctx, path.clone());
        wait(&mut v, &ctx);
        assert!(v.project_current() && !v.image_changed());
        let saved = fs::read(path).unwrap();
        assert_ne!(before, saved);
        assert_eq!(snapshot(&v), saved);
        v.reedit(&ctx);
        let selection = &v.crop.as_ref().unwrap().selection;
        assert_eq!(selection.pending_crop([100, 80]), (false, None));
    }

    #[test]
    fn changed_project_requires_a_new_path_before_leaving() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Family.seyir");
        let mut v = open(&ctx, &path);
        let replacement = RgbaImage::from_pixel(64, 64, Rgba([1, 2, 3, 255]));
        let mut next = CropSelection::new(0.);
        next.set_effect(RegionEffect::new(&ctx, &replacement, 0., Mode::Blur).unwrap());
        editable::save_project(path.clone(), &replacement, &next, true).unwrap();
        assert!(v.guard_edits(Destination::Close));
        v.save_edit_project(&ctx, path.clone());
        wait(&mut v, &ctx);
        assert!(v.error && !v.closing && v.pending_leave.is_some());
        assert_eq!(editable::open_project(&path, &ctx).unwrap().0, replacement);
        let copy = folder.path().join(v.project_filename(folder.path()));
        assert_ne!(copy, path);
        v.save_edit_project(&ctx, copy.clone());
        wait(&mut v, &ctx);
        assert!(v.closing && v.pending_leave.is_none());
        assert_eq!(
            editable::open_project(&copy, &ctx).unwrap().0.dimensions(),
            (100, 80)
        );
    }

    #[test]
    fn project_worker_errors_use_the_viewer_language_and_do_not_arm_quit() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Photo.seyir");
        let mut v = open(&ctx, &path);
        Language::Turkish.activate();
        v.save_edit_project(&ctx, path.with_extension("png"));
        wait(&mut v, &ctx);
        assert_eq!(v.status, tr("Choose a .seyir file."));
        let bad = folder.path().join("Damaged.seyir");
        fs::write(&bad, b"SEYAREA1damaged").unwrap();
        v.open_edit_project(&ctx, bad);
        v.preview_exit = Some(PreviewExit::Applying);
        wait(&mut v, &ctx);
        assert_eq!(v.status, tr("Unable to open the edit project."));
        assert!(v.preview_exit.is_none() && v.project_current());
        Language::English.activate();
    }
}
