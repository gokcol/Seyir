use super::*;
use egui::{Pos2, Rect, vec2};

#[test]
fn online_only_skips_image_reads_and_rechecks_after_a_download() {
    let photo = PathBuf::from("cloud.png");
    let bad = PathBuf::from("unreadable.png");
    let mut cache = ThumbnailCache::new();
    let err = thumbnail_disk::preview(true, || panic!("opened placeholder")).unwrap_err();
    cache.insert(photo.clone(), 128, Err(err));
    cache.insert(
        bad.clone(),
        128,
        Err(thumbnail_disk::preview(false, || None).unwrap_err()),
    );
    assert!(cache.online_only(&photo));
    assert!(!cache.online_only(&bad));
    assert!(!cache.needs(&bad, 200.));
    assert!(!cache.needs(&photo, 200.));
    assert_eq!(cache.pixels, 0);

    let ago = Instant::now() - CLOUD_RECHECK;
    cache.insert(photo.clone(), 128, Err(Unavailable::OnlineOnly(ago)));
    assert!(cache.needs(&photo, 128.));
    let img = thumbnail_disk::preview(false, || Some(RgbaImage::new(32, 24))).unwrap();
    let ctx = egui::Context::default();
    cache.insert(photo.clone(), 128, Ok(load_texture(&ctx, "local", &img)));
    assert!(!cache.online_only(&photo));
    assert!(cache.texture(&photo).is_some());
    assert_eq!(cache.pixels, 32 * 24);
    cache.insert(photo.clone(), 128, Err(err));
    assert_eq!(cache.pixels, 0);
    cache.opened(&photo);
    assert!(cache.needs(&photo, 128.));
    assert!(!cache.online_only(&photo));
    assert_eq!(cache.order.len(), 1);
}

#[test]
fn online_only_badges_and_screen_reader_labels_follow_the_photo_in_all_layouts() {
    let cloud = PathBuf::from("online.png");
    let bad = PathBuf::from("broken.png");
    let entries = [Entry::selected(cloud.clone()), Entry::selected(bad.clone())];
    let mut cache = ThumbnailCache::new();
    cache.insert(cloud, 128, Err(Unavailable::OnlineOnly(Instant::now())));
    cache.insert(bad, 128, Err(Unavailable::Failed));
    let empty = Default::default();
    let marks = || gallery::Marks {
        picks: &empty,
        rejected: &empty,
        selection: None,
    };
    for dark in [false, true] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        crate::theme::apply(&ctx, Layout::StudioDesk);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 520.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rows = browser_rows::Rows {
                        thumbnails: &cache,
                        marks: marks(),
                        picks: false,
                        drag: false,
                        thumb_side: 30.,
                        height: 38.,
                    };
                    let mut missing = vec![];
                    for entry in &entries {
                        rows.row(ui, entry, false, false, &mut missing);
                    }
                    assert!(missing.is_empty());
                    for render in [gallery::filmstrip, gallery::contact_sheet] {
                        let result = render(ui, &entries, None, &cache, marks(), None, 1.);
                        assert!(result.missing.is_empty());
                    }
                });
            },
        );
        // Each cloud is composed of three curves. No cloud on the failed photo.
        let curves: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::CubicBezier(b) => Some(b),
                _ => None,
            })
            .collect();
        assert_eq!(curves.len(), 9);
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let labels: Vec<_> = nodes.iter().filter_map(|(_, n)| n.label()).collect();
        assert!(labels.contains(&"online.png · Online only"), "{labels:?}");
        assert!(labels.contains(&"broken.png"));
    }
}

#[test]
fn navigation_skips_runs_of_placeholders_and_bounds_wraparound() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    v.entries = (0..1000)
        .map(|i| {
            let mut e = Entry::selected(PathBuf::from(format!("{i}.png")));
            e.online_only = i != 0 && i != 996;
            e
        })
        .collect();
    v.file = Some(v.entries[0].path.clone());
    v.loop_browsing = true;
    for forward in [true, false] {
        assert_eq!(v.neighbor(forward), Some(v.entries[996].path.clone()));
    }
    v.loop_browsing = false;
    assert_eq!(v.neighbor(false), None);
    assert_eq!(v.edge_path(true), Some(v.entries[996].path.clone()));
    v.loop_browsing = true;
    v.entries[996].online_only = true;
    assert_eq!(v.neighbor(true), None);
    assert_eq!(v.neighbor(false), None);
    let selected = v.entries.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
    v.play_selection(&ctx, selected.clone());
    assert!(v.slideshow.is_none() && !v.loading);
    v.entries[996].online_only = false;
    v.slideshow_defaults.shuffle = false;
    v.play_selection(&ctx, selected.clone());
    assert_eq!(
        v.slideshow.as_ref().unwrap().selection,
        [selected[0].clone(), selected[996].clone()]
    );
    assert_eq!(v.neighbor(true), Some(selected[996].clone()));
    v.stop_slideshow(&ctx);
    v.open_file(selected[1].clone());
    assert_eq!(v.file.as_ref(), Some(&selected[1]));
}

#[test]
fn a_late_cloud_update_cannot_replace_a_newer_image_status() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    v.loading = true;
    let token = v.image_request;
    let post = |v: &mut Viewer, token, p| {
        v.sender
            .send(Reply::Downloading(token, cloud_open::Progress::Percent(p)))
            .unwrap();
        v.receive(&ctx);
    };
    post(&mut v, token, 47);
    assert!(v.status.contains("47%"));
    post(&mut v, token.wrapping_add(1), 55);
    assert!(v.status.contains("47%"));
    v.loading = false;
    post(&mut v, token, 78);
    assert!(!v.status.contains("78%"));
}
