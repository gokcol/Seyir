//! Thumbnail actions operate on the clicked photo or its selection, in visible order.
use super::{
    Canvas, Destination, ImageMetadata, Loaded, Reference, Reply, Viewer, metadata, path_name,
    post, preview, quick_grid, reveal, reveal_label,
};
use crate::{
    archive,
    chrome::{Icon, menu_item},
    decode,
    i18n::{count_label, tr},
    theme,
};
use eframe::egui::{self, Context, Response, Ui};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy)]
enum Action {
    Look,
    CompareCurrent,
    Mark(bool),
    Collage,
    Copy,
    Properties,
    Privacy,
    Reveal,
    Pair,
    Stack,
    Slideshow,
    Filter,
}

// Snapshot only once, so hovering a menu never rescans a large selection
// and a folder refresh cannot redirect a pending action to other photos.
pub(super) struct Target {
    id: egui::Id,
    paths: Vec<PathBuf>,
    picked: usize,
    stack: Vec<PathBuf>,
}

impl Viewer {
    pub(super) fn panel_thumbnail_menu(&mut self, row: &Response, index: usize) {
        let paths = row.secondary_clicked().then(|| {
            super::browser_rows::photos(&self.entries, &self.browse.panel_selection, Some(index))
        });
        self.thumbnail_menu(row, paths);
    }

    // Return true only when the split folder preview needs to follow us into Collage.
    pub(super) fn thumbnail_menu(&mut self, row: &Response, paths: Option<Vec<PathBuf>>) -> bool {
        if self.image_dialog_open() || self.slideshow.is_some() {
            return false;
        }
        if let Some(paths) = paths {
            let picked = paths
                .iter()
                .filter(|p| self.browse.picks.contains(*p))
                .count();
            let mut stack = Vec::new();
            if paths.len() == 1
                && let Some(g) = &self.tools.grid
            {
                let entries = &self.entries[self.entries.partition_point(|e| e.directory)..];
                if let Some(group) = g.groups.bursts.values().find(|v| {
                    v.iter()
                        .any(|&j| entries.get(j).is_some_and(|e| e.path == paths[0]))
                }) {
                    stack = group
                        .iter()
                        .filter_map(|&j| entries.get(j).map(|e| e.path.clone()))
                        .collect();
                }
            }
            self.tools.thumbnail_target = Some(Target {
                stack,
                id: row.id,
                paths,
                picked,
            });
        }
        let Some(target) = self
            .tools
            .thumbnail_target
            .as_ref()
            .filter(|t| t.id == row.id && !t.paths.is_empty())
        else {
            return false;
        };
        let ctx = &row.ctx;
        let Some(action) = egui::Popup::context_menu(row)
            .frame(theme::menu_frame(&ctx.style()))
            .style(theme::menu_style)
            .show(|ui| self.thumbnail_commands(ui, target))
            .and_then(|menu| menu.inner)
        else {
            return false;
        };
        let Target { paths, stack, .. } = self.tools.thumbnail_target.take().unwrap();
        match action {
            Action::Collage => return self.add_from_browser(ctx, paths),
            Action::Mark(pick) => self.mark_photos(&paths, pick),
            Action::Stack => self.tools.board = Some(super::compare_grid::Board::new(ctx, stack)),
            Action::Pair => self.selection_action(ctx, quick_grid::Action::Compare, paths),
            Action::Filter => self.filter_photos(paths),
            Action::Privacy => {
                self.open_privacy(ctx, paths, None, super::privacy_panel::Mode::Edit)
            }
            Action::Slideshow => {
                if !self.guard_edits(Destination::Slideshow(paths.clone())) {
                    self.play_selection(ctx, paths);
                }
            }
            Action::Reveal => {
                if let Err(error) = reveal(archive::source(&paths[0])) {
                    self.report(Err(error));
                }
            }
            Action::Copy => {
                let path = paths.into_iter().next().unwrap();
                if self.file.as_ref() == Some(&path) && self.picture.is_some() {
                    self.copy(ctx, false);
                } else {
                    self.copying = true;
                    let send = post(self.sender.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        send(Reply::Pixels(
                            decode::decode(&path).map(|image| image.pixels),
                            false,
                        ));
                    });
                }
            }
            Action::Look => {
                self.tools.inspection = Some(Inspection::Look(
                    paths[0].clone(),
                    preview::Preview::new(ctx),
                ));
            }
            Action::Properties | Action::CompareCurrent => {
                let path = paths.into_iter().next().unwrap();
                let max_side = self.max_texture_side;
                let (tx, rx) = mpsc::channel();
                let title = if matches!(action, Action::Properties) {
                    "Image Properties"
                } else {
                    "Compare with Current"
                };
                self.tools.inspection = Some(Inspection::Loading(title, rx));
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let result = if matches!(action, Action::Properties) {
                        metadata::read(&path)
                            .map(|info| Inspection::Properties(path, Box::new(info)))
                    } else {
                        decode::decode(&path).map(|image| {
                            Inspection::Compare(path, Loaded::new(Arc::new(image), max_side))
                        })
                    };
                    let _ = tx.send(result.unwrap_or_else(|error| Inspection::Error(title, error)));
                    ctx.request_repaint();
                });
            }
        }
        false
    }

    fn thumbnail_commands(&self, ui: &mut Ui, target: &Target) -> Option<Action> {
        ui.set_min_width(204.);
        let paths = &target.paths;
        let n = paths.len();
        let multiple = n > 1;
        let picked = target.picked;
        let mut action = None;
        let mut item = |ui: &mut Ui, icon, label: &str, command| {
            if menu_item(ui, icon, label, true, "") {
                action = Some(command);
            }
        };
        if multiple {
            ui.weak(count_label(n, false));
        } else {
            item(ui, Icon::View, "Quick Look", Action::Look);
            if target.stack.len() > 1 {
                item(ui, Icon::Compare, "Compare Stack", Action::Stack);
            }
            if self.picture.is_some() && self.file.as_ref().is_some_and(|path| path != &paths[0]) {
                item(
                    ui,
                    Icon::Compare,
                    "Compare with Current",
                    Action::CompareCurrent,
                );
            }
            ui.separator();
        }
        if n <= super::collage::WALL_LIMIT {
            item(ui, Icon::Collage, "Add to Collage", Action::Collage);
        }
        if picked < n {
            item(
                ui,
                Icon::Picks,
                if multiple { "Pick Selected" } else { "Pick" },
                Action::Mark(true),
            );
        }
        if picked > 0 {
            item(
                ui,
                Icon::Picks,
                if multiple {
                    "Unpick Selected"
                } else {
                    "Unpick"
                },
                Action::Mark(false),
            );
        }
        ui.separator();
        if multiple {
            if (2..=6).contains(&n) {
                item(ui, Icon::Compare, "Compare Selected", Action::Pair);
            }
            item(ui, Icon::Play, "Start Slideshow", Action::Slideshow);
            item(ui, Icon::LightColor, "Apply Filter…", Action::Filter);
            item(ui, Icon::Info, "Metadata & Privacy", Action::Privacy);
        } else {
            if !self.copying {
                item(ui, Icon::Copy, "Copy Image", Action::Copy);
            }
            item(ui, Icon::Info, "Image Properties", Action::Properties);
            item(ui, Icon::OpenFolder, reveal_label(), Action::Reveal);
        }
        action
    }

    pub(super) fn show_inspection(&mut self, ctx: &Context) {
        let Some(mut view) = self.tools.inspection.take() else {
            return;
        };
        if let Inspection::Loading(title, rx) = &view {
            match rx.try_recv() {
                Ok(result) => view = result,
                Err(mpsc::TryRecvError::Empty) => (),
                Err(mpsc::TryRecvError::Disconnected) => {
                    view = Inspection::Error(title, tr("No preview").into())
                }
            }
        }
        if let Inspection::Compare(path, loaded) = view {
            let texture = self.texture(ctx, &loaded);
            self.tools.grid = None;
            self.tools.split = None;
            self.end_review();
            self.browse.swapped = false;
            self.reference = Some(Reference {
                name: path_name(&path),
                size: [loaded.image.pixels.width(), loaded.image.pixels.height()],
                detail: loaded.preview.is_some().then_some(loaded.image),
                texture,
                canvas: Canvas::default(),
            });
            return;
        }
        let quick = matches!(view, Inspection::Look(..));
        let available = ctx.content_rect().size() - egui::Vec2::splat(56.);
        let mut privacy = None;
        let modal = egui::Modal::new("thumbnail-inspection".into())
            .frame(theme::floating(ctx).inner_margin(12))
            .show(ctx, |ui| {
                ui.set_width(available.x.min(if quick { 1024. } else { 388. }));
                super::panel_ui::dialog_header(ui, |ui| {
                    ui.strong(tr(match &view {
                        Inspection::Look(..) => "Quick Look",
                        Inspection::Loading(title, _) | Inspection::Error(title, _) => title,
                        _ => "Image Properties",
                    }));
                });
                ui.separator();
                match &mut view {
                    Inspection::Look(path, preview) => {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), (available.y - 96.).min(860.)),
                            egui::Sense::hover(),
                        );
                        preview.show(ui.painter(), rect, path, self.thumbnails.texture(path));
                    }
                    Inspection::Properties(path, info) => {
                        ui.add(egui::Label::new(path_name(path)).truncate())
                            .on_hover_text(path.display().to_string());
                        egui::ScrollArea::vertical()
                            .max_height(available.y - 132.)
                            .min_scrolled_height((available.y - 132.).max(60.))
                            .show(ui, |ui| {
                                super::image_details(ui, info, info.dimensions, &info.format);
                                ui.separator();
                                super::photo_fields::show(ui, info, &mut self.info.show_missing);
                                ui.separator();
                                if let Some(mode) = super::privacy_panel::properties(ui, info, true)
                                {
                                    privacy = Some((path.clone(), info.as_ref().clone(), mode));
                                }
                            });
                    }
                    Inspection::Error(_, error) => {
                        egui::ScrollArea::vertical()
                            .max_height(available.y - 100.)
                            .show(ui, |ui| {
                                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                            });
                    }
                    Inspection::Loading(..) => {
                        ui.spinner();
                    }
                    Inspection::Compare(..) => unreachable!(),
                }
                super::panel_ui::close_footer(ui);
            });
        if let Some((path, info, mode)) = privacy {
            self.open_privacy(ctx, vec![path], Some(info), mode);
        } else if !(modal.should_close() || quick && ctx.input(|i| i.key_pressed(egui::Key::Space)))
        {
            self.tools.inspection = Some(view);
        }
    }
}

pub(super) enum Inspection {
    Look(PathBuf, preview::Preview),
    Properties(PathBuf, Box<ImageMetadata>),
    Compare(PathBuf, Loaded),
    Loading(&'static str, mpsc::Receiver<Inspection>),
    Error(&'static str, String),
}

#[cfg(test)]
#[path = "thumbnail_menu_tests.rs"]
mod tests;
