//! Small local crash journals. Photos stay in the source project or at their
//! original paths. Portable .seyir files never use these local references.
use super::super::remember;
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant, SystemTime},
};
#[derive(Serialize, Deserialize)]
enum Source {
    Local(PathBuf),
    Embedded(usize),
}
#[derive(Serialize, Deserialize)]
struct Draft {
    plan: Plan,
    jpeg: bool,
    links: Vec<Source>,
    project: Option<(PathBuf, Option<SystemTime>)>,
}
#[derive(Default)]
pub(super) struct Journal {
    // Kept separate until restoration succeeds. Closing the dialog must
    // never silently delete a recoverable draft from an unplugged drive.
    failed: Option<PathBuf>,
    file: Option<PathBuf>,
    source: Option<(PathBuf, Option<SystemTime>, Vec<PathBuf>)>,
    next: Option<Instant>,
    recorded: Option<(Plan, bool)>,
}
pub(in crate::viewer) fn latest() -> Option<PathBuf> {
    let folder = crate::path_list::config_path("collage-recovery")?;
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|f| {
            f.file_name().to_string_lossy().starts_with("draft-")
                && f.path().extension().is_some_and(|e| e == "json")
        })
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
        .map(|f| f.path())
}
impl Journal {
    pub(super) fn clear(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = fs::remove_file(file);
        }
        self.recorded = None;
        self.next = None;
    }
    pub(super) fn saved(&mut self, path: &Path, plan: &Plan) {
        self.clear();
        self.source = Some((
            path.to_owned(),
            fs::metadata(path).and_then(|m| m.modified()).ok(),
            plan.photos.iter().map(|p| p.path.clone()).collect(),
        ));
    }
    fn snapshot(&self, plan: &Plan, jpeg: bool) -> Draft {
        let links = plan
            .photos
            .iter()
            .map(|p| {
                if let Some((_, _, paths)) = &self.source
                    && let Some(i) = paths.iter().position(|q| q == &p.path)
                {
                    return Source::Embedded(i);
                }
                Source::Local(p.path.clone())
            })
            .collect();
        Draft {
            plan: plan.clone(),
            jpeg,
            links,
            project: self.source.as_ref().map(|(p, t, _)| (p.clone(), *t)),
        }
    }
}
pub(super) struct Restored {
    plan: Plan,
    jpeg: bool,
    source: Option<project::Opened>,
    path: PathBuf,
}
fn restore(path: PathBuf) -> Result<Restored, String> {
    restore_from(path, None)
}
fn restore_from(path: PathBuf, folder: Option<&Path>) -> Result<Restored, String> {
    let error = || tr("Cannot recover collage").to_owned();
    let mut draft: Draft = remember::read(&path).ok_or_else(error)?;
    if !project::valid(&draft.plan) || draft.links.len() != draft.plan.photos.len() {
        return Err(error());
    }
    let source = if draft.links.iter().any(|l| matches!(l, Source::Embedded(_))) {
        let (mut original, stamp) = draft.project.ok_or_else(error)?;
        if !original.is_file()
            && let Some(folder) = folder
        {
            original = folder.join(original.file_name().ok_or_else(error)?);
        }
        if !original.is_absolute()
            || fs::metadata(&original).and_then(|m| m.modified()).ok() != stamp
        {
            return Err(error());
        }
        Some(project::open(original)?)
    } else {
        None
    };
    for (slot, link) in draft.plan.photos.iter_mut().zip(draft.links) {
        slot.path = match link {
            Source::Local(p) if p.is_absolute() && crate::archive::source(&p).is_file() => p,
            Source::Local(p) if p.is_absolute() && folder.is_some() => {
                let replacement = folder
                    .ok_or_else(error)?
                    .join(p.file_name().ok_or_else(error)?);
                if !decode::recognized_path(&replacement) || !replacement.is_file() {
                    return Err(error());
                }
                replacement
            }
            Source::Embedded(i) => source
                .as_ref()
                .and_then(|s| s.plan.photos.get(i))
                .ok_or_else(error)?
                .path
                .clone(),
            _ => return Err(error()),
        }
    }
    Ok(Restored {
        plan: draft.plan,
        jpeg: draft.jpeg,
        source,
        path,
    })
}
impl Editor {
    pub(super) fn resolve_failed_recovery(&mut self, ctx: &egui::Context) -> bool {
        let Some(path) = self.journal.failed.clone() else {
            return false;
        };
        if self.task.is_some() {
            return false;
        }
        let mut close = false;
        let modal = egui::Modal::new("collage-recovery".into()).show(ctx, |ui| {
            ui.set_max_width(400.);
            ui.strong(tr("Cannot recover collage"));
            if let Some(Err(err)) = &self.message
                && err != tr("Cannot recover collage")
            {
                ui.label(err);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Retry")).clicked() {
                    let p = path.clone();
                    self.start(ctx, move || {
                        restore(p).map(|r| Completed::Recovered(Box::new(r)))
                    });
                }
                if ui.button(tr("Open Folder…")).clicked() {
                    let p = path.clone();
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title(crate::i18n::native("Open Folder…"))
                        .pick_folder()
                    {
                        self.start(ctx, move || {
                            restore_from(p, Some(&folder))
                                .map(|r| Completed::Recovered(Box::new(r)))
                        });
                    }
                }
                if ui.button(tr("Discard")).clicked() {
                    match fs::remove_file(&path) {
                        Ok(()) => close = true,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => close = true,
                        Err(e) => self.message = Some(Err(e.to_string())),
                    }
                }
                close |= ui.button(tr("Cancel")).clicked();
            });
        });
        close || modal.should_close()
    }
    pub(super) fn autosave(&mut self, ctx: &egui::Context) {
        if self.journal.failed.is_some() {
            return;
        }
        if self.plan.photos.is_empty() || !self.changed() {
            self.journal.clear();
            return;
        }
        let j = &mut self.journal;
        if j.recorded
            .as_ref()
            .is_some_and(|(p, j)| p == &self.plan && *j == self.jpeg)
        {
            return;
        }
        let due = *j
            .next
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(900));
        if due > Instant::now() || ctx.input(|i| i.pointer.primary_down()) {
            ctx.request_repaint_after(
                due.saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(100)),
            );
            return;
        }
        if j.file.is_none() {
            j.file = crate::path_list::config_path("collage-recovery")
                .map(|d| d.join(format!("draft-{:016x}.json", fastrand::u64(..))));
        }
        if let Some(path) = &j.file {
            let draft = j.snapshot(&self.plan, self.jpeg);
            if let Err(e) = remember::write(path, &draft) {
                self.message = Some(Err(e.to_string()));
                j.next = Some(Instant::now() + Duration::from_secs(8));
                return;
            }
            j.recorded = Some((draft.plan, self.jpeg));
        }
        j.next = None;
    }
    pub(super) fn restored(&mut self, r: Restored) {
        if let Some(opened) = r.source {
            self.journal.saved(&opened.document.path, &opened.plan);
            self.sources = Some(opened.sources);
        }
        self.journal.failed = None;
        self.journal.file = Some(r.path);
        self.plan = r.plan;
        self.jpeg = r.jpeg;
        self.select_one(0);
        self.sync();
    }
    pub(in crate::viewer) fn discard_draft(&mut self) {
        self.journal.clear();
    }
}
impl Viewer {
    pub(in crate::viewer) fn recover_collage(&mut self, ctx: &egui::Context) {
        if self.browse.private || self.collage.is_some() {
            return;
        }
        if let Some(file) = self.extras.draft.clone() {
            let mut editor = Editor::new(ctx, vec![]);
            editor.journal.failed = Some(file.clone());
            editor.start(ctx, move || {
                restore(file).map(|r| Completed::Recovered(Box::new(r)))
            });
            self.collage = Some(editor);
        }
    }
}

#[test]
fn recover_loose_photos_then_reordered_embedded_photos() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let mut plan = Plan::default();
    let photos = ["a.png", "b.png"].map(|name| {
        let p = root.join(name);
        image::RgbaImage::from_pixel(16, 12, image::Rgba([30, 45, 180, 255]))
            .save(&p)
            .unwrap();
        p
    });
    plan.add(photos.to_vec());
    let mut j = Journal::default();
    let file = root.join("draft.json");
    remember::write(&file, &j.snapshot(&plan, true)).unwrap();
    let loaded = restore(file.clone()).unwrap();
    assert!(loaded.plan == plan && loaded.jpeg);
    let moved = root.join("new");
    fs::create_dir(&moved).unwrap();
    let replacement = moved.join("a.png");
    fs::rename(&photos[0], &replacement).unwrap();
    assert!(restore(file.clone()).is_err());
    let relocated = restore_from(file.clone(), Some(&moved)).unwrap();
    assert_eq!(relocated.plan.photos[0].path, replacement);
    fs::rename(&replacement, &photos[0]).unwrap();
    let proj = root.join("original.seyir");
    project::save(proj.clone(), plan, false, None).unwrap();
    let mut doc = project::open(proj.clone()).unwrap();
    j.saved(&proj, &doc.plan);
    doc.plan.photos.swap(0, 1);
    doc.plan.photos[0].text.words = "Changed".into();
    remember::write(&file, &j.snapshot(&doc.plan, true)).unwrap();
    drop(doc);
    let recovered = restore(file.clone()).unwrap();
    assert_eq!(recovered.plan.photos[0].text.words, "Changed");
    assert!(recovered.plan.photos[0].path.ends_with("b.png"));
    assert!(recovered.plan.photos[0].path.is_file());
    fs::remove_file(proj).unwrap();
    assert!(restore(file.clone()).is_err());
    j.file = Some(file.clone());
    j.clear();
    assert!(!file.exists());
}
