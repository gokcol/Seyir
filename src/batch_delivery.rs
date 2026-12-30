//! Encode only one full image at a time. Publish a ZIP only after its central
//! directory and final byte count are verified. Never replace a prior export.
use super::*;
use crate::{output::Format, work::Latest};
use std::io::Write;

impl Plan {
    pub(super) fn source(&self, path: &Path) -> Result<decode::Decoded, String> {
        self.source_pair(path).map(|pair| pair.0)
    }
    pub(super) fn source_pair(
        &self,
        path: &Path,
    ) -> Result<(decode::Decoded, Option<decode::Decoded>), String> {
        let original = decode::decode(path)?;
        if self.edited
            && let Some(root) = crate::path_list::config_path("local-edits")
            && let Some(edited) = saved_at(path, &root, &original)?
        {
            // Validate retained metadata against the original file, never
            // against a resized, cropped or otherwise modified bitmap.
            return Ok((edited, self.sharing.keep_metadata.then_some(original)));
        }
        Ok((original, None))
    }
    pub(super) fn encode_copy(&self, path: &Path) -> Result<Vec<u8>, String> {
        let (image, original) = self.source_pair(path)?;
        let (pix, size) = self.render(&image.pixels);
        let format = match self.suffix() {
            "jpg" => Format::Jpeg,
            "webp" => Format::WebP,
            _ => Format::Png,
        };
        self.sharing.encoded(
            format,
            &pix,
            0.,
            size,
            (path, &original.as_ref().unwrap_or(&image).pixels),
        )
    }
    pub(super) fn suffix(&self) -> &'static str {
        if self.sharing.target_kb.is_some() {
            "jpg"
        } else {
            self.format
        }
    }
}
fn saved_at(
    path: &Path,
    root: &Path,
    original: &decode::Decoded,
) -> Result<Option<decode::Decoded>, String> {
    let saved = super::super::local_edits::location(root, path, original);
    let mut candidates = Vec::new();
    // A .seyir supersedes .areas, even when a migration left both names.
    for ext in ["png", "seyir", "areas"] {
        let candidate = saved.with_extension(ext);
        match candidate.symlink_metadata() {
            Ok(meta) if meta.is_file() => {
                candidates.push((meta.modified().ok(), candidate));
                if ext != "png" {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
            _ => return Err(tr("Invalid saved edit").into()),
        }
    }
    let Some((_, file)) = candidates.into_iter().max_by_key(|(date, _)| *date) else {
        return Ok(None);
    };
    if file == saved {
        return decode::decode(&file).map(Some);
    }
    if let Some((pixels, steps)) = crate::crop::editable::read_sequence(&file)
        .map_err(|_| tr("Invalid saved edit").to_string())?
    {
        use crate::viewer::image_edit::steps::Chain;
        let source = std::sync::Arc::new(decode::Decoded {
            pixels,
            format: original.format.clone(),
        });
        let chain = Chain {
            source,
            steps: std::sync::Arc::new(steps),
        };
        let rendered = chain.render(&egui::Context::default(), 1024, None)?;
        let image = rendered.image;
        drop(rendered.chain);
        return std::sync::Arc::try_unwrap(image)
            .map(Some)
            .map_err(|_| tr("Invalid saved edit").to_owned());
    }
    let data = std::fs::File::open(&file).map_err(|e| e.to_string())?;
    let (base, selection) = crate::crop::editable::read(data, &egui::Context::default())
        .map_err(|_| tr("Invalid saved edit").to_owned())?;
    let oriented = crate::canvas::oriented_pixels(&base, selection.angle())?;
    Ok(Some(decode::Decoded {
        pixels: selection.apply_areas(oriented),
        format: original.format.clone(),
    }))
}

#[cfg(test)]
fn source_at(
    path: &Path,
    root: &Path,
    original: decode::Decoded,
) -> Result<decode::Decoded, String> {
    Ok(saved_at(path, root, &original)?.unwrap_or(original))
}

pub(super) fn entry_name(path: &Path, idx: usize, ext: &str) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let clean: String = stem
        .chars()
        .take(48)
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{:04} {}.{ext}", idx + 1, clean.trim_matches([' ', '.']))
}
fn allowance(limit: u64, n: usize) -> u32 {
    // At most 48 four-byte chars plus prefix, extension, two headers and ZIP64.
    (limit
        .saturating_sub(1024)
        .checked_div(n as u64)
        .unwrap_or(0)
        .saturating_sub(640)
        / 1000) as u32
}
fn archive(
    plan: &Plan,
    paths: &[PathBuf],
    folder: &Path,
    limit: Option<u64>,
    cancel: &AtomicBool,
    names: (&str, &[usize]),
    mut progress: impl FnMut(Result<(), String>),
) -> Result<u64, String> {
    let err = |e: std::io::Error| e.to_string();
    let ziperr = |e: zip::result::ZipError| e.to_string();
    let mut temp = crate::file_ops::stage_document(folder).map_err(err)?;
    let mut zip = zip::ZipWriter::new(temp.as_file_mut());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut count = 0;
    let mut used = std::collections::HashSet::new();
    for (idx, path) in paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr("Cancel").into());
        }
        match plan.encode_copy(path) {
            Ok(bytes) => {
                let n = names.1.get(idx).copied().unwrap_or(idx + 1);
                let name = if names.0.trim().is_empty() {
                    entry_name(path, n - 1, plan.suffix())
                } else {
                    super::names::template_name(names.0, path, n, plan.suffix())
                };
                // A stem next to a number can make two names identical,
                // e.g. 'a1' + '2' and 'a' + '12'. Also consider extraction
                // on a case-insensitive filesystem.
                let mut unique = name.clone();
                let mut suffix = 2;
                while !used.insert(unique.to_lowercase()) {
                    let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                    unique = format!("{stem} {suffix}.{}", plan.suffix());
                    suffix += 1;
                }
                zip.start_file(unique, options).map_err(ziperr)?;
                zip.write_all(&bytes).map_err(err)?;
                count += 1;
                progress(Ok(()));
            }
            Err(e) => progress(Err(format!("{} · {e}", path_name(path)))),
        }
    }
    zip.finish().map_err(ziperr)?;
    if count == 0 {
        return Ok(0);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(tr("Cancel").into());
    }
    let length = temp.as_file().metadata().map_err(err)?.len();
    if limit.is_some_and(|max| length > max) {
        return Err(tr("Increase the size limit").into());
    }
    for n in 1..=10000 {
        let name = if n == 1 {
            "Seyir.zip".into()
        } else {
            format!("Seyir {n}.zip")
        };
        match crate::file_ops::publish(temp, &folder.join(name)) {
            Ok(_) => return Ok(length),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(e.error.to_string()),
        }
    }
    Err(tr("An image already exists there.").into())
}

struct Estimate {
    worker: Latest<Plan>,
    rx: mpsc::Receiver<(Plan, Option<u64>)>,
    requested: Option<Plan>,
    bytes: Option<Option<u64>>,
}
impl Estimate {
    fn new(ctx: &egui::Context, paths: &[PathBuf]) -> Self {
        let n = paths.len();
        let samples: Vec<_> = (0..n.min(3))
            .map(|i| paths[i * n / n.min(3)].clone())
            .collect();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let worker = Latest::cancellable(move |plan: Plan, cancel| {
            std::thread::sleep(std::time::Duration::from_millis(270));
            let (mut sum, mut ok) = (0u64, 0u64);
            for path in &samples {
                if cancel() {
                    return;
                }
                if let Ok(bytes) = plan.encode_copy(path) {
                    sum += bytes.len() as u64;
                    ok += 1;
                }
            }
            if !cancel() {
                let _ = tx.send((plan, (sum * n as u64).checked_div(ok)));
                ctx.request_repaint();
            }
        });
        Self {
            worker,
            rx,
            requested: None,
            bytes: None,
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, plan: &Plan, overhead: u64) {
        if self.requested.as_ref() != Some(plan) {
            self.requested = Some(plan.clone());
            self.bytes = None;
            self.worker.submit(plan.clone());
        }
        while let Ok((sent, b)) = self.rx.try_recv() {
            if sent == *plan {
                self.bytes = Some(b);
            }
        }
        let text = match self.bytes {
            None => "…".into(),
            Some(None) => "—".into(),
            Some(Some(n)) => super::super::bytes_label(n + overhead),
        };
        ui.weak(format!("{} · {text}", tr("Estimated total")));
    }
}

#[derive(Default)]
pub(super) struct Delivery {
    pub(super) template: String,
    pub(super) originals: Arc<Vec<PathBuf>>,
    pub(super) conflict: Option<super::names::Conflict>,
    pub(super) skipped: usize,
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) zip: bool,
    pub(super) mb: u32,
    estimate: Option<Estimate>,
    folder: Option<PathBuf>,
    // Preserve the copy number assigned to each source on the first pass.
    // An earlier same-named photo might have succeeded in another folder.
    pub(super) failed: Vec<usize>,
    pub(super) numbers: Vec<usize>,
    open_error: Option<String>,
}
impl Batch {
    pub(super) fn effective(&self) -> Plan {
        let mut plan = self.plan.clone();
        if let Some(limit) = self.limit() {
            plan.sharing.target_kb = Some(allowance(limit, self.paths.len()));
            plan.format = "jpg";
        }
        plan
    }
    pub(super) fn limit(&self) -> Option<u64> {
        (self.delivery.zip && self.delivery.mb > 0).then_some(self.delivery.mb as u64 * 1_000_000)
    }
    pub(super) fn delivery_options(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut self.plan.edited, tr("Use saved edits when available"))
                .changed()
            {
                self.preview = Default::default();
            }
            ui.checkbox(&mut self.delivery.zip, "ZIP");
            if self.delivery.zip {
                ui.label(format!("{} · JPEG", tr("Email")));
                for n in [0, 5, 10, 20, 25] {
                    ui.selectable_value(
                        &mut self.delivery.mb,
                        n,
                        if n == 0 {
                            tr("Off").to_owned()
                        } else {
                            format!("{n} MB")
                        },
                    );
                }
            }
        });
    }
    pub(super) fn estimate(&mut self, ui: &mut egui::Ui) {
        let plan = self.effective();
        if plan.sharing.target_kb == Some(0) {
            ui.colored_label(ui.visuals().warn_fg_color, tr("Increase the size limit"));
            return;
        }
        let overhead = if self.delivery.zip {
            22 + 160 * self.paths.len() as u64
        } else {
            0
        };
        self.delivery
            .estimate
            .get_or_insert_with(|| Estimate::new(ui.ctx(), &self.paths))
            .ui(ui, &plan, overhead);
    }
    pub(super) fn begin(&mut self, folder: &Path) {
        self.done = false;
        self.delivery.open_error = None;
        self.delivery.conflict = None;
        self.delivery.skipped = 0;
        self.delivery.input = 0;
        self.delivery.output = 0;
        if self.delivery.originals.is_empty() {
            self.delivery.originals = Arc::new(self.paths.clone());
        }
        if !self.sheet
            && self.delivery.numbers.is_empty()
            && (self.delivery.zip || !self.delivery.template.trim().is_empty())
        {
            self.delivery.numbers = (1..=self.paths.len()).collect();
        }
        if !self.sheet && self.delivery.numbers.is_empty() {
            let mut names = std::collections::HashMap::new();
            self.delivery.numbers = self
                .paths
                .iter()
                .map(|p| {
                    let n = names.entry(p.file_stem()).or_insert(0usize);
                    *n += 1;
                    *n
                })
                .collect();
        }
        self.saved = 0;
        self.errors.clear();
        self.delivery.estimate = None;
        self.delivery.failed.clear();
        self.delivery.folder = Some(folder.to_owned());
        self.cancel = Default::default();
    }
    pub(super) fn retry_failed(&mut self, ctx: &egui::Context, folder: PathBuf) {
        let failed = std::mem::take(&mut self.delivery.failed);
        if failed.is_empty() {
            return;
        }
        self.paths = failed.iter().map(|&i| self.paths[i].clone()).collect();
        if !self.delivery.numbers.is_empty() {
            self.delivery.numbers = failed.iter().map(|&i| self.delivery.numbers[i]).collect();
        }
        self.pos = 0;
        self.start(ctx, folder);
    }
    pub(super) fn finished(&mut self, ui: &mut egui::Ui) {
        if self.delivery.output > 0 {
            let (input, output) = (self.delivery.input, self.delivery.output);
            let saved = if input > output {
                format!(" · −{:.0}%", 100. * (input - output) as f64 / input as f64)
            } else {
                String::new()
            };
            ui.label(format!(
                "{} → {}{}",
                super::super::bytes_label(input),
                super::super::bytes_label(output),
                saved
            ));
        }
        let Some(folder) = self.delivery.folder.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            if self.saved > 0
                && ui
                    .add(ActionButton::new(Glyph::Folder, "Open export folder"))
                    .clicked()
            {
                self.delivery.open_error = open_folder(&folder).err();
            }
            if !self.delivery.failed.is_empty()
                && ui
                    .add(ActionButton::new(Glyph::Refresh, "Retry failed"))
                    .clicked()
            {
                self.retry_failed(ui.ctx(), folder);
            }
            if ui.add(ActionButton::new(Glyph::Close, "Close")).clicked() {
                ui.close();
            }
        });
        if let Some(err) = &self.delivery.open_error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
    }
}
pub(super) fn run_archive(
    plan: &Plan,
    paths: &[PathBuf],
    folder: &Path,
    limit: Option<u64>,
    cancel: &AtomicBool,
    (tx, ctx): (&mpsc::Sender<Progress>, &egui::Context),
    names: (&str, &[usize]),
) {
    let mut input = 0;
    let mut i = 0;
    let result = archive(plan, paths, folder, limit, cancel, names, |result| {
        if result.is_ok() {
            input += crate::archive::byte_len(&paths[i]).unwrap_or_default();
        }
        i += 1;
        let _ = tx.send(Progress::File(result));
        ctx.request_repaint();
    });
    let _ = tx.send(match result {
        Ok(output) => Progress::Bytes(input, output),
        Err(e) => Progress::Aborted(e),
    });
}
fn open_folder(folder: &Path) -> Result<(), String> {
    #[cfg(mac_app_store)]
    {
        let url = objc2_foundation::NSURL::from_file_path(folder).ok_or("Invalid folder")?;
        if !objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url) {
            return Err(tr("Open Folder").into());
        }
        Ok(())
    }
    #[cfg(not(mac_app_store))]
    std::process::Command::new(if cfg!(windows) {
        "explorer.exe"
    } else {
        "/usr/bin/open"
    })
    .arg(folder)
    .spawn()
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    fn plan() -> Plan {
        Plan {
            edited: false,
            stamp: None,
            edge: 0,
            format: "jpg",
            sharing: Sharing::default(),
            look: Default::default(),
        }
    }
    #[test]
    fn retry_keeps_template_numbers_and_disambiguates_equal_zip_names() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["a1.png", "a.png"].map(|p| dir.path().join(p));
        for p in &paths {
            RgbaImage::new(8, 8).save(p).unwrap();
        }
        archive(
            &plan(),
            &paths,
            dir.path(),
            None,
            &AtomicBool::new(false),
            ("{name}#", &[2, 12]),
            |r| r.unwrap(),
        )
        .unwrap();
        let zip = zip::ZipArchive::new(std::fs::File::open(dir.path().join("Seyir.zip")).unwrap())
            .unwrap();
        assert_eq!(zip.len(), 2);
        let names = zip.file_names().collect::<Result<Vec<_>, _>>().unwrap();
        assert!(names.iter().any(|n| n == "a12.jpg"));
        assert!(names.iter().any(|n| n == "a12 2.jpg"));
    }
    #[test]
    fn email_total_includes_zip_directory_preserves_existing_and_skips_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let img = d.join("same.png");
        let broken = d.join("bad.png");
        let src = RgbaImage::from_fn(350, 260, |x, y| {
            Rgba([x as u8, (y * x) as u8, y as u8, 255])
        });
        src.save(&img).unwrap();
        std::fs::write(&broken, b"incomplete").unwrap();
        let paths = [img.clone(), broken.clone(), img.clone()];
        let limit = 22000;
        let mut p = plan();
        p.sharing.target_kb = Some(allowance(limit, paths.len()));
        let mut results = vec![];
        let cancel = AtomicBool::new(false);
        std::fs::write(d.join("Seyir.zip"), b"keep").unwrap();
        archive(&p, &paths, d, Some(limit), &cancel, ("", &[]), |r| {
            results.push(r.is_ok())
        })
        .unwrap();
        assert_eq!(results, [true, false, true]);
        assert_eq!(std::fs::read(d.join("Seyir.zip")).unwrap(), b"keep");
        let zip = std::fs::File::open(d.join("Seyir 2.zip")).unwrap();
        assert!(zip.metadata().unwrap().len() <= limit);
        let mut zip = zip::ZipArchive::new(zip).unwrap();
        assert_eq!(zip.len(), 2);
        for i in 0..2 {
            let mut file = zip.by_index(i).unwrap();
            assert_eq!(file.enclosed_name().unwrap().components().count(), 1);
            let mut bytes = vec![];
            std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
            assert!(image::load_from_memory(&bytes).is_ok());
        }
        assert!(!entry_name(Path::new("..\\bad.png"), 0, "png").contains('\\'));
        assert!(archive(&p, &paths, d, Some(8), &cancel, ("", &[]), |_| {}).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(archive(&p, &paths, d, None, &cancel, ("", &[]), |_| {}).is_err());
        assert!(!d.join("Seyir 3.zip").exists());
    }
    #[test]
    fn saved_edit_project_is_used_by_batch_after_rename() {
        use crate::{
            crop::{CropSelection, editable},
            viewer::{
                local_edits,
                region_effect::{Mode, RegionEffect},
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = root.join("Gökyüzü.png");
        let new = root.join("Sky.png");
        let ctx = egui::Context::default();
        let src = RgbaImage::from_pixel(20, 18, image::Rgba([128, 60, 30, 255]));
        src.save(&old).unwrap();
        let base = decode::decode(&old).unwrap();
        let mut editor = CropSelection::new(0.);
        editor.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Mono).unwrap());
        editor.start_full(false);
        let expected = editor.apply_areas(src.clone());
        assert_ne!(expected, src);
        let version = local_edits::location(root, &old, &base).with_extension("seyir");
        editable::save_project(version, &src, &editor, false).unwrap();
        std::fs::rename(&old, &new).unwrap();
        local_edits::relocate(
            Some(root),
            &std::collections::HashMap::from([(old, Some(new.clone()))]),
        )
        .unwrap();
        let version = local_edits::location(root, &new, &base).with_extension("seyir");
        assert_eq!(source_at(&new, root, base).unwrap().pixels, expected);
        let steps = [
            editable::Step::Adjust(std::sync::Arc::new(editable::Snapshot::capture(
                &editor, true,
            ))),
            editable::Step::transform(crate::viewer::ProjectOperation::Rotate(90.)),
        ];
        editable::save_sequence(version, &src, &steps, true).unwrap();
        let saved = source_at(&new, root, decode::decode(&new).unwrap()).unwrap();
        assert_eq!(saved.pixels, image::imageops::rotate90(&expected));
    }

    #[test]
    fn saved_source_requires_matching_original_and_does_not_mask_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let path = d.join("original.png");
        RgbaImage::new(15, 11).save(&path).unwrap();
        let read = || source_at(&path, d, decode::decode(&path).unwrap());
        assert_eq!(read().unwrap().pixels.width(), 15);
        let saved = super::super::super::local_edits::location(d, &path, &read().unwrap());
        RgbaImage::new(22, 18).save(&saved).unwrap();
        assert_eq!(read().unwrap().pixels.width(), 22);
        assert_eq!(plan().source(&path).unwrap().pixels.width(), 15);
        std::fs::write(saved, b"unfinished").unwrap();
        assert!(read().is_err());
        RgbaImage::new(12, 15).save(&path).unwrap();
        assert_eq!(read().unwrap().pixels.width(), 12);
    }
}
