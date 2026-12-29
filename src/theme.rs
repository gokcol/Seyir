//! Matched light and dark palettes for the viewing layouts.
use crate::layout::Layout;
use eframe::egui::{self, Color32, Stroke};

// The next tap may already have landed using the current button positions.
#[cfg(target_os = "macos")]
pub(crate) fn pending_display_input(ctx: &egui::Context, pending: bool) {
    ctx.data_mut(|d| d.insert_temp("pending-display-input".into(), pending));
}

/// Expand secondary touch targets between gestures. Never move a button
/// underneath a finger or between taps that arrived together.
pub(crate) fn input_style(ctx: &egui::Context, motion: bool) {
    let (down, finger, mouse) = ctx.input(|i| {
        (
            i.pointer.any_down(),
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Touch { .. })),
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::MouseMoved(_))),
        )
    });
    ctx.data_mut(|d| {
        d.insert_temp("motion".into(), motion);
        if !down
            && (finger || mouse)
            && !d.get_temp("pending-display-input".into()).unwrap_or(false)
        {
            d.insert_temp("touch-ui".into(), finger);
        }
    });
}
pub(crate) fn touch(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp("touch-ui".into()).unwrap_or(false))
}
pub(crate) fn smooth(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp("motion".into()).unwrap_or(false))
}

pub(crate) fn set_appearance(ctx: &egui::Context, appearance: egui::ThemePreference) {
    ctx.set_theme(appearance);
    let native = match appearance {
        egui::ThemePreference::System => egui::SystemTheme::SystemDefault,
        egui::ThemePreference::Light => egui::SystemTheme::Light,
        egui::ThemePreference::Dark => egui::SystemTheme::Dark,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(native));
}

#[cfg(target_os = "macos")]
pub(crate) fn mac_system_theme() -> Option<egui::Theme> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
    use objc2_foundation::NSArray;

    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    // Both appearance constants are available on every supported macOS version.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    let matched = app
        .effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names)?;
    Some(egui::Theme::from_dark_mode(&*matched == dark))
}

/// Keep large font collections out of normal startup. The language picker
/// temporarily needs every script for the languages' own names.
pub(crate) fn install_ui_font(ctx: &egui::Context, picker: bool) {
    use crate::i18n::Language::*;
    let language = crate::i18n::current();
    let id = egui::Id::new("seyir-font-selection");
    let mode = (language, picker);
    if ctx.data_mut(|data| data.get_temp(id)) == Some(mode) {
        return;
    }

    #[cfg(target_os = "macos")]
    let (directory, primary) = (
        std::path::PathBuf::from("/System/Library/Fonts"),
        "Helvetica.ttc",
    );
    #[cfg(target_os = "windows")]
    let (directory, primary) = (
        std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
            .join("Fonts"),
        "segoeui.ttf",
    );

    let mut fonts = egui::FontDefinitions::default();
    let mut load = |candidates: &[&str], first: bool| {
        for &name in candidates {
            if fonts.font_data.contains_key(name) {
                return;
            }
            if let Ok(bytes) = std::fs::read(directory.join(name)) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(bytes).into());
                let proportional = fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default();
                if first {
                    proportional.insert(0, name.into());
                } else {
                    proportional.push(name.into());
                    fonts
                        .families
                        .entry(egui::FontFamily::Monospace)
                        .or_default()
                        .push(name.into());
                }
                return;
            }
        }
    };
    load(&[primary], true);
    #[cfg(target_os = "macos")]
    load(&["Apple Symbols.ttf"], false);
    #[cfg(target_os = "windows")]
    load(&["seguisym.ttf"], false);
    #[cfg(target_os = "macos")]
    let scripts: &[(crate::i18n::Language, &[&str])] = &[
        (Arabic, &["GeezaPro.ttc", "SFArabic.ttf"]),
        (Hebrew, &["ArialHB.ttc", "SFHebrew.ttf"]),
        (Thai, &["ThonburiUI.ttc", "Thonburi.ttc"]),
        (Vietnamese, &["Supplemental/Arial.ttf"]),
        (Chinese, &["Hiragino Sans GB.ttc", "STHeiti Light.ttc"]),
        (
            Japanese,
            &["ヒラギノ角ゴシック W3.ttc", "Hiragino Sans GB.ttc"],
        ),
        (Korean, &["AppleSDGothicNeo.ttc"]),
    ];
    #[cfg(target_os = "windows")]
    let scripts: &[(crate::i18n::Language, &[&str])] = &[
        (Arabic, &["tahoma.ttf", "arial.ttf"]),
        (Hebrew, &["tahoma.ttf", "arial.ttf"]),
        (Thai, &["tahoma.ttf", "LeelawUI.ttf"]),
        (Chinese, &["msyh.ttc", "msyh.ttf", "simsun.ttc", "Deng.ttf"]),
        (Japanese, &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]),
        (Korean, &["malgun.ttf", "gulim.ttc"]),
    ];
    for &(script, files) in scripts {
        if language == script {
            load(files, false);
        }
    }
    if picker {
        for &(_, files) in scripts {
            load(files, false);
        }
    }
    ctx.set_fonts(fonts);
    ctx.data_mut(|data| data.insert_temp(id, mode));
    ctx.request_repaint();
}

/// Fit translated captions in fixed-size tiles without shrinking the hit target.
pub(crate) fn caption_size(ui: &egui::Ui, label: &str, size: f32, available: f32) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(
            label.into(),
            egui::FontId::proportional(size),
            ui.visuals().text_color(),
        )
        .size()
        .x;
    if width <= available || width == 0. {
        size
    } else {
        (size * available / width).max(9.5)
    }
}

pub(crate) fn selected_tool_colors(
    surface: Color32,
    tone: Color32,
    strong_ink: Color32,
) -> (Color32, Color32) {
    (
        surface.lerp_to_gamma(tone, 0.09),
        tone.lerp_to_gamma(strong_ink, 0.14),
    )
}

fn palette(layout: Layout, dark: bool) -> [Color32; 7] {
    let colors = match (layout, dark) {
        // Panel, card, secondary text, border, accent, selection, text.
        (Layout::StudioDesk, false) => [
            0xf6f6f2, 0xfcfcf9, 0x56675c, 0xdadfd6, 0x2f6957, 0xe0eee6, 0x26362d,
        ],
        (Layout::StudioDesk, true) => [
            0x232724, 0x2b332d, 0xa8b7ab, 0x424c43, 0x9bd7be, 0x354d40, 0xf0f5ee,
        ],
        (Layout::Filmstrip, false) => [
            0xf3f6fa, 0xffffff, 0x53637a, 0xd4dce8, 0x127f86, 0xd9efef, 0x1e2d43,
        ],
        (Layout::Filmstrip, true) => [
            0x181e28, 0x232d3b, 0x9faec3, 0x38475c, 0x63dbd3, 0x24454e, 0xf1f6ff,
        ],
        (Layout::ContactSheet, false) => [
            0xf5efe8, 0xfbf8f3, 0x795b43, 0xe2d5c5, 0x96501d, 0xf8e9d8, 0x402e23,
        ],
        (Layout::ContactSheet, true) => [
            0x2b251f, 0x322b23, 0xc2aa96, 0x554639, 0xf4ba88, 0x4e3c30, 0xfaf0e7,
        ],
        (Layout::FocusMode, false) => [
            0xeef2fb, 0xf8faff, 0x526782, 0xd1ddef, 0x265eae, 0xe4edfc, 0x1c2c44,
        ],
        (Layout::FocusMode, true) => [
            0x202a3b, 0x273348, 0xa5b5ce, 0x3f526f, 0xadcaff, 0x2c4062, 0xf0f5ff,
        ],
        (Layout::ToolRail, false) => [
            0xf1eef6, 0xfaf8fc, 0x67587b, 0xded7e9, 0x603dc2, 0xebe4fb, 0x332643,
        ],
        (Layout::ToolRail, true) => [
            0x251f2e, 0x2c2638, 0xb9a9cc, 0x4e435b, 0xd1baff, 0x45355e, 0xf6efff,
        ],
        (Layout::FloatingControls, false) => [
            0xf4f6f8, 0xfcfdff, 0x56677a, 0xd3dce6, 0x325d91, 0xe2ebf6, 0x21354d,
        ],
        (Layout::FloatingControls, true) => [
            0x202934, 0x283443, 0xa9bacd, 0x435468, 0xa8cefb, 0x344b64, 0xf0f6ff,
        ],
    };
    colors.map(rgb)
}

pub(crate) fn apply(ctx: &egui::Context, layout: Layout) {
    ctx.all_styles_mut(|style| {
        style.spacing.menu_margin = egui::Margin::same(5);
        let visual = &mut style.visuals;
        let [panel, surface, muted, border, accent, selection, ink] =
            palette(layout, visual.dark_mode);
        visual.panel_fill = panel;
        visual.window_fill = surface;
        visual.faint_bg_color = surface;
        visual.extreme_bg_color = surface;
        visual.weak_text_color = Some(muted);
        visual.override_text_color = Some(ink);
        visual.window_stroke = Stroke::new(1.0_f32, border);
        visual.window_corner_radius = egui::CornerRadius::same(7);
        visual.menu_corner_radius = egui::CornerRadius::same(6);
        visual.popup_shadow = egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if visual.dark_mode { 135 } else { 58 }),
        };
        visual.selection.bg_fill = selection;
        visual.selection.stroke = Stroke::new(1.0_f32, accent);
        visual.hyperlink_color = accent;
        for widget in [
            &mut visual.widgets.inactive,
            &mut visual.widgets.hovered,
            &mut visual.widgets.active,
            &mut visual.widgets.open,
        ] {
            widget.bg_stroke = Stroke::new(1.0_f32, border);
            widget.fg_stroke.color = ink;
            widget.bg_fill = surface;
            widget.weak_bg_fill = surface;
            widget.corner_radius = egui::CornerRadius::same(4);
        }
        visual.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
        visual.widgets.hovered.bg_fill = selection;
        visual.widgets.hovered.weak_bg_fill = selection;
        visual.widgets.active.bg_fill = selection;
        visual.widgets.active.weak_bg_fill = selection;
        visual.widgets.open.bg_fill = selection;
        visual.widgets.open.weak_bg_fill = selection;
        visual.widgets.hovered.bg_stroke.color = accent;
        visual.widgets.active.bg_stroke.color = accent;
    });
}

/// Keep the adjustment rail visible on every layout's dialog surface.
pub(crate) fn adjustment_slider(
    ui: &mut egui::Ui,
    slider: egui::Slider<'_>,
    width: f32,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        ui.spacing_mut().slider_rail_height = 5.;
        let visual = ui.visuals_mut();
        let accent = visual.selection.stroke.color;
        visual.widgets.inactive.bg_fill =
            visual.window_fill.lerp_to_gamma(visual.text_color(), 0.35);
        visual.selection.bg_fill = accent;
        ui.add(
            slider
                .trailing_fill(true)
                .handle_shape(egui::style::HandleShape::Circle),
        )
    })
    .inner
}

pub(crate) fn canvas(ctx: &egui::Context) -> Color32 {
    Color32::from_gray(if ctx.style().visuals.dark_mode {
        25
    } else {
        216
    })
}

pub(crate) fn bar(ctx: &egui::Context, margin: i8) -> egui::Frame {
    let visual = ctx.style();
    egui::Frame::new()
        .fill(visual.visuals.panel_fill)
        .stroke(visual.visuals.window_stroke)
        .inner_margin(egui::Margin::symmetric(12, margin))
}

// One palette for the list, filmstrip, contact sheet and grid. Keep current
// and multi-selected photos distinguishable with a second, heavier outline.
pub(crate) fn photo_style(
    ui: &egui::Ui,
    response: &egui::Response,
    current: bool,
    marked: bool,
) -> (Color32, Stroke) {
    let v = ui.visuals();
    let accent = v.selection.stroke.color;
    let hovered = response.hovered() || response.is_pointer_button_down_on();
    let base = v.faint_bg_color;
    if marked {
        (
            v.window_fill.lerp_to_gamma(accent, 0.18),
            Stroke::new(2.4_f32, accent),
        )
    } else if current || response.has_focus() {
        (v.selection.bg_fill, Stroke::new(1.6_f32, accent))
    } else if hovered {
        (
            v.panel_fill.lerp_to_gamma(accent, 0.09),
            Stroke::new(1_f32, v.window_stroke.color.lerp_to_gamma(accent, 0.55)),
        )
    } else {
        (base, v.window_stroke)
    }
}

pub(crate) fn notice(ctx: &egui::Context) -> egui::Frame {
    floating(ctx)
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(11, 6))
}

pub(crate) fn floating(ctx: &egui::Context) -> egui::Frame {
    let style = ctx.style();
    let v = &style.visuals;
    menu_frame(&style)
        .corner_radius(12)
        .stroke(v.window_stroke)
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(if v.dark_mode { 108 } else { 43 }),
        })
        .inner_margin(egui::Margin::same(8))
}

pub(crate) fn menu_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::menu(style)
}

pub(crate) fn menu_style(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    style.spacing.item_spacing.y = 1.;
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Share the last eight chosen colours across editors in this window.
pub(crate) fn color_picker(ui: &mut egui::Ui, rgb: &mut [u8; 3]) -> egui::Response {
    use egui::color_picker::{Alpha, color_picker_color32};
    let before = *rgb;
    let mut color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let mut button = ui.add(
        egui::Button::new("")
            .min_size(egui::vec2(26., 22.))
            .fill(color)
            .stroke(ui.visuals().window_stroke),
    );
    let key = egui::Id::new("editor recent colors");
    let dirty = button.id.with("color changed");
    let remember = |ui: &egui::Ui, value: [u8; 3]| {
        ui.data_mut(|d| {
            let colors = d.get_temp_mut_or_default::<Vec<[u8; 3]>>(key);
            colors.retain(|c| c != &value);
            colors.insert(0, value);
            colors.truncate(8);
        })
    };
    let popup = egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            if let Some(recent) = ui.data(|d| d.get_temp::<Vec<[u8; 3]>>(key)) {
                ui.horizontal_wrapped(|ui| {
                    for [r, g, b] in recent {
                        if ui
                            .add(
                                egui::Button::new("")
                                    .fill(Color32::from_rgb(r, g, b))
                                    .min_size(egui::Vec2::splat(20.)),
                            )
                            .clicked()
                        {
                            color = Color32::from_rgb(r, g, b);
                            ui.close();
                        }
                    }
                });
                ui.separator();
            }
            color_picker_color32(ui, &mut color, Alpha::Opaque);
        });
    *rgb = [color.r(), color.g(), color.b()];
    if before != *rgb {
        button.mark_changed();
        ui.data_mut(|d| d.insert_temp(dirty, *rgb));
    }
    if (popup.is_none() || !ui.input(|i| i.pointer.primary_down()))
        && let Some(value) = ui.data_mut(|d| d.remove_temp::<[u8; 3]>(dirty))
    {
        remember(ui, value);
    }
    button
}

// A fast click on a preset followed by a click on a slider is not a
// double-click. Match the control, position and time of both releases.
pub(crate) fn repeat_click(ui: &egui::Ui, response: &egui::Response) -> bool {
    if !response.enabled() || !response.contains_pointer() {
        return false;
    }
    let Some((time, pos)) = ui.input(|i| {
        i.pointer
            .button_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos().map(|p| (i.time, p)))
            .flatten()
    }) else {
        return false;
    };
    let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    let id = response.id.with("last-click");
    ui.data_mut(|data| {
        let last = data.get_temp::<(f64, egui::Pos2)>(id);
        if last.is_some_and(|(t, p)| time - t < delay && p.distance(pos) < 6.) {
            data.remove::<(f64, egui::Pos2)>(id);
            true
        } else {
            data.insert_temp(id, (time, pos));
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Theme, ThemePreference};

    #[test]
    fn system_tracks_changes_and_explicit_modes_override_them() {
        let ctx = egui::Context::default();
        apply(&ctx, Layout::StudioDesk);
        let frame = |system_theme, expected| {
            let input = egui::RawInput {
                system_theme: Some(system_theme),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| assert_eq!(ctx.theme(), expected));
        };

        set_appearance(&ctx, ThemePreference::System);
        frame(Theme::Dark, Theme::Dark);
        frame(Theme::Light, Theme::Light);
        set_appearance(&ctx, ThemePreference::Dark);
        frame(Theme::Light, Theme::Dark);
        set_appearance(&ctx, ThemePreference::Light);
        frame(Theme::Dark, Theme::Light);
        set_appearance(&ctx, ThemePreference::System);
        frame(Theme::Dark, Theme::Dark);
    }
}
