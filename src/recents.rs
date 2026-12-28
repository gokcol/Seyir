//! Separate per-user histories for images and collage projects.
use crate::path_list;
use std::{
    io,
    path::{Path, PathBuf},
};

const MAX_RECENT_ITEMS: usize = 12;

#[derive(Default)]
pub(super) struct Recents {
    store: Option<PathBuf>,
    paths: Vec<PathBuf>,
    pending: Vec<PathBuf>,
    availability: Availability,
}

#[derive(Default)]
struct Availability {
    checked: Vec<PathBuf>,
    missing: Vec<PathBuf>,
    at: Option<std::time::Instant>,
    pending: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
}

fn missing(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| match path.metadata() {
            Ok(metadata) => !metadata.is_file(),
            // A saved bookmark is resolved only when the user opens the item.
            Err(e) => !(cfg!(mac_app_store) && e.kind() == io::ErrorKind::PermissionDenied),
        })
        .cloned()
        .collect()
}

impl Recents {
    pub(super) fn load() -> Self {
        Self::load_list("recent-images")
    }

    pub(super) fn projects() -> Self {
        Self::load_list("recent-projects")
    }

    fn load_list(name: &str) -> Self {
        path_list::config_path(name)
            .map(Self::at)
            .unwrap_or_default()
    }

    pub(super) fn at(store: PathBuf) -> Self {
        let paths = match path_list::read_paths(&store, MAX_RECENT_ITEMS) {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("Could not read recent items: {error}");
                Vec::new()
            }
        };
        Self {
            store: Some(store),
            paths,
            ..Self::default()
        }
    }

    pub(super) fn record(&mut self, path: &Path) -> io::Result<()> {
        self.defer(path);
        self.flush()
    }
    pub(super) fn defer(&mut self, path: &Path) {
        if !path.is_absolute()
            || (self.pending.is_empty() && self.paths.first().is_some_and(|first| first == path))
        {
            return;
        }
        move_to_front(&mut self.paths, path);
        if self.store.is_some() {
            move_to_front(&mut self.pending, path);
        }
    }
    pub(super) fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty()
            && let Some(store) = &self.store
        {
            self.paths = path_list::update(store, MAX_RECENT_ITEMS, |paths| {
                for path in self.pending.iter().rev() {
                    move_to_front(paths, path);
                }
            })?;
            self.pending.clear();
        }
        Ok(())
    }

    pub(super) fn clear(&mut self) -> io::Result<()> {
        if let Some(store) = &self.store {
            path_list::update(store, MAX_RECENT_ITEMS, Vec::clear)?;
        }
        self.paths.clear();
        self.availability = Default::default();
        self.pending.clear();
        Ok(())
    }
    pub(super) fn forget_group(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) -> io::Result<()> {
        let remove = |paths: &mut Vec<PathBuf>| paths.retain(|p| !changes.contains_key(p));
        self.flush()?;
        remove(&mut self.pending);
        remove(&mut self.paths);
        if let Some(store) = &self.store {
            self.paths = path_list::update(store, MAX_RECENT_ITEMS, remove)?;
        }
        Ok(())
    }
    pub(super) fn forget(&mut self, path: &Path) -> io::Result<()> {
        self.flush()?;
        self.paths.retain(|p| p != path);
        self.pending.retain(|p| p != path);
        if let Some(store) = &self.store {
            self.paths =
                path_list::update(store, MAX_RECENT_ITEMS, |paths| paths.retain(|p| p != path))?;
        }
        Ok(())
    }

    pub(super) fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    // Never stat an unplugged drive from the menu's paint pass. Only
    // one probe runs per list, and an old result cannot hide a new entry.
    pub(super) fn available<'a>(
        &'a mut self,
        ctx: &eframe::egui::Context,
    ) -> impl Iterator<Item = &'a Path> + use<'a> {
        use std::time::{Duration, Instant};
        let a = &mut self.availability;
        if let Some(rx) = &a.pending
            && !ctx.input(|i| i.pointer.any_down())
        {
            match rx.try_recv() {
                Ok(result) => {
                    if a.checked == self.paths {
                        a.missing = result;
                        a.at = Some(Instant::now());
                    }
                    a.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => a.pending = None,
                Err(_) => {}
            }
        }
        if a.pending.is_none()
            && !self.paths.is_empty()
            && (a.checked != self.paths
                || a.at
                    .is_none_or(|at| at.elapsed() >= Duration::from_secs(10)))
        {
            if a.checked != self.paths {
                a.missing.clear();
            }
            a.checked.clone_from(&self.paths);
            let query = self.paths.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            a.pending = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                if tx.send(missing(&query)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        self.paths
            .iter()
            .filter(|p| !a.missing.contains(p))
            .map(PathBuf::as_path)
    }
}

fn move_to_front(paths: &mut Vec<PathBuf>, path: &Path) {
    paths.retain(|candidate| candidate != path);
    paths.insert(0, path.to_owned());
    paths.truncate(MAX_RECENT_ITEMS);
}

impl super::Viewer {
    pub(super) fn visual_recents(&mut self, ctx: &eframe::egui::Context) {
        use super::{egui, path_name, tr};
        if !self.tools.recents {
            return;
        }
        if self.browse.private {
            self.tools.recents = false;
            return;
        }
        let mut selected = None;
        let mut missing = vec![];
        let modal = egui::Modal::new("recent-photos".into())
            .frame(crate::theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 56.).clamp(220., 640.);
                ui.set_width(width);
                super::panel_ui::dialog_heading(ui, tr("Recently viewed"));
                ui.separator();
                let cols = (width / 145.).floor().max(1.) as usize;
                let side = (width + ui.spacing().item_spacing.x) / cols as f32
                    - ui.spacing().item_spacing.x;
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 148.).max(100.))
                    .show(ui, |ui| {
                        let paths: Vec<_> = self.recents.available(ctx).collect();
                        if paths.is_empty() {
                            ui.label(tr("No recent images available"));
                        }
                        for row in paths.chunks(cols) {
                            ui.horizontal(|ui| {
                                for &path in row {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(side, 122.),
                                        egui::Sense::click(),
                                    );
                                    let mut preview = rect.shrink(5.);
                                    preview.max.y -= 24.;
                                    ui.painter().rect_filled(
                                        rect,
                                        8,
                                        if resp.hovered() {
                                            ui.visuals().selection.bg_fill
                                        } else {
                                            ui.visuals().faint_bg_color
                                        },
                                    );
                                    if let Some(tex) = self.thumbnails.texture(path) {
                                        let size = tex.size_vec2();
                                        egui::Image::new(tex).corner_radius(5).paint_at(
                                            ui,
                                            egui::Rect::from_center_size(
                                                preview.center(),
                                                size * (preview.size() / size).min_elem(),
                                            ),
                                        );
                                    } else if self.thumbnails.online_only(path) {
                                        super::panel_ui::cloud_preview(ui, preview);
                                    }
                                    if self.thumbnails.needs(path, side) {
                                        missing.push(path.to_owned());
                                    }
                                    super::panel_ui::clipped_text(
                                        ui,
                                        egui::Rect::from_min_max(
                                            preview.left_bottom(),
                                            rect.right_bottom(),
                                        ),
                                        &path_name(path),
                                        12.,
                                        ui.visuals().text_color(),
                                    );
                                    let tip = self
                                        .thumbnails
                                        .label(path, &path.display().to_string())
                                        .into_owned();
                                    if resp.on_hover_text(tip).clicked() {
                                        selected = Some(path.to_owned());
                                    }
                                }
                            });
                        }
                    });
                super::panel_ui::close_footer(ui);
            });
        if modal.should_close() || selected.is_some() {
            self.tools.recents = false;
        }
        if let Some(path) = selected {
            self.open_input(ctx, vec![path]);
        } else {
            self.request_thumbnails(missing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    #[test]
    fn rapid_navigation_defers_persistence_and_merges_the_last_twelve_photos() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("recent");
        let mut recent = Recents::at(store.clone());
        for n in 0..100 {
            recent.defer(&tmp.path().join(format!("{n}.png")));
        }
        assert!(!store.exists());
        assert_eq!(recent.paths().len(), MAX_RECENT_ITEMS);
        recent.flush().unwrap();
        let read = Recents::at(store);
        assert_eq!(read.paths(), recent.paths());
        assert!(read.paths()[0].ends_with("99.png"));
    }
    #[test]
    fn preserves_paths_and_merges_history_from_multiple_viewers() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("recent-images");
        let mut main = Recents::at(store.clone());
        let mut another = Recents::at(store.clone());
        let first = directory.path().join("İstanbul 🖼️.png");
        let second = directory.path().join("Çiçek.png");
        fs::write(&first, []).unwrap();
        fs::write(&second, []).unwrap();
        main.record(&first).unwrap();
        another.record(&second).unwrap();
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_ITEMS).unwrap(),
            [second.clone(), first.clone()]
        );
        another.record(&first).unwrap();
        fs::remove_file(&second).unwrap();

        let mut reopened = Recents::at(store.clone());
        let ctx = eframe::egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while reopened.available(&ctx).count() != 1 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(
            reopened.available(&ctx).collect::<Vec<_>>(),
            [first.as_path()]
        );
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_ITEMS).unwrap(),
            [first, second]
        );
        for i in 0..MAX_RECENT_ITEMS {
            reopened
                .record(&directory.path().join(format!("Image {i}.png")))
                .unwrap();
        }
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_ITEMS)
                .unwrap()
                .len(),
            MAX_RECENT_ITEMS
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_newlines_and_non_unicode_bytes_in_native_paths() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("recent-images");
        let image = directory
            .path()
            .join(OsString::from_vec(b"Line\n\xff name.png".to_vec()));
        Recents::at(store.clone()).record(&image).unwrap();
        assert_eq!(
            path_list::read_paths(&store, MAX_RECENT_ITEMS).unwrap(),
            [image]
        );
    }
}
