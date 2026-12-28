// Exercise the actual panel with the same input as the area tools.
use super::*;

fn drag(ed: &mut Editor, from: Pos2, to: Pos2) {
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    ed.frame(vec![Event::PointerMoved(from), press(from, true)]);
    ed.frame(vec![Event::PointerMoved(from.lerp(to, 0.25))]);
    ed.frame(vec![Event::PointerMoved(to)]);
    ed.frame(vec![press(to, false)]);
    ed.frame(vec![]);
}

fn adjust_header(ed: &mut Editor) -> (Rect, Pos2) {
    ed.frame(vec![]);
    let out = ed.frame(vec![]);
    let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
        .unwrap()
        .rect();
    let add = command_position_in(&out, tr("Add Layer"), panel).unwrap();
    let close = command_position_in(&out, tr("Close tool panel"), panel).unwrap();
    assert!((add.y - close.y).abs() < 1. && close.x - add.x >= 32.);
    assert!(
        ed.canvas_bounds().contains_rect(panel),
        "{:?} canvas {:?}, panel {panel:?}, add {add:?}, close {close:?}",
        crate::i18n::current(),
        ed.canvas_bounds()
    );
    (panel, add)
}

#[test]
fn new_layer_popup_shows_complete_effect_rows_when_the_space_above_is_shallow() {
    for screen in [vec2(1120., 780.), vec2(1660., 844.), vec2(1320., 720.)] {
        for touch in [false, true] {
            let mut ed = Editor::new();
            ed.screen = screen;
            theme::install_ui_font(&ed.ctx, false);
            ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
            // The first case leaves about 130 points above the quick bar.
            // The next has room on both sides. The last offsets a duplicate.
            if screen.x != 1320. {
                ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.35, 0.42), vec2(0.3, 0.3));
            }
            ed.tap("Adjust");
            let (_, add) = adjust_header(&mut ed);
            ed.trace(&[add]);
            assert_eq!(ed.crop.active, 1);
            let (panel, _) = adjust_header(&mut ed);
            let bar = egui::AreaState::load(&ed.ctx, "area-context-tools".into())
                .unwrap()
                .rect();
            let photo = ed.photo();
            let area = &ed.crop.areas[1];
            let frame = from_image(photo, area.rect);
            let knob = area.knob(photo, [400, 300]).1;
            assert!(
                !panel.intersects(bar)
                    && !panel.intersects(frame)
                    && !panel.intersects(Rect::from_center_size(knob, Vec2::splat(26.))),
                "{screen:?} {touch} {panel:?} {bar:?} {frame:?}"
            );
            let out = ed.frame(vec![]);
            for label in ["Light & Color", "Blur", "Pixelate"] {
                let p = command_position_in(&out, label, panel);
                let margin = if touch { 20. } else { 15. };
                assert!(
                    p.is_some_and(|p| p.y + margin <= panel.bottom() - 8.),
                    "{screen:?} {touch} {label} {p:?} clipped by {panel:?} above {bar:?}, {frame:?}"
                );
            }
            ed.tap("Blur");
            assert!(ed.crop.areas[1].effect.mode() == Mode::Blur);
        }
    }
}

#[test]
fn adjust_header_add_layer_keeps_the_old_area_and_stacks_effects_on_the_new_one() {
    let mut ed = Editor::new();
    ed.screen = vec2(1720., 1060.);
    ed.crop.inventory_open = Some(false);
    let original = ed.crop.areas[0].clone();
    ed.tap("Adjust");
    let (_, add) = adjust_header(&mut ed);
    ed.trace(&[add]);
    assert_eq!(ed.crop.layer_starts().count(), 2);
    assert_eq!(ed.crop.active, 1);
    assert!(ed.crop.inventory_visible(&ed.ctx));
    assert!(ed.crop.areas[1].effect.mode() == Mode::Select);
    ed.tap("Blur");
    ed.tap("Add adjustment");
    ed.choose_grouped("Color Effects", "Black & White");
    assert_eq!(ed.crop.areas.len(), 2);
    assert_eq!(ed.crop.areas[1].effect.inventory().count(), 2);
    assert!(ed.crop.areas[1].effect.mode() == Mode::Mono);
    assert!(ed.crop.areas[0].effect.same_edit(&original.effect));
    assert_eq!(ed.crop.areas[0].rect, original.rect);
    ed.tap_footer("Undo");
    assert!(ed.crop.areas[1].effect.mode() == Mode::Blur);
    ed.tap_footer("Undo");
    assert!(ed.crop.areas[1].effect.mode() == Mode::Select);
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.areas.len(), 1);
    ed.tap_footer("Redo");
    assert_eq!(ed.crop.layer_starts().count(), 2);
}

#[test]
fn adjust_header_add_layer_works_before_the_first_full_image_edit() {
    let mut ed = Editor::new();
    ed.crop.areas[0].effect = ed.crop.areas[0].effect.fresh();
    ed.crop.start_full(false);
    assert!(!ed.crop.inventory_visible(&ed.ctx));
    let (_, add) = adjust_header(&mut ed);
    ed.trace(&[add]);
    assert!(ed.crop.areas[0].full);
    assert_eq!(ed.crop.active, 1);
    assert!(!ed.crop.full_image());
    assert!(ed.label("Layer 1").is_some());
    ed.tap_footer("Undo");
    assert!(ed.crop.full_image());
    assert_eq!(ed.crop.areas.len(), 1);
}

#[test]
fn adjust_header_add_layer_stays_visible_on_short_touch_screens() {
    let before = crate::i18n::current();
    for dark in [false, true] {
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            let mut ed = Editor::new();
            theme::install_ui_font(&ed.ctx, false);
            ed.ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
            ed.screen = vec2(680., 420.);
            ed.crop.toolbar.open_adjust(false);
            let (panel, add) = adjust_header(&mut ed);
            ed.scroll_panel(panel, -130.);
            assert_eq!(adjust_header(&mut ed).1, add);
            ed.trace(&[add]);
            assert_eq!(ed.crop.layer_starts().count(), 2, "{lang:?}");
            assert!(!ed.crop.inventory_visible(&ed.ctx));
            let (panel, _) = adjust_header(&mut ed);
            let first = command_position_in(&ed.frame(vec![]), tr("Light & Color"), panel);
            assert!(
                first.is_some_and(|p| p.y + 20. <= panel.bottom() - 6.),
                "{lang:?} {dark} first effect {first:?} clipped by {panel:?}"
            );
        }
    }
    before.activate();
}

#[test]
fn compact_inventory_plus_opens_the_requested_stack_without_creating_a_layer() {
    let mut ed = inventory_sample();
    ed.screen = vec2(680., 560.);
    ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
    let local = ed.crop.areas[1].clone();
    ed.tap("Applied adjustments");
    ed.tap("Add adjustment · Full Image");
    assert!(ed.crop.full_image());
    assert!(!ed.crop.can_step_area(false));
    assert!(!egui::Popup::is_any_open(&ed.ctx));
    ed.tap("Pixelate");
    assert_eq!(ed.crop.areas[0].effect.inventory().count(), 3);
    assert_eq!(ed.crop.areas.len(), 2);
    assert!(ed.crop.areas[1].effect.same_edit(&local.effect));
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.changed_since_apply(), Some(false));
}

#[test]
fn inventory_add_targets_an_inactive_area_and_drag_reorders_only_its_effects() {
    let mut ed = inventory_sample();
    ed.screen = vec2(1600., 1080.);
    let base = RgbaImage::from_pixel(400, 300, Rgba([201, 34, 102, 255]));
    let global = ed.crop.areas[0].clone();
    let local = ed.crop.areas[1].clone();
    ed.tap("1. Blur");
    ed.tap("Add adjustment · Selected Area 1");
    assert_eq!(ed.crop.active, 1);
    assert!(!ed.crop.can_step_area(false));
    ed.tap("Sharpen");
    assert_eq!(ed.crop.areas[1].effect.inventory().count(), 3);
    ed.tap("Disable adjustment · 5. Sharpen");
    let before = ed.crop.apply_areas(base.clone());
    let first = ed.label("3. Solid Fill").unwrap();
    let other = ed.label("1. Blur").unwrap();
    drag(&mut ed, first, other);
    assert_eq!(ed.crop.apply_areas(base.clone()), before);
    let last = ed.label("5. Sharpen").unwrap();
    drag(&mut ed, first, last);
    assert!(ed.label("3. Black & White").is_some());
    assert!(ed.label("Enable adjustment · 4. Sharpen").is_some());
    assert!(ed.label("5. Solid Fill").is_some());
    assert!(ed.crop.areas[1].effect.mode() == Mode::Fill);
    assert!(ed.crop.areas[1].locked);
    assert_eq!(ed.crop.areas[1].rect, local.rect);
    assert!(ed.crop.areas[0].effect.same_edit(&global.effect));
    let after = ed.crop.apply_areas(base.clone());
    assert_ne!(before, after);
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.apply_areas(base.clone()), before);
    ed.tap_footer("Redo");
    assert_eq!(ed.crop.apply_areas(base.clone()), after);
    let mut file = vec![];
    editable::write(&mut file, &base, &ed.crop).unwrap();
    let (_, saved) = editable::read(&file[..], &ed.ctx).unwrap();
    assert!(saved.areas[1].effect.same_edit(&ed.crop.areas[1].effect));
    assert_eq!(saved.apply_areas(base.clone()), after);
    let first = ed.label("3. Black & White").unwrap();
    let last = ed.label("5. Solid Fill").unwrap();
    drag(&mut ed, last, first);
    assert_eq!(ed.crop.apply_areas(base), before);
    ed.tap("Add adjustment · Full Image");
    ed.tap("Pixelate");
    assert!(ed.crop.full_image());
    assert_eq!(ed.crop.areas[0].effect.inventory().count(), 3);
    assert!(ed.crop.areas[1].effect.step_hidden(2));
}

#[test]
fn layer_panel_touch_move_with_undo_and_esc() {
    let mut ed = Editor::new();
    ed.screen = vec2(1450., 1024.);
    assert!(ed.label("Layer 1").is_none());
    ed.tap("Add Layer");
    assert_eq!(ed.crop.layer_starts().count(), 2);
    assert_eq!(ed.crop.active, 1);
    ed.tap("Add Area");
    assert_eq!(ed.crop.layer_range(1), 1..3);
    let fixed = ed.crop.areas[0].rect;
    let original = ed.crop.areas[1].rect;
    let other = ed.crop.areas[2].rect;
    let out = ed.frame(vec![]);
    let layer = ed.label("Layer 2").unwrap();
    let p = command_position_in(
        &out,
        "Move Layer",
        Rect::from_min_max(pos2(0., layer.y), ed.screen.to_pos2()),
    )
    .unwrap();
    ed.trace(&[p]);
    assert!(ed.crop.layer_move.is_some());
    let moving = ed.crop.active;
    let anchor = ed.photo().center();
    ed.trace(&[anchor, anchor + vec2(9., 12.), anchor + vec2(35., 30.)]);
    assert_eq!(moving, 2);
    assert_eq!(ed.crop.areas[0].rect, fixed);
    assert_ne!(ed.crop.areas[moving].rect, other);
    let d1 = ed.crop.areas[1].rect.min - original.min;
    let d2 = ed.crop.areas[2].rect.min - other.min;
    assert!((d1 - d2).length() < 0.0001);
    ed.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(ed.crop.layer_move.is_none());
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.areas[0].rect, fixed);
    assert_eq!(ed.crop.areas[1].rect, original);
    assert_eq!(ed.crop.areas[2].rect, other);
}

#[test]
fn layer_panel_drag_transfers_an_area_without_changing_the_frame() {
    let mut ed = Editor::new();
    ed.screen = vec2(1440., 1050.);
    ed.crop.add_area(false);
    ed.crop.areas[1].name = "Drag me".into();
    ed.tap("Add Layer");
    let rect = ed.crop.areas[1].rect;
    let from = ed.label("Drag me · Rectangle").unwrap();
    let to = ed.label("Layer 2").unwrap();
    drag(&mut ed, from, to);
    assert_eq!(ed.crop.active, 2);
    assert_eq!(ed.crop.areas[2].name, "Drag me");
    assert_eq!(ed.crop.areas[2].layer.id, 2);
    assert_eq!(ed.crop.areas[2].rect, rect);
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.areas[1].layer.id, 1);
    assert_eq!(ed.crop.areas[1].name, "Drag me");
}

#[test]
fn layer_panel_step_menu_transfer_and_undo() {
    let mut ed = Editor::new();
    ed.screen = vec2(1440., 1050.);
    ed.crop.add_area(false);
    ed.tap("Add Layer");
    let anchor = ed.label("1. Solid Fill").unwrap();
    ed.right_click(anchor);
    ed.tap("Move to Layer");
    let out = ed.frame(vec![]);
    let button = command_position(&out, "Layer 2").unwrap();
    ed.trace(&[button]);
    assert!(ed.crop.areas[2].effect.mode() == Mode::Fill);
    assert_eq!(ed.crop.areas[2].layer.id, 2);
    ed.tap_footer("Undo");
    assert!(ed.crop.areas[0].effect.mode() == Mode::Fill);
}

#[test]
fn layer_panel_undo_dismisses_the_open_destination_list() {
    let mut ed = Editor::new();
    ed.screen = vec2(1440., 1050.);
    ed.tap("Add Layer");
    let anchor = ed.label("1. Solid Fill").unwrap();
    ed.right_click(anchor);
    ed.tap("Move to Layer");
    let list_open = |ed: &mut Editor| {
        ed.frame(vec![]).shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Move to Layer"),
        )
    };
    assert!(list_open(&mut ed));
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.layer_starts().count(), 1);
    ed.tap_footer("Redo");
    assert_eq!(ed.crop.layer_starts().count(), 2);
    assert!(!list_open(&mut ed));
}

#[test]
fn layer_panel_narrow_touch_width_in_both_themes() {
    use egui::containers::panel::PanelState;
    let mut ed = Editor::new();
    ed.crop.layer_command(0, LayerCommand::New);
    ed.crop.layer_command(
        1,
        LayerCommand::Rename("A very long name for my second layer".into()),
    );
    ed.screen = vec2(1140., 1150.);
    let dock = egui::Id::new("adjustment-inventory");
    let rect = Rect::from_min_size(pos2(ed.screen.x - 212., 0.), vec2(212., 1150.));
    let previous = crate::i18n::current();
    for dark in [true, false] {
        ed.ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            ed.ctx.data_mut(|d| {
                d.insert_persisted(dock, PanelState { rect });
                d.insert_temp("touch-ui".into(), true);
            });
            let out = ed.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, ed.screen)),
                    ..Default::default()
                },
                |ctx| {
                    ed.crop.inventory_panel(ctx, false);
                },
            );
            let panel = PanelState::load(&ed.ctx, dock).unwrap().rect;
            assert!(panel.width() <= 214., "{lang:?} expanded to {panel:?}");
            for key in [
                "Layers",
                "Add Layer",
                "Move Layer",
                "Layer options",
                "Move to Layer",
                "Hide Layer",
                "Lock Layer",
            ] {
                let p = command_position(&out, tr(key))
                    .unwrap_or_else(|| panic!("{lang:?} missing {key}"));
                assert!(
                    panel.shrink(18.).contains(p),
                    "{lang:?} clipped {key} at {p:?}"
                );
            }
        }
    }
    previous.activate();
}

#[test]
fn creative_groups_open_all_new_tools_without_moving_the_photo() {
    for (group, tool, mode) in [
        ("Light & Color", "Selective Color", Mode::Hsl),
        ("Light & Color", "White Balance", Mode::Balance),
        ("Light & Color", "Color Grading", Mode::Grade),
        ("Detail", "Dust & Scratches", Mode::Dust),
        ("Detail", "Skin Smoothing", Mode::Smooth),
        ("Detail", "Noise reduction", Mode::Noise),
        ("Color Effects", "Negative", Mode::Invert),
        ("Color Effects", "Duotone", Mode::Duotone),
        ("Blur & Privacy", "Motion Blur", Mode::Motion),
        ("Retouch", "Red-eye Correction", Mode::RedEye),
        ("Retouch", "Dodge & Burn", Mode::DodgeBurn),
    ] {
        for touch in [false, true] {
            let mut ed = Editor::new();
            ed.screen = if touch {
                vec2(680., 420.)
            } else {
                vec2(1320., 760.)
            };
            ed.ctx.set_visuals(if touch {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
            ed.crop.inventory_open = Some(false);
            ed.crop.toolbar.close_panel();
            ed.frame(vec![]);
            let before = ed.photo();
            ed.tap("Adjust");
            ed.choose_grouped(group, tool);
            let after = ed.photo();
            let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                .unwrap()
                .rect();
            assert!(ed.canvas_bounds().contains_rect(panel), "{tool}: {panel:?}");
            assert!(
                ed.crop.areas[ed.crop.active].effect.mode() == mode,
                "{tool} touch={touch}"
            );
            assert_eq!(before, after, "{tool}");
        }
    }
}

#[test]
fn layer_panel_changes_blending_and_pastes_across_layers_with_undo() {
    let mut ed = Editor::new();
    ed.screen = vec2(1560., 1160.);
    ed.tap("Add Layer");
    ed.tap("Layer options");
    ed.tap("Normal");
    ed.tap("Multiply");
    assert_eq!(ed.crop.areas[0].layer.blend, layers::BlendMode::Multiply);
    ed.tap_footer("Undo");
    assert_eq!(ed.crop.areas[0].layer.blend, layers::BlendMode::Normal);
    ed.tap_footer("Redo");
    assert_eq!(ed.crop.areas[0].layer.blend, layers::BlendMode::Multiply);
    ed.tap("Copy adjustment stack");
    let second = ed.label("Layer 2").unwrap();
    let region = Rect::from_min_max(pos2(0., second.y), ed.screen.to_pos2());
    let paste = command_position_in(&ed.frame(vec![]), "Paste adjustment stack", region).unwrap();
    ed.trace(&[paste]);
    assert!(ed.crop.areas[1].effect.mode() == Mode::Fill);
    ed.tap_footer("Undo");
    assert!(ed.crop.areas[1].effect.mode() == Mode::Select);
}
