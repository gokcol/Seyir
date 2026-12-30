//! A chronological view over the existing bounded undo/redo stacks. A history
//! row names the operation that led to that state, even after its pixels swap.
use super::{Arc, Size, steps::Chain};
use super::{EditHistory, EditStep, Operation, Viewer, egui};
use crate::{crop::editable::Step, i18n::tr};

use crate::viewer::panel_ui::{self, ActionButton, Glyph};

enum Change {
    Edit(usize),
    Remove(usize),
    Apply(usize, Arc<Operation>),
}

fn step_rows(
    ui: &mut egui::Ui,
    chain: &Chain,
    editing: &mut Option<(usize, Operation)>,
) -> Option<Change> {
    let mut change = None;
    for (index, step) in chain.steps.iter().enumerate() {
        ui.push_id(index, |ui| {
            let (icon, name, details) = match step.operation() {
                None => (Glyph::Light, "Adjust Image", String::new()),
                Some(op) => (
                    match op {
                        Operation::Rotate(_) => Glyph::TurnRight,
                        Operation::Crop(..) => Glyph::Crop,
                        Operation::Flip(_) => Glyph::Swap,
                        Operation::Resize(_) => Glyph::Resize,
                        Operation::Perspective(_) => Glyph::Polygon,
                        _ => Glyph::Color,
                    },
                    op.label(),
                    match op {
                        Operation::Rotate(a) => format!("{a:.1}°"),
                        Operation::Resize(Size::Percent(p)) => format!("{p}%"),
                        Operation::Resize(Size::Fit { width, height }) => {
                            format!("{width} × {height}")
                        }
                        _ => String::new(),
                    },
                ),
            };
            ui.horizontal(|ui| {
                ui.label(format!("{}.", index + 1));
                let title = if details.is_empty() {
                    tr(name).to_owned()
                } else {
                    format!("{} · {details}", tr(name))
                };
                let width = ui.available_width() - ActionButton::height(ui.ctx()) - 12.;
                ui.allocate_ui(egui::vec2(width, ActionButton::height(ui.ctx())), |ui| {
                    if ui.add(ActionButton::row(icon, &title)).clicked() {
                        match step.operation() {
                            Some(
                                op @ (Operation::Rotate(_)
                                | Operation::Resize(_)
                                | Operation::Flip(_)),
                            ) => *editing = Some((index, op.clone())),
                            _ => change = Some(Change::Edit(index)),
                        }
                    }
                });
                if ui
                    .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                    .clicked()
                {
                    change = Some(Change::Remove(index))
                }
            });
            if let Some((i, op)) = editing
                && *i == index
            {
                ui.horizontal_wrapped(|ui| {
                    match op {
                        Operation::Rotate(angle) => {
                            ui.add(egui::DragValue::new(angle).range(-360.0..=360.).suffix("°"));
                        }
                        Operation::Flip(h) => {
                            ui.selectable_value(h, true, tr("Flip Horizontal"));
                            ui.selectable_value(h, false, tr("Flip Vertical"));
                        }
                        Operation::Resize(Size::Fit { width, height }) => {
                            ui.add(egui::DragValue::new(width).range(1..=32768));
                            ui.label("×");
                            ui.add(egui::DragValue::new(height).range(1..=32768).suffix(" px"));
                        }
                        Operation::Resize(size) => {
                            if *size == Size::Original {
                                *size = Size::Percent(100)
                            }
                            if let Size::Percent(p) = size {
                                ui.add(egui::DragValue::new(p).range(1..=3200).suffix("%"));
                            }
                        }
                        _ => {}
                    };
                    if ui
                        .add(ActionButton::new(Glyph::Check, "Apply").primary())
                        .clicked()
                    {
                        change = Some(Change::Apply(index, Arc::new(op.clone())))
                    }
                });
            }
        });
    }
    change
}

impl Operation {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Color(_) => "Light & Color",
            Self::Filter { .. } => "Filters",
            Self::Rotate(_) => "Rotation",
            Self::Resize(_) => "Resize Image",
            Self::Flip(true) => "Flip Horizontal",
            Self::Flip(false) => "Flip Vertical",
            Self::Crop(..) => "Crop Image",
            Self::Perspective(_) => "Perspective",
        }
    }
}

impl EditHistory {
    fn rows(&self) -> impl DoubleEndedIterator<Item = &'static str> + '_ {
        let first = if self.truncated {
            "Earlier edits"
        } else {
            "Original"
        };
        let steps = self.undo.iter().chain(self.redo.iter().rev());
        std::iter::once(first).chain(steps.map(|step| match step {
            EditStep::Rotation(_) => "Rotation",
            EditStep::Pixels { label, .. } => *label,
        }))
    }
}

impl Viewer {
    pub(in crate::viewer) fn history_open(&self) -> bool {
        self.edit_history.history_open
    }

    pub(in crate::viewer) fn open_history(&mut self, ctx: &egui::Context) {
        if self.can_transform_image() {
            self.stop_slideshow(ctx);
            self.edit_history.finish_rotation(self.canvas.angle);
            self.edit_history.history_open = true;
            self.edit_history.project_tab = false;
            self.edit_history.revise = None;
        }
    }

    pub(in crate::viewer) fn open_project_steps(&mut self, ctx: &egui::Context) {
        self.open_history(ctx);
        self.edit_history.project_tab = true;
    }
    pub(in crate::viewer) fn show_history(&mut self, ctx: &egui::Context) {
        if !self.history_open() {
            return;
        }
        let chain = if self.edit_history.project.is_some() || self.canvas.angle != 0. {
            self.project_sequence()
        } else {
            None
        };
        let mut change = None;
        let history = &mut self.edit_history;
        let current = history.undo.len();
        let mut target = None;
        let modal = egui::Modal::new("edit-history".into())
            .frame(crate::theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 48.).clamp(240., 358.));
                panel_ui::dialog_title(
                    ui,
                    Glyph::Undo,
                    "Edit History",
                    if history.project_tab {
                        None
                    } else {
                        Some(tr("Choose a step to return to it."))
                    },
                );
                if chain.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut history.project_tab, false, tr("Edit History"));
                        ui.selectable_value(&mut history.project_tab, true, tr("Project steps"));
                    });
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(
                        (ctx.content_rect().height() - if chain.is_some() { 215. } else { 160. })
                            .clamp(70., 360.),
                    )
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if let Some(chain) = &chain
                            && history.project_tab
                        {
                            change = step_rows(ui, chain, &mut history.revise);
                            return;
                        }
                        let last = current + history.redo.len();
                        for (index, label) in (0..=last).rev().zip(history.rows().rev()) {
                            let (icon, key) = match index.cmp(&current) {
                                std::cmp::Ordering::Equal => (Glyph::Check, tr("Current")),
                                std::cmp::Ordering::Less => (Glyph::Undo, ""),
                                std::cmp::Ordering::Greater => (Glyph::Redo, ""),
                            };
                            let row = ActionButton::row(icon, tr(label))
                                .key(key)
                                .active(index == current);
                            if ui.add(row).clicked() {
                                target = Some(index);
                            }
                        }
                    });
                ui.separator();
                panel_ui::close_footer(ui);
            });
        if let (Some(mut chain), Some(change)) = (chain, change) {
            match change {
                Change::Edit(i) => self.render_steps(ctx, chain, Some(i)),
                Change::Remove(i) => {
                    Arc::make_mut(&mut chain.steps).remove(i);
                    self.revise_project(ctx, chain)
                }
                Change::Apply(i, op) => {
                    Arc::make_mut(&mut chain.steps)[i] = Step::Transform(op);
                    self.revise_project(ctx, chain)
                }
            }
        } else if let Some(index) = target {
            self.edit_history.history_open = false;
            self.traverse_edit_history(index > current, index.abs_diff(current));
        } else if modal.should_close() {
            self.edit_history.history_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Decoded, load_texture};
    use std::sync::Arc;

    #[test]
    fn transform_controls_fit_compact_windows_in_every_language() {
        let ctx = egui::Context::default();
        let chain = Chain {
            source: Arc::new(Decoded {
                pixels: image::RgbaImage::new(5, 10),
                format: "PNG".into(),
            }),
            steps: Arc::new(vec![
                Step::transform(Operation::Resize(Size::Fit {
                    width: 10000,
                    height: 20000,
                })),
                Step::transform(Operation::Rotate(90.)),
                Step::transform(Operation::Flip(false)),
            ]),
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(374., 400.));
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            for dark in [true, false] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                ctx.data_mut(|d| d.insert_temp("touch-ui".into(), dark));
                for (i, step) in chain.steps.iter().enumerate() {
                    let mut edited = Some((i, step.operation().unwrap().clone()));
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                assert!(step_rows(ui, &chain, &mut edited).is_none());
                                assert!(
                                    screen.contains_rect(ui.min_rect()),
                                    "{lang:?} {:?}",
                                    ui.min_rect()
                                );
                            });
                        },
                    );
                }
            }
        }
    }

    #[test]
    fn edit_history_marks_truncated_start_and_limits_stack() {
        let mut history = EditHistory::default();
        for i in 0..72 {
            history.record(EditStep::Rotation(i as f32));
        }
        assert_eq!(history.undo.len(), 64);
        assert_eq!(history.rows().next(), Some("Earlier edits"));
    }

    #[test]
    fn edit_history_jumps_across_rotations_and_images_and_clears_branches() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(6, 4, |x, y| {
                image::Rgba([x as u8, y as u8, 42, 255])
            }),
            format: "PNG".into(),
        });
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            load_texture(&ctx, "original", &source.pixels),
        ));
        v.canvas.rotate_by(90.);
        v.finish_edit_controls(&ctx, 0., None);
        v.flip_image(&ctx, true);
        super::super::tests::settle(&mut v, &ctx);
        let flipped = v.picture.as_ref().unwrap().0.clone();
        v.flip_image(&ctx, false);
        super::super::tests::settle(&mut v, &ctx);
        let last = v.picture.as_ref().unwrap().0.clone();
        v.open_history(&ctx);
        let labels = ["Original", "Rotation", "Flip Horizontal", "Flip Vertical"];
        assert_eq!(v.edit_history.rows().collect::<Vec<_>>(), labels);
        super::super::click_dialog(&mut v, &ctx, Viewer::show_history, "Original");
        assert!(!v.history_open());
        assert!(Arc::ptr_eq(&source, &v.picture.as_ref().unwrap().0));
        assert_eq!(v.canvas.angle, 0.);
        assert!(v.edit_history.can_redo() && !v.edit_history.can_undo());
        assert_eq!(v.edit_history.rows().collect::<Vec<_>>(), labels);
        v.open_history(&ctx);
        super::super::click_dialog(&mut v, &ctx, Viewer::show_history, "Flip Horizontal");
        assert!(Arc::ptr_eq(&flipped, &v.picture.as_ref().unwrap().0));
        v.step_edit_history(true);
        assert!(Arc::ptr_eq(&last, &v.picture.as_ref().unwrap().0));
        v.step_edit_history(false);
        v.canvas.rotate_by(90.);
        v.finish_edit_controls(&ctx, 0., None);
        assert!(!v.edit_history.can_redo());
        assert_eq!(v.edit_history.rows().last(), Some("Rotation"));
    }
}
