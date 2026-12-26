use super::*;
use egui::{Context, Event, FullOutput, Pos2, Shape};
use std::{
    fs,
    time::{Duration, Instant},
};

fn viewer(ctx: &Context) -> Viewer {
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    v.browse.trail = Default::default();
    v
}

fn frame(v: &mut Viewer, ctx: &Context, width: f32, events: Vec<Event>) -> FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(780., 580.))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    ui.scope(|ui| {
                        ui.set_width(width);
                        if let Some((path, visit)) = v.folder_actions(ui) {
                            v.visit_folder(path, visit);
                        }
                        assert!(
                            ui.min_rect().width() <= width + 1.,
                            "path and controls overflow {width}: {:?}",
                            ui.min_rect()
                        );
                    });
                });
        },
    )
}

fn label(out: &FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    })
}

fn click(v: &mut Viewer, ctx: &Context, width: f32, pos: Pos2) -> FullOutput {
    frame(v, ctx, width, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            v,
            ctx,
            width,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    frame(v, ctx, width, vec![]);
    frame(v, ctx, width, vec![])
}

#[test]
fn path_and_arrows_visit_folders_not_each_photo_and_branch_after_back() {
    let ctx = Context::default();
    let mut v = viewer(&ctx);
    let root = tempfile::tempdir().unwrap();
    let parent = root.path().join("Summer");
    let child = parent.join("Lake");
    fs::create_dir_all(&child).unwrap();
    v.open_folder(parent.clone());
    v.open_folder(child.clone());
    for file in ["a.png", "b.png"] {
        let path = child.join(file);
        image::RgbaImage::new(4, 4).save(&path).unwrap();
        v.open_file(path);
    }
    assert_eq!(v.history_target(Visit::Back), Some(parent.as_path()));
    let width = 360.;
    let out = frame(&mut v, &ctx, width, vec![]);
    let y = label(&out, "Name").unwrap().y;
    click(&mut v, &ctx, width, egui::pos2(14., y));
    assert_eq!(v.folder.as_ref(), Some(&parent));
    assert!(v.history_target(Visit::Back).is_none());
    click(&mut v, &ctx, width, egui::pos2(45., y));
    assert_eq!(v.folder.as_ref(), Some(&child));
    let out = click(&mut v, &ctx, width, egui::pos2(76., y));
    assert_eq!(v.folder.as_ref(), Some(&parent));
    assert_eq!(v.history_target(Visit::Back), Some(child.as_path()));
    let out = click(
        &mut v,
        &ctx,
        width,
        egui::pos2(14., label(&out, "Name").unwrap().y),
    );
    assert_eq!(v.folder.as_ref(), Some(&child));
    assert_eq!(v.history_target(Visit::Forward), Some(parent.as_path()));
    click(
        &mut v,
        &ctx,
        width,
        label(&out, "Summer").expect("clickable parent"),
    );
    assert_eq!(v.folder.as_ref(), Some(&parent));
    assert!(v.history_target(Visit::Forward).is_none());
}

#[test]
fn back_waits_for_edit_confirmation_and_private_folders_stay_out_of_history() {
    let ctx = Context::default();
    let mut v = viewer(&ctx);
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("Alpha");
    let b = root.path().join("Beta");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let path = b.join("sample.png");
    image::RgbaImage::new(4, 4).save(&path).unwrap();
    v.open_folder(a.clone());
    v.open_file(path);
    let start = Instant::now();
    while v.loading {
        v.receive(&ctx);
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    v.canvas.angle = 90.;
    v.visit_folder(a.clone(), Visit::Back);
    assert!(v.pending_leave.take().is_some());
    assert_eq!(v.folder.as_ref(), Some(&b));
    assert_eq!(v.history_target(Visit::Back), Some(a.as_path()));
    v.visit_folder(a.clone(), Visit::Back);
    v.continue_leaving(&ctx);
    assert_eq!(v.folder.as_ref(), Some(&a));
    assert_eq!(v.history_target(Visit::Forward), Some(b.as_path()));
    v.browse.private = true;
    v.open_folder(root.path().to_owned());
    assert!(v.history_target(Visit::Forward).is_none());
    v.browse.private = false;
    v.open_folder(b.clone());
    assert_eq!(v.history_target(Visit::Back), Some(a.as_path()));
    v.clear_recents();
    assert!(v.history_target(Visit::Back).is_none());
    assert!(v.history_target(Visit::Forward).is_none());
}

#[test]
fn hidden_folders_are_opt_in_and_only_change_directory_rows() {
    let root = tempfile::tempdir().unwrap();
    for name in [".hidden", "Visible"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    fs::write(root.path().join("image.jpg"), []).unwrap();
    fs::write(root.path().join("notes.txt"), []).unwrap();
    let normal = work::folder(root.path()).unwrap();
    let all = work::scan_directory(root.path(), work::Sort::Name, true, || false).unwrap();
    assert_eq!(normal.len(), 2);
    assert_eq!(all.len(), 3);
    assert!(all.iter().any(|e| e.directory && e.name == ".hidden"));
    assert_eq!(normal.last().unwrap().path, all.last().unwrap().path);
    assert!(!normal.iter().any(|e| e.name == ".hidden"));
}

#[test]
fn locations_lists_shortcuts_and_drives_and_toggles_visibility() {
    let ctx = Context::default();
    let mut v = viewer(&ctx);
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".hidden")).unwrap();
    v.open_folder(root.path().to_owned());
    let out = frame(&mut v, &ctx, 420., vec![]);
    let button = label(&out, "Locations").expect("Locations caption");
    click(&mut v, &ctx, 420., button);
    let start = Instant::now();
    let out = loop {
        let out = frame(&mut v, &ctx, 420., vec![]);
        // With many cloud accounts the drive section can start below the fold.
        if v.browse.locations.pending.is_none() && label(&out, "Downloads").is_some() {
            break out;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "mounted volumes did not appear"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    for name in [
        "Home",
        "Desktop",
        "Pictures",
        "Documents",
        "Downloads",
        "Open Folder…",
    ] {
        assert!(label(&out, name).is_some(), "{name}");
    }
    assert!(
        v.browse
            .locations
            .places
            .iter()
            .any(|p| matches!(p.icon, Glyph::Drive) && p.path.is_absolute())
    );
    let pos = label(&out, "Show Hidden Folders").unwrap();
    let settled = label(&frame(&mut v, &ctx, 420., vec![]), "Show Hidden Folders").unwrap();
    assert!(
        (pos.y - settled.y).abs() < 1.,
        "Locations footer moved from {pos:?} to {settled:?}"
    );
    click(&mut v, &ctx, 420., pos);
    assert!(v.show_hidden_folders);
    let start = Instant::now();
    while !v.entries.iter().any(|e| e.name == ".hidden") {
        v.receive(&ctx);
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
    click(&mut v, &ctx, 420., pos);
    assert!(!v.show_hidden_folders);
    // Use a temporary folder as a drive so the click never browses a real share.
    let drive = root.path().join("Test Drive");
    fs::create_dir(&drive).unwrap();
    v.browse.locations.places.insert(
        0,
        Place {
            path: drive.clone(),
            title: None,
            icon: Glyph::Drive,
        },
    );
    frame(&mut v, &ctx, 420., vec![]);
    let drive_at = label(&frame(&mut v, &ctx, 420., vec![]), "Test Drive").unwrap();
    click(&mut v, &ctx, 420., drive_at);
    assert_eq!(v.folder.as_deref(), Some(drive.as_path()));
    assert_eq!(v.history_target(Visit::Back), Some(root.path()));
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[cfg(target_os = "macos")]
#[test]
fn mounted_volume_fallback_tracks_external_media_and_skips_startup_aliases() {
    let root = tempfile::tempdir().unwrap();
    let disk = root.path().join("Photos USB");
    fs::create_dir(&disk).unwrap();
    fs::create_dir(root.path().join(".internal")).unwrap();
    std::os::unix::fs::symlink("/", root.path().join("System")).unwrap();
    assert_eq!(mount_points(root.path()), std::slice::from_ref(&disk));
    fs::remove_dir(disk).unwrap();
    assert!(mount_points(root.path()).is_empty());
}

#[test]
fn long_paths_fit_narrow_panels_and_overflow_menu_opens_ancestors() {
    let ctx = Context::default();
    let mut v = viewer(&ctx);
    let root = tempfile::tempdir().unwrap();
    let grandparent = root.path().join("Studio");
    let folder = grandparent
        .join("Very long parent name for a nested folder")
        .join("Another very long album name that should truncate");
    fs::create_dir_all(&folder).unwrap();
    v.open_folder(folder);
    for &lang in crate::i18n::Language::ALL {
        lang.activate();
        for dark in [false, true] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            for width in [142., 188., 218., 286., 420., 680.] {
                frame(&mut v, &ctx, width, vec![]);
            }
        }
    }
    crate::i18n::Language::English.activate();
    let out = frame(&mut v, &ctx, 218., vec![]);
    let out = click(&mut v, &ctx, 218., label(&out, "…").expect("ancestors"));
    click(
        &mut v,
        &ctx,
        218.,
        label(&out, "Studio").expect("collapsed parent"),
    );
    assert_eq!(v.folder.as_ref(), Some(&grandparent));
}

#[test]
fn cloud_section_uses_normal_navigation_in_both_themes_and_hides_when_empty() {
    for dark in [false, true] {
        let ctx = Context::default();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut v = viewer(&ctx);
        let temp = tempfile::tempdir().unwrap();
        let origin = temp.path().to_owned();
        let cloud = origin.join("OneDrive-Team");
        fs::create_dir(&cloud).unwrap();
        v.open_folder(origin.clone());
        let out = frame(&mut v, &ctx, 420., vec![]);
        click(&mut v, &ctx, 420., label(&out, "Locations").unwrap());
        // Replace the asynchronous inventory with controlled roots. A drive
        // listed by both the volume API and the provider gets one menu row.
        let locations = &mut v.browse.locations;
        locations.pending = None;
        locations.places.clear();
        append_storage(&mut locations.places, vec![], vec![origin.clone()]);
        let empty = frame(&mut v, &ctx, 420., vec![]);
        assert!(label(&empty, "Cloud drives").is_none());
        assert!(label(&empty, "Drives").is_some());
        let places = &mut v.browse.locations.places;
        places.clear();
        append_storage(
            places,
            vec![cloud.clone()],
            vec![cloud.clone(), origin.clone()],
        );
        assert_eq!(places.len(), 2);
        assert!(matches!(places[0].icon, Glyph::Cloud));
        frame(&mut v, &ctx, 420., vec![]);
        let out = frame(&mut v, &ctx, 420., vec![]);
        let place = label(&out, "OneDrive · Team").unwrap();
        assert!(label(&out, "Cloud drives").unwrap().y < place.y);
        assert!(label(&out, "Drives").unwrap().y > place.y);
        click(&mut v, &ctx, 420., place);
        assert_eq!(v.folder.as_ref(), Some(&cloud));
        assert_eq!(v.history_target(Visit::Back), Some(origin.as_path()));
        assert!(!egui::Popup::is_any_open(&ctx));
    }
}
