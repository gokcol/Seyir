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

fn open_color(edit: &mut CropSelection, ctx: &egui::Context, full: bool) {
    edit.change_scope(ctx, full);
    edit.areas[edit.active]
        .effect
        .choose_tool(ctx, Mode::Color, full);
    edit.toolbar.open_adjust(true);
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
    open_color(&mut edit, &ctx, false);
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
fn inactive_adjustments_remain_editable_and_visiting_color_keeps_the_project_clean() {
    let ctx = egui::Context::default();
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    let effect = &mut edit.areas[0].effect;
    effect.choose_tool(&ctx, Mode::Replace, true);
    let mut record = serde_json::to_value(effect.save_effect().0).unwrap();
    let settings = &mut record["settings"];
    settings["disabled"] = true.into();
    settings["from"] = serde_json::json!([120, 40, 60]);
    settings["target"] = serde_json::json!([30, 170, 110]);
    *effect = effect
        .restore_effect(&ctx, serde_json::from_value(record.clone()).unwrap(), None)
        .unwrap();
    assert!(
        effect
            .inventory_note(0)
            .unwrap()
            .starts_with("#78283C → #1EAA6E")
    );
    edit.reopen_adjustments();
    edit.resume_full_color(&ctx);
    assert_eq!(edit.changed_since_apply(), Some(false));
    assert_eq!(edit.areas[0].effect.inventory().count(), 1);
    let effect = &mut edit.areas[0].effect;
    record["settings"]["tolerance"] = 87.into();
    *effect = effect
        .restore_effect(&ctx, serde_json::from_value(record).unwrap(), None)
        .unwrap();
    assert_eq!(edit.changed_since_apply(), Some(true));
    assert_eq!(edit.apply_areas(source.clone()), source);
    let mut project = Vec::new();
    editable::write(&mut project, &source, &edit).unwrap();
    let (_, restored) = editable::read(&project[..], &ctx).unwrap();
    assert!(
        restored.areas[0]
            .effect
            .inventory_note(0)
            .unwrap()
            .ends_with("87%")
    );
}

#[test]
fn replace_color_reopens_with_its_settings_and_reapplies_from_the_original() {
    let ctx = egui::Context::default();
    let source = RgbaImage::from_fn(96, 64, |x, y| {
        let [r, g, b] = match x {
            0..32 => [120, 40, 60],
            32..48 => [125, 45, 65],
            48..64 => [140, 60, 80],
            _ => [40, 210, 150],
        };
        Rgba([r, g, b, if y == 24 { 173 } else { 255 }])
    });
    for full in [true, false] {
        let mut edit = workspace(&ctx, &source);
        edit.change_scope(&ctx, full);
        let i = edit.active;
        if !full {
            edit.areas[i].rect = Rect::from_min_max(pos2(0.125, 0.125), pos2(0.875, 0.875));
        }
        edit.areas[i].effect.choose_tool(&ctx, Mode::Replace, full);
        edit.begin_history();
        edit.sample = Some(pos2(0.25, 0.5));
        edit.pick_color(&ctx, &source);

        // Set non-default controls through the serialized recipe, using the
        // same sampled input color the eyedropper put in the editor.
        let effect = &mut edit.areas[i].effect;
        let mut record = serde_json::to_value(effect.save_effect().0).unwrap();
        let settings = &mut record["settings"];
        assert_eq!(settings["from"], serde_json::json!([120, 40, 60]));
        settings["target"] = serde_json::json!([30, 170, 110]);
        settings["tolerance"] = serde_json::json!(3);
        settings["opacity"] = serde_json::json!(60);
        *effect = effect
            .restore_effect(&ctx, serde_json::from_value(record).unwrap(), None)
            .unwrap();
        edit.prepare_composition(&ctx, &source);
        let snapshot = edit.editable_copy();
        let applied = edit.apply_areas(source.clone());
        assert_eq!(applied[(24, 24)], Rgba([66, 118, 90, 173]));
        assert_ne!(applied[(36, 32)], source[(36, 32)]);
        assert_eq!(applied[(54, 32)], source[(54, 32)]);
        assert_eq!(applied[(0, 0)] != source[(0, 0)], full);

        let mut file = Vec::new();
        editable::write(&mut file, &source, &snapshot).unwrap();
        let (original, saved) = editable::read(&file[..], &ctx).unwrap();
        assert_eq!(original, source);
        for mut reopened in [snapshot, saved] {
            reopened.reopen_adjustments();
            assert_eq!(reopened.full_image(), full);
            assert_eq!(reopened.active, i);
            assert!(reopened.areas[i].effect.same_edit(&edit.areas[i].effect));
            assert_eq!(reopened.pending_crop([96, 64]), (false, None));
            assert_eq!(reopened.apply_areas(original.clone()), applied);

            // Sampling another color changes this action, without baking
            // the previous replacement into the pixels.
            reopened.begin_history();
            reopened.sample = Some(pos2(0.75, 0.5));
            reopened.pick_color(&ctx, &original);
            let revised = reopened.apply_areas(original.clone());
            assert_eq!(revised[(24, 24)], original[(24, 24)]);
            assert_eq!(revised[(72, 32)], Rgba([34, 186, 126, 255]));
            reopened.step_area(&ctx, false);
            assert_eq!(reopened.apply_areas(original.clone()), applied);
            reopened.step_area(&ctx, true);
            assert_eq!(reopened.apply_areas(original.clone()), revised);
            reopened.areas[i].effect.reset_tool(&ctx);
            assert!(reopened.pending_crop([96, 64]).1.is_some());
            assert_eq!(reopened.apply_areas(original.clone()), original);
        }
    }
}

#[test]
fn resetting_a_global_replacement_leaves_a_local_replacement_editable() {
    let ctx = egui::Context::default();
    let red = [180, 45, 50];
    let green = [40, 190, 80];
    let source = RgbaImage::from_fn(96, 64, |x, _| {
        let [r, g, b] = if x < 48 { red } else { green };
        Rgba([r, g, b, 255])
    });
    let mut edit = workspace(&ctx, &source);
    for (full, input) in [(true, red), (false, green)] {
        edit.change_scope(&ctx, full);
        let effect = &mut edit.areas[edit.active].effect;
        effect.choose_tool(&ctx, Mode::Replace, full);
        effect.pick(&ctx, input);
    }
    let applied = edit.apply_areas(source.clone());
    assert_ne!(applied[(0, 0)], source[(0, 0)]);
    assert_ne!(applied[(56, 32)], source[(56, 32)]);
    assert_eq!(applied[(95, 32)], source[(95, 32)]);

    let mut file = Vec::new();
    editable::write(&mut file, &source, &edit).unwrap();
    let (original, mut restored) = editable::read(&file[..], &ctx).unwrap();
    restored.reopen_adjustments();
    restored.change_scope(&ctx, true);
    assert_eq!(restored.apply_areas(original.clone()), applied);
    restored.areas[0].effect.reset_tool(&ctx);
    let local = restored.apply_areas(original.clone());
    assert_eq!(local[(0, 0)], source[(0, 0)]);
    assert_eq!(local[(56, 32)], applied[(56, 32)]);
    restored.change_scope(&ctx, false);
    assert!(
        restored.areas[restored.active]
            .effect
            .same_edit(&edit.areas[1].effect)
    );
    restored.areas[restored.active].effect.reset_tool(&ctx);
    assert_eq!(restored.apply_areas(original), source);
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
        open_color(&mut edit, &ctx, false);
        edit.recover_color(&ctx, warm());
        edit.change_scope(&ctx, true);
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
    edit.change_scope(&ctx, false);
    edit.record_history(&ctx);
    assert!(!edit.can_step_area(false));
    assert!(edit.can_step_area(true));
    assert_eq!(revision, edit.recovery_revision());
    edit.step_area(&ctx, true);
    assert_eq!(edit.apply_areas(source), expected);
}

#[test]
fn project_revises_one_area_without_baking_in_the_global_or_later_steps() {
    let ctx = egui::Context::default();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Calico.seyir");
    let source = photo();
    let mut edit = workspace(&ctx, &source);
    edit.recover_color(&ctx, warm());
    let global = edit.apply_areas(source.clone());
    open_color(&mut edit, &ctx, false);
    let area = &mut edit.areas[1];
    area.name = "Calico".into();
    area.rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
    area.effect.shape = Shape::Ellipse;
    area.effect.set_color(&ctx, warm());
    area.effect.add_step(&ctx, Mode::Sharpen);
    let before = edit.apply_areas(source.clone());
    editable::save_project(path.clone(), &source, &edit, false).unwrap();

    let (base, mut reopened) = editable::open_project(&path, &ctx).unwrap();
    reopened.reopen_adjustments();
    assert_eq!(reopened.apply_areas(base.clone()), before);
    reopened.areas[1].effect.select_step(&ctx, 0);
    assert_eq!(reopened.changed_since_apply(), Some(false));
    reopened.areas[1].effect.set_color(&ctx, grey());
    assert_eq!(reopened.changed_since_apply(), Some(true));
    editable::save_project(path.clone(), &base, &reopened, true).unwrap();
    let (base, saved) = editable::open_project(&path, &ctx).unwrap();
    assert_eq!(base, source);
    assert!(saved.areas[0].effect.same_edit(&edit.areas[0].effect));
    let local = &saved.areas[1];
    assert_eq!(local.name, "Calico");
    assert_eq!(local.rect, edit.areas[1].rect);
    assert!(local.effect.shape == Shape::Ellipse);
    assert_eq!(local.effect.color(), grey());
    assert!(
        local
            .effect
            .inventory()
            .map(|(_, mode, _)| mode)
            .eq([Mode::Color, Mode::Sharpen])
    );
    let after = saved.apply_areas(base);
    assert_ne!(after[(48, 32)], before[(48, 32)]);
    for p in [(0, 0), (24, 16), (90, 60)] {
        assert_eq!(after[p], global[p]);
    }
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
    open_color(&mut edit, &ctx, false);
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
    open_color(&mut edit, &ctx, true);
    edit.record_history(&ctx);
    assert!(edit.full_image());
    assert_eq!(edit.global_color(), Some((warm(), None)));
    open_color(&mut edit, &ctx, false);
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
    open_color(&mut edit, &ctx, true);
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
    open_color(&mut edit, &ctx, false);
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
        restored.change_scope(&ctx, true);
        assert!(restored.areas[0].full && restored.areas[0].locked);
        restored.change_scope(&ctx, false);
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
    open_color(&mut edit, &ctx, false);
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
    open_color(&mut edit, &ctx, true);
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
    open_color(&mut edit, &ctx, false);
    edit.recover_color(&ctx, grey());
    edit.areas[1].effect.shape = Shape::Ellipse;
    edit.begin_history();
    let result = edit.apply_areas(source);
    assert_preview_and_lens(&ctx, &mut edit, &result);
    edit.record_history(&ctx);
    assert!(!edit.can_step_area(false));
}

fn assert_preview_and_lens(ctx: &egui::Context, edit: &mut CropSelection, result: &RgbaImage) {
    let expected = egui::ColorImage::from_rgba_unmultiplied([96, 64], result.as_raw());
    assert_eq!(wait_preview(ctx, edit), expected);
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
    edit.color.palette.as_mut().unwrap().magnifier.close();
}

#[test]
fn manual_levels_and_curves_work_in_either_scope_and_survive_reopening() {
    let levels: Adjustments =
        serde_json::from_str(r#"{"levels":{"black":12,"gamma":125,"white":230}}"#).unwrap();
    let curve: Adjustments =
        serde_json::from_str(r#"{"curve":[[0,0],[64,36],[128,166],[192,218],[255,255]]}"#).unwrap();
    // The stored look retains its original handles and endpoints. The active
    // settings represent that look at half strength.
    let strong_curve = serde_json::json!({"curve":[[0,0],[64,8],[128,204],[192,244],[255,255]]});
    let strong_levels = serde_json::json!({"levels":{"black":24,"gamma":150,"white":205}});
    assert_tone_round_trip([
        (levels, curve, strong_curve),
        (curve, levels, strong_levels),
    ]);
}

#[test]
fn equalize_and_channel_mixer_work_in_either_scope_and_survive_reopening() {
    let equalize: Adjustments = serde_json::from_str(r#"{"equalize":50}"#).unwrap();
    let mixer: Adjustments =
        serde_json::from_str(r#"{"mixer":{"rgb":[[65,-5,40],[10,90,0],[25,0,75]]}}"#).unwrap();
    let strong_mixer = serde_json::json!({
        "mixer":{"rgb":[[30,-10,80],[20,80,0],[50,0,50]]}
    });
    let strong_equalize = serde_json::json!({"equalize":100});
    assert_tone_round_trip([
        (equalize, mixer, strong_mixer),
        (mixer, equalize, strong_equalize),
    ]);
}

fn assert_tone_round_trip(cases: [(Adjustments, Adjustments, serde_json::Value); 2]) {
    let ctx = egui::Context::default();
    let source = photo();
    for (global, local, recipe) in cases {
        let mut edit = workspace(&ctx, &source);
        edit.begin_history();
        edit.recover_color(&ctx, global);
        edit.record_history(&ctx);
        let base = edit.apply_areas(source.clone());
        assert_ne!(base, source);
        assert_preview_and_lens(&ctx, &mut edit, &base);

        open_color(&mut edit, &ctx, false);
        let rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
        edit.areas[1].rect = rect;
        edit.areas[1].effect.shape = Shape::Ellipse;
        edit.record_history(&ctx);
        let look: Look = serde_json::from_value(serde_json::json!({
            "recipe":recipe, "filter":null, "strength":50
        }))
        .unwrap();
        assert!(look.matches(local));
        edit.recover_color(&ctx, local);
        edit.areas[1].look = Some(look);
        edit.record_history(&ctx);
        let mixed = edit.apply_areas(source.clone());
        let selected = edit.areas[1].effect.color_sample(&source, rect);
        for (x, y, p) in mixed.enumerate_pixels() {
            assert_eq!(p[3], source[(x, y)][3]);
            if selected[(x, y)][3] == 0 {
                assert_eq!(*p, base[(x, y)], "leak at {x},{y}");
            }
        }
        assert_ne!(mixed[(48, 32)], base[(48, 32)]);
        assert_preview_and_lens(&ctx, &mut edit, &mixed);
        edit.step_area(&ctx, false);
        assert_eq!(edit.apply_areas(source.clone()), base);
        assert!(edit.areas[1].effect.shape == Shape::Ellipse);
        assert!(edit.areas[1].look.is_none());
        edit.step_area(&ctx, true);
        assert_eq!(edit.apply_areas(source.clone()), mixed);
        assert!(edit.areas[1].look == Some(look));

        let mut bytes = vec![];
        editable::write(&mut bytes, &source, &edit).unwrap();
        let (original, mut restored) = editable::read(&bytes[..], &ctx).unwrap();
        assert_eq!(restored.global_color(), Some((global, None)));
        assert_eq!(restored.active, 1);
        assert_eq!(restored.areas[1].effect.color(), local);
        assert!(restored.areas[1].look == Some(look));
        assert_eq!(restored.apply_areas(original.clone()), mixed);
        restored.reopen_adjustments();
        assert_eq!(restored.changed_since_apply(), Some(false));
        restored.areas[1].effect.reset_tool(&ctx);
        assert_eq!(restored.changed_since_apply(), Some(true));
        assert_eq!(restored.apply_areas(original), base);
    }
}

#[test]
fn vignette_positive_darkens_negative_brightens_only_the_target_edges() {
    let ctx = egui::Context::default();
    let source = RgbaImage::from_pixel(96, 64, Rgba([128, 128, 128, 255]));
    for full in [true, false] {
        let mut edit = workspace(&ctx, &source);
        let edge = if full {
            (0, 0)
        } else {
            open_color(&mut edit, &ctx, false);
            edit.areas[1].rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
            (24, 16)
        };
        for amount in [80, -80] {
            let value = serde_json::from_value(serde_json::json!({"vignette":amount})).unwrap();
            edit.recover_color(&ctx, value);
            let output = edit.apply_areas(source.clone());
            assert_eq!(output[(48, 32)], source[(48, 32)]);
            if amount > 0 {
                assert!(output[edge][0] < 128);
            } else {
                assert!(output[edge][0] > 128);
            }
            if !full {
                assert_eq!(output[(0, 0)], source[(0, 0)]);
            }
        }
    }
}
