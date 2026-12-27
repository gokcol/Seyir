//! Exercise the actual bottom panel, including compact buttons and a scrolling target strip.
use super::*;
use crate::{i18n::Language, viewer::region_effect::Mode};
use egui::containers::panel::PanelState;
use image::{Rgba, RgbaImage};

fn check_footer(ctx: &egui::Context, editor: &mut CropSelection, size: Vec2) -> [Rect; 3] {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let mut frame = || {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                assert!(
                    editor
                        .show(ctx, egui::TextureId::Managed(12345), [96, 64])
                        .is_none()
                );
            },
        )
    };
    // Let the panel settle before measuring its controls.
    frame();
    let out = frame();
    let panel = PanelState::load(ctx, "area-actions".into()).unwrap().rect;
    assert!(
        screen.expand(1.).contains_rect(panel),
        "{panel:?} in {screen:?}"
    );
    let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
    let find = |label: &str| {
        nodes.iter().find_map(|(_, node)| {
            if node.label() != Some(tr(label))
                || !node.supports_action(egui::accesskit::Action::Click)
            {
                return None;
            }
            let b = node.bounds()?;
            let rect = Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            );
            // Both Undo and Cancel are "Annuler" in French. They belong to
            // opposite groups, even when their visible labels collapse.
            if (label == "Cancel" && rect.center().x < panel.center().x)
                || (label == "Undo" && rect.center().x > panel.center().x)
            {
                return None;
            }
            // The adjustment inventory and floating toolbar can repeat labels.
            panel.y_range().contains(rect.center().y).then_some(rect)
        })
    };
    let button = |label: &str| {
        let rect = find(label).unwrap_or_else(|| panic!("missing {label} in {panel:?}"));
        assert!(
            panel.expand(1.).contains_rect(rect),
            "{label} {rect:?} in {panel:?}"
        );
        rect
    };

    let add = button("Add Area");
    let cancel = button("Cancel");
    let apply = button("Apply");
    let mut top = vec![add];
    let mut bottom = vec![
        button("Undo"),
        button("Redo"),
        button("Applied adjustments"),
    ];
    assert_eq!(find("Areas").is_some(), editor.areas.len() > 1);
    if editor.areas.len() > 1 {
        top.push(button("Areas"));
    }
    for key in ["Clean preview", "Hold to compare", "Reset"] {
        let control = button(key);
        if control.center().y < apply.top() {
            top.push(control);
        } else {
            bottom.push(control);
        }
    }
    // Off-screen chips can have unclipped hit boxes. The active target should
    // always scroll fully into view, even when it is the last of many.
    let chip = button(&editor.area_label(editor.active, ""));
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect == chip && s.clip_rect.expand(1.).contains_rect(chip))),
        "active target {chip:?} clipped in {panel:?}"
    );
    top.push(chip);
    top.sort_by(|a, b| a.left().total_cmp(&b.left()));
    bottom.sort_by(|a, b| a.left().total_cmp(&b.left()));
    bottom.extend([cancel, apply]);
    for row in [&top, &bottom] {
        for pair in row.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{row:?}");
            assert!(
                (row[0].center().y - pair[1].center().y).abs() <= 1.,
                "{row:?}"
            );
        }
    }
    assert!(panel.right() - apply.right() < 32.);
    assert!(
        top.iter()
            .all(|t| bottom.iter().all(|b| t.bottom() <= b.top())),
        "{top:?} versus {bottom:?}"
    );
    [panel, cancel, apply]
}

#[test]
fn footer_stays_aligned_when_adding_many_targets_in_both_themes() {
    let original = crate::i18n::current();
    let source = RgbaImage::from_pixel(96, 64, Rgba([75, 92, 120, 255]));
    for &lang in Language::ALL {
        lang.activate();
        for appearance in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let ctx = egui::Context::default();
            ctx.set_theme(appearance);
            theme::apply(&ctx, Default::default());
            ctx.enable_accesskit();
            for (size, touch) in [
                (vec2(320., 420.), false),
                (vec2(320., 420.), true),
                (vec2(390., 640.), true),
                (vec2(680., 420.), false),
                (vec2(720., 540.), false),
                (vec2(1280., 800.), false),
            ] {
                ctx.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
                let mut editor = CropSelection::new(0.);
                editor.set_effect(RegionEffect::new(&ctx, &source, 0., Mode::Blur).unwrap());
                editor.start_full(false);
                let before = check_footer(&ctx, &mut editor, size);
                for _ in 0..16 {
                    editor.add_area(false);
                    editor.areas[editor.active].name =
                        "A very long selection name for the strip".into();
                }
                let after = check_footer(&ctx, &mut editor, size);
                assert_eq!(before, after, "{lang:?} {appearance:?} {size:?}");
                if size.x > 1000. {
                    // Keep the same editor and scroll state through a real resize.
                    editor.activate(8);
                    assert_eq!(check_footer(&ctx, &mut editor, size), before);
                    let narrow = vec2(320., 420.);
                    let resized = check_footer(&ctx, &mut editor, narrow);
                    editor.activate(0);
                    assert_eq!(check_footer(&ctx, &mut editor, narrow), resized);
                }
            }
        }
    }
    original.activate();
}

#[test]
fn narrow_areas_menu_retains_navigation_duplication_and_removal() {
    use crate::canvas::touch_events::primary_touch;
    use egui::TouchPhase;

    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(320., 420.));
    let mut editor = CropSelection::new(0.);
    editor.set_effect(RegionEffect::new(&ctx, &RgbaImage::new(96, 64), 0., Mode::Blur).unwrap());
    editor.start_full(false);
    let frame = |ed: &mut CropSelection, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    ed.show(ctx, egui::TextureId::Managed(12345), [96, 64]),
                    None
                );
            },
        )
    };
    let tap = |ed: &mut CropSelection, label: &str| {
        frame(ed, vec![]);
        let out = frame(ed, vec![]);
        let pos = command_position_in(&out, tr(label), screen)
            .unwrap_or_else(|| panic!("Missing {label}"));
        for phase in [TouchPhase::Start, TouchPhase::End] {
            frame(ed, primary_touch(phase, pos));
        }
    };
    tap(&mut editor, "Add Area");
    assert_eq!(editor.active, 1);
    tap(&mut editor, "Areas");
    tap(&mut editor, "Duplicate Area");
    assert_eq!(editor.active, 2);
    tap(&mut editor, "Previous Area");
    assert_eq!(editor.active, 1);
    tap(&mut editor, "Next Area");
    assert_eq!(editor.active, 2);
    tap(&mut editor, "Remove");
    assert_eq!(editor.areas.len(), 2);
}

#[test]
fn selection_and_pen_keep_both_rows_inside_the_same_short_panel() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
    let mut editor = CropSelection::new(0.);
    editor.set_effect(RegionEffect::new(&ctx, &RgbaImage::new(96, 64), 0., Mode::Blur).unwrap());
    editor.start_full(false);
    editor.add_area(false);
    editor.areas[1].name = "Sky".to_owned();
    let size = vec2(320., 420.);
    let [panel, _, apply] = check_footer(&ctx, &mut editor, size);
    for tool in [Some(Tool::Polygon), Some(Tool::Brush), None] {
        if let Some(tool) = tool {
            editor.start_selection(SelectionMode::Intersect, tool);
        } else {
            editor.ink = Some(area_draw::Ink::default());
        }
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    editor.show(ctx, egui::TextureId::Managed(12345), [96, 64]),
                    None
                );
            },
        );
        assert_eq!(
            panel,
            PanelState::load(&ctx, "area-actions".into()).unwrap().rect
        );
        let pos = |label| command_position_in(&out, tr(label), panel).unwrap();
        let undo = pos(match tool {
            Some(Tool::Polygon) => "Undo point",
            Some(_) => "Undo",
            None => "Undo stroke",
        });
        let mut previous = 0.;
        for point in [undo, pos("Redo"), pos("Cancel"), pos("Done")] {
            assert_eq!(point.y, apply.center().y);
            assert!(point.x >= previous);
            previous = point.x + 40.;
        }
        if tool.is_some() {
            editor.stop_selection(true);
        }
    }
}
