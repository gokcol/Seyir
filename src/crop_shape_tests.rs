use super::*;
use crate::{i18n::Language, output};
use egui::{Event, PointerButton};
use image::{Rgba, RgbaImage};

struct Dialog {
    ctx: egui::Context,
    editor: CropSelection,
    size: Vec2,
}
impl Dialog {
    fn new(size: Vec2) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Self {
            ctx,
            editor: CropSelection::new(0.),
            size,
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> (egui::FullOutput, Option<CropAction>) {
        let mut action = None;
        let out = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ctx| {
                action = self
                    .editor
                    .show(ctx, egui::TextureId::Managed(999), [200, 120]);
            },
        );
        (out, action)
    }
    fn click(&mut self, p: Pos2) -> Option<CropAction> {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![press(p, true)]);
        self.frame(vec![press(p, false)]).1
    }
    fn button(&mut self, name: &str) -> Option<CropAction> {
        self.frame(vec![]);
        let (out, _) = self.frame(vec![]);
        let p = command_position(&out, tr(name)).unwrap_or_else(|| panic!("missing {name}"));
        self.click(p)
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
