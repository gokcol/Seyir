//! Export copies from a snapshot of the selection. Process only one source at a time.
use super::panel_ui::{ActionButton, Glyph};
use super::{
    PickKind, Viewer, egui,
    light_color::Adjustments,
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

pub(super) fn suggest_name(
    source: &Path,
    folder: Option<&Path>,
    ext: &str,
    edited: bool,
    size: Size,
) -> String {
    let suffix = if edited {
        "-edited"
    } else if size != Size::Original {
        "-resized"
    } else {
        "-copy"
    };
    let stem = source.file_stem().map(|s| s.to_string_lossy());
    let mut name = stem
        .as_deref()
        .unwrap_or(crate::i18n::native("Clipboard image"))
        .to_owned();
    if stem.is_some() && !name.ends_with(suffix) {
        name.push_str(suffix);
    }
    // Bound file probes even when a folder contains many copies.
    for n in 1..=32 {
        let file = if n == 1 {
            format!("{name}.{ext}")
        } else {
            format!("{name}-{n}.{ext}")
        };
        if folder.is_none_or(|p| !p.join(&file).exists()) {
            return file;
        }
    }
    format!("{name}-{}.{ext}", fastrand::u32(..))
}

#[derive(Default)]
pub(super) struct ExportFolder {
    pub(super) path: Option<PathBuf>,
    check: Option<mpsc::Receiver<bool>>,
    unavailable: bool,
}
impl ExportFolder {
    // Check an explicitly chosen volume off the UI thread before opening
    // the system dialog. Do not silently redirect a missing favourite.
    pub(super) fn confirm(&mut self, ctx: &egui::Context, submit: bool) -> bool {
        let Some(path) = &self.path else {
            return submit;
        };
        if let Some(check) = &self.check {
            let available = match check.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                result => result.unwrap_or(false),
            };
            self.check = None;
            self.unavailable = !available;
            return available;
        }
        if submit {
            let (tx, rx) = mpsc::channel();
            self.check = Some(rx);
            self.unavailable = false;
            let ctx = ctx.clone();
            let path = path.clone();
            std::thread::spawn(move || {
                let _ = tx.send(path.is_dir());
                ctx.request_repaint();
            });
        }
        false
    }
}
fn destinations(ui: &mut egui::Ui, folders: &[PathBuf], destination: &mut ExportFolder) {
    let choice = destination.path.clone();
    if folders.is_empty() {
        return;
    }
    let button = ui
        .add(
            ActionButton::new(Glyph::Folder, "Choose destination folder")
                .compact(true)
                .toggle(choice.is_some()),
        )
        .on_hover_text(
            choice
                .as_ref()
                .map_or_else(|| tr("Favourites").to_string(), |p| p.display().to_string()),
        );
    egui::Popup::menu(&button)
        .frame(crate::theme::floating(ui.ctx()))
        .show(|ui| {
            ui.set_width(278.);
            ui.strong(tr("Favourites"));
            egui::ScrollArea::vertical()
                .max_height(190.)
                .show(ui, |ui| {
                    for path in folders {
                        let name = path_name(path);
                        let item = ActionButton::row(Glyph::Folder, &name)
                            .toggle(choice.as_ref() == Some(path));
                        if ui
                            .add(item)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            *destination = ExportFolder {
                                path: Some(path.clone()),
                                ..Default::default()
                            };
                            ui.close();
                        }
                    }
                });
            if choice.is_some() && ui.add(ActionButton::row(Glyph::Refresh, "Reset")).clicked() {
                *destination = ExportFolder::default();
                ui.close();
            }
        });
    if let Some(path) = &destination.path {
        ui.add_sized([104., 22.], egui::Label::new(path_name(path)).truncate())
            .on_hover_text(path.display().to_string());
        if destination.check.is_some() {
            ui.spinner();
        }
        if destination.unavailable {
            ui.colored_label(ui.visuals().warn_fg_color, tr("Folder unavailable"));
        }
    }
}

pub(super) fn settings(ui: &mut egui::Ui, options: &mut Sharing, metadata: bool) {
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
    if !metadata {
        return;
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

#[path = "export_presets.rs"]
mod presets;
pub(super) use presets::recipes;

#[path = "batch_delivery.rs"]
mod delivery;
#[path = "batch_names.rs"]
mod names;
#[derive(Clone, PartialEq)]
struct Plan {
    edited: bool,
    stamp: Option<super::stickers::Stamp>,
    edge: u32,
    format: &'static str,
    sharing: Sharing,
    look: Adjustments,
}

impl Plan {
    // The preview and the exported copy must have identical adjustments,
    // watermark placement and scaling, in that order.
    fn render<'a>(
        &self,
        source: &'a image::RgbaImage,
    ) -> (std::borrow::Cow<'a, image::RgbaImage>, Size) {
        let size = if self.edge == 0 {
            Size::Original
        } else {
            Sharing::preset(self.edge, source.dimensions())
        };
        let mut pixels = if self.look == Adjustments::default() {
            std::borrow::Cow::Borrowed(source)
        } else {
            std::borrow::Cow::Owned(self.look.render(source))
        };
        if let Some(stamp) = &self.stamp {
            stamp.apply(pixels.to_mut());
        }
        (pixels, size)
    }
    #[cfg(test)]
    fn single(&self, path: &Path, folder: &Path, number: usize) -> Result<(), String> {
        use std::io::Write;
        let dest = folder.join(names::target_name(path, number, self.suffix(), ""));
        let bytes = self.encode_copy(path)?;
        crate::output::write_file(&dest, None, |f| {
            f.write_all(&bytes).map_err(|e| e.to_string())
        })
    }
}

enum Progress {
    Conflict(names::Conflict),
    Skipped,
    Bytes(u64, u64),
    Aborted(String),
    File(Result<(), String>),
    Done,
}
#[path = "sheet_pdf.rs"]
mod pdf;
pub(super) struct Batch {
    pdf: pdf::Options,
    delivery: delivery::Delivery,
    destination: ExportFolder,
    paths: Vec<PathBuf>,
    plan: Plan,
    cancel: Arc<AtomicBool>,
    events: Option<mpsc::Receiver<Progress>>,
    done: bool,
    saved: usize,
    errors: Vec<String>,
    selection: bool,
    filtering: bool,
    choices: Vec<(String, Adjustments)>,
    choice: usize,
    strength: i32,
    proof: Option<Proof>,
    preview: Preview,
    pos: usize,
    sheet: bool,
    filenames: bool,
}
#[path = "export_preview.rs"]
mod export_preview;
pub(super) use export_preview::Proof;
#[derive(Default)]
struct Preview {
    loading: Option<mpsc::Receiver<Result<image::RgbaImage, String>>>,
    error: Option<String>,
    pixels: Option<image::RgbaImage>,
    texture: Option<(Adjustments, egui::TextureHandle)>,
}
impl Preview {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        look: Adjustments,
        plan: &Plan,
        stamp: Option<&super::stickers::Stamp>,
    ) {
        if self.loading.is_none() && self.pixels.is_none() && self.error.is_none() {
            let (tx, rx) = mpsc::channel();
            self.loading = Some(rx);
            let path = path.to_owned();
            let plan = plan.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(if plan.edited {
                    plan.source(&path)
                        .map(|d| image::imageops::thumbnail(&d.pixels, 192, 192))
                } else {
                    decode::thumbnail(&path, 192)
                });
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(pixels) => self.pixels = Some(pixels),
                Err(error) => self.error = Some(error),
            }
            self.loading = None;
        }
        let (r, response) = ui.allocate_exact_size(egui::Vec2::splat(90.), egui::Sense::hover());
        ui.painter().rect_filled(r, 10, ui.visuals().faint_bg_color);
        if let Some(pixels) = &self.pixels {
            if self.texture.as_ref().is_none_or(|(prev, _)| *prev != look) {
                self.texture = Some((
                    look,
                    super::load_texture(ui.ctx(), "batch-preview", &look.render(pixels)),
                ));
            }
            if let Some((_, texture)) = &self.texture {
                let dim = texture.size_vec2();
                let rect = egui::Rect::from_center_size(r.center(), dim * (90. / dim.max_elem()));
                egui::Image::new(texture)
                    .corner_radius(8)
                    .paint_at(ui, rect);
                if let Some(stamp) = stamp {
                    stamp.paint(ui, rect);
                }
                response.on_hover_text(path_name(path));
            }
        } else if let Some(error) = &self.error {
            super::panel_ui::glyph(
                ui,
                r.shrink(30.),
                Glyph::Image,
                ui.visuals().weak_text_color(),
            );
            response.on_hover_text(error);
        } else {
            egui::Spinner::new().paint_at(ui, r.shrink(35.));
        }
    }
}
impl Batch {
    fn proof_name(&self) -> String {
        let suffix = self.effective().suffix();
        let p = &self.paths[self.pos];
        let n = self
            .delivery
            .numbers
            .get(self.pos)
            .copied()
            .unwrap_or(self.pos + 1);
        let template = &self.delivery.template;
        if self.delivery.zip && template.trim().is_empty() {
            return delivery::entry_name(p, n.saturating_sub(1), suffix);
        }
        names::target_name(p, n, suffix, template)
            .to_string_lossy()
            .into_owned()
    }

    #[cfg(test)]
    pub(super) fn prepare_result_for_test(&mut self, folder: &std::path::Path) {
        self.begin(folder);
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        for _ in &self.paths {
            tx.send(Progress::File(Ok(()))).unwrap();
        }
        tx.send(Progress::Done).unwrap();
    }

    pub(super) fn start(&mut self, ctx: &egui::Context, folder: PathBuf) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        self.begin(&folder);
        let plan = self.effective();
        let zip = self.delivery.zip;
        let numbers = self.delivery.numbers.clone();
        let limit = self.limit();
        let sheet = self.sheet;
        let pdf = self.pdf.clone();
        let filenames = self.filenames;
        let paths = self.paths.clone();
        let cancel = self.cancel.clone();
        let template = self.delivery.template.clone();
        let sources = self.delivery.originals.clone();
        std::thread::spawn(move || {
            if sheet && pdf.enabled {
                let mut writer = names::Writer::new(&ctx, &tx, &cancel, &sources);
                let result = writer.stream(folder.join("Contact Sheet.pdf"), &paths, |f| {
                    pdf.write(f, &paths, filenames, &cancel)
                });
                match result {
                    Ok(true) => {
                        let _ = tx.send(Progress::File(Ok(())));
                    }
                    Ok(false) if cancel.load(Ordering::Relaxed) => {}
                    Ok(false) => {
                        let _ = tx.send(Progress::Skipped);
                    }
                    Err(e) => {
                        let _ = tx.send(Progress::File(Err(e)));
                    }
                }
            } else if zip && !sheet {
                delivery::run_archive(
                    &plan,
                    &paths,
                    &folder,
                    limit,
                    &cancel,
                    (&tx, &ctx),
                    (&template, &numbers),
                );
            } else {
                let mut writer = names::Writer::new(&ctx, &tx, &cancel, &sources);
                for (index, group) in paths
                    .chunks(if sheet { presets::PER_PAGE } else { 1 })
                    .enumerate()
                {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let path = &group[0];
                    let name = if sheet {
                        PathBuf::from(format!("Contact Sheet {:03}.png", index + 1))
                    } else {
                        names::target_name(path, numbers[index], plan.suffix(), &template)
                    };
                    let result = writer.write(folder.join(name), group, || {
                        if sheet {
                            presets::sheet_bytes(group, filenames, &cancel)
                        } else {
                            plan.encode_copy(path)
                        }
                    });
                    let progress = match result {
                        Ok(true) => Progress::File(Ok(())),
                        Ok(false) if cancel.load(Ordering::Relaxed) => break,
                        Ok(false) => Progress::Skipped,
                        Err(e) => Progress::File(Err(format!("{} · {e}", path_name(path)))),
                    };
                    if tx.send(progress).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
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

        ui.horizontal_wrapped(|ui| {
            if !self.filtering {
                ui.selectable_value(&mut self.sheet, false, tr("Images"));
                ui.selectable_value(&mut self.sheet, true, tr("Contact sheet"));
            }
            if !self.sheet
                && ui
                    .add(ActionButton::new(Glyph::Eye, "Export Preview"))
                    .clicked()
            {
                self.proof = Some(Proof::batch(
                    ui.ctx(),
                    self.effective(),
                    self.paths[self.pos].clone(),
                    self.proof_name(),
                ));
            }
        });
        ui.separator();
        if self.sheet {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.pdf.enabled, false, "PNG");
                ui.selectable_value(&mut self.pdf.enabled, true, "PDF");
                ui.separator();
                ui.checkbox(&mut self.filenames, tr("File names"));
            });
            if self.pdf.enabled {
                self.pdf
                    .ui(ui, self.paths.len().div_ceil(presets::PER_PAGE));
                return;
            }
            ui.label(format!(
                "A4 · 2480 × 3508 · {} × PNG",
                self.paths.len().div_ceil(presets::PER_PAGE)
            ));
            return;
        }
        self.delivery_options(ui);
        self.filenames_ui(ui);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(90.);
                self.preview.show(
                    ui,
                    &self.paths[self.pos],
                    self.plan.look,
                    &self.plan,
                    self.plan.stamp.as_ref(),
                );
                let n = self.paths.len();
                if n > 1 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        let busy = self.preview.loading.is_some();
                        let back = ui
                            .add_enabled(!busy, egui::Button::new("‹"))
                            .on_hover_text(tr("Previous image"))
                            .clicked();
                        ui.small(format!("{}/{}", self.pos + 1, n));
                        let next = ui
                            .add_enabled(!busy, egui::Button::new("›"))
                            .on_hover_text(tr("Next image"))
                            .clicked();
                        if next || back {
                            self.pos = (self.pos + if next { 1 } else { n - 1 }) % n;
                            self.preview = Default::default();
                        }
                    });
                }
            });
            ui.vertical(|ui| {
                ui.strong(tr(if self.filtering {
                    "Filter"
                } else {
                    "Batch filters"
                }));
                egui::ComboBox::from_id_salt("batch-look")
                    .width(226.)
                    .selected_text(&self.choices[self.choice].0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for (idx, (label, _)) in self.choices.iter().enumerate() {
                            ui.selectable_value(&mut self.choice, idx, label);
                        }
                    });
                ui.add_enabled_ui(self.choice != 0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Strength"));
                        let slider = crate::theme::adjustment_slider(
                            ui,
                            egui::Slider::new(&mut self.strength, 0..=100).suffix("%"),
                            104.,
                        );
                        if crate::theme::repeat_click(ui, &slider) {
                            self.strength = 100;
                        }
                    });
                });
            });
        });
        let look = self.choices[self.choice].1.at_strength(self.strength);
        if look != self.plan.look {
            self.plan.look = look;
            ui.ctx().request_repaint();
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (edge, label) in [(0, "Original"), (1280, "Email"), (2048, "Social media")] {
                ui.selectable_value(&mut self.plan.edge, edge, tr(label));
            }
            if self.plan.edge != 0 {
                ui.label(format!("{} px", self.plan.edge));
            }
        });
        if self.limit().is_none() {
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
            settings(ui, &mut self.plan.sharing, true);
        } else {
            let mut strip = !self.plan.sharing.keep_metadata;
            if ui
                .checkbox(&mut strip, tr("Remove personal metadata"))
                .changed()
            {
                self.plan.sharing.keep_metadata = !strip;
            }
        }
        self.estimate(ui);
        ui.collapsing(tr("Watermark"), |ui| {
            super::stickers::controls(ui, &mut self.plan.stamp)
        });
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
        self.batch_from(paths, selection);
    }
    pub(super) fn batch_from(&mut self, paths: Vec<PathBuf>, selection: bool) {
        if paths.is_empty() {
            self.report(Err(tr("No matching images").to_owned()));
            return;
        }
        self.batch = Some(Batch {
            delivery: Default::default(),
            destination: ExportFolder::default(),
            paths,
            selection,
            filtering: false,
            choice: 0,
            strength: 100,
            choices: Adjustments::export_choices(),
            proof: None,
            preview: Default::default(),
            pos: 0,
            sheet: false,
            pdf: Default::default(),
            filenames: true,
            plan: Plan {
                edited: false,
                stamp: None,
                edge: 2048,
                format: "jpg",
                sharing: Sharing::default(),
                look: Default::default(),
            },
            cancel: Default::default(),
            events: None,
            done: false,
            saved: 0,
            errors: Vec::new(),
        });
    }

    pub(super) fn filter_photos(&mut self, paths: Vec<PathBuf>) {
        self.batch_from(paths, true);
        if let Some(batch) = &mut self.batch {
            batch.filtering = true;
            // Keep the original resolution and alpha unless the user chooses otherwise.
            batch.plan.edge = 0;
            batch.plan.format = "png";
        }
    }

    pub(super) fn show_batch(&mut self, ctx: &egui::Context) {
        let Some(batch) = self.batch.as_mut() else {
            return;
        };
        let mut choose = false;
        let anchor = super::panel_memory::Movable::new(ctx, "floating-batch.json");
        let modal = egui::Modal::new("batch".into())
            .area(anchor.area("batch"))
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width(354.);
                if self.picker.is_some() {
                    ui.disable();
                }
                super::panel_ui::dialog_heading(
                    ui,
                    tr(if batch.filtering {
                        "Batch filters"
                    } else {
                        "Batch export…"
                    }),
                );
                anchor.handle(ui);
                let proof_plan = batch.effective();
                if let Some(mut proof) = batch.proof.take() {
                    let n = batch.paths.len();
                    let mut delta = 0;
                    let ready = !proof.busy() && n > 1;
                    ui.horizontal(|ui| {
                        if !ready {
                            ui.disable();
                        }
                        if ui
                            .add(ActionButton::new(Glyph::Previous, "Previous image").compact(true))
                            .clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::ArrowLeft))
                        {
                            delta = n - 1;
                        }
                        ui.label(format!("{} / {}", batch.pos + 1, n));
                        if ui
                            .add(ActionButton::new(Glyph::Next, "Next image").compact(true))
                            .clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::ArrowRight))
                        {
                            delta = 1;
                        }
                        ui.add(egui::Label::new(path_name(&batch.paths[batch.pos])).truncate());
                    });
                    if delta != 0 && ready {
                        batch.pos = (batch.pos + delta) % n;
                        batch.preview = Preview::default();
                        proof = Proof::batch(
                            ctx,
                            proof_plan,
                            batch.paths[batch.pos].clone(),
                            batch.proof_name(),
                        );
                    }
                    if !proof.show(ui) {
                        batch.proof = Some(proof);
                    }
                    return;
                }
                if let Some(rx) = &batch.events {
                    while !batch.done {
                        match rx.try_recv() {
                            Ok(Progress::Conflict(prompt)) => {
                                batch.delivery.conflict = Some(prompt)
                            }
                            Ok(Progress::Skipped) => batch.delivery.skipped += 1,
                            Ok(Progress::Bytes(input, output)) => {
                                batch.delivery.input += input;
                                batch.delivery.output += output;
                            }
                            Ok(Progress::File(Ok(()))) => batch.saved += 1,
                            Ok(Progress::File(Err(e))) => {
                                if !batch.sheet {
                                    batch.delivery.failed.push(
                                        batch.saved + batch.delivery.skipped + batch.errors.len(),
                                    );
                                }
                                batch.errors.push(e)
                            }
                            Ok(Progress::Aborted(e)) => {
                                batch.saved = 0;
                                batch.errors = vec![e];
                                batch.delivery.failed = (0..batch.paths.len()).collect();
                            }
                            Ok(Progress::Done) | Err(mpsc::TryRecvError::Disconnected) => {
                                batch.done = true
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                        }
                    }
                    let count = batch.saved + batch.delivery.skipped + batch.errors.len();
                    let total = if batch.sheet && batch.pdf.enabled {
                        1
                    } else if batch.sheet {
                        batch.paths.len().div_ceil(presets::PER_PAGE)
                    } else {
                        batch.paths.len()
                    };
                    ui.add(egui::ProgressBar::new(count as f32 / total as f32).show_percentage());
                    ui.label(format!("{} · {} / {}", tr("Saved"), batch.saved, total));
                    if batch.delivery.skipped > 0 {
                        ui.label(format!("{} · {}", tr("Skipped"), batch.delivery.skipped));
                    }
                    if let Some(conflict) = &mut batch.delivery.conflict
                        && conflict.show(ui)
                    {
                        batch.delivery.conflict = None;
                    }
                    if !batch.errors.is_empty() {
                        ui.label(format!(
                            "{} · {}",
                            tr("Failed"),
                            batch.errors.len().max(batch.delivery.failed.len())
                        ));
                        egui::ScrollArea::vertical()
                            .max_height(160.)
                            .show(ui, |ui| {
                                for error in &batch.errors {
                                    ui.colored_label(ui.visuals().error_fg_color, error);
                                }
                            });
                    }
                    if batch.done {
                        batch.finished(ui);
                    } else if ui
                        .add_enabled(
                            !batch.cancel.load(Ordering::Relaxed),
                            ActionButton::new(Glyph::Close, "Cancel"),
                        )
                        .clicked()
                    {
                        batch.cancel.store(true, Ordering::Relaxed);
                        batch.delivery.conflict = None;
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 160.).max(140.))
                        .show(ui, |ui| batch.options(ui));
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        destinations(ui, self.favourites.folders(), &mut batch.destination);
                        choose = ui
                            .add_enabled(
                                (!batch.filtering || batch.choice != 0)
                                    && (batch.sheet
                                        || batch.effective().sharing.target_kb != Some(0)),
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
        anchor.remember(ctx, modal.response.rect);
        if self.picker.is_some() {
            return;
        }
        // should_close consumes Escape, so evaluate it exactly once.
        if modal.should_close() {
            if batch.proof.take().is_some() {
                return;
            }
            if batch.events.is_some() && !batch.done {
                if !modal.backdrop_response.clicked() {
                    batch.cancel.store(true, Ordering::Relaxed);
                    batch.delivery.conflict = None;
                }
            } else {
                self.batch = None;
            }
        } else if batch.destination.confirm(ctx, choose) {
            let folder = batch.destination.path.clone();
            self.pick_in(PickKind::Batch, folder.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn selection_and_batch_controls_fit_compact_windows_in_every_language() {
        use crate::i18n::Language;
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let photos = ["a.png", "b.png"].map(|name| {
            let path = dir.path().join(name);
            RgbaImage::new(64, 42).save(&path).unwrap();
            path
        });
        v.entries = photos
            .iter()
            .cloned()
            .map(crate::work::Entry::selected)
            .collect();
        v.toggle_grid();
        v.tools
            .grid
            .as_mut()
            .unwrap()
            .selection
            .indices
            .extend([0, 1]);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680., 420.));
        for &language in Language::ALL {
            language.activate();
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let run = |v: &mut Viewer| {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            v.workspace(ctx);
                            v.show_batch(ctx);
                        },
                    );
                };
                for _ in 0..3 {
                    run(&mut v);
                }
                let bar = ctx.memory(|m| m.area_rect(egui::Id::new("grid-actions")).unwrap());
                assert!(
                    screen.expand(1.).contains_rect(bar),
                    "{language:?} grid {bar:?}"
                );
                v.batch_from(photos.to_vec(), true);
                let batch = v.batch.as_mut().unwrap();
                batch.choice = 2;
                batch.strength = 40;
                batch.preview.pixels = Some(RgbaImage::new(86, 42));
                for _ in 0..3 {
                    run(&mut v);
                }
                let batch = v.batch.take().unwrap();
                assert_eq!(batch.plan.look, batch.choices[2].1.at_strength(40));
                assert_eq!(batch.preview.texture.unwrap().0, batch.plan.look);
                let dialog = ctx.memory(|m| m.area_rect(egui::Id::new("batch")).unwrap());
                assert!(
                    screen.expand(1.).contains_rect(dialog),
                    "{language:?} export {dialog:?}"
                );
            }
        }
        Language::English.activate();
    }

    #[test]
    fn unavailable_favourite_preserves_destination_until_retry_or_reset() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("external");
        let ctx = egui::Context::default();
        let mut choice = ExportFolder::default();
        assert!(choice.confirm(&ctx, true));
        choice.path = Some(folder.clone());
        for available in [false, true] {
            if available {
                std::fs::create_dir(&folder).unwrap();
            }
            assert!(!choice.confirm(&ctx, true));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while choice.check.is_some() {
                let ready = choice.confirm(&ctx, false);
                if choice.check.is_none() {
                    assert_eq!(ready, available);
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_ne!(choice.unavailable, available);
            assert_eq!(choice.path.as_ref(), Some(&folder));
        }
    }

    #[test]
    fn export_name_describes_edit_and_respects_destination_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let source = Path::new("IMG_0241.jpg");
        let name =
            |path: &Path, edited, size| suggest_name(path, Some(dir.path()), "jpg", edited, size);
        assert_eq!(name(source, true, Size::Original), "IMG_0241-edited.jpg");
        std::fs::write(dir.path().join("IMG_0241-edited.jpg"), b"keep").unwrap();
        assert_eq!(name(source, true, Size::Original), "IMG_0241-edited-2.jpg");
        assert_eq!(
            name(Path::new("IMG_0241-edited.jpg"), true, Size::Original),
            "IMG_0241-edited-2.jpg"
        );
        assert_eq!(
            name(source, false, Size::Percent(70)),
            "IMG_0241-resized.jpg"
        );
        assert_eq!(name(source, false, Size::Original), "IMG_0241-copy.jpg");
    }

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
    fn thumbnail_filter_keeps_original_resolution_and_exports_separate_copies() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["one.png", "two.png"].map(|name| dir.path().join(name));
        let pixels = RgbaImage::from_pixel(2080, 23, Rgba([17, 162, 235, 125]));
        for path in &paths {
            pixels.save(path).unwrap();
        }
        v.filter_photos(paths.to_vec());
        let batch = v.batch.as_mut().unwrap();
        assert!(batch.filtering && batch.selection && !batch.sheet);
        assert_eq!(batch.paths, paths);
        batch.choice = 1;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| batch.options(ui));
        });
        assert_ne!(batch.plan.look, Adjustments::default());
        batch.begin(dir.path());
        for (path, &number) in paths.iter().zip(&batch.delivery.numbers) {
            batch.plan.single(path, dir.path(), number).unwrap();
            let target = path.with_file_name(format!(
                "{} copy.png",
                path.file_stem().unwrap().to_string_lossy()
            ));
            assert_eq!(
                decode::decode(&target).unwrap().pixels,
                batch.plan.look.render(&pixels)
            );
            assert_eq!(decode::decode(path).unwrap().pixels, pixels);
        }
    }

    #[test]
    fn batch_uses_the_same_recipe_preserves_alpha_and_handles_matching_names() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let choices = Adjustments::export_choices();
        assert_eq!(choices.len(), 18);
        assert_eq!(choices[0].1, Adjustments::default());
        let look = Adjustments::filters()[6].1.at_strength(63);
        assert!(choices.iter().any(|(_, a)| a.at_strength(63) == look));
        let plan = Plan {
            edited: false,
            stamp: None,
            edge: 0,
            format: "png",
            sharing: Sharing::default(),
            look,
        };
        for (i, dir) in [first, second].iter().enumerate() {
            let source = dir.path().join("image.png");
            let input = RgbaImage::from_pixel(32, 19, Rgba([12, 199, 120 + i as u8, 155]));
            input.save(&source).unwrap();
            let bytes = std::fs::read(&source).unwrap();
            plan.single(&source, out.path(), i + 1).unwrap();
            let target = out.path().join(["image copy.png", "image copy 2.png"][i]);
            let result = decode::decode(&target).unwrap();
            assert_ne!(input, result.pixels);
            assert_eq!(look.render(&input), result.pixels);
            assert_eq!(result.pixels.get_pixel(1, 1)[3], 155);
            assert_eq!(std::fs::read(&source).unwrap(), bytes);
        }
    }

    #[test]
    fn batch_stamp_preserves_the_source_and_marks_only_the_selected_corner() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("input.png");
        let pixels = RgbaImage::from_pixel(120, 80, Rgba([255, 255, 255, 255]));
        pixels.save(&src).unwrap();
        let logo = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 255]));
        let plan = Plan {
            edited: false,
            edge: 0,
            format: "png",
            sharing: Sharing::default(),
            look: Default::default(),
            stamp: Some(super::super::stickers::Stamp::new(&logo)),
        };
        plan.single(&src, dir.path(), 1).unwrap();
        let marked = decode::decode(&dir.path().join("input copy.png"))
            .unwrap()
            .pixels;
        assert_eq!(marked[(1, 1)], pixels[(1, 1)]);
        assert!(marked[(105, 66)][0] < 100);
        assert_eq!(decode::decode(&src).unwrap().pixels, pixels);
    }

    #[test]
    fn retry_export_keeps_sibling_number_and_only_retries_failed_files() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let root = tempfile::tempdir().unwrap();
        let folder = root.path();
        let paths: Vec<_> = ["left", "right"]
            .map(|side| {
                let dir = folder.join(side);
                std::fs::create_dir(&dir).unwrap();
                dir.join("photo.png")
            })
            .into();
        let img = RgbaImage::from_pixel(64, 32, Rgba([10, 120, 60, 255]));
        img.save(&paths[0]).unwrap();
        v.batch_from(paths.clone(), true);
        v.batch.as_mut().unwrap().start(&ctx, folder.to_owned());
        let wait = |v: &mut Viewer| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !v.batch.as_ref().unwrap().done {
                assert!(std::time::Instant::now() < end);
                let _ = ctx.run(egui::RawInput::default(), |ctx| v.show_batch(ctx));
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        wait(&mut v);
        let b = v.batch.as_mut().unwrap();
        assert_eq!(b.delivery.failed, [1]);
        assert_eq!(b.saved, 1);
        let saved = folder.join("photo copy.jpg");
        let first = std::fs::read(&saved).unwrap();
        img.save(&paths[1]).unwrap();
        b.retry_failed(&ctx, folder.to_owned());
        assert_eq!(b.paths, [paths[1].clone()]);
        wait(&mut v);
        let b = v.batch.as_ref().unwrap();
        assert_eq!(b.saved, 1);
        assert!(b.errors.is_empty());
        assert_eq!(std::fs::read(saved).unwrap(), first);
        assert!(folder.join("photo copy 2.jpg").is_file());
    }

    #[test]
    fn batch_downsizes_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        RgbaImage::new(140, 280).save(&src).unwrap();
        let plan = Plan {
            edited: false,
            stamp: None,
            edge: 120,
            format: "webp",
            sharing: Sharing::default(),
            look: Default::default(),
        };
        plan.single(&src, dir.path(), 1).unwrap();
        let dst = dir.path().join("a copy.webp");
        assert_eq!(image::image_dimensions(&dst).unwrap(), (60, 120));
        assert!(plan.single(&src, dir.path(), 1).is_err());
    }
}
