//! The browser indexes visible folders off the UI thread. Both the covers and
//! the expanded gallery use the viewer's existing thumbnail workers and budget.
use super::{Viewer, egui, work};
use crate::{decode, gallery};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

struct Scanner<T> {
    worker: work::Latest<PathBuf>,
    replies: mpsc::Receiver<(PathBuf, T)>,
}

impl<T: Send + 'static> Scanner<T> {
    fn new(ctx: &egui::Context, scan: impl Fn(&Path) -> T + Send + 'static) -> Self {
        let (tx, replies) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = work::Latest::start(move |path: PathBuf| {
            let result = scan(&path);
            if tx.send((path, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        Self { worker, replies }
    }
}

pub(super) struct Cover {
    pub photos: Vec<PathBuf>,
    pub count: Option<usize>,
    updated: Instant,
}

impl Cover {
    fn read(folder: &Path) -> Self {
        // Count files with one shallow pass. Retain only three candidate names
        // even when a photo library contains tens of thousands of pictures.
        let mut photos = Vec::with_capacity(4);
        let count = std::fs::read_dir(folder).ok().map(|files| {
            let mut count = 0;
            for file in files.flatten() {
                let path = file.path();
                if !decode::recognized_path(&path)
                    || file.file_name().as_encoded_bytes().starts_with(b".")
                    || !file.file_type().is_ok_and(|t| t.is_file())
                {
                    continue;
                }
                count += 1;
                let index = photos.partition_point(|p| p < &path);
                if index < 3 && !decode::online_only(&path) {
                    photos.insert(index, path);
                    photos.truncate(3);
                }
            }
            count
        });
        Self {
            photos,
            count,
            updated: Instant::now(),
        }
    }
}

#[derive(Default)]
pub(super) struct Covers {
    scanner: Option<Scanner<Cover>>,
    pending: Option<PathBuf>,
    cache: HashMap<PathBuf, Cover>,
}

impl Covers {
    pub(super) fn forget(&mut self, folder: &Path) {
        self.cache.remove(folder);
        if self.pending.as_deref() == Some(folder) {
            self.pending = None;
        }
    }

    pub(super) fn receive(&mut self) {
        let Some(scanner) = &self.scanner else {
            return;
        };
        for (path, cover) in scanner.replies.try_iter() {
            if self.pending.as_ref() != Some(&path) {
                continue;
            }
            self.pending = None;
            if self.cache.len() >= 128
                && !self.cache.contains_key(&path)
                && let Some(oldest) = self
                    .cache
                    .iter()
                    .min_by_key(|(_, v)| v.updated)
                    .map(|(k, _)| k.clone())
            {
                self.cache.remove(&oldest);
            }
            self.cache.insert(path, cover);
        }
    }

    pub(super) fn visible(&self, folder: &Path) -> Option<&Cover> {
        self.cache.get(folder)
    }

    pub(super) fn needs(&self, path: &Path) -> bool {
        self.pending.is_none()
            && self
                .cache
                .get(path)
                .is_none_or(|c| c.updated.elapsed() > Duration::from_secs(30))
    }

    pub(super) fn request(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.scanner
            .get_or_insert_with(|| Scanner::new(ctx, Cover::read))
            .worker
            .submit(path.clone());
        self.pending = Some(path);
    }
}

type Listing = Result<Vec<work::Entry>, String>;

#[derive(Default)]
pub(super) struct Preview {
    pub folder: Option<PathBuf>,
    scanner: Option<Scanner<Listing>>,
    listing: Option<Listing>,
    selection: gallery::Selection,
    show_hidden: bool,
    pending: Option<PathBuf>,
}

impl Preview {
    pub(super) fn clear(&mut self) {
        self.selection.clear();
        self.folder = None;
        self.listing = None;
        self.pending = None;
    }

    pub(super) fn select(&mut self, folder: PathBuf) {
        if self.folder.as_ref() != Some(&folder) {
            self.clear();
            self.folder = Some(folder);
        }
    }

    fn poll(&mut self, ctx: &egui::Context, folder: &Path, show_hidden: bool) {
        if self.show_hidden != show_hidden {
            self.show_hidden = show_hidden;
            self.scanner = None;
            self.pending = None;
            self.listing = None;
        }
        let scanner = self.scanner.get_or_insert_with(|| {
            Scanner::new(ctx, move |path| {
                work::scan_directory(path, work::Sort::Name, show_hidden, || false)
            })
        });
        for (path, listing) in scanner.replies.try_iter() {
            if path == folder && self.pending.as_ref() == Some(&path) {
                self.selection.clear();
                self.listing = Some(listing);
                self.pending = None;
            }
        }
        if self.listing.is_none() && self.pending.is_none() {
            scanner.worker.submit(folder.to_owned());
            self.pending = Some(folder.to_owned());
        }
    }
}

impl Viewer {
    /// Selecting a favourite previews that directory without switching the main
    /// document, leaving any pending edits alone until an image is opened.
    pub(super) fn favourite_preview(&mut self, ui: &mut egui::Ui) {
        use super::{Glyph, panel_ui, path_name};
        let Some(folder) = self.favourites.preview.folder.clone() else {
            crate::i18n::paragraph(ui, "Star a folder to save it here.", true);
            return;
        };
        let current = self.folder.as_ref() == Some(&folder) && !self.browse.scope.active();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if panel_ui::browser_action(ui, Glyph::Folder, "Open folder").clicked() {
                self.open_favourite(folder.clone());
            }
            let width = (ui.available_width() - 64.).max(1.);
            ui.add_sized(
                [width, 28.],
                egui::Label::new(egui::RichText::new(path_name(&folder)).strong()).truncate(),
            )
            .on_hover_text(work::display_name(folder.as_os_str()));
            if panel_ui::browser_action(ui, Glyph::Refresh, "Refresh folder").clicked() {
                self.favourites.preview.listing = None;
                self.favourites.artwork.forget(&folder);
                if current {
                    self.refresh_folder();
                }
            }
            if panel_ui::browser_action(ui, Glyph::Close, "Close").clicked() {
                self.favourites.preview.clear();
            }
        });
        if self.favourites.preview.folder.is_none() {
            return;
        }
        ui.separator();
        let focus = if current {
            std::mem::take(&mut self.focus_folder_file)
                .then(|| self.current_index())
                .flatten()
        } else {
            None
        };
        let entries = if current {
            &self.entries
        } else {
            #[cfg(mac_app_store)]
            if self.favourites.preview.pending.is_none()
                && self.favourites.preview.listing.is_none()
            {
                self.store.access.restore(&folder);
            }
            self.favourites
                .preview
                .poll(ui.ctx(), &folder, self.show_hidden_folders);
            match self.favourites.preview.listing.as_ref() {
                None => {
                    ui.spinner();
                    return;
                }
                Some(Err(_)) => {
                    crate::i18n::paragraph(ui, "Folder unavailable", true);
                    if ui
                        .add(super::ActionButton::new(Glyph::Folder, "Open folder"))
                        .clicked()
                    {
                        self.open_favourite(folder);
                    }
                    return;
                }
                Some(Ok(entries)) => entries,
            }
        };
        if entries.is_empty() {
            crate::i18n::paragraph(ui, "There are no images or folders to show.", true);
            return;
        }
        let selection = if current {
            &mut self.browse.panel_selection
        } else {
            &mut self.favourites.preview.selection
        };
        let count = entries.len() - entries.partition_point(|e| e.directory);
        let outcome = ui
            .push_id(("folder-preview", &folder), |ui| {
                ui.weak(crate::i18n::count_label(count, false));
                gallery::contact_sheet(
                    ui,
                    entries,
                    self.file.as_deref(),
                    &self.thumbnails,
                    gallery::Marks {
                        selection: Some((selection, 0)),
                        picks: &self.browse.picks,
                        rejected: &self.tools.review.rejects,
                    },
                    focus,
                    self.thumbnail_size.scale() * 0.8,
                )
            })
            .inner;
        if let Some((index, response)) = outcome.context {
            let paths = response
                .secondary_clicked()
                .then(|| crate::viewer::browser_rows::photos(entries, selection, Some(index)));
            if self.thumbnail_menu(&response, paths)
                && !current
                && let Some(editor) = &mut self.collage
            {
                editor.browse_folder(ui.ctx(), work::Sort::Name, self.show_hidden_folders, folder);
            }
            return;
        }
        if let Some(index) = outcome.clicked_index
            && !entries[index].directory
        {
            if selection.click(index, index, ui.input(|i| i.modifiers)) {
                return;
            }
            selection.clear();
        }
        self.request_thumbnails(outcome.missing);
        if let Some(hover) = outcome.hovered_image {
            self.tools.hover_photo = Some(hover);
        }
        if let Some((path, directory)) = outcome.selected
            && !self.can_peek(ui.ctx())
        {
            if directory {
                self.open_folder(path);
            } else if current {
                self.open_thumbnail(path, outcome.origin);
            } else {
                self.open_input(ui.ctx(), vec![path]);
            }
        }
    }
}
