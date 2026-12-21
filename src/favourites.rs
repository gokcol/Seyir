//! Favourite folders shown by the folder browser.
use super::panel_ui::{ActionButton, Glyph};
use super::{Viewer, panel_ui, path_name, work};
use crate::{i18n::tr, path_list};
use eframe::egui;
use library::View;
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

#[path = "folder_library.rs"]
mod library;
#[path = "folder_previews.rs"]
mod previews;

pub(super) const SPLIT_WIDTH: f32 = 500.;

struct Removed {
    path: PathBuf,
    index: usize,
    pinned: bool,
}

#[derive(Default)]
pub(super) struct Favourites {
    store: Option<PathBuf>,
    paths: Vec<PathBuf>,
    search: String,
    pinned: HashSet<PathBuf>,
    removed: Option<Removed>,
    alphabetical: bool,
    pub(super) covers: bool,
    pub(super) expanded: bool,
    pub(super) collapsed: bool,
    pub(super) all_open: bool,
    preview: previews::Preview,
    artwork: previews::Covers,
}

impl Favourites {
    pub(super) fn load(covers: bool, collapsed: bool) -> Self {
        let mut saved = path_list::config_path("favourite-folders")
            .map(Self::at)
            .unwrap_or_default();
        saved.covers = covers;
        saved.collapsed = collapsed;
        saved
    }

    pub(super) fn resize(&mut self, width: f32) {
        let expanded = width >= SPLIT_WIDTH;
        if self.expanded && !expanded {
            self.preview.clear();
        }
        self.expanded = expanded;
    }

    pub(super) fn split_active(&self) -> bool {
        self.expanded && !self.collapsed && !self.paths.is_empty()
    }

    pub(super) fn folder_list_visible(&self) -> bool {
        self.preview.folder.is_none() && (!self.all_open || self.split_active())
    }

    pub(super) fn return_to_browse(&mut self) {
        self.preview.clear();
        self.search.clear();
        self.all_open = false;
    }

    pub(super) fn folders(&self) -> &[PathBuf] {
        &self.paths
    }

    fn at(store: PathBuf) -> Self {
        let paths = path_list::read_paths(&store, usize::MAX).unwrap_or_else(|error| {
            eprintln!("Could not read favourite folders: {error}");
            Vec::new()
        });
        let pinned = path_list::read_paths(&store.with_added_extension("pinned"), usize::MAX)
            .unwrap_or_default()
            .into_iter()
            .collect();
        Self {
            pinned,
            store: Some(store),
            paths,
            ..Default::default()
        }
    }

    fn pin(&mut self, path: &Path, pinned: bool) -> io::Result<()> {
        let store = self
            .store
            .as_ref()
            .ok_or_else(|| io::Error::other("Settings folder unavailable"))?;
        self.pinned =
            path_list::update(&store.with_added_extension("pinned"), usize::MAX, |pins| {
                pins.retain(|p| p != path);
                if pinned {
                    pins.push(path.to_owned());
                }
            })?
            .into_iter()
            .collect();
        Ok(())
    }

    fn prioritize(&mut self, path: &Path) -> io::Result<()> {
        let store = self
            .store
            .as_deref()
            .ok_or_else(|| io::Error::other("Settings folder unavailable"))?;
        self.paths = path_list::update(store, usize::MAX, |paths| {
            if let Some(i) = paths.iter().position(|p| p == path) {
                paths[..=i].rotate_right(1);
            }
        })?;
        Ok(())
    }

    fn set(&mut self, path: &Path, saved: bool) -> io::Result<()> {
        let store = self
            .store
            .as_ref()
            .ok_or_else(|| io::Error::other("Settings folder unavailable"))?;
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected an absolute folder path",
            ));
        }
        let restore = self.removed.as_ref().filter(|item| item.path == path);
        let mut removed = None;
        self.paths = path_list::update(store, usize::MAX, |paths| {
            if saved {
                if !paths.iter().any(|entry| entry == path) {
                    let index = restore.map_or(paths.len(), |item| item.index.min(paths.len()));
                    paths.insert(index, path.to_owned());
                }
            } else if let Some(index) = paths.iter().position(|p| p == path) {
                removed = Some(Removed {
                    path: paths.remove(index),
                    index,
                    pinned: self.pinned.contains(path),
                });
            }
        })?;
        if saved && let Some(item) = restore {
            let pinned = item.pinned;
            self.removed = None;
            if pinned {
                self.pin(path, true)?;
            }
        } else if !saved {
            self.removed = removed;
            self.artwork.forget(path);
            if self.preview.folder.as_deref() == Some(path) {
                self.preview.clear();
            }
            if self.pinned.contains(path) {
                self.pin(path, false)?;
            }
            if self.paths.is_empty() {
                self.return_to_browse();
            }
        }
        Ok(())
    }
}

impl Viewer {
    pub(super) fn favourite_star(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = &self.folder else { return };
        if crate::archive::is_archive(folder) {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(28.), egui::Sense::hover());
            panel_ui::glyph(
                ui,
                rect.shrink(4.),
                Glyph::Info,
                ui.visuals().selection.stroke.color,
            );
            response.on_hover_text(tr("Read-only archive · Use Save As to export a copy."));
            return;
        }
        let saved = self.favourites.paths.contains(folder);
        let label = if saved {
            "Remove folder from Favourites"
        } else {
            "Add folder to Favourites"
        };
        if panel_ui::browser_action(ui, panel_ui::Glyph::Star(saved), label).clicked() {
            self.set_favourite(&folder.clone(), !saved);
        }
    }

    pub(super) fn set_favourite(&mut self, folder: &Path, saved: bool) {
        #[cfg(mac_app_store)]
        if saved {
            if super::store_browser::denied(folder) {
                self.request_access(folder.to_owned(), super::store_browser::Request::Favourite);
                return;
            }
            if let Err(e) = self.store.access.remember(folder, true) {
                self.report(Err(e.to_string()));
                return;
            }
        }
        if let Err(error) = self.favourites.set(folder, saved) {
            self.report(Err(format!("Could not save favourite folders: {error}")));
        }
        #[cfg(mac_app_store)]
        self.prune_access();
    }

    fn browser_tabs(&mut self, ui: &mut egui::Ui) {
        let picks = self.browse.scope.all_picks;
        let tabs = [(Glyph::Folder, tr("Browse")), (Glyph::Picks, tr("Picks"))];
        let font = egui::FontId::proportional(13.);
        let v = ui.visuals();
        let label_width = tabs
            .iter()
            .map(|(_, title)| {
                ui.painter()
                    .layout_no_wrap((*title).into(), font.clone(), v.text_color())
                    .size()
                    .x
            })
            .fold(0_f32, f32::max);
        let track = v.panel_fill.lerp_to_gamma(v.text_color(), 0.055);
        let surface = if v.dark_mode {
            v.window_fill.lerp_to_gamma(v.selection.stroke.color, 0.17)
        } else {
            v.window_fill
        };
        let accent = v.selection.stroke.color;
        let muted = v.weak_text_color();
        ui.add_space(4.);
        let (area, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.), egui::Sense::hover());
        let bar =
            egui::Rect::from_center_size(area.center(), egui::vec2(area.width().min(308.), 34.));
        let width = (bar.width() - 8.) * 0.5;
        let labels = width >= label_width + 30.;
        ui.painter().rect_filled(bar, 11, track);
        for (index, (icon, title)) in tabs.into_iter().enumerate() {
            let active = picks == (index == 1);
            let rect = egui::Rect::from_min_size(
                bar.left_top() + egui::vec2(3. + index as f32 * (width + 2.), 3.),
                egui::vec2(width, 28.),
            );
            let tab = ui.interact(
                rect,
                ui.id().with(("folder-tab", index)),
                egui::Sense::click(),
            );
            tab.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    active,
                    title,
                )
            });
            if active || tab.hovered() {
                ui.painter().rect_filled(
                    rect,
                    8,
                    if active {
                        surface
                    } else {
                        surface.gamma_multiply(0.5)
                    },
                );
            }
            if tab.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    8,
                    egui::Stroke::new(1_f32, accent),
                    egui::StrokeKind::Inside,
                );
            }
            let ink = if active || tab.hovered() {
                accent
            } else {
                muted
            };
            let mut center = rect.center();
            if labels {
                let label = ui.painter().text(
                    center + egui::vec2(11., 0.),
                    egui::Align2::CENTER_CENTER,
                    title,
                    font.clone(),
                    ink,
                );
                center.x = label.left() - 13.;
            }
            panel_ui::glyph(
                ui,
                egui::Rect::from_center_size(center, egui::Vec2::splat(17.)),
                icon,
                ink,
            );
            if tab
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(title)
                .clicked()
            {
                if index == 1 && !picks {
                    self.open_all_picks();
                } else if index == 0 {
                    self.favourites.return_to_browse();
                    if picks {
                        self.clear_scope();
                    }
                }
            }
        }
    }

    /// Returns true if the library or a grid has already filled the pane.
    pub(super) fn folder_navigation(&mut self, ui: &mut egui::Ui) -> bool {
        self.browser_tabs(ui);
        if !self.browse.scope.all_picks {
            if self.favourites.split_active() {
                self.split_browser(ui);
                return true;
            }
            self.inline_favourites(ui);
            if self.favourites.all_open {
                return true;
            }
        }
        // A collapsed or empty section gives its space back to the grid.
        if self.favourites.expanded {
            self.folder_grid(ui);
            return true;
        }
        false
    }

    pub(super) fn favourites_menu(&mut self, ui: &mut egui::Ui) {
        let count = self.favourites.paths.len();
        if count == 0 {
            if let Some(item) = &self.favourites.removed
                && panel_ui::browser_action(ui, Glyph::Undo, "Undo").clicked()
            {
                self.set_favourite(&item.path.clone(), true);
            }
            return;
        }
        let label = format!("{} ({count}) ▾", tr("Favourites"));
        let button = panel_ui::action(
            ui,
            panel_ui::Glyph::List,
            "Open favourite folders",
            Some(&label),
            false,
        );
        let menu = egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(crate::theme::floating(ui.ctx()))
            .show(|ui| {
                ui.set_width(264.);
                self.favourites_list(ui, View::Filmstrip);
            });
        if menu.is_none() {
            self.favourites.search.clear();
        }
    }

    fn open_favourite(&mut self, path: PathBuf) {
        #[cfg(mac_app_store)]
        self.store.access.restore(&path);
        let available = path.metadata().map_or_else(
            |e| cfg!(mac_app_store) && e.kind() == io::ErrorKind::PermissionDenied,
            |m| m.is_dir(),
        );
        if available {
            self.open_folder(path);
        } else {
            self.report(Err(format!(
                "{} · {}",
                tr("Folder unavailable"),
                path.display()
            )));
        }
    }

    // The right column stays on the open folder until the user chooses a
    // favourite. Widening the pane alone must never start a preview.
    fn split_browser(&mut self, ui: &mut egui::Ui) {
        ui.add_space(3.);
        let size = ui.available_size();
        let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let width = (area.width() * 0.31).clamp(178., 230.);
        let mut left = area;
        left.max.x = left.left() + width;
        let mut right = area;
        right.min.x = left.right() + 20.;
        ui.painter().vline(
            left.right() + 10.,
            area.y_range(),
            ui.visuals().window_stroke,
        );
        let mut column = |rect: egui::Rect, id| {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(id)
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.shrink_clip_rect(rect);
            child.spacing_mut().item_spacing.y = 4.;
            child
        };
        self.inline_favourites(&mut column(left, "library-navigation"));
        let mut contents = column(right, "library-contents");
        if self.favourites.preview.folder.is_some() {
            self.favourite_preview(&mut contents);
        } else {
            self.folder_grid(&mut contents);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_commands_copy_move_and_open_an_editable_duplicate() {
        use super::super::PickKind;
        use std::{
            fs,
            time::{Duration, Instant},
        };

        let root = tempfile::tempdir().unwrap();
        let favourite = root.path().join("Travel Photos");
        let browsed = root.path().join("Archive");
        fs::create_dir(&favourite).unwrap();
        fs::create_dir(&browsed).unwrap();
        let image = root.path().join("test.png");
        image::RgbaImage::new(2, 1).save(&image).unwrap();
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.recents = Default::default();
        viewer.favourites = Favourites::at(root.path().join("favourites"));
        viewer.favourites.set(&favourite, true).unwrap();
        viewer.open_file(image.clone());
        let settle = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading || v.file_controls.modal_open() {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5), "{}", v.status);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        settle(&mut viewer);
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(680., 420.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| v.file_management_actions(ui));
                    v.show_file_controls(ctx);
                },
            )
        };
        let choose = |v: &mut Viewer, label: &str| {
            frame(v, vec![]);
            let output = frame(v, vec![]);
            let pos = output
                .shapes
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.starts_with(label) => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            for pressed in [true, false] {
                frame(
                    v,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        choose(&mut viewer, "Copy File to Folder…");
        choose(&mut viewer, "Travel Photos");
        settle(&mut viewer);
        assert!(favourite.join("test.png").is_file());
        assert_eq!(viewer.file.as_ref(), Some(&image));

        viewer.canvas.set_zoom(2.);
        choose(&mut viewer, "Move to…");
        for choice in [None, Some(browsed.clone())] {
            choose(&mut viewer, "Browse for folder…");
            let picker = viewer.picker.as_mut().expect("native folder picker");
            assert!(matches!(picker.kind, PickKind::Destination));
            picker.file = Box::pin(std::future::ready(choice.map(|path| vec![path])));
            viewer.poll_picker(&ctx);
        }
        settle(&mut viewer);
        assert_eq!(viewer.file.as_ref(), Some(&browsed.join("test.png")));
        assert_eq!(viewer.folder.as_ref(), Some(&browsed));
        assert_eq!(viewer.canvas.zoom_ratio(), 2.);
        assert!(!image.exists());

        choose(&mut viewer, "Duplicate");
        settle(&mut viewer);
        let first = browsed.join("test copy.png");
        assert_eq!(viewer.file.as_ref(), Some(&first));
        let original = fs::read(browsed.join("test.png")).unwrap();
        assert_eq!(fs::read(&first).unwrap(), original);
        viewer.canvas.angle = 90.;
        choose(&mut viewer, "Duplicate");
        settle(&mut viewer);
        viewer.confirm_save_image();
        let edit = viewer
            .save_confirmation
            .take()
            .expect("duplicate can be edited and saved");
        assert_eq!(edit.path, browsed.join("test copy 2.png"));
        crate::output::save_original(
            &edit.path,
            &edit.original.pixels,
            &edit.source.pixels,
            edit.angle,
        )
        .unwrap();
        assert_eq!(image::image_dimensions(edit.path).unwrap(), (1, 2));
        assert_eq!(fs::read(first).unwrap(), original);
        assert_eq!(fs::read(browsed.join("test.png")).unwrap(), original);
    }

    #[test]
    fn star_saves_the_current_folder_and_list_click_opens_it() {
        let temp = tempfile::tempdir().unwrap();
        let photos = temp.path().join("Travel Photos");
        std::fs::create_dir(&photos).unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, Default::default());
        let store = temp.path().join("favourite-folders");
        viewer.favourites = Favourites::at(store.clone());
        viewer.folder = Some(photos.clone());
        viewer.browser = true;

        let frame = |viewer: &mut Viewer, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 460.),
                )),
                events,
                ..Default::default()
            };
            let mut star = egui::Pos2::ZERO;
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    star = ui.next_widget_position() + egui::vec2(14., 14.);
                    viewer.favourite_star(ui);
                    viewer.favourites_menu(ui);
                });
            });
            (star, output)
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let (star, _) = frame(&mut viewer, vec![]);
        frame(
            &mut viewer,
            vec![egui::Event::PointerMoved(star), click(star, true)],
        );
        frame(&mut viewer, vec![click(star, false)]);
        assert_eq!(
            Favourites::at(store.clone()).paths,
            std::slice::from_ref(&photos)
        );
        viewer.folder = Some(temp.path().to_owned());
        let (_, output) = frame(&mut viewer, vec![]);
        let text_at = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == text => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        assert!(text_at(&output, "Travel Photos").is_none());
        let menu = text_at(&output, "Favourites (1) ▾").unwrap();
        frame(
            &mut viewer,
            vec![egui::Event::PointerMoved(menu), click(menu, true)],
        );
        frame(&mut viewer, vec![click(menu, false)]);
        let (_, output) = frame(&mut viewer, vec![]);
        let row = text_at(&output, "Travel Photos").expect("saved folder row");
        frame(
            &mut viewer,
            vec![egui::Event::PointerMoved(row), click(row, true)],
        );
        frame(&mut viewer, vec![click(row, false)]);
        assert_eq!(viewer.folder.as_ref(), Some(&photos));
        frame(
            &mut viewer,
            vec![egui::Event::PointerMoved(star), click(star, true)],
        );
        frame(&mut viewer, vec![click(star, false)]);
        assert!(Favourites::at(store).paths.is_empty());
    }

    #[test]
    fn sidebar_search_opens_a_matching_folder_and_returns_to_browse() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.favourites = Favourites::at(temp.path().join("saved"));
        for number in 0..15 {
            let path = temp.path().join(format!("Archive {number}")).join("Photos");
            std::fs::create_dir_all(&path).unwrap();
            viewer.favourites.set(&path, true).unwrap();
        }
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(260., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if !v.folder_navigation(ui) {
                            ui.label("Folder contents");
                        }
                    });
                },
            )
        };
        let position = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == text => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        let click = |v: &mut Viewer, pos| {
            frame(v, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    v,
                    vec![egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };
        let out = frame(&mut viewer, vec![]);
        assert!(position(&out, "Folder contents").is_some());
        assert!(position(&out, "Photos").is_some());
        click(&mut viewer, position(&out, "See all").unwrap());
        let out = frame(&mut viewer, vec![]);
        assert!(position(&out, "Folder contents").is_none());
        click(&mut viewer, position(&out, "Search folders…").unwrap());
        frame(&mut viewer, vec![egui::Event::Text("ARCHIVE 14".into())]);
        let out = frame(&mut viewer, vec![]);
        click(&mut viewer, position(&out, "Photos").unwrap());
        assert_eq!(
            viewer.folder.as_ref(),
            Some(&temp.path().join("Archive 14").join("Photos"))
        );
        assert!(position(&frame(&mut viewer, vec![]), "Folder contents").is_some());
    }

    #[test]
    fn reordering_favourites_survives_window_changes() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join("folders");
        let mut a = Favourites::at(store.clone());
        let one = root.path().join("one");
        let two = root.path().join("two");
        a.set(&one, true).unwrap();
        Favourites::at(store.clone()).set(&two, true).unwrap();
        a.prioritize(&two).unwrap();
        assert_eq!(Favourites::at(store).folders(), [two, one]);
    }
    #[test]
    fn favourites_survive_restarts_and_changes_from_separate_windows() {
        let temp = tempfile::tempdir().unwrap();
        let store = temp.path().join("favourite-folders");
        let first = temp.path().join("İstanbul 🖼");
        let second = temp.path().join("Photos").join("İstanbul 🖼");
        let mut a = Favourites::at(store.clone());
        let mut b = Favourites::at(store.clone());
        a.set(&first, true).unwrap();
        b.set(&second, true).unwrap();
        a.set(&first, true).unwrap();
        assert_eq!(
            Favourites::at(store.clone()).paths,
            [first.clone(), second.clone()]
        );
        a.set(&first, false).unwrap();
        assert_eq!(Favourites::at(store).paths, [second]);
    }
}

#[cfg(test)]
#[path = "folder_library_tests.rs"]
mod library_tests;
