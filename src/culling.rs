//! Review decisions never modify, move or delete image files.
use super::panel_ui::{ActionButton, Glyph};
use super::{Destination, TransitionStyle, Viewer, view_tools::tapped};
use crate::i18n::tr;
use eframe::egui::{self, Key};
use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Instant};

#[derive(Default)]
pub(super) struct Review {
    pub active: bool,
    pub rejects: HashSet<PathBuf>,
    pub rejected_count: usize,
    picked_count: usize,
    history: Vec<(PathBuf, bool, bool)>,
    pub done: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Decision {
    Pick,
    Reject,
    Undo,
}

impl Review {
    pub(super) fn relocate(&mut self, old: &std::path::Path, new: Option<&std::path::Path>) {
        if self.rejects.remove(old)
            && let Some(path) = new
        {
            self.rejects.insert(path.to_owned());
        }
        self.history.retain_mut(|(path, _, _)| {
            if path != old {
                return true;
            }
            if let Some(new) = new {
                *path = new.to_owned();
                true
            } else {
                false
            }
        });
    }
}

impl Viewer {
    pub(super) fn review_counts(&mut self) {
        let r = &mut self.tools.review;
        r.rejected_count = if r.rejects.is_empty() {
            0
        } else {
            self.entries
                .iter()
                .filter(|e| r.rejects.contains(&e.path))
                .count()
        };
        if r.active {
            r.picked_count = self
                .entries
                .iter()
                .filter(|e| self.browse.picks.contains(&e.path))
                .count();
            let visible: HashSet<_> = self.entries.iter().map(|e| &e.path).collect();
            r.history.retain(|(path, _, _)| visible.contains(path));
        }
    }
    pub(super) fn end_review(&mut self) {
        let refilter = self.tools.review.active
            && (self.browse.scope.filter.picks || self.browse.scope.all_picks)
            && !self.tools.review.history.is_empty();
        let r = &mut self.tools.review;
        r.active = false;
        r.history.clear();
        r.done = false;
        if refilter {
            if !self.picked() {
                self.browse.scope.filter.picks = false;
            }
            self.refresh_folder();
        }
    }
    pub(super) fn toggle_review(&mut self) {
        if self.tools.review.active {
            self.end_review();
            return;
        }
        if self.image_position().is_none() {
            return;
        }
        self.reference = None;
        self.tools.split = None;
        self.tools.review.active = true;
        self.review_counts();
    }
    pub(super) fn show_rejected(&mut self) {
        let files: Vec<_> = self
            .entries
            .iter()
            .filter(|e| self.tools.review.rejects.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
        if let Some(first) = files.first().cloned() {
            let scope = super::browse::Scope {
                selection: Some(Arc::new(files)),
                ..Default::default()
            };
            self.request_scope(scope, Some(first));
        }
    }
    pub(super) fn review_keys(&mut self, ctx: &egui::Context) -> bool {
        if tapped(ctx, Key::Escape) {
            self.end_review();
        } else if tapped(ctx, Key::P) {
            self.review_decide(Decision::Pick)
        } else if tapped(ctx, Key::X) {
            self.review_decide(Decision::Reject)
        } else if tapped(ctx, Key::Backspace) {
            self.review_decide(Decision::Undo)
        } else if tapped(ctx, Key::ArrowLeft) {
            self.review_move(false)
        } else if tapped(ctx, Key::ArrowRight) {
            self.review_move(true)
        } else {
            return ctx.input(|i| {
                [
                    Key::ArrowRight,
                    Key::ArrowLeft,
                    Key::P,
                    Key::X,
                    Key::Backspace,
                ]
                .iter()
                .any(|k| i.key_pressed(*k))
            });
        }
        true
    }
    fn review_neighbor(&self, forward: bool) -> Option<PathBuf> {
        let i = self.current_index()?;
        let j = if forward { i + 1 } else { i.checked_sub(1)? };
        self.entries
            .get(j)
            .filter(|e| !e.directory)
            .map(|e| e.path.clone())
    }
    pub(super) fn review_move(&mut self, forward: bool) {
        if let Some(path) = self.review_neighbor(forward) {
            self.navigate_to(path, forward)
        } else if forward {
            self.tools.review.done = true
        }
    }
    pub(super) fn review_decide(&mut self, decision: Decision) {
        if !self.tools.review.active || self.loading {
            return;
        }
        let next = match decision {
            Decision::Undo => self.tools.review.history.last().map(|(p, _, _)| p.clone()),
            _ if self.picture.is_none() || self.current_index().is_none() => return,
            _ => self.review_neighbor(true),
        };
        if next.is_some()
            && next != self.file
            && self.guard_edits(Destination::Decision(decision, next.clone()))
        {
            return;
        }
        self.finish_decision(decision, next);
    }
    pub(super) fn finish_decision(&mut self, decision: Decision, next: Option<PathBuf>) {
        let Some(path) = self.file.clone() else {
            return;
        };
        let undo = matches!(decision, Decision::Undo);
        let (target, pick, reject) = if undo {
            let Some(previous) = self.tools.review.history.last().cloned() else {
                return;
            };
            previous
        } else {
            (
                path.clone(),
                matches!(decision, Decision::Pick),
                matches!(decision, Decision::Reject),
            )
        };
        let picked = self.browse.picks.contains(&target);
        let was_rejected = self.tools.review.rejects.contains(&target);
        if picked != pick
            && let Err(e) = self.browse.update_pick(&target, pick.then_some(&target))
        {
            self.report(Err(e.to_string()));
            return;
        }
        let r = &mut self.tools.review;
        if undo {
            r.history.pop();
        } else if picked != pick || was_rejected != reject {
            r.history.push((target.clone(), picked, was_rejected));
        }
        if reject {
            r.rejects.insert(target.clone());
        } else {
            r.rejects.remove(&target);
        }
        r.picked_count = (r.picked_count + usize::from(pick)).saturating_sub(usize::from(picked));
        r.rejected_count =
            (r.rejected_count + usize::from(reject)).saturating_sub(usize::from(was_rejected));
        self.browse.has_picks = r.picked_count > 0;
        r.done = next.is_none();
        self.browse.note = Some((
            if undo {
                "Undo"
            } else if pick {
                "Picked"
            } else {
                "Rejected"
            },
            Instant::now(),
        ));
        if let Some(next) = next
            && next != path
        {
            self.load_file(next, TransitionStyle::Instant, !undo);
        }
    }
    pub(super) fn review_bar(&mut self, ui: &mut egui::Ui) {
        let (n, total) = self.image_position().unwrap_or_default();
        let r = &self.tools.review;
        let mut command = None;
        let mut movement = None;
        let mut end = false;
        let mut show = false;
        ui.vertical_centered(|ui| {
            ui.spacing_mut().interact_size.y = 30.;
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr(if r.done {
                    "Review complete"
                } else {
                    "Smart Review"
                }));
                ui.label(format!("{n} / {total}"));
                let picked = if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(102, 224, 185)
                } else {
                    egui::Color32::from_rgb(0, 110, 82)
                };
                let (badge, mark) =
                    ui.allocate_exact_size(egui::Vec2::splat(19.), egui::Sense::hover());
                ui.painter()
                    .circle_filled(badge.center(), 9., picked.gamma_multiply(0.18));
                super::panel_ui::glyph(ui, badge.shrink(2.), Glyph::Check, picked);
                mark.on_hover_text(tr("Picks"));
                ui.colored_label(picked, r.picked_count.to_string())
                    .on_hover_text(tr("Picks"));
                show = ui
                    .add_enabled(
                        r.rejected_count > 0,
                        ActionButton::new(
                            Glyph::Reject,
                            &format!("{}  {}", r.rejected_count, tr("Rejected")),
                        ),
                    )
                    .on_hover_text(tr("Show Rejected"))
                    .clicked();
                if ui
                    .add(ActionButton::new(Glyph::Previous, "Previous image").compact(true))
                    .clicked()
                {
                    movement = Some(false);
                }
                if ui
                    .add(
                        ActionButton::new(Glyph::Check, "Pick")
                            .active(true)
                            .key("P"),
                    )
                    .clicked()
                {
                    command = Some(Decision::Pick);
                }
                if ui
                    .add(
                        ActionButton::new(Glyph::Reject, "Reject")
                            .active(true)
                            .key("X"),
                    )
                    .clicked()
                {
                    command = Some(Decision::Reject);
                }
                if ui
                    .add(ActionButton::new(Glyph::Next, "Next image").compact(true))
                    .clicked()
                {
                    movement = Some(true);
                }
                if ui
                    .add_enabled(
                        !r.history.is_empty(),
                        ActionButton::new(Glyph::Undo, "Undo"),
                    )
                    .clicked()
                {
                    command = Some(Decision::Undo);
                }
                end = ui
                    .add(ActionButton::new(Glyph::Close, "End Review").key("Esc"))
                    .clicked();
            });
            ui.add_space(5.);
            ui.add(
                egui::ProgressBar::new(n as f32 / total.max(1) as f32)
                    .desired_height(3.)
                    .fill(picked_color(ui)),
            );
        });
        if let Some(d) = command {
            self.review_decide(d)
        }
        if let Some(f) = movement {
            self.review_move(f)
        }
        if end {
            self.end_review()
        }
        if show {
            self.show_rejected()
        }
    }
}
fn picked_color(ui: &egui::Ui) -> egui::Color32 {
    ui.visuals().selection.stroke.color
}

const BOOKMARK: &str = "review-position.json";
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Bookmark {
    order: Vec<PathBuf>,
    current: PathBuf,
    rejects: HashSet<PathBuf>,
}
impl Viewer {
    pub(super) fn bookmark(&self) -> Option<Bookmark> {
        if self.browse.private || !self.tools.review.active || self.tools.review.done {
            return None;
        }
        let current = self.file.clone()?;
        let order: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !e.directory)
            .map(|e| e.path.clone())
            .collect();
        if !order.contains(&current) {
            return None;
        }
        let rejects = order
            .iter()
            .filter(|p| self.tools.review.rejects.contains(*p))
            .cloned()
            .collect();
        Some(Bookmark {
            order,
            current,
            rejects,
        })
    }
    pub(super) fn save_review(&self) {
        if let Some(bookmark) = self.bookmark()
            && let Err(e) = super::remember::save(BOOKMARK, &bookmark)
        {
            eprintln!("Review: {e}");
        }
    }
    pub(super) fn forget_review(&mut self) {
        self.extras.resume = None;
        if let Some(p) = crate::path_list::config_path(BOOKMARK) {
            let _ = std::fs::remove_file(p);
        }
    }
    pub(super) fn resume_review(&mut self) {
        let Some(bookmark) = self.extras.resume.as_ref() else {
            return;
        };
        if self.browse.private || !bookmark.order.contains(&bookmark.current) {
            return;
        }
        #[cfg(mac_app_store)]
        for path in &bookmark.order {
            self.store.access.restore(crate::archive::source(path));
        }
        let start = bookmark
            .order
            .iter()
            .position(|p| p == &bookmark.current)
            .unwrap();
        let Some(first) = bookmark.order[start..]
            .iter()
            .chain(bookmark.order[..start].iter().rev())
            .find(|p| crate::archive::source(p).is_file())
            .cloned()
        else {
            self.report(Err(tr("No matching images").into()));
            return;
        };
        let scope = super::browse::Scope {
            selection: Some(Arc::new(bookmark.order.clone())),
            ..Default::default()
        };
        let rejects = bookmark.rejects.clone();
        self.apply_scope(scope, Some(first));
        self.tools.review.rejects.extend(rejects);
        self.tools.review.active = true;
        self.review_counts();
        self.forget_review();
    }
}

#[test]
fn saved_review_keeps_only_current_set_and_skips_private_browsing() {
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(egui::Context::default()),
        Default::default(),
    );
    let p = PathBuf::from("current.jpg");
    v.entries = vec![crate::work::Entry::selected(p.clone())];
    v.file = Some(p.clone());
    v.tools.review.active = true;
    v.tools
        .review
        .rejects
        .extend([p.clone(), PathBuf::from("other.jpg")]);
    let b = v.bookmark().unwrap();
    assert_eq!(b.current, p);
    assert_eq!(b.rejects, HashSet::from([p]));
    v.browse.private = true;
    assert!(v.bookmark().is_none());
    v.browse.private = false;
    v.tools.review.done = true;
    assert!(v.bookmark().is_none());
}
