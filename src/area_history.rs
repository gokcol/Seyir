//! Session-local history. Only the finished composition goes into viewer history.
use super::*;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

struct Snapshot {
    areas: Vec<Arc<Area>>,
    active: usize,
    photo_crop: Option<Rect>,
    drawing: Option<SelectionDraft>,
    ink: Option<area_draw::Ink>,
}

impl Snapshot {
    fn same_area(a: &Area, b: &Area) -> bool {
        a.layer == b.layer
            && a.full == b.full
            && a.name == b.name
            && a.locked == b.locked
            && a.rect == b.rect
            && a.visible == b.visible
            && a.effect.same_edit(&b.effect)
    }

    fn capture(editor: &CropSelection) -> Self {
        // Untouched areas (including their masks, text and effect stacks)
        // stay immutable across history steps. The live editor owns its copy.
        let previous = editor.history.active().current.as_ref();
        Self {
            areas: editor
                .areas
                .iter()
                .enumerate()
                .map(|(index, a)| {
                    if let Some(old) = previous.and_then(|s| s.areas.get(index))
                        && old.look == a.look
                        && Self::same_area(old, a)
                    {
                        return Arc::clone(old);
                    }
                    Arc::new(Area {
                        layer: a.layer.clone(),
                        full: a.full,
                        look: a.look,
                        name: a.name.clone(),
                        locked: a.locked,
                        rect: a.rect,
                        visible: a.visible,
                        effect: a.effect.history_copy(),
                    })
                })
                .collect(),
            active: editor.active,
            photo_crop: editor.photo_crop,
            drawing: editor.drawing.clone(),
            ink: editor.ink.clone(),
        }
    }

    fn matches(&self, editor: &CropSelection) -> bool {
        self.photo_crop == editor.photo_crop
            && self.drawing == editor.drawing
            && self.ink == editor.ink
            && self.areas.len() == editor.areas.len()
            && self
                .areas
                .iter()
                .zip(&editor.areas)
                .all(|(a, b)| Self::same_area(a, b))
    }

    fn bytes(
        &self,
        seen: &mut HashSet<egui::TextureId>,
        areas: &mut HashSet<*const Area>,
    ) -> usize {
        self.areas
            .iter()
            .filter(|a| areas.insert(Arc::as_ptr(a)))
            .map(|a| std::mem::size_of::<Area>() + a.name.len() + a.effect.history_bytes(seen))
            .sum()
    }
}

#[derive(Default)]
struct Timeline {
    undo: VecDeque<Snapshot>,
    current: Option<Snapshot>,
    redo: Vec<Snapshot>,
    typing: Option<egui::Id>,
}

impl Timeline {
    fn trim(&mut self) {
        // Bound older entries like the viewer, retaining at least the latest
        // step even if a single pasted photo exceeds the budget.
        let mut seen = HashSet::new();
        let mut areas = HashSet::new();
        self.current.as_ref().unwrap().bytes(&mut seen, &mut areas);
        let mut bytes = 0;
        let mut keep = 0;
        for state in self.undo.iter().rev().take(128) {
            bytes += state.bytes(&mut seen, &mut areas);
            if keep > 0 && bytes > 128 * 1024 * 1024 {
                break;
            }
            keep += 1;
        }
        self.undo.drain(..self.undo.len() - keep);
    }
}

#[derive(Default)]
pub(super) struct History {
    revision: u64,
    reopened: Option<Snapshot>,
    edits: Timeline,
    draft: Option<Timeline>,
}

impl History {
    pub(super) fn reset_draft(&mut self) {
        self.draft = None;
    }

    fn active(&self) -> &Timeline {
        self.draft.as_ref().unwrap_or(&self.edits)
    }

    fn active_mut(&mut self) -> &mut Timeline {
        self.draft.as_mut().unwrap_or(&mut self.edits)
    }
}

impl CropSelection {
    pub(crate) fn reopen_adjustments(&mut self) {
        self.history.reopened = Some(Snapshot::capture(self));
        self.toolbar.for_effect(&self.areas[self.active].effect);
    }

    pub(crate) fn recover_project(&mut self, saved: &Self) {
        // Preserve the on-disk composition as the Apply/Cancel baseline.
        // Undoing the recovery must also restore the last saved layer stack.
        self.history.reopened = Some(Snapshot::capture(saved));
        self.history.edits.undo.push_back(Snapshot::capture(saved));
        self.history.edits.current = Some(Snapshot::capture(self));
        self.inventory_open = saved.inventory_open;
        self.toolbar.for_effect(&self.areas[self.active].effect);
    }

    pub(crate) fn reopened(&self) -> bool {
        self.history.reopened.is_some()
    }

    pub(super) fn changed_since_apply(&self) -> Option<bool> {
        let base = self.history.reopened.as_ref()?;
        let relevant = |a: &&Area| {
            a.effect.inventory().next().is_some() || (!a.full && *a.layer != Layer::default())
        };
        let mut previous = base.areas.iter().map(Arc::as_ref).filter(relevant);
        let changed = self.areas.iter().filter(relevant).any(|b| {
            previous.next().is_none_or(|a| {
                a.layer != b.layer
                    || a.full != b.full
                    || a.visible != b.visible
                    || a.locked != b.locked
                    || a.rect != b.rect
                    || a.name != b.name
                    || !a.effect.same_adjustments(&b.effect)
            })
        });
        Some(base.photo_crop != self.photo_crop || changed || previous.next().is_some())
    }

    pub(crate) fn recovery_revision(&self) -> u64 {
        self.history.revision
    }

    pub(super) fn begin_history(&mut self) {
        if self.history.edits.current.is_none() {
            self.history.edits.current = Some(Snapshot::capture(self));
        }
    }

    // Opening a neutral target is navigation. Keep the redo branch and let
    // the first actual change be the next step, including after a scope swap.
    pub(super) fn navigate_scope(&mut self, change: impl FnOnce(&mut Self)) {
        let settled = self.history.draft.is_none()
            && self
                .history
                .edits
                .current
                .as_ref()
                .is_some_and(|s| s.matches(self));
        change(self);
        if settled {
            self.history.edits.current = Some(Snapshot::capture(self));
            self.history.edits.typing = None;
        }
    }

    pub(super) fn record_history(&mut self, ctx: &egui::Context) {
        // A polygon or pen session gets its own point/stroke history. Cancel
        // discards it. Done commits the entire result as one ordinary edit.
        if self.drawing.is_some() || self.ink.is_some() {
            if self.history.draft.is_none() {
                self.history.draft = Some(Timeline {
                    current: Some(Snapshot::capture(self)),
                    ..Default::default()
                });
            }
        } else {
            self.history.draft = None;
        }
        // Compare the final state on release, so dragging back to the start
        // neither creates a step nor destroys the redo branch.
        if ctx.input(|i| i.pointer.primary_down()) {
            return;
        }
        let typing = ctx
            .memory(|m| m.focused())
            .filter(|id| egui::TextEdit::load_state(ctx, *id).is_some());
        let history = self.history.active();
        let current = history.current.as_ref().unwrap();
        if current.matches(self) {
            let history = self.history.active_mut();
            history.current.as_mut().unwrap().active = self.active;
            if history.typing != typing {
                history.typing = None;
            }
            return;
        }
        self.history.revision += 1;
        let next = Snapshot::capture(self);
        let history = self.history.active_mut();
        let before = history.current.replace(next).unwrap();
        if typing.is_none() || typing != history.typing {
            history.undo.push_back(before);
        }
        history.typing = typing;
        history.redo.clear();
        history.trim();
        ctx.request_repaint();
    }

    pub(crate) fn can_step_area(&self, redo: bool) -> bool {
        let history = self.history.active();
        self.trim_editor.is_none()
            && if redo {
                !history.redo.is_empty()
            } else {
                !history.undo.is_empty()
            }
    }

    pub(crate) fn step_area(&mut self, ctx: &egui::Context, redo: bool) {
        if !self.can_step_area(redo) {
            return;
        }
        self.history.revision += 1;
        let history = self.history.active_mut();
        let previous = history.current.take().unwrap();
        let state = if redo {
            history.undo.push_back(previous);
            history.redo.pop().unwrap()
        } else {
            history.redo.push(previous);
            history.undo.pop_back().unwrap()
        };
        self.toolbar.clear_preview();
        self.inventory_menu.clear_targets();
        self.areas.clear();
        self.areas
            .extend(state.areas.iter().map(|a| a.as_ref().clone()));
        self.layer_move = None;
        self.active = state.active;
        self.photo_crop = state.photo_crop;
        self.drawing.clone_from(&state.drawing);
        self.ink.clone_from(&state.ink);
        self.reveal = Some(self.active);
        self.drag = None;
        self.modify = Default::default();
        self.edge_cache = None;
        self.vertex = None;
        self.last_polygon_click = None;
        self.sample = None;
        self.clean = false;
        self.compare = false;
        history.typing = None;
        history.current = Some(state);
        self.color.last_local = (!self.full_image()).then_some(self.active);
        self.toolbar.for_effect(&self.areas[self.active].effect);
        ctx.request_repaint();
    }

    // The Healing Brush also has a dedicated "Undo stroke" command. When
    // that stroke was the latest edit, preserve the same Redo path as Cmd-Z.
    pub(super) fn stroke_removed(&mut self, ctx: &egui::Context) {
        if self
            .history
            .edits
            .undo
            .back()
            .is_some_and(|before| before.matches(self))
        {
            self.step_area(ctx, false);
        }
    }

    pub(super) fn history_buttons(&mut self, ui: &mut egui::Ui, undo_label: &str) {
        let undo_label = if let Some(ink) = &self.ink
            && let Some(previous) = self
                .history
                .active()
                .undo
                .back()
                .and_then(|s| s.ink.as_ref())
            && previous.stroke_count() == ink.stroke_count()
        {
            "Undo"
        } else {
            undo_label
        };
        for (redo, icon, label) in [
            (false, Glyph::Undo, undo_label),
            (true, Glyph::Redo, "Redo"),
        ] {
            let (modifiers, key) = if !redo {
                (egui::Modifiers::COMMAND, egui::Key::Z)
            } else if cfg!(target_os = "macos") {
                (
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                )
            } else {
                (egui::Modifiers::COMMAND, egui::Key::Y)
            };
            let key = ui
                .ctx()
                .format_shortcut(&egui::KeyboardShortcut::new(modifiers, key));
            let button = ActionButton::new(icon, label).quiet();
            let compact = redo || label == "Undo" || button.width(ui) + 48. > ui.available_width();
            if ui
                .add_enabled(
                    self.can_step_area(redo),
                    button.compact(compact).key(if compact { &key } else { "" }),
                )
                .clicked()
            {
                self.step_area(ui.ctx(), redo);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::{Mode, Shape};
    use image::{Rgba, RgbaImage};

    #[test]
    fn history_shares_unchanged_areas_and_restores_independent_edits() {
        let ctx = egui::Context::default();
        let mut editor = CropSelection::new(0.);
        let base = RgbaImage::new(64, 64);
        editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Blur).unwrap());
        for _ in 1..64 {
            editor.add_area(true);
        }
        editor.begin_history();
        for i in 0..64 {
            editor.areas[i].name = format!("edit {i}");
            editor.record_history(&ctx);
        }
        let history = &editor.history.edits;
        let distinct: HashSet<_> = history
            .undo
            .iter()
            .chain(history.current.iter())
            .flat_map(|s| s.areas.iter().map(Arc::as_ptr))
            .collect();
        assert_eq!(distinct.len(), 128); // 64 base areas + 64 individual changes
        for _ in 0..64 {
            editor.step_area(&ctx, false);
        }
        assert!(editor.areas.iter().all(|a| a.name.is_empty()));
        for _ in 0..64 {
            editor.step_area(&ctx, true);
        }
        assert_eq!(editor.areas[63].name, "edit 63");
    }
    #[test]
    fn edit_area_history_many_polygon_inserts_round_trip_and_branch() {
        let ctx = egui::Context::default();
        let mut editor = CropSelection::new(0.);
        let base = RgbaImage::from_pixel(120, 90, Rgba([10, 20, 30, 255]));
        editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap());
        editor.begin_history();
        let mut states = vec![Snapshot::capture(&editor)];
        let mut checkpoint = |editor: &mut CropSelection| {
            editor.prepare_areas(&ctx, [120, 90]);
            editor.record_history(&ctx);
            states.push(Snapshot::capture(editor));
        };
        for n in 0..64 {
            if n != 0 {
                editor.add_area(true);
            }
            let area = &mut editor.areas[n];
            area.rect = Rect::from_center_size(
                pos2(0.36 + (n % 8) as f32 * 0.04, 0.36 + (n / 8) as f32 * 0.04),
                vec2(0.55, 0.55),
            );
            area.effect.shape = Shape::Polygon(vec![
                pos2(0., 0.),
                pos2(1., 0.1),
                pos2(0.8, 1.),
                pos2(0., 0.7),
            ]);
            area.effect.rotation = (n * 3) as f32;
            area.effect.paste(
                &ctx,
                Ok(RgbaImage::from_pixel(4, 3, Rgba([n as u8, 50, 200, 200]))),
            );
            checkpoint(&mut editor);
        }
        editor.reorder(63, 7);
        checkpoint(&mut editor);
        editor.areas[27].visible = false;
        checkpoint(&mut editor);
        editor.remove_area();
        checkpoint(&mut editor);
        editor.areas[7]
            .effect
            .set_crop(Rect::from_min_max(pos2(0., 0.), pos2(0.5, 1.)));
        checkpoint(&mut editor);
        editor.areas[7].effect.reset(&ctx);
        checkpoint(&mut editor);
        editor.photo_crop = Some(Rect::from_min_max(pos2(0.2, 0.1), pos2(0.7, 0.9)));
        checkpoint(&mut editor);
        let rendered = editor.apply_areas(base.clone());
        for state in states.iter().rev().skip(1) {
            assert!(editor.can_step_area(false));
            editor.step_area(&ctx, false);
            assert!(state.matches(&editor));
            assert_eq!(state.active, editor.active);
        }
        assert!(!editor.can_step_area(false));
        assert_eq!(editor.apply_areas(base.clone()), base);
        for state in states.iter().skip(1) {
            editor.step_area(&ctx, true);
            assert!(state.matches(&editor));
            assert_eq!(state.active, editor.active);
        }
        assert!(!editor.can_step_area(true));
        assert_eq!(editor.apply_areas(base.clone()), rendered);
        assert!(!editor.editable_copy().can_step_area(false));

        editor.step_area(&ctx, false);
        editor.activate(12);
        editor.prepare_areas(&ctx, [120, 90]);
        editor.record_history(&ctx);
        editor.paste(&ctx, Err("No image".into()));
        assert!(editor.can_step_area(true));
        editor.start_selection(SelectionMode::New, Tool::Polygon);
        editor.record_history(&ctx);
        editor.stop_selection(true);
        editor.record_history(&ctx);
        assert!(editor.can_step_area(true));
        editor.remove_area();
        editor.record_history(&ctx);
        assert!(!editor.can_step_area(true));
        editor.step_area(&ctx, false);
        assert_eq!(editor.active, 12);
        assert_eq!(editor.areas.len(), 63);
    }

    #[test]
    fn edit_area_history_heal_and_sampled_color_do_not_record_preview_refreshes() {
        let ctx = egui::Context::default();
        let mut editor = CropSelection::new(0.);
        let base = RgbaImage::from_pixel(64, 32, Rgba([40, 60, 100, 255]));
        editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Heal).unwrap());
        editor.begin_history();
        editor.areas[0].effect.stroke(pos2(0.5, 0.25), true);
        editor.areas[0].effect.stroke(pos2(0.5, 0.33), false);
        editor.record_history(&ctx);
        editor.prepare_areas(&ctx, [64, 32]);
        editor.record_history(&ctx);
        editor.step_area(&ctx, false);
        assert!(!editor.areas[0].effect.active());
        assert!(!editor.can_step_area(false));
        editor.step_area(&ctx, true);
        assert!(editor.areas[0].effect.active());
        editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Replace).unwrap());
        editor.begin_history();
        editor.sample = Some(pos2(0.5, 0.5));
        editor.pick_color(&ctx, &base);
        assert!(editor.areas[0].effect.active());
        editor.step_area(&ctx, false);
        assert!(!editor.areas[0].effect.active());
        editor.step_area(&ctx, true);
        assert!(editor.areas[0].effect.active());
    }
}
