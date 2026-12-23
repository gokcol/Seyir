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
            pending: Vec::new(),
        }
    }

    pub(super) fn record(&mut self, path: &Path) -> io::Result<()> {
        if !path.is_absolute()
            || (self.pending.is_empty() && self.paths.first().is_some_and(|first| first == path))
        {
            return Ok(());
        }
        move_to_front(&mut self.paths, path);
        if let Some(store) = &self.store {
            move_to_front(&mut self.pending, path);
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
        self.pending.clear();
        Ok(())
    }
    pub(super) fn forget_group(
        &mut self,
        changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
    ) -> io::Result<()> {
        let remove = |paths: &mut Vec<PathBuf>| paths.retain(|p| !changes.contains_key(p));
        remove(&mut self.pending);
        remove(&mut self.paths);
        if let Some(store) = &self.store {
            self.paths = path_list::update(store, MAX_RECENT_ITEMS, remove)?;
        }
        Ok(())
    }
    pub(super) fn forget(&mut self, path: &Path) -> io::Result<()> {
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

    pub(super) fn available(&self) -> impl Iterator<Item = &Path> {
        self.paths
            .iter()
            .map(PathBuf::as_path)
            .filter(|path| match path.metadata() {
                Ok(metadata) => metadata.is_file(),
                // A saved bookmark is resolved only when the user opens the item.
                Err(e) => cfg!(mac_app_store) && e.kind() == io::ErrorKind::PermissionDenied,
            })
    }
}

fn move_to_front(paths: &mut Vec<PathBuf>, path: &Path) {
    paths.retain(|candidate| candidate != path);
    paths.insert(0, path.to_owned());
    paths.truncate(MAX_RECENT_ITEMS);
}

impl super::Viewer {
    pub(super) fn visual_recents(&mut self, ctx: &eframe::egui::Context) {
        use super::{
            egui,
            panel_ui::{ActionButton, Glyph},
            path_name, tr,
        };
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
                ui.horizontal(|ui| {
                    ui.heading(tr("Recently viewed"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Close, "Close").compact(true))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                });
                ui.separator();
                let cols = (width / 145.).floor().max(1.) as usize;
                let side = (width + ui.spacing().item_spacing.x) / cols as f32
                    - ui.spacing().item_spacing.x;
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 148.).max(100.))
                    .show(ui, |ui| {
                        let paths: Vec<_> = self.recents.available().collect();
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
                                    } else if self.thumbnails.needs(path, side) {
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
                                    if resp.on_hover_text(path.display().to_string()).clicked() {
                                        selected = Some(path.to_owned());
                                    }
                                }
                            });
                        }
                    });
            });
        if modal.should_close() || selected.is_some() {
            self.tools.recents = false;
        }
        if let Some(path) = selected {
            self.stop_slideshow(ctx);
            self.open_paths(vec![path]);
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
        assert_eq!(reopened.available().collect::<Vec<_>>(), [first.as_path()]);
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
