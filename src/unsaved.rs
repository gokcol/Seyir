//! Keep the destination until the user has resolved edits to the current file.
use super::{EditableMetadata, Size, TransitionStyle, Viewer, egui, path_name};
use crate::i18n::tr;
use std::path::PathBuf;

pub(super) enum Destination {
    EditProject(PathBuf),
    Paste(std::sync::Arc<super::Decoded>),
    Image(PathBuf, TransitionStyle, bool),
    Folder(PathBuf, super::Visit),
    Travel(bool),
    Resume,
    Scope(super::browse::Scope, Option<PathBuf>),
    Grid(PathBuf, egui::Rect),
    Pair(PathBuf, PathBuf),
    Slideshow(Vec<PathBuf>),
    Remaining(PathBuf),
    Decision(super::culling::Decision, Option<PathBuf>),
    Unpick(PathBuf),
    Winner(PathBuf),
    Trash,
    TrashGroup(Vec<PathBuf>),
    Close,
}

// Applying a preview changes only the working image. On quit, wait until
// that edit finishes before asking what to do with the unsaved file.
#[derive(Clone, Copy)]
pub(super) enum PreviewExit {
    Confirm { quit: bool },
    Applying,
    Exporting { quit: bool },
}

impl Viewer {
    pub(super) fn metadata_changed(&self) -> bool {
        self.info.draft.as_ref().is_some_and(|draft| {
            self.info
                .loaded
                .as_ref()
                .and_then(|info| info.editable.as_ref())
                != Some(draft)
        })
    }

    pub(super) fn take_metadata_changes(&mut self) -> Option<EditableMetadata> {
        if self.metadata_changed() {
            self.info.draft.take()
        } else {
            None
        }
    }

    pub(super) fn image_changed(&self) -> bool {
        if self.project_current() {
            return false;
        }
        self.pasted()
            || !self.local_is_current()
                && self.picture.is_some()
                && (self.canvas.angle != 0. || self.has_pixel_edits())
    }

    pub(super) fn guard_edits(&mut self, destination: Destination) -> bool {
        if self.pending_leave.is_some()
            || self.saving_image
            || self.info.saving
            || self.editing_image
        {
            return true;
        }
        // A matching preview is not a safe copy if the project was moved,
        // removed or overwritten by another app while we had it open.
        if self.saved_project_changed() {
            self.report(Err(tr(super::edit_project::CHANGED).into()));
        } else if !(self.image_changed() || self.metadata_changed()) {
            return false;
        }
        if self.metadata_changed() && self.info.loaded.is_none() {
            self.read_info();
        }
        self.pending_leave = Some(destination);
        true
    }

    pub(super) fn has_preview_editor(&self) -> bool {
        self.crop.is_some()
            || self.perspective.is_some()
            || self.collage.is_some()
            || self
                .export
                .as_ref()
                .is_some_and(|o| matches!(o.kind, super::ExportKind::Resize))
    }

    pub(super) fn check_close(&mut self, ctx: &egui::Context) {
        if self.closing || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.image_dialog_open() || self.guard_edits(Destination::Close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.picker.is_none() && self.pending_leave.is_none() && self.has_preview_editor() {
            egui::Popup::close_all(ctx);
            self.preview_exit = Some(
                if self.collage.as_ref().is_some_and(|c| c.saving()) || self.saving_crops() {
                    PreviewExit::Exporting { quit: true }
                } else {
                    PreviewExit::Confirm { quit: true }
                },
            );
        } else if self.editing_image && (!self.image_dialog_open() || self.applying_areas()) {
            self.preview_exit = Some(PreviewExit::Applying);
        }
    }

    pub(super) fn confirming_preview(&self) -> bool {
        matches!(self.preview_exit, Some(PreviewExit::Confirm { .. }))
    }

    pub(super) fn finish_preview_exit(&mut self, ctx: &egui::Context, quit: bool) {
        self.preview_exit = None;
        if !quit && self.continue_project_open(ctx) {
            return;
        }
        self.crop = None;
        self.perspective = None;
        self.export = None;
        if let Some(editor) = &mut self.collage {
            editor.discard_draft();
            self.extras.draft = super::collage::recovery::latest();
        }
        self.collage = None;
        self.editing_image = false;
        if quit && !self.guard_edits(Destination::Close) {
            self.closing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // True asks the caller to use the editor's regular Apply or Save As path.
    pub(super) fn confirm_preview_exit(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        changed: bool,
        can_apply: bool,
    ) -> bool {
        use super::panel_ui::{Glyph, dialog_button, dialog_title};
        let quit = matches!(self.preview_exit, Some(PreviewExit::Confirm { quit: true }));
        if !changed {
            self.finish_preview_exit(ctx, quit);
            return false;
        }
        // Escape belongs to the prompt, even while egui is still moving it
        // above a floating palette. Never interpret it as Discard.
        if self.confirming_preview()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.preview_exit = None;
            return false;
        }
        self.preview_exit = Some(PreviewExit::Confirm { quit });
        let collage = self.collage.is_some();
        let separate = self.separate_crops();
        let mut apply = false;
        let mut discard = false;
        let modal = egui::Modal::new("pending-preview".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.ctx().move_to_top(ui.layer_id());
                ui.set_width((ctx.content_rect().width() - 56.).clamp(260., 390.));
                dialog_title(
                    ui,
                    if collage { Glyph::Grid } else { Glyph::Save },
                    "Unsaved changes",
                    Some(tr(title)),
                );
                ui.add_space(10.);
                crate::i18n::paragraph(
                    ui,
                    if collage {
                        "Save this collage before closing?"
                    } else if separate {
                        "Save these crops before closing?"
                    } else {
                        "Apply your changes before closing?"
                    },
                    false,
                );
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    let (icon, label) = if collage {
                        (Glyph::Save, super::collage::SAVE_PROJECT)
                    } else if separate {
                        (Glyph::Save, "Save Crops…")
                    } else {
                        (Glyph::Check, "Apply")
                    };
                    apply = ui
                        .add_enabled_ui(can_apply, |ui| dialog_button(ui, icon, label, true))
                        .inner
                        .clicked();
                    discard = dialog_button(ui, Glyph::Reject, "Discard", false).clicked();
                    if dialog_button(ui, Glyph::Undo, "Keep editing", false).clicked() {
                        ui.close();
                    }
                });
            });
        if apply {
            self.preview_exit = if collage || separate {
                Some(PreviewExit::Exporting { quit })
            } else {
                quit.then_some(PreviewExit::Applying)
            };
        } else if discard {
            self.finish_preview_exit(ctx, quit);
        } else if modal.should_close() {
            self.preview_exit = None;
        }
        apply
    }

    pub(super) fn continue_leaving(&mut self, ctx: &egui::Context) {
        match self.pending_leave.take() {
            Some(Destination::EditProject(path)) => self.load_edit_project(ctx, path),
            Some(Destination::Paste(image)) => self.show_paste(ctx, image),
            Some(Destination::Image(path, style, forward)) => self.load_file(path, style, forward),
            Some(Destination::Resume) => self.resume_review(),
            Some(Destination::Travel(forward)) => self.finish_travel(forward),
            Some(Destination::Folder(path, visit)) => self.finish_folder_visit(path, visit),
            Some(Destination::Scope(scope, first)) => {
                // A filter may leave this file in view. Resolve the previous draft
                // before the scan decides which matching image to display.
                if first.is_none()
                    && let Some(path) = self.file.clone()
                {
                    self.load_file(path, TransitionStyle::Instant, true);
                }
                if self.pasted() {
                    self.picture = None;
                    self.clear_image_edits();
                    self.canvas = Default::default();
                }
                self.apply_scope(scope, first);
            }
            Some(Destination::Remaining(first)) => self.start_remaining(first),
            Some(Destination::Decision(action, next)) => self.finish_decision(action, next),
            Some(Destination::Pair(a, b)) => self.compare_pair(a, b),
            Some(Destination::Slideshow(paths)) => self.play_selection(ctx, paths),
            Some(Destination::Grid(path, rect)) => self.select_grid(path, rect),
            Some(Destination::Unpick(next)) => self.apply_pick(Some(next)),
            Some(Destination::Winner(path)) => self.pin_winner(path),
            Some(Destination::TrashGroup(paths)) => self.trash_group(ctx, paths),
            Some(Destination::Trash) => self.trash_current(ctx),
            Some(Destination::Close) => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    pub(super) fn cancel_leaving(&mut self) {
        if self.pending_leave.take().is_some()
            && let Some(show) = &mut self.slideshow
        {
            show.paused = true;
        }
    }

    pub(super) fn unsaved_prompt(&mut self, ctx: &egui::Context) {
        use super::panel_ui::{ActionButton, Glyph, dialog_button, dialog_title};
        let Some(destination) = &self.pending_leave else {
            return;
        };
        if self.picker.is_some() {
            return;
        }
        let trash = matches!(destination, Destination::Trash | Destination::TrashGroup(_));
        let metadata = self.metadata_changed();
        let busy = self.saving_image || self.info.saving;
        let mut project = false;
        let mut editable = false;
        let mut local = false;
        let mut discard = false;
        let mut save = false;
        let mut copy = false;
        let response = egui::Modal::new("unsaved-edits".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(260., 380.));
                if busy {
                    ui.disable();
                }
                dialog_title(
                    ui,
                    Glyph::Save,
                    "Unsaved changes",
                    self.file
                        .as_deref()
                        .or_else(|| self.edit_project.as_ref().map(|doc| doc.path.as_path()))
                        .map(path_name)
                        .as_deref(),
                );
                ui.add_space(10.);
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Saving…"));
                    });
                    return;
                }
                if metadata {
                    crate::i18n::paragraph(
                        ui,
                        if self.image_changed() {
                            "Save metadata first, then review the image edits. Discard drops both."
                        } else {
                            "Save the changes to this image’s metadata?"
                        },
                        false,
                    );
                } else if trash {
                    crate::i18n::paragraph(
                        ui,
                        "Save a copy of your edits before moving the original to Trash?",
                        false,
                    );
                } else {
                    crate::i18n::paragraph(ui, "Save your edits before leaving this image?", false);
                    if self.can_save_image() {
                        crate::i18n::paragraph(
                            ui,
                            "Save replaces the original and may remove format-specific metadata.",
                            true,
                        );
                    }
                }
                if self.error {
                    ui.colored_label(ui.visuals().error_fg_color, &self.status);
                }
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    if metadata {
                        save = ui
                            .add_enabled(
                                self.info.loaded.is_some(),
                                ActionButton::new(Glyph::Save, "Save metadata").active(true),
                            )
                            .clicked();
                    } else {
                        // Keep changes to a restored version in that same document.
                        // Saving the rendered PNG alone loses the editable steps.
                        let linked = !trash
                            && self.resume_local_edit()
                            && super::view_tools::Tool::SaveEditable.enabled(self);
                        if linked {
                            editable = ui
                                .add(
                                    ActionButton::new(Glyph::Save, "Save Editable Version")
                                        .active(true),
                                )
                                .on_hover_text(tr(super::edit_project::WARNING))
                                .clicked();
                        }
                        if self.can_save_project() {
                            project = ui
                                .add(
                                    ActionButton::new(Glyph::Save, super::edit_project::SAVE)
                                        .active(!linked),
                                )
                                .on_hover_text(tr(super::edit_project::WARNING))
                                .clicked();
                        }
                        if !trash && self.can_save_local() {
                            local = ui
                                .add(ActionButton::new(Glyph::Save, "Save Edited Version"))
                                .clicked();
                        }
                        let replace = !trash && self.can_save_image();
                        if replace {
                            save = dialog_button(ui, Glyph::Save, "Save", true).clicked();
                        }
                        copy = dialog_button(ui, Glyph::Export, "Save As…", !replace).clicked();
                    }
                    discard = ui
                        .add(ActionButton::new(Glyph::Reject, "Discard"))
                        .clicked();
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                });
            });
        if busy {
            return;
        }
        if editable {
            self.editable_version(ctx, true);
        } else if project {
            self.pick(super::PickKind::EditSave);
        } else if local {
            self.local_version(ctx, true)
        } else if discard {
            self.continue_leaving(ctx);
        } else if save && metadata {
            self.write_metadata(ctx);
        } else if save && let Some(image) = self.output_image() {
            self.write_original(ctx, image);
        } else if copy && let Some(image) = self.output_image() {
            self.pick_export_path(image, Size::Original, Default::default());
        } else if response.should_close() {
            self.cancel_leaving();
        }
    }

    pub(super) fn metadata_saved(&mut self, ctx: &egui::Context) {
        if self.pending_leave.is_some() && !self.image_changed() && !self.saved_project_changed() {
            self.continue_leaving(ctx);
        }
    }
}
