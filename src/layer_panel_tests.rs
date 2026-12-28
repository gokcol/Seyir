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

#[test]
fn layer_panel_touch_move_with_undo_and_esc() {
    let mut ed = Editor::new();
    ed.screen = vec2(1450., 1024.);
    assert!(ed.label("Layer 1").is_none());
    ed.tap("New Layer");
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
    ed.tap("New Layer");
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
    ed.tap("New Layer");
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
    ed.tap("New Layer");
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
                "New Layer",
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
