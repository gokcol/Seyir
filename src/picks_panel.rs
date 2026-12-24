//! Temporary checkmarks in Picks never change the saved set. Actions
//! follow the visible order and exclude offline and filtered-out photos.
use super::{
    ActionButton, Entry, Glyph, Viewer, collage, egui, gallery, panel_ui, quick_grid::Action, tr,
};
use crate::{file_ops::Transfer, viewer::files::FileAction};
use egui::{Rect, Ui};
use std::collections::HashSet;

pub(super) fn remap(selection: &mut gallery::Selection, old: &[Entry], new: &[Entry]) {
    if selection.indices.is_empty() {
        selection.clear();
        return;
    }
    let marked: HashSet<_> = selection
        .indices
        .iter()
        .filter_map(|&i| old.get(i).map(|e| &e.path))
        .collect();
    let anchor = selection.anchor.and_then(|i| old.get(i)).map(|e| &e.path);
    selection.clear();
    for (i, entry) in new.iter().enumerate() {
        if marked.contains(&entry.path) {
            selection.indices.insert(i);
        }
        if Some(&entry.path) == anchor {
            selection.anchor = Some(i);
        }
    }
}

pub(super) fn check(ui: &Ui, row: Rect, marked: bool, name: &str) -> egui::Response {
    let rect = Rect::from_center_size(
        row.right_center() - egui::vec2(16., 0.),
        egui::Vec2::splat(30.),
    );
    let r = ui.interact(rect, ui.id().with("check"), egui::Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), marked, name)
    });
    let v = ui.visuals();
    let accent = v.selection.stroke.color;
    let stroke = if marked || r.hovered() || r.has_focus() {
        egui::Stroke::new(1.4_f32, accent)
    } else {
        v.widgets.inactive.bg_stroke
    };
    ui.painter().rect(
        rect.shrink(6.),
        5,
        if marked {
            v.selection.bg_fill
        } else {
            v.panel_fill
        },
        stroke,
        egui::StrokeKind::Inside,
    );
    if marked {
        panel_ui::glyph(ui, rect.shrink(7.), Glyph::Check, accent);
    }
    r.on_hover_text(tr("Select multiple photos"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Viewer {
    pub(super) fn picks_empty(&self, ui: &mut Ui) {
        let message = if self.browse.picks.is_empty() {
            "Press P while viewing a photo to add it here."
        } else {
            "No matching images"
        };
        crate::i18n::paragraph(ui, message, true);
    }

    pub(super) fn pick_row(
        &mut self,
        index: usize,
        check: bool,
        mut mods: egui::Modifiers,
    ) -> bool {
        let current = self.current_index().unwrap_or(index);
        if check {
            mods.command = true;
        }
        if self.browse.panel_selection.click(index, current, mods) {
            return true;
        }
        self.browse.panel_selection.clear();
        false
    }

    fn picks_grid(&mut self, choosing_collage: bool) {
        if self.tools.grid.is_none() {
            self.toggle_grid();
        }
        if let Some(grid) = &mut self.tools.grid {
            grid.choosing_collage = choosing_collage;
            grid.selection
                .indices
                .clone_from(&self.browse.panel_selection.indices);
            grid.selection.mode = choosing_collage || !grid.selection.indices.is_empty();
            grid.selection.changed = true;
        }
    }

    fn picks_action(&mut self, ctx: &egui::Context, action: Action) {
        let selection = &self.browse.panel_selection.indices;
        if matches!(action, Action::Clear) {
            self.browse.panel_selection.clear();
            return;
        }
        // With no temporary selection, remove only the open photo, never all Picks.
        if matches!(action, Action::Mark) && selection.is_empty() {
            if self.picked() && self.current_index().is_some() {
                self.toggle_pick();
            }
            return;
        }
        let paths: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                (selection.is_empty() || selection.contains(i))
                    && self.browse.picks.contains(&e.path)
            })
            .map(|(_, e)| e.path.clone())
            .collect();
        if matches!(action, Action::Collage)
            && selection.is_empty()
            && paths.len() > collage::DEFAULT_COUNT
        {
            self.choose_collage_picks();
        } else if matches!(action, Action::Collage)
            && !(2..=collage::WALL_LIMIT).contains(&paths.len())
        {
            self.picks_grid(true);
        } else {
            self.selection_action(ctx, action, paths);
        }
    }
}

pub(super) struct Controls {
    pub width: f32,
    count: usize,
    collage: bool,
    compare: bool,
    grid: bool,
    caption: bool,
    wall: bool,
}

impl Controls {
    pub(super) fn new(ui: &Ui, viewer: &Viewer) -> Self {
        let marked = viewer.browse.panel_selection.indices.len();
        let count = if marked > 0 {
            marked
        } else {
            viewer.entries.len()
        };
        // Leave a useful sort field at the minimum panel width. Actions
        // that don't fit next to it remain available in the overflow menu.
        let slot = 28. + ui.spacing().item_spacing.x;
        let mut width = slot;
        let mut reserve = |show: bool| {
            let fits = show && ui.available_width() >= width + slot + 66.;
            if fits {
                width += slot;
            }
            fits
        };
        let collage = reserve(viewer.entries.len() >= 2);
        let compare = reserve((2..=6).contains(&count));
        let grid = reserve(true);
        let wall = (collage::LIMIT + 1..=collage::WALL_LIMIT).contains(&marked);
        let extra = ui
            .painter()
            .layout_no_wrap(
                tr(if wall { collage::WALL } else { "Collage" }).into(),
                egui::FontId::proportional(11.5),
                ui.visuals().text_color(),
            )
            .size()
            .x
            + 3.;
        let caption = collage && ui.available_width() >= width + extra + 90.;
        if caption {
            width += extra;
        }
        Self {
            width,
            count,
            collage,
            compare,
            grid,
            caption,
            wall,
        }
    }

    pub(super) fn show(self, ui: &mut Ui, v: &mut Viewer) -> bool {
        let mut action = None;
        let mut grid = false;
        let mut refresh = false;
        if self.collage
            && panel_ui::action(
                ui,
                Glyph::Collage,
                if self.wall {
                    collage::WALL
                } else {
                    collage::CREATE
                },
                self.caption
                    .then_some(if self.wall { collage::WALL } else { "Collage" }),
                true,
            )
            .clicked()
        {
            action = Some(Action::Collage);
        }
        if self.compare && panel_ui::browser_action(ui, Glyph::Swap, "Compare").clicked() {
            action = Some(Action::Compare);
        }
        if self.grid && panel_ui::browser_action(ui, Glyph::Grid, "Show in Grid").clicked() {
            grid = true;
        }
        let more = panel_ui::browser_action(ui, Glyph::More, "More Tools");
        egui::Popup::menu(&more)
            .frame(crate::theme::floating(ui.ctx()))
            .show(|ui| {
                ui.set_width(240.);
                let selected = !v.browse.panel_selection.indices.is_empty();
                ui.weak(format!(
                    "{} · {}",
                    tr(if selected { "Selection" } else { "Picks" }),
                    self.count
                ));
                ui.separator();
                if ui
                    .add(ActionButton::new(Glyph::Picks, "Collections"))
                    .clicked()
                {
                    v.browse.sets.open = true;
                    ui.close();
                }
                if !self.collage
                    && v.entries.len() >= 2
                    && ui
                        .add(ActionButton::new(
                            Glyph::Collage,
                            if self.wall {
                                collage::WALL
                            } else {
                                collage::CREATE
                            },
                        ))
                        .clicked()
                {
                    action = Some(Action::Collage);
                }
                if !self.compare
                    && (2..=6).contains(&self.count)
                    && ui.add(ActionButton::new(Glyph::Swap, "Compare")).clicked()
                {
                    action = Some(Action::Compare);
                }
                if !self.grid
                    && ui
                        .add(ActionButton::new(Glyph::Grid, "Show in Grid"))
                        .clicked()
                {
                    grid = true;
                }
                if ui
                    .add(ActionButton::new(Glyph::Copy, "Copy File to Folder…"))
                    .clicked()
                {
                    action = Some(Action::Manage(FileAction::Transfer(Transfer::Copy)));
                }
                if ui
                    .add(ActionButton::new(Glyph::Export, "Batch export…"))
                    .clicked()
                {
                    action = Some(Action::Export);
                }
                ui.separator();
                if selected
                    && ui
                        .add(ActionButton::new(Glyph::Close, "Clear selection"))
                        .clicked()
                {
                    action = Some(Action::Clear);
                }
                refresh = ui
                    .add(ActionButton::new(Glyph::Refresh, "Refresh folder"))
                    .clicked();
                if selected || (v.picked() && v.current_index().is_some()) {
                    ui.separator();
                    if !selected && let Some(file) = &v.file {
                        ui.add(egui::Label::new(super::path_name(file)).truncate());
                    }
                    if ui
                        .add(ActionButton::new(Glyph::Reject, "Remove from Picks"))
                        .clicked()
                    {
                        action = Some(Action::Mark);
                    }
                }
            });
        if let Some(action) = action {
            v.picks_action(ui.ctx(), action);
        } else if grid {
            v.picks_grid(false);
        }
        refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(ctx: &egui::Context, count: usize) -> (tempfile::TempDir, Viewer) {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.browse = Default::default();
        v.folder = Some(dir.path().to_owned());
        v.browse.scope.all_picks = true;
        for i in 0..count {
            let path = dir.path().join(format!("{i}.png"));
            image::RgbaImage::new(16, 10).save(&path).unwrap();
            v.browse
                .set_picks(std::slice::from_ref(&path), true)
                .unwrap();
            v.entries.push(Entry::selected(path));
        }
        v.update_pick_state();
        (dir, v)
    }

    #[test]
    fn checked_photos_follow_sort_and_removing_marks_leaves_files_alone() {
        let ctx = egui::Context::default();
        let (_dir, mut v) = fixture(&ctx, 4);
        let paths = v.picked_files();
        assert!(v.pick_row(1, true, egui::Modifiers::NONE));
        assert!(v.pick_row(2, false, egui::Modifiers::SHIFT));
        assert_eq!(v.browse.panel_selection.indices.len(), 2);
        let mut sorted: Vec<_> = paths.iter().cloned().map(Entry::selected).collect();
        sorted.rotate_left(1);
        remap(&mut v.browse.panel_selection, &v.entries, &sorted);
        v.entries = sorted;
        assert_eq!(v.browse.panel_selection.anchor, Some(0));
        v.picks_action(&ctx, Action::Export);
        assert!(v.batch.take().is_some());
        v.picks_action(&ctx, Action::Manage(FileAction::Transfer(Transfer::Copy)));
        assert!(v.file_controls.modal_open());
        v.file_controls = Default::default();
        v.picks_action(&ctx, Action::Mark);
        assert_eq!(v.picked_files(), [paths[3].clone(), paths[0].clone()]);
        assert!(paths.iter().all(|p| p.exists()));
    }

    #[test]
    fn large_albums_offer_a_choice_while_two_checked_photos_open_directly() {
        let ctx = egui::Context::default();
        let (_dir, mut v) = fixture(&ctx, 12);
        v.picks_action(&ctx, Action::Collage);
        let grid = v.tools.grid.take().unwrap();
        assert!(grid.choosing_collage && grid.selection.mode);
        assert_eq!(
            grid.selection.indices,
            (0..collage::DEFAULT_COUNT).collect()
        );
        assert!(v.collage.is_none());
        v.pick_row(8, true, egui::Modifiers::NONE);
        v.pick_row(2, false, egui::Modifiers::COMMAND);
        v.picks_grid(false);
        let grid = v.tools.grid.take().unwrap();
        assert_eq!(grid.selection.indices, [2, 8].into_iter().collect());
        v.picks_action(&ctx, Action::Collage);
        assert!(v.collage.take().is_some());
        assert!(v.picker.is_none());
        v.picks_action(&ctx, Action::Compare);
        assert_eq!(v.file.as_ref(), Some(&v.entries[2].path));
        assert_eq!(v.compare_next.unwrap().1, v.entries[8].path);
    }

    #[test]
    fn picks_heading_stays_on_picks_in_narrow_and_expanded_views() {
        let ctx = egui::Context::default();
        let (_dir, mut v) = fixture(&ctx, 0);
        let detail = crate::i18n::count_label(0, false);
        for width in [320., 640.] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 400.),
                )),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    v.folder_header(ui, false);
                });
            });
            let has = |text: &str| {
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == text))
            };
            assert!(has(tr("Picks")) && has(&detail));
            assert!(!has(tr("Favourites")));
        }
    }

    #[test]
    fn actions_fit_narrow_and_wide_picks_panels_in_all_languages() {
        use crate::i18n::Language;
        let ctx = egui::Context::default();
        let (_dir, mut v) = fixture(&ctx, 2);
        for &lang in Language::ALL {
            lang.activate();
            for width in [142., 218., 310., 448.] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 440.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            v.folder_actions(ui);
                            assert!(
                                ui.min_rect().right() <= width + 1.,
                                "{lang:?} {:?} vs {width}",
                                ui.min_rect()
                            );
                        });
                });
            }
        }
        Language::English.activate();
    }
}
