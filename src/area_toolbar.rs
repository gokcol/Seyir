//! Selection controls follow the active frame. Hover previews and the tint
//! never enter composition history or the exported picture.
use super::*;
use crate::viewer::{
    panel_ui,
    region_effect::{Mode, Shape},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Panel {
    #[default]
    Closed,
    Shape,
    Adjust,
    Add,
    Insert,
    Settings,
}

struct Tint {
    shape: Shape,
    mask: crate::viewer::region_effect::MaskEdit,
    size: [u32; 2],
    texture: egui::TextureHandle,
}

#[derive(Clone)]
struct Composition {
    areas: Vec<Area>,
    texture: egui::TextureHandle,
    alpha: bool,
}

#[derive(Default)]
pub(super) struct Toolbar {
    tint: Option<Tint>,
    composition: Option<Composition>,
    checker: Option<egui::TextureHandle>,
    show_tint: Option<bool>,
    hover: Option<(usize, Mode, f64)>,
    pub(super) preview: Option<Vec<Area>>,
    panel: Panel,
    last_panel: Panel,
    // Painting is an interaction, independent of the saved healing effect.
    paint_heal: bool,
    focus_tool: bool,
    manual: Option<Pos2>,
    manual_panel: Option<Rect>,
    presets: crate::viewer::region_effect::PresetMenu,
}

impl Toolbar {
    pub(super) fn open_adjust(&mut self, color: bool) {
        self.clear_preview();
        self.panel = if color {
            Panel::Settings
        } else {
            Panel::Adjust
        };
        self.manual_panel = None;
    }

    pub(super) fn open_add(&mut self) {
        self.clear_preview();
        self.panel = Panel::Add;
    }

    pub(super) fn settings_open(&self) -> bool {
        self.panel == Panel::Settings
    }

    pub(super) fn painting_heal(&self, area: &Area) -> bool {
        self.settings_open()
            && area.shown()
            && area.effect.healing()
            && (self.paint_heal || area.locked || area.effect.unrestricted_healing())
    }

    pub(super) fn carry_preview(&mut self, previous: &Self) {
        self.composition = previous.composition.clone();
    }

    pub(super) fn composed_texture(&self) -> Option<egui::TextureId> {
        self.composition.as_ref().map(|c| c.texture.id())
    }

    pub(super) fn clear_preview(&mut self) {
        self.hover = None;
        self.preview = None;
    }

    pub(super) fn close_panel(&mut self) -> bool {
        self.paint_heal = false;
        self.focus_tool = false;
        self.manual_panel = None;
        self.last_panel = Panel::Closed;
        std::mem::take(&mut self.panel) != Panel::Closed
    }

    pub(super) fn for_effect(&mut self, effect: &RegionEffect) {
        self.clear_preview();
        self.close_panel();
        if effect.mode() != Mode::Select {
            self.panel = Panel::Settings;
        }
    }

    pub(super) fn after_paste(&mut self, effect: &RegionEffect) {
        self.for_effect(effect);
        if !effect.mode().insert() {
            // A failed paste still needs somewhere to show the error.
            self.panel = Panel::Insert;
        }
    }

    fn toggle(&mut self, panel: Panel) {
        if self.panel == panel {
            self.close_panel();
        } else {
            self.panel = panel;
            self.focus_tool = false;
        }
    }
}

const GAP: f32 = 6.;
const PANEL_WIDTH: f32 = 354.;
const MIN_WIDTH: f32 = 300.;
const MIN_HEIGHT: f32 = 120.;

fn position(stage: Rect, selection: Rect, knob: Pos2, bar: Vec2) -> Pos2 {
    let obstacle = selection
        .expand(12.)
        .union(Rect::from_center_size(knob, Vec2::splat(32.)));
    let mut x = selection.center().x - bar.x * 0.5;
    // Align one end with the outside of the selection so its attached panel
    // can open without obscuring the work or displacing the quick buttons.
    if stage.right() - obstacle.right() >= PANEL_WIDTH {
        x = x.max(obstacle.right() + PANEL_WIDTH - bar.x);
    } else if obstacle.left() - stage.left() >= PANEL_WIDTH {
        x = x.min(obstacle.left() - PANEL_WIDTH);
    }
    let y = if obstacle.top() - stage.top() >= bar.y {
        obstacle.top() - bar.y
    } else if stage.bottom() - obstacle.bottom() >= bar.y {
        obstacle.bottom()
    } else if stage.right() - obstacle.right() >= bar.x {
        x = obstacle.right();
        stage.top()
    } else if obstacle.left() - stage.left() >= bar.x {
        x = obstacle.left() - bar.x;
        stage.top()
    } else if knob.y > stage.center().y {
        stage.top()
    } else {
        stage.bottom() - bar.y
    };
    pos2(x, y).clamp(stage.min, (stage.max - bar).max(stage.min))
}

// Any rectangle that misses the obstacle fits entirely in one of these
// four strips. They intentionally overlap at the corners.
fn around(bounds: Rect, obstacle: Rect) -> [Rect; 4] {
    let min = bounds.clamp(obstacle.min);
    let max = bounds.clamp(obstacle.max);
    [
        Rect::from_min_max(bounds.min, pos2(bounds.right(), min.y)),
        Rect::from_min_max(pos2(bounds.left(), max.y), bounds.max),
        Rect::from_min_max(pos2(max.x, bounds.top()), bounds.max),
        Rect::from_min_max(bounds.min, pos2(min.x, bounds.bottom())),
    ]
}

// A detached or automatically floating inventory doesn't reserve canvas
// width. Place automatic tools in the remaining space. Manual positions
// belong to the user and are never pushed around by a neighbouring panel.
fn clear_bar(stage: Rect, wanted: Rect, inventory: Rect, focus: Option<Rect>) -> Pos2 {
    let blocked = inventory.expand(GAP);
    if !wanted.intersects(blocked) {
        return wanted.min;
    }
    around(stage, blocked)
        .into_iter()
        .filter(|room| room.width() >= wanted.width() && room.height() >= wanted.height())
        .map(|room| {
            let at = wanted
                .min
                .clamp(room.min, (room.max - wanted.size()).max(room.min));
            let rect = Rect::from_min_size(at, wanted.size());
            (
                focus.is_some_and(|f| f.intersects(rect)),
                at.distance(wanted.min),
                at,
            )
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map_or(wanted.min, |(_, _, pos)| pos)
}

fn clear_panel(
    stage: Rect,
    bar: Rect,
    wanted: (Rect, bool),
    inventory: Rect,
    focus: Option<(Rect, Pos2)>,
    row: f32,
) -> (Rect, bool) {
    let (panel, up) = wanted;
    let blocked = inventory.expand(GAP);
    if !panel.intersects(blocked) {
        return wanted;
    }
    let anchor = if up {
        panel.center_bottom()
    } else {
        panel.center_top()
    };
    let mut best = None;
    let mut score = (true, true, f32::INFINITY);
    for room in around(stage, blocked)
        .into_iter()
        .flat_map(|room| around(room, bar.expand(GAP)))
    {
        if room.width() < MIN_WIDTH || room.height() < adjust_height(row, 1, true) {
            continue;
        }
        let width = panel.width().max(MIN_WIDTH).min(room.width());
        let x =
            (anchor.x - width * 0.5).clamp(room.left(), (room.right() - width).max(room.left()));
        // Try the closest alignment and both edges. There can be a gap either
        // side of a selection even when the centered placement is obstructed.
        for x in [x, room.left(), room.right() - width] {
            for bottom in [up, !up] {
                let mut candidate =
                    Rect::from_min_size(pos2(x, room.top()), vec2(width, room.height()));
                if let Some((selection, knob)) = focus {
                    let handle = Rect::from_center_size(knob, Vec2::splat(32.));
                    if candidate.intersects(handle) {
                        if bottom {
                            candidate.min.y = handle.bottom();
                        } else {
                            candidate.max.y = handle.top();
                        }
                    }
                    let avoid = selection.expand(10.);
                    if candidate.intersects(avoid) {
                        let mut cropped = candidate;
                        if bottom {
                            cropped.min.y = avoid.bottom();
                        } else {
                            cropped.max.y = avoid.top();
                        }
                        if cropped.height() >= adjust_height(row, 1, true) {
                            candidate = cropped;
                        }
                    }
                }
                if candidate.height() < adjust_height(row, 1, true) {
                    continue;
                }
                let at = if bottom {
                    candidate.center_bottom()
                } else {
                    candidate.center_top()
                };
                let overlap = focus.map_or(0., |(frame, _)| {
                    let r = candidate.intersect(frame);
                    r.width().max(0.) * r.height().max(0.) / width
                });
                let cost = (
                    overlap > 0.,
                    candidate.height() < adjust_height(row, 3, false),
                    overlap
                        + anchor.distance(at)
                        + (panel.height().min(400.) - candidate.height()).max(0.),
                );
                if cost < score {
                    score = cost;
                    best = Some((candidate, bottom));
                }
            }
        }
    }
    best.unwrap_or(wanted)
}

// Vertical padding and gap. Keep full-size hit targets on short canvases.
fn tool_spacing(tight: bool) -> (i8, f32) {
    if tight { (6, 2.) } else { (10, 5.) }
}

fn adjust_height(row: f32, count: usize, tight: bool) -> f32 {
    let (margin, gap) = tool_spacing(tight);
    // Frame (including its stroke), header, target switch and collapsed presets.
    let fixed = 2. * (f32::from(margin) + 1.) + row + 35. + 20. + 2. * gap;
    fixed + count as f32 * (row + gap)
}

fn panel_space(
    ctx: &egui::Context,
    stage: Rect,
    bar: Rect,
    opener: Pos2,
    obstacle: Option<(Rect, Pos2)>,
) -> (Rect, bool) {
    let strips = around(stage, bar.expand(GAP));
    let width = PANEL_WIDTH
        .min((stage.width() * 0.5 - 16.).max(MIN_WIDTH))
        .min(stage.width());
    let aligned = |room: Rect| {
        let w = room.width().min(width);
        let x = (opener.x - w * 0.5).min(room.right() - w).max(room.left());
        Rect::from_min_size(pos2(x, room.top()), vec2(w, room.height()))
    };
    let [above, below, ..] = strips;
    let up = below.height() < 360. && above.height() > below.height();
    let attached = (aligned(if up { above } else { below }), up);
    let Some((selection, knob)) = obstacle else {
        return attached;
    };
    let handle = Rect::from_center_size(knob, Vec2::splat(32.));
    let spaces = strips.into_iter().flat_map(|r| around(r, handle));
    // Rank by usable rows before distance. A nearby gap can fit the
    // header, tabs and presets but cut off the very first effect.
    // Use the same ranking for sliders so they stay on the same side.
    let row = ActionButton::height(ctx);
    let missing_rows = |height: f32, target: usize| {
        (1..=target)
            .filter(|&n| height < adjust_height(row, n, n <= 2))
            .count()
    };
    let mut best = None;
    let mut cost = (usize::MAX, f32::INFINITY);
    for mut room in spaces
        .clone()
        .flat_map(|r| around(r, selection.expand(12.)))
    {
        if room.width() < MIN_WIDTH || room.height() < adjust_height(row, 1, true) {
            continue;
        }
        // Side strips may extend the entire height of the window. Start
        // beside the toolbar, leaving enough room to reach the controls.
        let height = room.height().min(360.);
        let up = room.bottom() <= bar.top()
            || (room.top() < bar.bottom()
                && room.bottom() - bar.top() < height
                && bar.bottom() - room.top() > room.bottom() - bar.top());
        if up {
            room.max.y = room.bottom().min(bar.bottom().max(room.top() + height));
        } else {
            room.min.y = room.top().max(bar.top().min(room.bottom() - height));
        }
        let space = aligned(room);
        let anchor = if up {
            space.center_bottom()
        } else {
            space.center_top()
        };
        let value = (
            missing_rows(height, 4),
            opener.distance(anchor) + (360. - height) + (width - space.width()),
        );
        if value < cost {
            best = Some((space, up));
            cost = value;
        }
    }
    if let Some(placement) = best {
        return placement;
    }

    // Near-full-photo selection. Use a short scrollable panel in the
    // corner covering the least work, keeping the rotation handle usable.
    let mut covered = (usize::MAX, f32::INFINITY);
    for room in spaces {
        if room.width() < MIN_WIDTH || room.height() < MIN_HEIGHT {
            continue;
        }
        let size = vec2(MIN_WIDTH, room.height().min(242.));
        let missing = missing_rows(size.y, 2);
        for corner in [
            egui::Align2::LEFT_TOP,
            egui::Align2::RIGHT_TOP,
            egui::Align2::LEFT_BOTTOM,
            egui::Align2::RIGHT_BOTTOM,
        ] {
            let rect = corner.align_size_within_rect(size, room);
            let overlap = rect.intersect(selection).area().max(0.) / size.x
                + opener.distance(rect.center()) * 0.5;
            let value = (missing, overlap);
            if value < covered {
                covered = value;
                best = Some((rect, corner.y() == egui::Align::BOTTOM));
            }
        }
    }
    // Even on a very short canvas, leave the toolbar accessible.
    best.unwrap_or(attached)
}

fn move_tip() -> String {
    format!(
        "{} {}",
        tr("Drag to reposition."),
        tr("Double-click to reset.")
    )
}

fn scope_label(full: bool) -> &'static str {
    tr(if full { "Full Image" } else { "Selected Area" })
}

// The same commit as the bottom strip, reachable without scrolling or
// increasing the height of the floating panel over a selection.
fn apply_changes(ui: &mut egui::Ui, width: f32, pending: Option<CropAction>) -> Option<CropAction> {
    let label = tr("Apply");
    let size = theme::caption_size(ui, label, 13., width - 10.);
    let height = ActionButton::height(ui.ctx());
    let visuals = ui.visuals();
    let (fill, ink) = if pending.is_some() {
        (visuals.selection.stroke.color, visuals.window_fill)
    } else {
        (visuals.selection.bg_fill, visuals.text_color())
    };
    let button = egui::Button::new(egui::RichText::new(label).size(size).strong().color(ink))
        .fill(fill)
        .corner_radius(8)
        .min_size(vec2(width, height))
        .truncate();
    let response = ui.add_enabled(pending.is_some(), button);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            tr("Apply all changes"),
        )
    });
    if response.on_hover_text(tr("Apply all changes")).clicked() {
        pending
    } else {
        None
    }
}

fn scope_tabs(ui: &mut egui::Ui, full: bool) -> Option<bool> {
    paired_tabs(ui, full, [scope_label(true), scope_label(false)])
}

fn paired_tabs(ui: &mut egui::Ui, first: bool, labels: [&str; 2]) -> Option<bool> {
    let mut changed = None;
    let styles = ui.visuals();
    let soft = styles.window_fill.lerp_to_gamma(styles.text_color(), 0.065);
    egui::Frame::new()
        .fill(soft)
        .corner_radius(10)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let width = (ui.available_width() - 2.) * 0.5;
                for (target, label) in [true, false].into_iter().zip(labels) {
                    let selected = target == first;
                    let fade = if theme::smooth(ui.ctx()) {
                        ui.ctx().animate_bool_with_time(
                            ui.id().with(("scope", target)),
                            selected,
                            0.13,
                        )
                    } else {
                        f32::from(selected)
                    };
                    let ink = ui
                        .visuals()
                        .text_color()
                        .lerp_to_gamma(ui.visuals().selection.stroke.color, fade);
                    let font = theme::caption_size(ui, label, 13., width - 12.);
                    let mut button =
                        egui::Button::new(egui::RichText::new(label).size(font).color(ink))
                            .corner_radius(8)
                            .min_size(vec2(width, 29.))
                            .truncate();
                    if fade > 0. {
                        button = button
                            .fill(soft.lerp_to_gamma(ui.visuals().window_fill, fade))
                            .stroke(egui::Stroke::new(1., soft.lerp_to_gamma(ink, 0.24 * fade)));
                    } else {
                        button = button.frame_when_inactive(false)
                    }
                    let r = ui.add(button);
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            label,
                        )
                    });
                    let hint = if label == scope_label(false) {
                        format!("{}\n{}", label, tr("Drag on the photo to select an area."))
                    } else if label == tr("Move Area") {
                        format!(
                            "{}\n{}",
                            label,
                            tr("Drag to move. Drag a corner to resize.")
                        )
                    } else {
                        label.to_owned()
                    };
                    if r.on_hover_text(hint).clicked() && !selected {
                        changed = Some(target);
                    }
                }
            });
        });
    changed
}

fn shape_controls(ui: &mut egui::Ui, area: &mut Area) -> Option<Tool> {
    let mut chosen = None;
    for pair in Tool::ALL.chunks(2) {
        ui.columns(2, |cols| {
            for (&(tool, icon, name), col) in pair.iter().zip(cols) {
                let selected = area.effect.shape.name() == name;
                if col
                    .add(ActionButton::row(icon, tr(name)).toggle(selected))
                    .clicked()
                {
                    chosen = Some(tool);
                }
            }
        });
    }
    area.effect.feather_control(ui);
    chosen
}

pub(super) fn shape_icon(shape: &Shape) -> Glyph {
    match shape {
        Shape::Rectangle => Glyph::Rectangle,
        Shape::Ellipse => Glyph::Ellipse,
        Shape::Polygon(_) => Glyph::Polygon,
        Shape::Freehand(_) => Glyph::Rename,
        Shape::Combined(_) => Glyph::AddSelection,
    }
}

impl CropSelection {
    pub(super) fn area_toolbar(
        &mut self,
        ui: &egui::Ui,
        stage: Rect,
        image: Rect,
        size: [u32; 2],
    ) -> Option<CropAction> {
        let area = &self.areas[self.active];
        let ctx = ui.ctx();
        if !ui.is_enabled()
            || self.layer_move.is_some()
            || self.drag.is_some()
            || self.vertex.is_some()
            || self.trim_editor.is_some()
            || self.clean
            || self.compare
        {
            self.toolbar.clear_preview();
            return None;
        }

        let stage = stage.shrink(7.);
        if !stage.is_positive() {
            self.toolbar.clear_preview();
            return None;
        }
        let frame = from_image(image, area.world_bounds(size));
        let knob = area.knob(image, size).1;
        let draft = self.drawing.is_some() || self.ink.is_some();
        let visible = area.shown();
        let full = area.full;
        let has_selection = area.has_selection();
        let (name, initial) = if draft {
            ("area-draft-tools", vec2(525., 110.))
        } else if !visible {
            ("area-hidden-tools", vec2(154., 42.))
        } else {
            ("area-context-tools", vec2(490., 42.))
        };
        let id = egui::Id::new(name);
        let extent = egui::AreaState::load(ctx, id)
            .and_then(|s| s.size)
            .unwrap_or(initial);
        let inventory = self.inventory_menu.floating_rect;
        let at = self.toolbar.manual.unwrap_or_else(|| {
            let wanted = if draft || !has_selection {
                // A draft's bounds change on every pointer move.
                pos2(stage.center().x - extent.x * 0.5, stage.top() + GAP)
            } else {
                position(stage, frame, knob, extent)
            };
            inventory.map_or(wanted, |rect| {
                clear_bar(
                    stage,
                    Rect::from_min_size(wanted, extent),
                    rect,
                    (has_selection && !draft).then(|| {
                        frame
                            .expand(10.)
                            .union(Rect::from_center_size(knob, Vec2::splat(32.)))
                    }),
                )
            })
        });
        let mut action = None;
        let mut opener = None;
        let bar = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fade_in(theme::smooth(ctx))
            .default_size(initial)
            .fixed_pos(at)
            .constrain_to(stage)
            .show(ctx, |ui| {
                ui.set_max_width(stage.width());
                let origin = ui.min_rect().min;
                theme::floating(ctx)
                    // Keep the quick icons on one line.
                    .inner_margin(5)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(3., 4.);
                        ui.horizontal(|ui| {
                            let handle = panel_ui::drag_grip(ui);
                            let grip = ui
                                .interact(
                                    handle.expand(3.),
                                    ui.id().with("handle"),
                                    egui::Sense::click_and_drag(),
                                )
                                .on_hover_text(move_tip());
                            panel_ui::drag_cursor(ui, handle);
                            if grip.dragged() {
                                self.toolbar.manual = Some(
                                    (origin + grip.drag_delta())
                                        .clamp(stage.min, (stage.max - extent).max(stage.min)),
                                );
                            } else if grip.double_clicked() {
                                self.toolbar.manual = None;
                            }
                            if let Some(radius) = &mut self.modify.eraser {
                                ui.add(egui::Slider::new(radius, 1..=30).suffix("%"))
                                    .on_hover_text(tr("Brush size"));
                                if ui.add(ActionButton::new(Glyph::Check, "Done")).clicked() {
                                    self.modify = Default::default();
                                }
                            } else if draft {
                                ui.vertical(|ui| {
                                    if self.ink.is_some() {
                                        ui.set_width(410.);
                                        self.pen_controls(ui);
                                    } else {
                                        ui.set_width(500_f32.min((stage.width() - 45.).max(120.)));
                                        self.selection_controls(ui, size);
                                    }
                                });
                            } else if !visible {
                                if !self.areas[self.active].layer.visible {
                                    if ui
                                        .add(ActionButton::new(Glyph::Eye, "Show Layer"))
                                        .clicked()
                                    {
                                        self.layer_command(self.active, LayerCommand::Visibility);
                                    }
                                } else if ui
                                    .add(ActionButton::new(Glyph::Eye, "Show Area"))
                                    .clicked()
                                {
                                    self.areas[self.active].visible = true;
                                }
                            } else {
                                (action, opener) = self.quick_buttons(ui);
                            }
                        });
                    });
            })
            .response
            .rect;
        if !draft && visible && action.is_none() && self.toolbar.panel != Panel::Closed {
            let (space, up) = if let Some(rect) = self.toolbar.manual_panel {
                let extent = rect.size().min(stage.size());
                let at = rect
                    .min
                    .clamp(stage.min, (stage.max - extent).max(stage.min));
                (Rect::from_min_size(at, extent), false)
            } else if self.palette_open() {
                let mut space = stage;
                // The full palette needs more vertical space than a tool grid.
                // Prefer a side clear of the selection and the toolbar.
                let left = has_selection && frame.center().x > stage.center().x;
                let room = if left {
                    frame.left() - stage.left()
                } else {
                    stage.right() - frame.right()
                };
                let width = if !full && room >= MIN_WIDTH + GAP {
                    PANEL_WIDTH.min(room - GAP)
                } else {
                    PANEL_WIDTH
                };
                if left {
                    space.max.x = (stage.left() + width).min(stage.right());
                } else {
                    space.min.x = (stage.right() - width).max(stage.left());
                }
                if space.intersects(bar) {
                    if stage.bottom() - bar.bottom() > bar.top() - stage.top() {
                        space.min.y = bar.bottom() + GAP;
                    } else {
                        space.max.y = bar.top() - GAP;
                    }
                }
                if !full && space.intersects(frame) {
                    let alternative = panel_space(
                        ctx,
                        stage,
                        bar,
                        opener.unwrap_or(bar.center()),
                        Some((frame, knob)),
                    );
                    if alternative.0.height() > 280. && !alternative.0.intersects(frame) {
                        alternative
                    } else {
                        (space, false)
                    }
                } else {
                    (space, false)
                }
            } else {
                panel_space(
                    ctx,
                    stage,
                    bar,
                    opener.unwrap_or(bar.center()),
                    has_selection.then_some((frame, knob)),
                )
            };
            let (space, up) = if self.toolbar.manual_panel.is_none()
                && let Some(rect) = inventory
            {
                clear_panel(
                    stage,
                    bar,
                    (space, up),
                    rect,
                    has_selection.then_some((frame, knob)),
                    ActionButton::height(ctx),
                )
            } else {
                (space, up)
            };
            action = self.tool_panel(ctx, space, up, size);
        } else {
            self.toolbar.clear_preview();
        }
        if matches!(
            action,
            Some(
                CropAction::Select(_) | CropAction::Polygon | CropAction::Trace | CropAction::Draw
            )
        ) {
            self.toolbar.close_panel();
        }
        action
    }

    fn quick_buttons(&mut self, ui: &mut egui::Ui) -> (Option<CropAction>, Option<Pos2>) {
        let full = self.full_image();
        let locked = !full && self.areas[self.active].fixed();
        let effect = &mut self.areas[self.active].effect;
        let mut action = None;
        let mut opener = None;
        let tint = !full
            && self
                .toolbar
                .show_tint
                .unwrap_or(effect.mode() == Mode::Select);
        ui.add_enabled_ui(!effect.unrestricted_healing(), |ui| {
            for (mode, icon, label) in SelectionMode::ALL {
                if ui
                    .add_enabled(
                        !locked || mode == SelectionMode::New,
                        ActionButton::new(icon, label).compact(true).illustrated(),
                    )
                    .clicked()
                {
                    action = Some(CropAction::Select(mode));
                }
            }
            let shape = ui.add(
                ActionButton::new(shape_icon(&effect.shape), "Select Area")
                    .compact(true)
                    .dropdown()
                    .toggle(self.toolbar.panel == Panel::Shape),
            );
            if shape.clicked() {
                effect.stop_picking();
                self.toolbar.toggle(Panel::Shape);
            }
            if self.toolbar.panel == Panel::Shape {
                opener = Some(shape.rect.center());
            }
            if ui
                .add_enabled(
                    !full,
                    ActionButton::new(Glyph::Eye, "Highlight Selection")
                        .compact(true)
                        .toggle(tint),
                )
                .clicked()
            {
                self.toolbar.show_tint = Some(!tint);
            }
        });
        ui.separator();
        let adjust = ActionButton::new(Glyph::Filter, "Adjust").dropdown();
        let insert = ActionButton::new(Glyph::Plus, "Insert").dropdown();
        let crop = ActionButton::new(Glyph::Crop, "Crop Image").compact(true);
        let compact =
            adjust.width(ui) + insert.width(ui) + crop.width(ui) + 2. * ui.spacing().item_spacing.x
                > ui.available_width();
        for (panel, button) in [(Panel::Adjust, adjust), (Panel::Insert, insert)] {
            let response = ui.add(button.compact(compact).toggle(self.toolbar.panel == panel));
            if response.clicked() {
                effect.stop_picking();
                self.toolbar.toggle(panel);
            }
            let parent = match self.toolbar.panel {
                Panel::Settings if effect.mode().insert() => Panel::Insert,
                Panel::Settings | Panel::Add => Panel::Adjust,
                other => other,
            };
            if parent == panel {
                opener = Some(response.rect.center());
            }
        }
        if ui.add(crop).clicked() {
            action = Some(CropAction::CropPhoto);
        }
        if full
            && (action.is_some_and(|a| matches!(a, CropAction::Select(_)))
                || matches!(self.toolbar.panel, Panel::Shape | Panel::Insert))
        {
            let panel = self.toolbar.panel;
            if panel == Panel::Insert {
                self.add_area(false);
            } else {
                self.change_scope(ui.ctx(), false);
            }
            self.toolbar.panel = panel;
        }
        // Full Image can route selection commands to a saved, locked area.
        // New starts a separate selection. Combining shapes needs an unlock.
        if let Some(CropAction::Select(mode)) = action
            && self.areas[self.active].fixed()
        {
            if mode == SelectionMode::New {
                self.add_area(false);
            } else {
                self.toolbar.panel = Panel::Shape;
                action = None;
            }
        }
        (action, opener)
    }

    fn tool_panel(
        &mut self,
        ctx: &egui::Context,
        space: Rect,
        up: bool,
        size: [u32; 2],
    ) -> Option<CropAction> {
        let panel = self.toolbar.panel;
        let pending = if panel == Panel::Settings {
            self.pending_areas(size).1
        } else {
            None
        };
        let can_add_layer = self.areas.len() < layers::MAX_TARGETS;
        let mut add_layer = false;
        let area = &mut self.areas[self.active];
        let original_rect = area.rect;
        let color = panel == Panel::Settings && area.effect.mode() == Mode::Color;
        let mut target = None;
        let mut preserved = None;
        let (icon, label) = match panel {
            Panel::Closed => return None,
            Panel::Adjust => (Glyph::Filter, "Adjust Image"),
            Panel::Add => (Glyph::Plus, "Add adjustment"),
            Panel::Insert => (Glyph::Plus, "Insert"),
            Panel::Shape => (shape_icon(&area.effect.shape), "Select Area"),
            Panel::Settings => area.effect.mode().tool(),
        };
        let canvas = self
            .photo_crop
            .unwrap_or_else(|| Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)));
        let mut action = None;
        let mut selection_tool = None;
        let mut hover = None;
        let mut close = false;
        let mut settings = false;
        let mut move_by = None;
        let opening = std::mem::take(&mut self.toolbar.focus_tool);
        let entered_menu =
            matches!(panel, Panel::Adjust | Panel::Add) && self.toolbar.last_panel != panel;
        self.toolbar.last_panel = panel;
        // Leave the three rows of shape tools visible on short screens.
        let transfers = panel == Panel::Shape && !area.effect.shape.empty();
        let compact = transfers && space.height() < if theme::touch(ctx) { 300. } else { 240. };
        let tight = panel == Panel::Adjust
            && space.height() < adjust_height(ActionButton::height(ctx), 2, false);
        let (padding, gap) = tool_spacing(tight);
        let id = egui::Id::new("area-tool-panel");
        let previous = egui::AreaState::load(ctx, id).and_then(|state| state.size);
        let panel_rect = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fade_in(theme::smooth(ctx))
            .default_size(vec2(space.width(), 112.))
            .pivot(if up {
                egui::Align2::LEFT_BOTTOM
            } else {
                egui::Align2::LEFT_TOP
            })
            .fixed_pos(if up {
                space.left_bottom()
            } else {
                space.left_top()
            })
            .constrain_to(space)
            .show(ctx, |ui| {
                ui.set_width(space.width());
                ui.set_max_height(space.height());
                theme::floating(ctx)
                    // Leave space for touch controls and translated headings.
                    .inner_margin(egui::Margin::symmetric(10, padding))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(5., gap);
                        ui.horizontal(|ui| {
                            let grip = panel_ui::drag_grip(ui);
                            let editing = panel == Panel::Settings;
                            if editing {
                                ui.spacing_mut().item_spacing.x = 3.;
                            }
                            let apply_width = if editing {
                                (ui.painter()
                                    .layout_no_wrap(
                                        tr("Apply").into(),
                                        egui::FontId::proportional(13.),
                                        ui.visuals().text_color(),
                                    )
                                    .size()
                                    .x
                                    + 16.)
                                    .clamp(52., 78.)
                            } else {
                                0.
                            };
                            let button =
                                ActionButton::new(Glyph::Close, "Close tool panel").compact(true);
                            let count = if compact {
                                4
                            } else if panel == Panel::Settings {
                                2 + usize::from(area.effect.can_add_step(area.full))
                            } else {
                                1
                            };
                            let gap = ui.spacing().item_spacing.x;
                            let mut reserve = count as f32 * (button.width(ui) + gap)
                                + if editing { apply_width + gap } else { 0. };
                            // Keep Add Layer outside the scrolling tools and separate
                            // from the Full Image / Selected Area switch.
                            let layer_button = (panel == Panel::Adjust).then(|| {
                                let button = area_inventory::add_layer_button();
                                let compact =
                                    ui.available_width() - reserve - button.width(ui) < 96.;
                                let button = button.compact(compact);
                                reserve += button.width(ui) + gap;
                                button
                            });
                            if (!editing && layer_button.is_none())
                                || ui.available_width() - reserve > 137.
                            {
                                let (_, rect) = ui.allocate_space(Vec2::splat(18.));
                                panel_ui::glyph(
                                    ui,
                                    rect,
                                    icon,
                                    ui.visuals().selection.stroke.color,
                                );
                            }
                            let width = (ui.available_width() - reserve - gap).max(1.);
                            let title = egui::Label::new(
                                egui::RichText::new(tr(label))
                                    .size(theme::caption_size(ui, tr(label), 13., width))
                                    .strong(),
                            )
                            .selectable(false)
                            .truncate();
                            let title = if color || panel == Panel::Add {
                                // Keep the current target visible even when the sliders scroll.
                                let subtitle = scope_label(area.full);
                                let size = theme::caption_size(ui, subtitle, 11.5, width);
                                ui.allocate_ui_with_layout(
                                    vec2(width, 32.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 0.;
                                        ui.set_min_width(width);
                                        ui.add(title);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(subtitle).size(size).weak(),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        )
                                    },
                                )
                            } else {
                                ui.allocate_ui(vec2(width, 18.), |ui| {
                                    ui.set_min_width(width);
                                    ui.add(title)
                                })
                            };
                            // Drag anywhere across the title, leaving the action buttons free.
                            let header = grip.union(title.response.rect).expand(3.);
                            let drag = ui
                                .interact(
                                    header,
                                    ui.id().with("move-panel"),
                                    egui::Sense::click_and_drag(),
                                )
                                .on_hover_text(format!("{}\n{}", tr(label), move_tip()));
                            panel_ui::drag_cursor(ui, header);
                            if drag.double_clicked() {
                                self.toolbar.manual_panel = None;
                            } else if drag.dragged() {
                                move_by = Some(drag.drag_delta());
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    close = ui
                                        .add(
                                            ActionButton::new(Glyph::Close, "Close tool panel")
                                                .compact(true),
                                        )
                                        .clicked();
                                    if let Some(button) = layer_button {
                                        add_layer = ui.add_enabled(can_add_layer, button).clicked();
                                    }
                                    if editing {
                                        action = apply_changes(ui, apply_width, pending);
                                    }
                                    if compact {
                                        action = self.menu.transfer_buttons(ui, true);
                                        close |= action.is_some();
                                    }
                                    if panel == Panel::Settings
                                        && ui
                                            .add(
                                                ActionButton::new(Glyph::Refresh, "Reset")
                                                    .compact(true),
                                            )
                                            .clicked()
                                    {
                                        area.effect.reset_tool(ctx);
                                        if color {
                                            area.look = None;
                                        }
                                    }
                                    if panel == Panel::Settings
                                        && area.effect.can_add_step(area.full)
                                        && ui
                                            .add(
                                                ActionButton::new(Glyph::Plus, "Add adjustment")
                                                    .compact(true)
                                                    .active(true),
                                            )
                                            .clicked()
                                    {
                                        action = Some(CropAction::AddAdjustment);
                                    }
                                },
                            );
                        });
                        if panel == Panel::Adjust {
                            target = scope_tabs(ui, area.full);
                        }
                        let max_height = ui.available_height().max(35.);
                        let key = (self.active, panel, label, area.effect.current_step());
                        let mut scroll = egui::ScrollArea::vertical();
                        if entered_menu {
                            scroll = scroll.vertical_scroll_offset(0.);
                        }
                        scroll
                            .id_salt(("area-tools", key))
                            .auto_shrink([false, true])
                            .min_scrolled_height(0.)
                            .max_height(max_height)
                            .show(ui, |ui| {
                                ui.push_id(key, |ui| match panel {
                                    Panel::Closed => {}
                                    Panel::Adjust | Panel::Add | Panel::Insert => {
                                        if panel == Panel::Adjust
                                            && !area.full
                                            && area.effect.accepts_effects()
                                            && self.toolbar.presets.show(ui, &mut area.effect)
                                        {
                                            settings = true;
                                            return;
                                        }
                                        (settings, action, hover, preserved) =
                                            area.effect.tool_menu(
                                                ui,
                                                panel == Panel::Insert,
                                                panel == Panel::Add,
                                                &mut area.rect,
                                                canvas,
                                                area.full,
                                            );
                                    }
                                    Panel::Shape => {
                                        if transfers && !compact {
                                            action = self.menu.transfer_buttons(ui, false);
                                            close |= action.is_some();
                                        }
                                        if area.layer.locked {
                                            ui.label(tr("Unlock Layer"));
                                            return;
                                        }
                                        if area.locked {
                                            if ui
                                                .add(ActionButton::row(
                                                    Glyph::Lock(true),
                                                    area.lock_label(),
                                                ))
                                                .clicked()
                                            {
                                                area.locked = false;
                                            }
                                            return;
                                        }
                                        let selected = shape_controls(ui, area);
                                        ui.horizontal_wrapped(|ui| {
                                            for (label, icon, step) in [
                                                ("Invert Selection", Glyph::Swap, 0),
                                                ("Expand", Glyph::AddSelection, 1),
                                                ("Shrink", Glyph::SubtractSelection, -1),
                                            ] {
                                                if ui.add(ActionButton::new(icon, label)).clicked()
                                                {
                                                    area_selection::refine(area, size, step);
                                                }
                                            }
                                        });
                                        if area.precision_controls(ui, size, &mut self.modify) {
                                            close = true;
                                        }
                                        if let Some(tool) = selected {
                                            match tool {
                                                Tool::Rectangle => {
                                                    area.effect.shape = Shape::Rectangle
                                                }
                                                Tool::Ellipse => area.effect.shape = Shape::Ellipse,
                                                Tool::Polygon => action = Some(CropAction::Polygon),
                                                Tool::Wand | Tool::Brush => {
                                                    selection_tool = Some(tool)
                                                }
                                                Tool::Trace => action = Some(CropAction::Trace),
                                            }
                                            close = true;
                                        }
                                    }
                                    Panel::Settings => {
                                        if area.effect.healing()
                                            && !area.layer.locked
                                            && !area.effect.unrestricted_healing()
                                        {
                                            let move_label = if area.locked {
                                                "Unlock Area"
                                            } else {
                                                "Move Area"
                                            };
                                            if let Some(paint) = paired_tabs(
                                                ui,
                                                self.toolbar.paint_heal || area.locked,
                                                [tr("Paint"), tr(move_label)],
                                            ) {
                                                if !paint {
                                                    area.locked = false;
                                                }
                                                self.toolbar.paint_heal = paint;
                                                self.heal_drag = false;
                                                self.modify = Default::default();
                                            }
                                            if !self.toolbar.paint_heal && !area.locked {
                                                ui.label(tr(
                                                    "Drag to move. Drag a corner to resize.",
                                                ));
                                            }
                                        }
                                        if color {
                                            let palette = self.color.palette.get_or_insert_with(
                                                crate::viewer::light_color::Session::new,
                                            );
                                            palette.sync(area.effect.color(), area.look);
                                            palette.controls(ui, &mut self.color.clipboard);
                                            area.look = palette.look();
                                            if area.effect.color() != palette.adjustments() {
                                                area.effect.set_color(ctx, palette.adjustments());
                                            }
                                        }
                                        action = area
                                            .effect
                                            .controls(
                                                ui,
                                                &mut area.rect,
                                                canvas,
                                                opening,
                                                area.full,
                                            )
                                            .or(action);
                                    }
                                })
                            });
                    });
            })
            .response
            .rect;
        // A bottom-anchored area uses the previous frame's height for layout.
        // Settle the new header position before displaying or hit-testing it.
        if up && previous.is_none_or(|s| (s.y - panel_rect.height()).abs() > 0.5) {
            ctx.request_discard("tool panel height changed above the toolbar");
        }
        if let Some(delta) = move_by {
            self.toolbar.manual_panel = Some(panel_rect.translate(delta));
            ctx.request_repaint();
        }
        // Some insert tools normally fit their frame to the new content.
        // A locked frame must keep its geometry even when its effect changes.
        if area.fixed() {
            area.rect = original_rect;
        }
        if color && let Some(p) = &mut self.color.palette {
            p.panel = panel_rect;
        }
        if add_layer {
            self.add_layer_from_adjust(ctx);
            return None;
        }
        if let Some(full) = target {
            self.change_scope(ctx, full);
            return None;
        }
        if close {
            area.effect.stop_picking();
            self.toolbar.close_panel();
        } else if action == Some(CropAction::AddAdjustment) {
            self.toolbar.open_add();
            action = None;
        } else if panel == Panel::Settings && area.effect.mode() == Mode::Select {
            self.toolbar.panel = Panel::Adjust;
        } else if settings {
            self.toolbar.panel = Panel::Settings;
            self.toolbar.focus_tool = true;
        }
        if let Some(effect) = preserved {
            self.keep_adjustments(effect, original_rect);
            self.toolbar.focus_tool = true;
        }
        if settings {
            self.toolbar.paint_heal = self.areas[self.active].effect.healing();
        }
        if let Some(tool) = selection_tool {
            self.start_selection(SelectionMode::New, tool);
            self.toolbar.close_panel();
        }
        self.hover_tool(ctx, hover);
        action
    }

    fn hover_tool(&mut self, ctx: &egui::Context, hover: Option<Mode>) {
        let now = ctx.input(|i| i.time);
        if let Some(mode) = hover {
            let since = match self.toolbar.hover {
                Some((index, last, since)) if index == self.active && last == mode => since,
                _ => {
                    self.toolbar.preview = None;
                    now
                }
            };
            self.toolbar.hover = Some((self.active, mode, since));
            if now - since < 0.22 {
                ctx.request_repaint_after(std::time::Duration::from_millis(220));
            } else if self.toolbar.preview.is_none() {
                let mut preview = self.areas.clone();
                if self.toolbar.panel == Panel::Add {
                    preview[self.active].effect.add_step(ctx, mode);
                } else {
                    let full = preview[self.active].full;
                    preview[self.active].effect.choose_tool(ctx, mode, full);
                }
                self.toolbar.preview = Some(preview);
            }
        } else {
            self.toolbar.clear_preview();
        }
    }

    pub(super) fn paint_areas(
        &mut self,
        ui: &egui::Ui,
        image: Rect,
        size: [u32; 2],
        hover: Option<Pos2>,
        stamp: Option<area_stamp_ui::Pointer>,
    ) {
        // Show the next polygon edge before the click without committing a
        // vertex or creating an undo step for each pointer move.
        let mut saved = None;
        if let Some(draft) = &self.drawing
            && draft.tool == Tool::Polygon
            && draft.points.len() >= 2
            && let Some(pos) = hover
            && draft
                .points
                .last()
                .is_some_and(|p| (image.min + p.to_vec2() * image.size()).distance(pos) > 3.)
        {
            let mut pending = draft.clone();
            pending.points.push(to_image(image, pos));
            if Shape::polygon(&pending.points).is_some() {
                saved = Some(self.areas[self.active].clone());
                pending.update(&mut self.areas[self.active], size, &mut None);
            }
        }
        // Swap only for this render. Later overlapping adjustments must also
        // sample the provisional effect, in the same order as Apply.
        if let Some(preview) = &mut self.toolbar.preview {
            std::mem::swap(preview, &mut self.areas);
        }
        let color = self.palette_open()
            || self.areas.iter().any(|a| {
                a.shown() && (a.effect.has_color() || a.effect.pixel_detail()) && a.effect.active()
            });
        if color && (ui.is_enabled() || self.toolbar.composition.is_none()) {
            if let Some(frame) = self.color_preview(ui.ctx()) {
                let texture = ui.ctx().load_texture(
                    "Adjust Image preview",
                    frame.image,
                    egui::TextureOptions::LINEAR,
                );
                self.toolbar.composition = Some(Composition {
                    areas: frame.areas,
                    texture,
                    alpha: frame.alpha,
                });
            }
        } else {
            self.color.preview = None;
        }
        if self.composite() {
            self.paint_composition(ui, image, color);
        } else {
            self.toolbar.composition = None;
            self.prepare_areas(ui.ctx(), size);
            for area in self.areas.iter().filter(|a| a.shown() && a.effect.active()) {
                area.effect
                    .paint(ui.painter(), image, from_image(image, area.fitted(size)));
            }
        }
        if let Some(preview) = &mut self.toolbar.preview {
            std::mem::swap(preview, &mut self.areas);
        }
        if !self.clean && self.ink.is_none() && self.layer_move.is_none() {
            if let Some(area_stamp_ui::Pointer::Preview { local, .. }) = stamp {
                self.paint_stamp_preview(ui, image, local);
            }
            self.selection_tint(ui, image, size);
        }
        if let Some(area) = saved {
            self.areas[self.active] = area;
        }
    }

    // A transparent pixel must reveal the canvas, never a second copy of
    // the original photo. Reuse the preview while only the pointer moves.
    fn paint_composition(&mut self, ui: &egui::Ui, image: Rect, color: bool) {
        let current = self
            .toolbar
            .composition
            .as_ref()
            .is_some_and(|c| Area::same_visible(&c.areas, &self.areas));
        if !current && !color {
            let source = self.areas[0].effect.sample_image();
            let rendered = self.render_areas(source.clone(), true);
            let alpha = rendered.pixels().any(|p| p[3] != 255);
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [rendered.width() as usize, rendered.height() as usize],
                rendered.as_raw(),
            );
            let texture =
                ui.ctx()
                    .load_texture("area composition", pixels, egui::TextureOptions::LINEAR);
            self.toolbar.composition = Some(Composition {
                areas: self.areas.clone(),
                texture,
                alpha,
            });
            ui.ctx().request_repaint();
        }
        let Some(c) = self.toolbar.composition.as_ref() else {
            return;
        };
        if c.alpha {
            ui.painter().rect_filled(image, 0, theme::canvas(ui.ctx()));
            let tile = self.toolbar.checker.get_or_insert_with(|| {
                let mark = Color32::from_white_alpha(36);
                let clear = Color32::TRANSPARENT;
                ui.ctx().load_texture(
                    "alpha grid",
                    egui::ColorImage::new([2, 2], vec![mark, clear, clear, mark]),
                    egui::TextureOptions {
                        wrap_mode: egui::TextureWrapMode::Repeat,
                        ..egui::TextureOptions::NEAREST
                    },
                )
            });
            ui.painter().image(
                tile.id(),
                image,
                Rect::from_min_size(Pos2::ZERO, image.size() / 16.),
                if ui.visuals().dark_mode {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                },
            );
        }
        ui.painter().image(
            c.texture.id(),
            image,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }

    fn selection_tint(&mut self, ui: &egui::Ui, image: Rect, size: [u32; 2]) {
        let area = &self.areas[self.active];
        let shape = &area.effect.shape;
        if !area.shown() || !area.has_selection() {
            return;
        }
        let draft = self.drawing.as_ref();
        let rect = from_image(image, area.fitted(size));
        if draft.is_some()
            || self.drag.is_some()
            || self.vertex.is_some()
            || (self
                .toolbar
                .show_tint
                .unwrap_or(area.effect.mode() == Mode::Select)
                && self.toolbar.preview.is_none())
        {
            let ink = ui.visuals().selection.stroke.color;
            let dims = rect.size() * (768. / rect.size().max_elem()).min(1.);
            let size = [dims.x, dims.y].map(|s| s.round().max(1.) as u32);
            let tint = self.toolbar.tint.get_or_insert_with(|| Tint {
                shape: shape.clone(),
                mask: area.effect.mask.clone(),
                size,
                texture: ui.ctx().load_texture(
                    "selection tint",
                    shape.mask_tint(size, &area.effect.mask),
                    egui::TextureOptions::LINEAR,
                ),
            });
            if tint.shape != *shape || tint.size != size || tint.mask != area.effect.mask {
                tint.mask = area.effect.mask.clone();
                tint.texture.set(
                    shape.mask_tint(size, &area.effect.mask),
                    egui::TextureOptions::LINEAR,
                );
                tint.shape = shape.clone();
                tint.size = size;
            }
            let mut mesh = egui::Mesh::with_texture(tint.texture.id());
            mesh.add_rect_with_uv(
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                ink.gamma_multiply(if draft.is_some() { 0.27 } else { 0.17 }),
            );
            let rotation = egui::emath::Rot2::from_angle(area.effect.rotation.to_radians());
            for vertex in &mut mesh.vertices {
                vertex.pos = rect.center() + rotation * (vertex.pos - rect.center());
            }
            ui.painter().with_clip_rect(image).add(mesh);
        }
        if draft.is_some() {
            area.draw_outline(
                &ui.painter().with_clip_rect(image),
                rect,
                Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
            );
        }
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    #[test]
    fn floating_inventory_leaves_room_for_tools_and_selection_in_either_corner() {
        for row in [30., 40.] {
            for width in [830., 1100., 1480.] {
                for right in [true, false] {
                    let stage = Rect::from_min_size(pos2(9., 50.), vec2(width, 612.));
                    let inventory = Rect::from_min_size(
                        pos2(
                            if right {
                                stage.right() - 296.
                            } else {
                                stage.left()
                            },
                            56.,
                        ),
                        vec2(296., 480.),
                    );
                    let focus =
                        Rect::from_center_size(pos2(stage.center().x, 417.), vec2(132., 120.));
                    let preferred =
                        Rect::from_center_size(pos2(stage.center().x, 85.), vec2(480., row + 12.));
                    let at = clear_bar(stage, preferred, inventory, Some(focus));
                    let bar = Rect::from_min_size(at, preferred.size());
                    assert!(stage.contains_rect(bar) && !bar.intersects(inventory));
                    assert!(!bar.intersects(focus));
                    let desired =
                        Rect::from_min_size(inventory.min + vec2(0., 100.), vec2(310., 400.));
                    let (panel, _) = clear_panel(
                        stage,
                        bar,
                        (desired, false),
                        inventory,
                        Some((focus, focus.center_top() - vec2(0., 23.))),
                        row,
                    );
                    assert!(stage.contains_rect(panel) && !panel.intersects(inventory));
                    assert!(
                        !panel.intersects(bar) && !panel.intersects(focus),
                        "{panel:?} {focus:?}"
                    );
                    assert!(
                        panel.width() >= MIN_WIDTH && panel.height() >= adjust_height(row, 1, true)
                    );
                }
            }
        }
    }

    #[test]
    fn automatic_placement_leaves_clear_panels_alone_and_handles_tiny_stages() {
        let stage = Rect::from_min_size(Pos2::ZERO, vec2(780., 541.));
        let inventory = Rect::from_min_size(pos2(480., 0.), vec2(296., 480.));
        let bar = Rect::from_min_size(pos2(1., 0.), vec2(450., 55.));
        let panel = Rect::from_min_size(pos2(10., 87.), vec2(318., 348.));
        assert_eq!(clear_bar(stage, bar, inventory, None), bar.min);
        assert_eq!(
            clear_panel(stage, bar, (panel, true), inventory, None, 30.),
            (panel, true)
        );
        assert_eq!(
            clear_panel(panel, bar, (panel, false), panel, None, 30.),
            (panel, false)
        );
    }
}
