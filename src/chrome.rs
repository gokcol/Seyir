//! Compact pictograms and accessible controls for Seyir’s toolbar.
use crate::i18n::tr;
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
    ExternalLink,
    OpenImage,
    OpenFolder,
    Picks,
    ManageImages,
    Collage,
    Archive,
    Save,
    SaveAs,
    Print,
    Trash,
    FolderPane,
    Previous,
    Next,
    ZoomOut,
    Fit,
    FitWidth,
    FitHeight,
    Magnifier,
    Focus,
    Grid,
    Compare,
    Actual,
    ZoomIn,
    Rotate,
    RotateLeft,
    LightColor,
    Area,
    Pencil,
    Crop,
    Resize,
    Perspective,
    History,
    FlipHorizontal,
    FlipVertical,
    Undo,
    Redo,
    Copy,
    CopyResized,
    Edit,
    View,
    ColorPicker,
    Info,
    Fullscreen,
    Play,
    Stop,
    Menu,
    Settings,
}

pub(crate) enum EditAction {
    EditArea,
    Reedit,
    CopyEdits,
    PasteEdits,
    Resize,
    LightColor,
    Crop,
    Perspective,
    History,
    FlipHorizontal,
    FlipVertical,
    Undo,
    Redo,
    Revert,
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
                menu_button(ui, Icon::Edit, "Edit in Bediz", false, "", None)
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuScope {
    Main,
    Image,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EditTools {
    pub enabled: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_revert: bool,
    pub can_reedit: bool,
    pub can_copy_edits: bool,
    pub can_paste_edits: bool,
    pub bediz: BedizCommand,
}

impl EditTools {
    pub(crate) fn history_menu(self, ui: &mut Ui, scope: MenuScope) -> Option<EditAction> {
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
        if (scope == MenuScope::Main || self.can_undo)
            && menu_item(ui, Icon::Undo, "Undo", self.enabled && self.can_undo, &undo)
        {
            return Some(EditAction::Undo);
        }
        ((scope == MenuScope::Main || self.can_redo)
            && menu_item(ui, Icon::Redo, "Redo", self.enabled && self.can_redo, &redo))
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
    defer_dimming: bool,
    selected: Option<bool>,
    caption: bool,
    min_width: f32,
}

impl<'a> Tile<'a> {
    pub(crate) fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label: tr(label),
            hint: None,
            enabled: true,
            defer_dimming: false,
            selected: None,
            caption: false,
            min_width: 0.,
        }
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    // A fast image swap should not flash the toolbar's disabled colours.
    // The command still stays inactive until the new image can be used.
    pub(crate) fn image_enabled(mut self, enabled: bool, switching: bool) -> Self {
        self.defer_dimming = switching;
        self.enabled(enabled)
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
        self.hint = Some(tr(hint));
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
            } else if !clickable && !self.defer_dimming {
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

pub(crate) fn more_menu_id() -> egui::Id {
    egui::Id::new("seyir-options")
}

/// The dock and rail hug their contents. Only the full-width toolbar needs a spacer.
pub(crate) fn more_menu(
    ui: &mut Ui,
    align: egui::RectAlign,
    add: impl FnOnce(&mut Ui),
) -> Response {
    if align == egui::RectAlign::BOTTOM_END {
        ui.add_space((ui.available_size_before_wrap().x - TILE_SIZE).max(0.));
    }
    let popup_id = more_menu_id();
    let (rect, button) = ui.allocate_exact_size(Vec2::splat(TILE_SIZE), Sense::click());
    let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    button.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, button.enabled(), tr("More Tools"))
    });
    let opened = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if opened || button.hovered() || button.has_focus() {
        let accent = ui.visuals().selection.stroke.color;
        ui.painter().rect(
            rect,
            8,
            ui.visuals().selection.bg_fill,
            if button.has_focus() || opened {
                Stroke::new(1_f32, accent)
            } else {
                Stroke::NONE
            },
            StrokeKind::Inside,
        );
    }
    Icon::Menu.paint(ui.painter(), rect.center(), Icon::Menu.ink(ui));
    let result = egui::Popup::menu(&button)
        .id(popup_id)
        .align(align)
        .gap(if align == egui::RectAlign::TOP_END {
            9.
        } else {
            3.
        })
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(theme::menu_frame(ui.style()))
        .style(theme::menu_style)
        .show(|ui| {
            if button.clicked() && !button.clicked_by(egui::PointerButton::Primary) {
                focus_first_menu_item(ui);
            }
            add(ui);
        });
    if result.is_none() {
        button.on_hover_text(tr("More Tools"))
    } else {
        button
    }
}

pub(crate) fn menu_item(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    shortcut: &str,
) -> bool {
    if menu_button(ui, icon, label, enabled, shortcut, None).clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(crate) fn menu_toggle(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    checked: bool,
) -> bool {
    if menu_button(ui, icon, label, enabled, "", Some(checked)).clicked() {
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

const LABEL_LEFT: f32 = 28.;
const RIGHT_PADDING: f32 = 7.;
const EDIT_MENU_WIDTH: f32 = 204.;

// Leave enough room for the parent and its submenu on a small display.
fn max_menu_width(ui: &Ui) -> f32 {
    ((ui.ctx().content_rect().width() - 64.) * 0.5).max(EDIT_MENU_WIDTH)
}

fn menu_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    shortcut: &str,
    checked: Option<bool>,
) -> Response {
    let label = tr(label);
    let visuals = ui.visuals();
    let surface = visuals.window_fill();
    let tone = icon.ink(ui);
    let text_ink = visuals.text_color();
    let muted_ink = visuals.weak_text_color();
    let border = visuals.window_stroke.color;
    let hint = (!shortcut.is_empty() && shortcut != "›").then(|| {
        let key = shortcut.replace("Cmd+", "⌘");
        ui.painter()
            .layout_no_wrap(key, FontId::proportional(10.5), muted_ink)
    });
    let trailing = hint.as_ref().map_or_else(
        || {
            if checked.is_some() {
                23.
            } else if shortcut == "›" {
                18.
            } else {
                RIGHT_PADDING
            }
        },
        |key| key.size().x + 21.,
    );
    // Wrap long translations without truncating commands or shortcut badges.
    let max_width = max_menu_width(ui);
    let text = ui.painter().layout(
        label.into(),
        FontId::proportional(13.),
        text_ink,
        (max_width - LABEL_LEFT - trailing).max(72.),
    );
    let width = ui
        .min_rect()
        .width()
        .max(LABEL_LEFT + text.size().x + trailing);
    let (rect, response) = ui
        .add_enabled_ui(enabled, |ui| {
            // Leave room for the longest menus and separators on short windows.
            let height = ((ui.ctx().content_rect().height() - 40.) / 18.)
                .floor()
                .clamp(21., 27.)
                .max(text.size().y + 4.);
            ui.allocate_exact_size(vec2(width, height), Sense::click())
        })
        .inner;
    let active = response.enabled();
    response.widget_info(|| match checked {
        Some(value) => WidgetInfo::selected(WidgetType::Checkbox, active, value, label),
        None => WidgetInfo::labeled(WidgetType::Button, active, label),
    });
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
        } else if checked == Some(true) {
            let at = rect.right_center() - vec2(13., 0.);
            painter.line(
                vec![at + vec2(-5., 0.), at + vec2(-1., 4.), at + vec2(5., -4.)],
                Stroke::new(1.6_f32, icon_ink),
            );
        } else if shortcut == "›" {
            let at = rect.right_center() - vec2(11., 0.);
            let direction = if ui.ctx().content_rect().right() - rect.right() < COMPACT_MENU_WIDTH {
                -1.
            } else {
                1.
            };
            painter.line(
                vec![
                    at + vec2(-1.5 * direction, -3.5),
                    at + vec2(2. * direction, 0.),
                    at + vec2(-1.5 * direction, 3.5),
                ],
                Stroke::new(1.35_f32, muted_ink),
            );
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

const COMPACT_MENU_WIDTH: f32 = 152.;

pub(crate) fn submenu<R>(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    submenu_enabled(ui, icon, label, true, content)
}

fn submenu_button(ui: &mut Ui, icon: Icon, label: &str, enabled: bool) -> Option<Response> {
    use egui::containers::menu::SubMenu;
    let mut row = menu_button(ui, icon, label, enabled, "›", None);
    if !enabled {
        return None;
    }
    // Give tall submenus space to open on the left. Otherwise egui falls back to
    // the right and clamps them over the parent menu on short windows.
    let screen = ui.ctx().content_rect();
    let id = SubMenu::id_from_widget_id(row.id);
    if let Some(size) = egui::Popup::from_response(&row).id(id).get_expected_size()
        && row.rect.right() + size.x > screen.right()
    {
        let margin = egui::Frame::menu(ui.style()).total_margin().sum().y * 0.5;
        let top = (screen.bottom() - size.y - 1.).max(screen.top());
        row.interact_rect.min.y = row.interact_rect.top().min(top + margin);
    }
    Some(row)
}

pub(crate) fn submenu_enabled<R>(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    use egui::containers::menu::SubMenu;
    let row = submenu_button(ui, icon, label, enabled)?;
    let config = egui::containers::menu::MenuConfig::new().style(theme::menu_style);
    SubMenu::new()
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

pub(crate) fn edit_menu(ui: &mut Ui, enabled: bool, content: impl FnOnce(&mut Ui, bool)) {
    use egui::containers::menu::{MenuState, SubMenu};
    let Some(row) = submenu_button(ui, Icon::Pencil, "Edit", enabled) else {
        return;
    };
    let shortcut = row.has_focus()
        && ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                || input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)
        });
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
        .show(ui, &row, |ui| content(ui, focus));
}

// The two targets describe one workspace. Keep both lines in the same hit
// target and tab stop, including when a translation wraps.
fn adjust_button(ui: &mut Ui, enabled: bool, compact: bool) -> Response {
    use crate::viewer::panel_ui::{Glyph, glyph};

    let label = tr("Adjust…");
    let mut targets = [tr("Full Image"), tr("Selected Area")];
    if crate::i18n::current().rtl() {
        targets.reverse();
    }
    let available = max_menu_width(ui) - LABEL_LEFT - RIGHT_PADDING;
    let tone = Icon::Pencil.ink(ui);
    let surface = ui.visuals().window_fill();
    let muted = ui.visuals().weak_text_color();
    let title = ui
        .painter()
        .layout(label.into(), FontId::proportional(14.), tone, available);
    let hint = ui.painter().layout(
        targets.join(" · "),
        FontId::proportional(12.),
        muted,
        available,
    );
    let height = title.size().y + 2. + hint.size().y;
    let padding = if compact { 8. } else { 16. };
    let width = EDIT_MENU_WIDTH.max(LABEL_LEFT + title.size().x.max(hint.size().x) + RIGHT_PADDING);
    ui.set_width(width);
    let size = vec2(width, (height + padding).max(44.));
    let (rect, response) = ui
        .add_enabled_ui(enabled, |ui| ui.allocate_exact_size(size, Sense::click()))
        .inner;
    let active = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        use crate::i18n::native;
        node.set_description(format!(
            "{} · {}",
            native("Full Image"),
            native("Selected Area")
        ));
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let (fill, ink) = theme::selected_tool_colors(surface, tone, ui.visuals().text_color());
        let hot =
            response.hovered() || response.has_focus() || response.is_pointer_button_down_on();
        if active {
            painter.rect_filled(
                rect,
                5,
                if hot {
                    surface.lerp_to_gamma(tone, 0.16)
                } else {
                    fill
                },
            );
            if response.has_focus() {
                painter.rect_stroke(rect, 5, Stroke::new(1_f32, tone), StrokeKind::Inside);
            }
        }
        let disabled = surface.lerp_to_gamma(muted, 0.72);
        let icon = Rect::from_center_size(rect.left_center() + vec2(13., 0.), Vec2::splat(20.));
        glyph(
            ui,
            icon,
            Glyph::Filter,
            if active { tone } else { disabled },
        );
        let at = rect.left_center() + vec2(LABEL_LEFT, -height / 2.);
        let below = at + vec2(0., title.size().y + 2.);
        painter.galley_with_override_text_color(at, title, if active { ink } else { disabled });
        painter.galley_with_override_text_color(below, hint, if active { muted } else { disabled });
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn edit_panel(
    ui: &mut Ui,
    canvas: &mut Canvas,
    tools: EditTools,
    focus_first: bool,
    scope: MenuScope,
) -> Option<EditAction> {
    let accent = Icon::Rotate.ink(ui);
    // Leave room for Copy, Paste, Re-edit and Saved Edit even at minimum height.
    let compact = ui.ctx().content_rect().height() < 580.;
    ui.spacing_mut().item_spacing = vec2(5., if compact { 0. } else { 4. });
    let separator = |ui: &mut Ui| {
        ui.add(egui::Separator::default().spacing(if compact { 3. } else { 6. }));
    };
    let adjust = adjust_button(ui, tools.enabled, compact);
    if focus_first && tools.enabled {
        adjust.request_focus();
    }
    if adjust.clicked() {
        ui.close();
        return Some(EditAction::EditArea);
    }
    if menu_item(ui, Icon::LightColor, "Light & Color…", tools.enabled, "") {
        return Some(EditAction::LightColor);
    }
    separator(ui);
    if menu_item(ui, Icon::Crop, "Crop…", tools.enabled, "") {
        return Some(EditAction::Crop);
    }
    if menu_item(ui, Icon::Resize, "Resize…", tools.enabled, "") {
        return Some(EditAction::Resize);
    }
    if menu_item(ui, Icon::Perspective, "Perspective…", tools.enabled, "") {
        return Some(EditAction::Perspective);
    }
    if let Some(action) = tools.show(ui) {
        return Some(action);
    }
    separator(ui);
    ui.horizontal(|ui| {
        use crate::viewer::panel_ui::{ActionButton, Glyph};
        // Reserve the centre for Reset so the quarter turns and slider stay
        // under the pointer when the first rotation makes Reset available.
        let reset = ActionButton::new(Glyph::Refresh, "Reset rotation")
            .compact(true)
            .quiet();
        let button_width =
            (ui.available_width() - reset.width(ui) - 2. * ui.spacing().item_spacing.x) * 0.5;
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
        if ui
            .add_visible(tools.enabled && canvas.angle != 0., reset)
            .clicked()
        {
            canvas.angle = 0.;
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
        let slider = ui
            .add(
                egui::Slider::new(&mut canvas.angle, -180.0..=180.0)
                    .fixed_decimals(1)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .on_hover_text(tr("Rotation"));
        if crate::theme::repeat_click(ui, &slider) {
            canvas.angle = 0.;
        }
        let value = ui.add_sized(
            value_size,
            egui::DragValue::new(&mut canvas.angle)
                .range(-180.0..=180.0)
                .update_while_editing(false)
                .speed(0.2)
                .fixed_decimals(1)
                .suffix("°"),
        );
        for id in [slider.id, value.id] {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_label(crate::i18n::native("Rotation")));
        }
    });
    // Rotation can change the available history actions. Keep those below the slider.
    separator(ui);
    if menu_item(ui, Icon::History, "Edit History", tools.enabled, "") {
        return Some(EditAction::History);
    }
    if tools.can_reedit && menu_item(ui, Icon::Area, "Re-edit Adjustments…", true, "") {
        return Some(EditAction::Reedit);
    }
    if tools.can_copy_edits && menu_item(ui, Icon::Copy, "Copy edits", true, "") {
        return Some(EditAction::CopyEdits);
    }
    if tools.can_paste_edits && menu_item(ui, Icon::Edit, "Paste edits", true, "") {
        return Some(EditAction::PasteEdits);
    }
    if (scope == MenuScope::Main || tools.can_revert)
        && menu_item(
            ui,
            Icon::Undo,
            "Revert to Original",
            tools.enabled && tools.can_revert,
            "",
        )
    {
        return Some(EditAction::Revert);
    }
    if scope == MenuScope::Image
        && matches!(
            tools.bediz,
            BedizCommand::Unavailable | BedizCommand::Clipboard { busy: true }
        )
    {
        return None;
    }
    tools.bediz.show(ui, canvas.angle)
}

pub(crate) fn paint_collage(painter: &Painter, rect: Rect, ink: Color32) {
    let scale = rect.size().min_elem() / 20.;
    let at = |x, y| rect.center() + vec2(x, y) * scale;
    for (min, max) in [
        (at(-8., -8.), at(-1.5, 8.)),
        (at(1.5, -8.), at(8., -1.5)),
        (at(1.5, 1.5), at(8., 8.)),
    ] {
        painter.rect_stroke(
            Rect::from_min_max(min, max),
            1,
            Stroke::new(1.5 * scale, ink),
            StrokeKind::Middle,
        );
    }
}

/// A stack of photographs with a check badge, shared by the library and menus.
pub(crate) fn paint_picks(painter: &Painter, rect: Rect, ink: Color32) {
    let scale = rect.size().min_elem() / 20.;
    let at = |x, y| rect.center() + vec2(x, y) * scale;
    let stroke = Stroke::new(1.5 * scale, ink);
    painter.line(
        vec![at(-9., 3.), at(-9., -6.5), at(-7.5, -8.), at(4., -8.)],
        stroke,
    );
    painter.rect_stroke(
        Rect::from_min_max(at(-6., -5.), at(7.5, 6.)),
        2,
        stroke,
        StrokeKind::Middle,
    );
    painter.circle_filled(at(3.5, -1.8), 1.25 * scale, ink);
    painter.line(vec![at(-5.7, 4.), at(-1.8, 0.), at(2.5, 4.3)], stroke);
    let surface = painter.ctx().style().visuals.window_fill;
    painter.circle_filled(at(5.2, 5.), 4.8 * scale, ink);
    painter.line(
        vec![at(2.9, 5.), at(4.6, 6.7), at(7.6, 3.3)],
        Stroke::new(1.55 * scale, surface),
    );
}

pub(crate) fn paint_eye(painter: &Painter, center: Pos2, scale: f32, ink: Color32) {
    let pos = |x, y| center + vec2(x, y) * scale;
    let stroke = Stroke::new(1.5 * scale, ink);
    for sign in [-1., 1.] {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [
                pos(-9., 0.),
                pos(-4., sign * 8.),
                pos(4., sign * 8.),
                pos(9., 0.),
            ],
            false,
            Color32::TRANSPARENT,
            stroke,
        ));
    }
    painter.circle_stroke(center, 2.6 * scale, stroke);
}

pub(crate) fn blur_icon(painter: &Painter, center: Pos2, scale: f32, ink: Color32) {
    for y in -2..=2_i32 {
        for x in -2..=2_i32 {
            let distance = x * x + y * y;
            if distance <= 5 {
                painter.circle_filled(
                    center + vec2(x as f32, y as f32) * (3.6 * scale),
                    (1.65 - 0.2 * distance as f32) * scale,
                    ink.gamma_multiply(1. - 0.1 * distance as f32),
                );
            }
        }
    }
}

impl Icon {
    fn ink(self, ui: &Ui) -> Color32 {
        let (light, dark) = match self {
            Self::OpenFolder
            | Self::Archive
            | Self::FolderPane
            | Self::Edit
            | Self::Save
            | Self::SaveAs => ([130, 77, 14], [255, 193, 106]),
            Self::Trash => ([155, 55, 55], [247, 158, 158]),
            Self::Picks
            | Self::Collage
            | Self::View
            | Self::ColorPicker
            | Self::ZoomOut
            | Self::ZoomIn
            | Self::Fit
            | Self::FitWidth
            | Self::FitHeight
            | Self::Resize
            | Self::Magnifier
            | Self::Focus
            | Self::Grid
            | Self::Compare
            | Self::Actual
            | Self::Fullscreen
            | Self::Print
            | Self::Play
            | Self::Stop => ([10, 108, 106], [116, 229, 215]),
            Self::Previous | Self::Next | Self::Settings | Self::Menu => {
                ([58, 78, 123], [170, 190, 235])
            }
            Self::Rotate
            | Self::RotateLeft
            | Self::LightColor
            | Self::Area
            | Self::Pencil
            | Self::Crop
            | Self::History
            | Self::Perspective
            | Self::FlipHorizontal
            | Self::FlipVertical
            | Self::Undo
            | Self::Redo => ([107, 61, 166], [203, 167, 255]),
            Self::File
            | Self::ExternalLink
            | Self::ManageImages
            | Self::OpenImage
            | Self::Copy
            | Self::CopyResized
            | Self::Info => ([44, 84, 166], [149, 188, 255]),
        };
        let [r, g, b] = if ui.visuals().dark_mode { dark } else { light };
        Color32::from_rgb(r, g, b)
    }

    pub(crate) fn paint(self, painter: &Painter, center: Pos2, ink: Color32) {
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
            Self::ExternalLink => {
                line(&[(11., 5.), (4., 5.), (4., 20.), (19., 20.), (19., 13.)]);
                line(&[(14., 4.), (20., 4.), (20., 10.)]);
                line(&[(10., 14.), (20., 4.)]);
            }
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
            Self::ManageImages => {
                line(&[(3., 16.), (3., 4.), (17., 4.)]);
                outline(6.5, 7.5, 21., 20.);
                dot(16.8, 11.2, 1.3);
                line(&[(7., 17.), (11., 13.), (15., 17.), (17.5, 15.), (20.5, 18.)]);
            }
            Self::Collage => paint_collage(
                painter,
                Rect::from_center_size(center, Vec2::splat(20.)),
                ink,
            ),
            Self::Picks => paint_picks(
                painter,
                Rect::from_center_size(center, Vec2::splat(20.)),
                ink,
            ),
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
            Self::Archive => {
                outline(3., 3.5, 21., 8.);
                line(&[(5., 8.), (5., 20.), (19., 20.), (19., 8.)]);
                line(&[(9., 12.), (15., 12.)]);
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
            Self::Menu => {
                for offset in [-5.5, 0., 5.5] {
                    let start = center + vec2(-9., offset);
                    painter.line_segment([start, start + vec2(18., 0.)], Stroke::new(1.9_f32, ink));
                }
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
            Self::Magnifier => {
                circle(9.5, 9.5, 6.8);
                line(&[(14.4, 14.4), (21.2, 21.2)]);
                for x in [6.4, 10.1] {
                    for y in [6.4, 10.1] {
                        painter.rect_filled(
                            Rect::from_min_max(point(x, y), point(x + 2.5, y + 2.5)),
                            0.5,
                            ink,
                        );
                    }
                }
            }
            Self::Fit => {
                corners(9., 5.);
                outline(8., 8.6, 16., 15.4);
            }
            Self::FitWidth | Self::FitHeight => {
                let axis = |points: &[(f32, f32)]| {
                    if matches!(self, Self::FitHeight) {
                        line(&points.iter().map(|&(x, y)| (y, x)).collect::<Vec<_>>());
                    } else {
                        line(points);
                    }
                };
                for x in [3., 21.] {
                    axis(&[(x, 5.), (x, 19.)]);
                }
                axis(&[(6., 12.), (18., 12.)]);
                axis(&[(9., 8.5), (5.5, 12.), (9., 15.5)]);
                axis(&[(15., 8.5), (18.5, 12.), (15., 15.5)]);
            }
            Self::Focus => {
                corners(9., 4.);
                circle(12., 12., 4.5);
                dot(12., 12., 1.4);
            }
            Self::Grid => {
                for x in [3., 13.5] {
                    for y in [3., 13.5] {
                        outline(x, y, x + 7.5, y + 7.5);
                    }
                }
            }
            Self::Compare => {
                outline(2.5, 5., 9.5, 19.);
                outline(14.5, 5., 21.5, 19.);
                line(&[(12., 2.), (12., 22.)]);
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
                // The arrow follows the tangent of the arc. Mirror both parts
                // together for the counterclockwise command.
                let arc = (0..=32)
                    .map(|step| {
                        let angle = (18. + 304. * step as f32 / 32.).to_radians();
                        (11.5 + 8.5 * angle.cos(), 12. + 8.5 * angle.sin())
                    })
                    .collect::<Vec<_>>();
                line(&arc);
                let (x, y) = arc[32];
                line(&[(x - 5.7, y + 0.8), (x, y), (x + 0.8, y - 5.7)]);
            }
            Self::Area => {
                corners(9., 5.);
                painter.circle_filled(center, 3., ink);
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
            Self::Perspective => {
                line(&[(4., 6.), (20., 3.), (20., 21.), (4., 18.), (4., 6.)]);
                line(&[(4., 12.), (20., 12.)]);
                line(&[(11., 5.), (11., 19.)]);
                for (x, y) in [(4., 6.), (20., 3.), (20., 21.), (4., 18.)] {
                    dot(x, y, 1.75);
                }
            }
            Self::History => {
                let arc = (0..=32)
                    .map(|i| {
                        let a = (205. + 308. * i as f32 / 32.).to_radians();
                        (12. + 9. * a.cos(), 12. + 9. * a.sin())
                    })
                    .collect::<Vec<_>>();
                line(&arc);
                line(&[(3., 3.), (3., 9.), (9., 9.)]);
                line(&[(12., 7.), (12., 12.), (16., 14.5)]);
            }
            Self::Crop => {
                line(&[(7., 3.), (7., 17.), (21., 17.)]);
                line(&[(3., 7.), (17., 7.), (17., 21.)]);
                line(&[(17., 7.), (20.5, 3.5)]);
            }
            Self::Resize => {
                outline(3., 3., 21., 21.);
                line(&[(6.5, 17.5), (16.5, 7.5)]);
                line(&[(10., 7.5), (16.5, 7.5), (16.5, 14.)]);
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
            Self::Pencil => {
                line(&[
                    (3., 21.),
                    (4.5, 15.5),
                    (16.5, 3.5),
                    (20.5, 7.5),
                    (8.5, 19.5),
                    (3., 21.),
                ]);
                line(&[(14., 6.), (18., 10.)]);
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
            Self::View => paint_eye(painter, center, 1., ink),
            Self::ColorPicker => {
                // A solid rubber bulb and a hollow glass pipette.
                painter.line_segment([point(15., 9.), point(19., 5.)], Stroke::new(5.4_f32, ink));
                dot(19., 5., 2.7);
                line(&[(11., 5.), (19., 13.)]);
                line(&[(13., 7.), (4., 16.), (3., 21.), (8., 20.), (17., 11.)]);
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
    fn rotation_icons_have_mirrored_arrowheads_joined_to_the_arc() {
        let ctx = egui::Context::default();
        let out = ctx.run(Default::default(), |ctx| {
            let painter = ctx.debug_painter();
            Icon::Rotate.paint(&painter, pos2(25., 25.), Color32::WHITE);
            Icon::RotateLeft.paint(&painter, pos2(75., 25.), Color32::WHITE);
        });
        let paths: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Path(p) => Some(&p.points),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 4);
        for [arc, arrow] in paths.as_chunks::<2>().0 {
            let [start, tip, end] = arrow[..] else {
                panic!("missing arrowhead")
            };
            assert_eq!(Some(&tip), arc.last());
            assert!(tip.distance(start) > 4. && tip.distance(end) > 4.);
        }
        assert!(paths[1][1].x > 25. && paths[3][1].x < 75.);
        for (right, left) in paths[1].iter().zip(paths[3]) {
            assert!((right.x + left.x - 100.).abs() < 0.01 && right.y == left.y);
        }
    }

    #[test]
    fn toolbar_logo_and_buttons_share_a_centerline() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "test logo",
            egui::ColorImage::filled([1, 1], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let groups: [&[Icon]; 4] = [
            &[Icon::FolderPane],
            &[Icon::Previous, Icon::Next],
            &[
                Icon::ZoomOut,
                Icon::Fit,
                Icon::Actual,
                Icon::ZoomIn,
                Icon::Rotate,
            ],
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
                    let logo = brand(ui, &texture);
                    assert!(!logo.sense.senses_click() && !logo.sense.is_focusable());
                    let logo = logo.rect.center().y;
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
                    let menu = more_menu(ui, egui::RectAlign::BOTTOM_END, |_| {}).rect;
                    assert!((menu.center().y - logo).abs() <= 0.5);
                    assert!((menu.right() - edge).abs() <= 0.5);
                });
            });
        });
    }

    #[test]
    fn hamburger_shows_a_short_tip_and_opens_more_tools_by_click_keyboard_or_touch() {
        let ctx = egui::Context::default();
        let mut touch = crate::touch::TouchInput::default();
        let mut opened = 0;
        let mut frame = |time, events, focus| {
            let mut anchor = Rect::NOTHING;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            touch.prepare(&ctx, &mut input);
            let output = ctx.run(input, |ctx| {
                crate::theme::input_style(ctx, false);
                egui::TopBottomPanel::top("more-test").show(ctx, |ui| {
                    row(ui, |ui| {
                        let more = more_menu(ui, egui::RectAlign::BOTTOM_END, |ui| {
                            if menu_item(ui, Icon::OpenImage, "Open Image…", true, "") {
                                opened += 1;
                            }
                        });
                        anchor = more.rect;
                        if focus {
                            more.request_focus();
                        }
                    })
                });
            });
            let item = output.shapes.iter().find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.job.text == "Open Image…" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            });
            let tip = output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.job.text=="More Tools"));
            (anchor.center(), item, tip)
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        let (more, item, _) = frame(0., vec![], false);
        assert!(item.is_none());
        frame(0.2, vec![egui::Event::PointerMoved(more)], false);
        frame(0.9, vec![], false);
        let (_, item, tip) = frame(1., vec![], false);
        assert!(tip && item.is_none());
        frame(1.01, vec![click(more, true)], false);
        frame(1.02, vec![click(more, false)], false);
        let item = frame(1.05, vec![], false)
            .1
            .expect("hamburger opens More Tools");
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
            .expect("focused More Tools menu opens with Enter");
        frame(1.4, vec![egui::Event::PointerMoved(item)], false);
        frame(1.45, vec![click(item, true)], false);
        frame(1.5, vec![click(item, false)], false);

        use crate::canvas::touch_events::primary_touch;
        use egui::TouchPhase::{End, Move, Start};
        frame(2., primary_touch(Start, more), false);
        let end = more + vec2(7., 2.);
        frame(2.05, primary_touch(Move, end), false);
        frame(2.1, primary_touch(End, end), false);
        let item = frame(2.15, vec![], false)
            .1
            .expect("touch opens More Tools");
        frame(2.2, primary_touch(Start, item), false);
        frame(2.25, primary_touch(End, item), false);
        assert_eq!(opened, 3);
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
                edit_panel(
                    ui,
                    &mut Canvas::default(),
                    EditTools::default(),
                    false,
                    MenuScope::Main,
                );
            });
            for width in [zoom.response.rect.width(), file.response.rect.width()] {
                assert!((150. ..=180.).contains(&width), "submenu width {width}");
            }
            let width = rotate.response.rect.width();
            assert!(
                (EDIT_MENU_WIDTH..=EDIT_MENU_WIDTH + 20.).contains(&width),
                "Edit width {width}"
            );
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
                        let anchor = ui.button(tr("Edit"));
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
                                MenuScope::Main,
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
}
