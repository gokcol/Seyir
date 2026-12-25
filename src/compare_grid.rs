//! A temporary shortlist. Removing an entry never changes Picks or disk files.
//! Large bursts page through at most six bounded previews at once.
use super::{ActionButton, Glyph, Viewer, load_texture, path_name, work::Latest};
use crate::{decode, i18n::tr, theme};
use eframe::egui::{self, Color32, Context, Key, Pos2, Rect, Vec2, vec2};
use image::RgbaImage;
use std::{collections::HashMap, path::PathBuf, sync::mpsc};

#[path = "compare_detail.rs"]
mod inspection;
const PAGE: usize = 6;
type ResultTile = Result<(egui::TextureHandle, f32), String>;
type Tile = (PathBuf, ResultTile);

fn detail(image: &RgbaImage) -> f32 {
    let small = image::imageops::resize(image, 256, 256, image::imageops::FilterType::Triangle);
    let luma = |x, y| {
        let [r, g, b, a] = small[(x, y)].0;
        (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) * a as f32 / 255.
    };
    let mut energy = 0.;
    for y in 1..255 {
        for x in 1..255 {
            let v =
                4. * luma(x, y) - luma(x - 1, y) - luma(x + 1, y) - luma(x, y - 1) - luma(x, y + 1);
            energy += v * v;
        }
    }
    (energy / (254. * 254.)).sqrt()
}
pub(super) struct Board {
    paths: Vec<PathBuf>,
    start: usize,
    removed: Vec<(usize, PathBuf)>,
    tiles: HashMap<PathBuf, ResultTile>,
    rx: mpsc::Receiver<Tile>,
    worker: Latest<Vec<PathBuf>>,
    zoom: f32,
    magnify: bool,
    center: Vec2,
    offsets: HashMap<PathBuf, Vec2>,
    inspection: inspection::Inspection,
    error: Option<String>,
}
impl Board {
    pub(super) fn new(ctx: &Context, paths: Vec<PathBuf>) -> Self {
        let inspection = inspection::Inspection::new(ctx);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = Latest::cancellable(move |list: Vec<PathBuf>, cancel| {
            for path in list {
                if cancel() {
                    break;
                }
                let result = decode::thumbnail(&path, 1024).map(|img| {
                    let score = detail(&img);
                    (load_texture(&ctx, "compare-photo", &img), score)
                });
                if cancel() || tx.send((path, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        let mut board = Self {
            paths,
            start: 0,
            removed: vec![],
            offsets: HashMap::new(),
            inspection,
            worker,
            rx,
            tiles: HashMap::new(),
            zoom: 1.,
            magnify: false,
            center: Vec2::splat(0.5),
            error: None,
        };
        board.refresh();
        board
    }
    fn visible(&self) -> &[PathBuf] {
        &self.paths[self.start..self.paths.len().min(self.start + PAGE)]
    }
    fn refresh(&mut self) {
        self.start = self
            .start
            .min(self.paths.len().saturating_sub(1) / PAGE * PAGE);
        let visible = self.visible().to_vec();
        self.tiles.retain(|path, _| visible.contains(path));
        self.worker.submit(
            visible
                .into_iter()
                .filter(|p| !self.tiles.contains_key(p))
                .collect(),
        );
    }
    fn eliminate(&mut self, i: usize) {
        if self.paths.len() > 1 && i < self.paths.len() {
            self.removed.push((i, self.paths.remove(i)));
            self.refresh();
        }
    }
    fn undo(&mut self) {
        if let Some((i, p)) = self.removed.pop() {
            self.paths.insert(i, p);
            self.start = i / PAGE * PAGE;
            self.refresh();
        }
    }
    fn zoom_to(&mut self, next: f32) {
        self.zoom = next.clamp(1., 12.);
        if self.zoom == 1. {
            self.center = Vec2::splat(0.5);
            self.offsets.clear();
        }
    }
    fn show(&mut self, ctx: &Context, sharp: &mut bool) -> (bool, Option<PathBuf>) {
        while let Ok((p, tile)) = self.rx.try_recv() {
            if self.visible().contains(&p) {
                self.tiles.insert(p, tile);
            }
        }
        let mut close = false;
        let mut keep = None;
        let mut remove = None;
        let modal = egui::Modal::new("compare-grid".into())
            .frame(theme::floating(ctx).inner_margin(10))
            .show(ctx, |ui| {
                let size = (ctx.content_rect().size() - Vec2::splat(48.)).max(vec2(220., 160.));
                ui.set_width(size.x);
                close = super::panel_ui::header_row(ui, "End Compare", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(tr(if self.paths.len() == 2 {
                            "Compare Side by Side"
                        } else {
                            "Compare"
                        }))
                        .on_hover_text(tr("Hold M to magnify · Alt/Option-drag to align"));
                        ui.label(self.paths.len().to_string());
                        if self.paths.len() > PAGE {
                            if ui
                                .add_enabled(
                                    self.start > 0,
                                    ActionButton::new(Glyph::Previous, "Previous image")
                                        .compact(true),
                                )
                                .clicked()
                            {
                                self.start -= PAGE;
                                self.refresh();
                            }
                            ui.label(format!(
                                "{}/{}",
                                self.start / PAGE + 1,
                                self.paths.len().div_ceil(PAGE)
                            ));
                            if ui
                                .add_enabled(
                                    self.start + PAGE < self.paths.len(),
                                    ActionButton::new(Glyph::Next, "Next image").compact(true),
                                )
                                .clicked()
                            {
                                self.start += PAGE;
                                self.refresh();
                            }
                        }
                        let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Z);
                        if ui
                            .add_enabled(
                                !self.removed.is_empty(),
                                ActionButton::new(Glyph::Undo, "Undo").compact(true),
                            )
                            .clicked()
                            || ui.input_mut(|i| i.consume_shortcut(&undo))
                        {
                            self.undo();
                        }
                        if self.paths.len() == 2
                            && ui
                                .add(ActionButton::new(Glyph::Swap, "Swap sides").compact(true))
                                .clicked()
                        {
                            self.paths.swap(0, 1);
                        }
                        if ui
                            .add(
                                ActionButton::new(Glyph::Detail, "Magnify under pointer")
                                    .key(tr("Hold M"))
                                    .compact(true)
                                    .toggle(self.magnify),
                            )
                            .clicked()
                        {
                            self.magnify = !self.magnify;
                        }
                        ui.checkbox(sharp, tr("Sharpness"))
                            .on_hover_text(tr("Relative detail in these previews"));
                        if ui
                            .add(ActionButton::new(Glyph::Refresh, "Fit Image").compact(true))
                            .clicked()
                        {
                            self.zoom_to(1.);
                            self.magnify = false;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut self.zoom, 1.0..=12.0)
                                    .logarithmic(true)
                                    .suffix("×")
                                    .fixed_decimals(1),
                            )
                            .changed()
                        {
                            self.zoom_to(self.zoom);
                        }
                    });
                });
                if let Some(e) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                let height = (size.y - (ui.cursor().top() - ui.min_rect().top())).max(156.);
                let (grid, _) = ui.allocate_exact_size(vec2(size.x, height), egui::Sense::hover());
                let n = self.visible().len();
                let cols = if n == 1 {
                    1
                } else if grid.width() > grid.height() * 1.15 && (n == 3 || n > 4) {
                    3
                } else {
                    2
                };
                let rows = n.div_ceil(cols);
                let cell = grid.size() / vec2(cols as f32, rows as f32);
                let max = self
                    .tiles
                    .values()
                    .filter_map(|r| r.as_ref().ok().map(|t| t.1))
                    .fold(0_f32, f32::max);
                let mut panes = Vec::new();
                for i in 0..n {
                    let p = &self.paths[self.start + i];
                    let rect = Rect::from_min_size(
                        grid.min + cell * vec2((i % cols) as f32, (i / cols) as f32),
                        cell,
                    )
                    .shrink(3.);
                    ui.painter()
                        .rect_filled(rect, 8, ui.visuals().faint_bg_color);
                    let view = Rect::from_min_max(rect.min, rect.max - vec2(0., 37.));
                    let mut ready = false;
                    match self.tiles.get(p) {
                        Some(Ok((tex, score))) => {
                            ready = true;
                            let fit = (view.size() / tex.size_vec2()).min_elem().max(0.01);
                            let span = tex.size_vec2() * fit * self.zoom;
                            let overflow = (span - view.size()).max(Vec2::ZERO) * 0.5;
                            let offset = self.offsets.get(p).copied().unwrap_or_default();
                            let shift = ((Vec2::splat(0.5) - self.center - offset) * span)
                                .clamp(-overflow, overflow);
                            let img = Rect::from_center_size(view.center() + shift, span);
                            let r = ui.interact(
                                view,
                                ui.id().with(("compare-picture", i)),
                                egui::Sense::click_and_drag(),
                            );
                            let pane = inspection::Pane {
                                path: p.clone(),
                                view,
                                img,
                                offset,
                                preview: tex.id(),
                            };
                            self.inspection.paint(ui, &pane);
                            panes.push(pane);
                            let magnifying = self.magnify
                                || ui.input(|i| i.modifiers.is_none() && i.key_down(Key::M));
                            if magnifying {
                                r.clone()
                                    .on_hover_and_drag_cursor(egui::CursorIcon::Crosshair);
                            } else if self.zoom > 1. {
                                r.clone().on_hover_and_drag_cursor(if r.dragged() {
                                    egui::CursorIcon::Grabbing
                                } else {
                                    egui::CursorIcon::Grab
                                });
                            }
                            if !magnifying && r.dragged() {
                                let delta = r.drag_delta() / span;
                                for a in 0..2 {
                                    if overflow[a] > 0. {
                                        let bound = overflow[a] / span[a];
                                        if ui.input(|i| i.modifiers.alt) {
                                            let next = (self.center[a] + offset[a] - delta[a])
                                                .clamp(0.5 - bound, 0.5 + bound);
                                            self.offsets.entry(p.clone()).or_default()[a] =
                                                next - self.center[a];
                                        } else {
                                            self.center[a] = (self.center[a] - delta[a])
                                                .clamp(0.5 - bound, 0.5 + bound);
                                        }
                                    }
                                }
                            }
                            if !magnifying && (r.hovered() || r.dragged()) {
                                let scale = ui.input(|i| {
                                    i.zoom_delta() * (i.smooth_scroll_delta.y * 0.004).exp()
                                });
                                if r.double_clicked() {
                                    self.zoom = if self.zoom > 1. { 1. } else { 2.5 };
                                } else if scale != 1. {
                                    self.zoom = (self.zoom * scale).clamp(1., 12.);
                                }
                                if self.zoom == 1. {
                                    self.center = Vec2::splat(0.5);
                                    self.offsets.clear();
                                } else if r.double_clicked()
                                    && let Some(pos) = r.interact_pointer_pos()
                                {
                                    self.center =
                                        ((pos - img.min) / span).clamp(Vec2::ZERO, Vec2::splat(1.));
                                }
                            }
                            if *sharp && max > 0. && self.tiles.len() == n {
                                let bar = Rect::from_min_size(
                                    view.left_bottom() - vec2(-6., 9.),
                                    vec2(view.width().min(100.) - 12., 5.),
                                );
                                ui.painter()
                                    .rect_filled(bar, 2, Color32::from_black_alpha(140));
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        bar.min,
                                        vec2(bar.width() * score / max, 5.),
                                    ),
                                    2,
                                    ui.visuals().selection.stroke.color,
                                );
                                ui.interact(
                                    bar.expand(4.),
                                    ui.id().with(("detail", i)),
                                    egui::Sense::hover(),
                                )
                                .on_hover_text(format!(
                                    "{} · {:.0}%",
                                    tr("Sharpness"),
                                    score / max * 100.
                                ));
                            }
                        }
                        Some(Err(e)) => {
                            ui.put(view, egui::Label::new(tr("Preview unavailable")).truncate())
                                .on_hover_text(e);
                        }
                        None => {
                            ui.put(view, egui::Spinner::new());
                        }
                    }
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_max(view.left_bottom(), rect.max))
                            .id_salt(("tile", i))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            if ui
                                .add_enabled(
                                    self.paths.len() > 1,
                                    ActionButton::new(Glyph::Close, "Remove from comparison")
                                        .compact(true),
                                )
                                .clicked()
                            {
                                remove = Some(self.start + i);
                            }
                            if ui
                                .add_enabled(
                                    ready,
                                    ActionButton::new(Glyph::Winner, "Keep winner").compact(true),
                                )
                                .clicked()
                            {
                                keep = Some(p.clone());
                            }
                            ui.add(egui::Label::new(path_name(p)).truncate())
                                .on_hover_text(p.display().to_string());
                        },
                    );
                }
                self.inspection.update(ui, &panes, self.zoom, self.magnify);
            });
        if let Some(i) = remove {
            self.eliminate(i);
        }
        (close || modal.should_close(), keep)
    }
}
impl Viewer {
    pub(super) fn compare_board(&mut self, ctx: &Context) {
        let Some(mut b) = self.tools.board.take() else {
            return;
        };
        let (close, keep) = b.show(ctx, &mut self.tools.sharpness);
        if let Some(p) = keep {
            self.mark_photos(std::slice::from_ref(&p), true);
            if self.browse.picks.contains(&p) {
                self.flash_caption("Pick");
                return;
            }
            b.error = Some(tr("Folder unavailable").into());
        }
        if !close {
            self.tools.board = Some(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn burst_elimination_is_reversible_and_never_touches_files() {
        let ctx = Context::default();
        let paths = (0..13)
            .map(|i| PathBuf::from(format!("missing-{i}.jpg")))
            .collect::<Vec<_>>();
        let mut b = Board::new(&ctx, paths.clone());
        assert_eq!(b.visible().len(), 6);
        b.start = 12;
        b.eliminate(12);
        assert_eq!(b.start, 6);
        b.undo();
        assert_eq!(b.paths, paths);
        for _ in 0..14 {
            b.eliminate(0);
        }
        assert_eq!(b.paths.len(), 1);
        for _ in 0..12 {
            b.undo();
        }
        assert_eq!(b.paths, paths);
    }
    #[test]
    fn focus_compares_edges() {
        let im = RgbaImage::from_fn(256, 256, |x, _| {
            image::Rgba([if (x / 8) % 2 == 0 { 255 } else { 0 }; 4])
        });
        assert!(detail(&im) > detail(&image::imageops::blur(&im, 3.)));
    }
}
