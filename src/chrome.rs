//! Compact pictograms and accessible controls for Seyir’s toolbar.
use crate::{canvas::Canvas, theme};
use eframe::egui::{
    self, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

const TILE_SIZE: f32 = 33.;
const ROW_HEIGHT: f32 = 35.;
const TILE_CORNER: u8 = 5;

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    File,
    OpenImage,
    OpenFolder,
    Save,
    SaveAs,
    Print,
    Trash,
    FolderPane,
    Previous,
    Next,
    ZoomOut,
    Fit,
    Actual,
    ZoomIn,
    Rotate,
    RotateLeft,
    LightColor,
    Crop,
    FlipHorizontal,
    FlipVertical,
    Undo,
    Redo,
    Copy,
    CopyResized,
    Edit,
    Info,
    Fullscreen,
    Play,
    Stop,
    More,
    Settings,
}

pub(crate) enum EditAction {
    LightColor,
    Crop,
    FlipHorizontal,
    FlipVertical,
    Undo,
    Redo,
    OpenInBediz { rendered: bool },
    CopyToBediz,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum BedizCommand {
    #[default]
    Unavailable,
    Clipboard {
        busy: bool,
    },
    File {
        can_open_original: bool,
    },
}

impl BedizCommand {
    fn show(self, ui: &mut Ui, angle: f32) -> Option<EditAction> {
        match self {
            Self::Unavailable => {
                menu_button(ui, Icon::Edit, "Edit in Bediz", false, "")
                    .on_disabled_hover_text("Bediz is not installed");
                None
            }
            Self::Clipboard { busy } => menu_item(ui, Icon::Edit, "Copy and Open Bediz", !busy, "")
                .then_some(EditAction::CopyToBediz),
            Self::File {
                can_open_original: true,
            } if angle == 0. => menu_item(ui, Icon::Edit, "Edit in Bediz", true, "")
                .then_some(EditAction::OpenInBediz { rendered: false }),
            Self::File {
                can_open_original: false,
            } => menu_item(ui, Icon::Edit, "Edit in Bediz", true, "")
                .then_some(EditAction::OpenInBediz { rendered: true }),
            Self::File { .. } => submenu(ui, Icon::Edit, "Edit in Bediz", |ui| {
                if menu_item(ui, Icon::OpenImage, "Open original", true, "") {
                    return Some(EditAction::OpenInBediz { rendered: false });
                }
                menu_item(ui, Icon::Edit, "Open rendered PNG copy", true, "")
                    .then_some(EditAction::OpenInBediz { rendered: true })
            })
            .flatten(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EditTools {
    pub enabled: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub bediz: BedizCommand,
}

impl EditTools {
    fn history_menu(self, ui: &mut Ui) -> Option<EditAction> {
        let shortcut = |modifiers, key| {
            ui.ctx()
                .format_shortcut(&egui::KeyboardShortcut::new(modifiers, key))
        };
        let undo = shortcut(egui::Modifiers::COMMAND, egui::Key::Z);
        let redo = if cfg!(target_os = "macos") {
            shortcut(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            )
        } else {
            shortcut(egui::Modifiers::COMMAND, egui::Key::Y)
        };
        if menu_item(ui, Icon::Undo, "Undo", self.enabled && self.can_undo, &undo) {
            return Some(EditAction::Undo);
        }
        menu_item(ui, Icon::Redo, "Redo", self.enabled && self.can_redo, &redo)
            .then_some(EditAction::Redo)
    }

    pub(crate) fn show(self, ui: &mut Ui) -> Option<EditAction> {
        [
            (
                Icon::FlipHorizontal,
                "Flip Horizontal",
                self.enabled,
                EditAction::FlipHorizontal,
            ),
            (
                Icon::FlipVertical,
                "Flip Vertical",
                self.enabled,
                EditAction::FlipVertical,
            ),
        ]
        .into_iter()
        .find_map(|(icon, label, enabled, action)| {
            menu_item(ui, icon, label, enabled, "").then_some(action)
        })
    }
}

pub(crate) struct Tile<'a> {
    icon: Icon,
    label: &'a str,
    hint: Option<&'a str>,
    enabled: bool,
    selected: Option<bool>,
    caption: bool,
    min_width: f32,
}

impl<'a> Tile<'a> {
    pub(crate) fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            hint: None,
            enabled: true,
            selected: None,
            caption: false,
            min_width: 0.,
        }
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub(crate) fn caption(mut self, visible: bool) -> Self {
        self.caption = visible;
        self
    }

    pub(crate) fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub(crate) fn show(self, ui: &mut Ui) -> Response {
        let hint = self.hint.unwrap_or(self.label);
        let response = self.button(ui);
        if response.enabled() {
            response.on_hover_text(hint)
        } else {
            response.on_disabled_hover_text(hint)
        }
    }

    pub(crate) fn button(self, ui: &mut Ui) -> Response {
        let settings = matches!(self.icon, Icon::Settings);
        let galley = self.caption.then(|| {
            ui.painter().layout_no_wrap(
                self.label.into(),
                FontId::proportional(12.5),
                ui.visuals().text_color(),
            )
        });
        let caption_width = galley.as_ref().map_or(0., |label| label.size().x + 6.);
        let icon_width = if self.caption {
            28.
        } else if settings {
            30.
        } else {
            TILE_SIZE
        };
        let width = icon_width + caption_width;
        let height = if settings { 26. } else { TILE_SIZE };
        let size = vec2(width.max(self.min_width), height);
        let response = ui
            .add_enabled_ui(self.enabled, |ui| {
                ui.allocate_exact_size(size, Sense::click())
            })
            .inner
            .1;
        let clickable = response.enabled();
        response.widget_info(|| match self.selected {
            Some(selected) => {
                WidgetInfo::selected(WidgetType::Checkbox, clickable, selected, self.label)
            }
            None => WidgetInfo::labeled(WidgetType::Button, clickable, self.label),
        });
        if ui.is_rect_visible(response.rect) {
            let pressed = clickable && response.is_pointer_button_down_on();
            let selected = clickable && self.selected == Some(true);
            let visuals = ui.visuals();
            let surface = visuals.panel_fill;
            let tone = self.icon.ink(ui);
            let painter = ui.painter();
            let face = response.rect.shrink(1.);
            let mut ink = tone;
            if selected {
                let (fill, active_ink) =
                    theme::selected_tool_colors(surface, tone, visuals.text_color());
                painter.rect_filled(face, TILE_CORNER, fill);
                ink = active_ink;
            } else if pressed || (clickable && response.hovered()) {
                let intensity = if pressed { 0.12 } else { 0.08 };
                painter.rect_filled(face, TILE_CORNER, surface.lerp_to_gamma(tone, intensity));
            } else if !clickable {
                ink = surface.lerp_to_gamma(tone, 0.55);
            }
            if response.has_focus() {
                painter.rect_stroke(
                    face,
                    TILE_CORNER,
                    Stroke::new(1_f32, tone),
                    StrokeKind::Inside,
                );
            }
            let center = if self.caption {
                pos2(
                    response.rect.left() + icon_width * 0.5,
                    response.rect.center().y,
                )
            } else {
                response.rect.center()
            };
            let nudge = if pressed { 0.5 } else { 0. };
            self.icon.paint(painter, center + vec2(0., nudge), ink);
            if let Some(label) = galley {
                let at = pos2(
                    response.rect.left() + icon_width - 3.,
                    center.y - label.size().y * 0.5,
                );
                let label_ink = if selected {
                    visuals.text_color()
                } else if clickable {
                    visuals.weak_text_color()
                } else {
                    surface.lerp_to_gamma(visuals.weak_text_color(), 0.52)
                };
                painter.galley_with_override_text_color(at, label, label_ink);
            }
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

pub(crate) fn row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing = vec2(8., 5.);
        add(ui);
    });
}

pub(crate) fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    if ui.layout().is_vertical() {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            add(ui);
        });
    } else {
        let size = vec2(ui.available_size_before_wrap().x, ROW_HEIGHT);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            add(ui);
        });
    }
}

pub(crate) fn brand(ui: &mut Ui, texture: &egui::TextureHandle) -> Response {
    ui.add(egui::Image::new((texture.id(), Vec2::splat(31.))).alt_text("Seyir"))
}

pub(crate) fn file_menu(ui: &mut Ui, add: impl FnMut(&mut Ui)) -> Response {
    let file = Tile::new(Icon::File, "File").button(ui);
    let open = file.clicked().then_some(egui::SetOpenCommand::Toggle);
    tool_menu(ui, &file, open, add);
    file
}

pub(crate) fn copy_menu(ui: &mut Ui, enabled: bool, add: impl FnMut(&mut Ui)) -> Response {
    let copy = Tile::new(Icon::Copy, "Copy Image")
        .enabled(enabled)
        .button(ui);
    if copy.enabled() {
        let keyboard = copy.has_focus()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
        let open = keyboard.then_some(egui::SetOpenCommand::Bool(true));
        tool_menu(ui, &copy, open, add);
    }
    copy
}

fn tool_menu(
    ui: &mut Ui,
    button: &Response,
    open: Option<egui::SetOpenCommand>,
    mut add: impl FnMut(&mut Ui),
) {
    let frame = theme::floating(ui.ctx());
    let align = if ui.layout().is_vertical() {
        egui::RectAlign::RIGHT_START
    } else {
        egui::RectAlign::BOTTOM_START
    };
    let mut contents = |ui: &mut Ui| {
        ui.set_width(COMPACT_MENU_WIDTH);
        add(ui);
    };
    let popup = egui::Popup::menu(button)
        .open_memory(open)
        .align(align)
        .gap(2.)
        .frame(frame);
    if popup.show(&mut contents).is_none() {
        let mut tooltip = egui::Tooltip::for_enabled(button).width(COMPACT_MENU_WIDTH);
        let id = egui::Tooltip::next_tooltip_id(ui.ctx(), button.id);
        if pointer_at_submenu(ui.ctx(), id) {
            tooltip.popup = tooltip.popup.open(true);
        }
        tooltip.popup = tooltip
            .popup
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .frame(frame)
            .align(align)
            .gap(2.);
        tooltip.show(contents);
    }
}

pub(crate) fn menu_item(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    shortcut: &str,
) -> bool {
    if menu_button(ui, icon, label, enabled, shortcut).clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(crate) fn focus_first_menu_item(ui: &Ui) {
    let id = ui.id().with("focus-first-menu-item");
    ui.data_mut(|data| data.insert_temp(id, true));
}

fn menu_button(ui: &mut Ui, icon: Icon, label: &str, enabled: bool, shortcut: &str) -> Response {
    const LABEL_LEFT: f32 = 28.;
    const RIGHT_PADDING: f32 = 7.;
    let visuals = ui.visuals();
    let surface = visuals.window_fill();
    let tone = icon.ink(ui);
    let text_ink = visuals.text_color();
    let muted_ink = visuals.weak_text_color();
    let border = visuals.window_stroke.color;
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(13.), text_ink);
    let hint = (!shortcut.is_empty() && shortcut != "›").then(|| {
        let key = shortcut.replace("Cmd+", "⌘");
        ui.painter()
            .layout_no_wrap(key, FontId::proportional(10.5), muted_ink)
    });
    let trailing = hint.as_ref().map_or_else(
        || {
            if shortcut == "›" {
                18.
            } else {
                RIGHT_PADDING
            }
        },
        |key| key.size().x + 21.,
    );
    let width = ui
        .min_rect()
        .width()
        .max(LABEL_LEFT + text.size().x + trailing);
    let (rect, response) = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_exact_size(vec2(width, 27.), Sense::click())
        })
        .inner;
    let active = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label));
    if active
        && ui.data_mut(|data| {
            data.remove_temp::<bool>(ui.id().with("focus-first-menu-item"))
                .unwrap_or(false)
        })
    {
        response.request_focus();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active
            && (response.hovered() || response.has_focus() || response.is_pointer_button_down_on())
        {
            let fill = surface.lerp_to_gamma(tone, 0.14);
            let focus = if response.has_focus() {
                Stroke::new(1_f32, tone)
            } else {
                Stroke::NONE
            };
            painter.rect(rect, 4, fill, focus, StrokeKind::Inside);
        }
        let icon_ink = if active {
            tone
        } else {
            surface.lerp_to_gamma(muted_ink, 0.65)
        };
        let ink = if active {
            text_ink
        } else {
            surface.lerp_to_gamma(muted_ink, 0.78)
        };
        icon.paint(painter, rect.left_center() + vec2(13., 0.), icon_ink);
        let left = rect.left_center() + vec2(LABEL_LEFT, -text.size().y / 2.);
        painter.galley_with_override_text_color(left, text, ink);
        if let Some(hint) = hint {
            let badge = Rect::from_center_size(
                rect.right_center() - vec2(RIGHT_PADDING + (hint.size().x + 8.) * 0.5, 0.),
                vec2(hint.size().x + 8., 17.),
            );
            painter.rect(
                badge,
                3,
                surface.lerp_to_gamma(border, 0.25),
                Stroke::new(1_f32, border),
                StrokeKind::Inside,
            );
            painter.galley_with_override_text_color(
                badge.center() - hint.size() * 0.5,
                hint,
                muted_ink,
            );
        } else if shortcut == "›" {
            let at = rect.right_center() - vec2(11., 0.);
            painter.line(
                vec![
                    at + vec2(-1.5, -3.5),
                    at + vec2(2., 0.),
                    at + vec2(-1.5, 3.5),
                ],
                Stroke::new(1.35_f32, muted_ink),
            );
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

const COMPACT_MENU_WIDTH: f32 = 152.;

fn pointer_at_submenu(ctx: &egui::Context, menu_id: egui::Id) -> bool {
    use egui::containers::menu::MenuState;

    let submenu = MenuState::from_id(ctx, menu_id, |state| state.open_item);
    submenu
        .and_then(|id| ctx.read_response(id))
        .zip(ctx.read_response(menu_id))
        .is_some_and(|(submenu, menu)| {
            let area = menu.rect.union(submenu.rect);
            ctx.pointer_hover_pos()
                .is_some_and(|pos| area.contains(pos))
        })
}

pub(crate) fn submenu<R>(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let row = menu_button(ui, icon, label, true, "›");
    let config = egui::containers::menu::MenuConfig::new().style(theme::menu_style);
    egui::containers::menu::SubMenu::new()
        .config(config)
        .show(ui, &row, |ui| {
            ui.set_width(COMPACT_MENU_WIDTH);
            if row.clicked() && !row.clicked_by(egui::PointerButton::Primary) {
                focus_first_menu_item(ui);
            }
            content(ui)
        })
        .map(|popup| popup.inner)
}

const EDIT_IMAGE: &str = "Edit image";

pub(crate) fn edit_menu_commands(
    ui: &mut Ui,
    canvas: &mut Canvas,
    enabled: bool,
    tools: EditTools,
) -> Option<EditAction> {
    use egui::containers::menu::{MenuState, SubMenu};
    if let Some(action) = tools.history_menu(ui) {
        return Some(action);
    }
    let row = menu_button(ui, Icon::Crop, EDIT_IMAGE, enabled, "›");
    if !enabled {
        return None;
    }
    let shortcut = edit_shortcut(ui, row.has_focus());
    if shortcut {
        let id = SubMenu::id_from_widget_id(row.id);
        MenuState::mark_shown(ui.ctx(), id);
        MenuState::from_ui(ui, |state, _| state.open_item = Some(id));
    }
    let focus = shortcut || (row.clicked() && !row.clicked_by(egui::PointerButton::Primary));
    let config = egui::containers::menu::MenuConfig::new()
        .style(theme::menu_style)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::SubMenu::new()
        .config(config)
        .show(ui, &row, |ui| edit_panel(ui, canvas, tools, focus))
        .and_then(|response| response.inner)
}

fn edit_buttons(
    ui: &mut Ui,
    canvas: &mut Canvas,
    enabled: bool,
    can_rotate: bool,
    compact: bool,
) -> [Response; 2] {
    let vertical = ui.layout().is_vertical();
    let compact = compact || vertical;
    let mut draw = |ui: &mut Ui| {
        let rotate = Tile::new(Icon::Rotate, "Rotate right 90°")
            .enabled(enabled && can_rotate)
            .show(ui);
        if rotate.clicked() {
            canvas.rotate_by(90.);
        }
        let text = if compact { "▾" } else { "Edit image ▾" };
        let edit = ui.add_enabled(
            enabled,
            egui::Button::new(text).min_size(vec2(19., TILE_SIZE)),
        );
        edit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, EDIT_IMAGE));
        [rotate, edit.on_hover_text(EDIT_IMAGE)]
    };
    if vertical {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.;
            draw(ui)
        })
        .inner
    } else {
        draw(ui)
    }
}

fn edit_shortcut(ui: &Ui, focused: bool) -> bool {
    focused && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10))
}

pub(crate) fn edit_dropdown(
    ui: &mut Ui,
    canvas: &mut Canvas,
    enabled: bool,
    compact: bool,
    tools: EditTools,
) -> Option<EditAction> {
    let [rotate, edit] = edit_buttons(ui, canvas, enabled, tools.enabled, compact);
    if !enabled {
        return None;
    }
    let keyboard = edit_shortcut(ui, rotate.has_focus() || edit.has_focus());
    let align = if ui.layout().is_vertical() {
        egui::RectAlign::RIGHT_START
    } else {
        egui::RectAlign::BOTTOM_START
    };
    let mut popup = egui::Popup::menu(&edit)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(align)
        .gap(3.)
        .frame(theme::menu_frame(ui.style()).inner_margin(9));
    if keyboard {
        popup = popup.open_memory(egui::SetOpenCommand::Bool(true));
    }
    let focus = keyboard || (edit.clicked() && !edit.clicked_by(egui::PointerButton::Primary));
    popup
        .show(|ui| {
            ui.set_width(EDIT_MENU_WIDTH);
            if let Some(action) = tools.history_menu(ui) {
                return Some(action);
            }
            ui.separator();
            edit_panel(ui, canvas, tools, focus)
        })
        .and_then(|popup| popup.inner)
}

const EDIT_MENU_WIDTH: f32 = 169.;

fn edit_panel(
    ui: &mut Ui,
    canvas: &mut Canvas,
    tools: EditTools,
    focus_first: bool,
) -> Option<EditAction> {
    let accent = Icon::Rotate.ink(ui);
    ui.set_width(EDIT_MENU_WIDTH);
    ui.spacing_mut().item_spacing = vec2(5., 4.);
    let crop = menu_button(ui, Icon::Crop, "Crop…", tools.enabled, "");
    if focus_first && tools.enabled {
        crop.request_focus();
    }
    if crop.clicked() {
        ui.close();
        return Some(EditAction::Crop);
    }
    if menu_item(ui, Icon::LightColor, "Light & Color…", tools.enabled, "") {
        return Some(EditAction::LightColor);
    }
    let action = ui
        .with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            tools.show(ui)
        })
        .inner;
    ui.separator();
    let rotation_label = ui
        .horizontal(|ui| {
            let label = ui.label(egui::RichText::new("Rotation").strong().size(14.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let reset = ui.add_enabled(
                    tools.enabled && canvas.angle != 0.,
                    egui::Button::new("Reset rotation").frame(false),
                );
                if reset.clicked() {
                    canvas.angle = 0.;
                }
            });
            label.id
        })
        .inner;

    let button_width = (EDIT_MENU_WIDTH - ui.spacing().item_spacing.x) * 0.5;
    ui.horizontal(|ui| {
        let left = Tile::new(Icon::RotateLeft, "90° left")
            .enabled(tools.enabled)
            .caption(true)
            .min_width(button_width)
            .button(ui);
        if focus_first && !tools.enabled {
            left.request_focus();
        }
        if left.clicked() {
            canvas.rotate_by(-90.);
        }
        if Tile::new(Icon::Rotate, "90° right")
            .enabled(tools.enabled)
            .caption(true)
            .min_width(button_width)
            .button(ui)
            .clicked()
        {
            canvas.rotate_by(90.);
        }
    });

    ui.horizontal(|ui| {
        if !tools.enabled {
            ui.disable();
        }
        let value_size = vec2(62., 24.);
        ui.spacing_mut().interact_size.y = value_size.y;
        ui.spacing_mut().slider_width =
            ui.available_width() - value_size.x - ui.spacing().item_spacing.x;
        ui.visuals_mut().selection.bg_fill = ui.visuals().window_fill().lerp_to_gamma(accent, 0.43);
        ui.add(
            egui::Slider::new(&mut canvas.angle, -180.0..=180.0)
                .fixed_decimals(1)
                .show_value(false)
                .trailing_fill(true),
        )
        .labelled_by(rotation_label);
        ui.add_sized(
            value_size,
            egui::DragValue::new(&mut canvas.angle)
                .range(-180.0..=180.0)
                .update_while_editing(false)
                .speed(0.2)
                .fixed_decimals(1)
                .suffix("°"),
        )
        .labelled_by(rotation_label);
    });
    ui.separator();
    action.or_else(|| tools.bediz.show(ui, canvas.angle))
}

impl Icon {
    fn ink(self, ui: &Ui) -> Color32 {
        let (light, dark) = match self {
            Self::OpenFolder | Self::FolderPane | Self::Edit | Self::Save | Self::SaveAs => {
                ([130, 77, 14], [255, 193, 106])
            }
            Self::Trash => ([155, 55, 55], [247, 158, 158]),
            Self::ZoomOut
            | Self::ZoomIn
            | Self::Fit
            | Self::Actual
            | Self::Fullscreen
            | Self::Print
            | Self::Play
            | Self::Stop => ([10, 108, 106], [116, 229, 215]),
            Self::Previous | Self::Next | Self::More | Self::Settings => {
                ([58, 78, 123], [170, 190, 235])
            }
            Self::Rotate
            | Self::RotateLeft
            | Self::LightColor
            | Self::Crop
            | Self::FlipHorizontal
            | Self::FlipVertical
            | Self::Undo
            | Self::Redo => ([107, 61, 166], [203, 167, 255]),
            Self::File | Self::OpenImage | Self::Copy | Self::CopyResized | Self::Info => {
                ([44, 84, 166], [149, 188, 255])
            }
        };
        let [r, g, b] = if ui.visuals().dark_mode { dark } else { light };
        Color32::from_rgb(r, g, b)
    }

    fn paint(self, painter: &Painter, center: Pos2, ink: Color32) {
        let direction = if matches!(self, Self::RotateLeft | Self::Redo) {
            -1.
        } else {
            1.
        };
        let point = |x, y| center + vec2((x - 12.) * direction, y - 12.) * 0.9;
        let stroke = Stroke::new(1.65_f32, ink);
        let line = |points: &[(f32, f32)]| {
            painter.add(Shape::line(
                points.iter().map(|&(x, y)| point(x, y)).collect(),
                stroke,
            ));
        };
        let outline = |x1, y1, x2, y2| {
            painter.rect_stroke(
                Rect::from_min_max(point(x1, y1), point(x2, y2)),
                2,
                stroke,
                StrokeKind::Middle,
            );
        };
        let dot = |x, y, radius| {
            painter.circle_filled(point(x, y), radius, ink);
        };
        let circle = |x, y, radius| {
            painter.circle_stroke(point(x, y), radius, stroke);
        };
        let corners = |outer: f32, inner: f32| {
            for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                line(&[
                    (12. + x * outer, 12. + y * inner),
                    (12. + x * outer, 12. + y * outer),
                    (12. + x * inner, 12. + y * outer),
                ]);
            }
        };
        match self {
            Self::File => {
                line(&[
                    (6., 3.),
                    (14., 3.),
                    (19., 8.),
                    (19., 21.),
                    (6., 21.),
                    (6., 3.),
                ]);
                line(&[(14., 3.), (14., 8.), (19., 8.)]);
                line(&[(9.2, 12.5), (15.5, 12.5)]);
                line(&[(9.2, 16.5), (15.5, 16.5)]);
            }
            Self::OpenImage => {
                outline(3.5, 4.5, 20.5, 19.5);
                dot(8.5, 9., 1.5);
                line(&[
                    (4., 16.5),
                    (8.5, 12.8),
                    (12., 15.5),
                    (16.3, 11.5),
                    (20., 15.),
                ]);
            }
            Self::OpenFolder => {
                line(&[
                    (3.5, 19.),
                    (3.5, 5.5),
                    (9.3, 5.5),
                    (12., 8.),
                    (19.5, 8.),
                    (19.5, 11.),
                ]);
                line(&[(3.5, 19.), (6.5, 11.), (22., 11.), (19., 19.), (3.5, 19.)]);
            }
            Self::Save | Self::SaveAs => {
                let x = if matches!(self, Self::SaveAs) {
                    9.5
                } else {
                    12.
                };
                line(&[(x, 3.), (x, 13.)]);
                line(&[(x - 4., 9.3), (x, 13.3), (x + 4., 9.3)]);
                line(&[(4., 14.5), (4., 20.), (20., 20.), (20., 14.5)]);
                if matches!(self, Self::SaveAs) {
                    line(&[(16., 6.5), (22., 6.5)]);
                    line(&[(19., 3.5), (19., 9.5)]);
                }
            }
            Self::Print => {
                line(&[(7., 9.), (7., 3.5), (17., 3.5), (17., 9.)]);
                line(&[
                    (7., 16.5),
                    (3.5, 16.5),
                    (3.5, 9.),
                    (20.5, 9.),
                    (20.5, 16.5),
                    (17., 16.5),
                ]);
                outline(7., 14., 17., 21.);
                dot(17., 11.5, 1.);
            }
            Self::FolderPane => {
                outline(3.5, 5., 20.5, 19.);
                line(&[(9.2, 5.), (9.2, 19.)]);
                line(&[(12.4, 9.2), (17.6, 9.2)]);
                line(&[(12.4, 14.8), (17.6, 14.8)]);
            }
            Self::Play => {
                painter.add(Shape::convex_polygon(
                    vec![point(8., 4.), point(20., 12.), point(8., 20.)],
                    ink,
                    Stroke::NONE,
                ));
            }
            Self::Stop => {
                painter.rect_filled(
                    Rect::from_min_max(point(5.5, 5.5), point(18.5, 18.5)),
                    2,
                    ink,
                );
            }
            Self::More => {
                dot(5., 12., 1.45);
                dot(12., 12., 1.45);
                dot(19., 12., 1.45);
            }
            Self::Previous => line(&[(14.3, 5.8), (8.1, 12.), (14.3, 18.2)]),
            Self::Next => line(&[(9.7, 5.8), (15.9, 12.), (9.7, 18.2)]),
            Self::ZoomOut | Self::ZoomIn => {
                circle(10.2, 10.2, 5.3);
                line(&[(14.6, 14.6), (20.1, 20.1)]);
                line(&[(7.4, 10.2), (13., 10.2)]);
                if matches!(self, Self::ZoomIn) {
                    line(&[(10.2, 7.4), (10.2, 13.)]);
                }
            }
            Self::Fit => {
                corners(9., 5.);
                outline(8., 8.6, 16., 15.4);
            }
            Self::Actual => {
                outline(2.5, 5., 21.5, 19.);
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "1:1",
                    FontId::monospace(8.1),
                    ink,
                );
            }
            Self::Rotate | Self::RotateLeft => {
                let arc = (0..=16)
                    .map(|step| {
                        let angle = (40. + 265. * step as f32 / 16.).to_radians();
                        (12. + 7.2 * angle.cos(), 12. + 7.2 * angle.sin())
                    })
                    .collect::<Vec<_>>();
                line(&arc);
                let tip = arc[16];
                line(&[(12.1, 6.2), tip, (16.7, 2.8)]);
                dot(12., 12., 1.6);
            }
            Self::LightColor => {
                circle(12., 12., 4.);
                for (dx, dy) in [(0., 1.), (1., 0.), (0.707, 0.707), (0.707, -0.707)] {
                    for sign in [-1., 1.] {
                        line(&[
                            (12. + 6.2 * dx * sign, 12. + 6.2 * dy * sign),
                            (12. + 9. * dx * sign, 12. + 9. * dy * sign),
                        ]);
                    }
                }
            }
            Self::Crop => {
                line(&[(7., 3.), (7., 17.), (21., 17.)]);
                line(&[(3., 7.), (17., 7.), (17., 21.)]);
                line(&[(17., 7.), (20.5, 3.5)]);
            }
            Self::FlipHorizontal | Self::FlipVertical => {
                let transform = |(x, y)| {
                    if matches!(self, Self::FlipVertical) {
                        (24. - y, x)
                    } else {
                        (x, y)
                    }
                };
                for shape in [
                    [(3., 7.), (8.5, 12.), (3., 17.), (3., 7.)],
                    [(21., 7.), (15.5, 12.), (21., 17.), (21., 7.)],
                ] {
                    line(&shape.map(transform));
                }
                for y in [4.5, 9.5, 14.5, 19.5] {
                    line(&[(12., y), (12., y + 1.5)].map(transform));
                }
            }
            Self::Trash => {
                line(&[(4., 6.), (20., 6.)]);
                line(&[(9., 5.), (9., 3.5), (15., 3.5), (15., 5.)]);
                line(&[(6., 8.), (7., 20.), (17., 20.), (18., 8.)]);
                line(&[(10., 9.), (10.5, 17.)]);
                line(&[(14., 9.), (13.5, 17.)]);
            }
            Self::Undo | Self::Redo => {
                line(&[(9., 4.5), (4., 9.5), (9., 14.5)]);
                line(&[
                    (4., 9.5),
                    (13.5, 9.5),
                    (17., 10.5),
                    (19., 13.),
                    (19., 16.),
                    (17., 18.5),
                    (13.5, 20.),
                ]);
            }
            Self::Copy => {
                line(&[
                    (7.5, 16.5),
                    (3.5, 16.5),
                    (3.5, 3.5),
                    (15.5, 3.5),
                    (15.5, 7.5),
                ]);
                outline(8.1, 8.1, 20.5, 20.5);
            }
            Self::CopyResized => {
                line(&[(6., 16.5), (3.5, 16.5), (3.5, 3.5), (16.5, 3.5), (16.5, 6.)]);
                outline(8.1, 8.1, 20.5, 20.5);
                line(&[(17., 11.5), (11.5, 17.)]);
                line(&[(11.5, 13.), (11.5, 17.), (15.5, 17.)]);
            }
            Self::Edit => {
                line(&[
                    (13., 4.5),
                    (3.5, 4.5),
                    (3.5, 20.5),
                    (19.5, 20.5),
                    (19.5, 13.),
                ]);
                line(&[
                    (8.3, 15.7),
                    (9.4, 11.4),
                    (17.8, 3.),
                    (21., 6.2),
                    (12.6, 14.6),
                    (8.3, 15.7),
                ]);
                line(&[(15.8, 5.), (19., 8.2)]);
            }
            Self::Info => {
                circle(12., 12., 8.1);
                line(&[(12., 11.5), (12., 16.3)]);
                dot(12., 8., 1.15);
            }
            Self::Fullscreen => corners(8.5, 3.4),
            Self::Settings => {
                let perimeter = (0..24)
                    .map(|step| {
                        let angle = std::f32::consts::TAU * step as f32 / 24.;
                        let radius = if matches!(step % 4, 1 | 2) { 8.1 } else { 6.1 };
                        center + Vec2::angled(angle) * radius
                    })
                    .collect();
                painter.add(Shape::closed_line(perimeter, stroke));
                circle(12., 12., 2.7);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_logo_and_buttons_share_a_centerline() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "test logo",
            egui::ColorImage::filled([1, 1], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let groups: [&[Icon]; 5] = [
            &[Icon::File, Icon::FolderPane],
            &[Icon::Previous, Icon::Next],
            &[
                Icon::ZoomOut,
                Icon::Fit,
                Icon::Actual,
                Icon::ZoomIn,
                Icon::Rotate,
            ],
            &[Icon::Copy],
            &[Icon::Info, Icon::Fullscreen, Icon::Play],
        ];
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(636., 420.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                row(ui, |ui| {
                    let edge = ui.max_rect().right();
                    let logo = brand(ui, &texture).rect.center().y;
                    for tools in groups {
                        group(ui, |ui| {
                            for icon in tools.iter().copied() {
                                let rect = Tile::new(icon, "Test button").button(ui).rect;
                                let button = rect.center().y;
                                assert!(
                                    (logo - button).abs() <= 0.5,
                                    "logo {logo}, button {button}"
                                );
                                assert!(rect.right() <= edge);
                            }
                        });
                    }
                });
            });
        });
    }

    #[test]
    fn file_actions_are_clickable_after_opening_on_hover_or_keyboard() {
        let ctx = egui::Context::default();
        let mut opened = 0;
        let mut frame = |time, events, focus| {
            let mut anchor = Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("file-test").show(ctx, |ui| {
                        let file = file_menu(ui, |ui| {
                            if menu_item(ui, Icon::OpenImage, "Open Image…", true, "") {
                                opened += 1;
                            }
                        });
                        anchor = file.rect;
                        if focus {
                            file.request_focus();
                        }
                    });
                },
            );
            let item = output.shapes.iter().find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.job.text == "Open Image…" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            });
            (anchor.center(), item)
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        let (file, item) = frame(0., vec![], false);
        assert!(item.is_none());
        frame(0.2, vec![egui::Event::PointerMoved(file)], false);
        frame(0.9, vec![], false);
        let item = frame(1., vec![], false).1.expect("File menu on hover");
        frame(1.1, vec![egui::Event::PointerMoved(item)], false);
        frame(1.2, vec![click(item, true)], false);
        frame(1.25, vec![click(item, false)], true);

        let keyboard = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(1.3, vec![keyboard], false);
        let item = frame(1.35, vec![], false)
            .1
            .expect("focused File menu opens with Enter");
        frame(1.4, vec![egui::Event::PointerMoved(item)], false);
        frame(1.45, vec![click(item, true)], false);
        frame(1.5, vec![click(item, false)], false);
        assert_eq!(opened, 2);
    }

    #[test]
    fn submenu_content_fits_compact_frames() {
        egui::__run_test_ui(|ui| {
            let frame = theme::menu_frame(ui.style());
            let zoom = frame.show(ui, |ui| {
                ui.set_width(COMPACT_MENU_WIDTH);
                menu_item(ui, Icon::ZoomIn, "Zoom In", true, "");
                menu_item(ui, Icon::Actual, "Actual Pixels", true, "");
            });
            let file = frame.show(ui, |ui| {
                ui.set_width(COMPACT_MENU_WIDTH);
                menu_item(ui, Icon::OpenImage, "Open Image…", true, "Ctrl+O");
                menu_item(ui, Icon::OpenFolder, "Open Folder…", true, "");
            });
            let rotate = frame.show(ui, |ui| {
                edit_panel(ui, &mut Canvas::default(), EditTools::default(), false);
            });
            for width in [zoom.response.rect.width(), file.response.rect.width()] {
                assert!((150. ..=180.).contains(&width), "submenu width {width}");
            }
            let width = rotate.response.rect.width();
            assert!((170. ..=190.).contains(&width), "Rotate width {width}");
        });
    }

    #[test]
    fn rotated_image_offers_original_and_rendered_bediz_handoffs_inside_edit() {
        let ctx = egui::Context::default();
        let mut canvas = Canvas::default();
        canvas.rotate_by(90.);
        let mut frame = |events| {
            let mut action = None;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 420.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("bediz-test").show(ctx, |ui| {
                        let anchor = ui.button("Edit image");
                        egui::Popup::menu(&anchor).open(true).show(|ui| {
                            action = edit_panel(
                                ui,
                                &mut canvas,
                                EditTools {
                                    enabled: true,
                                    bediz: BedizCommand::File {
                                        can_open_original: true,
                                    },
                                    ..Default::default()
                                },
                                false,
                            );
                        });
                    });
                },
            );
            (output, action)
        };
        let position = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        frame(vec![]);
        let bediz = position(&frame(vec![]).0, "Edit in Bediz");
        frame(vec![egui::Event::PointerMoved(bediz)]);
        frame(vec![]);
        let output = frame(vec![]).0;
        position(&output, "Open original");
        let copy = position(&output, "Open rendered PNG copy");
        let click = |pressed| egui::Event::PointerButton {
            pos: copy,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(copy), click(true)]);
        assert!(matches!(
            frame(vec![click(false)]).1,
            Some(EditAction::OpenInBediz { rendered: true })
        ));
    }

    #[test]
    fn edit_dropdown_opens_without_rotating_and_rotate_is_a_single_click() {
        let ctx = egui::Context::default();
        let mut canvas = Canvas::default();
        let frame = |canvas: &mut Canvas, events| {
            let mut action = None;
            let mut rotate = Pos2::ZERO;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 480.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("edit-test").show(ctx, |ui| {
                        let row = ui
                            .horizontal(|ui| {
                                action = edit_dropdown(
                                    ui,
                                    canvas,
                                    true,
                                    false,
                                    EditTools {
                                        enabled: true,
                                        ..Default::default()
                                    },
                                );
                            })
                            .response
                            .rect;
                        rotate = row.left_center() + vec2(TILE_SIZE / 2., 0.);
                    });
                },
            );
            let label = |label| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    Shape::Text(text) if text.galley.job.text == label => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
            };
            (
                rotate,
                label("Edit image ▾").unwrap(),
                label("Crop…"),
                action,
            )
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut canvas, vec![]);
        let (rotate, edit, crop, _) = frame(&mut canvas, vec![]);
        assert!(crop.is_none());
        frame(
            &mut canvas,
            vec![egui::Event::PointerMoved(rotate), click(rotate, true)],
        );
        let (_, _, crop, _) = frame(&mut canvas, vec![click(rotate, false)]);
        assert_eq!(canvas.angle, 90.);
        assert!(crop.is_none());

        frame(
            &mut canvas,
            vec![egui::Event::PointerMoved(edit), click(edit, true)],
        );
        frame(&mut canvas, vec![click(edit, false)]);
        let (_, _, crop, _) = frame(&mut canvas, vec![]);
        assert_eq!(canvas.angle, 90.);
        let crop = crop.expect("clicking Edit image opens the edit commands");
        frame(
            &mut canvas,
            vec![egui::Event::PointerMoved(crop), click(crop, true)],
        );
        let (_, _, _, action) = frame(&mut canvas, vec![click(crop, false)]);
        assert!(matches!(action, Some(EditAction::Crop)));
    }
}
