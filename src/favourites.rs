//! Favourite folders shown by the folder browser.
use super::{Viewer, panel_ui, path_name, work};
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
        }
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

impl Viewer {
    pub(super) fn favourite_star(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = &self.folder else { return };
        let saved = self.favourites.paths.contains(folder);
        let label = if saved {
            "Remove folder from Favourites"
        } else {
            "Add folder to Favourites"
        };
        if panel_ui::action(ui, panel_ui::Glyph::Star(saved), label, None, saved).clicked()
            && let Err(error) = self.favourites.set(folder, !saved)
        {
            self.report(Err(format!("Could not save favourite folders: {error}")));
        }
    }

    pub(super) fn favourites_section(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Favourites")
            .default_open(true)
            .show(ui, |ui| self.favourites_list(ui));
    }

    pub(super) fn favourites_list(&mut self, ui: &mut egui::Ui) {
        if self.favourites.paths.is_empty() {
            ui.small("Star a folder to save it here.");
            return;
        }
        let mut open = None;
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("favourite-folders")
            .max_height((ui.available_height() * 0.3).clamp(34., 150.))
            .show_rows(ui, 28., self.favourites.paths.len(), |ui, rows| {
                for path in &self.favourites.paths[rows] {
                    ui.push_id(path, |ui| {
                        ui.horizontal(|ui| {
                            let width =
                                (ui.available_width() - 28. - ui.spacing().item_spacing.x).max(1.);
                            let button = egui::Button::selectable(
                                self.folder.as_ref() == Some(path),
                                path_name(path),
                            )
                            .truncate();
                            if ui
                                .add_sized([width, 28.], button)
                                .on_hover_text(work::display_name(path.as_os_str()))
                                .clicked()
                            {
                                open = Some(path.clone());
                            }
                            if panel_ui::action(
                                ui,
                                panel_ui::Glyph::Close,
                                "Remove from Favourites",
                                None,
                                false,
                            )
                            .clicked()
                            {
                                remove = Some(path.clone());
                            }
                        })
                    });
                }
            });
        if let Some(path) = remove
            && let Err(error) = self.favourites.set(&path, false)
        {
            self.report(Err(format!("Could not save favourite folders: {error}")));
        }
        if let Some(path) = open {
            if path.is_dir() {
                self.open_folder(path);
            } else {
                self.report(Err(format!("Folder unavailable: {}", path.display())));
            }
            if self.layout == crate::layout::Layout::Filmstrip {
                ui.close();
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
        choose(&mut viewer, "Copy to…");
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
            picker.file = Box::pin(std::future::ready(choice));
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
                    viewer.favourites_section(ui);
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
        let row = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Travel Photos" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("saved folder row");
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
