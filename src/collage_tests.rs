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
    // Check all sizes on the extreme aspect ratios, plus the full settings
    // matrix for classic sizes, transitions, uneven counts and the cap.
    for n in 2..=LIMIT {
        assert!(p.add((0..n).map(|i| PathBuf::from(i.to_string())).collect()));
        assert_eq!(p.photos.len(), n);
        let exhaustive = n <= 10 || matches!(n, 16 | 25 | 49 | 50 | LIMIT);
        for &edge in p.edges() {
            p.long_edge = edge;
            for ratio in RATIOS {
                if !exhaustive && (edge != 1200 || !matches!(ratio, (9, 16) | (16, 9))) {
                    continue;
                }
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
                                assert!(
                                    rect.is_positive() && bounds.contains_rect(rect),
                                    "{n} {t:?} {rect:?} {bounds:?}"
                                );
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
    let all = label(&out, "All 24");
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
            for _ in 0..Template::ALL.len().div_ceil(3) {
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
            for _ in 0..Template::ALL.len().div_ceil(3) {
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
    let all = label(&out, "All 24");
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
        assert_eq!(label(&out, "All 24"), all);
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

#[test]
fn collage_save_confirmation_returns_to_the_hint_but_keeps_errors_visible() {
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, vec![]);
    editor_frame(&mut editor, &ctx, vec![]);
    for message in ["Saved", "Saved · sample.png"] {
        editor.message = Some(Ok(SaveNotice::new(message.into())));
        assert!(label_bounds(&editor_frame(&mut editor, &ctx, vec![]), message).is_some());
        editor.message.as_mut().unwrap().as_mut().unwrap().until -= Duration::from_secs(4);
        let out = editor_frame(&mut editor, &ctx, vec![]);
        assert!(label_bounds(&out, message).is_none());
        assert!(label_bounds(&out, editor.plan.choose_hint()).is_some());
    }
    editor.message = Some(Err("Save failed".into()));
    assert!(label_bounds(&editor_frame(&mut editor, &ctx, vec![]), "Save failed").is_some());
}

fn editor_frame(editor: &mut Editor, ctx: &egui::Context, events: Vec<Event>) -> FullOutput {
    let modifiers = events
        .iter()
        .find_map(|e| match e {
            Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                Some(*modifiers)
            }
            _ => None,
        })
        .unwrap_or_default();
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 790.))),
            events,
            modifiers,
            ..Default::default()
        },
        |ctx| {
            editor.show(ctx, false, false);
        },
    )
}

fn press(
    editor: &mut Editor,
    ctx: &egui::Context,
    key: egui::Key,
    modifiers: Modifiers,
) -> FullOutput {
    editor_frame(
        editor,
        ctx,
        [true, false]
            .map(|pressed| Event::Key {
                key,
                pressed,
                repeat: false,
                physical_key: None,
                modifiers,
            })
            .to_vec(),
    )
}

fn edit_gesture(
    editor: &mut Editor,
    ctx: &egui::Context,
    from: Pos2,
    to: Pos2,
    modifiers: Modifiers,
) {
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    editor_frame(
        editor,
        ctx,
        vec![Event::PointerMoved(from), pointer(from, true)],
    );
    editor_frame(editor, ctx, vec![Event::PointerMoved(to)]);
    editor_frame(editor, ctx, vec![pointer(to, false)]);
    editor_frame(editor, ctx, vec![]);
}

#[test]
fn template_keys_follow_the_strip_wrap_and_leave_title_editing_alone() {
    use egui::Key;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, samples(dir.path()));
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let last = press(&mut editor, &ctx, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(editor.plan.template, Template::Arches);
    assert!(ctx.content_rect().contains(label(&last, "Arches")));
    for expected in Template::ALL {
        let out = press(&mut editor, &ctx, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(editor.plan.template, expected);
        let (rect, clip) = label_bounds(&out, expected.label()).unwrap();
        assert!(clip.expand(1.).contains_rect(rect), "{expected:?}");
    }
    press(&mut editor, &ctx, Key::Z, Modifiers::COMMAND);
    assert_eq!(editor.plan.template, Template::Circles);
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let title = label(&out, "Title");
    edit_gesture(&mut editor, &ctx, title, title, Modifiers::NONE);
    editor_frame(&mut editor, &ctx, vec![Event::Text("ABC".into())]);
    assert_eq!(editor.plan.title, "ABC");
    press(&mut editor, &ctx, Key::ArrowLeft, Modifiers::NONE);
    press(&mut editor, &ctx, Key::Backspace, Modifiers::NONE);
    assert_eq!(editor.plan.title, "AC");
    assert_eq!(editor.plan.template, Template::Circles);
    assert_eq!(editor.plan.photos.len(), 2);
}

#[test]
fn photo_order_supports_insertion_group_moves_and_undoable_removal() {
    use egui::Key;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let paths: Vec<_> = (0..6)
        .map(|i| {
            let path = dir.path().join(format!("item {i}.png"));
            RgbaImage::from_pixel(12, 20, Rgba([i * 10, 50, 80, 255]))
                .save(&path)
                .unwrap();
            path
        })
        .collect();
    let mut editor = Editor::new(&ctx, paths.clone());
    editor.plan.photos[0].zoom = 2.2;
    editor.plan.photos[4].focus = vec2(0.2, 0.7);
    editor.plan.template = Template::Spotlight;
    let original = editor.plan.clone();
    let order = |e: &Editor| {
        e.plan
            .photos
            .iter()
            .map(|p| paths.iter().position(|path| path == &p.path).unwrap())
            .collect::<Vec<_>>()
    };
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let pos = |i: usize| label(&out, &i.to_string()) + vec2(8., -8.);
    edit_gesture(&mut editor, &ctx, pos(1), pos(6), Modifiers::NONE);
    assert_eq!(order(&editor), [1, 2, 3, 4, 5, 0]);
    assert_eq!(editor.selected, 5);
    assert_eq!(editor.plan.photos[5].zoom, 2.2);
    edit_gesture(&mut editor, &ctx, pos(2), pos(2), Modifiers::NONE);
    edit_gesture(&mut editor, &ctx, pos(3), pos(3), Modifiers::SHIFT);
    assert!(editor.marked(1) && editor.marked(2));
    press(&mut editor, &ctx, Key::ArrowRight, Modifiers::ALT);
    assert_eq!(order(&editor), [1, 4, 2, 3, 5, 0]);
    assert_eq!(editor.plan.template, Template::Spotlight);
    assert!(editor.marked(2) && editor.marked(3));
    let before = editor.plan.clone();
    press(&mut editor, &ctx, Key::Delete, Modifiers::NONE);
    assert_eq!(order(&editor), [1, 4, 5, 0]);
    assert_eq!(editor.plan.photos[1].focus, vec2(0.2, 0.7));
    for template in Template::ALL {
        assert_eq!(editor.plan.scene(template).slots.len(), 4);
    }
    press(&mut editor, &ctx, Key::Z, Modifiers::COMMAND);
    assert!(editor.plan == before);
    press(&mut editor, &ctx, Key::Y, Modifiers::CTRL);
    assert_eq!(order(&editor), [1, 4, 5, 0]);
    for _ in 0..3 {
        press(&mut editor, &ctx, Key::Z, Modifiers::COMMAND);
    }
    assert!(editor.plan == original);
    edit_gesture(&mut editor, &ctx, pos(1), pos(1), Modifiers::NONE);
    edit_gesture(&mut editor, &ctx, pos(3), pos(3), Modifiers::COMMAND);
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let remove = label(&out, "Remove");
    edit_gesture(&mut editor, &ctx, remove, remove, Modifiers::NONE);
    assert_eq!(order(&editor), [1, 3, 4, 5]);
    assert!(paths.iter().all(|p| p.exists()));
}

#[test]
fn replacing_or_removing_to_empty_never_loses_the_originals() {
    use egui::Key;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let paths = samples(dir.path());
    let mut editor = Editor::new(&ctx, paths.clone());
    editor.plan.photos[1].zoom = 2.;
    let previous = editor.plan.clone();
    let path = dir.path().join("new.png");
    std::fs::copy(&paths[0], &path).unwrap();
    editor.replace_photo(path.clone());
    assert_eq!(editor.plan.photos[0].path, path);
    assert_eq!(editor.plan.photos[1].zoom, 2.);
    assert!(editor.step_history(false));
    assert!(editor.plan == previous);
    editor.replace_photo(paths[1].clone());
    assert_eq!(editor.plan.photos[1].path, paths[0]);
    assert!(editor.step_history(false));
    for _ in 0..2 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    press(&mut editor, &ctx, Key::Backspace, Modifiers::NONE);
    assert!(!editor.ready());
    assert_eq!(editor.plan.photos.len(), 1);
    for t in Template::ALL {
        assert_eq!(editor.plan.scene(t).slots.len(), 1);
    }
    press(&mut editor, &ctx, Key::Backspace, Modifiers::NONE);
    assert!(editor.plan.photos.is_empty());
    assert!(!editor.ready());
    editor.add(paths.clone(), None);
    assert_eq!(editor.plan.photos.len(), 2);
    press(&mut editor, &ctx, Key::A, Modifiers::COMMAND);
    press(&mut editor, &ctx, Key::Delete, Modifiers::NONE);
    assert!(editor.plan.photos.is_empty());
    press(&mut editor, &ctx, Key::Z, Modifiers::COMMAND);
    assert_eq!(editor.plan.photos.len(), 2);
    assert!(paths.iter().all(|p| p.exists()));
}

#[test]
fn new_templates_keep_all_nine_photos_and_the_heart_notch_in_export() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = Plan {
        long_edge: 1200,
        spacing: 8,
        margin: 24,
        background: [28, 36, 55],
        ..Default::default()
    };
    for i in 0..DEFAULT_COUNT {
        let path = dir.path().join(format!("tile-{i}.png"));
        RgbaImage::from_pixel(32, 24, Rgba([i as u8 + 100, 90, 150, 255]))
            .save(&path)
            .unwrap();
        plan.add(vec![path]);
    }
    for template in [
        Template::Heart,
        Template::Circle,
        Template::Hexagon,
        Template::Diamond,
        Template::Scattered,
        Template::Clothesline,
        Template::Magnets,
        Template::Puzzle,
        Template::PhotoStrips,
    ] {
        plan.template = template;
        let pixels = plan.render().unwrap();
        let mut counts = [0u32; DEFAULT_COUNT];
        for p in pixels.pixels() {
            if (100..109).contains(&p[0]) && p[1] == 90 {
                counts[(p[0] - 100) as usize] += 1;
            }
        }
        assert!(counts.iter().all(|&n| n > 10000), "{template:?} {counts:?}");
        if template == Template::Heart {
            assert_eq!(pixels[(600, 100)].0[..3], plan.background);
            assert_ne!(pixels[(320, 100)].0[..3], plan.background);
            assert_ne!(pixels[(880, 100)].0[..3], plan.background);
            assert_eq!(pixels[(120, 1040)].0[..3], plan.background);
        }
    }
}

#[test]
fn wall_templates_keep_every_slot_visible_and_enforce_separate_limits() {
    let mut plan = Plan::default();
    assert_eq!(plan.limit(), 64);
    assert_eq!(plan.scene(Template::Grid).slots.len(), 9);
    assert!(!plan.add((0..65).map(|i| PathBuf::from(i.to_string())).collect()));
    assert_eq!(plan.photos.len(), 64);
    plan.set_wall(true);
    assert_eq!(plan.limit(), 400);
    assert_eq!(plan.long_edge, 6000);
    assert_eq!(plan.template, Template::Grid);
    plan.set_wall(false);
    assert_eq!(plan.long_edge, 3600);
    plan.set_wall(true);
    plan.margin = 80;
    plan.spacing = 42;
    plan.title = "Autumn".into();
    for n in [65, 97, 100, 196, 201, 300, 399, 400] {
        let start = plan.photos.len();
        assert!(plan.add((start..n).map(|i| PathBuf::from(i.to_string())).collect()));
        plan.set_wall(false);
        assert!(plan.wall, "never drop photos when returning to Collage");
        for (edge, ratio) in [(1200, (9, 16)), (1200, (16, 9)), (6000, (1, 1))] {
            plan.long_edge = edge;
            plan.ratio = ratio;
            let bounds = Rect::from_min_size(Pos2::ZERO, plan.size());
            for t in Template::ALL {
                let s = plan.scene(t);
                assert_eq!(s.slots.len(), n);
                for (i, slot) in s.slots.iter().enumerate() {
                    assert!(
                        bounds.contains_rect(*slot) && slot.size().min_elem() >= 4.,
                        "{t:?} {n} {slot:?}"
                    );
                    for other in s.slots[..i].iter().chain(&s.footer) {
                        assert!(
                            !other.intersect(*slot).is_positive(),
                            "{t:?} {n} {other:?} {slot:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(!plan.add(vec!["extra.png".into()]));
    assert_eq!(plan.photos.len(), 400);
}

#[test]
fn wall_photos_survive_project_reopen_and_render_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = Plan {
        long_edge: 1200,
        ..Plan::default()
    };
    assert_eq!(plan.scene(Template::Grid).slots.len(), 9);
    plan.wall = true;
    let paths = (0..400usize)
        .map(|i| {
            let path = dir.path().join(format!("photo-{i}.png"));
            RgbaImage::from_pixel(12, 9, Rgba([i as u8, (i >> 8) as u8, 120, 255]))
                .save(&path)
                .unwrap();
            path
        })
        .collect();
    assert!(plan.add(paths));
    assert!(!plan.add(vec!["extra.png".into()]));
    plan.photos[399].zoom = 2.5;
    plan.photos[399].focus = vec2(0.25, 0.75);
    let path = dir.path().join("hundred.seyir");
    project::save(path.clone(), plan, false, None).unwrap();
    let loaded = project::open(path).unwrap();
    let plan = loaded.plan;
    assert!(plan.wall);
    assert_eq!(plan.photos.len(), 400);
    assert_eq!(plan.photos[399].zoom, 2.5);
    assert_eq!(plan.photos[399].focus, vec2(0.25, 0.75));
    let pixels = plan.render().unwrap();
    let slots = plan.scene(plan.template).slots;
    assert_eq!(
        slots.iter().filter(|s| s.top() == slots[0].top()).count(),
        20
    );
    for (i, slot) in slots.iter().enumerate() {
        let at = slot.center();
        assert_eq!(
            pixels.get_pixel(at.x as u32, at.y as u32).0[..2],
            [i as u8, (i >> 8) as u8]
        );
    }
}

#[test]
fn large_collage_pages_follow_the_selection_across_moves_removal_and_undo() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let paths = (1..=100)
        .map(|i| {
            let path = dir.path().join(format!("{i}.png"));
            RgbaImage::new(8, 8).save(&path).unwrap();
            path
        })
        .collect();
    let mut editor = Editor::new(&ctx, paths);
    wait_editor(&mut editor);
    assert!(editor.ready());
    assert_eq!(editor.preview.as_ref().unwrap().photos.len(), 100);
    for n in 1..=WALL_LIMIT {
        assert!(n * (preview_edge(n) as usize).pow(2) <= 8_000_000);
    }
    editor_frame(&mut editor, &ctx, vec![]);
    let output = editor_frame(&mut editor, &ctx, vec![]);
    assert!(label_bounds(&output, "1–10 / 100").is_some());
    assert!(label_bounds(&output, "91").is_none());
    editor.select_one(99);
    let output = editor_frame(&mut editor, &ctx, vec![]);
    let (badge, clip) = label_bounds(&output, "100").unwrap();
    assert!(clip.contains_rect(badge));
    assert!(label_bounds(&output, "91–100 / 100").is_some());
    press(&mut editor, &ctx, egui::Key::Delete, Modifiers::NONE);
    assert_eq!(editor.plan.photos.len(), 99);
    assert_eq!(editor.plan.scene(Template::Pinwheel).slots.len(), 99);
    press(&mut editor, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert_eq!(editor.plan.photos.len(), 100);
    editor.select_one(90);
    press(&mut editor, &ctx, egui::Key::ArrowLeft, Modifiers::ALT);
    let output = editor_frame(&mut editor, &ctx, vec![]);
    assert_eq!(editor.selected, 89);
    assert!(label_bounds(&output, "81–90 / 100").is_some());
}

#[test]
fn nine_photo_controls_fit_the_smallest_window_and_respect_dialog_locks() {
    use crate::i18n::Language;
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let paths = (1..=DEFAULT_COUNT)
        .map(|i| {
            let path = dir.path().join(format!("photo{i}.png"));
            RgbaImage::new(16, 12).save(&path).unwrap();
            path
        })
        .collect();
    let mut editor = Editor::new(&ctx, paths);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
    let mut frame = |picker, confirming, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                editor.show(ctx, picker, confirming);
            },
        )
    };
    for &lang in Language::ALL {
        lang.activate();
        for dark in [true, false] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            frame(false, false, vec![]);
            let out = frame(false, false, vec![]);
            for i in 1..=DEFAULT_COUNT {
                let (bounds, clip) = label_bounds(&out, &i.to_string())
                    .unwrap_or_else(|| panic!("{lang:?}: missing photo {i}"));
                assert!(
                    screen.contains_rect(bounds) && clip.expand(1.).contains_rect(bounds),
                    "{lang:?} {i} {bounds:?} {clip:?}"
                );
            }
        }
    }
    Language::English.activate();
    for (picker, confirming) in [(true, false), (false, true)] {
        for key in [egui::Key::Delete, egui::Key::ArrowLeft] {
            frame(
                picker,
                confirming,
                vec![Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                    physical_key: None,
                }],
            );
        }
    }
    assert!(editor.plan == editor.baseline);
}

#[test]
fn project_carries_the_originals_and_recreates_the_same_pixels_after_moving() {
    use std::{fs, io::Write};
    let root = tempfile::tempdir().unwrap();
    let photos = tempfile::tempdir().unwrap();
    let paths = samples(photos.path());
    let bytes = paths
        .iter()
        .map(|p| fs::read(p).unwrap())
        .collect::<Vec<_>>();
    let album = photos.path().join("album.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&album).unwrap());
    zip.start_file("test-0.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&bytes[1]).unwrap();
    drop(zip.finish().unwrap());
    let mut plan = Plan {
        title: "İstanbul · 朝".into(),
        ratio: (4, 5),
        long_edge: 1200,
        filter: Some("Bold B&W"),
        strength: 62,
        template: Template::Postcard,
        theme: Theme::Ocean,
        background: [85, 42, 12],
        corners: 16,
        margin: 9,
        spacing: 7,
        ..Default::default()
    };
    plan.add(vec![album.join("test-0.png"), paths[0].clone()]);
    plan.photos[1].zoom = 2.72;
    plan.photos[1].focus = vec2(0.8, 0.125);
    let pixels = plan.render().unwrap();
    let path = root.path().join("initial.seyir");
    project::save(path.clone(), plan.clone(), true, None).unwrap();
    assert!(
        !String::from_utf8_lossy(&fs::read(&path).unwrap())
            .contains(&*photos.path().to_string_lossy())
    );
    let moved = root.path().join("moved.seyir");
    fs::rename(&path, &moved).unwrap();
    crate::archive::leave();
    drop(photos);
    let loaded = project::open(moved.clone()).unwrap();
    assert!(loaded.document.jpeg);
    assert_ne!(loaded.plan.photos[0].path, loaded.plan.photos[1].path);
    for (i, p) in loaded.plan.photos.iter().enumerate() {
        assert_eq!(fs::read(&p.path).unwrap(), bytes[1 - i]);
        plan.photos[i].path = p.path.clone();
    }
    assert!(loaded.plan == plan);
    assert!(pixels == loaded.plan.render().unwrap());
    plan.photos.swap(0, 1);
    plan.template = Template::Arches;
    let updated = project::save(
        moved.clone(),
        plan,
        false,
        Some(loaded.document.revision.clone()),
    )
    .unwrap();
    let temp = loaded.sources.path().to_owned();
    drop(loaded);
    assert!(!temp.exists());
    let reopened = project::open(updated.path).unwrap();
    assert!(!reopened.document.jpeg);
    assert_eq!(reopened.plan.template, Template::Arches);
    assert_eq!(reopened.plan.photos[0].focus, vec2(0.8, 0.125));
    assert_eq!(fs::read(&reopened.plan.photos[0].path).unwrap(), bytes[0]);
}

#[test]
fn project_guards_existing_files_and_recovers_from_interrupted_writes() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("work.seyir");
    let mut plan = Plan::default();
    let paths = samples(root.path());
    plan.add(paths.clone());
    assert!(project::save(paths[0].clone(), plan.clone(), false, None).is_err());
    let doc = project::save(path.clone(), plan.clone(), false, None).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(project::save(path.clone(), plan.clone(), true, None).is_err());
    fs::rename(&paths[1], root.path().join("away.png")).unwrap();
    assert!(project::save(path.clone(), plan.clone(), true, Some(doc.revision.clone())).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
    plan.photos.pop();
    fs::write(&path, b"other edit").unwrap();
    assert!(project::save(path.clone(), plan, true, Some(doc.revision)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"other edit");
    assert!(project::open(path).is_err());
}

#[test]
fn project_rejects_paths_invalid_framing_and_unknown_settings() {
    use std::{fs, io::Write};
    let root = tempfile::tempdir().unwrap();
    let mut plan = Plan::default();
    plan.add(samples(root.path()));
    let base = serde_json::json!({"version":1, "plan":plan, "jpeg":false});
    let path = root.path().join("invalid.seyir");
    for (key, value) in [
        ("/version", serde_json::json!(2)),
        ("/plan/photos/0/path", serde_json::json!("../outside.png")),
        ("/plan/photos/1/path", serde_json::json!("C:\\photo.png")),
        ("/plan/photos/0/zoom", serde_json::json!(0)),
        ("/plan/filter", serde_json::json!("missing filter")),
        ("/plan/ratio", serde_json::json!([0, 0])),
        ("/plan/long_edge", serde_json::json!(9999999)),
        ("/plan/strength", serde_json::json!(101)),
    ] {
        let mut changed = base.clone();
        *changed.pointer_mut(key).unwrap() = value;
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("collage.json", options).unwrap();
        zip.write_all(&serde_json::to_vec(&changed).unwrap())
            .unwrap();
        for (i, photo) in plan.photos.iter().enumerate() {
            zip.start_file(format!("photos/{i}"), options).unwrap();
            zip.write_all(&fs::read(&photo.path).unwrap()).unwrap();
        }
        drop(zip.finish().unwrap());
        assert!(project::open(path.clone()).is_err(), "{key}");
    }
}

fn wait_editor(editor: &mut Editor) {
    let start = Instant::now();
    loop {
        editor.sync();
        if !editor.busy() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn image_pickers_skip_non_images_without_changing_the_document() {
    let root = tempfile::tempdir().unwrap();
    let paths = samples(root.path());
    let log = root.path().join("staple.log");
    let folder = root.path().join("folder.jpg");
    std::fs::write(&log, "not an image").unwrap();
    std::fs::create_dir(&folder).unwrap();
    let ctx = egui::Context::default();
    let mut viewer = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let pick = |v: &mut Viewer, kind: PickKind, files| {
        assert!(kind.images_only());
        v.picker = Some(Picker {
            kind,
            file: Box::pin(std::future::ready(Some(files))),
        });
        v.poll_picker(&ctx);
        assert!(v.picker.is_none());
    };
    for kind in [PickKind::Archive, PickKind::Folder, PickKind::CollageOpen] {
        assert!(!kind.images_only());
    }
    pick(
        &mut viewer,
        PickKind::Image,
        vec![log.clone(), folder.clone()],
    );
    assert!(!viewer.loading && viewer.file.is_none() && !viewer.error);
    pick(
        &mut viewer,
        PickKind::Image,
        vec![log.clone(), paths[0].clone()],
    );
    assert_eq!(viewer.file.as_ref(), Some(&paths[0]));
    viewer.collage_from(&ctx, vec![]);
    pick(
        &mut viewer,
        PickKind::CollagePhotos(Some(6)),
        vec![folder, paths[0].clone(), log.clone()],
    );
    for kind in [
        PickKind::CollageReplace,
        PickKind::DesignPhotos,
        PickKind::ReplaceAll,
        PickKind::CollagePhotos(None),
    ] {
        pick(&mut viewer, kind, vec![log.clone()]);
    }
    let editor = viewer.collage.as_mut().unwrap();
    wait_editor(editor);
    assert!(editor.project_ready() && editor.message.is_none());
    assert_eq!(editor.plan.photo_index(6), Some(0));
    assert_eq!(editor.plan.photos[0].path, paths[0]);
}

#[test]
fn frame_positions_survive_custom_layout_deletion_and_full_photo_walls() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let paths = samples(root.path());
    let mut editor = Editor::new(&ctx, vec![]);
    editor.add(vec![paths[0].clone()], Some(7));
    wait_editor(&mut editor);
    for template in Template::ALL {
        editor.plan.choose_template(template);
        editor_frame(&mut editor, &ctx, vec![]);
        assert_eq!(editor.plan.scene(template).slots.len(), DEFAULT_COUNT);
        assert_eq!(editor.plan.photo_index(7), Some(0));
    }
    editor.plan.design = Some(design::Design::for_count(6));
    editor.plan.choose_template(Template::Custom);
    editor.add(vec![paths[1].clone()], Some(5));
    assert_eq!(editor.plan.photo_index(0), Some(0));
    assert_eq!(editor.plan.photo_index(5), Some(1));
    editor.select_one(0);
    press(&mut editor, &ctx, egui::Key::Delete, Modifiers::NONE);
    assert_eq!(editor.plan.photo_index(0), None);
    assert_eq!(editor.plan.photo_index(5), Some(0));
    editor.add(vec![paths[0].clone()], None);
    assert_eq!(editor.plan.photo_index(0), Some(0));
    assert_eq!(editor.plan.photo_index(5), Some(1));

    let mut plan = Plan::default();
    plan.set_wall(true);
    plan.design = Some(design::Design::for_count(WALL_LIMIT));
    plan.choose_template(Template::Custom);
    assert!(plan.add_at(vec!["start.png".into()], Some(WALL_LIMIT - 1)));
    assert!(project::valid(&plan));
    assert!(plan.add((1..WALL_LIMIT).map(|i| format!("{i}.png").into()).collect()));
    assert!(plan.empty_frames.is_empty() && plan.frames_match());
    assert_eq!(plan.photos.last().unwrap().path, PathBuf::from("start.png"));
    assert!(!plan.add(vec!["extra.png".into()]));
    assert!(project::valid(&plan));
    plan.empty_frames.push(0);
    assert!(!project::valid(&plan));
}

#[test]
fn native_drops_fill_the_target_then_wrap_without_overwriting_and_undo_as_one() {
    let root = tempfile::tempdir().unwrap();
    let paths = samples(root.path());
    let third = root.path().join("third.PNG");
    std::fs::copy(&paths[0], &third).unwrap();
    let log = root.path().join("staple.log");
    std::fs::write(&log, "log").unwrap();
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, vec![]);
    editor.plan.long_edge = 1200;
    editor.baseline = editor.plan.clone();
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let center = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.size() == vec2(739., 507.) => Some(r.rect.center()),
            _ => None,
        })
        .expect("collage canvas");
    let drop_files = |editor: &mut Editor, point, paths: Vec<PathBuf>, locked| {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 790.))),
            events: vec![Event::PointerMoved(Pos2::ZERO)],
            dropped_files: paths
                .into_iter()
                .map(|path| egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        // During a native drag the last egui pointer event may be stale.
        editor.drop_point = Some(point);
        let _ = ctx.run(raw, |ctx| {
            editor.show(ctx, locked, false);
        });
        editor.drop_point = None;
    };
    let bottom_right = center + vec2(158., 158.);
    drop_files(&mut editor, center, paths.clone(), true);
    drop_files(&mut editor, Pos2::ZERO, paths.clone(), false);
    drop_files(&mut editor, center, vec![log.clone()], false);
    assert!(editor.plan.photos.is_empty() && !editor.changed());
    drop_files(&mut editor, bottom_right, vec![paths[0].clone()], false);
    assert_eq!(editor.plan.photo_index(8), Some(0));
    assert_eq!(editor.plan.frame_count(), 9);
    let first = editor.plan.clone();
    drop_files(
        &mut editor,
        bottom_right,
        vec![third.clone(), paths[1].clone()],
        false,
    );
    assert_eq!(editor.plan.photos.len(), 3);
    assert_eq!(
        editor.plan.photos[editor.plan.photo_index(8).unwrap()].path,
        paths[0]
    );
    assert!(editor.step_history(false) && editor.plan == first);
    drop_files(
        &mut editor,
        center + vec2(0., 158.),
        vec![log, paths[1].clone(), third.clone()],
        false,
    );
    wait_editor(&mut editor);
    assert!(editor.ready());
    assert_eq!(editor.plan.photos[0].path, third);
    assert_eq!(editor.plan.photos[1].path, paths[1]);
    assert_eq!(editor.plan.photos[2].path, paths[0]);
    assert_eq!(editor.plan.photo_index(7), Some(1));
    assert_eq!(editor.plan.photo_index(8), Some(2));
    assert!(editor.step_history(false) && editor.plan == first);
    assert!(editor.step_history(true));
    let plan = editor.plan.clone();
    let rendered = plan.render().unwrap();
    assert_eq!(rendered[(600, 1000)].0, [23, 80, 217, 255]);
    assert_eq!(rendered[(1000, 1000)].0, [245, 34, 15, 255]);
    assert_eq!(&rendered[(600, 600)].0[..3], &plan.background);
    let project = root.path().join("partly-filled.seyir");
    project::save(project.clone(), plan.clone(), false, None).unwrap();
    let opened = project::open(project).unwrap();
    assert_eq!(opened.plan.empty_frames, plan.empty_frames);
    assert!(opened.plan.render().unwrap() == rendered);
    drop_files(&mut editor, bottom_right, vec![paths[1].clone()], false);
    assert_eq!(editor.plan.photos[2].path, paths[1]);
    assert_eq!(editor.plan.empty_frames, plan.empty_frames);
    assert!(editor.step_history(false) && editor.plan == plan);
    edit_gesture(&mut editor, &ctx, bottom_right, center, Modifiers::NONE);
    assert_eq!(editor.plan.photo_index(8), None);
    assert_eq!(editor.plan.photo_index(4), Some(1));
    assert_eq!(editor.plan.photos[1].path, paths[0]);
}

// Exercise the actual cascading menu, including hovering between levels.
fn collage_command(ctx: &egui::Context, v: &mut Viewer, commands: &[&str]) -> FullOutput {
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 700.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Menu");
                    egui::Popup::menu(&anchor)
                        .open(true)
                        .show(|ui| v.collage_menu(ui));
                });
            },
        )
    };
    frame(vec![Event::PointerMoved(Pos2::ZERO)]);
    let mut out = frame(vec![]);
    for key in std::iter::once(&"Collage").chain(commands) {
        let pos = label(&out, key);
        frame(vec![Event::PointerMoved(pos)]);
        for _ in 0..4 {
            out = frame(vec![]);
        }
    }
    if let Some(key) = commands.last() {
        let pos = label(&out, key);
        frame(vec![button(pos, true)]);
        frame(vec![button(pos, false)]);
    }
    egui::Popup::close_all(ctx);
    out
}

#[test]
fn create_collage_lets_me_choose_a_layout_before_adding_photos() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let frame = |v: &mut Viewer, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 790.))),
                events,
                ..Default::default()
            },
            |ctx| v.show_collage(ctx),
        )
    };
    collage_command(&ctx, &mut v, &[CREATE]);
    assert!(v.picker.is_none());
    let editor = v.collage.as_mut().unwrap();
    assert!(editor.plan.photos.is_empty() && !editor.changed());
    assert_eq!(editor.plan.scene(Template::Grid).slots.len(), DEFAULT_COUNT);
    for _ in 0..3 {
        editor_frame(editor, &ctx, vec![]);
    }
    press(editor, &ctx, egui::Key::ArrowRight, Modifiers::NONE);
    let template = editor.plan.template;
    assert_ne!(template, Template::Grid);
    assert!(v.picker.is_none());

    // Replace the deferred native dialog before it is polled.
    for selection in [None, Some(samples(root.path()))] {
        let add = label(&frame(&mut v, vec![]), "Add photos…");
        frame(&mut v, vec![Event::PointerMoved(add), button(add, true)]);
        frame(&mut v, vec![button(add, false)]);
        let picker = v.picker.as_mut().expect("Add photos opens the picker");
        assert!(matches!(picker.kind, PickKind::CollagePhotos(None)));
        let count = selection.as_ref().map_or(0, Vec::len);
        picker.file = Box::pin(std::future::ready(selection));
        v.poll_picker(&ctx);
        let editor = v.collage.as_mut().unwrap();
        assert_eq!(editor.plan.template, template);
        assert_eq!(editor.plan.photos.len(), count);
    }
    let editor = v.collage.as_mut().unwrap();
    wait_editor(editor);
    assert!(editor.ready());
}

#[test]
fn collage_menu_distinguishes_all_visible_picks_from_checked_photos_and_wall() {
    let root = tempfile::tempdir().unwrap();
    let mut paths = samples(root.path());
    let third = root.path().join("third.png");
    std::fs::copy(&paths[0], &third).unwrap();
    paths.push(third);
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
    v.browse.scope.all_picks = true;
    v.browse.panel_selection.indices.extend([2, 0]);
    v.update_pick_state();
    let checked = vec![paths[0].clone(), paths[2].clone()];
    for (command, expected) in [
        (CREATE, &Vec::new()),
        ("Create from Selection…", &checked),
        (WALL, &checked),
        ("Create from Picks…", &paths),
    ] {
        collage_command(&ctx, &mut v, &[command]);
        let editor = v.collage.take().expect(command);
        assert_eq!(
            editor
                .plan
                .photos
                .iter()
                .map(|photo| photo.path.clone())
                .collect::<Vec<_>>(),
            *expected
        );
        assert_eq!(editor.plan.wall, command == WALL);
        assert!(!editor.changed());
        assert!(v.picker.is_none());
    }
    v.browse.scope.all_picks = false;
    v.browse.scope.selection = Some(Arc::new(paths.clone()));
    assert_eq!(v.collage_selection(), paths);
}

#[test]
fn collage_menu_history_remembers_successful_projects_and_respects_privacy() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let store = root.path().join("recent-projects");
    v.recent_projects = crate::viewer::recents::Recents::at(store.clone());
    let path = root.path().join("first.seyir");
    let private = root.path().join("private.seyir");
    let finish = |v: &mut Viewer| {
        wait_editor(v.collage.as_mut().unwrap());
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 700.))),
                ..Default::default()
            },
            |ctx| v.show_collage(ctx),
        );
        v.collage.take().unwrap()
    };
    v.collage_from(&ctx, samples(root.path()));
    let editor = v.collage.as_mut().unwrap();
    wait_editor(editor);
    editor.save_project(&ctx, path.clone());
    assert!(!finish(&mut v).changed());
    v.recent_projects = crate::viewer::recents::Recents::at(store.clone());
    assert_eq!(v.recent_projects.paths(), std::slice::from_ref(&path));
    std::fs::copy(&path, &private).unwrap();
    v.browse.private = true;
    v.open_project(&ctx, private.clone());
    assert!(finish(&mut v).ready());
    assert!(label_bounds(&collage_command(&ctx, &mut v, &[]), "Recent Projects").is_none());
    v.browse.private = false;
    assert_eq!(v.recent_projects.paths(), std::slice::from_ref(&path));
    v.open_project(&ctx, private.clone());
    assert!(finish(&mut v).ready());
    assert_eq!(v.recent_projects.paths(), [private.clone(), path.clone()]);
    collage_command(&ctx, &mut v, &["Recent Projects", "first.seyir"]);
    assert_eq!(finish(&mut v).document.unwrap().path, path);
    assert_eq!(v.recent_projects.paths().first(), Some(&path));
    collage_command(&ctx, &mut v, &["Recent Projects", "Clear Recent Projects"]);
    assert!(
        crate::viewer::recents::Recents::at(store)
            .paths()
            .is_empty()
    );
    assert!(path.exists() && private.exists());
}

#[test]
fn project_picker_and_drop_keep_editable_state_separate_from_export() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let paths = samples(root.path());
    v.collage_from(&ctx, paths);
    let editor = v.collage.as_mut().unwrap();
    editor.plan.template = Template::Filmstrip;
    editor.plan.long_edge = 1200;
    wait_editor(editor);
    editor_frame(editor, &ctx, vec![]);
    let out = editor_frame(editor, &ctx, vec![]);
    assert!(label_bounds(&out, SAVE_PROJECT).is_some());
    let path = root.path().join("draft");
    v.picker = Some(Picker {
        kind: PickKind::CollageProject,
        file: Box::pin(std::future::ready(Some(vec![path.clone()]))),
    });
    v.poll_picker(&ctx);
    let editor = v.collage.as_mut().unwrap();
    wait_editor(editor);
    let path = path.with_extension("seyir");
    assert!(path.is_file() && !editor.changed());
    v.finish_preview_exit(&ctx, false);
    v.open_input(&ctx, vec![path.clone()]);
    let editor = v.collage.as_mut().unwrap();
    wait_editor(editor);
    assert!(editor.ready() && !editor.changed());
    assert_eq!(editor.plan.template, Template::Filmstrip);
    editor.plan.template = Template::Mosaic;
    editor.save(&ctx, root.path().join("export.png"));
    wait_editor(editor);
    assert!(editor.changed());
    assert!(root.path().join("export.png").exists());
    v.open_project(&ctx, path.clone());
    assert!(v.confirming_preview());
    v.preview_exit = Some(PreviewExit::Exporting { quit: false });
    v.picker = Some(Picker {
        kind: PickKind::CollageProject,
        file: Box::pin(std::future::ready(None)),
    });
    v.poll_picker(&ctx);
    assert!(v.preview_exit.is_none());
    let editor = v.collage.as_mut().unwrap();
    assert!(editor.changed());
    assert_eq!(editor.plan.template, Template::Mosaic);
    editor.save_project(&ctx, path.clone());
    wait_editor(editor);
    assert!(!editor.changed());
    assert_eq!(project::open(path).unwrap().plan.template, Template::Mosaic);
}

#[test]
fn drag_to_merge_then_split_and_undo_the_custom_layout() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let paths = (0..9)
        .map(|i| {
            let path = dir.path().join(format!("grid-{i}.png"));
            RgbaImage::new(16, 16).save(&path).unwrap();
            path
        })
        .collect();
    let mut editor = Editor::new(&ctx, paths);
    wait_editor(&mut editor);
    editor.plan.template = Template::Custom;
    editor.designer.editing = true;
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let out = editor_frame(&mut editor, &ctx, vec![]);
    edit_gesture(
        &mut editor,
        &ctx,
        label(&out, "1"),
        label(&out, "5"),
        Modifiers::NONE,
    );
    let merge = label(&out, "Merge");
    edit_gesture(&mut editor, &ctx, merge, merge, Modifiers::NONE);
    assert_eq!(editor.plan.scene(Template::Custom).slots.len(), 6);
    assert!(!editor.ready());
    assert_eq!(editor.plan.photos.len(), 9);
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let group = label(&out, "1");
    edit_gesture(&mut editor, &ctx, group, group, Modifiers::NONE);
    let split = label(&out, "Split");
    edit_gesture(&mut editor, &ctx, split, split, Modifiers::NONE);
    assert!(editor.ready());
    press(&mut editor, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert!(!editor.ready());
    press(&mut editor, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert!(editor.ready());
}

#[test]
fn captions_follow_photos_and_reopen_with_identical_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, samples(dir.path()));
    editor.plan.template = Template::Clothesline;
    editor.plan.long_edge = 1200;
    wait_editor(&mut editor);
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let out = press(&mut editor, &ctx, egui::Key::A, Modifiers::COMMAND);
    let button = label(&out, "Frame text");
    edit_gesture(&mut editor, &ctx, button, button, Modifiers::NONE);
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let field = label(&out, "Caption or slogan");
    edit_gesture(&mut editor, &ctx, field, field, Modifiers::NONE);
    editor_frame(&mut editor, &ctx, vec![Event::Text("A & B".into())]);
    assert!(editor.plan.photos.iter().all(|p| p.text.words == "A & B"));
    assert!(editor.step_history(false));
    assert!(editor.plan.photos.iter().all(|p| !p.text.visible()));
    assert!(editor.step_history(true));
    editor.plan.photos[1].text.words = "Second".into();
    editor.plan.photos.swap(0, 1);
    assert_eq!(editor.plan.photos[0].text.words, "Second");
    editor.sync();
    wait_editor(&mut editor);
    assert_eq!(editor.preview.as_ref().unwrap().lettering.len(), 2);
    let saved = dir.path().join("Captions.seyir");
    let before = editor.plan.render().unwrap();
    project::save(saved.clone(), editor.plan.clone(), false, None).unwrap();
    let reopened = project::open(saved).unwrap();
    assert_eq!(reopened.plan.photos[0].text.words, "Second");
    assert_eq!(reopened.plan.render().unwrap().as_raw(), before.as_raw());
}

#[test]
fn caption_gestures_on_tilted_prints_preserve_photos_and_undo_once_per_drag() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let paths = samples(dir.path());
    let mut editor = Editor::new(&ctx, paths.clone());
    editor.plan.template = Template::Clothesline;
    editor.plan.long_edge = 1200;
    editor.plan.photos[1].text.words = "Summer".into();
    editor.sync();
    wait_editor(&mut editor);
    let request = Request::from(&editor.plan);
    let texture = editor
        .preview
        .as_ref()
        .unwrap()
        .lettering
        .values()
        .next()
        .unwrap()
        .0
        .id();
    let caption = |out: &FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) if m.texture_id == texture => Some(m.calc_bounds()),
                _ => None,
            })
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap()
    };
    let handle = |out: &FullOutput, radius: f32| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Circle(c) if (c.radius - radius).abs() < 0.01 => Some(c.center),
                _ => None,
            })
            .expect("visible caption handle")
    };
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let before = editor.plan.clone();
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let start = caption(&out).center();
    // Start on an unselected caption with the sidebar closed, then make
    // several moves before release. The pointer crosses the tilted photo.
    let to = start + vec2(12., -50.);
    editor_frame(
        &mut editor,
        &ctx,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    for step in 1..=4 {
        editor_frame(
            &mut editor,
            &ctx,
            vec![Event::PointerMoved(start.lerp(to, step as f32 / 4.))],
        );
    }
    editor_frame(&mut editor, &ctx, vec![button(to, false)]);
    let moved = editor.plan.clone();
    let out = editor_frame(&mut editor, &ctx, vec![]);
    assert_eq!(editor.selected, 1);
    assert!(editor.text_open);
    assert!(
        caption(&out).center().distance(to) < 0.2,
        "{:?} {to:?}",
        caption(&out)
    );
    assert!(editor.plan.photos[0] == before.photos[0]);
    let corner = handle(&out, 4.1);
    edit_gesture(
        &mut editor,
        &ctx,
        corner,
        corner.lerp(to, 0.48),
        Modifiers::NONE,
    );
    let smaller = editor.plan.clone();
    assert!(smaller.photos[1].text.size < moved.photos[1].text.size);
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let pivot = caption(&out).center();
    let knob = handle(&out, 8.6);
    let turn = pivot + egui::emath::Rot2::from_angle(35_f32.to_radians()) * (knob - pivot);
    edit_gesture(&mut editor, &ctx, knob, turn, Modifiers::NONE);
    assert_eq!(editor.plan.photos[1].text.angle, 35);
    let rotated = editor.plan.clone();
    assert!(request == Request::from(&editor.plan));
    assert!(!editor.busy());
    for expected in [&smaller, &moved, &before] {
        press(&mut editor, &ctx, egui::Key::Z, Modifiers::COMMAND);
        assert!(editor.plan == *expected);
    }
    for expected in [&moved, &smaller, &rotated] {
        press(&mut editor, &ctx, egui::Key::Y, Modifiers::CTRL);
        assert!(editor.plan == *expected);
    }
    let file = dir.path().join("dragged.seyir");
    project::save(file.clone(), rotated.clone(), false, None).unwrap();
    let reopened = project::open(file).unwrap();
    assert!(reopened.plan.photos[1].text == rotated.photos[1].text);
    let output = rotated.render().unwrap();
    assert_eq!(reopened.plan.render().unwrap().as_raw(), output.as_raw());
    let out = editor_frame(&mut editor, &ctx, vec![]);
    let center = caption(&out).center();
    edit_gesture(
        &mut editor,
        &ctx,
        center,
        center - vec2(380., 250.),
        Modifiers::NONE,
    );
    assert_eq!(editor.plan.photos[1].path, paths[1]);
    assert!(editor.plan.photos[0] == before.photos[0]);
}

#[test]
fn fridge_magnets_round_trip_and_render_on_a_tinted_door() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = Plan {
        template: Template::Magnets,
        long_edge: 1200,
        ..Default::default()
    };
    plan.add(samples(dir.path()));
    plan.photos[1].text.words = "Kitchen".into();
    let scene = plan.scene(plan.template);
    assert_eq!(scene.foreground.len(), 10);
    assert_eq!(scene.slots.len(), 2);
    let saved = dir.path().join("Fridge.seyir");
    project::save(saved.clone(), plan.clone(), false, None).unwrap();
    let reopened = project::open(saved).unwrap();
    assert_eq!(reopened.plan.template, Template::Magnets);
    assert_eq!(reopened.plan.render().unwrap(), plan.render().unwrap());
}

#[test]
fn arrows_nudge_only_active_captions_and_undo_restores_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, samples(dir.path()));
    editor.plan.template = Template::Magnets;
    editor.plan.photos[0].text.words = "Caption".into();
    editor.text_open = true;
    editor.sync();
    wait_editor(&mut editor);
    for _ in 0..3 {
        editor_frame(&mut editor, &ctx, vec![]);
    }
    let before = editor.plan.clone();
    press(&mut editor, &ctx, egui::Key::ArrowRight, Modifiers::SHIFT);
    assert_eq!(editor.plan.template, Template::Magnets);
    assert!(editor.plan.photos[0].text != before.photos[0].text);
    assert!(editor.step_history(false));
    assert!(editor.plan == before);
}

#[test]
fn reuse_design_keeps_styles_and_stamp_inside_the_portable_project() {
    let ctx = egui::Context::default();
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    let paths = samples(old.path());
    let mut e = Editor::new(&ctx, paths.clone());
    e.plan.long_edge = 1200;
    e.plan.title = "Trip".into();
    e.plan.photos[0].style =
        serde_json::from_str(r#"{"shadow":70,"border":6,"rgb":[38,199,47]}"#).unwrap();
    let logo = RgbaImage::from_pixel(48, 22, Rgba([12, 76, 242, 190]));
    e.plan.stamp = Some(super::super::stickers::Stamp::new(&logo));
    let first = e.plan.clone();
    let next = samples(new.path());
    e.duplicate_design(vec![next[0].clone()]);
    assert!(e.plan == first);
    e.duplicate_design(next.clone());
    assert_eq!(e.plan.photos[1].path, next[1]);
    assert_eq!(e.plan.title, first.title);
    assert!(e.plan.photos[0].style == first.photos[0].style);
    assert!(e.step_history(false));
    assert!(e.plan == first);
    assert!(e.step_history(true));
    e.select_one(0);
    e.replace_photo(paths[0].clone());
    assert_eq!(e.plan.photos[0].path, paths[0]);
    assert!(e.plan.photos[0].style == first.photos[0].style);
    let rendered = e.plan.render().unwrap();
    assert!(rendered.pixels().any(|p| p.0 == [38, 199, 47, 255]));
    let path = old.path().join("trip.seyir");
    project::save(path.clone(), e.plan.clone(), false, None).unwrap();
    let loaded = project::open(path).unwrap();
    assert!(loaded.plan.stamp == first.stamp);
    assert_eq!(rendered, loaded.plan.render().unwrap());
}

struct BrowserTest {
    v: Viewer,
    ctx: egui::Context,
    width: f32,
    paths: Vec<PathBuf>,
    root: tempfile::TempDir,
}

impl BrowserTest {
    fn new(width: f32) -> Self {
        let root = tempfile::tempdir().unwrap();
        let paths = samples(root.path());
        std::fs::write(root.path().join("not-an-image.log"), b"test").unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.browse.private = true;
        v.folder = Some(root.path().into());
        v.entries = crate::work::folder(root.path()).unwrap();
        v.browser = true;
        v.file = Some(paths[1].clone());
        v.browse.picks = Arc::new([paths[0].clone()].into());
        Self {
            v,
            ctx,
            paths,
            width,
            root,
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 790.))),
                modifiers,
                events,
                ..Default::default()
            },
            |ctx| {
                if self.v.collage.is_some() {
                    self.v.show_collage(ctx);
                } else if self.v.tools.grid.is_some() {
                    self.v.grid_frame(ctx);
                } else if self.v.picture.is_some() {
                    egui::CentralPanel::default().show(ctx, |ui| self.v.image_stage(ui, false));
                } else {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(340.);
                        self.v.browser_panel(ui, true);
                    });
                }
            },
        )
    }
    fn stable(&mut self) -> FullOutput {
        for _ in 0..3 {
            self.frame(vec![]);
        }
        self.frame(vec![])
    }
    fn click(&mut self, pos: Pos2, button: egui::PointerButton, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                pressed,
                button,
                modifiers,
            }]);
        }
    }
    fn tap(&mut self, pos: Pos2) {
        self.click(pos, egui::PointerButton::Primary, Modifiers::NONE);
    }
    fn menu(&mut self, pos: Pos2) {
        self.click(pos, egui::PointerButton::Secondary, Modifiers::NONE);
        let out = self.stable();
        let command = out
            .shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Text(t)
                    if t.galley.text() == "Add to Collage" && (t.pos.y - pos.y).abs() < 64. =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Add to Collage in the row menu");
        self.tap(command);
    }
    fn check_viewer(&self) {
        assert_eq!(self.v.file.as_ref(), Some(&self.paths[1]));
        assert_eq!(self.v.folder.as_deref(), Some(self.root.path()));
        assert!(self.v.picker.is_none());
        assert_eq!(self.v.browse.picks.len(), 1);
        assert!(self.v.browse.picks.contains(&self.paths[0]));
    }
}
#[test]
fn image_menu_adds_only_the_viewed_file_even_with_multiple_browser_rows_selected() {
    let mut b = BrowserTest::new(1320.);
    let image = image::open(&b.paths[1]).unwrap().to_rgba8();
    b.v.accept_paste(&b.ctx, image);
    b.v.file = Some(b.paths[1].clone());
    b.v.browse.panel_selection.indices.extend([0, 1]);
    b.stable();
    b.click(
        egui::pos2(650., 390.),
        egui::PointerButton::Secondary,
        Modifiers::NONE,
    );
    let out = b.stable();
    for name in [
        "Pick",
        "Compare Side by Side",
        "Show Image Properties",
        "Copy Image",
    ] {
        label(&out, name);
    }
    for name in [
        "Manage Images",
        "Picks",
        "Collage",
        "Rename…",
        "Unpick",
        "Undo",
        "Redo",
    ] {
        assert!(label_bounds(&out, name).is_none(), "{name}");
    }
    b.tap(label(&out, "Add to Collage"));
    let editor =
        b.v.collage
            .as_mut()
            .expect("image menu opens collage editor");
    wait_editor(editor);
    assert!(editor.browser.open);
    assert_eq!(editor.plan.frame_count(), DEFAULT_COUNT);
    assert_eq!(editor.plan.photos.len(), 1);
    assert_eq!(editor.plan.photo_index(0), Some(0));
    assert_eq!(editor.plan.photos[0].path, b.paths[1]);
    assert!(editor.step_history(false));
    assert!(editor.plan.photos.is_empty());
    assert!(!editor.step_history(false));
    assert_eq!(b.v.browse.panel_selection.indices.len(), 2);
    b.check_viewer();
}

#[test]
fn image_menu_keeps_current_pixels_for_clipboard_edits_and_rotation() {
    for (file, edited, angle) in [
        (false, false, 0.),
        (true, true, 0.),
        (true, false, 90.),
        (true, true, 90.),
    ] {
        let mut b = BrowserTest::new(1320.);
        let original = image::open(&b.paths[1]).unwrap().to_rgba8();
        b.v.accept_paste(&b.ctx, original.clone());
        if file {
            b.v.file = Some(b.paths[1].clone());
        }
        let mut expected = original.clone();
        if edited {
            expected.put_pixel(0, 0, Rgba([4, 5, 6, 123]));
            let (image, _) = b.v.picture.as_mut().unwrap();
            *image = Arc::new(crate::decode::Decoded {
                pixels: expected.clone(),
                format: "PNG".into(),
            });
        }
        b.v.canvas.angle = angle;
        if angle != 0. {
            expected = image::imageops::rotate90(&expected);
        }
        b.v.add_current_to_collage(&b.ctx);
        let editor = b.v.collage.as_mut().unwrap();
        wait_editor(editor);
        assert!(editor.browser.open);
        assert_eq!(editor.plan.photos.len(), 1);
        let path = editor.plan.photos[0].path.clone();
        assert_ne!(path, b.paths[1]);
        assert!(editor.step_history(false));
        assert!(editor.plan.photos.is_empty());
        assert!(editor.step_history(true));
        assert_eq!(image::open(&path).unwrap().to_rgba8(), expected);
        let project = b.root.path().join("snapshot.seyir");
        project::save(project.clone(), editor.plan.clone(), false, None).unwrap();
        b.v.collage = None;
        assert!(!path.exists());
        let reopened = project::open(project).unwrap();
        assert_eq!(
            image::open(&reopened.plan.photos[0].path)
                .unwrap()
                .to_rgba8(),
            expected
        );
        assert_eq!(image::open(&b.paths[1]).unwrap().to_rgba8(), original);
        assert_eq!(b.v.canvas.angle, angle);
        assert_eq!(b.v.file.is_some(), file);
        assert_eq!(b.v.has_pixel_edits(), edited);
    }
}

#[test]
fn browser_drag_to_frame_wraps_selection_and_undoes_once() {
    for width in [860., 1320.] {
        let mut b = BrowserTest::new(width);
        if width < 1000. {
            b.ctx.set_visuals(egui::Visuals::light());
        }
        b.v.collage_from(&b.ctx, vec![]);
        let out = b.stable();
        assert!(label_bounds(&out, "not-an-image.log").is_none());
        let from = label(&out, "test-1.png");
        let other = label(&out, "test-0.png");
        let center = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.height() == 507. && r.rect.width() > 400. => {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .expect("canvas");
        b.tap(from);
        b.tap(other);
        let start = |b: &mut BrowserTest, to| {
            b.frame(vec![Event::PointerMoved(from), button(from, true)]);
            b.frame(vec![Event::PointerMoved(to)]);
            assert_eq!(
                b.v.collage.as_ref().unwrap().browser.drag.as_deref(),
                Some(b.paths.as_slice())
            );
        };
        start(&mut b, Pos2::ZERO);
        b.frame(vec![button(Pos2::ZERO, false)]);
        assert!(b.v.collage.as_ref().unwrap().plan.photos.is_empty());
        let last = center + vec2(157., 157.);
        start(&mut b, last);
        b.frame(vec![button(last, false)]);
        let editor = b.v.collage.as_mut().unwrap();
        assert!(editor.browser.drag.is_none());
        assert_eq!(editor.plan.frame_count(), 9);
        assert_eq!(
            editor.plan.photos[editor.plan.photo_index(8).unwrap()].path,
            b.paths[0]
        );
        assert_eq!(
            editor.plan.photos[editor.plan.photo_index(0).unwrap()].path,
            b.paths[1]
        );
        assert!(editor.step_history(false));
        assert!(editor.plan.photos.is_empty());
        assert!(!editor.step_history(false));
        assert!(editor.step_history(true));
        b.check_viewer();
    }
}

#[test]
fn browser_context_menu_adds_only_the_target_or_the_selected_rows() {
    let mut b = BrowserTest::new(1320.);
    let out = b.stable();
    for name in ["test-1.png", "test-0.png"] {
        b.click(
            label(&out, name),
            egui::PointerButton::Primary,
            Modifiers::COMMAND,
        );
    }
    assert_eq!(b.v.browse.panel_selection.indices.len(), 2);
    b.menu(label(&out, "test-0.png"));
    let editor =
        b.v.collage
            .as_mut()
            .expect("collage opened from folder browser");
    assert_eq!(editor.plan.photos.len(), 2);
    assert_eq!(editor.plan.photos[0].path, b.paths[0]);
    assert!(editor.step_history(false));
    let out = b.stable();
    b.tap(label(&out, "test-1.png"));
    b.menu(label(&out, "test-0.png"));
    let editor = b.v.collage.as_ref().unwrap();
    assert_eq!(editor.plan.photos.len(), 1);
    assert_eq!(editor.plan.photos[0].path, b.paths[0]);
    assert_eq!(editor.plan.frame_count(), 9);
    let out = b.stable();
    b.tap(label(&out, "test-1.png"));
    b.menu(label(&out, "test-1.png"));
    let editor = b.v.collage.as_mut().unwrap();
    assert_eq!(editor.plan.photos.len(), 2);
    assert_eq!(editor.plan.photo_index(1), Some(1));
    assert!(editor.step_history(false));
    assert_eq!(editor.plan.photos.len(), 1);
    b.check_viewer();
}

#[test]
fn collage_browser_visits_more_folders_and_picks_without_changing_the_viewer() {
    let mut b = BrowserTest::new(1320.);
    let folder = b.root.path().join("Another folder");
    std::fs::create_dir(&folder).unwrap();
    let other = folder.join("another.png");
    std::fs::copy(&b.paths[0], &other).unwrap();
    b.v.entries = crate::work::folder(b.root.path()).unwrap();
    b.v.browser = false;
    b.v.collage_from(&b.ctx, vec![]);
    let out = b.stable();
    assert!(label_bounds(&out, "test-1.png").is_none());
    b.tap(label(&out, "Folder browser"));
    let out = b.stable();
    b.tap(label(&out, "test-1.png"));
    b.tap(label(&out, "Another folder"));
    let wait = |b: &mut BrowserTest, name: &str| {
        let start = Instant::now();
        loop {
            let out = b.frame(vec![]);
            if label_bounds(&out, name).is_some() {
                return out;
            }
            assert!(start.elapsed() < Duration::from_secs(4), "missing {name}");
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    let out = wait(&mut b, "another.png");
    b.tap(label(&out, "another.png"));
    let out = b.stable();
    b.tap(label(&out, "Add to Collage"));
    let plan = &b.v.collage.as_ref().unwrap().plan;
    assert_eq!(plan.photos.len(), 1);
    assert_eq!(plan.photos[0].path, other);
    let out = b.stable();
    b.tap(label(&out, "Picks"));
    let out = wait(&mut b, "test-0.png");
    assert!(label_bounds(&out, "test-1.png").is_none());
    b.menu(label(&out, "test-0.png"));
    let out = b.stable();
    b.tap(label(&out, "Browse"));
    wait(&mut b, "another.png");
    let editor = b.v.collage.as_mut().unwrap();
    assert_eq!(editor.plan.photos.len(), 2);
    assert_eq!(editor.plan.photos[1].path, b.paths[0]);
    wait_editor(editor);
    assert!(editor.ready());
    assert!(editor.step_history(false));
    assert_eq!(editor.plan.photos.len(), 1);
    b.check_viewer();
}

#[test]
fn collage_browser_single_drop_replaces_and_group_skips_occupied_frames() {
    let mut b = BrowserTest::new(1320.);
    b.v.collage_from(&b.ctx, vec![]);
    let third = b.root.path().join("third.png");
    std::fs::copy(&b.paths[0], &third).unwrap();
    let editor = b.v.collage.as_mut().unwrap();
    editor.add(vec![third.clone()], Some(4));
    let out = b.stable();
    let center = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.height() == 507. && r.rect.width() > 400. => {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap();
    let from = label(&out, "test-0.png");
    let drag = |b: &mut BrowserTest| {
        b.frame(vec![Event::PointerMoved(from), button(from, true)]);
        b.frame(vec![Event::PointerMoved(center)]);
    };
    drag(&mut b);
    b.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    b.frame(vec![button(center, false)]);
    assert_eq!(b.v.collage.as_ref().unwrap().plan.photos[0].path, third);
    drag(&mut b);
    b.frame(vec![button(center, false)]);
    let editor = b.v.collage.as_mut().unwrap();
    assert_eq!(editor.plan.photos.len(), 1);
    assert_eq!(editor.plan.photos[0].path, b.paths[0]);
    assert!(editor.step_history(false));
    b.tap(from);
    b.click(
        label(&out, "test-1.png"),
        egui::PointerButton::Primary,
        Modifiers::SHIFT,
    );
    drag(&mut b);
    b.frame(vec![button(center, false)]);
    let editor = b.v.collage.as_ref().unwrap();
    assert_eq!(editor.plan.photos.len(), 3);
    assert_eq!(editor.plan.photo_index(4), Some(0));
    assert_eq!(editor.plan.photos[0].path, third);
    assert_eq!(editor.plan.photos[1].path, b.paths[0]);
    assert_eq!(editor.plan.photos[2].path, b.paths[1]);
    b.check_viewer();
}

#[test]
fn quick_grid_context_menu_adds_the_selection_in_grid_order() {
    let mut b = BrowserTest::new(1320.);
    b.v.toggle_grid();
    let out = b.stable();
    for name in ["test-1.png", "test-0.png"] {
        b.click(
            label(&out, name),
            egui::PointerButton::Primary,
            Modifiers::COMMAND,
        );
    }
    assert_eq!(b.v.tools.grid.as_ref().unwrap().selection.indices.len(), 2);
    b.menu(label(&out, "test-1.png"));
    let editor = b.v.collage.as_ref().unwrap();
    assert_eq!(editor.plan.photos.len(), 2);
    assert_eq!(editor.plan.photos[0].path, b.paths[0]);
    b.check_viewer();
}

#[test]
fn collage_folder_browser_fits_minimum_window_in_both_themes_and_all_languages() {
    use crate::i18n::Language;
    let mut b = BrowserTest::new(680.);
    b.v.collage_from(&b.ctx, vec![]);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
    for &language in Language::ALL {
        language.activate();
        crate::theme::install_ui_font(&b.ctx, false);
        for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
            b.ctx.set_visuals(visuals);
            let mut frame = || {
                b.ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| b.v.show_collage(ctx),
                )
            };
            frame();
            frame();
            let out = frame();
            for name in ["test-0.png", "test-1.png", tr("Save As…")] {
                let (bounds, clip) = label_bounds(&out, name)
                    .unwrap_or_else(|| panic!("missing {language:?} {name}"));
                assert!(
                    screen.contains_rect(bounds) && clip.expand(1.).contains_rect(bounds),
                    "{language:?} {name} {bounds:?} {clip:?}"
                );
            }
            let browser = label_bounds(&out, "test-0.png").unwrap().0;
            assert!(browser.left() > screen.center().x);
        }
    }
    Language::English.activate();
}

#[test]
fn custom_canvas_extremes_keep_frames_and_print_mats_on_the_page() {
    for n in [2, 3, 4, 7, 9, 10, 16, 49, LIMIT] {
        let mut p = Plan::default();
        p.add((0..n).map(|i| PathBuf::from(i.to_string())).collect());
        p.margin = 80;
        p.spacing = 42;
        p.title = "Summer".into();
        for dims in [
            [320, 320],
            [320, 960],
            [960, 320],
            [1981, 5911],
            [6000, 2000],
        ] {
            p.canvas = Some(dims);
            let bounds = Rect::from_min_size(Pos2::ZERO, p.size());
            for template in Template::ALL {
                let scene = p.scene(template);
                assert_eq!(scene.slots.len(), n);
                for &rect in scene.slots.iter().chain(scene.mats.iter().map(|(r, _)| r)) {
                    assert!(
                        rect.is_positive() && bounds.contains_rect(rect),
                        "{template:?} {n} {dims:?} {rect:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn collage_paper_uses_thumbnails_and_matches_shaped_exports_after_reopening() {
    use background::Background;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&ctx, samples(dir.path()));
    editor.plan.canvas = Some([480, 320]);
    editor.plan.template = Template::Heart;
    editor.plan.background = [0, 0, 0];
    editor.plan.backdrop = Background::Gradient([255, 255, 255]);
    wait_editor(&mut editor);
    let preview = editor.preview.as_ref().unwrap();
    assert_eq!(preview.colors.len(), 2);
    assert!(preview.colors.contains(&[245, 34, 15]));
    assert!(preview.colors.contains(&[23, 80, 217]));
    let id = editor.texture(0).unwrap().id();
    assert!(editor.backdrop_texture().is_some());
    let gradient = editor.plan.render().unwrap();
    assert!(gradient[(0, 0)][0] < 2 && gradient[(0, 319)][0] > 253);
    // Left of the heart at this height, inside the square cut-out.
    assert!(gradient[(99, 240)][0].abs_diff(gradient[(0, 240)][0]) <= 1);
    assert!(gradient[(99, 240)][0] > 175);
    editor.plan.backdrop = Background::Blur(1);
    wait_editor(&mut editor);
    assert_eq!(id, editor.texture(0).unwrap().id());
    let paper = editor.backdrop_texture().unwrap();
    assert!(paper.size().into_iter().all(|v| v <= 144));
    let blurred = editor.plan.render().unwrap();
    for pos in [(0, 0), (99, 240)] {
        assert!(blurred[pos][2] > 205 && blurred[pos][0] < 32 && blurred[pos][3] == 255);
    }
    let project = dir.path().join("Background.seyir");
    project::save(project.clone(), editor.plan.clone(), false, None).unwrap();
    let loaded = project::open(project).unwrap();
    assert!(loaded.plan.backdrop == Background::Blur(1));
    assert_eq!(blurred, loaded.plan.render().unwrap());
    let transparent = RgbaImage::new(1, 1);
    assert!(background::palette([&transparent].into_iter()).is_empty());
    assert!(
        editor
            .plan
            .paper()
            .unwrap()
            .texture(Some(&transparent))
            .unwrap()
            .pixels()
            .all(|p| p[3] == 255)
    );
}

#[test]
fn personal_design_restores_framing_without_photo_paths_captions_or_watermarks() {
    let dir = tempfile::tempdir().unwrap();
    let paths = samples(dir.path());
    let mut plan = Plan {
        template: Template::Custom,
        design: Some(design::Design::for_count(2)),
        canvas: Some([400, 320]),
        spacing: 23,
        margin: 60,
        corners: 28,
        title: "Private title".into(),
        backdrop: background::Background::Gradient([7, 8, 9]),
        ..Default::default()
    };
    plan.add(paths.clone());
    plan.photos[1].zoom = 2.5;
    plan.photos[1].focus = vec2(0.2, 0.7);
    plan.photos[1].text.words = "Private text".into();
    plan.photos[1].style =
        serde_json::from_str(r#"{"shadow":77,"border":3,"rgb":[8,72,10],"softness":83}"#).unwrap();
    let saved = presets::SavedDesign::capture(&plan, "Summer");
    assert!(saved.valid());
    let path = dir.path().join("designs.json");
    let mut library: extras::Library =
        serde_json::from_str(r#"{"favorites":[],"palettes":[["White",[1,2,3],10,20,30]]}"#)
            .unwrap();
    library.designs.push(saved);
    super::super::remember::write(&path, &library).unwrap();
    let json = std::fs::read_to_string(&path).unwrap();
    for forbidden in ["Private", "test-", "path", "stamp", "text"] {
        assert!(!json.contains(forbidden));
    }
    let library: extras::Library = super::super::remember::read(&path).unwrap();
    let design = &library.designs[0];
    let mut fresh = Plan::default();
    assert!(design.apply(&mut fresh));
    assert_eq!(fresh.frame_count(), 2);
    assert_eq!(fresh.empty_frames, [0, 1]);
    fresh.add(vec![paths[0].clone()]);
    let partial = dir.path().join("Partial.seyir");
    project::save(partial.clone(), fresh, false, None).unwrap();
    let mut reopened = project::open(partial).unwrap();
    let fresh = &mut reopened.plan;
    fresh.add_at(vec![paths[1].clone()], Some(1));
    assert!(fresh.vacant.is_empty() && fresh.frames_match());
    assert!(fresh.template == Template::Custom && fresh.design == plan.design);
    assert_eq!((fresh.spacing, fresh.margin, fresh.corners), (23, 60, 28));
    assert_eq!(fresh.photos[1].focus, plan.photos[1].focus);
    assert_eq!(fresh.photos[1].zoom, 2.5);
    assert!(fresh.photos[1].style == plan.photos[1].style);
    assert!(fresh.backdrop == plan.backdrop);
    fresh.photos[0].text.words = "New caption".into();
    assert!(design.apply(fresh));
    assert_eq!(fresh.photos[0].text.words, "New caption");
    fresh.add(vec!["third.png".into()]);
    let before = fresh.clone();
    assert!(!design.apply(fresh));
    assert!(*fresh == before);
}

#[test]
fn collage_finishing_controls_fit_narrow_sidebar_in_both_themes_and_all_languages() {
    use crate::i18n::Language;
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(&ctx, samples(dir.path()));
    editor.plan.photos[0].style =
        serde_json::from_str(r#"{"shadow":60,"border":1,"rgb":[5,7,1]}"#).unwrap();
    editor.extras = Default::default();
    wait_editor(&mut editor);
    for &lang in Language::ALL {
        lang.activate();
        theme::install_ui_font(&ctx, false);
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            ctx.set_visuals(visuals);
            for mode in [
                background::Background::Solid,
                background::Background::Gradient([0, 0, 0]),
                background::Background::Blur(0),
            ] {
                editor.plan.backdrop = mode;
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(212., 860.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            editor.personal_designs(ui);
                            editor.background_controls(ui);
                            editor.frame_controls(ui);
                        });
                    },
                );
                for key in [
                    "Saved designs",
                    "Background",
                    mode.label(),
                    "Shadow",
                    "Softness",
                    if matches!(mode, background::Background::Blur(_)) {
                        "Use selected photo"
                    } else {
                        "Photo colors"
                    },
                ] {
                    let (rect, clip) = label_bounds(&out, tr(key))
                        .unwrap_or_else(|| panic!("{lang:?} missing {key}"));
                    assert!(
                        clip.expand(1.).contains_rect(rect),
                        "{lang:?} {key} {rect:?} {clip:?}"
                    );
                }
            }
        }
    }
    Language::English.activate();
}

#[test]
fn rapid_photo_wall_changes_use_only_final_photos_filters_and_paper() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let pair = samples(dir.path());
    let mut paths = pair.clone();
    for i in 2..400 {
        let path = dir.path().join(format!("wall-{i}.png"));
        std::fs::copy(&pair[i % 2], &path).unwrap();
        paths.push(path);
    }
    let mut editor = Editor::new(&ctx, paths);
    editor.plan.title = "Summer".into();
    editor.plan.backdrop = background::Background::Blur(399);
    editor.sync();
    for count in [399, 195, 90, 49, 25, 9, 2] {
        editor.plan.photos.truncate(count);
        editor.plan.filter = (count % 2 == 1).then_some("35mm");
        editor.plan.backdrop = background::Background::Blur(count - 1);
        editor.sync();
    }
    wait_editor(&mut editor);
    let preview = editor.preview.as_ref().unwrap();
    assert!(preview.request == Request::from(&editor.plan));
    assert!(preview.caption.is_some() && preview.paper.is_some());
    assert!(preview.error.is_none());
    assert_eq!(preview.photos.len(), 2);
    assert_eq!(preview.colors.len(), 2);
    assert_eq!(
        preview.request.paper.as_ref().unwrap().photo.as_ref(),
        Some(&pair[1])
    );
    let paper = editor.plan.export_paper().unwrap().unwrap();
    assert_eq!(background::caption_ink(&paper), [255, 252, 244]);
    assert_eq!(background::ink(editor.plan.background), [34, 35, 45]);
}

#[test]
fn frame_shadow_softness_changes_the_falloff_and_legacy_projects_keep_their_style() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = Plan {
        canvas: Some([400, 320]),
        margin: 80,
        spacing: 42,
        corners: 30,
        ..Default::default()
    };
    plan.add(samples(dir.path()));
    let mut encoded = serde_json::to_value(&plan).unwrap();
    encoded.as_object_mut().unwrap().remove("backdrop");
    for photo in encoded["photos"].as_array_mut().unwrap() {
        let style = photo["style"].as_object_mut().unwrap();
        style.remove("softness");
        style.insert("shadow".into(), serde_json::json!(100));
    }
    let mut old: Plan = serde_json::from_value(encoded).unwrap();
    assert!(project::valid(&old));
    assert!(old.backdrop == background::Background::Solid);
    for (photo, source) in old.photos.iter_mut().zip(plan.photos) {
        photo.path = source.path;
    }
    let original = old.render().unwrap();
    let mut value = serde_json::to_value(old.photos[0].style).unwrap();
    assert_eq!(value["softness"], 50);
    value["softness"] = 100.into();
    old.photos[0].style = serde_json::from_value(value.clone()).unwrap();
    let soft = old.render().unwrap();
    assert_ne!(soft, original);
    value["softness"] = 101.into();
    old.photos[0].style = serde_json::from_value(value).unwrap();
    assert!(!project::valid(&old));
}
