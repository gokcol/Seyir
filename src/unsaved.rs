//! Keep the destination until the user has resolved edits to the current file.
use super::{EditableMetadata, Size, TransitionStyle, Viewer, egui, path_name};
use crate::i18n::tr;
use std::path::PathBuf;

pub(super) enum Destination {
    Image(PathBuf, TransitionStyle, bool),
    Folder(PathBuf),
    Scope(super::browse::Scope, Option<PathBuf>),
    Grid(PathBuf, egui::Rect),
    Decision(super::culling::Decision, Option<PathBuf>),
    Unpick(PathBuf),
    Winner(PathBuf),
    Trash,
    Close,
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

    fn image_changed(&self) -> bool {
        !self.local_is_current()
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
        if self.file.is_none() || !(self.image_changed() || self.metadata_changed()) {
            return false;
        }
        if self.metadata_changed() && self.info.loaded.is_none() {
            self.read_info();
        }
        self.pending_leave = Some(destination);
        true
    }

    pub(super) fn check_close(&mut self, ctx: &egui::Context) {
        if !self.closing
            && ctx.input(|i| i.viewport().close_requested())
            && (self.image_dialog_open() || self.guard_edits(Destination::Close))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    pub(super) fn continue_leaving(&mut self, ctx: &egui::Context) {
        match self.pending_leave.take() {
            Some(Destination::Image(path, style, forward)) => self.load_file(path, style, forward),
            Some(Destination::Folder(path)) => self.load_folder(path),
            Some(Destination::Scope(scope, first)) => {
                // A filter may leave this file in view. Resolve the previous draft
                // before the scan decides which matching image to display.
                if first.is_none()
                    && let Some(path) = self.file.clone()
                {
                    self.load_file(path, TransitionStyle::Instant, true);
                }
                self.apply_scope(scope, first);
            }
            Some(Destination::Decision(action, next)) => self.finish_decision(action, next),
            Some(Destination::Grid(path, rect)) => self.select_grid(path, rect),
            Some(Destination::Unpick(next)) => self.apply_pick(Some(next)),
            Some(Destination::Winner(path)) => self.pin_winner(path),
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
        let trash = matches!(destination, Destination::Trash);
        let metadata = self.metadata_changed();
        let busy = self.saving_image || self.info.saving;
        let mut local = false;
        let mut discard = false;
        let mut save = false;
        let mut copy = false;
        let response = egui::Modal::new("unsaved-edits".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(260., 380.));
                dialog_title(
                    ui,
                    Glyph::Save,
                    "Unsaved changes",
                    self.file.as_deref().map(path_name).as_deref(),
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
                        if !trash {
                            local = ui
                                .add(ActionButton::new(Glyph::Save, "Save local version"))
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
        if local {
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
        if self.pending_leave.is_some() && !self.image_changed() {
            self.continue_leaving(ctx);
        }
    }
}
