//! A manually saved working version. Opening the source always starts on the original.
use super::panel_ui::{ActionButton, Glyph};
use super::{
    Decoded, ExportImage, Loaded, Reply, Viewer, bytes_label, panel_ui, post, reveal, reveal_label,
    work::Latest,
};
use crate::{canvas, decode, i18n::tr, path_list};
use eframe::egui;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

pub(super) struct Version {
    path: PathBuf,
    size: u64,
}

struct Probe {
    id: u64,
    root: PathBuf,
    path: PathBuf,
    source: Arc<Decoded>,
}

pub(super) struct LocalEdits {
    worker: Latest<Probe>,
    pub available: Option<Version>,
    pub request: u64,
    pub saved: Option<(Weak<Decoded>, f32)>,
    root: Option<PathBuf>,
}

impl LocalEdits {
    pub(super) fn new(send: impl Fn(Reply) + Send + 'static) -> Self {
        let worker = Latest::start(move |job: Probe| {
            // Avoid hashing a photo until local versions have been used.
            let version = job
                .root
                .is_dir()
                .then(|| location(&job.root, &job.path, &job.source))
                .and_then(|path| {
                    let meta = fs::metadata(&path).ok()?;
                    meta.is_file().then_some(Version {
                        path,
                        size: meta.len(),
                    })
                });
            send(Reply::LocalAvailable(job.id, version));
        });
        Self {
            worker,
            root: path_list::config_path("local-edits"),
            available: None,
            request: 0,
            saved: None,
        }
    }
    pub(super) fn reset(&mut self) {
        self.saved = None;
        self.available = None;
        self.request = self.request.wrapping_add(1);
    }
}

fn location(root: &Path, file: &Path, original: &Decoded) -> PathBuf {
    // Stable native-path fingerprint plus the decoded original's content and dimensions.
    let path = file
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    let original = &original.pixels;
    let (w, h) = original.dimensions();
    let content = crc32fast::hash(original.as_raw());
    root.join(format!("{path:016x}-{w}x{h}-{content:08x}.png"))
}
fn store(root: &Path, image: &ExportImage) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    let rendered;
    let pixels = if image.angle == 0. {
        &image.source.pixels
    } else {
        rendered = canvas::oriented_pixels(&image.source.pixels, image.angle)?;
        &rendered
    };
    pixels
        .write_to(&mut temp, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    // Do not replace a known good version with a file our decoder cannot reopen.
    decode::decode(temp.path())?;
    temp.persist(location(root, &image.path, &image.original))
        .map_err(|e| e.to_string())?;
    Ok(())
}
impl Viewer {
    pub(super) fn discover_local(&mut self) {
        let (Some(root), Some(path), Some(source)) = (
            self.local.root.clone(),
            self.file.clone(),
            self.original.clone(),
        ) else {
            return;
        };
        self.local.request = self.local.request.wrapping_add(1);
        self.local.worker.submit(Probe {
            id: self.local.request,
            root,
            path,
            source,
        });
    }

    pub(super) fn local_info(&mut self, ui: &mut egui::Ui) {
        let Some(version) = self.local.available.as_ref() else {
            return;
        };
        let path = version.path.clone();
        let size = bytes_label(version.size);
        ui.add_space(7.);
        egui::Frame::new()
            .inner_margin(8)
            .corner_radius(9)
            .fill(ui.visuals().selection.bg_fill.gamma_multiply(0.32))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(tr("Local edits"));
                    ui.weak(size);
                    if panel_ui::action(ui, panel_ui::Glyph::Reveal, reveal_label(), None, false)
                        .clicked()
                        && let Err(e) = reveal(&path)
                    {
                        self.report(Err(e));
                    }
                });
                if self.local_is_current() {
                    ui.small(tr("Local version saved"));
                } else if ui
                    .add_enabled(
                        self.can_transform_image(),
                        ActionButton::new(Glyph::Undo, "Restore local version"),
                    )
                    .clicked()
                {
                    self.local_version(ui.ctx(), false)
                }
            });
    }

    pub(super) fn local_is_current(&self) -> bool {
        self.local.saved.as_ref().is_some_and(|(source, angle)| {
            *angle == self.canvas.angle
                && self
                    .picture
                    .as_ref()
                    .is_some_and(|(current, _)| std::ptr::eq(source.as_ptr(), Arc::as_ptr(current)))
        })
    }
    fn mark_local(&mut self) {
        self.local.saved = self
            .picture
            .as_ref()
            .map(|(p, _)| (Arc::downgrade(p), self.canvas.angle))
    }
    pub(super) fn local_version(&mut self, ctx: &egui::Context, save: bool) {
        if !self.can_transform_image() {
            return;
        }
        let Some(image) = self.output_image() else {
            return;
        };
        let root = self.local.root.clone();
        let Some(root) = root else {
            self.report(Err("Local storage unavailable".into()));
            return;
        };
        let token = self.image_request;
        let max_side = self.max_texture_side;
        self.saving_image = save;
        self.editing_image = !save;
        let send = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = if save {
                store(&root, &image).map(|_| None)
            } else {
                let path = location(&root, &image.path, &image.original);
                if !path.is_file() {
                    Err("No local version".into())
                } else {
                    decode::decode(&path).map(|mut data| {
                        data.format = image.original.format.clone();
                        Some(Loaded::new(Arc::new(data), max_side))
                    })
                }
            };
            send(Reply::Local(token, result))
        });
    }
    pub(super) fn finish_local(
        &mut self,
        ctx: &egui::Context,
        token: u64,
        result: Result<Option<Loaded>, String>,
    ) {
        self.saving_image = false;
        if self.image_request != token {
            return;
        }
        self.editing_image = false;
        match result {
            Ok(Some(loaded)) => {
                self.receive_image_edit(ctx, Ok(loaded), false);
                self.mark_local();
            }
            Ok(None) => {
                self.mark_local();
                self.discover_local();
                self.report(Ok(tr("Local version saved").to_string()));
                if self.pending_leave.is_some() {
                    self.continue_leaving(ctx)
                }
            }
            Err(e) => {
                self.discover_local();
                self.report(Err(tr(&e).to_owned()));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_edits_survive_reopen_are_undoable_and_never_replace_originals() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("photo.png");
        image::RgbaImage::from_pixel(13, 7, image::Rgba([57, 100, 120, 200]))
            .save(&path)
            .unwrap();
        let bytes = fs::read(&path).unwrap();
        let ctx = egui::Context::default();
        let wait = |v: &mut Viewer| {
            let start = std::time::Instant::now();
            while v.loading || v.editing_image || v.saving_image {
                v.receive(&ctx);
                assert!(start.elapsed().as_secs() < 6);
                std::thread::sleep(std::time::Duration::from_millis(2))
            }
        };
        let open = || {
            let mut v = Viewer::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Default::default(),
            );
            v.local.root = Some(root.path().join("versions"));
            v.open_paths(vec![path.clone()]);
            wait(&mut v);
            v
        };
        let restore = super::super::view_tools::Tool::RestoreLocal;
        let mut v = open();
        assert!(!restore.enabled(&v));
        v.canvas.angle = 90.;
        v.local_version(&ctx, true);
        wait(&mut v);
        assert!(v.local_is_current(), "{}", v.status);
        assert!(!v.guard_edits(super::super::Destination::Close));
        drop(v);
        let mut v = open();
        let start = std::time::Instant::now();
        while v.local.available.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(restore.enabled(&v));
        assert!(v.local.available.as_ref().unwrap().size > 0);
        v.local_version(&ctx, false);
        wait(&mut v);
        assert!(v.local_is_current(), "{}", v.status);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (7, 13));
        assert!(!restore.enabled(&v));
        v.step_edit_history(false);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (13, 7));
        assert!(!v.local_is_current());
        assert!(restore.enabled(&v));
        v.step_edit_history(true);
        assert!(v.local_is_current());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let stale_id = v.local.request;
        let stale = v.local.available.take();
        v.local.reset();
        v.sender
            .send(Reply::LocalAvailable(stale_id, stale))
            .unwrap();
        v.receive(&ctx);
        assert!(v.local.available.is_none());
        image::RgbaImage::new(13, 7).save(&path).unwrap();
        let mut v = open();
        v.local_version(&ctx, false);
        wait(&mut v);
        assert!(v.error && !v.has_pixel_edits());
    }
}
