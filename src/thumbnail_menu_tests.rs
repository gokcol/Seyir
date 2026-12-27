use super::*;
use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, Rect, Shape};
use image::{Rgba, RgbaImage};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum Surface {
    Folder,
    Strip,
    Filmstrip,
    Grid,
}
struct Browser {
    v: Viewer,
    ctx: Context,
    surface: Surface,
    screen: egui::Vec2,
    paths: Vec<PathBuf>,
    _dir: tempfile::TempDir,
}

fn text(out: &FullOutput, name: &str) -> Option<Pos2> {
    out.shapes.iter().rev().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == name => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    })
}

impl Browser {
    fn new(surface: Surface) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("child")).unwrap();
        let paths = (0..4u8)
            .map(|i| {
                let path = dir.path().join(format!("a{i}.png"));
                RgbaImage::from_pixel(48 + i as u32, 25, Rgba([i, 12, 34, 255]))
                    .save(&path)
                    .unwrap();
                path
            })
            .collect::<Vec<_>>();
        let ctx = Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.browse = Default::default();
        v.browse.private = true;
        v.folder = Some(dir.path().into());
        v.entries = crate::work::folder(dir.path()).unwrap();
        v.accept_paste(&ctx, image::open(&paths[0]).unwrap().to_rgba8());
        v.file = Some(paths[0].clone());
        if matches!(surface, Surface::Grid) {
            v.toggle_grid();
        }
        Self {
            v,
            ctx,
            surface,
            screen: egui::vec2(1150., 680.),
            paths,
            _dir: dir,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let mods = events
            .iter()
            .find_map(|e| match e {
                Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
                modifiers: mods,
                events,
                ..Default::default()
            },
            |ctx| {
                match self.surface {
                    Surface::Grid => self.v.workspace(ctx),
                    Surface::Strip => {
                        egui::TopBottomPanel::bottom("test-strip")
                            .show(ctx, |ui| self.v.quick_strip(ui));
                    }
                    _ => {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if matches!(self.surface, Surface::Folder) {
                                ui.set_width(340.);
                                self.v.browser_panel(ui, true);
                            } else {
                                self.v.thumbnail_browser(ui, false);
                            }
                        });
                    }
                }
                self.v.show_inspection(ctx);
                self.v.show_privacy(ctx);
            },
        )
    }
    fn draw(&mut self) -> FullOutput {
        for _ in 0..3 {
            self.frame(vec![]);
        }
        self.frame(vec![])
    }
    fn click(&mut self, label: &str, button: PointerButton, modifiers: Modifiers) {
        let pos = text(&self.draw(), label)
            .unwrap_or_else(|| panic!("{:?} missing {label}", self.surface));
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                modifiers,
                pressed,
            }]);
        }
    }
    fn menu(&mut self, i: usize) -> FullOutput {
        self.click(
            &format!("a{i}.png"),
            PointerButton::Secondary,
            Modifiers::NONE,
        );
        self.draw()
    }
    fn select(&mut self, i: usize) {
        self.click(
            &format!("a{i}.png"),
            PointerButton::Primary,
            Modifiers::COMMAND,
        );
    }
    fn command(&mut self, label: &str) {
        self.click(label, PointerButton::Primary, Modifiers::NONE);
    }
    fn loaded(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(self.v.tools.inspection, Some(Inspection::Loading(..))) {
            assert!(Instant::now() < deadline);
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn stack_compare_targets_the_clicked_stack_alone() {
    let mut b = Browser::new(Surface::Grid);
    b.v.tools
        .grid
        .as_mut()
        .unwrap()
        .groups
        .bursts
        .insert(1, vec![1, 2, 3]);
    assert!(text(&b.menu(1), "Compare Stack").is_some());
    b.command("Compare Stack");
    assert!(b.v.tools.board.is_some());
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
}
#[test]
fn three_photo_comparison_is_temporary_and_preserves_the_active_file() {
    for surface in [Surface::Grid, Surface::Folder, Surface::Filmstrip] {
        let mut b = Browser::new(surface);
        b.select(1);
        b.select(2);
        b.select(3);
        b.menu(2);
        b.command("Compare Selected");
        assert!(b.v.tools.board.is_some());
        for _ in 0..3 {
            let _ = b
                .ctx
                .run(egui::RawInput::default(), |ctx| b.v.compare_board(ctx));
        }
        assert!(b.v.tools.board.is_some());
        assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
        assert!(b.paths.iter().all(|p| p.exists()));
    }
}
#[test]
fn thumbnail_menus_follow_targets_and_keep_management_out() {
    for surface in [
        Surface::Folder,
        Surface::Strip,
        Surface::Filmstrip,
        Surface::Grid,
    ] {
        let mut b = Browser::new(surface);
        b.select(3);
        b.select(1);
        let group = b.menu(3);
        for name in [
            "2 images",
            "Pick Selected",
            "Compare Selected",
            "Start Slideshow",
            "Apply Filter…",
            "Metadata & Privacy",
            "Add to Collage",
        ] {
            assert!(text(&group, name).is_some(), "{surface:?} missing {name}");
        }
        for name in [
            "Unpick Selected",
            "Quick Look",
            "Copy Image",
            "Manage Images",
            "Rename…",
            "Move to Trash",
        ] {
            assert!(
                text(&group, name).is_none(),
                "{surface:?} unexpected {name}"
            );
        }
        b.command("Pick Selected");
        assert_eq!(
            *b.v.browse.picks,
            [b.paths[1].clone(), b.paths[3].clone()].into(),
            "{surface:?}"
        );
        let single = b.menu(2);
        for name in [
            "Quick Look",
            "Compare with Current",
            "Pick",
            "Copy Image",
            "Image Properties",
            reveal_label(),
            "Add to Collage",
        ] {
            assert!(text(&single, name).is_some(), "{surface:?} missing {name}");
        }
        for name in [
            "Compare Selected",
            "Pick Selected",
            "Manage Images",
            "Rename…",
            "Move to Trash",
            "Apply Filter…",
            "Metadata & Privacy",
            "Start Slideshow",
        ] {
            assert!(
                text(&single, name).is_none(),
                "{surface:?} unexpected {name}"
            );
        }
        b.command("Pick");
        assert_eq!(b.v.browse.picks.len(), 3);
        let picked = b.menu(1);
        assert!(text(&picked, "Unpick Selected").is_some());
        assert!(text(&picked, "Pick Selected").is_none());
        b.command("Unpick Selected");
        assert_eq!(*b.v.browse.picks, [b.paths[2].clone()].into());
        b.select(2);
        let mixed = b.menu(2);
        for name in ["Pick Selected", "Unpick Selected", "3 images"] {
            assert!(text(&mixed, name).is_some(), "{surface:?} missing {name}");
        }
        assert!(text(&mixed, "Compare Selected").is_some());
        b.command("Apply Filter…");
        assert!(b.v.batch.is_some());
        assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
    }
}

#[test]
fn quick_look_properties_and_compare_preserve_viewer_edits() {
    let mut b = Browser::new(Surface::Grid);
    b.v.canvas.angle = 90.;
    let original = b.v.picture.as_ref().unwrap().0.clone();
    let menu = b.menu(0);
    assert!(text(&menu, "Compare with Current").is_none());
    b.command("Quick Look");
    assert!(matches!(&b.v.tools.inspection,Some(Inspection::Look(path,_)) if path==&b.paths[0]));
    b.draw();
    b.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(b.v.tools.inspection.is_none());
    b.menu(2);
    b.command("Image Properties");
    b.loaded();
    assert!(
        matches!(&b.v.tools.inspection, Some(Inspection::Properties(path,info)) if path==&b.paths[2] && info.dimensions==Some([50,25]))
    );
    assert!(b.v.tools.grid.is_some());
    b.v.tools.inspection = None;
    b.menu(3);
    b.command("Compare with Current");
    b.loaded();
    assert!(b.v.tools.grid.is_none());
    let reference = b.v.reference.as_ref().unwrap();
    assert_eq!(reference.name, "a3.png");
    assert_eq!(reference.size, [51, 25]);
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
    assert!(Arc::ptr_eq(&original, &b.v.picture.as_ref().unwrap().0));
    assert_eq!(b.v.canvas.angle, 90.);
    assert!(b.v.pending_leave.is_none());
}

#[test]
fn selection_slideshow_and_compare_respect_order_and_unsaved_edits() {
    let mut b = Browser::new(Surface::Strip);
    b.select(3);
    b.select(1);
    b.v.canvas.angle = 90.;
    b.menu(1);
    b.command("Compare Selected");
    assert!(
        matches!(&b.v.pending_leave,Some(Destination::Pair(a,c)) if a==&b.paths[1] && c==&b.paths[3])
    );
    b.v.cancel_leaving();
    b.menu(1);
    b.command("Start Slideshow");
    assert!(
        matches!(&b.v.pending_leave,Some(Destination::Slideshow(paths)) if paths==&[b.paths[1].clone(),b.paths[3].clone()])
    );
    assert!(b.v.slideshow.is_none());
    b.v.slideshow_defaults.shuffle = false;
    b.v.slideshow_defaults.repeat = false;
    b.v.continue_leaving(&b.ctx);
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[1]));
    assert_eq!(b.v.image_position(), Some((1, 2)));
    b.v.browse_edge(true);
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[3]));
    b.v.browse_edge(false);
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[1]));
    assert!(b.v.neighbor(false).is_none());
    assert_eq!(b.v.neighbor(true).as_ref(), Some(&b.paths[3]));
    b.v.navigate(true);
    assert!(b.v.neighbor(true).is_none());
    b.v.slideshow.as_mut().unwrap().paused = true;
    b.v.toggle_slideshow_pause();
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[1]));
    b.v.navigate(true);
    b.v.slideshow.as_mut().unwrap().current.shuffle = true;
    b.v.reset_shuffle();
    assert_eq!(b.v.neighbor(true).as_ref(), Some(&b.paths[1]));
    b.v.stop_slideshow(&b.ctx);
    assert_eq!(b.v.neighbor(false).as_ref(), Some(&b.paths[2]));
    assert_eq!(b.v.browse.panel_selection.indices.len(), 2);
}

#[test]
fn copy_thumbnail_queues_clicked_pixels_without_touching_system_clipboard() {
    let mut b = Browser::new(Surface::Folder);
    b.menu(2);
    b.command("Copy Image");
    assert!(b.v.copying);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Reply::Pixels(pixels, false) =
            b.v.replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap()
        {
            assert_eq!(pixels.unwrap().get_pixel(0, 0).0, [2, 12, 34, 255]);
            break;
        }
    }
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
}

#[test]
fn thumbnail_menus_fit_small_windows_in_all_languages_and_themes() {
    use crate::i18n::Language;
    let mut b = Browser::new(Surface::Strip);
    b.screen = egui::vec2(680., 420.);
    let check = |out: &FullOutput, labels: &[&str], language| {
        for name in labels {
            let (bounds, clip) = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == tr(name) => {
                        Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{language:?} missing {name}"));
            assert!(
                clip.expand(1.).contains_rect(bounds)
                    && Rect::from_min_size(Pos2::ZERO, egui::vec2(680., 420.))
                        .contains_rect(bounds),
                "{language:?} clipped {name}: {bounds:?} in {clip:?}"
            );
        }
    };
    for &language in Language::ALL {
        language.activate();
        theme::install_ui_font(&b.ctx, false);
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            b.ctx.set_visuals(visuals);
            b.v.browse.panel_selection.clear();
            b.v.browse.picks = Arc::new([b.paths[0].clone()].into());
            let out = b.menu(1);
            check(
                &out,
                &[
                    "Quick Look",
                    "Compare with Current",
                    "Pick",
                    "Add to Collage",
                    "Image Properties",
                    "Copy Image",
                    reveal_label(),
                ],
                language,
            );
            egui::Popup::close_all(&b.ctx);
            b.v.browse.panel_selection.indices.extend([1, 2]);
            let out = b.menu(1);
            check(
                &out,
                &[
                    "Pick Selected",
                    "Unpick Selected",
                    "Compare Selected",
                    "Start Slideshow",
                    "Apply Filter…",
                    "Metadata & Privacy",
                    "Add to Collage",
                ],
                language,
            );
            egui::Popup::close_all(&b.ctx);
        }
    }
    Language::English.activate();
}

#[test]
fn open_menu_keeps_its_targets_if_selection_changes() {
    let mut b = Browser::new(Surface::Folder);
    b.select(1);
    b.select(2);
    b.menu(1);
    b.v.browse.panel_selection.clear();
    b.command("Pick Selected");
    assert_eq!(
        *b.v.browse.picks,
        [b.paths[1].clone(), b.paths[2].clone()].into()
    );
    b.v.file = None;
    b.v.picture = None;
    let without_current = b.menu(3);
    assert!(text(&without_current, "Compare with Current").is_none());
    assert!(text(&without_current, "Quick Look").is_some());
}

#[test]
fn privacy_opens_for_selected_files_or_one_photo_without_changing_current() {
    for surface in [
        Surface::Folder,
        Surface::Strip,
        Surface::Grid,
        Surface::Filmstrip,
    ] {
        let mut b = Browser::new(surface);
        b.select(1);
        b.select(2);
        b.menu(1);
        b.command("Metadata & Privacy");
        let out = b.draw();
        assert!(text(&out, "Simple").is_some(), "{surface:?}");
        assert!(text(&out, "Title").is_some(), "{surface:?}");
        assert!(text(&out, "Preview changes").is_some(), "{surface:?}");
        assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
        b.command("Cancel");
        assert!(b.v.privacy.is_none());
        b.menu(3);
        b.command("Image Properties");
        b.loaded();
        b.command("Remove Location");
        assert!(b.v.privacy.is_some());
        assert!(b.v.tools.inspection.is_none());
        assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
    }
}

#[test]
fn update_original_requires_preview_and_explicit_confirmation() {
    let mut b = Browser::new(Surface::Grid);
    let path = b.paths[2].clone();
    let info = metadata::read(&path).unwrap();
    let mut fields = info.editable.clone().unwrap();
    fields.author = "Test author".into();
    metadata::write(&path, &info, &fields).unwrap();
    let before = std::fs::read(&path).unwrap();
    b.menu(2);
    b.command("Image Properties");
    b.loaded();
    b.command("Remove Personal Information");
    b.command("Preview changes");
    let wait_for = |b: &mut Browser, key: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while text(&b.draw(), key).is_none() {
            assert!(Instant::now() < deadline, "missing {key}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for(&mut b, "Update Original");
    assert!(text(&b.draw(), "Save as Copy").is_some());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    b.command("Update Original");
    b.command("Cancel");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    b.command("Update Original");
    b.command("Update Original");
    wait_for(&mut b, "Done");
    assert!(
        metadata::read(&path)
            .unwrap()
            .editable
            .unwrap()
            .author
            .is_empty()
    );
    b.command("Done");
    assert!(b.v.privacy.is_none());
    assert_eq!(b.v.file.as_ref(), Some(&b.paths[0]));
}
