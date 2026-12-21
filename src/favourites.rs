//! Favourite folders shown by the folder browser.
use super::panel_ui::{ActionButton, Glyph};
use super::{Viewer, panel_ui, path_name, work};
use crate::i18n::tr;
use crate::path_list;
use eframe::egui;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Favourites {
    store: Option<PathBuf>,
    paths: Vec<PathBuf>,
    search: String,
    pub(super) showing_saved: bool,
}

impl Favourites {
    pub(super) fn load() -> Self {
        path_list::config_path("favourite-folders")
            .map(Self::at)
            .unwrap_or_default()
    }

    pub(super) fn folders(&self) -> &[PathBuf] {
        &self.paths
    }

    fn at(store: PathBuf) -> Self {
        let paths = path_list::read_paths(&store, usize::MAX).unwrap_or_else(|error| {
            eprintln!("Could not read favourite folders: {error}");
            Vec::new()
        });
        Self {
            store: Some(store),
            paths,
            ..Default::default()
        }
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
        self.paths = path_list::update(store, usize::MAX, |paths| {
            if saved {
                if !paths.iter().any(|entry| entry == path) {
                    paths.push(path.to_owned());
                }
            } else {
                paths.retain(|entry| entry != path);
            }
        })?;
        Ok(())
    }
}

const ROW_HEIGHT: f32 = 40.;
const VISIBLE_ROWS: usize = 4;

fn folder_choice(ui: &mut egui::Ui, path: &Path, selected: bool, width: f32) -> egui::Response {
    let name = path_name(path);
    let full_path = work::display_name(path.as_os_str());
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            &full_path,
        )
    });
    panel_ui::browser_row(ui, rect, &response, selected);
    let visual = ui.visuals();
    let icon = egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(23., 0.),
        egui::Vec2::splat(28.),
    );
    panel_ui::folder_art(ui, icon);
    let mut label = rect.shrink2(egui::vec2(6., 3.));
    label.min.x = icon.right() + 8.;
    if let Some(parent) = path.parent() {
        let mut detail = label;
        detail.min.y = rect.center().y;
        label.max.y = detail.min.y;
        panel_ui::clipped_text(
            ui,
            detail,
            &work::display_name(parent.as_os_str()),
            11.,
            visual.weak_text_color(),
        );
    }
    panel_ui::clipped_text(ui, label, &name, 13., visual.text_color());
    response
        .on_hover_text(full_path)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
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

    /// Draw the shared sidebar tabs. Only the active tab takes up panel space.
    pub(super) fn favourites_tabs(&mut self, ui: &mut egui::Ui) -> bool {
        let count = self.favourites.paths.len();
        let show_count = ui.available_width() >= 205.;
        let label = if show_count {
            format!("{} ({count})", tr("Favourites"))
        } else {
            tr("Favourites").into()
        };
        let visuals = ui.visuals();
        let track = visuals
            .panel_fill
            .lerp_to_gamma(visuals.text_color(), 0.055);
        let surface = visuals.window_fill;
        let accent = visuals.selection.stroke.color;
        let muted = visuals.weak_text_color();
        ui.add_space(4.);
        egui::Frame::new()
            .fill(track)
            .corner_radius(11)
            .inner_margin(3)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.horizontal(|ui| {
                    let space = ui.available_width() - 4.;
                    let picks = self.browse.scope.all_picks;
                    let current = if self.favourites.showing_saved {
                        1
                    } else if picks {
                        2
                    } else {
                        0
                    };
                    for (tab_index, title, factor) in [
                        (0, tr("Browse"), 0.28),
                        (1, label.as_str(), 0.44),
                        (2, tr("All Picks"), 0.28),
                    ] {
                        let width = space * factor;
                        let active = current == tab_index;
                        let ink = if active { accent } else { muted };
                        let text = egui::RichText::new(title).size(12.).color(ink);
                        let id = ui.id().with(("folder-tab", tab_index));
                        let caption = ui.painter().layout_no_wrap(
                            title.into(),
                            egui::FontId::proportional(12.),
                            ink,
                        );
                        let mut button = if caption.size().x + 30. <= width {
                            egui::Button::selectable(
                                active,
                                (egui::Atom::custom(id, egui::Vec2::splat(15.)), text),
                            )
                        } else {
                            egui::Button::selectable(active, text)
                        }
                        .corner_radius(8)
                        .truncate();
                        if active {
                            button = button.fill(surface).stroke(egui::Stroke::NONE);
                        } else {
                            button = button.frame_when_inactive(false);
                        }
                        let tab = ui.add_sized([width, 27.], |ui: &mut egui::Ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            ui.spacing_mut().button_padding.x = 4.;
                            let drawn = button.atom_ui(ui);
                            if let Some(rect) = drawn.rect(id) {
                                panel_ui::glyph(
                                    ui,
                                    rect,
                                    match tab_index {
                                        1 => Glyph::Star(active),
                                        2 => Glyph::Check,
                                        _ => Glyph::Folder,
                                    },
                                    ink,
                                );
                            }
                            drawn.response
                        });
                        if tab.on_hover_text(title).clicked() {
                            self.favourites.showing_saved = tab_index == 1;
                            if tab_index == 2 && !picks {
                                self.open_all_picks();
                            }
                            if tab_index == 0 && picks {
                                self.clear_scope();
                            }
                            self.favourites.search.clear();
                        }
                    }
                });
            });
        let saved = self.favourites.showing_saved;
        if saved {
            ui.add_space(5.);
            self.favourites_list(ui, false);
        }
        saved
    }

    pub(super) fn favourites_menu(&mut self, ui: &mut egui::Ui) {
        let count = self.favourites.paths.len();
        let label = format!("{} ({count}) ▾", tr("Favourites"));
        let button = panel_ui::action(
            ui,
            panel_ui::Glyph::Star(count > 0),
            "Open favourite folders",
            Some(&label),
            false,
        );
        let menu = egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(crate::theme::floating(ui.ctx()))
            .show(|ui| {
                ui.set_width(264.);
                self.favourites_list(ui, true);
            });
        if menu.is_none() {
            self.favourites.search.clear();
        }
    }

    fn favourites_list(&mut self, ui: &mut egui::Ui, popup: bool) {
        if self.favourites.paths.is_empty() {
            ui.small(tr("Star a folder to save it here."));
            return;
        }
        let mut open = None;
        let mut remove = None;
        let mut first = None;
        let mut scroll = egui::ScrollArea::vertical().id_salt("favourite-folders");
        if popup {
            scroll = scroll.max_height(
                ROW_HEIGHT * VISIBLE_ROWS as f32
                    + ui.spacing().item_spacing.y * (VISIBLE_ROWS - 1) as f32,
            );
        } else {
            scroll = scroll.auto_shrink([false, false]);
        }
        if self.favourites.paths.len() > VISIBLE_ROWS {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.favourites.search)
                    .hint_text(tr("Search folders…"))
                    .desired_width(f32::INFINITY),
            );
            if field.changed() {
                scroll = scroll.vertical_scroll_offset(0.);
            }
        } else {
            self.favourites.search.clear();
        }
        let query = self.favourites.search.trim().to_lowercase();
        let matches: Vec<_> = self
            .favourites
            .paths
            .iter()
            .filter(|path| {
                query.is_empty()
                    || work::display_name(path.as_os_str())
                        .to_lowercase()
                        .contains(&query)
            })
            .collect();
        if matches.is_empty() {
            ui.weak(tr("No matching folders"));
            return;
        }
        scroll.show_rows(ui, ROW_HEIGHT, matches.len(), |ui, rows| {
            for &path in &matches[rows] {
                ui.push_id(path, |ui| {
                    ui.horizontal(|ui| {
                        let width =
                            (ui.available_width() - 28. - ui.spacing().item_spacing.x).max(1.);
                        let row =
                            folder_choice(ui, path, self.folder.as_ref() == Some(path), width);
                        if row.clicked() {
                            open = Some(path.clone());
                        }
                        row.context_menu(|ui| {
                            if ui
                                .add(ActionButton::new(Glyph::Up, "Move to top"))
                                .clicked()
                            {
                                first = Some(path.clone());
                                ui.close();
                            }
                        });
                        if panel_ui::browser_action(
                            ui,
                            panel_ui::Glyph::Close,
                            "Remove from Favourites",
                        )
                        .clicked()
                        {
                            remove = Some(path.clone());
                        }
                    })
                });
            }
        });
        if let Some(path) = first
            && let Err(e) = self.favourites.prioritize(&path)
        {
            self.report(Err(e.to_string()));
        }
        if let Some(path) = remove {
            self.set_favourite(&path, false);
        }
        if let Some(path) = open {
            #[cfg(mac_app_store)]
            self.store.access.restore(&path);
            let available = path.metadata().map_or_else(
                |e| cfg!(mac_app_store) && e.kind() == io::ErrorKind::PermissionDenied,
                |m| m.is_dir(),
            );
            if available {
                self.open_folder(path);
                if popup {
                    ui.close();
                }
            } else {
                self.report(Err(format!("Folder unavailable: {}", path.display())));
            }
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
                        if !v.favourites_tabs(ui) {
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
        assert!(position(&out, "Photos").is_none());
        click(&mut viewer, position(&out, "Favourites (15)").unwrap());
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
