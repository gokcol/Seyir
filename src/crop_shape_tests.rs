use super::*;
use crate::canvas::touch_events::{primary_touch, touch};
use crate::{i18n::Language, output};
use egui::{Event, PointerButton, TouchPhase};
use image::{Rgba, RgbaImage};

struct Dialog {
    ctx: egui::Context,
    input: crate::touch::TouchInput,
    editor: CropSelection,
    size: Vec2,
}
impl Dialog {
    fn new(size: Vec2) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Self {
            ctx,
            input: Default::default(),
            editor: CropSelection::new(0.),
            size,
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> (egui::FullOutput, Option<CropAction>) {
        let mut action = None;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        self.input.prepare(&self.ctx, &mut input);
        let out = self.ctx.run(input, |ctx| {
            theme::input_style(ctx, false);
            action = self
                .editor
                .show(ctx, egui::TextureId::Managed(999), [200, 120]);
        });
        (out, action)
    }
    fn click(&mut self, p: Pos2) -> Option<CropAction> {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![press(p, true)]);
        self.frame(vec![press(p, false)]).1
    }
    fn button(&mut self, name: &str) -> Option<CropAction> {
        let p = self.control(name);
        self.click(p)
    }
    fn control(&mut self, name: &str) -> Pos2 {
        self.frame(vec![]);
        let (out, _) = self.frame(vec![]);
        command_position(&out, tr(name)).unwrap_or_else(|| panic!("missing {name}"))
    }
    fn tap(&mut self, p: Pos2, drift: f32, raw: bool) -> Option<CropAction> {
        let events = |phase, at| {
            if raw {
                vec![touch(1, phase, at)]
            } else {
                primary_touch(phase, at)
            }
        };
        self.frame(events(TouchPhase::Start, p));
        let end = p + vec2(drift, 0.);
        if drift > 0. {
            self.frame(events(TouchPhase::Move, end));
        }
        self.frame(events(TouchPhase::End, end)).1
    }
    fn image(&mut self) -> Rect {
        self.frame(vec![]);
        self.frame(vec![])
            .0
            .shapes
            .into_iter()
            .find_map(|c| match c.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(999) => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .unwrap()
    }
    fn drag(&mut self, path: &[Pos2]) {
        self.frame(vec![Event::PointerMoved(path[0])]);
        self.frame(vec![press(path[0], true)]);
        for &p in &path[1..] {
            self.frame(vec![Event::PointerMoved(p)]);
        }
        self.frame(vec![press(*path.last().unwrap(), false)]);
    }
}

#[test]
fn transparency_hint_follows_crop_shapes_and_output_in_the_footer() {
    fn check(d: &mut Dialog, formats: Option<&str>) -> Pos2 {
        d.frame(vec![]);
        let out = d.frame(vec![]).0;
        let action = if d.editor.separate_crops() {
            "Save Crops…"
        } else {
            "Apply Crop"
        };
        let button = command_position(&out, tr(action)).unwrap();
        let mut hints = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("PNG") => Some(t),
            _ => None,
        });
        if let Some(formats) = formats {
            let hint = hints.next().expect("missing transparency hint");
            assert_eq!(
                hint.galley.text(),
                format!("{} · {formats}", tr("Transparency"))
            );
            let rect = hint.visual_bounding_rect();
            assert!(
                Rect::from_min_size(Pos2::ZERO, d.size).contains_rect(rect),
                "{rect:?} {button:?} {:?}",
                d.size
            );
            assert!(rect.x_range().contains(button.x));
            let gap = button.y - ActionButton::height(&d.ctx) / 2. - rect.bottom();
            assert!((-1.0..=10.).contains(&gap), "{rect:?} {button:?}");
        }
        assert!(hints.next().is_none());
        button
    }

    for (size, touch) in [(vec2(320., 420.), true), (vec2(980., 760.), false)] {
        let mut d = Dialog::new(size);
        d.ctx
            .data_mut(|data| data.insert_temp("touch-ui".into(), touch));
        let original = check(&mut d, None);
        d.button("Ellipse");
        assert_eq!(check(&mut d, Some("PNG / WebP")), original);
        for tool in ["Polygon", "Lasso"] {
            d.button(tool);
            check(&mut d, Some("PNG / WebP"));
        }
        d.button("Rectangle");
        check(&mut d, None);
    }

    let mut d = Dialog::new(vec2(980., 760.));
    d.button("Ellipse");
    let r = d.image().shrink(24.);
    d.drag(&[r.min, r.center()]);
    d.button("Add Crop");
    d.button("Rectangle");
    check(&mut d, Some("PNG / WebP"));
    d.button("Separate images");
    check(&mut d, Some("PNG"));
    d.button("Remove Crop");
    d.button("Rectangle");
    d.button("Add Crop");
    assert!(d.editor.multiple());
    check(&mut d, None);
}

#[cfg(target_os = "macos")]
#[test]
fn mac_display_quick_taps_and_drag_work_without_pressure_or_mouse_events() {
    use TouchPhase::*;
    let mut d = Dialog::new(vec2(980., 760.));
    let ellipse = d.control("Ellipse");
    let grid = d.control("Grid");
    // No hover or pressure reading. Two taps reached AppKit in a single frame.
    for (i, p) in [(1, ellipse), (2, grid)] {
        d.input.queue_mac_contact(i, Start, p);
        d.input.queue_mac_contact(i, End, p);
    }
    for _ in 0..4 {
        d.frame(vec![]);
    }
    assert!(*d.editor.crop_shape == Shape::Ellipse);
    assert!(!d.editor.grid);
    let image = d.image().shrink(18.);
    for (phase, p) in [
        (Start, image.min),
        (Move, image.center()),
        (End, image.center()),
    ] {
        d.input.queue_mac_contact(3, phase, p);
    }
    for _ in 0..3 {
        d.frame(vec![]);
    }
    assert!(d.editor.selection.is_some());
    let add = d.control("Add Crop");
    for phase in [Start, Move, End] {
        let p = if phase == Start {
            add
        } else {
            add + vec2(7., 1.)
        };
        d.input.queue_mac_contact(4, phase, p);
        d.frame(vec![]);
    }
    assert!(d.editor.multiple());
    d.button("Remove Crop");
    assert!(!d.editor.multiple());
}

#[test]
fn crop_touch_controls() {
    for (drift, raw) in [(0., false), (8., false), (0., true)] {
        for size in [vec2(320., 420.), vec2(900., 680.)] {
            let mut d = Dialog::new(size);
            let tap = |d: &mut Dialog, name| {
                let p = d.control(name);
                d.tap(p, drift, raw)
            };
            tap(&mut d, "Ellipse");
            assert!(
                *d.editor.crop_shape == Shape::Ellipse,
                "{size:?} {drift} {raw}"
            );
            tap(&mut d, "Reset");
            assert!(*d.editor.crop_shape == Shape::Rectangle);
            tap(&mut d, "Grid");
            assert!(!d.editor.grid);
            tap(&mut d, "Trim empty corners");
            assert!(d.editor.trim);
            tap(&mut d, "Draw horizon");
            assert!(d.editor.horizon);
            tap(&mut d, "Reset");
            tap(&mut d, "Lasso");
            assert!(matches!(*d.editor.crop_shape, Shape::Freehand(_)));
            let r = d.image().shrink(16.);
            d.frame(primary_touch(TouchPhase::Start, r.min));
            for p in [r.right_top(), r.max, r.left_bottom()] {
                d.frame(primary_touch(TouchPhase::Move, p));
            }
            d.frame(primary_touch(TouchPhase::End, r.left_bottom()));
            assert!(d.editor.selection.is_some());
            tap(&mut d, "Rectangle");
            assert!(*d.editor.crop_shape == Shape::Rectangle);
            tap(&mut d, "Polygon");
            assert!(matches!(*d.editor.crop_shape, Shape::Polygon(_)));
            let image = d.image().shrink(16.);
            for p in [image.min, image.right_top(), image.max, image.left_bottom()] {
                d.tap(p, 0., raw);
            }
            assert_eq!(d.editor.path.len(), 4);
            tap(&mut d, "Undo point");
            assert_eq!(d.editor.path.len(), 3);
            tap(&mut d, "Done");
            assert!(d.editor.path.is_empty());
            assert!(matches!(
                tap(&mut d, "Apply Crop"),
                Some(CropAction::Apply { .. })
            ));
            assert_eq!(tap(&mut d, "Cancel"), Some(CropAction::Cancel));
        }
    }
}

#[test]
fn crop_touch_cancellation_does_not_click_or_leave_a_stuck_button() {
    use TouchPhase::*;
    let mut d = Dialog::new(vec2(680., 420.));
    for cancel in ["cancel", "pinch", "lift outside", "drag back", "lost focus"] {
        let p = d.control("Ellipse");
        let other = d.control("Polygon");
        d.frame(primary_touch(Start, p));
        match cancel {
            "cancel" => {
                d.frame(primary_touch(Cancel, p));
            }
            "pinch" => {
                d.frame(vec![touch(2, Start, other)]);
                d.frame(vec![touch(2, End, other)]);
                d.frame(primary_touch(End, p));
            }
            "lift outside" => {
                d.frame(primary_touch(End, other));
            }
            "drag back" => {
                d.frame(primary_touch(Move, other));
                d.frame(primary_touch(Move, p));
                d.frame(primary_touch(End, p));
            }
            "lost focus" => {
                d.frame(vec![Event::WindowFocused(false)]);
                d.frame(vec![Event::WindowFocused(true)]);
            }
            _ => unreachable!(),
        }
        assert!(*d.editor.crop_shape == Shape::Rectangle, "{cancel}");
        assert!(!d.ctx.input(|i| i.pointer.primary_down()));
    }
}

#[test]
fn a_quick_pen_tap_works_and_does_not_change_mouse_precision() {
    use TouchPhase::*;
    let mut d = Dialog::new(vec2(680., 420.));
    let p = d.control("Ellipse");
    let mut pen = primary_touch(Start, p);
    pen.extend(primary_touch(End, p));
    for event in &mut pen {
        if let Event::Touch { force, .. } = event {
            *force = Some(0.65);
        }
    }
    d.frame(pen);
    assert!(*d.editor.crop_shape == Shape::Ellipse);
    // Returning to the mouse must restore the normal drag threshold.
    let p = d.control("Rectangle");
    d.frame(vec![Event::PointerMoved(p), press(p, true)]);
    d.frame(vec![Event::PointerMoved(p + vec2(8., 0.))]);
    d.frame(vec![press(p, false)]);
    assert!(*d.editor.crop_shape == Shape::Ellipse);
    d.button("Rectangle");
    assert!(*d.editor.crop_shape == Shape::Rectangle);
}

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn regular_crop_selects_resizes_moves_and_applies_each_outline() {
    for tool in ["Rectangle", "Ellipse", "Polygon", "Lasso"] {
        let mut d = Dialog::new(vec2(900., 680.));
        assert!(d.button(tool).is_none());
        let image = d.image();
        let point = |x, y| image.min + image.size() * vec2(x, y);
        let path = [
            point(0.2, 0.2),
            point(0.8, 0.2),
            point(0.8, 0.8),
            point(0.5, 0.8),
            point(0.2, 0.5),
        ];
        match tool {
            "Polygon" => {
                for p in path {
                    d.click(p);
                }
                assert_eq!(d.editor.pending_crop([200, 120]), (true, None));
                d.button("Done");
            }
            "Lasso" => d.drag(&path),
            _ => d.drag(&[path[0], path[2]]),
        }
        assert_eq!(
            d.editor.pending_crop([200, 120]),
            (
                true,
                Some(CropAction::Apply {
                    x: 40,
                    y: 24,
                    width: 120,
                    height: 72
                })
            ),
            "{tool}"
        );
        let draft = d.editor.draft();
        let mut restored = CropSelection::new(0.);
        assert!(
            restored.restore_draft(
                serde_json::from_slice(&serde_json::to_vec(&draft).unwrap()).unwrap()
            )
        );
        assert!(restored.draft() == draft);
        let shape = d.editor.crop_shape.clone();
        d.drag(&[point(0.5, 0.5), point(0.6, 0.5)]);
        d.drag(&[point(0.9, 0.8), point(0.8, 0.7)]);
        assert_eq!(
            d.button("Apply Crop"),
            Some(CropAction::Apply {
                x: 60,
                y: 24,
                width: 100,
                height: 60
            }),
            "{tool}"
        );
        assert!(shape == d.editor.crop_shape);
    }
}

#[test]
fn path_closure_undo_and_degenerate_gestures() {
    let mut d = Dialog::new(vec2(700., 540.));
    d.button("Polygon");
    let image = d.image().shrink(20.);
    for p in [image.min, image.right_top(), image.max] {
        d.click(p);
    }
    d.button("Undo point");
    assert_eq!(d.editor.path.len(), 2);
    d.click(image.left_bottom());
    d.click(image.min);
    assert!(d.editor.path.is_empty());
    assert!(d.editor.pending_crop([200, 120]).0);
    d.button("Lasso");
    d.drag(&[image.min, image.max]);
    assert_eq!(d.editor.pending_crop([200, 120]), (false, None));
    assert!(d.editor.path.is_empty());
    d.button("Reset");
    assert!(*d.editor.crop_shape == Shape::Rectangle);
}

#[test]
fn cutouts_keep_partial_alpha_clear_hidden_rgb_and_export_transparency() {
    let corners = vec![
        pos2(0., 0.),
        pos2(1., 0.),
        pos2(1., 1.),
        pos2(0.5, 0.35),
        pos2(0., 1.),
    ];
    let folder = tempfile::tempdir().unwrap();
    let source = RgbaImage::from_pixel(80, 60, Rgba([46, 91, 167, 145]));
    for (i, shape) in [
        Shape::Rectangle,
        Shape::Ellipse,
        Shape::Polygon(corners.clone()),
        Shape::Freehand(corners),
    ]
    .iter()
    .enumerate()
    {
        let mut pixels = source.clone();
        shape.cut_out(&mut pixels);
        if i == 0 {
            assert_eq!(pixels, source);
            continue;
        }
        assert_eq!(pixels[(40, 15)], source[(40, 15)]);
        let outside = if i == 1 { (0, 0) } else { (40, 54) };
        assert_eq!(pixels[outside].0, [0; 4]);
        assert!(pixels.pixels().any(|p| (1..145).contains(&p[3])));
        assert!(
            pixels
                .pixels()
                .all(|p| p[3] <= 145 && (p[3] == 0 || p.0[..3] == [46, 91, 167]))
        );
        for ext in ["png", "webp"] {
            let file = folder.path().join(format!("crop-{i}.{ext}"));
            output::save_as(&file, &pixels, 0., output::Size::Original, false).unwrap();
            assert_eq!(image::open(file).unwrap().into_rgba8(), pixels);
        }
    }
}

#[test]
fn legacy_drafts_default_to_rectangle_and_long_lassos_stay_bounded() {
    let mut editor = CropSelection::new(0.);
    editor.selection = Some(Rect::from_min_max(pos2(0.1, 0.1), pos2(0.8, 0.8)));
    let mut old = serde_json::to_value(editor.draft()).unwrap();
    old.as_object_mut().unwrap().remove("shape");
    assert!(editor.restore_draft(serde_json::from_value(old).unwrap()));
    assert!(*editor.crop_shape == Shape::Rectangle);
    editor.set_crop_shape(Shape::Freehand(vec![]));
    for i in 0..=MAX_POINTS * 2 {
        let a = i as f32 * std::f32::consts::PI / MAX_POINTS as f32;
        editor.trace_point(pos2(0.5, 0.5) + Vec2::angled(a) * 0.48, Vec2::splat(6000.));
    }
    assert!(editor.path.len() <= MAX_POINTS);
    assert!(editor.close_path());
    let bytes = serde_json::to_vec(&editor.draft()).unwrap();
    assert!(bytes.len() > 4096);
    let mut recovered = CropSelection::new(0.);
    assert!(recovered.restore_draft(serde_json::from_slice(&bytes).unwrap()));
    assert!(recovered.draft() == editor.draft());
    let mut invalid = editor.draft();
    invalid.shape = Arc::new(Shape::Polygon(vec![
        pos2(0., 0.),
        pos2(0., 1.),
        pos2(1.2, 1.),
    ]));
    assert!(!recovered.restore_draft(invalid));
}

#[test]
fn consecutive_vertices_are_not_mistaken_for_double_clicks() {
    let mut d = Dialog::new(vec2(320., 420.));
    d.ctx
        .data_mut(|data| data.insert_temp("touch-ui".into(), true));
    d.button("Polygon");
    let rect = d.image().shrink(12.);
    let points = [rect.min, rect.right_top(), rect.max, rect.left_bottom()];
    for (i, p) in points.into_iter().enumerate() {
        d.click(p);
        assert_eq!(d.editor.path.len(), i + 1);
        assert_eq!(rect, d.image().shrink(12.));
    }
    d.click(rect.left_bottom());
    assert!(d.editor.path.is_empty());
    assert!(d.editor.selection.is_some());
}

#[test]
fn compact_crop_controls_in_each_language_and_theme() {
    let original = crate::i18n::current();
    for &lang in Language::ALL {
        lang.activate();
        for touch in [false, true] {
            let mut d = Dialog::new(vec2(320., 420.));
            d.ctx.set_theme(if touch {
                egui::ThemePreference::Dark
            } else {
                egui::ThemePreference::Light
            });
            theme::apply(&d.ctx, Default::default());
            d.ctx
                .data_mut(|data| data.insert_temp("touch-ui".into(), touch));
            for shape in [Shape::Ellipse, Shape::Polygon(vec![])] {
                d.editor.set_crop_shape(shape);
                if d.editor.is_path_crop() {
                    d.editor.path = vec![pos2(0., 0.), pos2(1., 0.), pos2(0.5, 1.)];
                } else {
                    d.editor.selection = Some(Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)));
                }
                d.frame(vec![]);
                d.frame(vec![]);
                let (out, _) = d.frame(vec![]);
                let screen = Rect::from_min_size(Pos2::ZERO, d.size);
                for name in [
                    "Rectangle",
                    "Ellipse",
                    "Polygon",
                    "Lasso",
                    "Reset",
                    "Cancel",
                    if d.editor.is_path_crop() {
                        "Done"
                    } else {
                        "Apply Crop"
                    },
                ] {
                    let p = command_position(&out, tr(name))
                        .unwrap_or_else(|| panic!("{lang:?} missing {name}"));
                    assert!(screen.contains(p), "{lang:?} {name} {touch} at {p:?}");
                }
            }
        }
    }
    original.activate();
}

#[test]
fn multi_crop_mixes_shapes_revisits_by_tap_and_recovers_in_creation_order() {
    let mut d = Dialog::new(vec2(980., 760.));
    let size = [200, 120];
    for (i, tool) in ["Rectangle", "Ellipse", "Polygon", "Lasso"]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            d.button("Add Crop");
            assert_eq!(d.editor.pending_crop(size), (true, None));
        }
        d.button(tool);
        let image = d.image();
        let left = 0.05 + 0.25 * i as f32;
        let p = |x, y| image.min + image.size() * vec2(x, y);
        let points = [p(left, 0.2), p(left + 0.15, 0.2), p(left + 0.15, 0.8)];
        match tool {
            "Polygon" => {
                for point in points {
                    d.click(point);
                }
                assert_eq!(d.editor.pending_crop(size), (true, None));
                d.button("Done");
            }
            "Lasso" => d.drag(&points),
            _ => d.drag(&[points[0], points[2]]),
        }
        assert_eq!(d.editor.crop_set(size).unwrap().parts.len(), i + 1);
    }
    let set = d.editor.crop_set(size).unwrap();
    let bounds = CropAction::Apply {
        x: 10,
        y: 24,
        width: 180,
        height: 72,
    };
    assert_eq!(set.bounds, bounds);
    let mut output = RgbaImage::from_pixel(180, 72, Rgba([30, 64, 177, 112]));
    set.mask().cut_out(&mut output);
    for x in [15, 65, 124, 174] {
        assert_eq!(output[(x, 18)].0, [30, 64, 177, 112]);
    }
    for x in [40, 90, 140] {
        assert_eq!(output[(x, 36)].0, [0; 4]);
    }
    for x in [50, 100, 150] {
        assert_eq!(output[(x, 71)].0, [0; 4]);
    }
    let image = d.image();
    d.tap(image.min + image.size() * vec2(0.375, 0.5), 0., false);
    assert!(*d.editor.crop_shape == Shape::Ellipse);
    let image = d.image();
    d.drag(&[
        image.min + image.size() * vec2(0.375, 0.5),
        image.min + image.size() * vec2(0.425, 0.5),
    ]);
    let after = d.editor.crop_set(size).unwrap();
    assert_eq!(after.parts[1].0, [70, 24, 30, 72]);
    for i in [0, 2, 3] {
        assert!(after.parts[i] == set.parts[i]);
    }
    d.button("Separate images");
    assert!(d.editor.separate_crops());
    let bytes = serde_json::to_vec(&d.editor.draft()).unwrap();
    let mut restored = CropSelection::new(0.);
    assert!(restored.restore_draft(serde_json::from_slice(&bytes).unwrap()));
    assert!(restored.separate_crops());
    assert!(restored.crop_set(size).unwrap().parts == after.parts);
    d.button("Single image");
    assert!(!d.editor.separate_crops());
    assert_eq!(d.button("Apply Crop"), Some(bounds));
    d.button("Remove Crop");
    assert!(matches!(*d.editor.crop_shape, Shape::Polygon(_)));
    d.button("Remove Crop");
    d.button("Remove Crop");
    assert!(!d.editor.multiple());
    assert_eq!(
        d.button("Apply Crop"),
        Some(CropAction::Apply {
            x: 10,
            y: 24,
            width: 30,
            height: 72
        })
    );
}

#[test]
fn multi_crop_overlap_never_doubles_alpha_or_punches_a_hole() {
    let mut d = Dialog::new(vec2(960., 680.));
    for i in 0..2 {
        if i > 0 {
            d.button("Add Crop");
        }
        d.button("Ellipse");
        let photo = d.image();
        let rect = photo.shrink2(photo.size() * 0.1);
        d.drag(&[rect.min, rect.max]);
    }
    let set = d.editor.crop_set([200, 120]).unwrap();
    assert_eq!(set.parts[0].0, set.parts[1].0);
    let mut combined = RgbaImage::from_pixel(200, 120, Rgba([9, 14, 27, 117]));
    let mut expected = combined.clone();
    Shape::Ellipse.cut_out(&mut expected);
    set.mask().cut_out(&mut combined);
    assert_eq!(combined, expected);
    // A fresh region can start inside an earlier one.
    d.button("Add Crop");
    d.button("Rectangle");
    let r = d.image();
    d.drag(&[r.center(), r.center() + vec2(22., 24.)]);
    assert_eq!(d.editor.crop_set([200, 120]).unwrap().parts.len(), 3);
    d.button("Reset");
    assert!(d.editor.multiple() && d.editor.crop_set([200, 120]).is_none());
    d.button("Remove Crop");
    assert!(d.editor.crop_set([200, 120]).unwrap().parts == set.parts);
}

#[test]
fn multi_crop_buttons_fit_compact_and_touch_windows_in_all_languages() {
    let original = crate::i18n::current();
    let mut failures = vec![];
    for &lang in Language::ALL {
        lang.activate();
        for (width, touch) in [(320., true), (470., false), (680., true), (900., false)] {
            let mut d = Dialog::new(vec2(width, 420.));
            d.ctx.set_theme(if touch {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            theme::apply(&d.ctx, Default::default());
            d.ctx
                .data_mut(|data| data.insert_temp("touch-ui".into(), touch));
            d.editor.selection = Some(Rect::from_min_max(pos2(0.1, 0.2), pos2(0.4, 0.8)));
            d.button("Add Crop");
            d.editor.selection = Some(Rect::from_min_max(pos2(0.6, 0.2), pos2(0.9, 0.8)));
            if width > 650. {
                d.button("Separate images");
            }
            let primary = if width > 650. {
                "Save Crops…"
            } else {
                "Apply Crop"
            };
            d.frame(vec![]);
            let out = d.frame(vec![]).0;
            for label in [
                "Add Crop",
                "Remove Crop",
                primary,
                "Cancel",
                "Reset",
                "Close",
            ] {
                let Some(p) = command_position(&out, tr(label)) else {
                    failures.push(format!("{lang:?} {width} missing {label}"));
                    continue;
                };
                if !Rect::from_min_size(Pos2::ZERO, d.size)
                    .shrink(13.)
                    .contains(p)
                {
                    failures.push(format!("{lang:?} {width} {label} {p:?}"));
                }
            }
        }
    }
    original.activate();
    assert!(failures.is_empty(), "{failures:?}");
}
