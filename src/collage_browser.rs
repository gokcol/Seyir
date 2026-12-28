//! Browse alongside the composition without navigating the underlying document.
//! Initially borrow the viewer's rows (including its filters and ZIP members).
//! Only visiting another location needs a separate background listing.
use super::*;
use crate::{
    gallery::{Marks, Selection},
    viewer::{browse, browser_rows, path_name, picks_panel},
    work::{self, Entry},
};

type Listing = Result<Vec<Entry>, String>;

struct Scanner {
    worker: Latest<browse::Scan>,
    replies: mpsc::Receiver<(u64, Listing)>,
}

impl Scanner {
    fn new(ctx: &egui::Context) -> Self {
        let ctx = ctx.clone();
        let (tx, replies) = mpsc::channel();
        let worker = Latest::cancellable(
            move |(token, path, sort, scope, picks, hidden): browse::Scan, cancelled| {
                let result = if scope.all_picks {
                    scope.scan(&path, sort, &picks, hidden, cancelled)
                } else {
                    work::scan_directory(&path, sort, hidden, cancelled)
                };
                if !cancelled() && tx.send((token, result)).is_ok() {
                    ctx.request_repaint();
                }
            },
        );
        Self { worker, replies }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub drag: Option<Vec<PathBuf>>,
    focused: bool,
    selection: Selection,
    folder: Option<PathBuf>,
    picks: Option<bool>,
    scan: Option<Scanner>,
    request: u64,
    listing: Option<Listing>,
    independent: bool,
    pub focus: Option<usize>,
}

impl Viewer {
    pub(in crate::viewer) fn add_current_to_collage(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() || self.image_dialog_open() || self.slideshow.is_some() {
            return;
        }
        let angle = self.canvas.angle;
        if let Some(path) = &self.file
            && angle == 0.
            && !self.has_pixel_edits()
            && self.animation.is_none()
        {
            self.add_from_browser(ctx, vec![path.clone()]);
            return;
        }

        // The file alone would lose edits, the displayed animation frame or
        // clipboard pixels. Capture the current full-resolution image once.
        let Some((image, _)) = &self.picture else {
            return;
        };
        let image = image.clone();
        self.collage_from(ctx, Vec::new());
        if let Some(editor) = &mut self.collage {
            editor.browser.open = true;
            editor.start(ctx, move || {
                let sources = tempfile::tempdir().map_err(|e| e.to_string())?;
                let path = sources.path().join("Image.png");
                let rotated;
                let pixels = if angle == 0. {
                    &image.pixels
                } else {
                    rotated = crate::canvas::oriented_pixels(&image.pixels, angle)?;
                    &rotated
                };
                pixels.save(&path).map_err(|e| e.to_string())?;
                Ok(Completed::Snapshot(sources, path))
            });
        }
    }

    pub(in crate::viewer) fn add_from_browser(
        &mut self,
        ctx: &egui::Context,
        paths: Vec<PathBuf>,
    ) -> bool {
        if paths.is_empty() || self.image_dialog_open() || self.slideshow.is_some() {
            return false;
        }
        self.collage_from(ctx, Vec::new());
        if let Some(editor) = &mut self.collage {
            editor.browser.open = true;
            if paths.len() > LIMIT {
                editor.plan.set_wall(true);
                editor.baseline = editor.plan.clone();
            }
            let target = (paths.len() == 1).then_some(0);
            editor.add(paths, target);
        }
        ctx.request_repaint();
        true
    }
}

impl Editor {
    pub(in crate::viewer) fn remap_browser<'a>(
        &mut self,
        old: &[Entry],
        new: impl IntoIterator<Item = &'a Entry>,
    ) {
        if !self.browser.independent {
            picks_panel::remap(&mut self.browser.selection, old, new);
        }
    }

    pub(in crate::viewer) fn browse_folder(
        &mut self,
        ctx: &egui::Context,
        sort: work::Sort,
        hidden: bool,
        folder: PathBuf,
    ) {
        self.browser.folder = Some(folder.clone());
        self.browser.picks = Some(false);
        self.browser.navigate(
            ctx,
            Some((
                0,
                folder,
                sort,
                browse::Scope::default(),
                Default::default(),
                hidden,
            )),
        );
    }

    pub(super) fn drop_browser_photos(&mut self, frame: usize, paths: Vec<PathBuf>) {
        // A single photo can explicitly replace or swap. A group only fills
        // vacant frames, wrapping and then growing the layout as needed.
        if let [path] = paths.as_slice()
            && let Some(index) = self.plan.photo_index(frame)
        {
            self.select_one(index);
            self.substitute(path.clone());
        } else {
            self.place_photos(paths, Some(frame));
        }
        self.browser.selection.clear();
        self.browser.focused = false;
    }
}

impl Panel {
    fn navigate(&mut self, ctx: &egui::Context, scan: Option<browse::Scan>) {
        self.selection.clear();
        self.drag = None;
        self.focus = Some(0);
        self.listing = None;
        self.request = self.request.wrapping_add(1);
        self.independent = scan.is_some();
        if let Some(mut job) = scan {
            job.0 = self.request;
            self.scan
                .get_or_insert_with(|| Scanner::new(ctx))
                .worker
                .submit(job);
        }
        ctx.request_repaint();
    }

    pub(super) fn handles_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.open || !self.focused || self.drag.is_some() {
            return false;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.selection.clear();
            self.focused = false;
        }
        true
    }

    pub(super) fn show(
        &mut self,
        parent: &mut Ui,
        rect: Rect,
        viewer: &mut Viewer,
        action: &mut Action,
        room: bool,
    ) -> Option<Vec<PathBuf>> {
        let ui = &mut parent.new_child(
            egui::UiBuilder::new()
                .id_salt("collage-folder-browser")
                .max_rect(rect),
        );
        if ui.input(|i| i.pointer.any_pressed()) {
            self.focused = ui.rect_contains_pointer(rect);
        }
        let picks = self.picks.unwrap_or(viewer.browse.scope.all_picks);
        let (switch, mut visit) = self.header(ui, viewer, action, picks);
        ui.separator();
        if let Some(scanner) = &self.scan {
            for (token, result) in scanner.replies.try_iter() {
                if token == self.request {
                    self.listing = Some(result);
                }
            }
        }
        let entries = if !self.independent {
            Some(&viewer.entries)
        } else {
            match &self.listing {
                Some(Ok(entries)) => Some(entries),
                Some(Err(_)) => {
                    ui.weak(tr("Folder unavailable"));
                    None
                }
                None => {
                    ui.spinner();
                    None
                }
            }
        };
        let mut add = None;
        let mut missing = vec![];
        if let Some(entries) = entries {
            if entries.is_empty() {
                if picks {
                    viewer.picks_empty(ui);
                } else {
                    crate::i18n::paragraph(ui, "There are no images or folders to show.", true);
                    if ui
                        .add(ActionButton::new(Glyph::Folder, "Browse for folder…"))
                        .clicked()
                    {
                        *action = Action::BrowseFolder;
                    }
                }
            } else {
                let list = browser_rows::Rows {
                    thumbnails: &viewer.thumbnails,
                    marks: Marks {
                        selection: None,
                        picks: &viewer.browse.picks,
                        rejected: &viewer.tools.review.rejects,
                    },
                    picks,
                    drag: true,
                    thumb_side: 36.,
                    height: 45.,
                };
                let height = (ui.available_height()
                    - if theme::touch(ui.ctx()) { 50. } else { 40. })
                .max(1.);
                let mut target = None;
                let first = entries.partition_point(|e| e.directory);
                if self.focused
                    && ui.is_enabled()
                    && ui.input_mut(|i| {
                        i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)
                            || i.consume_key(egui::Modifiers::CTRL, egui::Key::A)
                    })
                {
                    self.selection.indices = (first..entries.len()).collect();
                }
                crate::gallery::vertical_list(
                    ui,
                    ("sources", self.request),
                    self.focus.take(),
                    list.height,
                    ui.spacing().item_spacing.y,
                    height,
                )
                .auto_shrink([false, false])
                .show_rows(ui, list.height, entries.len(), |ui, range| {
                    for index in range {
                        let entry = &entries[index];
                        let marked = self.selection.indices.contains(&index);
                        let (row, checked) = ui
                            .push_id(&entry.path, |ui| {
                                list.row(ui, entry, marked, marked, &mut missing)
                            })
                            .inner;
                        if entry.directory {
                            if row.clicked() {
                                visit = Some(entry.path.clone());
                            }
                            row.on_hover_cursor(egui::CursorIcon::PointingHand);
                            continue;
                        }
                        if checked || row.clicked() {
                            self.selection.mode = true;
                            self.selection
                                .click(index, index, ui.input(|i| i.modifiers));
                        }
                        if row.drag_started_by(egui::PointerButton::Primary) {
                            self.drag =
                                Some(browser_rows::photos(entries, &self.selection, Some(index)));
                        }
                        if room && panel_ui::collage_menu(&row) {
                            target = Some(index);
                        }
                        let name = entry.path.display().to_string();
                        row.on_hover_cursor(egui::CursorIcon::Grab)
                            .on_hover_text(list.thumbnails.label(&entry.path, &name).as_ref());
                    }
                });
                let clicked = add_button(ui, &mut self.selection, room);
                if clicked || target.is_some() {
                    add = Some(browser_rows::photos(entries, &self.selection, target));
                    self.selection.clear();
                    self.focused = false;
                }
            }
        }
        viewer.request_thumbnails(missing);
        if switch || visit.is_some() {
            self.change_source(ui.ctx(), viewer, switch && !picks, visit);
        }
        self.paint_drag(ui, viewer);
        add
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        viewer: &Viewer,
        action: &mut Action,
        picks: bool,
    ) -> (bool, Option<PathBuf>) {
        let width = ui.available_width();
        let folder = self.folder.as_ref().or(viewer.folder.as_ref());
        let mut visit = None;
        let mut switch = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (active, glyph, name) in [
                (!picks, Glyph::Folder, "Browse"),
                (picks, Glyph::Picks, "Picks"),
            ] {
                let tab = ActionButton::new(glyph, name).toggle(active);
                if ui
                    .add(tab.compact(tab.width(ui) > (width - 42.) * 0.5))
                    .clicked()
                    && !active
                {
                    switch = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if panel_ui::browser_action(ui, Glyph::Close, "Hide Folder Browser").clicked() {
                    self.open = false;
                }
            });
        });
        if !picks {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let parent = folder.and_then(|f| f.parent());
                if ui
                    .add_enabled(
                        parent.is_some(),
                        ActionButton::new(Glyph::Up, "Parent folder").compact(true),
                    )
                    .clicked()
                {
                    visit = parent.map(|p| p.to_owned());
                }
                let title = folder
                    .map(|p| p.as_path())
                    .map(path_name)
                    .unwrap_or_else(|| tr("Folder").to_owned());
                egui::ComboBox::from_id_salt("location")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Folder, "Browse for folder…"))
                            .clicked()
                        {
                            *action = Action::BrowseFolder;
                            ui.close();
                        }
                        if let Some(current) = viewer.folder.as_ref()
                            && ui
                                .add(ActionButton::row(Glyph::Folder, &path_name(current)))
                                .on_hover_text(current.display().to_string())
                                .clicked()
                        {
                            visit = Some(current.clone());
                            ui.close();
                        }
                        if !viewer.favourites.folders().is_empty() {
                            ui.separator();
                            ui.weak(tr("Favourites"));
                            for path in viewer.favourites.folders() {
                                if ui
                                    .add(ActionButton::row(Glyph::Star(true), &path_name(path)))
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    visit = Some(path.clone());
                                    ui.close();
                                }
                            }
                        }
                    });
            });
        }

        (switch, visit)
    }

    fn change_source(
        &mut self,
        ctx: &egui::Context,
        viewer: &mut Viewer,
        picks: bool,
        visit: Option<PathBuf>,
    ) {
        self.picks = Some(picks);
        if let Some(path) = visit {
            self.folder = Some(path);
        }
        let path = self.folder.as_ref().or(viewer.folder.as_ref());
        let same =
            picks == viewer.browse.scope.all_picks && (picks || path == viewer.folder.as_ref());
        let job = (!same).then(|| {
            #[cfg(mac_app_store)]
            if picks {
                for p in viewer.browse.picks.iter() {
                    viewer.store.access.restore(crate::archive::source(p));
                }
            } else if let Some(folder) = path {
                viewer.store.access.restore(folder);
            }
            (
                0,
                path.cloned().unwrap_or_default(),
                viewer.sort,
                browse::Scope {
                    all_picks: picks,
                    ..Default::default()
                },
                viewer.browse.picks.clone(),
                viewer.show_hidden_folders,
            )
        });
        self.navigate(ctx, job);
    }

    fn paint_drag(&self, ui: &Ui, viewer: &Viewer) {
        if let Some(paths) = &self.drag
            && let Some(first) = paths.first()
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
        {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                ui.id().with("drag"),
            ));
            let center = pos + vec2(32., 32.);
            let rect = Rect::from_center_size(center, Vec2::splat(42.));
            painter.rect_filled(rect, 7, ui.visuals().window_fill);
            if let Some(tex) = viewer.thumbnails.texture(first) {
                let size = tex.size_vec2() * (38. / tex.size_vec2().max_elem());
                painter.image(
                    tex.id(),
                    Rect::from_center_size(center, size),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            painter.circle_filled(rect.right_top(), 11., ui.visuals().selection.bg_fill);
            painter.text(
                rect.right_top(),
                Align2::CENTER_CENTER,
                paths.len(),
                FontId::proportional(12.),
                ui.visuals().selection.stroke.color,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
}

fn add_button(ui: &mut Ui, selection: &mut Selection, room: bool) -> bool {
    let n = selection.indices.len();
    let label = n.to_string();
    ui.horizontal(|ui| {
        let width = ui.available_width() - if n > 0 { 40. } else { 0. };
        let add = ActionButton::new(Glyph::Collage, "Add to Collage").active(n > 0);
        let count = add.key(&label);
        let clicked = ui
            .add_enabled(
                room && n > 0,
                if n > 0 && count.width(ui) <= width {
                    count
                } else {
                    add.compact(add.width(ui) > width)
                },
            )
            .clicked();
        if n > 0 && panel_ui::browser_action(ui, Glyph::Close, "Clear selection").clicked() {
            selection.clear();
        }
        clicked
    })
    .inner
}
