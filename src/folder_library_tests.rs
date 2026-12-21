use super::*;
use egui::{Context, Event, FullOutput, Pos2, Rect, Shape, vec2};
use std::time::{Duration, Instant};

struct Panel {
    ctx: Context,
    viewer: Viewer,
    root: tempfile::TempDir,
    width: f32,
}

impl Panel {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.favourites = Favourites::at(root.path().join("favourites"));
        viewer.folder_request += 1;
        viewer.folder = Some(root.path().into());
        viewer.browser = true;
        viewer.entries = work::folder(root.path()).unwrap();
        for name in ["Aster", "Birch", "Cedar"] {
            let dir = root.path().join("Library").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..5 {
                image::RgbaImage::new(25, 15)
                    .save(dir.join(format!("{name}-{i}.png")))
                    .unwrap();
            }
            viewer.favourites.set(&dir, true).unwrap();
        }
        Self {
            ctx,
            viewer,
            root,
            width: 350.,
        }
    }

    fn add_fourth(&mut self) {
        let path = self.root.path().join("Library/Dahlia");
        std::fs::create_dir_all(&path).unwrap();
        self.viewer.favourites.set(&path, true).unwrap();
    }

    fn click_label(&mut self, label: &str) {
        let pos = self.wait(label);
        self.click(pos);
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        self.viewer.receive(&self.ctx);
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 490.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        self.viewer.browser_panel(ui, true);
                        assert!(
                            ui.min_rect().right() <= self.width + 1.,
                            "panel exceeded {} points: {:?}",
                            self.width,
                            ui.min_rect()
                        );
                    });
            },
        )
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    }

    fn wait(&mut self, label: &str) -> Pos2 {
        let start = Instant::now();
        loop {
            if let Some(pos) = label_at(&self.frame(vec![]), label) {
                return pos;
            }
            assert!(start.elapsed() < Duration::from_secs(4), "Expected {label}");
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

fn label_at(out: &FullOutput, label: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == label => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    })
}

#[test]
fn inline_favourites_share_browse_and_hide_when_empty() {
    let mut p = Panel::new();
    p.add_fourth();
    let out = p.frame(vec![]);
    for label in [
        "Browse",
        "Picks",
        "Favourites",
        "Aster",
        "Birch",
        "Cedar",
        "See all",
        "Name",
    ] {
        assert!(label_at(&out, label).is_some(), "missing {label}");
    }
    for label in ["Dahlia", "Search folders…"] {
        assert!(label_at(&out, label).is_none());
    }
    p.click_label("Favourites");
    let out = p.frame(vec![]);
    assert!(p.viewer.favourites.collapsed);
    assert!(label_at(&out, "Aster").is_none());
    assert!(label_at(&out, "Name").is_some());
    p.click_label("Picks");
    p.click_label("Browse");
    assert!(p.viewer.favourites.collapsed);
    p.click_label("Favourites");
    p.click_label("See all");
    p.wait("Dahlia");
    p.click_label("Done");
    assert!(label_at(&p.frame(vec![]), "Dahlia").is_none());
    for folder in p.viewer.favourites.paths.clone() {
        p.viewer.favourites.set(&folder, false).unwrap();
    }
    let out = p.frame(vec![]);
    assert!(label_at(&out, "Favourites").is_none());
    assert!(label_at(&out, "Name").is_some());
    p.click_label("Undo");
    p.wait("Dahlia");
    assert!(label_at(&p.frame(vec![]), "See all").is_none());
}

#[test]
fn pinning_outside_the_shortlist_moves_the_folder_into_browse() {
    let mut p = Panel::new();
    p.add_fourth();
    p.click_label("See all");
    let row = p.wait("Dahlia");
    p.click(egui::pos2(p.width - 17., row.y));
    p.click_label("Pin to top");
    p.click_label("Done");
    let out = p.frame(vec![]);
    assert!(label_at(&out, "Dahlia").unwrap().y < label_at(&out, "Aster").unwrap().y);
    assert!(label_at(&out, "Cedar").is_none());
    p.click_label("Dahlia");
    assert_eq!(p.viewer.folder, Some(p.root.path().join("Library/Dahlia")));
    assert!(p.viewer.favourites.folder_list_visible());
}

#[test]
fn split_library_can_search_preview_and_go_back_without_opening_a_photo() {
    let mut p = Panel::new();
    p.width = 710.;
    p.add_fourth();
    p.click_label("See all");
    p.click_label("Search folders…");
    p.frame(vec![Event::Text("cedar".into())]);
    let out = p.frame(vec![]);
    assert!(label_at(&out, "Birch").is_none());
    p.click_label("Cedar");
    p.wait("Cedar-0.png");
    assert!(!p.viewer.favourites.folder_list_visible());
    p.click_label("Done");
    p.wait("Aster");
    p.wait("Cedar-0.png");
    p.click_label("Favourites");
    assert!(p.viewer.favourites.preview.folder.is_none());
    assert!(p.viewer.favourites.folder_list_visible());
    assert!(p.viewer.file.is_none());
    assert_eq!(p.viewer.folder.as_deref(), Some(p.root.path()));
}

#[test]
fn folder_library_groups_pins_and_restores_the_last_removed_folder() {
    let mut p = Panel::new();
    let folder = p.viewer.favourites.paths[1].clone();
    assert!(!p.viewer.favourites.covers);
    p.add_fourth();
    p.click_label("See all");
    let out = p.frame(vec![]);
    assert_eq!(
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape,Shape::Text(t) if t.galley.job.text=="Library"))
            .count(),
        1
    );
    let row = p.wait("Birch");
    p.click(egui::pos2(p.width - 17., row.y));
    let pin = p.wait("Pin to top");
    p.click(pin);
    let out = p.frame(vec![]);
    assert!(label_at(&out, "Pinned").is_some());
    assert!(label_at(&out, "Birch").unwrap().y < label_at(&out, "Aster").unwrap().y);
    let store = p.root.path().join("favourites");
    assert!(Favourites::at(store.clone()).pinned.contains(&folder));
    let row = p.wait("Birch");
    p.click(egui::pos2(p.width - 17., row.y));
    let remove = p.wait("Remove from Favourites");
    p.click(remove);
    let undo = p.wait("Undo");
    assert!(!Favourites::at(store.clone()).folders().contains(&folder));
    assert!(folder.join("Birch-0.png").is_file());
    p.click(undo);
    let restored = Favourites::at(store);
    assert_eq!(restored.paths[0], folder);
    assert!(restored.pinned.contains(&folder));
}

#[test]
fn covers_are_opt_in_bounded_and_use_the_shared_thumbnails() {
    let mut p = Panel::new();
    let folder = p.viewer.favourites.paths[0].clone();
    std::fs::create_dir(folder.join("nested")).unwrap();
    std::fs::write(folder.join("notes.txt"), "notes").unwrap();
    let heading = p.wait("Favourites");
    assert!(p.viewer.favourites.artwork.visible(&folder).is_none());
    p.click(egui::pos2(p.width - 14., heading.y));
    assert!(p.viewer.favourites.covers);
    p.wait("Library · 5 images");
    let start = Instant::now();
    loop {
        p.frame(vec![]);
        let cover = p.viewer.favourites.artwork.visible(&folder).unwrap();
        assert_eq!(cover.photos.len(), 3);
        assert_eq!(cover.count, Some(5));
        if cover
            .photos
            .iter()
            .all(|path| p.viewer.thumbnails.texture(path).is_some())
        {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(3));
    }
    p.click(egui::pos2(p.width - 14., heading.y));
    assert!(!p.viewer.favourites.covers);
    assert!(p.viewer.file.is_none());
}

#[test]
fn covers_distinguish_unavailable_folders_from_empty_ones() {
    let mut p = Panel::new();
    let empty = p.root.path().join("Library/Empty");
    std::fs::create_dir(&empty).unwrap();
    let offline = p.root.path().join("Library/Offline");
    p.viewer.favourites.set(&empty, true).unwrap();
    p.viewer.favourites.set(&offline, true).unwrap();
    p.viewer.favourites.covers = true;
    p.click_label("See all");
    p.wait("Library · Folder unavailable");
    let out = p.frame(vec![]);
    let count = crate::i18n::count_label(0, false);
    assert!(label_at(&out, &format!("Library · {count}")).is_some());
    assert!(p.viewer.favourites.folders().contains(&offline));
    assert!(p.viewer.file.is_none());
}

#[test]
fn expanding_and_previewing_folders_waits_for_a_photo_choice() {
    let mut p = Panel::new();
    let original = p.viewer.folder.clone();
    p.width = SPLIT_WIDTH - 2.;
    p.frame(vec![]);
    assert!(!p.viewer.favourites.expanded);
    p.width = 625.;
    p.frame(vec![]);
    assert!(p.viewer.favourites.preview.folder.is_none());
    p.click_label("Aster");
    p.wait("Aster-0.png");
    let row = p.wait("Birch");
    p.click(row);
    let target = p.wait("Birch-2.png");
    assert!(target.x > row.x + 200.);
    assert_eq!(original, p.viewer.folder);
    assert!(p.viewer.file.is_none());
    let path = p.root.path().join("Library/Birch/Birch-2.png");
    p.click(target);
    assert_eq!(p.viewer.file.as_ref(), Some(&path));
    p.width = 340.;
    p.frame(vec![]);
    assert!(!p.viewer.favourites.expanded);
    assert!(p.viewer.favourites.preview.folder.is_none());
    assert_eq!(p.viewer.file.as_ref(), Some(&path));
}

#[test]
fn compact_picks_tab_keeps_its_position_and_opens_the_collection() {
    let mut p = Panel::new();
    p.width = 286.;
    let out = p.frame(vec![]);
    let picks = label_at(&out, "Picks").unwrap();
    let browse = label_at(&out, "Browse").unwrap();
    assert!(picks.x - browse.x < 200.);
    p.click(picks);
    p.wait("Press P while viewing a photo to add it here.");
    assert!(p.viewer.browse.scope.all_picks);
    assert!(label_at(&p.frame(vec![]), "Favourites").is_none());
    let out = p.frame(vec![]);
    assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
        if t.galley.job.text == "Picks" && (t.pos + t.galley.size() * 0.5).distance(picks) < 1.)));
    p.click(browse);
    assert!(!p.viewer.browse.scope.all_picks);
    p.width = 142.;
    p.frame(vec![]);
    p.frame(vec![]);
    p.click(egui::pos2(p.width - 25., picks.y));
    assert!(p.viewer.browse.scope.all_picks);
}

#[test]
fn library_and_split_view_fit_in_both_themes_and_every_language() {
    use crate::i18n::Language;
    let mut p = Panel::new();
    p.add_fourth();
    for &lang in Language::ALL {
        lang.activate();
        crate::theme::install_ui_font(&p.ctx, false);
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            p.ctx.set_theme(theme);
            for width in [142., 218., 312., SPLIT_WIDTH, 640.] {
                p.width = width;
                for (covers, all_open) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    p.viewer.favourites.covers = covers;
                    p.viewer.favourites.all_open = all_open;
                    p.viewer.sort = if covers {
                        work::Sort::Taken
                    } else {
                        work::Sort::Name
                    };
                    let out = p.frame(vec![]);
                    assert_eq!(p.viewer.favourites.expanded, width >= SPLIT_WIDTH);
                    if width >= 312. {
                        assert!(label_at(&out, tr("Picks")).is_some(), "{lang:?} {width}");
                        assert!(
                            label_at(&out, tr("Favourites")).is_some(),
                            "{lang:?} {width}"
                        );
                    }
                }
            }
        }
    }
    Language::English.activate();
}
