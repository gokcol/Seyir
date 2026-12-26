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
