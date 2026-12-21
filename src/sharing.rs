//! Export copies from a snapshot of the selection. Process only one source at a time.
use super::panel_ui::{ActionButton, Glyph};
use super::{
    PickKind, Viewer, egui,
    output::{Sharing, Size},
    path_name,
};
use crate::{decode, i18n::tr};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

pub(super) fn settings(ui: &mut egui::Ui, options: &mut Sharing) {
    ui.set_min_width(208.);
    let mut limited = options.target_kb.is_some();
    if ui
        .checkbox(&mut limited, format!("{} · JPEG", tr("Target size")))
        .changed()
    {
        options.target_kb = limited.then_some(500);
    }
    if let Some(kb) = &mut options.target_kb {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::DragValue::new(kb).range(10..=100000).suffix(" KB"));
            for (value, label) in [(500, "500 KB"), (1000, "1 MB"), (2000, "2 MB")] {
                if ui
                    .add(
                        egui::Button::selectable(*kb == value, label)
                            .corner_radius(6)
                            .min_size(egui::vec2(44., 26.)),
                    )
                    .clicked()
                {
                    *kb = value;
                }
            }
        });
        ui.weak(tr("Auto size"));
    }
    let mut strip = !options.keep_metadata;
    if ui
        .checkbox(&mut strip, tr("Remove personal metadata"))
        .changed()
    {
        options.keep_metadata = !strip;
    }
    if options.keep_metadata {
        ui.weak("EXIF + XMP · JPEG / PNG / WebP");
    }
}

#[derive(Clone, Copy)]
struct Plan {
    edge: u32,
    format: &'static str,
    sharing: Sharing,
}

impl Plan {
    fn single(self, path: &Path, folder: &Path) -> Result<(), String> {
        let suffix = if self.sharing.target_kb.is_some() {
            "jpg"
        } else {
            self.format
        };
        let mut name = path.file_stem().ok_or("Missing file name")?.to_owned();
        name.push(format!(" copy.{suffix}"));
        let target = folder.join(name);
        let image = decode::decode(path)?;
        let size = if self.edge == 0 {
            Size::Original
        } else {
            Sharing::preset(self.edge, image.pixels.dimensions())
        };
        self.sharing.export(
            &target,
            &image.pixels,
            0.,
            size,
            false,
            (path, &image.pixels),
        )
    }
}

enum Progress {
    File(Result<(), String>),
    Done,
}
pub(super) struct Batch {
    paths: Vec<PathBuf>,
    plan: Plan,
    cancel: Arc<AtomicBool>,
    events: Option<mpsc::Receiver<Progress>>,
    done: bool,
    saved: usize,
    errors: Vec<String>,
    selection: bool,
}
impl Batch {
    pub(super) fn start(&mut self, ctx: &egui::Context, folder: PathBuf) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        let plan = self.plan;
        let paths = self.paths.clone();
        let cancel = self.cancel.clone();
        std::thread::spawn(move || {
            for path in paths {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let result = plan
                    .single(&path, &folder)
                    .map_err(|e| format!("{} · {e}", path_name(&path)));
                if tx.send(Progress::File(result)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let _ = tx.send(Progress::Done);
            ctx.request_repaint();
        });
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        ui.strong(format!(
            "{} · {}",
            tr(if self.selection { "Selection" } else { "Picks" }),
            self.paths.len()
        ));
        ui.weak(tr("Uses saved originals. Existing files are skipped."));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (edge, label) in [(0, "Original"), (1280, "Email"), (2048, "Social media")] {
                ui.selectable_value(&mut self.plan.edge, edge, tr(label));
            }
            if self.plan.edge != 0 {
                ui.label(format!("{} px", self.plan.edge));
            }
        });
        ui.horizontal(|ui| {
            for (ext, label) in [("jpg", "JPEG"), ("png", "PNG"), ("webp", "WebP")] {
                let limited = self.plan.sharing.target_kb.is_some();
                if ui
                    .selectable_label(
                        if limited {
                            ext == "jpg"
                        } else {
                            self.plan.format == ext
                        },
                        label,
                    )
                    .clicked()
                {
                    self.plan.format = ext;
                    if ext != "jpg" {
                        self.plan.sharing.target_kb = None;
                    }
                }
            }
        });
        settings(ui, &mut self.plan.sharing);
    }
}

impl Viewer {
    pub(super) fn open_batch(&mut self) {
        let mut paths = self.picked_files();
        let selection = paths.is_empty() && self.browse.scope.active();
        if selection {
            paths = self
                .entries
                .iter()
                .filter(|e| !e.directory)
                .map(|e| e.path.clone())
                .collect();
        }
        if paths.is_empty() {
            self.report(Err(tr("No matching images").to_owned()));
            return;
        }
        self.batch = Some(Batch {
            paths,
            selection,
            plan: Plan {
                edge: 2048,
                format: "jpg",
                sharing: Sharing::default(),
            },
            cancel: Default::default(),
            events: None,
            done: false,
            saved: 0,
            errors: Vec::new(),
        });
    }

    pub(super) fn show_batch(&mut self, ctx: &egui::Context) {
        let Some(batch) = self.batch.as_mut() else {
            return;
        };
        let mut choose = false;
        let modal = egui::Modal::new("batch".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width(354.);
                ui.heading(tr("Batch export…"));
                if self.picker.is_some() {
                    ui.disable();
                }
                if let Some(rx) = &batch.events {
                    while !batch.done {
                        match rx.try_recv() {
                            Ok(Progress::File(Ok(()))) => batch.saved += 1,
                            Ok(Progress::File(Err(e))) => batch.errors.push(e),
                            Ok(Progress::Done) | Err(mpsc::TryRecvError::Disconnected) => {
                                batch.done = true
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                        }
                    }
                    let count = batch.saved + batch.errors.len();
                    ui.add(
                        egui::ProgressBar::new(count as f32 / batch.paths.len() as f32)
                            .show_percentage(),
                    );
                    ui.label(format!(
                        "{} · {} / {}",
                        tr("Saved"),
                        batch.saved,
                        batch.paths.len()
                    ));
                    if !batch.errors.is_empty() {
                        egui::ScrollArea::vertical()
                            .max_height(160.)
                            .show(ui, |ui| {
                                for error in &batch.errors {
                                    ui.colored_label(ui.visuals().error_fg_color, error);
                                }
                            });
                    }
                    if batch.done {
                        if ui.add(ActionButton::new(Glyph::Close, "Close")).clicked() {
                            ui.close();
                        }
                    } else if ui
                        .add_enabled(
                            !batch.cancel.load(Ordering::Relaxed),
                            ActionButton::new(Glyph::Close, "Cancel"),
                        )
                        .clicked()
                    {
                        batch.cancel.store(true, Ordering::Relaxed);
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 160.).max(140.))
                        .show(ui, |ui| batch.options(ui));
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        choose = ui
                            .add(
                                ActionButton::new(Glyph::Folder, "Choose destination folder")
                                    .active(true),
                            )
                            .clicked();
                        if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                            ui.close();
                        }
                    });
                }
            });
        if self.picker.is_some() {
            return;
        }
        if choose {
            self.pick(PickKind::Batch);
        } else if modal.should_close() && (batch.events.is_none() || batch.done) {
            self.batch = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn target_size_is_a_real_ceiling_and_does_not_modify_input() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original.png");
        let dst = dir.path().join("copy.jpg");
        let image = RgbaImage::from_fn(500, 400, |x, y| {
            Rgba([(x * y) as u8, (x ^ y) as u8, (x + y) as u8, 255])
        });
        image.save(&src).unwrap();
        let before = std::fs::read(&src).unwrap();
        let share = Sharing {
            target_kb: Some(15),
            keep_metadata: false,
        };
        share
            .export(&dst, &image, 0., Size::Original, false, (&src, &image))
            .unwrap();
        assert!(dst.metadata().unwrap().len() <= 15000);
        assert!(decode::decode(&dst).unwrap().pixels.width() < 500);
        assert_eq!(before, std::fs::read(&src).unwrap());
        assert!(
            share
                .export(&dst, &image, 0., Size::Original, false, (&src, &image))
                .is_err()
        );
        assert_eq!(Sharing::preset(1280, (150, 440)), Size::Original);
    }
    #[test]
    fn batch_downsizes_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        RgbaImage::new(140, 280).save(&src).unwrap();
        let plan = Plan {
            edge: 120,
            format: "webp",
            sharing: Sharing::default(),
        };
        plan.single(&src, dir.path()).unwrap();
        let dst = dir.path().join("a copy.webp");
        assert_eq!(image::image_dimensions(&dst).unwrap(), (60, 120));
        assert!(plan.single(&src, dir.path()).is_err());
    }
}
