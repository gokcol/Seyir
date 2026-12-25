//! User-initiated folder collections. A checksum only shortlists candidates.
//! The final comparison reads both files and no command here writes to either.
use super::panel_ui::{ActionButton, Glyph};
use super::{Viewer, browse::Scope, work};
use crate::{decode, i18n::tr};
use eframe::egui;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc,
    },
};

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    count: AtomicUsize,
    skipped: AtomicUsize,
}

impl Progress {
    fn check(&self) -> io::Result<()> {
        if self.stop.load(Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
    fn skip(&self) {
        self.skipped.fetch_add(1, Relaxed);
    }
}

#[path = "similar.rs"]
mod similar;
type Groups = Vec<Vec<PathBuf>>;
type Result = io::Result<Groups>;

fn checksum(path: &Path, p: &Progress) -> io::Result<u32> {
    let mut input = File::open(path)?;
    let mut buffer = [0u8; 65536];
    let mut hash = crc32fast::Hasher::new();
    loop {
        p.check()?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            return Ok(hash.finalize());
        }
        hash.update(&buffer[..n]);
    }
}
fn identical(a: &Path, b: &Path, p: &Progress) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut left, mut right) = ([0u8; 65536], [0u8; 65536]);
    loop {
        p.check()?;
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right[..1])? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}
fn scan(folder: &Path, recursive: bool, duplicates: bool, p: &Progress) -> Result {
    let mut todo = vec![folder.to_owned()];
    let mut photos = Vec::new();
    let mut sizes = BTreeMap::<u64, Vec<PathBuf>>::new();
    while let Some(dir) = todo.pop() {
        p.check()?;
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == folder => return Err(e),
            Err(_) => {
                p.skip();
                continue;
            }
        };
        for item in entries {
            p.check()?;
            let Ok(item) = item else {
                p.skip();
                continue;
            };
            let path = item.path();
            let Ok(kind) = item.file_type() else {
                p.skip();
                continue;
            };
            if kind.is_symlink() || item.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            if decode::online_only(&path) {
                p.skip();
                continue;
            }
            if kind.is_dir() {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if item
                        .metadata()
                        .is_ok_and(|m| m.file_attributes() & 0x400 != 0)
                    {
                        continue;
                    }
                }
                if recursive {
                    todo.push(path)
                }
                continue;
            }
            if !kind.is_file() || !decode::recognized_path(&path) {
                continue;
            }
            p.count.fetch_add(1, Relaxed);
            if duplicates {
                if let Ok(m) = item.metadata()
                    && m.len() > 0
                {
                    sizes.entry(m.len()).or_default().push(path)
                } else {
                    p.skip()
                }
            } else {
                photos.push(path)
            }
        }
    }
    if !duplicates {
        photos.sort();
        return Ok(if photos.is_empty() {
            vec![]
        } else {
            vec![photos]
        });
    }
    let mut groups = Vec::new();
    for paths in sizes.into_values().filter(|g| g.len() > 1) {
        let mut candidates = BTreeMap::<u32, Groups>::new();
        for path in paths {
            p.check()?;
            let Ok(key) = checksum(&path, p) else {
                p.skip();
                continue;
            };
            let bucket = candidates.entry(key).or_default();
            let mut found = false;
            for group in bucket.iter_mut() {
                match identical(&group[0], &path, p) {
                    Ok(true) => {
                        group.push(path.clone());
                        found = true;
                        break;
                    }
                    Ok(false) => {}
                    Err(_) => p.skip(),
                }
            }
            if !found {
                bucket.push(vec![path]);
            }
        }
        for mut group in candidates.into_values().flatten().filter(|g| g.len() > 1) {
            group.sort();
            groups.push(group);
        }
    }
    p.check()?;
    Ok(groups)
}

#[derive(Default)]
pub(super) struct Organizer {
    recursive: bool,
    duplicates: bool,
    similar: bool,
    progress: Arc<Progress>,
    pending: Option<mpsc::Receiver<Result>>,
    results: Option<Result>,
}
impl Drop for Organizer {
    fn drop(&mut self) {
        self.progress.stop.store(true, Relaxed)
    }
}
impl Organizer {
    pub(super) fn include_subfolders(ctx: &egui::Context, root: PathBuf) -> Self {
        let mut scan = Self::default();
        scan.recursive = true;
        scan.start(ctx, root, false, false);
        scan
    }
    fn start(&mut self, ctx: &egui::Context, path: PathBuf, duplicates: bool, similar: bool) {
        let recursive = self.recursive;
        self.duplicates = duplicates;
        self.similar = similar;
        self.results = None;
        self.progress = Arc::default();
        let p = self.progress.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(if similar {
                similar::scan_similar(&path, recursive, &p)
            } else {
                scan(&path, recursive, duplicates, &p)
            });
            ctx.request_repaint()
        });
    }
    fn show(&mut self, ctx: &egui::Context, root: &Path) -> Option<Vec<PathBuf>> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150))
                }
                reply => {
                    self.pending = None;
                    self.results =
                        Some(reply.unwrap_or_else(|_| Err(io::Error::other("Scan interrupted"))));
                }
            }
        }
        let mut selection = None;
        let response = egui::Modal::new("folder-tools".into())
            .frame(crate::theme::floating(ctx).inner_margin(17))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(270., 486.));
                ui.horizontal(|ui| {
                    ui.heading(tr("Folder tools"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(ActionButton::new(Glyph::Close, "Close")).clicked() {
                            ui.close()
                        }
                    });
                });
                ui.add(egui::Label::new(work::display_name(root.as_os_str())).truncate());
                ui.separator();
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.strong(self.progress.count.load(Relaxed).to_string());
                        ui.label(tr("images"));
                    });
                    return;
                }
                if ui
                    .checkbox(&mut self.recursive, tr("Include subfolders"))
                    .changed()
                {
                    self.results = None
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add(ActionButton::new(Glyph::Folder, "Browse")).clicked() {
                        self.start(ctx, root.to_owned(), false, false)
                    }
                    if ui
                        .add(ActionButton::new(Glyph::Copy, "Find duplicates"))
                        .clicked()
                    {
                        self.start(ctx, root.to_owned(), true, false)
                    }
                    if ui
                        .add(ActionButton::new(Glyph::Image, "Find similar photos"))
                        .clicked()
                    {
                        self.start(ctx, root.to_owned(), true, true)
                    }
                });
                let Some(result) = &self.results else { return };
                ui.separator();
                let skipped = self.progress.skipped.load(Relaxed);
                if skipped > 0 {
                    ui.weak(format!("{}  ·  {skipped}", tr("Skipped")));
                }
                match result {
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                    }
                    Ok(groups) if groups.is_empty() => {
                        ui.weak(tr(if self.duplicates && !self.similar {
                            "No exact duplicates"
                        } else {
                            "No matching images"
                        }));
                    }
                    Ok(groups) if !self.duplicates => {
                        selection = Some(groups[0].clone());
                    }
                    Ok(groups) => {
                        ui.strong(format!(
                            "{}  ·  {}",
                            tr(if self.similar {
                                "Similar photos"
                            } else {
                                "Exact duplicates"
                            }),
                            groups.len()
                        ));
                        egui::ScrollArea::vertical()
                            .max_height((ctx.content_rect().height() - 250.).clamp(75., 320.))
                            .show_rows(ui, 30., groups.len(), |ui, rows| {
                                for group in &groups[rows] {
                                    let short = group[0].strip_prefix(root).unwrap_or(&group[0]);
                                    let label = format!(
                                        "{} ×    {}",
                                        group.len(),
                                        work::display_name(short.as_os_str())
                                    );
                                    let clicked = ui
                                        .add(ActionButton::row(Glyph::Image, &label))
                                        .on_hover_ui(|ui| {
                                            for path in group.iter().take(6) {
                                                ui.label(work::display_name(path.as_os_str()));
                                            }
                                        })
                                        .clicked();
                                    if clicked {
                                        selection = Some(group.clone());
                                    }
                                }
                            });
                    }
                }
            });
        if response.should_close() {
            return Some(Vec::new());
        }
        selection
    }
}
impl Viewer {
    pub(super) fn show_organizer(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.organizer.as_mut() else {
            return;
        };
        let Some(folder) = self.folder.as_deref() else {
            self.organizer = None;
            return;
        };
        if let Some(paths) = dialog.show(ctx, folder) {
            self.organizer = None;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subfolders_are_opt_in_and_duplicates_are_verified_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("sub")).unwrap();
        let a = root.join("a.png");
        let b = root.join("sub/copy.png");
        let c = root.join("c.png");
        fs::write(&a, vec![1; 65538]).unwrap();
        fs::copy(&a, &b).unwrap();
        let mut different = fs::read(&a).unwrap();
        different[65537] = 2;
        fs::write(&c, &different).unwrap();
        fs::copy(&a, root.join("a.txt")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root, root.join("sub/loop")).unwrap();
        let p = Progress::default();
        assert!(!identical(&a, &c, &p).unwrap());
        assert!(scan(root, false, true, &p).unwrap().is_empty());
        assert_eq!(
            scan(root, true, true, &p).unwrap(),
            vec![vec![a.clone(), b.clone()]]
        );
        assert_eq!(scan(root, true, false, &p).unwrap()[0].len(), 3);
        assert_eq!(fs::read(&c).unwrap(), different);
        assert!(a.exists() && b.exists());
        p.stop.store(true, Relaxed);
        assert!(scan(root, true, true, &p).is_err());
    }
}
