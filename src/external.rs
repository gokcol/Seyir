//! Detect saves by other applications independently of directory timestamps.
//! Poll only the current local file and a rotating sample of visible thumbnails.
//! The UI keeps its existing texture until a stable replacement has decoded.
use super::*;
use work::Stamp;

const INTERVAL: Duration = Duration::from_millis(1500);
const BATCH: usize = 32;

pub(super) fn local_stamp(path: &Path) -> Option<Stamp> {
    if crate::archive::parent(path).is_some() {
        return None;
    }
    let meta = path.metadata().ok()?;
    (meta.is_file() && !decode::online_metadata(&meta)).then(|| Stamp::new(&meta))
}

struct Probe {
    generation: u64,
    current: Option<(PathBuf, Option<Stamp>)>,
    tiles: Vec<(PathBuf, Stamp)>,
}

pub(super) struct Changes {
    generation: u64,
    tiles: Vec<(PathBuf, Stamp)>,
    stamp: Option<Stamp>,
    photo: Option<Loaded>,
}

pub(super) struct Watch {
    cache: Arc<Mutex<ImageCache>>,
    worker: Option<Latest<Probe>>,
    request: u64,
    generation: u64,
    known: Option<Stamp>,
    last: Option<Instant>,
    cursor: usize,
    pub(super) incoming: Option<Loaded>,
    focused: bool,
}

impl Watch {
    pub(super) fn new(cache: Arc<Mutex<ImageCache>>) -> Self {
        Self {
            cache,
            worker: None,
            request: 0,
            generation: 0,
            known: None,
            last: None,
            cursor: 0,
            incoming: None,
            focused: false,
        }
    }

    pub(super) fn bind(&mut self, request: u64, stamp: Option<Stamp>) {
        self.request = request;
        self.generation = self.generation.wrapping_add(1);
        self.known = stamp;
        self.incoming = None;
        self.last = stamp.map(|_| Instant::now());
    }

    pub(super) fn confirming(&self) -> bool {
        self.incoming.is_some()
    }
}

// Limit costly decode retries on a corrupt replacement. A new file
// revision, including a writer completing its save, bypasses the delay.
type FailedRead = Option<(u64, Stamp, Instant)>;

impl Probe {
    #[cfg(test)]
    fn inspect(
        self,
        cache: &Mutex<ImageCache>,
        max_side: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Changes> {
        self.inspect_with_retry(cache, max_side, cancelled, &mut None)
    }

    fn inspect_with_retry(
        self,
        cache: &Mutex<ImageCache>,
        max_side: u32,
        cancelled: &dyn Fn() -> bool,
        failed: &mut FailedRead,
    ) -> Option<Changes> {
        let mut result = Changes {
            generation: self.generation,
            tiles: Vec::new(),
            stamp: None,
            photo: None,
        };
        if let Some((path, known)) = self.current
            && let Some(stamp) = local_stamp(&path)
            && Some(stamp) != known
        {
            if known.is_none() {
                // A rename or successful metadata write needs a fresh baseline.
                result.stamp = Some(stamp);
            } else if stamp.len > 0
                && !failed.is_some_and(|(generation, bad, at)| {
                    self.generation == generation
                        && bad == stamp
                        && at.elapsed() < Duration::from_secs(30)
                })
            {
                // Some editors truncate in place before writing. Never replace the
                // old image with a partial decode or fetch a cloud placeholder.
                std::thread::sleep(Duration::from_millis(220));
                if !cancelled() && local_stamp(&path) == Some(stamp) {
                    match ImageCache::load(cache, &path) {
                        Ok(image) if local_stamp(&path) == Some(stamp) => {
                            *failed = None;
                            result.stamp = Some(stamp);
                            result.photo =
                                Some(Loaded::from_file(image, max_side, Some(stamp), &[]));
                        }
                        Err(_) => *failed = Some((self.generation, stamp, Instant::now())),
                        _ => {}
                    }
                }
            }
        }
        for (path, expected) in self.tiles {
            if cancelled() {
                break;
            }
            if let Ok(meta) = path.metadata()
                && (decode::online_metadata(&meta) || Stamp::new(&meta) != expected)
            {
                result.tiles.push((path, expected));
            }
        }
        (result.stamp.is_some() || !result.tiles.is_empty()).then_some(result)
    }
}

impl Viewer {
    pub(super) fn rebase_external(&mut self) {
        self.external.bind(self.image_request, None);
    }

    fn can_refresh_photo(&self, ctx: &egui::Context) -> bool {
        self.picture.is_some()
            && !self.loading
            && !self.editing_image
            && !self.saving_image
            && !self.info.saving
            && !self.settings_open
            && !self.image_dialog_open()
            && self.slideshow.is_none()
            && self.tools.grid.is_none()
            && self.recovery.offer.is_none()
            && !egui::Popup::is_any_open(ctx)
            && !ctx.input(|i| i.pointer.any_down())
    }

    pub(super) fn external_tick(&mut self, ctx: &egui::Context) {
        let frame = self.thumbnails.frame;
        self.thumbnails.frame = frame.wrapping_add(1);
        if self.external.request != self.image_request {
            self.rebase_external();
        }
        let focused = ctx.input(|i| i.focused);
        let returned = focused && !self.external.focused;
        self.external.focused = focused;
        if !focused || self.browse.unavailable.is_some() {
            return;
        }
        let current = self.can_refresh_photo(ctx) && self.file.is_some();
        if !current && self.thumbnails.images.is_empty() {
            return;
        }
        if !returned && let Some(last) = self.external.last {
            let remaining = INTERVAL.saturating_sub(last.elapsed());
            if !remaining.is_zero() {
                ctx.request_repaint_after(remaining);
                return;
            }
        }
        let current = self
            .file
            .as_deref()
            .filter(|p| current && crate::archive::parent(p).is_none())
            .map(|p| (p.to_owned(), self.external.known));
        let mut tiles = Vec::new();
        let order = &self.thumbnails.order;
        for _ in 0..order.len() {
            self.external.cursor %= order.len();
            let path = &order[self.external.cursor];
            self.external.cursor += 1;
            if let Some(item) = self.thumbnails.images.get(path)
                && item.seen.get() == frame
                && let Some(stamp) = item.stamp
            {
                tiles.push((path.clone(), stamp));
                if tiles.len() == BATCH {
                    break;
                }
            }
        }
        // Share the folder watcher's next wake-up when it is already running.
        self.external.last = Some(
            self.browse
                .checked
                .filter(|t| t.elapsed() < INTERVAL)
                .unwrap_or_else(Instant::now),
        );
        if current.is_none() && tiles.is_empty() {
            return;
        }
        let worker = self.external.worker.get_or_insert_with(|| {
            let cache = self.external.cache.clone();
            let notify = post(self.sender.clone(), ctx.clone());
            let max_side = self.max_texture_side;
            let mut failed = None;
            Latest::cancellable(move |probe: Probe, cancelled| {
                if let Some(changed) =
                    probe.inspect_with_retry(&cache, max_side, cancelled, &mut failed)
                {
                    notify(Reply::External(changed));
                }
            })
        });
        worker.submit(Probe {
            generation: self.external.generation,
            current,
            tiles,
        });
        ctx.request_repaint_after(INTERVAL);
    }

    pub(super) fn receive_external(&mut self, ctx: &egui::Context, changed: Changes) {
        for (path, stamp) in changed.tiles {
            if let Some(item) = self.thumbnails.images.get(&path)
                && item.stamp == Some(stamp)
            {
                self.thumbnails.remove(&path);
            }
        }
        if self.external.request != self.image_request
            || changed.generation != self.external.generation
            || !self.can_refresh_photo(ctx)
            || changed.stamp.is_none()
        {
            return;
        }
        self.external.bind(self.image_request, changed.stamp);
        let Some(photo) = changed.photo else {
            self.extras.file_bytes = changed.stamp.map(|s| s.len);
            return;
        };
        if let Some(path) = &self.file {
            self.thumbnails.remove(path);
        }
        if self.has_pixel_edits()
            || self.canvas.angle != 0.
            || self.metadata_changed()
            || self.edit_history.can_redo()
        {
            self.external.incoming = Some(photo);
        } else {
            self.replace_external(ctx, photo);
        }
    }

    fn replace_external(&mut self, ctx: &egui::Context, photo: Loaded) {
        // Invalidate metadata and recovery replies for the old pixels. Avoid
        // file navigation, recents, transitions and scrolling the folder panel.
        self.image_request = self.image_request.wrapping_add(1);
        self.clear_image_edits();
        self.clear_info();
        self.transition = None;
        self.canvas = self.canvas.locked(true);
        self.display_photo(ctx, photo);
        if self.info.visible || self.tools.info {
            self.read_info();
        }
    }

    pub(super) fn external_prompt(&mut self, ctx: &egui::Context) {
        let mut reload = false;
        let mut keep = false;
        let modal = egui::Modal::new("external-change".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(240., 380.));
                let name = self.file.as_deref().map(path_name);
                panel_ui::dialog_title(
                    ui,
                    Glyph::Refresh,
                    "Image changed on disk",
                    name.as_deref(),
                );
                ui.add_space(8.);
                crate::i18n::paragraph(
                    ui,
                    "Reloading discards your current edits. Keep editing to save a separate copy.",
                    false,
                );
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    keep =
                        panel_ui::dialog_button(ui, Glyph::Check, "Keep editing", true).clicked();
                    reload = panel_ui::dialog_button(ui, Glyph::Refresh, "Reload", false).clicked();
                });
            });
        if reload && let Some(photo) = self.external.incoming.take() {
            self.replace_external(ctx, photo);
        } else if keep || modal.should_close() {
            self.external.incoming = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn write(path: &Path, width: u32) {
        RgbaImage::from_pixel(width, 41, Rgba([71, 113, 211, 255]))
            .save(path)
            .unwrap();
    }

    fn fixture(folder: &Path) -> (egui::Context, Viewer, PathBuf) {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let file = folder.join("source.png");
        write(&file, 37);
        v.open_input(&ctx, vec![file.clone()]);
        wait(&mut v, &ctx, |v| !v.loading && v.picture.is_some());
        assert_eq!(v.external.known, local_stamp(&file));
        (ctx, v, file)
    }

    fn wait(v: &mut Viewer, ctx: &egui::Context, done: impl Fn(&Viewer) -> bool) {
        let start = Instant::now();
        while !done(v) {
            v.receive(ctx);
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn check(v: &Viewer) -> Option<Changes> {
        Probe {
            generation: v.external.generation,
            current: Some((v.file.clone().unwrap(), v.external.known)),
            tiles: vec![],
        }
        .inspect(&v.external.cache, 1024, &|| false)
    }

    #[test]
    fn background_refresh_swaps_only_complete_images_and_preserves_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut v, path) = fixture(dir.path());
        let original = v.picture.as_ref().unwrap().1.id();
        let folder = v.folder_request;
        let first = v.image_request;
        v.canvas.set_zoom(3.);
        assert!(check(&v).is_none());
        std::fs::write(&path, b"partial file").unwrap();
        assert!(check(&v).is_none());
        assert_eq!(v.picture.as_ref().unwrap().1.id(), original);
        write(&path, 123);
        let _ = ctx.run(
            egui::RawInput {
                focused: false,
                ..Default::default()
            },
            |ctx| v.external_tick(ctx),
        );
        assert!(v.external.worker.is_none());
        let _ = ctx.run(
            egui::RawInput {
                focused: true,
                ..Default::default()
            },
            |ctx| v.external_tick(ctx),
        );
        assert!(v.external.worker.is_some());
        wait(&mut v, &ctx, |v| v.image_request != first);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.width(), 123);
        assert_eq!(v.canvas.zoom_ratio(), 3.);
        assert_eq!(v.folder_request, folder);
        assert!(v.transition.is_none() && !v.loading && !v.external.confirming());
        assert!(check(&v).is_none());
    }

    #[test]
    fn external_changes_do_not_overwrite_edits_or_cross_files_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut v, path) = fixture(dir.path());
        v.canvas.angle = 12.;
        write(&path, 55);
        let changed = check(&v).unwrap();
        v.receive_external(&ctx, changed);
        assert!(v.external.confirming() && v.image_dialog_open());
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.width(), 37);
        assert_eq!(v.canvas.angle, 12.);
        // Keep editing suppresses repeated prompts for that exact revision.
        v.external.incoming.take();
        assert!(check(&v).is_none());
        v.canvas.angle = 0.;
        v.info.draft = Some(EditableMetadata {
            title: "My unsaved title".into(),
            ..Default::default()
        });
        write(&path, 226);
        let changed = check(&v).unwrap();
        v.receive_external(&ctx, changed);
        assert!(v.external.confirming() && v.metadata_changed());
        let incoming = v.external.incoming.take().unwrap();
        v.replace_external(&ctx, incoming);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.width(), 226);
        assert!(!v.metadata_changed());
        write(&path, 487);
        let delayed = check(&v).unwrap();
        v.rebase_external();
        v.receive_external(&ctx, delayed);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.width(), 226);
        let baseline = check(&v).unwrap();
        v.receive_external(&ctx, baseline);
        assert!(check(&v).is_none());
        write(&path, 743);
        let stale = check(&v).unwrap();
        let other = dir.path().join("other.png");
        write(&other, 400);
        v.load_file(other, TransitionStyle::Instant, true);
        v.receive_external(&ctx, stale);
        wait(&mut v, &ctx, |v| !v.loading);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.width(), 400);
    }

    #[test]
    fn changed_thumbnail_is_invalidated_without_flushing_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut v, _) = fixture(dir.path());
        let a = dir.path().join("one.png");
        let b = dir.path().join("two.png");
        let mut tiles = vec![];
        for p in [&a, &b] {
            write(p, 13);
            let stamp = local_stamp(p).unwrap();
            tiles.push((p.clone(), stamp));
            let tex = load_texture(&ctx, "test", &RgbaImage::new(8, 8));
            v.thumbnails
                .insert_stamped(p.clone(), 100, Some(stamp), Ok(tex));
        }
        write(&a, 233);
        let changed = Probe {
            generation: v.external.generation,
            current: None,
            tiles,
        }
        .inspect(&v.external.cache, 1024, &|| false)
        .unwrap();
        assert_eq!(changed.tiles.len(), 1);
        v.receive_external(&ctx, changed);
        assert!(v.thumbnails.texture(&a).is_none());
        assert!(v.thumbnails.texture(&b).is_some());
        assert_eq!(v.thumbnails.pixels, 64);

        // A temporary decode failure stays quiet until the file changes.
        std::fs::write(&a, b"incomplete").unwrap();
        let broken = local_stamp(&a).unwrap();
        v.thumbnails
            .insert_stamped(a.clone(), 100, Some(broken), Err(Unavailable::Failed));
        assert!(!v.thumbnails.needs(&a, 100.));
        let probe = || Probe {
            generation: 0,
            current: None,
            tiles: vec![(a.clone(), broken)],
        };
        assert!(
            probe()
                .inspect(&v.external.cache, 1024, &|| false)
                .is_none()
        );
        write(&a, 91);
        let fixed = probe().inspect(&v.external.cache, 1024, &|| false).unwrap();
        v.receive_external(&ctx, fixed);
        assert!(v.thumbnails.needs(&a, 100.));
        assert_eq!(v.thumbnails.pixels, 64);
    }
}
