//! Review decisions never modify, move or delete image files.
use super::panel_ui::{ActionButton, Glyph};
use super::{Destination, TransitionStyle, Viewer, view_tools::tapped};
use crate::i18n::tr;
use eframe::egui::{self, Key};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct Review {
    pub active: bool,
    pub rejects: HashSet<PathBuf>,
    pub rejected_count: usize,
    picked_count: usize,
    history: Vec<(PathBuf, bool, bool)>,
    pub done: bool,
    remaining_only: bool,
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
        r.remaining_only = false;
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
        } else if tapped(ctx, self.bindings.key(Key::P)) {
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
                    self.bindings.key(Key::P),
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
        let eligible = |e: &&crate::work::Entry| {
            !e.directory && (!self.tools.review.remaining_only || self.undecided(&e.path))
        };
        let entry = if forward {
            self.entries[i + 1..].iter().find(eligible)
        } else {
            self.entries[..i].iter().rfind(eligible)
        }?;
        Some(entry.path.clone())
    }

    fn undecided(&self, path: &std::path::Path) -> bool {
        !self.browse.picks.contains(path) && !self.tools.review.rejects.contains(path)
    }

    fn candidates(&self) -> impl Iterator<Item = &PathBuf> {
        self.entries
            .iter()
            .filter(|e| !e.directory && self.undecided(&e.path))
            .map(|e| &e.path)
    }

    fn review_remaining(&mut self) {
        let Some(first) = self.candidates().next().cloned() else {
            return;
        };
        if self.file.as_ref() != Some(&first)
            && self.guard_edits(Destination::Remaining(first.clone()))
        {
            return;
        }
        self.start_remaining(first);
    }

    pub(super) fn start_remaining(&mut self, first: PathBuf) {
        self.tools.review.remaining_only = true;
        self.tools.review.done = false;
        if self.file.as_ref() != Some(&first) {
            self.load_file(first, TransitionStyle::Instant, true);
        }
    }

    fn compare_remaining(&mut self, ctx: &egui::Context) {
        let candidates: Vec<_> = self.candidates().cloned().collect();
        if candidates.len() >= 2 {
            self.tools.board = Some(super::compare_grid::Board::new(ctx, candidates));
        }
    }
    pub(super) fn keep_review_candidate(&mut self, path: &std::path::Path) -> bool {
        let record = self.tools.review.active && self.tools.review.done && self.undecided(path);
        self.mark_photos(&[path.to_owned()], true);
        let kept = self.browse.picks.contains(path);
        if record && kept {
            self.tools
                .review
                .history
                .push((path.to_owned(), false, false));
        }
        kept
    }

    pub(super) fn review_move(&mut self, forward: bool) {
        if let Some(path) = self.review_neighbor(forward) {
            self.navigate_to(path, forward)
        } else if forward {
            self.tools.review.done = true
        }
    }
    pub(super) fn review_decide(&mut self, decision: Decision) {
        if !self.tools.review.active
            || self.loading
            || (self.tools.review.done && !matches!(decision, Decision::Undo))
        {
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
        self.flash_caption(if undo {
            "Undo"
        } else if pick {
            "Picked"
        } else {
            "Rejected"
        });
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
        let mut remaining = false;
        let mut compare = false;
        let undecided = total.saturating_sub(r.picked_count + r.rejected_count);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().interact_size.y = 30.;
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr(if r.done {
                    "Review complete"
                } else if r.remaining_only {
                    "Review remaining"
                } else {
                    "Smart Review"
                }));
                if !r.done {
                    if r.remaining_only {
                        ui.label(format!("{}  {}", undecided, tr("Undecided")));
                    } else {
                        ui.label(format!("{n} / {total}"));
                    }
                }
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
                let count = if r.done {
                    format!("{}  {}", r.picked_count, tr("Picks"))
                } else {
                    r.picked_count.to_string()
                };
                ui.colored_label(picked, count).on_hover_text(tr("Picks"));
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
                if r.done {
                    ui.strong(format!("{undecided}  {}", tr("Undecided")));
                    if undecided > 0 {
                        remaining = ui
                            .add(ActionButton::new(Glyph::Refresh, "Review remaining").active(true))
                            .clicked();
                    }
                    if undecided >= 2 {
                        compare = ui
                            .add(ActionButton::new(Glyph::Grid, "Compare remaining"))
                            .clicked();
                    }
                } else {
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
                                .key(self.bindings.label("P")),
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
                egui::ProgressBar::new(if r.done {
                    1.
                } else if r.remaining_only {
                    1. - undecided as f32 / total.max(1) as f32
                } else {
                    n as f32 / total.max(1) as f32
                })
                .desired_height(3.)
                .fill(picked_color(ui)),
            );
        });
        if remaining {
            self.review_remaining()
        }
        if compare {
            self.compare_remaining(ui.ctx())
        }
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
    #[serde(default)]
    remaining_only: bool,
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
            remaining_only: self.tools.review.remaining_only,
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
        let remaining_only = bookmark.remaining_only;
        let rejects = bookmark.rejects.clone();
        self.apply_scope(scope, Some(first));
        self.tools.review.rejects.extend(
            rejects
                .into_iter()
                .filter(|p| !self.browse.picks.contains(p)),
        );
        self.tools.review.remaining_only = remaining_only;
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

#[test]
fn remaining_pass_keeps_order_excludes_decisions_and_supports_undo_and_compare() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let files = ["0.png", "1.png", "2.png", "3.png", "4.png"].map(|name| {
        let path = dir.path().join(name);
        image::RgbaImage::new(8, 6).save(&path).unwrap();
        path
    });
    v.browse = Default::default();
    v.open_input(&ctx, files.to_vec());
    let wait = |v: &mut Viewer| {
        let start = std::time::Instant::now();
        while v.loading {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!v.error, "{}", v.status);
    };
    wait(&mut v);
    v.toggle_review();
    v.review_decide(Decision::Pick);
    wait(&mut v);
    v.review_move(true); // skip 1
    wait(&mut v);
    v.review_decide(Decision::Reject);
    wait(&mut v);
    v.review_move(true); // skip 3
    wait(&mut v);
    v.review_decide(Decision::Pick);
    assert!(v.tools.review.done);
    assert_eq!(v.tools.review.picked_count, 2);
    assert_eq!(v.tools.review.rejected_count, 1);
    assert_eq!(v.candidates().collect::<Vec<_>>(), [&files[1], &files[3]]);
    v.compare_remaining(&ctx);
    assert!(v.tools.board.take().is_some());
    assert!(v.keep_review_candidate(&files[1]));
    assert_eq!(v.candidates().count(), 1);
    v.review_decide(Decision::Undo);
    wait(&mut v);
    assert_eq!(v.file.as_ref(), Some(&files[1]));
    assert_eq!(v.candidates().count(), 2);
    v.review_move(true);
    wait(&mut v);
    v.tools.review.done = true;
    v.canvas.angle = 90.;
    v.review_remaining();
    assert!(v.pending_leave.is_some());
    v.cancel_leaving();
    assert!(v.tools.review.done);
    v.canvas.angle = 0.;
    v.review_remaining();
    wait(&mut v);
    assert!(v.bookmark().unwrap().remaining_only);
    assert_eq!(v.file.as_ref(), Some(&files[1]));
    assert!(v.review_neighbor(false).is_none());
    assert_eq!(v.review_neighbor(true).as_ref(), Some(&files[3]));
    v.review_decide(Decision::Pick);
    wait(&mut v);
    assert_eq!(v.file.as_ref(), Some(&files[3]));
    v.review_decide(Decision::Reject);
    assert!(v.tools.review.done);
    assert_eq!(v.candidates().count(), 0);
    v.review_decide(Decision::Undo);
    assert_eq!(v.candidates().count(), 1);
    assert!(!v.tools.review.done);
    v.end_review();
    assert!(!v.tools.review.remaining_only);
    assert_eq!(v.entries.len(), 5);
}
