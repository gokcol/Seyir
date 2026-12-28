//! An index into the live composition, not a parallel log of UI actions.
//! Read the same areas and steps as render_into / apply_ordered so a changed
//! order, undo, or reopened document can never leave stale entries behind.
use super::*;
#[path = "layer_panel.rs"]
mod panel;
#[path = "area_inventory_ui.rs"]
mod soft;

const DOCK_WIDTH: f32 = 860.;
const PANEL_ID: &str = "adjustment-inventory";
const DEFAULT_WIDTH: f32 = 320.;

pub(super) fn add_layer_button() -> ActionButton<'static> {
    ActionButton::new(Glyph::AddLayer, "Add Layer").dashed()
}

fn can_dock(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() >= DOCK_WIDTH && ctx.available_rect().width() >= 560.
}

fn max_width(window: f32, available: f32) -> f32 {
    (window * 0.33).min(420.).min(available - 280.)
}

// Window geometry belongs to the workspace, never to a .seyir project or
// its undo history. Keep the choice when switching photos in this window.
#[derive(Clone, Copy)]
struct Floating {
    pos: Pos2,
    width: f32,
    grip: Option<Vec2>,
}

impl Floating {
    fn id() -> egui::Id {
        egui::Id::new("floating-adjustments")
    }

    fn get(ctx: &egui::Context) -> Option<Self> {
        ctx.data(|data| data.get_temp(Self::id()))
    }

    fn detach(ctx: &egui::Context, rect: Rect, dragging: bool) {
        let grip = if dragging {
            ctx.input(|i| i.pointer.press_origin())
                .map(|p| p - rect.min)
        } else {
            None
        };
        Self {
            pos: rect.min + vec2(-60., 18.),
            width: rect.width(),
            grip,
        }
        .follow_pointer(ctx);
        ctx.request_repaint();
    }

    // The first floating frame measures the panel in a new layer. Keep
    // following the initial grab point even during that frame.
    fn follow_pointer(mut self, ctx: &egui::Context) -> Self {
        if let Some(offset) = self.grip {
            ctx.input(|i| {
                if let Some(p) = i.pointer.interact_pos() {
                    self.pos = p - offset;
                }
                if !i.pointer.primary_down() || !i.focused {
                    self.grip = None;
                }
            });
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        ctx.data_mut(|data| data.insert_temp(Self::id(), self));
        self
    }

    fn pin(ctx: &egui::Context) {
        ctx.data_mut(|data| data.remove::<Self>(Self::id()));
        ctx.request_repaint();
    }
}

#[derive(Clone)]
pub(crate) enum Target {
    Layer(usize, LayerCommand),
    Step(usize, usize, Command),
    Add(usize),
    CopyStack(usize),
    PasteStack(usize),
    Lock(usize),
    Visibility(usize, Option<usize>),
    Crop,
    History(bool),
    Hide,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Edit,
    Up,
    Down,
    MoveTo(usize),
    Remove,
}

#[derive(Default)]
pub(super) struct Menu {
    pub(super) floating_rect: Option<Rect>,
    layers: panel::State,
    opened_empty: bool,
    touch: area_menu::TouchHold,
    target: Option<(egui::Id, Pos2)>,
    holding: bool,
    hovered: Option<usize>,
    held: Option<(usize, Option<usize>)>,
    preview: Option<Peek>,
}

struct Step<'a> {
    area: usize,
    index: usize,
    label: &'a str,
    tool: &'a str,
    icon: Glyph,
    number: usize,
    off: bool,
    first: bool,
    last: bool,
}

impl Step<'_> {
    // Both presentations use the same boundaries, including disabled steps.
    fn actions(&self) -> [(Command, Glyph, &'static str, &'static str, bool); 3] {
        [
            (Command::Up, Glyph::Up, "Move up", "Up", !self.first),
            (Command::Down, Glyph::Down, "Move down", "Down", !self.last),
            (Command::Remove, Glyph::Trash, "Delete", "Delete", true),
        ]
    }

    fn menu_commands(&self, ui: &mut egui::Ui) -> Option<Target> {
        let mut choice = None;
        for (command, glyph, key, _, enabled) in self.actions() {
            if ui
                .add_enabled(enabled, ActionButton::row(glyph, tr(key)))
                .clicked()
            {
                choice = Some(Target::Step(self.area, self.index, command));
            }
        }
        choice
    }
}

impl Menu {
    // Rows are addressed by their current index. A move or Undo can put a
    // different item at that index while the destination list is open.
    pub(super) fn clear_targets(&mut self) {
        self.layers.transfer = None;
        self.layers.options = None;
        self.target = None;
        self.holding = false;
        self.hovered = None;
        self.held = None;
        self.preview = None;
    }

    fn show(
        &mut self,
        row: &egui::Response,
        id: egui::Id,
        step: &Step<'_>,
        areas: &[Area],
        press: Option<Pos2>,
        dock: bool,
    ) -> Option<Target> {
        let area = &areas[step.area];
        let ctx = &row.ctx;
        if !row.enabled() {
            return None;
        }
        let point = press
            .filter(|p| row.interact_rect.contains(*p))
            .or_else(|| {
                row.clicked_by(egui::PointerButton::Secondary)
                    .then(|| row.interact_pointer_pos())
                    .flatten()
            });
        if let Some(pos) = point {
            self.target = Some((id, pos));
            self.holding = press.is_some();
            if dock {
                egui::Popup::open_id(ctx, id);
            }
        }
        let (_, anchor) = self.target.filter(|(target, _)| *target == id)?;
        // Releasing the original long press can also emit a pointer click.
        // It should neither close the popup nor choose its first command.
        let held = self.holding;
        self.holding &= ctx.input(|i| i.any_touches());
        let mut open = true;
        let popup = egui::Popup::menu(row)
            .id(id)
            .at_position(anchor)
            .close_behavior(if held {
                egui::PopupCloseBehavior::IgnoreClicks
            } else {
                egui::PopupCloseBehavior::CloseOnClickOutside
            })
            .frame(theme::menu_frame(&ctx.style()))
            .style(theme::menu_style);
        // At narrow widths the inventory itself owns egui's single popup slot.
        let popup = if dock {
            popup.open_memory(None)
        } else {
            popup.open_bool(&mut open)
        };
        let command = popup
            .show(|ui| {
                ui.set_width(202_f32.min(ctx.content_rect().width() - 32.));
                ui.add(egui::Label::new(egui::RichText::new(step.label).strong()).truncate());
                ui.separator();
                let action = step.menu_commands(ui);
                if !area.full && !area.layer.locked {
                    ui.separator();
                    if ui
                        .add(ActionButton::row(
                            Glyph::Lock(area.locked),
                            tr(area.lock_label()),
                        ))
                        .clicked()
                    {
                        return Some(Target::Lock(step.area));
                    }
                    if areas.iter().filter(|a| !a.full).nth(1).is_some()
                        && ui
                            .add(ActionButton::row(Glyph::Swap, tr("Move to Layer")))
                            .clicked()
                    {
                        self.layers.expanded = true;
                        self.layers.transfer = Some(step.area);
                        self.layers.collapsed.remove(&area.layer.id);
                        self.target = None;
                        ui.close();
                    }
                }
                action
            })
            .and_then(|r| r.inner)
            .filter(|_| !held);
        if command.is_some() || !open || (dock && !egui::Popup::is_id_open(ctx, id)) {
            self.target = None;
            egui::Popup::close_id(ctx, id);
        }
        command
    }
}

// Keep the two accents stable across the different workspace palettes.
// The labels, shape and check mark also convey scope without using color.
pub(super) fn scope_accent(dark: bool, full: bool) -> Color32 {
    match (dark, full) {
        (false, true) => Color32::from_rgb(29, 79, 152),
        (true, true) => Color32::from_rgb(151, 202, 255),
        (false, false) => Color32::from_rgb(132, 66, 8),
        (true, false) => Color32::from_rgb(255, 198, 125),
    }
}

impl CropSelection {
    pub(crate) fn has_adjustments(&self) -> bool {
        self.custom_layers()
            || self.photo_crop.is_some()
            || self
                .areas
                .iter()
                .any(|a| a.effect.inventory().next().is_some())
    }

    pub(crate) fn inventory_visible(&self, ctx: &egui::Context) -> bool {
        self.inventory_open
            .unwrap_or(ctx.content_rect().width() >= DOCK_WIDTH)
            && (self.has_adjustments() || self.inventory_menu.opened_empty && self.is_area_editor())
    }

    // A brush before the first stroke or a slider passing through zero
    // has no row yet. Keep the active tool and image at the same coordinates
    // as the docked preview without creating an empty panel or hit targets.
    pub(super) fn preview_size(&self, ctx: &egui::Context, mut size: Vec2) -> Vec2 {
        use egui::containers::panel::PanelState;
        if self.inventory_open != Some(false)
            && can_dock(ctx)
            && size.x == ctx.content_rect().width()
            && Floating::get(ctx).is_none()
            && self.areas[self.active].effect.mode() != crate::viewer::region_effect::Mode::Select
            && !self.has_adjustments()
        {
            let dock = PanelState::load(ctx, PANEL_ID.into())
                .map_or(DEFAULT_WIDTH, |state| state.rect.width());
            size.x -= dock.clamp(212., max_width(ctx.content_rect().width(), size.x));
        }
        size
    }

    fn inventory_history(&self) -> [bool; 2] {
        [self.can_step_area(false), self.can_step_area(true)]
    }

    pub(super) fn inventory_button(&mut self, ui: &mut egui::Ui, button: ActionButton<'_>) -> bool {
        let width = ui.ctx().content_rect().width();
        let dock = width >= DOCK_WIDTH;
        if self.has_adjustments() {
            self.inventory_menu.opened_empty = false;
        }
        let open = self.inventory_visible(ui.ctx());
        let response = ui.add(button.toggle(open));
        if dock || open {
            if response.clicked() {
                self.inventory_menu.opened_empty = !open && !self.has_adjustments();
                self.inventory_open = open.then_some(false);
            }
            response.on_hover_text(tr(if open {
                "Hide adjustments"
            } else {
                "Show adjustments"
            }));
            false
        } else {
            // On a small window reserve the whole canvas for the photo.
            egui::Popup::menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(296_f32.min(width - 36.));
                    ui.set_max_height((ui.ctx().content_rect().height() * 0.86).min(480.));
                    self.inventory_list(ui, false, self.inventory_history())
                })
                .and_then(|r| r.inner)
                .is_some_and(|action| self.perform_inventory(ui.ctx(), action))
        }
    }

    pub(super) fn inventory_panel(&mut self, ctx: &egui::Context, applying: bool) -> bool {
        self.inventory_menu.floating_rect = None;
        if !self.inventory_visible(ctx) {
            return false;
        }
        self.draw_inventory_panel(ctx, applying, self.inventory_history())
            .is_some_and(|action| self.perform_inventory(ctx, action))
    }

    // The viewer borrows the last applied composition for display. Defer
    // changes to the caller so only a fresh editing session can modify it.
    pub(crate) fn draw_inventory_panel(
        &mut self,
        ctx: &egui::Context,
        disabled: bool,
        history: [bool; 2],
    ) -> Option<Target> {
        self.inventory_menu.hovered = None;
        self.inventory_menu.held = None;
        let width = ctx.content_rect().width();
        let available = ctx.available_rect();
        let compact = !can_dock(ctx);
        let mut content = |ui: &mut egui::Ui| {
            if disabled
                || self.drawing.is_some()
                || self.ink.is_some()
                || self.trim_editor.is_some()
            {
                ui.disable();
            }
            self.inventory_list(ui, true, history)
        };
        // A narrow window can still show the panel after Apply or from View.
        // Don't overwrite the preferred dock when temporarily short on space.
        let fallback = || Floating {
            pos: available.right_top() + vec2(-310., 10.),
            width: 296.,
            grip: None,
        };
        if let Some(panel) = Floating::get(ctx).or_else(|| compact.then(fallback)) {
            let panel = if panel.grip.is_some() {
                panel.follow_pointer(ctx)
            } else {
                panel
            };
            // The bottom action strip is outside these bounds. Re-clamp on
            // every frame so that shrinking a window never strands the grip.
            let bounds = if available.width() < 250. || available.height() < 160. {
                ctx.content_rect()
            } else {
                available
            }
            .shrink(6.);
            let size = vec2(panel.width, 480.)
                .min(bounds.size())
                .max(Vec2::splat(1.));
            let mut pos = panel
                .pos
                .clamp(bounds.min, (bounds.max - size).max(bounds.min));
            // Keep the two close buttons separate in the top right corner.
            if pos.y < bounds.top() + 52. {
                pos.x = pos.x.min(bounds.right() - size.x - 52.).max(bounds.left());
            }
            let frame = theme::floating(ctx).inner_margin(egui::Margin::symmetric(12, 10));
            let shown = egui::Area::new(Floating::id())
                .order(egui::Order::Middle)
                .fixed_pos(pos)
                .default_size(size)
                .constrain_to(bounds)
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.set_width(size.x);
                    ui.set_max_height(size.y);
                    frame
                        .show(ui, |ui| {
                            ui.set_height((size.y - frame.total_margin().sum().y).max(1.));
                            content(ui)
                        })
                        .inner
                });
            self.inventory_menu.floating_rect = Some(shown.response.rect);
            return shown.inner;
        }
        egui::SidePanel::right(PANEL_ID)
            .frame(theme::bar(ctx, 10))
            .resizable(true)
            .default_width(DEFAULT_WIDTH)
            .width_range(212.0..=max_width(width, available.width()))
            .show(ctx, content)
            .inner
    }

    fn inventory_group(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        number: &mut usize,
        press: Option<Pos2>,
        dock: bool,
        layers: bool,
    ) -> Option<Target> {
        let area = &self.areas[idx];
        let can_transfer = layers && self.areas.len() > 1 + usize::from(self.areas[0].full);
        let can_add = area.shown()
            && (area.effect.mode() == crate::viewer::region_effect::Mode::Select
                || area.effect.can_add_step(area.full));
        let mut steps = area.effect.inventory().peekable();
        let first = steps.peek().map(|step| step.0);
        // Keep the target visible even before the first adjustment. An
        // empty selection still needs its padlock after the last deletion.
        let area_number = self.area_number(idx);
        let active = idx == self.active;
        let accent = scope_accent(ui.visuals().dark_mode, area.full);
        let surface = ui.visuals().window_fill();
        let fill = surface.lerp_to_gamma(accent, 0.07);
        let edge = ui
            .visuals()
            .window_stroke
            .color
            .lerp_to_gamma(accent, if active { 0.47 } else { 0.19 });
        ui.add_space(if idx == 0 { 2. } else { 11. });
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1_f32, edge))
            .inner_margin(6)
            .corner_radius(13)
            .show(ui, |ui| {
                ui.visuals_mut().selection.stroke.color = accent;
                ui.spacing_mut().item_spacing.y = 0.;
                let (mut choice, hover, hold) = soft::scope_header(
                    ui,
                    area,
                    area_number,
                    active,
                    idx,
                    soft::ScopeControls {
                        can_transfer,
                        // Preserve vertical space in the compact footer popup.
                        inline_add: can_add && !dock,
                    },
                    &mut self.inventory_menu.layers,
                );
                if can_transfer
                    && !area.full
                    && !area.layer.locked
                    && self.inventory_menu.layers.transfer == Some(idx)
                {
                    choice = Self::transfer_list(&self.areas, ui, idx).or(choice.take());
                }
                if hover && !area.full {
                    self.inventory_menu.hovered = Some(idx);
                }
                if hold {
                    self.inventory_menu.held = Some((idx, None));
                }
                if first.is_none() {
                    ui.weak(tr("No adjustments yet"));
                }
                while let Some((index, mode, enabled)) = steps.next() {
                    *number += 1;
                    let (icon, tool) = if mode.insert() {
                        area.effect.description()
                    } else {
                        let (icon, label) = mode.tool();
                        (icon, tr(label).to_owned())
                    };
                    let selected = active && index == area.effect.current_step();
                    let label = format!("{number}. {tool}");
                    let step = Step {
                        area: idx,
                        index,
                        label: &label,
                        tool: &tool,
                        icon,
                        number: *number,
                        off: !enabled || !area.shown(),
                        first: Some(index) == first,
                        last: steps.peek().is_none(),
                    };
                    if !step.first {
                        ui.add_space(2.);
                    }
                    let (response, action, hold) = step.card(ui, area, selected);
                    if hold {
                        self.inventory_menu.held = Some((idx, Some(index)));
                    }
                    if response.hovered() && !area.full {
                        self.inventory_menu.hovered = Some(idx);
                    }
                    if response.clicked() && !self.inventory_menu.holding {
                        choice = Some(Target::Step(idx, index, Command::Edit));
                    }
                    choice = action.or(choice.take());
                    let id = ui.make_persistent_id(("step-menu", idx, index, mode as u8));
                    choice = self
                        .inventory_menu
                        .show(&response, id, &step, &self.areas, press, dock)
                        .or(choice.take());
                }
                if dock && area.shown() {
                    let copy = first.is_some() && area.effect.accepts_effects();
                    let paste = self
                        .effects
                        .as_ref()
                        .is_some_and(|e| area.effect.can_paste_stack(e, area.full));
                    if can_add || copy || paste {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            if can_add
                                && soft::add_adjustment(
                                    ui,
                                    area,
                                    area_number,
                                    usize::from(copy) + usize::from(paste),
                                )
                            {
                                choice = Some(Target::Add(idx));
                            }
                            if copy
                                && ui
                                    .add(
                                        ActionButton::new(Glyph::Copy, "Copy adjustment stack")
                                            .compact(true)
                                            .quiet(),
                                    )
                                    .clicked()
                            {
                                choice = Some(Target::CopyStack(idx));
                            }
                            if paste
                                && ui
                                    .add(
                                        ActionButton::new(Glyph::Paste, "Paste adjustment stack")
                                            .compact(true)
                                            .quiet(),
                                    )
                                    .clicked()
                            {
                                choice = Some(Target::PasteStack(idx));
                            }
                        });
                    }
                }
                choice
            })
            .inner
    }

    fn inventory_list(
        &mut self,
        ui: &mut egui::Ui,
        dock: bool,
        history: [bool; 2],
    ) -> Option<Target> {
        let mut choice = soft::heading(ui, dock, history);
        egui::ScrollArea::vertical()
            .id_salt("adjustment-inventory-rows")
            .auto_shrink([false, !dock])
            .show(ui, |ui| {
                let mut number = 0;
                let press = self.inventory_menu.touch.long_press(ui, ui.clip_rect());
                choice = self
                    .layer_list(ui, &mut number, press, dock)
                    .or(choice.take());
                if self.photo_crop.is_some() {
                    ui.add_space(5.);
                    let label = format!("{}. {}", number + 1, tr("Crop Image"));
                    if ui.add(ActionButton::row(Glyph::Crop, &label)).clicked() {
                        choice = Some(Target::Crop);
                    }
                }
            });
        if choice.is_some()
            && !dock
            && (!matches!(choice, Some(Target::Visibility(..) | Target::Layer(..)))
                || matches!(choice, Some(Target::Layer(_, LayerCommand::Move))))
        {
            ui.close();
        }
        choice
    }

    pub(crate) fn revisit_inventory(&mut self, ctx: &egui::Context, choice: Target) {
        // Selecting an existing tool is navigation. Management commands,
        // however, must be undoable from the first frame of the editor.
        let change = !matches!(
            choice,
            Target::Step(_, _, Command::Edit)
                | Target::Add(_)
                | Target::CopyStack(_)
                | Target::Crop
        );
        if change {
            self.begin_history();
        }
        if self.perform_inventory(ctx, choice) {
            self.start_trim(false);
        }
        if change {
            self.record_history(ctx);
        }
    }

    // The floating Adjust header is also reachable before the first edit.
    // Show the new group on a wide canvas. On small screens keep the
    // destination list in the footer popup so it doesn't cover the photo.
    pub(super) fn add_layer_from_adjust(&mut self, ctx: &egui::Context) {
        self.perform_inventory(ctx, Target::Layer(self.active, LayerCommand::New));
        if ctx.content_rect().width() >= DOCK_WIDTH {
            self.inventory_open = Some(true);
            self.inventory_menu.opened_empty = !self.has_adjustments();
        }
        self.toolbar.open_adjust(false);
    }

    fn perform_inventory(&mut self, ctx: &egui::Context, choice: Target) -> bool {
        match choice {
            Target::Layer(idx, command) => {
                if matches!(command, LayerCommand::New | LayerCommand::Transfer(_)) {
                    self.inventory_menu.layers.expanded = true;
                    self.inventory_menu.layers.collapsed.clear();
                    self.inventory_menu.layers.reveal = true;
                }
                self.inventory_menu.layers.transfer = None;
                self.inventory_menu.layers.options = None;
                if matches!(command, LayerCommand::Move) && ctx.content_rect().width() >= DOCK_WIDTH
                {
                    self.inventory_open = Some(true);
                }
                self.layer_command(idx, command);
                self.toolbar.clear_preview();
                ctx.request_repaint();
                false
            }
            Target::CopyStack(idx) => {
                self.effects = self.areas[idx].effect.effects();
                ctx.request_repaint();
                false
            }
            Target::PasteStack(idx) => {
                self.activate(idx);
                let area = &mut self.areas[idx];
                if let Some(e) = &self.effects {
                    area.effect.append_stack(ctx, e, area.full);
                    area.look = None;
                    self.toolbar.for_effect(&area.effect);
                }
                ctx.request_repaint();
                false
            }
            Target::Add(idx) => {
                self.activate(idx);
                if self.areas[idx].effect.mode() == crate::viewer::region_effect::Mode::Select {
                    self.toolbar.open_adjust(false);
                } else {
                    self.toolbar.open_add();
                }
                ctx.request_repaint();
                false
            }
            Target::Step(idx, step, command) => {
                self.activate(idx);
                let area = &mut self.areas[idx];
                match command {
                    Command::Edit => area.effect.select_step(ctx, step),
                    Command::Up | Command::Down => {
                        area.effect
                            .move_inventory_step(ctx, step, matches!(command, Command::Up));
                    }
                    Command::MoveTo(dest) => {
                        area.effect.move_inventory_step_to(ctx, step, dest);
                    }
                    Command::Remove => {
                        area.effect.delete_inventory_step(ctx, step);
                        if !area.effect.has_color() {
                            area.look = None;
                        }
                    }
                }
                self.toolbar.for_effect(&area.effect);
                ctx.request_repaint();
                false
            }
            Target::Visibility(idx, step) => {
                if let Some(area) = self.areas.get_mut(idx) {
                    if let Some(i) = step {
                        area.effect.flip_step(i);
                    } else {
                        area.visible = !area.visible;
                    }
                }
                ctx.request_repaint();
                false
            }
            Target::Lock(idx) => {
                self.toggle_lock(idx);
                ctx.request_repaint();
                false
            }
            Target::Crop => true,
            Target::Hide => {
                self.inventory_menu.opened_empty = false;
                self.inventory_open = Some(false);
                ctx.request_repaint();
                false
            }
            Target::History(redo) => {
                self.step_area(ctx, redo);
                false
            }
        }
    }
}

// This state belongs exclusively to the panel. Never put preview visibility
// into the document, history, clipboard, autosaves or an export.
struct Peek {
    key: (usize, Option<usize>, bool),
    ready: std::sync::mpsc::Receiver<image::RgbaImage>,
    texture: Option<egui::TextureHandle>,
}
impl CropSelection {
    pub(crate) fn peek_texture(
        &mut self,
        ctx: &egui::Context,
        trim: bool,
    ) -> Option<egui::TextureId> {
        let menu = &mut self.inventory_menu;
        let Some((idx, step)) = menu
            .held
            .filter(|_| ctx.input(|i| i.pointer.primary_down()))
        else {
            menu.preview = None;
            return None;
        };
        let key = (idx, step, trim);
        if menu.preview.as_ref().is_none_or(|p| p.key != key) {
            let mut areas = self.areas.clone();
            let a = areas.get_mut(idx)?;
            if let Some(i) = step {
                a.effect.flip_step(i);
            } else {
                a.visible = !a.visible;
            }
            let crop = self.photo_crop.filter(|_| trim);
            let (tx, ready) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut pixels = areas[0].effect.sample_image().clone();
                Self::render_into(&areas, &mut pixels, true);
                if let Some(CropAction::Apply {
                    x,
                    y,
                    width,
                    height,
                }) = crop.and_then(|r| pixel_bounds(r, [pixels.width(), pixels.height()]))
                {
                    pixels = image::imageops::crop_imm(&pixels, x, y, width, height).to_image();
                }
                let _ = tx.send(pixels);
                ctx.request_repaint();
            });
            menu.preview = Some(Peek {
                key,
                ready,
                texture: None,
            });
        }
        let peek = menu.preview.as_mut()?;
        if let Ok(p) = peek.ready.try_recv() {
            peek.texture = Some(ctx.load_texture(
                "Visibility preview",
                egui::ColorImage::from_rgba_unmultiplied(
                    [p.width() as usize, p.height() as usize],
                    p.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            ));
        }
        peek.texture.as_ref().map(|t| t.id())
    }
    pub(crate) fn hover_outline(&self, ui: &egui::Ui, image: Rect, size: [u32; 2], trimmed: bool) {
        let Some(a) = self
            .menu
            .hovered
            .or(self.inventory_menu.hovered)
            .and_then(|i| self.areas.get(i))
        else {
            return;
        };
        if !a.layer.visible || !a.has_selection() || self.inventory_menu.held.is_some() {
            return;
        }
        let p = ui.painter().with_clip_rect(image.intersect(ui.clip_rect()));
        let mut rect = a.fitted(size);
        if trimmed && let Some(crop) = self.photo_crop {
            rect = Rect::from_min_max(
                ((rect.min - crop.min) / crop.size()).to_pos2(),
                ((rect.max - crop.min) / crop.size()).to_pos2(),
            );
        }
        let r = from_image(image, rect);
        a.draw_outline(&p, r, Stroke::new(3.5_f32, Color32::from_black_alpha(160)));
        a.draw_outline(
            &p,
            r,
            Stroke::new(
                2_f32,
                scope_accent(ui.visuals().dark_mode, false).lerp_to_gamma(Color32::WHITE, 0.25),
            ),
        );
    }
}
