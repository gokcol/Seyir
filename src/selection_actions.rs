//! Commands always take a snapshot in visible grid order, independent of saved Picks.
use super::{ActionButton, Destination, Entry, Glyph, Grid, TransitionStyle, Viewer, egui, tr};
use crate::{
    file_ops::Transfer,
    viewer::{collage, files::FileAction},
};
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(in crate::viewer) enum Action {
    Compare,
    Collage,
    Export,
    Metadata,
    Mark,
    Manage(FileAction),
    Clear,
}

impl Grid {
    pub(super) fn paths(&self, entries: &[Entry]) -> Vec<PathBuf> {
        self.selection
            .indices
            .iter()
            .map(|&i| entries[self.index(i)].path.clone())
            .collect()
    }
    pub(super) fn bar(&self, ctx: &egui::Context, all_picked: bool, files: bool) -> Option<Action> {
        let count = self.selection.indices.len();
        if count == 0 {
            return None;
        }
        let mut action = None;
        let width = ctx.content_rect().width();
        let touch = crate::theme::touch(ctx);
        let metadata = files
            && width >= if touch { 550. } else { 460. }
            && self.groups.dates.undated_selection(&self.selection);
        let reserved = if metadata { 410. } else { 360. };
        egui::Area::new("grid-actions".into())
            .order(egui::Order::Middle)
            .anchor(egui::Align2::CENTER_BOTTOM, [0., -12.])
            .movable(false)
            .show(ctx, |ui| {
                crate::theme::floating(ctx)
                    .corner_radius(16)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().interact_size.y = 32.;
                        ui.horizontal(|ui| {
                            let tone = ui.visuals().selection.stroke.color;
                            ui.add_space(4.);
                            ui.colored_label(tone, egui::RichText::new(count.to_string()).strong())
                                .on_hover_text(tr("Selection"));
                            ui.separator();
                            let mut add = |glyph, label, kind, primary: bool, available: bool| {
                                let btn = ActionButton::new(glyph, label);
                                let compact = !primary || btn.width(ui) > (width - reserved) / 3.;
                                if ui
                                    .add_enabled(available, btn.compact(compact).active(primary))
                                    .clicked()
                                {
                                    action = Some(kind);
                                }
                            };
                            if (2..=6).contains(&count) {
                                add(Glyph::Swap, "Compare", Action::Compare, true, true);
                            }
                            if (2..=collage::LIMIT).contains(&count) {
                                add(Glyph::Collage, "Collage", Action::Collage, true, true);
                            } else if (collage::LIMIT + 1..=collage::WALL_LIMIT).contains(&count) {
                                add(Glyph::Grid, collage::WALL, Action::Collage, true, true);
                            }
                            add(Glyph::Export, "Batch export…", Action::Export, true, true);
                            if metadata {
                                add(
                                    Glyph::Info,
                                    "Metadata & Privacy",
                                    Action::Metadata,
                                    false,
                                    true,
                                );
                            }
                            add(
                                Glyph::Check,
                                if all_picked { "Unpick" } else { "Pick" },
                                Action::Mark,
                                false,
                                true,
                            );
                            add(
                                Glyph::Copy,
                                "Copy File to Folder…",
                                Action::Manage(FileAction::Transfer(Transfer::Copy)),
                                false,
                                true,
                            );
                            add(
                                Glyph::Folder,
                                "Move to…",
                                Action::Manage(FileAction::Transfer(Transfer::Move)),
                                false,
                                files,
                            );
                            add(
                                Glyph::Rename,
                                "Rename…",
                                Action::Manage(FileAction::Rename),
                                false,
                                files,
                            );
                            add(
                                Glyph::Trash,
                                "Move to Trash",
                                Action::Manage(FileAction::Trash),
                                false,
                                files,
                            );
                            ui.separator();
                            if ui
                                .add(
                                    ActionButton::new(Glyph::Close, "Clear selection")
                                        .compact(true),
                                )
                                .clicked()
                            {
                                action = Some(Action::Clear);
                            }
                        });
                    });
            });
        action
    }
}
impl Viewer {
    pub(in crate::viewer) fn selection_action(
        &mut self,
        ctx: &egui::Context,
        action: Action,
        paths: Vec<PathBuf>,
    ) {
        match action {
            Action::Clear => {
                if let Some(grid) = &mut self.tools.grid {
                    grid.selection.clear();
                }
            }
            _ if paths.is_empty() => (),
            Action::Mark => {
                let pick = !paths.iter().all(|p| self.browse.picks.contains(p));
                self.mark_photos(&paths, pick);
            }
            Action::Collage => self.collage_from(ctx, paths),
            Action::Export => self.batch_from(paths, true),
            Action::Metadata => {
                self.open_privacy(ctx, paths, None, super::super::privacy_panel::Mode::Edit)
            }
            Action::Manage(kind) => self.manage_selection(kind, paths),
            Action::Compare => {
                if (3..=6).contains(&paths.len()) {
                    self.tools.board = Some(super::super::compare_grid::Board::new(ctx, paths));
                } else if let [a, b] = paths.as_slice() {
                    let pair = Destination::Pair(a.clone(), b.clone());
                    if !self.guard_edits(pair) {
                        self.compare_pair(a.clone(), b.clone());
                    }
                }
            }
        }
    }

    pub(in crate::viewer) fn mark_photos(&mut self, paths: &[PathBuf], pick: bool) {
        if let Err(e) = self.browse.set_picks(paths, pick) {
            if let Some(grid) = &mut self.tools.grid {
                grid.error = Some(e.to_string());
            } else {
                self.report(Err(e.to_string()));
            }
            return;
        }
        if let Some(grid) = &mut self.tools.grid {
            grid.error = None;
        }
        #[cfg(mac_app_store)]
        self.remember_picks(paths, pick);
        for p in paths {
            self.tools.review.rejects.remove(p);
        }
        self.update_pick_state();
        if self.browse.scope.filter.picks || self.browse.scope.all_picks {
            self.refresh_folder();
        }
    }

    pub(in crate::viewer) fn compare_pair(&mut self, first: PathBuf, second: PathBuf) {
        self.tools.grid = None;
        self.tools.split = None;
        self.reference = None;
        self.end_review();
        self.load_file(first, TransitionStyle::Instant, true);
        self.compare_next = Some((self.image_request, second));
    }
}
