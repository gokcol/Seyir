//! Crash-only checkpoints. Leave the original and manually saved versions alone.
//! File handles are locked for the lifetime of an editor so a second window
//! never offers or prunes work still in progress.
use super::{light_color::Adjustments, *};
use crate::crop::{CropDraft, CropSelection, editable};
use crate::theme;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    sync::{
        OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

const AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const LIMIT: u64 = 256 * 1024 * 1024;
const COUNT: usize = 3;
const IDLE: Duration = Duration::from_secs(2);
const FAILED: &str = "Could not recover edits.";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct Draft {
    path: PathBuf,
    file: File,
}

impl Draft {
    fn remove(self) {
        drop(self.file);
        let _ = fs::remove_file(self.path);
    }
}

// Only inspect files in our own directory, never follow symlinks. Limit
// abandoned drafts independently of any windows still editing their photos.
fn sweep(root: &Path, keep_bytes: u64, keep_count: usize, prefix: Option<&str>) -> Option<Draft> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(time) = meta.modified() else { continue };
        if path.extension().is_some_and(|e| e == "draft") {
            entries.push((time, meta.len(), path));
        } else if path.extension().is_some_and(|e| e == "part")
            && time.elapsed().is_ok_and(|d| d > Duration::from_secs(3600))
        {
            let _ = fs::remove_file(path);
        }
    }
    entries.sort_unstable_by_key(|(t, _, _)| std::cmp::Reverse(*t));
    let (mut bytes, mut count) = (keep_bytes, keep_count);
    let mut found = None;
    for (time, len, path) in entries {
        let Ok(file) = File::options().read(true).write(true).open(&path) else {
            continue;
        };
        if crate::path_list::try_lock(&file).is_err() {
            continue;
        }
        let draft = Draft { path, file };
        if count >= COUNT
            || len > LIMIT - bytes
            || SystemTime::now()
                .duration_since(time)
                .is_ok_and(|age| age > AGE)
        {
            draft.remove();
            continue;
        }
        count += 1;
        bytes += len;
        if found.is_none()
            && prefix.is_some_and(|s| {
                draft
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(s))
            })
        {
            found = Some(draft);
        }
    }
    found
}

pub(super) fn cleanup(root: &Path) {
    sweep(root, 0, 0, None);
}

pub(super) fn find_project(root: &Path, doc: &edit_project::Document) -> Option<Draft> {
    sweep(root, 0, 0, Some(&doc.draft_prefix()))
}

// Reuse the saved-version fingerprint. Don't scan a large decoded image for
// its checksum if no interrupted edit exists for this path.
pub(super) fn find(
    root: &Path,
    path: &Path,
    original: &Decoded,
    checked: Option<&Path>,
) -> Option<Draft> {
    let key = format!("{:016x}-", local_edits::fingerprint(path));
    if !fs::read_dir(root)
        .ok()?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(&key))
    {
        return None;
    }
    let location = checked
        .map(Path::to_owned)
        .unwrap_or_else(|| local_edits::location(root, path, original));
    let prefix = format!("{}-", location.file_stem()?.to_str()?);
    sweep(root, 0, 0, Some(&prefix))
}

// A closed lasso can contain up to 4096 normalized points.
// Each freehand crop can have up to 4096 points.
const MAX_HEADER: usize = 8 * 1024 * 1024;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
enum Stage {
    Photo,
    Light(Adjustments),
    Crop(CropDraft),
    Area,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    stage: Stage,
    pixels: bool,
}

#[derive(Default)]
struct Journal {
    path: OnceLock<PathBuf>,
    cancelled: AtomicBool,
    current: Mutex<Option<Draft>>,
}

impl Journal {
    fn clear(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(draft) = self.current.lock().unwrap().take() {
            draft.remove();
        }
    }
}

struct Save {
    root: PathBuf,
    path: PathBuf,
    // Only an area composition made on the saved project base can omit pixels.
    project: Option<(String, bool)>,
    original: Arc<Decoded>,
    base: Arc<Decoded>,
    stage: Stage,
    editor: CropSelection,
    journal: Arc<Journal>,
}

struct Bounded<'a> {
    writer: &'a mut File,
    remaining: u64,
    cancelled: &'a AtomicBool,
}

impl Write for Bounded<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > self.remaining || self.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::other("Checkpoint cancelled"));
        }
        let n = self.writer.write(data)?;
        self.remaining -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

impl Save {
    fn write(self) -> Result<()> {
        let journal = &self.journal;
        if journal.cancelled.load(Ordering::Acquire) {
            return Ok(());
        }
        fs::create_dir_all(&self.root)?;
        let path = journal.path.get_or_init(|| {
            if let Some((prefix, _)) = &self.project {
                return self
                    .root
                    .join(format!("{prefix}{:016x}.draft", fastrand::u64(..)));
            }
            let p = local_edits::location(&self.root, &self.path, &self.original);
            self.root.join(format!(
                "{}-{:016x}.draft",
                p.file_stem().unwrap().to_string_lossy(),
                fastrand::u64(..)
            ))
        });
        if journal.cancelled.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut temp = tempfile::Builder::new()
            .suffix(".part")
            .tempfile_in(&self.root)?;
        let pixels = self.project.as_ref().map_or_else(
            || !Arc::ptr_eq(&self.base, &self.original),
            |(_, reuse_base)| !reuse_base,
        );
        let header = serde_json::to_vec(&Header {
            stage: self.stage,
            pixels,
        })?;
        if header.len() > MAX_HEADER {
            return Err(FAILED.into());
        }
        let mut out = Bounded {
            writer: temp.as_file_mut(),
            remaining: LIMIT,
            cancelled: &journal.cancelled,
        };
        out.write_all(b"SEYDRF01")?;
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        editable::write_draft(out, pixels.then_some(&self.base.pixels), &self.editor)?;
        temp.as_file().sync_all()?;
        let bytes = temp.as_file().metadata()?.len();
        crate::path_list::try_lock(temp.as_file())?;
        {
            let mut current = journal.current.lock().unwrap();
            if journal.cancelled.load(Ordering::Acquire) {
                return Ok(());
            }
            // Windows can reject replacement of an open checkpoint. Publish a
            // fresh, locked sibling first and retire the old one only on success.
            #[cfg(windows)]
            let next = self.root.join(format!(
                "{}-{:016x}.draft",
                path.file_stem().unwrap().to_string_lossy(),
                fastrand::u64(..)
            ));
            #[cfg(windows)]
            let path = if current.is_some() { &next } else { path };
            let file = temp.persist(path)?;
            #[cfg(windows)]
            if let Some(previous) = current.take() {
                previous.remove();
            }
            *current = Some(Draft {
                path: path.clone(),
                file,
            });
        }
        sweep(&self.root, bytes, 1, None);
        Ok(())
    }
}

pub(super) struct Restored {
    loaded: Option<Loaded>,
    editor: CropSelection,
    stage: Stage,
}

fn read(file: &mut File, ctx: &egui::Context, source: &Decoded, max_side: u32) -> Result<Restored> {
    let mut signature = [0; 8];
    file.read_exact(&mut signature)?;
    let mut len = [0; 4];
    file.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if &signature != b"SEYDRF01" || len > MAX_HEADER || file.metadata()?.len() > LIMIT {
        return Err(FAILED.into());
    }
    let mut data = vec![0; len];
    file.read_exact(&mut data)?;
    let Header { stage, pixels } = serde_json::from_slice(&data)?;
    let (image, mut editor) = editable::read_draft(
        file,
        ctx,
        (!pixels).then_some(&source.pixels),
        stage == Stage::Area,
    )?;
    if let Stage::Crop(crop) = &stage
        && !editor.restore_draft(crop.clone())
    {
        return Err(FAILED.into());
    }
    let loaded = image.map(|pixels| {
        Loaded::new(
            Arc::new(Decoded {
                pixels,
                format: source.format.clone(),
            }),
            max_side,
        )
    });
    Ok(Restored {
        loaded,
        editor,
        stage,
    })
}

struct Stamp {
    picture: Weak<Decoded>,
    base: Weak<Decoded>,
    stage: Stage,
    angle: f32,
    revision: u64,
    due: Option<Instant>,
}

pub(super) struct Recovery {
    pub root: Option<PathBuf>,
    pub offer: Option<Draft>,
    writer: Option<Latest<Save>>,
    journal: Arc<Journal>,
    stamp: Option<Stamp>,
}

impl Recovery {
    pub(super) fn new() -> Self {
        Self {
            root: crate::path_list::config_path("photo-recovery"),
            offer: None,
            writer: None,
            journal: Default::default(),
            stamp: None,
        }
    }
    fn clear(&mut self) {
        if self.stamp.take().is_some() || self.journal.path.get().is_some() {
            self.journal.clear();
            self.journal = Default::default();
        }
    }
    pub(super) fn reset(&mut self) {
        self.clear();
        self.offer = None;
    }
}

impl Viewer {
    pub(super) fn checkpoint(&mut self, ctx: &egui::Context, now: Instant) {
        if self.browse.private {
            self.recovery.reset();
            return;
        }
        if self.recovery.root.is_none()
            || self.loading
            || self.saving_image
            || self.info.saving
            || (self.editing_image && self.crop.is_none())
        {
            return;
        }
        let project = self.edit_project.as_ref().filter(|_| self.file.is_none());
        let path = self.file.as_ref().or_else(|| project.map(|doc| &doc.path));
        let (Some(path), Some(original), Some((picture, _))) =
            (path, &self.original, &self.picture)
        else {
            return;
        };
        if crate::archive::parent(path).is_some() {
            return;
        }
        let dirty = self.image_changed();
        let mut base = picture;
        let mut angle = self.canvas.angle;
        let mut stage = Stage::Photo;
        let mut revision = 0;
        let mut areas = None;
        // If the last action applied an editable group, recover the group
        // itself, not a flattened bitmap which would prevent further edits.
        let applied = dirty && self.can_reedit();
        let session = self.crop.as_ref().or_else(|| {
            self.edit_history
                .editable
                .as_ref()
                .filter(|_| applied)
                .map(|(_, s)| &**s)
        });
        if let Some(crop) = session {
            let selection = &crop.selection;
            let (changed, ready) =
                selection.pending_crop([crop.preview.pixels.width(), crop.preview.pixels.height()]);
            if changed && ready.is_none() {
                return;
            }
            if (changed || dirty && (selection.reopened() || applied)) && selection.is_area_editor()
            {
                stage = Stage::Area;
                base = &crop.preview;
                angle = selection.angle();
                revision = selection.recovery_revision();
                areas = Some(selection);
            } else if changed {
                stage = Stage::Crop(selection.draft());
            }
        }
        if !dirty && stage == Stage::Photo {
            self.recovery.clear();
            return;
        }
        if ctx.input(|i| i.pointer.primary_down()) {
            return;
        }
        let r = &mut self.recovery;
        if !r.stamp.as_ref().is_some_and(|s| {
            s.picture.as_ptr() == Arc::as_ptr(picture)
                && s.base.as_ptr() == Arc::as_ptr(base)
                && s.stage == stage
                && s.angle == angle
                && s.revision == revision
        }) {
            r.stamp = Some(Stamp {
                picture: Arc::downgrade(picture),
                base: Arc::downgrade(base),
                stage: stage.clone(),
                angle,
                revision,
                due: Some(now + IDLE),
            });
        }
        let Some(stamp) = &mut r.stamp else { return };
        let Some(due) = stamp.due else { return };
        if due > now {
            ctx.request_repaint_after(due - now);
            return;
        }
        stamp.due = None;
        let job = Save {
            root: r.root.clone().unwrap(),
            path: path.clone(),
            project: project.map(|doc| {
                (
                    doc.draft_prefix(),
                    stage == Stage::Area && session.is_some_and(|s| doc.same_group(s)),
                )
            }),
            original: original.clone(),
            base: base.clone(),
            stage,
            editor: areas.map_or_else(|| CropSelection::new(angle), CropSelection::editable_copy),
            journal: r.journal.clone(),
        };
        r.writer
            .get_or_insert_with(|| {
                Latest::start(|save: Save| {
                    // A failed save never replaces the last complete checkpoint.
                    if let Err(err) = save.write() {
                        eprintln!("Could not save recovery checkpoint: {err}");
                    }
                })
            })
            .submit(job);
    }

    fn can_recover(&self) -> bool {
        !self.browse.private
            && !self.loading
            && self.can_transform_image()
            && !self.has_pixel_edits()
            && self.canvas.angle == 0.
            && self.original.is_some()
    }

    fn recover(&mut self, ctx: &egui::Context) {
        if !self.can_recover() {
            return;
        }
        if self.saved_project_changed() {
            self.report(Err(tr(edit_project::CHANGED).into()));
            return;
        }
        let source = if self.file.is_none() && self.project_current() {
            self.edit_history
                .editable
                .as_ref()
                .map(|(_, session)| session.preview.clone())
        } else {
            self.original.clone()
        };
        let (Some(source), Some(mut draft)) = (source, self.recovery.offer.take()) else {
            return;
        };
        self.stop_slideshow(ctx);
        self.editing_image = true;
        let id = self.image_request;
        let send = post(self.sender.clone(), ctx.clone());
        let ctx = ctx.clone();
        let max = self.max_texture_side;
        std::thread::spawn(move || {
            let restored = read(&mut draft.file, &ctx, &source, max).ok().map(Box::new);
            send(Reply::Recovered(id, draft, restored));
        });
    }

    pub(super) fn finish_recovery(
        &mut self,
        ctx: &egui::Context,
        draft: Draft,
        restored: Option<Box<Restored>>,
    ) {
        self.editing_image = false;
        if !self.can_recover() {
            return;
        }
        // Loading a draft runs off the UI thread. The saved project may
        // have been replaced between choosing Recover and receiving it.
        if self.saved_project_changed() {
            self.report(Err(tr(edit_project::CHANGED).into()));
            return;
        }
        let Some(restored) = restored else {
            if self.file.is_none() && self.project_current() {
                self.reedit(ctx);
            }
            self.report(Err(tr(FAILED).to_string()));
            return;
        };
        self.recovery.clear();
        let _ = self.recovery.journal.path.set(draft.path.clone());
        *self.recovery.journal.current.lock().unwrap() = Some(draft);
        let Restored {
            loaded,
            editor,
            stage,
        } = *restored;
        if loaded.is_none() && stage == Stage::Area && self.file.is_none() && self.project_current()
        {
            self.reedit(ctx);
            if let Some(session) = &mut self.crop {
                let mut recovered = editor;
                recovered.recover_project(&session.selection);
                session.selection = recovered;
            }
            ctx.request_repaint();
            return;
        }
        if let Some(loaded) = loaded {
            self.receive_image_edit(ctx, Ok(loaded), false);
        }
        let before = self.canvas.angle;
        self.canvas.angle = editor.initial_angle();
        self.finish_edit_controls(ctx, before, None);
        match stage {
            Stage::Area | Stage::Crop(_) => {
                if let Some((base, texture)) = self.picture.clone() {
                    self.crop = Some(image_edit::CropSession::restored(base, texture, editor));
                    self.editing_image = true;
                }
            }
            Stage::Light(values) => {
                self.start_light_color(ctx);
                if let Some(crop) = &mut self.crop {
                    crop.selection.recover_color(ctx, values);
                }
            }
            Stage::Photo => {}
        }
        ctx.request_repaint();
    }

    pub(super) fn recovery_prompt(&mut self, ctx: &egui::Context) {
        if self.recovery.offer.is_none()
            || !self.can_recover()
            || self.image_dialog_open()
            || self.settings_open
            || self.tools.grid.is_some()
            || self.slideshow.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        egui::Area::new("photo-recovery".into())
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::CENTER_TOP, [0., 68.])
            .fade_in(theme::smooth(ctx))
            .show(ctx, |ui| {
                theme::floating(ctx).show(ui, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 48.).clamp(160., 440.));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Undo, "Recover edits").active(true))
                            .clicked()
                        {
                            self.recover(ctx);
                        }
                        if ui.add(ActionButton::new(Glyph::Trash, "Discard")).clicked()
                            && let Some(draft) = self.recovery.offer.take()
                        {
                            draft.remove();
                            if self.file.is_none() && self.project_current() {
                                self.reedit(ctx);
                            }
                        }
                        if panel_ui::close_button(ui).clicked() {
                            self.recovery.offer = None;
                            if self.file.is_none() && self.project_current() {
                                self.reedit(ctx);
                            }
                        }
                    });
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::Mode;

    fn wait(v: &mut Viewer, ctx: &egui::Context, done: impl Fn(&Viewer) -> bool) {
        let start = Instant::now();
        while !done(v) {
            v.receive(ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open(ctx: &egui::Context, folder: &Path) -> Viewer {
        let path = folder.join("photo.png");
        if !path.exists() {
            RgbaImage::from_fn(68, 52, |x, y| image::Rgba([x as u8, y as u8, 33, 255]))
                .save(&path)
                .unwrap();
        }
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.recovery.root = Some(folder.join("recovery"));
        v.local.root = Some(folder.join("versions"));
        v.open_input(ctx, vec![path]);
        wait(&mut v, ctx, |v| !v.loading);
        assert!(v.picture.is_some());
        v
    }

    fn save(v: &mut Viewer, ctx: &egui::Context) -> PathBuf {
        let now = Instant::now();
        v.checkpoint(ctx, now);
        v.checkpoint(ctx, now + IDLE);
        // The worker publishes the file before it finishes sweeping old drafts.
        // Simulate process exit only after it releases its last journal handle.
        wait(v, ctx, |v| {
            Arc::strong_count(&v.recovery.journal) == 1
                && v.recovery.journal.current.lock().unwrap().is_some()
        });
        v.recovery
            .journal
            .current
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .path
            .clone()
    }

    fn open_project(ctx: &egui::Context, path: &Path, private: bool) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.browse.private = private;
        v.recovery.root = Some(path.parent().unwrap().join("recovery"));
        v.open_edit_project(ctx, path.to_owned());
        wait(&mut v, ctx, |v| v.edit_project.is_some());
        assert!(v.project_current());
        v
    }

    fn project_fixture(ctx: &egui::Context, path: &Path) -> RgbaImage {
        let base = RgbaImage::from_fn(120, 96, |x, y| image::Rgba([x as u8, y as u8, 216, 255]));
        let mut edit = CropSelection::new(0.);
        edit.set_effect(region_effect::RegionEffect::new(ctx, &base, 0., Mode::Color).unwrap());
        edit.start_full(true);
        edit.recover_color(ctx, Adjustments::local([0, 12, 0, 0, 0]));
        editable::save_project(path.to_owned(), &base, &edit, false).unwrap();
        base
    }

    fn change_project(v: &mut Viewer, ctx: &egui::Context) {
        let edit = &mut v.crop.as_mut().unwrap().selection;
        edit.recover_color(ctx, Adjustments::local([0, 53, 0, 0, 0]));
        assert!(edit.pending_crop([120, 96]).0);
    }

    #[test]
    fn project_recovery_is_explicit_undoable_and_keeps_the_unflattened_base() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Clouds.seyir");
        let base = project_fixture(&ctx, &path);
        let saved = fs::read(&path).unwrap();
        let mut v = open_project(&ctx, &path, false);
        let before = v.picture.as_ref().unwrap().0.pixels.clone();
        change_project(&mut v, &ctx);
        let after = v.crop.as_ref().unwrap().selection.apply_areas(base.clone());
        assert_ne!(before, after);
        let draft = save(&mut v, &ctx);
        assert!(draft.metadata().unwrap().len() < 4096);
        assert!(open_project(&ctx, &path, false).recovery.offer.is_none());
        drop(v);
        let mut v = open_project(&ctx, &path, false);
        assert!(v.recovery.offer.is_some() && v.crop.is_none());
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, before);
        v.recover(&ctx);
        wait(&mut v, &ctx, |v| v.crop.is_some());
        let crop = v.crop.as_mut().unwrap();
        assert_eq!(crop.preview.pixels, base);
        assert_eq!(crop.selection.apply_areas(base.clone()), after);
        assert!(crop.selection.pending_crop([120, 96]).0);
        crop.selection.step_area(&ctx, false);
        assert_eq!(crop.selection.apply_areas(base.clone()), before);
        assert!(!crop.selection.pending_crop([120, 96]).0);
        crop.selection.step_area(&ctx, true);
        assert_eq!(crop.selection.apply_areas(base.clone()), after);
        assert_eq!(fs::read(&path).unwrap(), saved);
        image_edit::click_dialog(&mut v, &ctx, Viewer::show_crop, tr("Apply all changes"));
        wait(&mut v, &ctx, |v| !v.editing_image);
        assert!(v.can_save_project() && v.image_changed());
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, after);
        v.save_edit_project(&ctx, path.clone());
        wait(&mut v, &ctx, |v| !v.saving_image);
        assert!(v.project_current() && !draft.exists());
        let (original, edit) = editable::open_project(&path, &ctx).unwrap();
        assert_eq!(original, base);
        assert_eq!(edit.apply_areas(original), after);
    }

    #[test]
    fn recovery_after_apply_keeps_the_project_editable() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Applied.seyir");
        let base = project_fixture(&ctx, &path);
        let mut v = open_project(&ctx, &path, false);
        let before = v.picture.as_ref().unwrap().0.pixels.clone();
        change_project(&mut v, &ctx);
        image_edit::click_dialog(&mut v, &ctx, Viewer::show_crop, tr("Apply all changes"));
        wait(&mut v, &ctx, |v| !v.editing_image);
        let applied = v.picture.as_ref().unwrap().0.pixels.clone();
        assert_ne!(applied, before);
        save(&mut v, &ctx);
        drop(v);

        let mut v = open_project(&ctx, &path, false);
        assert!(v.recovery.offer.is_some());
        v.recover(&ctx);
        wait(&mut v, &ctx, |v| v.crop.is_some());
        let crop = v.crop.as_mut().unwrap();
        assert_eq!(crop.preview.pixels, base);
        assert_eq!(crop.selection.apply_areas(base.clone()), applied);
        crop.selection.step_area(&ctx, false);
        assert_eq!(crop.selection.apply_areas(base), before);
    }

    #[test]
    fn recovery_rechecks_the_project_when_the_worker_returns() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Moved.seyir");
        project_fixture(&ctx, &path);
        let mut v = open_project(&ctx, &path, false);
        change_project(&mut v, &ctx);
        let draft = save(&mut v, &ctx);
        drop(v);
        let mut v = open_project(&ctx, &path, false);
        v.recover(&ctx);
        assert!(v.editing_image);
        fs::rename(&path, dir.path().join("previous.seyir")).unwrap();
        wait(&mut v, &ctx, |v| !v.editing_image);
        assert!(v.error && v.crop.is_none() && draft.exists());
        assert!(!path.exists());
    }

    #[test]
    fn private_or_replaced_projects_never_load_the_old_draft() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tree.seyir");
        project_fixture(&ctx, &path);
        let mut v = open_project(&ctx, &path, false);
        change_project(&mut v, &ctx);
        let draft = save(&mut v, &ctx);
        drop(v);
        let mut private = open_project(&ctx, &path, true);
        assert!(private.recovery.offer.is_none());
        change_project(&mut private, &ctx);
        private.checkpoint(&ctx, Instant::now());
        assert!(private.recovery.stamp.is_none() && draft.exists());
        drop(private);
        let mut offered = open_project(&ctx, &path, false);
        assert!(offered.recovery.offer.is_some());
        // Even a byte-for-byte replacement can have a different revision.
        fs::rename(&path, dir.path().join("previous.seyir")).unwrap();
        project_fixture(&ctx, &path);
        offered.recover(&ctx);
        assert!(offered.error && offered.crop.is_none());
        drop(offered);
        let v = open_project(&ctx, &path, false);
        assert!(v.recovery.offer.is_none() && v.crop.is_some());
    }

    #[test]
    fn interruption_recovers_the_editable_selection_and_preserves_the_original() {
        let ctx = egui::Context::default();
        let tmp = tempfile::tempdir().unwrap();
        let mut v = open(&ctx, tmp.path());
        let path = v.file.clone().unwrap();
        let bytes = fs::read(&path).unwrap();
        v.start_region_effect(&ctx, Mode::Mono);
        let base = v.original.clone().unwrap();
        let applied = v
            .crop
            .as_ref()
            .unwrap()
            .selection
            .apply_areas(base.pixels.clone());
        assert_ne!(applied, base.pixels);
        let draft = save(&mut v, &ctx);
        assert!(fs::metadata(&draft).unwrap().len() < 2048);
        // A live window owns its checkpoint. Simulate interruption by dropping
        // the viewer without eframe's normal on_exit callback.
        assert!(find(draft.parent().unwrap(), &path, &base, None).is_none());
        drop(v);
        let mut v = open(&ctx, tmp.path());
        wait(&mut v, &ctx, |v| v.recovery.offer.is_some());
        assert!(!v.image_changed());
        v.recover(&ctx);
        wait(&mut v, &ctx, |v| v.crop.is_some());
        assert!(v.region_editor_open());
        let restored = &v.crop.as_ref().unwrap().selection;
        assert_eq!(restored.apply_areas(base.pixels.clone()), applied);
        v.clear_image_edits();
        assert!(!draft.exists());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn drafts_are_debounced_private_and_cancellable_even_after_dispatch() {
        let ctx = egui::Context::default();
        let tmp = tempfile::tempdir().unwrap();
        let mut v = open(&ctx, tmp.path());
        let root = v.recovery.root.clone().unwrap();
        v.canvas.angle = 30.;
        let now = Instant::now();
        v.checkpoint(&ctx, now);
        v.canvas.angle = 50.;
        v.checkpoint(&ctx, now + IDLE);
        assert!(v.recovery.writer.is_none());
        v.browse.private = true;
        v.checkpoint(&ctx, now + 2 * IDLE);
        assert!(!root.exists());
        v.browse.private = false;
        let draft = save(&mut v, &ctx);
        let cancelled = v.recovery.journal.clone();
        let pending = Save {
            root: root.clone(),
            path: v.file.clone().unwrap(),
            project: None,
            original: v.original.clone().unwrap(),
            base: v.original.clone().unwrap(),
            editor: CropSelection::new(20.),
            stage: Stage::Photo,
            journal: cancelled,
        };
        v.browse.private = true;
        v.checkpoint(&ctx, Instant::now());
        pending.write().unwrap();
        assert!(!draft.exists());
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    }

    #[test]
    fn color_preview_restores_over_applied_pixels_and_rejects_replaced_source() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = open(&ctx, tmp.path());
        let path = v.file.clone().unwrap();
        let original = v.original.clone().unwrap();
        let pixels = RgbaImage::from_pixel(31, 42, image::Rgba([33, 44, 55, 123]));
        let base = Arc::new(Decoded {
            pixels,
            format: "PNG".into(),
        });
        v.receive_image_edit(&ctx, Ok(Loaded::new(base.clone(), 200)), false);
        v.canvas.angle = 90.;
        let values = Adjustments::local([10, 22, 30, -42, 11]);
        v.start_light_color(&ctx);
        v.crop
            .as_mut()
            .unwrap()
            .selection
            .recover_color(&ctx, values);
        let draft = save(&mut v, &ctx);
        drop(v);
        let mut changed = Decoded {
            pixels: original.pixels.clone(),
            format: "PNG".into(),
        };
        changed.pixels[(1, 1)].0[0] += 1;
        assert!(find(draft.parent().unwrap(), &path, &changed, None).is_none());
        let mut v = open(&ctx, tmp.path());
        wait(&mut v, &ctx, |v| v.recovery.offer.is_some());
        v.recover(&ctx);
        wait(&mut v, &ctx, |v| v.region_editor_open());
        assert_eq!(
            v.crop.as_ref().unwrap().selection.global_color().unwrap().0,
            values
        );
        assert_eq!(v.canvas.angle, 90.);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, base.pixels);
        v.crop = None;
        v.editing_image = false;
        v.step_edit_history(false);
        v.step_edit_history(false);
        assert!(!v.image_changed());
        v.checkpoint(&ctx, Instant::now());
        assert!(!draft.exists());
    }

    #[test]
    fn repeated_checkpoints_restore_only_the_latest_completed_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = open(&ctx, tmp.path());
        let source = v.original.clone().unwrap();
        let photo = v.file.clone().unwrap();
        let root = v.recovery.root.clone().unwrap();
        for angle in [1., 10., 27., 36.] {
            v.canvas.angle = angle;
            assert!(save(&mut v, &ctx).is_file());
        }
        drop(v);
        let mut draft = find(&root, &photo, &source, None).unwrap();
        assert_eq!(
            read(&mut draft.file, &ctx, &source, 100)
                .unwrap()
                .editor
                .angle(),
            36.
        );
        draft.remove();
        assert!(find(&root, &photo, &source, None).is_none());
    }

    #[test]
    fn relocation_rekeys_the_draft_and_preserves_the_independent_saved_version() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = open(&ctx, tmp.path());
        let old = v.file.clone().unwrap();
        let original = v.original.clone().unwrap();
        let manual = local_edits::location(v.local.root.as_ref().unwrap(), &old, &original);
        fs::create_dir_all(manual.parent().unwrap()).unwrap();
        fs::write(&manual, b"saved separately").unwrap();
        v.canvas.angle = -90.;
        let before = save(&mut v, &ctx);
        let next = old.with_file_name("renamed.png");
        fs::rename(&old, &next).unwrap();
        v.finish_file_operation(Ok(files::Change::Relocated(old.clone(), next.clone())));
        assert!(!before.exists());
        let after = save(&mut v, &ctx);
        assert!(!manual.exists());
        let manual = local_edits::location(v.local.root.as_ref().unwrap(), &next, &original);
        drop(v);
        let root = after.parent().unwrap();
        assert!(find(root, &old, &original, None).is_none());
        let mut draft = find(root, &next, &original, None).unwrap();
        let loaded = read(&mut draft.file, &ctx, &original, 100).unwrap();
        assert_eq!(loaded.editor.angle(), -90.);
        assert!(loaded.loaded.is_none());
        draft.remove();
        assert_eq!(fs::read(manual).unwrap(), b"saved separately");
    }

    #[test]
    fn corrupt_drafts_are_not_applied_and_retention_is_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let unrelated = root.join("leave-me.txt");
        fs::write(&unrelated, b"safe").unwrap();
        for i in 0..8 {
            fs::write(root.join(format!("{i}.draft")), b"broken").unwrap();
        }
        let old = File::create(root.join("old.draft")).unwrap();
        old.set_modified(SystemTime::now() - AGE - IDLE).unwrap();
        drop(old);
        sweep(root, 0, 0, None);
        assert!(!root.join("old.draft").exists());
        assert_eq!(fs::read_dir(root).unwrap().count(), COUNT + 1);
        let mut file = File::open(&unrelated).unwrap();
        let source = Decoded {
            pixels: RgbaImage::new(1, 1),
            format: "PNG".into(),
        };
        assert!(read(&mut file, &egui::Context::default(), &source, 1024).is_err());
        sweep(root, LIMIT, 1, None);
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
        assert!(unrelated.exists());
    }
}
