//! A chronological view over the existing bounded undo/redo stacks. A history
//! row names the operation that led to that state, even after its pixels swap.
use super::{EditHistory, EditStep, Operation, Viewer, egui};
use crate::i18n::tr;
use crate::viewer::panel_ui::{self, ActionButton, Glyph};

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
        }
    }

    pub(in crate::viewer) fn show_history(&mut self, ctx: &egui::Context) {
        if !self.history_open() {
            return;
        }
        let history = &self.edit_history;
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
                    Some(tr("Choose a step to return to it.")),
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 160.).clamp(80., 360.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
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
        if let Some(index) = target {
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
