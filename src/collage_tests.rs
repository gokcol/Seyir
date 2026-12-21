use super::*;
use egui::{Event, FullOutput, Modifiers, Pos2, Shape};
use image::{Rgba, RgbaImage};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn samples(dir: &std::path::Path) -> Vec<PathBuf> {
    [[245, 34, 15, 255], [23, 80, 217, 255]]
        .into_iter()
        .enumerate()
        .map(|(i, color)| {
            let path = dir.join(format!("test-{i}.png"));
            RgbaImage::from_pixel(96, 48, Rgba(color))
                .save(&path)
                .unwrap();
            path
        })
        .collect()
}

fn label_bounds(out: &FullOutput, name: &str) -> Option<(Rect, Rect)> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == name => {
            Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
        }
        _ => None,
    })
}

fn label(out: &FullOutput, name: &str) -> Pos2 {
    label_bounds(out, name)
        .unwrap_or_else(|| panic!("Missing {name}"))
        .0
        .center()
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn layouts_keep_every_photo_inside_the_paper_and_clear_of_the_title() {
    let mut p = Plan::default();
    for n in 2..=LIMIT {
        assert!(p.add((0..n).map(|i| PathBuf::from(i.to_string())).collect()));
        assert_eq!(p.photos.len(), n);
        for edge in OUTPUT_EDGES {
            p.long_edge = edge;
            for ratio in RATIOS {
                p.ratio = ratio;
                let bounds = Rect::from_min_size(Pos2::ZERO, p.size());
                assert_eq!(bounds.size().max_elem(), edge as f32);
                assert_eq!(
                    bounds.width() * ratio.1 as f32,
                    bounds.height() * ratio.0 as f32
                );
                for (gap, margin) in [(0, 0), (0, 80), (42, 0), (42, 80)] {
                    p.spacing = gap;
                    p.margin = margin;
                    for title in ["", "Summer"] {
                        p.title = title.into();
                        for t in Template::ALL {
                            let s = p.scene(t);
                            assert_eq!(s.slots.len(), n);
                            assert_eq!(s.footer.is_some(), !title.is_empty());
                            for (i, r) in s.slots.iter().enumerate() {
                                assert!(r.is_positive() && bounds.contains_rect(*r));
                                if t == Template::Circles {
                                    assert_eq!(r.width(), r.height());
                                }
                                for other in s.slots[..i].iter().chain(&s.footer) {
                                    assert!(
                                        !other.intersect(*r).is_positive(),
                                        "{n} {t:?} {r:?} {other:?}"
                                    );
                                }
                            }
                            for (rect, _) in s.mats {
                                assert!(rect.is_positive() && bounds.contains_rect(rect));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(!p.add(vec!["extra".into()]));
    assert_eq!(p.photos.len(), LIMIT);
}

#[test]
fn changing_layout_or_swapping_keeps_framing_and_reuses_photo_previews() {
    let mut p = Plan::default();
    p.add(vec!["one".into(), "two".into()]);
    let before = Request::from(&p);
    let source = vec2(500., 250.);
    let slot = vec2(100., 100.);
    let a = &mut p.photos[0];
    assert_eq!(a.uv(source, slot).min, egui::pos2(0.25, 0.));
    a.pan(source, slot, vec2(-200., 200.));
    assert_eq!(a.focus, vec2(1., 0.5));
    a.zoom = 2.;
    a.pan(source, slot, vec2(500., -500.));
    assert_eq!(
        a.uv(source, slot),
        Rect::from_min_size(egui::pos2(0., 0.5), vec2(0.25, 0.5))
    );
    p.photos.swap(0, 1);
    p.template = Template::Spotlight;
    p.set_theme(Theme::Paper);
    assert_eq!(p.photos[1].focus, vec2(0., 1.));
    assert_eq!(p.photos[1].zoom, 2.);
    assert_eq!(p.template, Template::Spotlight);
    assert!(before == Request::from(&p));
    p.filter = Some("35mm");
    assert!(before != Request::from(&p));
    p.strength = 0;
    assert!(before == Request::from(&p));
}

#[test]
fn export_protects_originals_and_writes_the_previewed_layout() {
    let folder = tempfile::tempdir().unwrap();
    let paths = samples(folder.path());
    let bytes = std::fs::read(&paths[0]).unwrap();
    let mut p = Plan {
        ratio: (16, 9),
        ..Plan::default()
    };
    let png = folder.path().join("result.png");
    assert!(p.save(&png).is_err());
    p.add(paths.clone());
    assert!(p.save(&paths[0]).is_err());
    assert_eq!(std::fs::read(&paths[0]).unwrap(), bytes);
    assert!(p.save(&folder.path().join("bad.tiff")).is_err());
    p.photos.swap(0, 1);
    p.set_theme(Theme::Midnight);
    p.save(&png).unwrap();
    assert!(p.save(&png).is_err());
    let out = image::open(&png).unwrap().into_rgba8();
    assert_eq!(out.dimensions(), (2400, 1350));
    assert_eq!(out.get_pixel(0, 0).0[..3], p.background);
    for (slot, photo) in p.scene(p.template).slots.iter().zip(&p.photos) {
        let center = slot.center();
        assert_eq!(
            out[(center.x as u32, center.y as u32)],
            image::open(&photo.path).unwrap().into_rgba8()[(0, 0)]
        );
    }
    let jpg = folder.path().join("result.jpg");
    std::fs::remove_file(&paths[0]).unwrap();
    assert!(p.save(&jpg).is_err());
    assert!(!jpg.exists());
}

#[test]
fn quick_grid_opens_picks_swaps_and_reframes_without_disturbing_viewer() {
    let dir = tempfile::tempdir().unwrap();
    let paths = samples(dir.path());
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    v.entries = paths
        .iter()
        .cloned()
        .map(crate::work::Entry::selected)
        .collect();
    v.browse.picks = Arc::new(paths.iter().cloned().collect());
    v.file = Some(paths[0].clone());
    v.canvas.angle = 90.;
    v.toggle_grid();
    let frame = |v: &mut Viewer, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1056., 616.))),
                events,
                ..Default::default()
            },
            |ctx| {
                if ctx.current_pass_index() == 0 {
                    v.shortcuts(ctx);
                }
                v.workspace(ctx);
                v.show_collage(ctx);
            },
        )
    };
    let gesture = |v: &mut Viewer, from, to| {
        frame(v, vec![Event::PointerMoved(from)]);
        frame(v, vec![button(from, true)]);
        frame(v, vec![Event::PointerMoved(to)]);
        frame(v, vec![button(to, false)]);
        frame(v, vec![])
    };
    frame(&mut v, vec![]);
    let out = frame(&mut v, vec![]);
    let start = label(&out, CREATE);
    gesture(&mut v, start, start);
    let now = Instant::now();
    while !v.collage.as_ref().unwrap().ready() {
        frame(&mut v, vec![]);
        assert!(now.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    let out = frame(&mut v, vec![]);
    let center = |i| {
        let id = v.collage.as_ref().unwrap().texture(i).unwrap().id();
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(m) if m.texture_id == id && m.calc_bounds().width() > 70. => {
                    Some(m.calc_bounds().center())
                }
                _ => None,
            })
            .unwrap()
    };
    let (a, b) = (center(0), center(1));
    let out = gesture(&mut v, a, b);
    assert_eq!(v.collage.as_ref().unwrap().plan.photos[1].path, paths[0]);
    let reframe = label(&out, "Reframe");
    gesture(&mut v, reframe, reframe);
    assert!(v.collage.as_ref().unwrap().reframing);
    gesture(&mut v, b, b + vec2(40., 0.));
    assert!(v.collage.as_ref().unwrap().plan.photos[1].focus.x < 0.5);
    let esc = || {
        [true, false]
            .map(|pressed| Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .to_vec()
    };
    frame(&mut v, esc());
    assert!(!v.collage.as_ref().unwrap().reframing);
    let before = v.collage.as_ref().unwrap().plan.clone();
    let out = frame(&mut v, vec![]);
    let all = label(&out, "All 12");
    let gallery = gesture(&mut v, all, all);
    for t in Template::ALL {
        assert!(ctx.content_rect().contains(label(&gallery, t.label())));
    }
    frame(&mut v, esc());
    assert!(!v.confirming_preview() && !v.collage.as_ref().unwrap().gallery);
    let gallery = gesture(&mut v, all, all);
    let card = label(&gallery, "Pinwheel");
    let out = gesture(&mut v, card, card);
    assert_eq!(label(&out, "Pinwheel").y, all.y);
    assert_eq!(
        v.collage.as_ref().unwrap().plan.template,
        Template::Pinwheel
    );
    let shuffle = label(&out, "Shuffle photos");
    gesture(&mut v, shuffle, shuffle);
    let editor = v.collage.as_ref().unwrap();
    assert!(editor.plan.photos[0] == before.photos[1]);
    assert_eq!(editor.selected, 0);
    let shortcut = |key, modifiers| {
        [true, false]
            .map(|pressed| Event::Key {
                key,
                modifiers,
                pressed,
                repeat: false,
                physical_key: None,
            })
            .to_vec()
    };
    frame(&mut v, shortcut(egui::Key::Z, Modifiers::COMMAND));
    assert!(v.collage.as_ref().unwrap().plan.photos == before.photos);
    frame(&mut v, shortcut(egui::Key::Z, Modifiers::CTRL));
    assert!(v.collage.as_ref().unwrap().plan == before);
    assert_eq!(label(&frame(&mut v, vec![]), "Grid").y, all.y);
    frame(&mut v, shortcut(egui::Key::Y, Modifiers::CTRL));
    assert_eq!(label(&frame(&mut v, vec![]), "Pinwheel").y, all.y);
    assert_eq!(
        v.collage.as_ref().unwrap().plan.template,
        Template::Pinwheel
    );
    frame(
        &mut v,
        shortcut(egui::Key::Z, Modifiers::COMMAND | Modifiers::SHIFT),
    );
    assert!(v.collage.as_ref().unwrap().plan.photos[0] == before.photos[1]);
    frame(&mut v, shortcut(egui::Key::Z, Modifiers::COMMAND));
    frame(&mut v, esc());
    assert!(v.confirming_preview());
    let out = frame(&mut v, vec![]);
    let keep = label(&out, "Keep editing");
    gesture(&mut v, keep, keep);
    assert!(!v.confirming_preview());
    assert_eq!(v.collage.as_ref().unwrap().plan.photos[1].path, paths[0]);
    frame(&mut v, esc());
    let out = frame(&mut v, vec![]);
    let discard = label(&out, "Discard");
    gesture(&mut v, discard, discard);
    assert!(v.collage.is_none() && v.tools.grid.is_some());
    assert_eq!(v.picked_files(), paths);
    assert_eq!(v.file.as_ref(), Some(&paths[0]));
    assert_eq!(v.canvas.angle, 90.);
}

#[test]
fn cancelled_and_failed_saves_retain_the_collage_and_success_allows_close() {
    let dir = tempfile::tempdir().unwrap();
    let paths = samples(dir.path());
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let mut editor = Editor::new(&ctx, paths.clone());
    editor.plan.template = Template::Filmstrip;
    editor.sync();
    let start = Instant::now();
    while !editor.ready() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
        editor.sync();
    }
    v.collage = Some(editor);
    let frame = |v: &mut Viewer| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            v.poll_picker(ctx);
            v.show_collage(ctx);
        });
    };
    let result = dir.path().join("new.png");
    for target in [None, Some(paths[0].clone()), Some(result.clone())] {
        v.preview_exit = Some(PreviewExit::Exporting { quit: false });
        v.picker = Some(Picker {
            kind: PickKind::CollageSave,
            file: Box::pin(std::future::ready(target.map(|p| vec![p]))),
        });
        let started = Instant::now();
        while v.preview_exit.is_some() {
            frame(&mut v);
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        if !result.exists() {
            let editor = v.collage.as_ref().unwrap();
            assert!(editor.plan != editor.baseline);
            assert_eq!(editor.plan.template, Template::Filmstrip);
        }
    }
    assert_eq!(image::image_dimensions(result).unwrap(), (2400, 2400));
    assert!(v.collage.is_none() && !v.closing);
}

#[test]
fn filtered_archive_picks_export_as_jpeg_without_extraction() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("album.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&album).unwrap());
    for (i, path) in samples(dir.path()).iter().enumerate() {
        zip.start_file(
            format!("trip/{i}.png"),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(&std::fs::read(path).unwrap()).unwrap();
    }
    drop(zip.finish().unwrap());
    let input = std::fs::read(&album).unwrap();
    let mut plan = Plan {
        ratio: (9, 16),
        filter: Some("Bold B&W"),
        template: Template::Postcard,
        ..Plan::default()
    };
    plan.add(
        crate::archive::scan(&album)
            .unwrap()
            .into_iter()
            .map(|e| e.path)
            .collect(),
    );
    let jpeg = dir.path().join("postcard.jpg");
    plan.save(&jpeg).unwrap();
    assert_eq!(std::fs::read(&album).unwrap(), input);
    assert!(!dir.path().join("trip").exists());
    let pixels = image::open(jpeg).unwrap().into_rgb8();
    assert_eq!(pixels.dimensions(), (1350, 2400));
    for rect in plan.scene(plan.template).slots {
        let at = rect.center();
        let [r, g, b] = pixels[(at.x as u32, at.y as u32)].0;
        assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && r < 240);
    }
}

#[test]
fn export_respects_shape_margin_corners_and_size() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Plan {
        ratio: (3, 2),
        long_edge: 1200,
        margin: 50,
        spacing: 0,
        ..Default::default()
    };
    p.add(samples(dir.path()));
    let grid = p.scene(Template::Grid);
    assert_eq!(grid.slots[0].left(), 40.);
    assert_eq!(grid.slots[0].right(), grid.slots[1].left());
    p.spacing = 25;
    let grid = p.scene(Template::Grid);
    assert_eq!(grid.slots[0].left(), 40.);
    assert_eq!(grid.slots[1].left() - grid.slots[0].right(), 20.);
    for (template, corners, top, bottom) in [
        (Template::Grid, 0, true, true),
        (Template::Grid, 19, false, false),
        (Template::Arches, 0, false, true),
        (Template::Circles, 0, false, false),
    ] {
        p.template = template;
        p.corners = corners;
        let image = p.render().unwrap();
        assert_eq!(image.dimensions(), (1200, 800));
        for rect in p.scene(template).slots {
            let filled = |x: f32, y: f32| image[(x as u32, y as u32)].0[..3] != p.background;
            assert!(filled(rect.center().x, rect.center().y));
            for x in [rect.left(), rect.right() - 1.] {
                assert_eq!(filled(x, rect.top()), top);
                assert_eq!(filled(x, rect.bottom() - 1.), bottom);
            }
        }
    }
}

#[test]
fn strip_pages_through_every_template_without_changing_the_collage() {
    use crate::i18n::Language;
    for &lang in Language::ALL {
        lang.activate();
        let ctx = egui::Context::default();
        crate::theme::install_ui_font(&ctx, false);
        for width in [402., 530., 739.] {
            let mut editor = Editor::new(&ctx, vec![]);
            let strip = Rect::from_min_size(Pos2::ZERO, vec2(width, 76.));
            let frame = |editor: &mut Editor, events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                editor.templates(ui, strip);
                            });
                    },
                )
            };
            let click = |editor: &mut Editor, pos| {
                frame(editor, vec![Event::PointerMoved(pos), button(pos, true)]);
                frame(editor, vec![button(pos, false)]);
                frame(editor, vec![])
            };
            let mut out = frame(&mut editor, vec![]);
            let all = format!("{} {}", tr("All"), Template::ALL.len());
            let (caption, clip) = label_bounds(&out, &all).unwrap();
            assert!(clip.expand(1.).contains_rect(caption), "{lang:?} {all}");
            let overview = label(&out, &all);
            let next = egui::pos2(overview.x - 55., strip.center().y);
            let previous = strip.left_center() + vec2(14., 0.);
            let mut seen = std::collections::HashSet::new();
            for _ in 0..4 {
                for t in Template::ALL {
                    if let Some((bounds, clip)) = label_bounds(&out, tr(t.label())) {
                        assert!(
                            clip.expand(1.).contains_rect(bounds),
                            "{lang:?} {t:?} {bounds:?} {clip:?}"
                        );
                        seen.insert(t);
                    }
                }
                assert_eq!(label(&out, &all), overview);
                assert!(editor.plan == editor.baseline && !editor.gallery);
                out = click(&mut editor, next);
            }
            assert_eq!(seen.len(), Template::ALL.len(), "{width} {lang:?}");
            let last = label(&out, tr("Arches"));
            click(&mut editor, last);
            assert_eq!(editor.plan.template, Template::Arches);
            for _ in 0..4 {
                out = click(&mut editor, previous);
            }
            assert_eq!(editor.plan.template, Template::Arches);
            click(&mut editor, label(&out, tr("Grid")));
            assert_eq!(editor.plan.template, Template::Grid);
            assert!(!editor.gallery);
        }
    }
    Language::English.activate();
}

#[test]
fn strip_accepts_horizontal_and_vertical_scrolling_and_dragging_over_cards() {
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, vec![]);
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                editor.show(ctx, false, false);
            },
        )
    };
    frame(vec![]);
    frame(vec![]);
    let mut out = frame(vec![]);
    let all = label(&out, "All 12");
    let mut card = label(&out, "Spotlight");
    for delta in [vec2(-6., 0.), vec2(0., -6.)] {
        frame(vec![
            Event::PointerMoved(card),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                modifiers: Modifiers::NONE,
            },
        ]);
        out = frame(vec![]);
        assert_eq!(label(&out, "All 12"), all);
        let moved = label(&out, "Spotlight");
        assert!(moved.x < card.x, "{delta:?}");
        card = moved;
    }
    frame(vec![Event::PointerMoved(card), button(card, true)]);
    let to = card - vec2(60., 0.);
    frame(vec![Event::PointerMoved(to)]);
    out = frame(vec![button(to, false)]);
    assert!(label(&out, "Spotlight").x < card.x - 30.);
    assert!(editor.plan == editor.baseline && !editor.gallery);
    assert!(!editor.step_history(false));
}

#[test]
fn the_full_gallery_fits_the_minimum_window_in_every_language() {
    use crate::i18n::Language;
    for &lang in Language::ALL {
        let ctx = egui::Context::default();
        lang.activate();
        crate::theme::install_ui_font(&ctx, false);
        let mut editor = Editor::new(&ctx, vec![]);
        editor.gallery = true;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let mut frame = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    editor.show(ctx, false, false);
                },
            )
        };
        frame();
        frame();
        let out = frame();
        for name in Template::ALL
            .map(Template::label)
            .into_iter()
            .chain(["All templates", "Save As…"])
        {
            let label = tr(name);
            let (bounds, clip) =
                label_bounds(&out, label).unwrap_or_else(|| panic!("missing {lang:?} {name}"));
            assert!(
                screen.contains_rect(bounds) && clip.expand(1.).contains_rect(bounds),
                "{lang:?} {name} {bounds:?} {clip:?}"
            );
        }
    }
    Language::English.activate();
}
