//! End-to-end composition, analysis and recovery across adjustment targets.
use super::*;
use crate::{
    decode::Decoded,
    viewer::{
        light_color::{Adjustments, Look, Session},
        region_effect::{Mode, Shape},
    },
};
use image::{Rgba, RgbaImage};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn photo() -> RgbaImage {
    RgbaImage::from_fn(96, 64, |x, y| {
        Rgba([
            x as u8 + 34,
            y as u8 + 48,
            180,
            if y == 24 { 98 } else { 255 },
        ])
    })
}

fn workspace(ctx: &egui::Context, source: &RgbaImage) -> CropSelection {
    let mut edit = CropSelection::new(0.);
    edit.set_effect(RegionEffect::new(ctx, source, 0., Mode::Color).unwrap());
    edit.start_full(true);
    let image = Arc::new(Decoded {
        pixels: source.clone(),
        format: "PNG".into(),
    });
    edit.connect_color(&image, Default::default(), None, false);
    edit
}

fn warm() -> Adjustments {
    serde_json::from_str(r#"{"warmth":28,"brightness":10,"vibrance":12}"#).unwrap()
}

fn grey() -> Adjustments {
    serde_json::from_str(r#"{"saturation":-100}"#).unwrap()
}

#[test]
fn eyedropper_samples_the_global_look_and_prior_local_steps() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    edit.recover_color(&ctx, warm());
    edit.change_scope(&ctx, false, true);
    edit.recover_color(&ctx, grey());
    let before = edit.apply_areas(source.clone());
    assert_ne!(before[(48, 32)], source[(48, 32)]);
    edit.areas[1].effect.add_step(&ctx, Mode::Replace);
    assert!(edit.areas[1].effect.picking());
    edit.begin_history();
    let start = Instant::now();
    loop {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                edit.paint_picker_input(ui, ui.max_rect());
            });
        });
        if let Some(pixels) = edit.color.picker.as_ref().and_then(|p| p.sampled_image()) {
            assert_eq!(pixels, &before);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    edit.sample = Some(pos2(0.5, 0.5));
    edit.pick_color(&ctx, &source);
    assert!(!edit.areas[1].effect.picking());
    assert_ne!(edit.apply_areas(source.clone())[(48, 32)], before[(48, 32)]);
    edit.step_area(&ctx, false);
    assert_eq!(edit.apply_areas(source), before);
}

#[test]
fn full_frame_reset_clears_nonzero_defaults_and_keeps_the_selection() {
    let ctx = egui::Context::default();
    let source = photo();
    for mode in [
        Mode::Blur,
        Mode::Pixelate,
        Mode::Mono,
        Mode::Fill,
        Mode::Transparent,
    ] {
        let mut edit = CropSelection::new(0.);
        edit.set_effect(RegionEffect::new(&ctx, &source, 0., mode).unwrap());
        edit.start_full(false);
        assert!(edit.areas[0].effect.active());
        edit.change_scope(&ctx, false, true);
        edit.recover_color(&ctx, warm());
        edit.change_scope(&ctx, true, false);
        edit.reset_area(&ctx);
        assert!(edit.full_image() && !edit.areas[0].effect.active());
        assert_eq!(edit.areas[1].effect.color(), warm());
        let result = edit.apply_areas(source.clone());
        assert_eq!(result[(0, 0)], source[(0, 0)]);
        assert_ne!(result[(48, 32)], source[(48, 32)]);
    }
}

#[test]
fn navigating_to_a_neutral_target_preserves_the_redo_branch() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    edit.begin_history();
    edit.recover_color(&ctx, warm());
    edit.record_history(&ctx);
    let expected = edit.apply_areas(source.clone());
    edit.step_area(&ctx, false);
    let revision = edit.recovery_revision();
    edit.change_scope(&ctx, false, true);
    edit.record_history(&ctx);
    assert!(!edit.can_step_area(false));
    assert!(edit.can_step_area(true));
    assert_eq!(revision, edit.recovery_revision());
    edit.step_area(&ctx, true);
    assert_eq!(edit.apply_areas(source), expected);
}

#[test]
fn one_composition_preserves_independent_scopes_and_undo_redo() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    assert!(edit.full_image() && edit.palette_open());
    assert_eq!(edit.pending_crop([96, 64]), (false, None));
    edit.begin_history();
    edit.recover_color(&ctx, warm());
    edit.record_history(&ctx);
    let global = edit.apply_areas(source.clone());
    assert_ne!(global, source);
    edit.change_scope(&ctx, false, true);
    assert!(edit.palette_open() && !edit.full_image());
    assert_eq!(
        edit.areas[edit.active].effect.color(),
        Adjustments::default()
    );
    edit.areas[1].rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
    edit.areas[1].effect.shape = Shape::Ellipse;
    edit.record_history(&ctx);
    edit.recover_color(&ctx, grey());
    edit.record_history(&ctx);
    let mixed = edit.apply_areas(source.clone());
    assert_eq!(mixed[(0, 0)], global[(0, 0)]);
    assert_eq!(mixed[(24, 16)], global[(24, 16)]);
    for y in [24, 32] {
        let [r, g, b, a] = mixed[(48, y)].0;
        assert_eq!([r, g, b], [r; 3]);
        assert_eq!(a, source[(48, y)][3]);
        assert_ne!(mixed[(48, y)], global[(48, y)]);
    }
    let revision = edit.recovery_revision();
    edit.change_scope(&ctx, true, true);
    edit.record_history(&ctx);
    assert!(edit.full_image());
    assert_eq!(edit.global_color(), Some((warm(), None)));
    edit.change_scope(&ctx, false, true);
    edit.record_history(&ctx);
    assert_eq!(edit.active, 1);
    assert_eq!(edit.areas[1].effect.color(), grey());
    assert_eq!(edit.recovery_revision(), revision);
    assert_eq!(edit.areas.len(), 2);
    assert_eq!(edit.apply_areas(source.clone()), mixed);
    edit.step_area(&ctx, false);
    assert_eq!(edit.apply_areas(source.clone()), global);
    edit.step_area(&ctx, true);
    assert_eq!(edit.apply_areas(source.clone()), mixed);
    edit.areas[0].visible = false;
    assert!(edit.global_color().is_none());
    assert_eq!(edit.apply_areas(source.clone())[(0, 0)], source[(0, 0)]);
    edit.areas[0].visible = true;
    assert!(matches!(
        edit.pending_crop([96, 64]),
        (true, Some(CropAction::Apply { .. }))
    ));
    assert_eq!(edit.editable_copy().apply_areas(source), mixed);
}

#[test]
fn adding_a_full_image_base_to_local_edits_round_trips_in_documents_and_recovery() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = CropSelection::new(0.);
    edit.set_effect(RegionEffect::new(&ctx, &source, 0., Mode::Sharpen).unwrap());
    edit.areas[0].name = "Subject".into();
    edit.areas[0].effect.shape = Shape::Ellipse;
    edit.areas[0].effect.mask.gradient = Some(45);
    edit.areas[0].effect.set_color(&ctx, grey());
    assert!(edit.areas[0].effect.stacked());
    let original_local = edit.areas[0].clone();
    edit.change_scope(&ctx, true, true);
    assert!(edit.full_image() && edit.areas[0].locked);
    edit.toggle_lock(0);
    edit.remove_area();
    edit.reorder(1, 0);
    assert!(edit.full_image() && edit.areas[0].locked);
    assert_eq!(edit.areas.len(), 2);
    let preset: Look = serde_json::from_str(
        r#"{"recipe":{"warmth":56,"brightness":20,"vibrance":24},"strength":50,"filter":{"warmth":56,"brightness":20,"vibrance":24}}"#
    ).unwrap();
    edit.areas[0].effect.set_color(&ctx, warm());
    edit.areas[0].look = Some(preset);
    edit.change_scope(&ctx, false, true);
    assert_eq!(edit.active, 1);
    assert!(edit.areas[1].effect.same_edit(&original_local.effect));
    let expected = edit.apply_areas(source.clone());
    let mut file = vec![];
    editable::write(&mut file, &source, &edit).unwrap();
    let (base, document) = editable::read(&file[..], &ctx).unwrap();
    assert_eq!(base, source);
    let mut recovery = vec![];
    editable::write_draft(&mut recovery, None, &edit).unwrap();
    let (base, draft) = editable::read_draft(&recovery[..], &ctx, Some(&source), true).unwrap();
    assert!(base.is_none());
    for mut restored in [document, draft] {
        assert_eq!(restored.active, 1);
        assert_eq!(restored.global_color(), Some((warm(), Some(warm()))));
        assert!(restored.areas[0].look == Some(preset));
        assert!(restored.areas[1].effect.same_edit(&original_local.effect));
        assert_eq!(restored.areas[1].name, "Subject");
        restored.change_scope(&ctx, true, true);
        assert!(restored.areas[0].full && restored.areas[0].locked);
        restored.change_scope(&ctx, false, true);
        assert_eq!(restored.areas.len(), 2);
        assert_eq!(restored.apply_areas(source.clone()), expected);
    }
}

fn wait_preview(ctx: &egui::Context, edit: &mut CropSelection) -> egui::ColorImage {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(frame) = edit.color_preview(ctx) {
            return frame.image;
        }
        assert!(
            Instant::now() < until,
            "timed out waiting for a matching preview"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn palette(
    ctx: &egui::Context,
    session: &mut Session,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(405., 790.))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| session.controls(ui, &mut None));
        },
    )
}

fn click(ctx: &egui::Context, edit: &mut CropSelection, label: &str) {
    let session = edit.color.palette.as_mut().unwrap();
    let out = palette(ctx, session, vec![]);
    let pos = command_position(&out, label)
        .or_else(|| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    palette(ctx, session, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        palette(
            ctx,
            session,
            vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
}

#[test]
fn auto_adjustments_histogram_and_clipping_reanalyse_the_active_mask_when_moved() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let source = RgbaImage::from_fn(64, 64, |x, _| {
        let level = if x < 32 { 48 } else { 255 };
        Rgba([level, level, level, 255])
    });
    let mut edit = workspace(&ctx, &source);
    let read = |edit: &mut CropSelection, expected: &str, occupied: &[usize]| {
        wait_preview(&ctx, edit);
        let out = palette(&ctx, edit.color.palette.as_mut().unwrap(), vec![]);
        let text = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(text.contains(&expected), "missing {expected} in {text:?}");
        // Each channel of this greyscale photo should have the same peaks.
        // Only pixels inside the current selection may contribute.
        let mut channels = 0;
        for shape in &out.shapes {
            if let egui::Shape::Path(path) = &shape.shape
                && path.points.len() == 128
            {
                let baseline = path
                    .points
                    .iter()
                    .map(|p| p.y)
                    .fold(f32::NEG_INFINITY, f32::max);
                let bins: Vec<_> = path
                    .points
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| (p.y < baseline).then_some(i))
                    .collect();
                assert_eq!(bins, occupied);
                channels += 1;
            }
        }
        assert_eq!(channels, 3);
    };
    click(&ctx, &mut edit, "Show clipping");
    click(&ctx, &mut edit, "RGB histogram");
    read(&mut edit, "Highlights  50.0%", &[24, 127]);
    edit.change_scope(&ctx, false, true);
    edit.areas[1].rect = Rect::from_min_max(Pos2::ZERO, pos2(0.5, 1.));
    read(&mut edit, "Highlights  0%", &[24]);
    edit.areas[1].rect = Rect::from_min_max(pos2(0.5, 0.), pos2(1., 1.));
    read(&mut edit, "Highlights  100.0%", &[127]);
    edit.areas[1].rect = Rect::from_min_max(Pos2::ZERO, pos2(0.5, 1.));
    read(&mut edit, "Highlights  0%", &[24]);
    click(&ctx, &mut edit, "Auto Enhance");
    let local = edit.color_session().unwrap().adjustments();
    assert_ne!(local, Adjustments::default());
    click(&ctx, &mut edit, "Auto Greyscale");
    assert_eq!(edit.color_session().unwrap().adjustments(), grey());
    edit.change_scope(&ctx, true, true);
    edit.recover_color(&ctx, Adjustments::default());
    read(&mut edit, "Highlights  50.0%", &[24, 127]);
    click(&ctx, &mut edit, "Auto Enhance");
    let full = edit.color_session().unwrap().adjustments();
    assert_ne!(full, local);
    assert_ne!(full, Adjustments::default());
    click(&ctx, &mut edit, "Auto Greyscale");
    assert_ne!(edit.color_session().unwrap().adjustments(), grey());
    assert_ne!(
        edit.color_session().unwrap().adjustments(),
        Adjustments::default()
    );
    let levels = edit.color_session().unwrap().adjustments();
    edit.recover_color(&ctx, levels);
    assert_ne!(edit.apply_areas(source.clone()), source);
}

#[test]
fn mixed_color_preview_and_inspector_match_apply_without_changing_history() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    edit.recover_color(&ctx, warm());
    edit.change_scope(&ctx, false, true);
    edit.recover_color(&ctx, grey());
    edit.areas[1].effect.shape = Shape::Ellipse;
    edit.begin_history();
    let result = edit.apply_areas(source);
    let expected = egui::ColorImage::from_rgba_unmultiplied([96, 64], result.as_raw());
    assert_eq!(wait_preview(&ctx, &mut edit), expected);
    let lens = &mut edit.color.palette.as_mut().unwrap().magnifier;
    lens.toggle();
    lens.place_at(pos2(280., 210.));
    let until = Instant::now() + Duration::from_secs(5);
    // The whole test image fits within the default 100% lens tile.
    loop {
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(560., 420.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let stage = ui.max_rect();
                    let image = Rect::from_center_size(stage.center(), vec2(480., 320.));
                    assert!(edit.paint_color_guides(
                        ui,
                        stage,
                        image,
                        egui::TextureId::Managed(999),
                        image.size()
                    ));
                });
            },
        );
        if out.textures_delta.set.iter().any(|(id, delta)| {
            let egui::ImageData::Color(image) = &delta.image;
            image.as_ref() == &expected
                && out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id==*id))
        }) {
            break;
        }
        assert!(
            Instant::now() < until,
            "the lens never displayed the composed pixels"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    edit.record_history(&ctx);
    assert!(!edit.can_step_area(false));
}
